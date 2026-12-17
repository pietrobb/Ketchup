use ketchup_model::assembly_ground_contact::{
    AssemblyContactPoint, AssemblyContactState, AssemblyContactSurface, AssemblyGroundContact,
    AssemblyGroundContactId,
};
use ketchup_model::document::{
    CanonicalCommand, CanonicalError, CommandBatch, DefinitionId, DocumentStore, InstancePath,
    OccurrenceId, Transform,
};
use ketchup_model::{persistence, state_view::encode_semantic_state};

const DEFINITION: DefinitionId = DefinitionId(1);
const FRAME: OccurrenceId = OccurrenceId(10);
const WHEEL: OccurrenceId = OccurrenceId(11);
const GATE: OccurrenceId = OccurrenceId(12);
const CONTACT: AssemblyGroundContactId = AssemblyGroundContactId(700);

fn occurrence(id: OccurrenceId) -> CanonicalCommand {
    CanonicalCommand::CreateOccurrence {
        id,
        definition_id: DEFINITION,
        name: format!("part-{}", id.0),
        transform: Transform::from_translation(id.0 as f64 * 10.0, 0.0, 0.0).unwrap(),
        parent: None,
        tags: Default::default(),
        visible: true,
    }
}

fn three_parts() -> DocumentStore {
    let mut document = DocumentStore::new();
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateDefinition {
                id: DEFINITION,
                name: "Spreader".into(),
            },
            occurrence(FRAME),
            occurrence(WHEEL),
            occurrence(GATE),
        ]))
        .unwrap();
    document
}

/// A 10 % slope rising along +X: the plane through the origin whose normal leans back
/// against the climb.
fn ten_percent_slope() -> AssemblyContactSurface {
    AssemblyContactSurface::Ground {
        point_mm: [0.0, 0.0, 0.0],
        normal: [-0.1, 0.0, 1.0],
    }
}

/// The spreader's ground wheel: 200 mm radius, a tyre of 150 N/mm, μ = 0.6.
fn ground_wheel(surface: AssemblyContactSurface) -> AssemblyGroundContact {
    AssemblyGroundContact::new(
        CONTACT,
        AssemblyContactPoint::on_occurrence(WHEEL, [0.0, 0.0, 0.0]),
        200.0,
        150.0,
        0.6,
        surface,
    )
}

/// The brush pressing on the gate under the hopper: part on part, a brush is a foot
/// (radius 0) with a soft bristle stiffness.
fn brush_on_gate() -> AssemblyGroundContact {
    AssemblyGroundContact::new(
        CONTACT,
        AssemblyContactPoint::on_occurrence(FRAME, [0.0, 40.0, -15.0]),
        0.0,
        2.0,
        0.35,
        AssemblyContactSurface::Part {
            instance_path: InstancePath::root(GATE),
            local_point_mm: [0.0, 0.0, 5.0],
            local_normal: [0.0, 0.0, 1.0],
        },
    )
}

fn create(
    document: &mut DocumentStore,
    contact: AssemblyGroundContact,
) -> Result<(), CanonicalError> {
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::CreateAssemblyGroundContact(contact),
        ]))
        .map(|_| ())
}

fn close(left: f64, right: f64) -> bool {
    (left - right).abs() <= 1.0e-9 * left.abs().max(right.abs()).max(1.0)
}

#[test]
fn a_wheel_on_a_slope_and_a_brush_on_a_gate_round_trip() {
    for contact in [ground_wheel(ten_percent_slope()), brush_on_gate()] {
        let mut document = three_parts();
        let without_contact = document.current().canonical_digest();
        create(&mut document, contact.clone()).unwrap();

        let committed = document.current();
        assert_ne!(committed.canonical_digest(), without_contact);
        assert_eq!(committed.assembly_ground_contact(CONTACT), Some(&contact));

        let saved = persistence::save(&committed);
        // A Kečup that writes 133 would drop the contact, so it must refuse the file.
        assert_eq!(u16::from_le_bytes([saved[10], saved[11]]), 134);
        let reopened = persistence::load(&saved).unwrap();
        assert_eq!(
            reopened.snapshot().canonical_digest(),
            committed.canonical_digest()
        );
        assert_eq!(
            encode_semantic_state(&reopened.snapshot()).complete(),
            encode_semantic_state(&committed).complete()
        );
        assert_eq!(
            reopened.snapshot().assembly_ground_contact(CONTACT),
            Some(&contact)
        );

        document.undo().unwrap();
        assert_eq!(document.current().assembly_ground_contacts().count(), 0);
        assert_eq!(document.current().canonical_digest(), without_contact);
    }
}

