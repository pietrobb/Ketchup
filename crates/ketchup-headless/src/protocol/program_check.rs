//! The exact half of `program_check`: the program built in a scratch document.
use super::*;

impl Server {
    /// Builds the evaluated program in a scratch document, leaving the
    /// session's document untouched, and settles on its exact solids what the
    /// boxes cannot, exactly as `program_apply` and the window do, by the
    /// deadline of the whole check. A check has no folder to read the STEP
    /// files of bought parts from: it builds without each such part and names
    /// it among what was not evaluated (review 2026-11-24 R1124og-STEP-902).
    pub(super) fn exact_program_check(
        &self,
        source: &ketchup_model::document::RuleProgramSource,
        evaluated: &ketchup_program::Evaluated,
        report: &mut ketchup_program::Report,
        deadline: CheckDeadline,
    ) -> Option<Value> {
        let unread: Vec<Value> = (evaluated.model.parts.iter())
            .filter_map(|part| {
                let file = part.unread_import()?;
                Some(json!({"reason": "import_unread", "part": part.name, "file": file}))
            })
            .collect();
        let mut exact = self.exact_of_read_parts(source, evaluated, report, deadline, &unread)?;
        if !unread.is_empty() {
            exact["state"] = json!("incomplete");
            match exact["not_evaluated"].as_array_mut() {
                Some(reasons) => reasons.extend(unread),
                None => exact["not_evaluated"] = Value::Array(unread),
            }
        }
        Some(exact)
    }

