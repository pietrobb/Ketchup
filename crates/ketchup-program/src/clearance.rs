//! Free space a program keeps clear (`keep_clear()`): a tool body that parts
//! must stay out of, such as the landing in front of a stair, room to open
//! and use a door, or a zone where one kind of part never goes. A part that
//! reaches into it is an error, like a collision; editing is never blocked.

use crate::certain_overlap::certain_overlap_mm3;
use crate::contact::polygon::{area, boolean};
use crate::exact::{ExactPair, within_contact};
use crate::expect::{Comparison, MEASURE_THE_SOLIDS, READ_THE_FILE};
use crate::measured::{Bound, Measured};
use crate::model::{
    Part, ProgramBooleanKind, ProgramModel, ProgramPartBody, ProgramProfileSegment,
};
use crate::validate::{
    Issue, Severity, booleans_leave_overlap, is_box, needs_exact_shapes, overlap,
};
use ketchup_model::tolerance::CONTACT_FIT_MM;
use ketchup_tolerance::APPROXIMATION;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct FreeSpace {
    pub name: String,
    /// The tool body that is the space.
    pub zone: String,
    /// Only parts carrying one of these tags count; empty: every part.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub only_tags: BTreeSet<String>,
    /// Parts that belong in the space (the thing it serves).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub ignore: BTreeSet<String>,
    pub hint: String,
}

/// Whether the solid of `part` reaches into the box `zone` by more than the
/// tolerance; `None` when boxes and profiles cannot tell.
fn reaches_in(zone: &Part, part: &Part) -> Option<bool> {
    if !needs_exact_shapes(zone, part) {
        return Some(true);
    }
    let removes_only = part
        .booleans()
        .all(|b| b.kind == ProgramBooleanKind::Subtract);
    if !is_box(zone) || zone.booleans().next().is_some() || part.has_shaping() || !removes_only {
        return None;
    }
    let ProgramPartBody::Extrusion {
        segments,
        distance_mm,
        ..
    } = &part.body
    else {
        return None;
    };
    if !segments.iter().all(ProgramProfileSegment::is_line) {
        return None;
    }
    // The zone in the part's frame; only an axis-aligned result is exact.
    let (min, max) = zone.local_bounds();
    let corners = (0..8).map(|corner: usize| {
        let local = std::array::from_fn(|axis| {
            if corner >> axis & 1 == 0 {
                min[axis]
            } else {
                max[axis]
            }
        });
        part.to_local(zone.to_world(local))
    });
    let (lo, hi) = corners.fold(
        ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]),
        |(lo, hi), p| {
            (
                std::array::from_fn(|i| lo[i].min(p[i])),
                std::array::from_fn(|i| hi[i].max(p[i])),
            )
        },
    );
    let volume = |lo: [f64; 3], hi: [f64; 3]| (0..3).map(|i| hi[i] - lo[i]).product::<f64>();
    if (volume(lo, hi) - volume(min, max)).abs() > APPROXIMATION * volume(min, max) {
        return None;
    }
    if hi[2].min(*distance_mm) - lo[2].max(0.0) <= CONTACT_FIT_MM {
        return Some(false);
    }
    let section = vec![segments.iter().map(|segment| segment.start_mm).collect()];
    let window = vec![vec![
        [lo[0], lo[1]],
        [hi[0], lo[1]],
        [hi[0], hi[1]],
        [lo[0], hi[1]],
    ]];
    let shared = area(&boolean(&section, &window, false));
    if shared <= CONTACT_FIT_MM * ((hi[0] - lo[0]) + (hi[1] - lo[1])) {
        return Some(false);
    }
    // Holes, pockets and subtracted tools might still empty the shared volume,
    // unless they are too small to (review run 1855: one 8 mm hole excused a
    // post in the space).
    let machined = part.booleans().next().is_some()
        || part.holes().next().is_some()
        || part.pockets().next().is_some();
    (!machined || certain_overlap_mm3(zone, part).is_some()).then_some(true)
}

/// `+ 0.0` folds `-0.0` into `0.0`, as in `validate.rs`.
fn round(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0 + 0.0
}

/// Whether the box of `part` is its solid, so what is read off it is exact.
pub(crate) fn fills_its_box(part: &Part) -> bool {
    is_box(part) && part.operations.is_empty()
}

/// The shortest way `part` has to move to be out of `zone`, which it has to be
/// (review run 2016). Read off their boxes: solids that do not fill them may be
/// out sooner.
fn way_out(zone: &Part, part: &Part) -> Measured {
    let exact = fills_its_box(zone) && fills_its_box(part);
    Measured::of(-zone.obb().separation(&part.obb()), "mm")
        .bounded((!exact).then_some(Bound::AtMost))
        .required(Comparison::AtMost, 0.0)
}

