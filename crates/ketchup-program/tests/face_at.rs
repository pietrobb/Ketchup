//! A face picked on a part is named the way the program names it.
use ketchup_program::{FaceSample, FeatureKind, frame, model::Part, run};

/// The name of the face of `part` with these `corners`.
fn name(
    part: &Part,
    corners: &[[f64; 3]],
    normal: [f64; 3],
    label: Option<&str>,
) -> Option<String> {
    let count = corners.len() as f64;
    let face = FaceSample {
        corners: corners.to_vec(),
        point: std::array::from_fn(|i| corners.iter().map(|corner| corner[i]).sum::<f64>() / count),
        normal,
        label,
    };
    part.face_names(&[face]).remove(0)
}

fn part(source: &str, name: &str) -> Part {
    let (evaluated, _) = run("test.star", source, &Default::default()).expect("evaluates");
    evaluated.model.part(name).expect("part exists").clone()
}

#[test]
fn faces_of_a_rotated_box_are_named_in_its_own_frame() {
    // A 400 x 40 x 20 rail stood on end: local +x points up, local +z along -y.
    let rail = part(
        "rail = box(\"rail\", (400, 40, 20), at = (100, 200, 0))\n\
         rotate(rail, axis = (0, 1, 0), angle = -90)\n\
         rotate(rail, axis = (1, 0, 0), angle = 90)\n",
        "rail",
    );
    let (min, max) = rail.world_bounds();
    let centre: [f64; 3] = std::array::from_fn(|i| 0.5 * (min[i] + max[i]));
    for (local, expected) in [
        ([1.0, 0.0, 0.0], "x+"),
        ([-1.0, 0.0, 0.0], "x-"),
        ([0.0, 1.0, 0.0], "y+"),
        ([0.0, -1.0, 0.0], "y-"),
        ([0.0, 0.0, 1.0], "z+"),
        ([0.0, 0.0, -1.0], "z-"),
    ] {
        let world_normal = frame::apply(&rail.rotation, local);
        let world = std::array::from_fn(|i| {
            centre[i]
                + world_normal[i]
                    * (rail.reach(world_normal)
                        - ketchup_geometry::linalg::dot(centre, world_normal))
        });
        assert_eq!(
            name(
                &rail,
                &[rail.to_local(world)],
                frame::apply_transposed(&rail.rotation, world_normal),
                None
            )
            .as_deref(),
            Some(expected)
        );
    }
    assert_eq!(
        name(&rail, &[[200.0, 20.0, 5.0]], [0.0, 0.0, 1.0], None),
        None,
        "a plane inside the box is no face of it"
    );
}

#[test]
fn profile_faces_are_the_caps_and_segment_names() {
    let top = part(
        "top = extrude(\"top\", profile = round_corners([[0, 0], [800, 0], [800, 500], [0, 500]], 40), distance = 18)\n",
        "top",
    );
    assert_eq!(
        name(&top, &[[400.0, 250.0, 18.0]], [0.0, 0.0, 1.0], None).as_deref(),
        Some("end")
    );
    assert_eq!(
        name(&top, &[[400.0, 250.0, 0.0]], [0.0, 0.0, -1.0], None).as_deref(),
        Some("start")
    );
    assert_eq!(
        name(&top, &[[400.0, 0.0, 9.0]], [0.0, -1.0, 0.0], None).as_deref(),
        Some("segment1")
    );
    // A strip of the rounded corner at (800, 0) as its mesh gives it: only its corners lie on
    // the arc. The edge of the straight side beside it is no part of the corner.
    let arc = |degrees: f64, z: f64| {
        let (sin, cos) = degrees.to_radians().sin_cos();
        [760.0 + 40.0 * cos, 40.0 + 40.0 * sin, z]
    };
    let strip = [arc(-50.0, 0.0), arc(-40.0, 0.0), arc(-40.0, 18.0)];
    let corner = name(&top, &strip, [0.7, -0.7, 0.0], None);
    assert!(
        (corner.as_deref()).is_some_and(|name| name.starts_with("corner")),
        "{corner:?}"
    );
    assert_eq!(
        name(
            &top,
            &[arc(-45.0, 0.0), [400.0, 0.0, 9.0]],
            [0.7, -0.7, 0.0],
            None
        ),
        None
    );
}

/// What the kernel calls a face is read back as what the program calls it, whatever made it.
#[test]
fn a_label_of_the_kernel_is_the_name_it_was_made_of() {
    let block = part(
        "b = box(\"b\", (400, 300, 18))\n\
         subtract(b, box(\"t\", (50, 300, 5), at=(100, 0, 13)), name = \"cut\")\n\
         shell(b, thickness = 2, open = [\"z-\"], name = \"hull\")\n",
        "b",
    );
    for (label, expected) in [
        ("end", Some("z+")),
        ("segment_2", Some("x+")),
        ("end#2", Some("z+#2")),
        ("cut.start", Some("cut.z-")),
        ("hull.segment_2", Some("hull.x+")),
        ("hull.cut.segment_4", Some("hull.cut.x-")),
        ("hull.end#1", Some("hull.z+#1")),
        ("fillet(end,segment_2)", Some("fillet(z+,x+)")),
        ("fillet(end#1,segment_2)#2", Some("fillet(z+#1,x+)#2")),
        (
            "chamfer(fillet(end,segment_2),segment_1)",
            Some("chamfer(fillet(z+,x+),y-)"),
        ),
        ("end+cut.end", None),
        ("segment_9", None),
        ("cut_4.end", None),
        ("side", None),
    ] {
        assert_eq!(block.face_of_label(label).as_deref(), expected, "{label}");
        // The label decides alone: a face it does not name is not taken for one it lies by.
        assert_eq!(
            name(&block, &[[400.0, 100.0, 5.0]], [1.0, 0.0, 0.0], Some(label)).as_deref(),
            expected
        );
        if let Some(name) = expected {
            assert_eq!(block.exact_face_label(name).as_deref(), Ok(label));
        }
    }
}