#[test]
fn a_document_without_contacts_saves_no_contact_field() {
    let bytes = persistence::save(&three_parts().current());
    assert!(u16::from_le_bytes([bytes[10], bytes[11]]) < 134);
    let field = b"assembly_ground_contacts";
    assert!(!bytes.windows(field.len()).any(|window| window == field));
}

#[test]
fn the_tyre_only_pushes_so_a_wheel_above_the_ground_lifts_off() {
    let wheel = ground_wheel(AssemblyContactSurface::Ground {
        point_mm: [0.0, 0.0, 0.0],
        normal: [0.0, 0.0, 1.0],
    });
    let floor = wheel.surface().plane_in_world().unwrap();
    // Axle 198 mm above the floor: the 200 mm tyre is squeezed by 2 mm.
    let squeezed = wheel.penetration_mm([500.0, 30.0, 198.0], floor).unwrap();
    assert!(close(squeezed, 2.0));
    assert!(close(wheel.normal_force_n(squeezed), 300.0));
    // Axle 201 mm up: 1 mm of air, and the ground cannot pull the wheel down.
    let lifted = wheel.penetration_mm([500.0, 30.0, 201.0], floor).unwrap();
    assert!(close(lifted, -1.0));
    assert_eq!(wheel.normal_force_n(lifted), 0.0);

    // On the slope the depth is measured square to the slope, not vertically.
    let slope = ground_wheel(ten_percent_slope());
    let plane = slope.surface().plane_in_world().unwrap();
    let height_square_to_slope = 200.0 * 1.01_f64.sqrt();
    let on_the_slope = slope
        .penetration_mm([1000.0, 0.0, 100.0 + height_square_to_slope], plane)
        .unwrap();
    assert!(close(on_the_slope, 0.0), "{on_the_slope}");
}

#[test]
fn friction_holds_up_to_mu_times_the_normal_force_then_the_wheel_slips() {
    let wheel = ground_wheel(AssemblyContactSurface::Ground {
        point_mm: [0.0, 0.0, 0.0],
        normal: [0.0, 0.0, 1.0],
    });
    let normal = [0.0, 0.0, 1.0];

    // 1000 N down and 400 N of drive: μN = 600 N, so it holds.
    let grips = wheel.resolve_load([400.0, 0.0, -1000.0], normal).unwrap();
    assert_eq!(grips.state, AssemblyContactState::Sticks);
    assert!(close(grips.normal_n, 1000.0));
    assert!(close(grips.tangential_n, 400.0));
    assert!(close(grips.friction_limit_n, 600.0));

    // 700 N of drive is more than 600 N: it slips and passes only the limit.
    let slips = wheel.resolve_load([0.0, -700.0, -1000.0], normal).unwrap();
    assert_eq!(slips.state, AssemblyContactState::Slips);
    assert!(close(slips.tangential_n, 600.0));
    assert!(close(slips.tangential_demand_n, 700.0));

    // A load pulling the wheel off the ground: no normal force, no friction.
    let lifted = wheel.resolve_load([50.0, 0.0, 20.0], normal).unwrap();
    assert_eq!(lifted.state, AssemblyContactState::LiftedOff);
    assert_eq!(lifted.normal_n, 0.0);
    assert_eq!(lifted.tangential_n, 0.0);

    assert!(wheel.resolve_load([0.0, 0.0, -1.0], [0.0; 3]).is_none());
}

#[test]
fn a_parked_cart_holds_on_a_ten_percent_slope_only_with_enough_friction() {
    // A weight resting on the slope: the downhill share is tan θ = 0.1 of the share
    // pressing into it, so μ = 0.6 holds and μ = 0.08 slides.
    let weight = [0.0, 0.0, -1000.0];
    let slope = ground_wheel(ten_percent_slope());
    let plane = slope.surface().plane_in_world().unwrap();
    let held = slope.resolve_load(weight, plane.normal).unwrap();
    assert_eq!(held.state, AssemblyContactState::Sticks);
    assert!(close(held.tangential_n / held.normal_n, 0.1));
    assert!(close(held.normal_n, 1000.0 / 1.01_f64.sqrt()));

    let icy = AssemblyGroundContact::new(
        CONTACT,
        AssemblyContactPoint::on_occurrence(WHEEL, [0.0; 3]),
        200.0,
        150.0,
        0.08,
        ten_percent_slope(),
    );
    assert_eq!(
        icy.resolve_load(weight, plane.normal).unwrap().state,
        AssemblyContactState::Slips
    );
}

