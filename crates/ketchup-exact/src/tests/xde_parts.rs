use super::*;

// What a STEP XDE import keeps of each part, repairs and refuses (#2985 SI-4).

/// #2985 SI-4: a part the file gives only a placement, as a CAD program writes
/// an empty component, was refused as "raises Bnd_Box is void", which reads as
/// a broken part; it is refused as empty.
#[test]
fn an_xde_part_with_only_a_placement_is_refused_as_empty() {
    let corpus = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpora/r0/step/self-authored-box.step");
    let solid = "#10 = ADVANCED_BREP_SHAPE_REPRESENTATION('',(#11,#15),#345);";
    let source = std::fs::read_to_string(corpus).unwrap();
    assert!(source.contains(solid));
    let path = std::env::temp_dir().join(format!("ketchup-empty-part-{}.step", std::process::id()));
    std::fs::write(
        &path,
        source.replace(solid, "#10 = SHAPE_REPRESENTATION('',(#11),#345);"),
    )
    .unwrap();
    let document = ExactBackend::new().open_step_xde(path.to_str().unwrap());
    std::fs::remove_file(&path).unwrap();
    let document = document.unwrap();
    let parts = document.manifest().unwrap().parts;
    assert_eq!(parts.len(), 1);
    let refused = document.part(parts[0].index).unwrap_err();
    assert!(
        refused
            .diagnostic
            .contains("part is empty: the file gives it no geometry"),
        "{}",
        refused.diagnostic
    );
}