/// A step half a millimetre deep faces the way the side beside it does, and is another face.
#[test]
fn a_face_beside_a_side_is_not_taken_for_it() {
    let block = part(
        "b = box(\"b\", (400, 300, 18))\n\
         subtract(b, box(\"t\", (0.5, 300, 5), at=(399.5, 0, 13)), name = \"step\")\n",
        "b",
    );
    let wall = |x: f64, z: [f64; 2]| {
        let corners = [[x, 0.0, z[0]], [x, 300.0, z[0]], [x, 300.0, z[1]]];
        name(&block, &corners, [1.0, 0.0, 0.0], None)
    };
    assert_eq!(wall(400.0, [0.0, 13.0]).as_deref(), Some("x+"));
    assert_eq!(wall(399.5, [13.0, 18.0]).as_deref(), Some("step.x-"));
    assert_eq!(wall(399.7, [13.0, 18.0]), None);
}

/// The front of a part and of the block joined onto it are one face, and neither name is its own;
/// the kernel does not find it by one of them.
#[test]
fn a_face_joined_of_two_bodies_has_no_name() {
    let joined = part(
        "b = box(\"b\", (100, 60, 20))\n\
         union(b, box(\"t\", (40, 60, 20), at=(0, 0, 20)), name = \"join\")\n",
        "b",
    );
    let front = |corners: &[[f64; 3]]| name(&joined, corners, [0.0, -1.0, 0.0], None);
    let step = [
        [0.0, 0.0, 0.0],
        [100.0, 0.0, 0.0],
        [100.0, 0.0, 20.0],
        [40.0, 0.0, 20.0],
        [40.0, 0.0, 40.0],
        [0.0, 0.0, 40.0],
    ];
    assert_eq!(front(&step), None);
    assert_eq!(front(&step[..3]).as_deref(), Some("y-"));
    assert_eq!(front(&step[3..5]).as_deref(), Some("join.y-"));
}

#[test]
fn a_revolved_face_is_found_from_its_radius() {
    let seat = part(
        "seat = revolve(\"seat\", profile = [[\"bottom\", [0, 0], [150, 0]], [\"rim\", [150, 0], [150, 20]], \
         [\"top\", [150, 20], [0, 20]], [\"axis\", [0, 20], [0, 0]]], axis = [(0, 0), (0, 1)])\n",
        "seat",
    );
    let rim = name(
        &seat,
        &[[150.0 / 2f64.sqrt(), 10.0, 150.0 / 2f64.sqrt()]],
        [0.7, 0.0, 0.7],
        None,
    );
    assert_eq!(rim.as_deref(), Some("rim"));
    assert_eq!(
        name(&seat, &[[40.0, 20.0, -30.0]], [0.0, 1.0, 0.0], None).as_deref(),
        Some("top")
    );
}

/// A long board with a thousand holes closer to each other than the slack of its outline.
fn drilled_board() -> Part {
    let source = r#"
b = box("b", (2000, 1000, 20))
for i in range(1000):
    hole(b, "z+", at=(10 + (i % 100) * 19, 10 + (i // 100) * 45), diameter=5, depth=10, id="h%d" % i)
"#;
    let (evaluated, _) = run("b.star", source, &Default::default()).expect("runs");
    evaluated.model.part("b").unwrap().clone()
}

/// A side and the top of [`drilled_board`] are its own, the floor of a hole is that hole's.
fn assert_the_hole_is_told(part: &Part) {
    let sample = |corners: [[f64; 3]; 3], point, normal| FaceSample {
        corners: corners.to_vec(),
        point,
        normal,
        label: None,
    };
    let side = [[0.0, 0.0, 0.0], [0.0, 1000.0, 0.0], [0.0, 1000.0, 20.0]];
    let top = [
        [0.0, 0.0, 20.0],
        [2000.0, 0.0, 20.0],
        [2000.0, 1000.0, 20.0],
    ];
    let floor = [[31.5, 10.0, 10.0], [29.0, 12.5, 10.0], [26.5, 10.0, 10.0]];
    let faces = [
        sample(side, [0.0, 500.0, 10.0], [-1.0, 0.0, 0.0]),
        sample(top, [500.0, 300.0, 20.0], [0.0, 0.0, 1.0]),
        sample(floor, [29.0, 10.0, 10.0], [0.0, 0.0, 1.0]),
    ];
    let told = part.with_features_told();
    let features = told.face_features(&faces, true).into_iter();
    let features = features.map(|feature| {
        let feature = feature?;
        Some((feature.name.as_str(), feature.feature_kind()?))
    });
    assert_eq!(
        features.collect::<Vec<_>>(),
        [None, None, Some(("h1", FeatureKind::Hole))]
    );
}

#[test]
fn a_hole_among_a_thousand_of_a_long_board_is_told() {
    assert_the_hole_is_told(&drilled_board());
}

/// A click does not wait for the outline of the board with every hole cut out of it.
#[test]
#[ignore = "time budget, run in the nightly release perf_ step"]
fn perf_a_hole_among_a_thousand_is_told_at_once() {
    let board = drilled_board();
    let started = std::time::Instant::now();
    assert_the_hole_is_told(&board);
    let took = started.elapsed();
    assert!(took.as_secs_f64() < 1.0, "{took:?}");
}