/// Issue kind of a part that reaches into a free space.
pub const FREE_SPACE_OCCUPIED: &str = "free_space_occupied";
/// Issue kind of a part of which only the box is known to.
pub const FREE_SPACE_UNVERIFIED: &str = "free_space_unverified";

/// A part whose box reaches into a free space it has to stay out of.
pub struct NearSpace<'a> {
    space: &'a FreeSpace,
    pub zone: &'a Part,
    pub part: &'a Part,
    /// The box their boxes share.
    shared: ([f64; 3], [f64; 3]),
}

impl NearSpace<'_> {
    /// Where the part is in the space, as its issue tells it.
    pub(crate) fn where_mm(&self) -> ([f64; 3], [f64; 3]) {
        let (min, max) = self.shared;
        (min.map(round), max.map(round))
    }

    fn issue(&self, severity: Severity, kind: &'static str, message: String) -> Issue {
        Issue {
            measured: None,
            source_lines: Vec::new(),
            subject: Some(self.space.name.clone()),
            severity,
            kind,
            parts: vec![self.part.name.clone()],
            message,
            where_mm: Some(self.where_mm()),
            hint: self.space.hint.clone(),
        }
    }

    /// The part and the space with the size of the box they share.
    fn reaches(&self) -> String {
        let (min, max) = self.shared;
        let [x, y, z] = std::array::from_fn(|axis| round(max[axis] - min[axis]));
        format!(
            "{} reaches into the free space {} ({x} x {y} x {z} mm)",
            self.part.name, self.space.name
        )
    }

    fn occupied(&self, message: String) -> Issue {
        Issue {
            measured: Some(way_out(self.zone, self.part)),
            ..self.issue(Severity::Error, FREE_SPACE_OCCUPIED, message)
        }
    }

    /// The warning that nothing decided it yet, `why`, and what to do.
    #[must_use]
    pub fn unverified(&self, why: &str, hint: String) -> Issue {
        let message = format!("the bounding box of {}; {why}", self.reaches());
        Issue {
            hint,
            ..self.issue(Severity::Warning, FREE_SPACE_UNVERIFIED, message)
        }
    }

    /// What the exact solids of the zone and the part say; none when the part
    /// stays out of the space, or only touches it.
    #[must_use]
    pub fn settled(&self, answer: ExactPair) -> Option<Issue> {
        let answer = within_contact(answer);
        answer.penetrating().then(|| {
            self.occupied(format!(
                "{}, with {} mm\u{b3} of its solid",
                self.reaches(),
                round(answer.common_volume_mm3)
            ))
        })
    }
}

/// The parts whose boxes reach into a free space that counts them.
fn near_spaces(model: &ProgramModel) -> impl Iterator<Item = NearSpace<'_>> {
    (model.free_spaces.iter())
        .filter_map(|space| Some((space, model.tool(&space.zone)?)))
        .flat_map(|(space, zone)| near_space(model, space, zone))
}

/// The parts whose boxes reach into the free space, which counts them.
pub(crate) fn near_space<'a>(
    model: &'a ProgramModel,
    space: &'a FreeSpace,
    zone: &'a Part,
) -> impl Iterator<Item = NearSpace<'a>> {
    (model.parts.iter())
        .filter(|part| {
            !space.ignore.contains(&part.name)
                && (space.only_tags.is_empty() || !part.tags.is_disjoint(&space.only_tags))
        })
        .filter_map(move |part| {
            let shared = overlap(zone, part)?;
            // Either may have had what they share taken off it.
            (booleans_leave_overlap(part, zone) && booleans_leave_overlap(zone, part)).then_some(
                NearSpace {
                    space,
                    zone,
                    part,
                    shared,
                },
            )
        })
}

/// The parts of which boxes and profiles cannot tell whether they stay out of a
/// free space: only the exact solids do. One whose file was not read has none.
pub fn undecided(model: &ProgramModel) -> impl Iterator<Item = NearSpace<'_>> {
    near_spaces(model)
        .filter(|near| near.part.unread_import().is_none())
        .filter(|near| reaches_in(near.zone, near.part).is_none())
}

pub(crate) fn issues(model: &ProgramModel, issues: &mut Vec<Issue>) {
    issues.extend(near_spaces(model).filter_map(|near| {
        if near.part.unread_import().is_some() {
            return Some(near.unverified(
                "its STEP file was not read, so its shape is not known",
                READ_THE_FILE.to_owned(),
            ));
        }
        match reaches_in(near.zone, near.part) {
            Some(false) => None,
            Some(true) => Some(near.occupied(near.reaches())),
            None => Some(near.unverified(
                "whether its solid does was not measured",
                MEASURE_THE_SOLIDS.to_owned(),
            )),
        }
    }));
}