    fn exact_of_read_parts(
        &self,
        source: &ketchup_model::document::RuleProgramSource,
        evaluated: &ketchup_program::Evaluated,
        report: &mut ketchup_program::Report,
        deadline: CheckDeadline,
        unread: &[Value],
    ) -> Option<Value> {
        if !ketchup_program::needs_exact_check(&evaluated.model) {
            return (!unread.is_empty()).then(|| json!({"state": "incomplete"}));
        }
        let mut read_only;
        let built = if unread.is_empty() {
            evaluated.reference_model()
        } else {
            read_only = evaluated.reference_model().clone();
            read_only
                .parts
                .retain(|part| part.unread_import().is_none());
            let kept: std::collections::BTreeSet<String> = read_only
                .parts
                .iter()
                .map(|part| part.name.clone())
                .collect();
            (read_only.joints).retain(|joint| joint.parts.iter().all(|name| kept.contains(name)));
            let known = |name: &String| {
                kept.contains(name) || read_only.groups.iter().any(|group| group.name == *name)
            };
            (read_only.motions).retain(|motion| motion.endpoints.iter().all(known));
            &read_only
        };
        // The scratch document of a large model takes seconds to build, so it
        // is built once and the build stops between parts at the deadline.
        let past_deadline = || deadline.remaining().is_zero();
        let cancelled = Arc::new(AtomicBool::new(false));
        let mut scratch = DocumentSession::new(self.settings.clone());
        let snapshot = match scratch.build_rule_model_scratch(built, source.clone(), &past_deadline)
        {
            Ok(Some(snapshot)) => snapshot,
            Ok(None) => {
                return Some(exact_check_past_deadline(
                    report,
                    &evaluated.model,
                    deadline,
                    &ketchup_program::CancelToken::from(Arc::clone(&cancelled)),
                ));
            }
            Err(error) => {
                let reason = Error::from(error).code;
                return Some(json!({"state": "incomplete",
                "not_evaluated": [{"reason": "program_build_failed", "detail": reason}]}));
            }
        };
        verify_rule_program_exact(
            &snapshot,
            &evaluated.model,
            report,
            scratch.container_data(),
            self.settings.exact_worker_path.clone(),
            deadline,
            cancelled,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::request;
    use super::*;

    /// Review 2026-11-24 R1124og-STEP-902: a check refused to build a program
    /// with a bought part whose file it cannot read, so nothing of it was
    /// checked exactly. It builds the rest and names the part.
    #[test]
    fn a_check_builds_without_a_bought_part_it_cannot_read_and_names_it() {
        // The seat and leg of `program_check_settles_round_contact_on_exact_
        // solids_like_a_build`, with a hinge read from a STEP file.
        let source = "seat = revolve(\"seat\", profile = [(0, 0), (150, 0), (150, 20), (0, 20)], \
                      axis = [(0, 0), (0, 1)], at = (0, 0, 400))\n\
                      rotate(seat, axis = (1, 0, 0), angle = 90)\n\
                      leg = box(\"leg\", (30, 30, 400), at = (120, 120, 0))\n\
                      imported(\"hinge\", \"hinge.step\", at = (130, 130, 200))\n";
        let mut server = Server::new(SessionSettings::default());
        let checked = request(&mut server, "program_check", json!({"source": source}));
        let checked = &checked["result"];
        let exact = &checked["exact"];
        assert_eq!(exact["state"], "incomplete", "{checked}");
        assert_eq!(
            exact["not_evaluated"],
            json!([{"reason": "import_unread", "part": "hinge", "file": "hinge.step"}]),
            "{checked}"
        );
        // The rest was built and measured on its solids.
        assert_eq!(checked["relations"][0]["parts"], json!(["seat", "leg"]));
        assert_eq!(checked["relations"][0]["gap_mm"], 19.706, "{checked}");
        assert!(
            checked["issues"]
                .as_array()
                .unwrap()
                .iter()
                .any(|issue| issue["kind"] == "import_unread" && issue["parts"] == json!(["hinge"])),
            "{checked}"
        );
    }

    /// Review run 1775: a door passed its whole swing although nobody had read
    /// the file of a bought part standing in it, and nothing said so.
    #[test]
    fn a_motion_near_a_part_whose_file_was_not_read_is_not_verified_and_names_it() {
        const SIDE: &str = "side=box('side',(18,500,700),grounded=True)\n\
                            hinge=box('hinge',(10,2,40),at=(4,-2,300))\n";
        const DOOR: &str = "door=box('door',(600,18,700),at=(0,-20,0))\n";
        const BOUGHT_DOOR: &str = "door=imported('door','door.step',at=(0,-20,0))\n";
        const HANDLE: &str = "handle=imported('handle','handle.step',at=(500,-80,300))\n\
                              leaf=group('leaf',[door,handle])\n";
        const STOP: &str = "stop=imported('stop','stop.step',at=(300,-420,0))\n";
        const POST: &str = "box('post',(50,50,700),at=(300,-420,0),grounded=True)\n";
        let swing = |leaf: &str, ignore: &str| {
            format!(
                "joint(side,{leaf},kind='motion',name='swing',\
                 motion=rotate_motion((0,0,1),-110,0,pivot=(0,-20,0)))\n\
                 expect_motion('swing',clearance=2,ignore=[{ignore}])\n"
            )
        };
        let versions = |stop: &str| {
            format!(
                "{}{}alternatives(['concept','made'])\n",
                DOOR.replace("0))", "0),tags=['made'])"),
                STOP.replace("0))", &format!("0),tags=['{stop}'])")),
            )
        };
        let door = swing("door", "hinge");
        for (case, source, state, unread) in [
            (
                "stop",
                format!("{DOOR}{STOP}{door}"),
                "incomplete",
                &["stop"][..],
            ),
            (
                "may touch",
                format!("{DOOR}{STOP}{}", swing("door", "hinge,stop")),
                "incomplete",
                &["stop"],
            ),
            (
                "left out",
                format!("{DOOR}{STOP}{}", swing("door", "hinge],unchecked=[stop")),
                "passed",
                &[],
            ),
            (
                "door",
                format!("{BOUGHT_DOOR}{door}"),
                "incomplete",
                &["door"],
            ),
            (
                "handle",
                format!("{DOOR}{HANDLE}{}", swing("leaf", "hinge")),
                "incomplete",
                &["handle"],
            ),
            // What is proven to be in the way stays an error, and the rest open.
            (
                "post",
                format!("{DOOR}{STOP}{POST}{door}"),
                "failed",
                &["stop"],
            ),
            (
                "other version",
                format!("{}{door}", versions("concept")),
                "passed",
                &[],
            ),
            (
                "same version",
                format!("{}{door}", versions("made")),
                "incomplete",
                &["stop"],
            ),
        ] {
            let mut server = Server::new(SessionSettings::default());
            let source = format!("{SIDE}{source}");
            let checked = request(&mut server, "program_check", json!({"source": source}));
            let checked = &checked["result"];
            let motion = &checked["exact"]["motions"][0];
            assert_eq!(motion["state"], state, "{case}: {checked}");
            assert_eq!(motion["complete"], unread.is_empty(), "{case}: {checked}");
            let named: Vec<_> = (motion["not_evaluated"].as_array().unwrap().iter())
                .filter(|reason| reason["reason"] == "import_unread")
                .map(|reason| {
                    let part = reason["part"].as_str().unwrap();
                    assert_eq!(reason["file"], format!("{part}.step"), "{case}");
                    part
                })
                .collect();
            assert_eq!(named, unread, "{case}: {checked}");
            let issues: Vec<_> = (checked["issues"].as_array().unwrap().iter())
                .filter(|issue| issue["kind"].as_str().unwrap().starts_with("motion_"))
                .map(|issue| (issue["kind"].as_str().unwrap(), &issue["parts"]))
                .collect();
            let (post, open) = (json!(["door", "post"]), json!(unread));
            let expected = match state {
                "passed" => vec![],
                "failed" => vec![("motion_blocked", &post), ("motion_unverified", &open)],
                _ => vec![("motion_unverified", &open)],
            };
            assert_eq!(issues, expected, "{case}: {checked}");
        }
    }
}