/// #2985 SI-4: a box one face of which the file writes with edges of its own,
/// so it meets none of its neighbours (a shell with free edges, as a CAD
/// export with faces left unsewn), is repaired by sewing and kept as the exact
/// solid, the repair named; it is never a mesh.
#[test]
fn an_xde_part_whose_faces_were_written_apart_is_sewn_and_kept_exact() {
    let corpus_box = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpora/r0/step/self-authored-box.step");
    let source = bottom_face_written_apart(std::fs::read_to_string(&corpus_box).unwrap());
    let path =
        std::env::temp_dir().join(format!("ketchup-unsewn-part-{}.step", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let document = ExactBackend::new().open_step_xde(path.to_str().unwrap());
    std::fs::remove_file(&path).unwrap();
    let document = document.unwrap();
    let parts = document.manifest().unwrap().parts;
    assert_eq!(parts.len(), 1);
    let repaired = document.part(parts[0].index).unwrap();
    // Read as six faces apart (16 edges), it is the closed box (12 edges).
    assert_eq!(repaired.body.topology.solid_count, 1);
    assert_eq!(repaired.body.topology.face_count, 6);
    assert_eq!(repaired.body.topology.edge_count, 12);
    assert!(repaired.rejected_shapes.is_empty());
    assert_eq!(repaired.repaired_shapes.len(), 1);
    assert_eq!(
        repaired.repaired_shapes[0].reason,
        "repaired: its faces were written apart; sewed 8 free edges into 1 closed solid; its \
         edges now meet within 0.0001 mm (repair limit 0.01 mm)"
    );
    let sound = ExactBackend::new()
        .open_step_xde(corpus_box.to_str().unwrap())
        .unwrap();
    let sound = sound
        .part(sound.manifest().unwrap().parts[0].index)
        .unwrap();
    assert!(
        (repaired.body.topology.volume_mm3 - sound.body.topology.volume_mm3).abs() < 1e-6,
        "{} against {}",
        repaired.body.topology.volume_mm3,
        sound.body.topology.volume_mm3
    );
    // Review 2026-12-02 ac P3: a part kept beside its source document was
    // charged only its evidence, its shape being the document's own; the
    // sewn shape is a new one the document does not hold, so it is charged.
    assert_eq!(repaired.part_retained_bytes(), repaired.retained_bytes());
    assert!(repaired.part_retained_bytes() > repaired.evidence_bytes());
    assert_eq!(sound.part_retained_bytes(), sound.evidence_bytes());
}

/// Review 2026-12-02 §4 P3: the repair report said "within 0.01 mm", the limit,
/// whatever gap sewing closed. The bottom face written 0.004 mm below its
/// neighbours is reported with the gap measured on the repaired edges, which
/// manufacturing can weigh, not with the limit.
#[test]
fn an_xde_repair_reports_the_gap_it_closed_not_the_limit() {
    let corpus_box = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpora/r0/step/self-authored-box.step");
    let mut source = bottom_face_written_apart(std::fs::read_to_string(&corpus_box).unwrap());
    for corner in ["#9023", "#9058", "#9143", "#9173"] {
        let point = format!("{corner} = CARTESIAN_POINT('',(");
        let start = source.find(&point).unwrap() + point.len();
        let end = start + source[start..].find(",0.));").unwrap();
        source.replace_range(end..end + ",0.));".len(), ",-0.004));");
    }
    assert_eq!(source.matches(",-0.004));").count(), 4);
    let path = std::env::temp_dir().join(format!("ketchup-gap-part-{}.step", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let document = ExactBackend::new().open_step_xde(path.to_str().unwrap());
    std::fs::remove_file(&path).unwrap();
    let document = document.unwrap();
    let repaired = document
        .part(document.manifest().unwrap().parts[0].index)
        .unwrap();
    assert_eq!(repaired.body.topology.solid_count, 1);
    let reason = &repaired.repaired_shapes[0].reason;
    let within = reason
        .split("its edges now meet within ")
        .nth(1)
        .and_then(|rest| rest.split(" mm (repair limit 0.01 mm)").next())
        .and_then(|gap| gap.parse::<f64>().ok())
        .unwrap_or_else(|| panic!("no measured gap: {reason}"));
    assert!((0.001..0.01).contains(&within), "{reason}");
}

/// Review 2026-12-02 R1202ac-STEP-1300: a solid with a face truly missing (the
/// box's top) is one shape healing cannot close: the reader makes it an open
/// shell and sewing joins nothing. It was kept as that open surface without a
/// word, with no volume and no mass for manufacturing and statics; it is
/// refused, saying the solid could not be closed.
#[test]
fn an_xde_solid_sewing_cannot_close_is_refused_not_kept_as_a_surface() {
    let corpus_box = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpora/r0/step/self-authored-box.step");
    let shell = "#16 = CLOSED_SHELL('',(#17,#137,#237,#284,#331,#338));";
    let source = std::fs::read_to_string(&corpus_box).unwrap();
    assert!(source.contains(shell));
    let source = source.replace(shell, "#16 = CLOSED_SHELL('',(#17,#137,#237,#284,#331));");
    let path = std::env::temp_dir().join(format!("ketchup-open-solid-{}.step", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let document = ExactBackend::new().open_step_xde(path.to_str().unwrap());
    std::fs::remove_file(&path).unwrap();
    let document = document.unwrap();
    let parts = document.manifest().unwrap().parts;
    assert_eq!(parts.len(), 1);
    let refused = match document.part(parts[0].index) {
        Ok(kept) => panic!(
            "an open solid was kept: {} solids, {} mm3, repaired {:?}",
            kept.body.topology.solid_count, kept.body.topology.volume_mm3, kept.repaired_shapes
        ),
        Err(refused) => refused,
    };
    assert_eq!(refused.code, GeometryErrorCode::InvalidShape);
    assert!(
        refused.diagnostic.contains("is not closed")
            && refused
                .diagnostic
                .contains("shape healing could not close it")
            && refused
                .diagnostic
                .contains("the solid would be left an open surface with no volume"),
        "{}",
        refused.diagnostic
    );
}

/// The same five faces the file gives as an open surface, not as a solid, are
/// a surface model and are kept as one.
#[test]
fn an_xde_part_the_file_gives_as_an_open_surface_is_kept_as_one() {
    let corpus_box = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpora/r0/step/self-authored-box.step");
    let mut source = std::fs::read_to_string(&corpus_box).unwrap();
    for (solid, surface) in [
        (
            "#10 = ADVANCED_BREP_SHAPE_REPRESENTATION(",
            "#10 = MANIFOLD_SURFACE_SHAPE_REPRESENTATION(",
        ),
        (
            "#15 = MANIFOLD_SOLID_BREP('',#16);",
            "#15 = SHELL_BASED_SURFACE_MODEL('',(#16));",
        ),
        (
            "#16 = CLOSED_SHELL('',(#17,#137,#237,#284,#331,#338));",
            "#16 = OPEN_SHELL('',(#17,#137,#237,#284,#331));",
        ),
    ] {
        assert!(source.contains(solid), "{solid}");
        source = source.replace(solid, surface);
    }
    let path =
        std::env::temp_dir().join(format!("ketchup-open-surface-{}.step", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let document = ExactBackend::new().open_step_xde(path.to_str().unwrap());
    std::fs::remove_file(&path).unwrap();
    let document = document.unwrap();
    let parts = document.manifest().unwrap().parts;
    assert_eq!(parts.len(), 1);
    let surface = document.part(parts[0].index).unwrap();
    assert_eq!(surface.body.topology.solid_count, 0);
    assert_eq!(surface.body.topology.face_count, 5);
    assert!(surface.rejected_shapes.is_empty());
    assert!(surface.repaired_shapes.is_empty());
}

/// `source` of the self-authored box with its bottom face #331 bounded by
/// copies of the edges and vertices it shares with its neighbours: the reader
/// joins edges written twice between the same vertices, not between copies of
/// them, so the face meets none of its neighbours.
fn bottom_face_written_apart(mut source: String) -> String {
    let mut copies = String::from(
        "#9022 = VERTEX_POINT('',#9023);\n#9023 = CARTESIAN_POINT('',(0.,0.,0.));\n\
         #9057 = VERTEX_POINT('',#9058);\n#9058 = CARTESIAN_POINT('',(0.,20.,0.));\n\
         #9142 = VERTEX_POINT('',#9143);\n#9143 = CARTESIAN_POINT('',(10.,0.,0.));\n\
         #9172 = VERTEX_POINT('',#9173);\n#9173 = CARTESIAN_POINT('',(10.,20.,0.));\n",
    );
    for (oriented, shared, copy) in [
        ("#334 = ORIENTED_EDGE('',*,*,#56,.F.);", "#56", "#9056"),
        ("#335 = ORIENTED_EDGE('',*,*,#241,.T.);", "#241", "#9241"),
        ("#336 = ORIENTED_EDGE('',*,*,#171,.T.);", "#171", "#9171"),
        ("#337 = ORIENTED_EDGE('',*,*,#288,.F.);", "#288", "#9288"),
    ] {
        assert!(source.contains(oriented), "{oriented}");
        source = source.replace(oriented, &oriented.replace(shared, copy));
        let edge = source
            .lines()
            .find(|line| line.starts_with(&format!("{shared} = EDGE_CURVE(")))
            .unwrap()
            .to_owned();
        let mut edge = edge.replacen(shared, copy, 1);
        for (vertex, copy) in [
            ("#22,", "#9022,"),
            ("#57,", "#9057,"),
            ("#142,", "#9142,"),
            ("#172,", "#9172,"),
        ] {
            edge = edge.replace(vertex, copy);
        }
        copies.push_str(&edge);
        copies.push('\n');
    }
    let data_end = source.rfind("ENDSEC;").unwrap();
    source.insert_str(data_end, &copies);
    source
}

/// The fixture (`tests/native/r0-step-corpus.cpp`) holds a sound block, a
/// part of a sound block and a solid enclosing no volume (STEP `#728`), sound
/// as a whole, a part of only such a solid (`#1077`), and a part of a sound
/// block and a solid failing the validity check (`#1756`), and in a
/// sub-assembly a part of two wires.
#[test]
fn step_xde_part_keeps_its_sound_solids_and_names_each_one_it_refuses() {
    let repository = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let path = repository.join("corpora/r0/step/self-authored-partly-invalid-assembly.step");
    let scans = ExactBackend::source_entity_scans_on_this_thread();
    let apart = ExactBackend::xde_shapes_checked_apart_on_this_thread();
    let document = ExactBackend::new()
        .open_step_xde(path.to_str().unwrap())
        .unwrap();
    assert_eq!(document.manifest().unwrap().parts.len(), 5);
    // EX-101: the source entities of the six shapes of its parts are traced
    // in one pass over the reader's records, not one pass for each.
    assert_eq!(
        ExactBackend::source_entity_scans_on_this_thread() - scans,
        1
    );

    let sound = document.part(0).unwrap();
    assert_eq!(sound.body.topology.solid_count, 1);
    assert!(sound.rejected_shapes.is_empty());

    // Review 2026-11-01 EX-102 and EX-103: a part sound as a whole is kept as
    // it is, as a document saved with it reads it again, and checked once.
    let whole = document.part(1).unwrap();
    assert_eq!(whole.body.topology.solid_count, 2);
    assert!(whole.rejected_shapes.is_empty());
    assert_eq!(
        ExactBackend::xde_shapes_checked_apart_on_this_thread() - apart,
        0
    );

    let refused = document.part(2).unwrap_err();
    assert_eq!(refused.code, GeometryErrorCode::InvalidShape);
    assert!(
        refused.diagnostic.ends_with(
            "part has no shape that can be kept: solid 1 (entity #1077) encloses no volume; \
             shape healing could not repair it (ShapeFix rebuilt 1 solid, 1 shell, 2 faces, \
             2 wires, it still encloses no volume); \
             export it again from its CAD program"
        ),
        "{}",
        refused.diagnostic
    );

    let mixed = document.part(3).unwrap();
    assert_eq!(mixed.body.topology.solid_count, 1);
    assert!((mixed.body.topology.volume_mm3 - 1_000.0).abs() < 1e-6);
    assert_eq!(
        mixed.rejected_shapes,
        vec![RejectedShape {
            ordinal: 1,
            kind: "solid".to_owned(),
            source_entity: Some(1756),
            // SI-4: refused only after a repair was tried, saying so.
            reason: "fails the exact-shape validity check (BRepCheck_SelfIntersectingWire); \
                     shape healing could not repair it (ShapeFix rebuilt 1 solid, 1 shell, \
                     2 faces, it still fails the \
                     exact-shape validity check (BRepCheck_SelfIntersectingWire)); export it \
                     again from its CAD program"
                .to_owned(),
        }]
    );
    assert!(mixed.repaired_shapes.is_empty());
    assert_eq!(
        ExactBackend::xde_shapes_checked_apart_on_this_thread() - apart,
        2
    );

    // EX-104: a part of wires alone is refused for having no face, each edge
    // named, not for failing "as a whole" without a reason.
    let wires = document.part(4).unwrap_err();
    assert_eq!(wires.code, GeometryErrorCode::InvalidShape);
    let reason = wires
        .diagnostic
        .split_once("part has no shape that can be kept: ")
        .map(|(_, reason)| reason)
        .unwrap_or_else(|| panic!("{}", wires.diagnostic));
    // STEP writes the two triangles as a set of six edges.
    let lines = reason.split("; ").collect::<Vec<_>>();
    assert_eq!(lines.len(), 6, "{reason}");
    for (index, line) in lines.iter().enumerate() {
        assert!(
            line.starts_with(&format!("edge {} (entity #", index + 1))
                && line.ends_with(") has no face, so it is neither a solid nor a surface"),
            "{line}"
        );
    }
    assert_eq!(
        ExactBackend::source_entity_scans_on_this_thread() - scans,
        1
    );
}