#[test]
fn impossible_contacts_are_refused_without_changing_the_document() {
    let mut document = three_parts();
    let before = document.current().canonical_digest();
    let wheel_point = AssemblyContactPoint::on_occurrence(WHEEL, [0.0; 3]);
    let floor = AssemblyContactSurface::Ground {
        point_mm: [0.0; 3],
        normal: [0.0, 0.0, 1.0],
    };
    let contact = |radius, stiffness, mu, surface| {
        AssemblyGroundContact::new(CONTACT, wheel_point.clone(), radius, stiffness, mu, surface)
    };
    let cases = [
        contact(200.0, 0.0, 0.6, floor.clone()),
        contact(200.0, 150.0, -0.1, floor.clone()),
        contact(200.0, 150.0, f64::NAN, floor.clone()),
        contact(-1.0, 150.0, 0.6, floor.clone()),
        contact(f64::INFINITY, 150.0, 0.6, floor.clone()),
        contact(
            200.0,
            150.0,
            0.6,
            AssemblyContactSurface::Ground {
                point_mm: [0.0; 3],
                normal: [0.0; 3],
            },
        ),
        // A wheel rolling on its own part.
        contact(
            200.0,
            150.0,
            0.6,
            AssemblyContactSurface::Part {
                instance_path: InstancePath::root(WHEEL),
                local_point_mm: [0.0; 3],
                local_normal: [0.0, 0.0, 1.0],
            },
        ),
    ];
    for case in cases {
        assert_eq!(
            create(&mut document, case.clone()),
            Err(CanonicalError::InvalidAssemblyGroundContact(CONTACT)),
            "{case:?}"
        );
        assert_eq!(document.current().canonical_digest(), before);
    }

    let on_missing_part = AssemblyGroundContact::new(
        CONTACT,
        AssemblyContactPoint::on_occurrence(OccurrenceId(99), [0.0; 3]),
        200.0,
        150.0,
        0.6,
        floor,
    );
    assert_eq!(
        create(&mut document, on_missing_part),
        Err(CanonicalError::InvalidInstancePath)
    );
    assert_eq!(document.current().canonical_digest(), before);
}

#[test]
fn a_contact_is_updated_and_deleted_and_keeps_its_parts_from_being_deleted() {
    let mut document = three_parts();
    create(&mut document, brush_on_gate()).unwrap();
    assert_eq!(
        create(&mut document, brush_on_gate()),
        Err(CanonicalError::AssemblyGroundContactAlreadyExists(CONTACT))
    );

    let rougher = AssemblyGroundContact::new(
        CONTACT,
        AssemblyContactPoint::on_occurrence(FRAME, [0.0, 40.0, -15.0]),
        0.0,
        2.0,
        0.5,
        brush_on_gate().surface().clone(),
    );
    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::UpdateAssemblyGroundContact(rougher),
        ]))
        .unwrap();
    let stored = document.current().assembly_ground_contact(CONTACT).cloned();
    assert_eq!(stored.unwrap().friction_coefficient(), 0.5);

    let before = document.current().canonical_digest();
    for part in [FRAME, GATE] {
        assert!(
            document
                .apply_batch(&CommandBatch::new(vec![
                    CanonicalCommand::DeleteOccurrence { id: part }
                ]))
                .is_err()
        );
        assert_eq!(document.current().canonical_digest(), before);
    }

    document
        .apply_batch(&CommandBatch::new(vec![
            CanonicalCommand::DeleteAssemblyGroundContact { id: CONTACT },
            CanonicalCommand::DeleteOccurrence { id: GATE },
        ]))
        .unwrap();
    assert_eq!(document.current().assembly_ground_contacts().count(), 0);
    assert_eq!(
        document
            .apply_batch(&CommandBatch::new(vec![
                CanonicalCommand::DeleteAssemblyGroundContact { id: CONTACT }
            ]))
            .map(|_| ()),
        Err(CanonicalError::AssemblyGroundContactNotFound(CONTACT))
    );
}
