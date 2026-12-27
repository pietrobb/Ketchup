use ketchup_assistant::request_invalid::{AssistantRequestInvalid, AssistantRequestProblem};
use ketchup_assistant::sidecar::{
    AssistantAxisSpec, AssistantCadBodyFeature, AssistantCadBooleanOperation,
    AssistantCadChamferMode, AssistantCadDeletePolicy, AssistantCadEditOperation,
    AssistantCadEditProgram, AssistantCadEntitySelector, AssistantCadFeatureReference,
    AssistantCadLoftContinuity, AssistantCadLoftSection, AssistantCadPartFeature,
    AssistantCadProgramFeatureOutput, AssistantCadProgramFeatureReference, AssistantCadRotation,
    AssistantCadShellDirection, AssistantCadSurfaceBodySource, AssistantCadSurfaceSeam,
    AssistantHelixHandedness, AssistantHelixParameters, AssistantPatternDirection,
    AssistantPrincipalPlane, AssistantRejectionDiagnostic, AssistantRejectionPhase,
    AssistantSketchConstraint, AssistantSketchEntity, AssistantSketchPointKind,
    AssistantSketchPointRef, AssistantSketchProfileCopy, AssistantSpatialPathSegment,
    AssistantWorkplaneSpec,
};

/// The field a refused CAD body feature names; each check names its field and
/// rule instead of answering "CAD body feature is invalid" (R1120ac-EXA-902).
fn refused_field(result: Result<(), AssistantRequestInvalid>) -> String {
    let error = result.unwrap_err();
    assert_eq!(error.subject(), "CAD body feature", "{error}");
    assert!(
        matches!(
            error.problem(),
            AssistantRequestProblem::Violates(_) | AssistantRequestProblem::ExceedsLimit(_)
        ),
        "{error}"
    );
    error.item_name().unwrap().to_owned()
}

#[test]
fn shared_axis_two_points_matches_origin_direction_and_rejects_invalid_inputs() {
    let parameters = |axis| AssistantHelixParameters {
        axis,
        radius_mm: 7.0,
        pitch_mm: 4.5,
        turns: 2.25,
        start_angle_degrees: 37.0,
        handedness: AssistantHelixHandedness::Left,
    };
    let origin_direction = parameters(AssistantAxisSpec::OriginDirection {
        origin_mm: [4.0, -3.0, 2.0],
        direction: [1.0, 2.0, 3.0],
    });
    let two_points = parameters(AssistantAxisSpec::TwoPoints {
        start_mm: [4.0, -3.0, 2.0],
        end_mm: [5.0, -1.0, 5.0],
    });

    assert_eq!(
        two_points.spatial_path_segments().unwrap(),
        origin_direction.spatial_path_segments().unwrap()
    );
    assert_eq!(
        serde_json::to_value(two_points).unwrap()["axis"]["type"],
        "two_points"
    );
    assert!(
        AssistantAxisSpec::TwoPoints {
            start_mm: [1.0, 2.0, 3.0],
            end_mm: [1.0, 2.0, 3.0],
        }
        .origin_and_direction()
        .is_err()
    );
    assert!(
        AssistantAxisSpec::TwoPoints {
            start_mm: [0.0; 3],
            end_mm: [1.0e12, 0.0, 0.0],
        }
        .origin_and_direction()
        .is_err()
    );
}

#[test]
fn shared_axis_edge_reference_is_strict_and_requires_document_resolution() {
    let edge_reference_id = "a".repeat(64);
    let axis: AssistantAxisSpec = serde_json::from_value(serde_json::json!({
        "type": "edge",
        "edge_reference_id": edge_reference_id,
    }))
    .unwrap();
    assert_eq!(
        serde_json::to_value(&axis).unwrap(),
        serde_json::json!({"type":"edge","edge_reference_id":"a".repeat(64)})
    );
    assert!(axis.origin_and_direction().is_err());

    let program = |edge_reference_id| AssistantCadEditProgram {
        operations: vec![AssistantCadEditOperation::CreateHelix {
            name: "Referenced edge axis".into(),
            parameters: AssistantHelixParameters {
                axis: AssistantAxisSpec::Edge {
                    edge_reference_id,
                    instance_path: None,
                },
                ..AssistantHelixParameters::default()
            },
            profile: Vec::new(),
        }],
    };
    assert!(program("b".repeat(64)).validate().is_ok());
    assert!(program("b".repeat(63)).validate().is_err());
    assert!(program("z".repeat(64)).validate().is_err());
}

#[test]
fn cad_edit_program_contract_is_typed_strict_and_round_trips() {
    let explicit = AssistantCadEntitySelector::Occurrences {
        occurrence_ids: vec![7, 9],
    };
    let program = AssistantCadEditProgram {
        operations: vec![
            AssistantCadEditOperation::Delete {
                selector: explicit.clone(),
                dependency_policy: AssistantCadDeletePolicy::RemoveReferences,
            },
            AssistantCadEditOperation::Transform {
                selector: AssistantCadEntitySelector::CurrentSelection {},
                translation_mm: [10.0, -2.0, 5.0],
                rotation: Some(AssistantCadRotation {
                    pivot_mm: [1.0, 2.0, 3.0],
                    axis: [1.0, 1.0, 0.0],
                    angle_degrees: 45.0,
                }),
            },
            AssistantCadEditOperation::Copy {
                selector: explicit.clone(),
                translation_mm: [25.0, 0.0, 0.0],
            },
            AssistantCadEditOperation::LinearPattern {
                selector: explicit.clone(),
                instances: 4,
                step_mm: [0.0, 20.0, 0.0],
                secondary: None,
            },
            AssistantCadEditOperation::Mirror {
                selector: explicit,
                plane_origin_mm: [0.0, 0.0, 0.0],
                plane_normal: [1.0, 0.0, 0.0],
            },
        ],
    };

    assert_eq!(program.validate(), Ok(()));
    let serialized = serde_json::to_value(&program).unwrap();
    assert_eq!(serialized["operations"][0]["operation"], "delete");
    assert_eq!(
        serialized["operations"][0]["dependency_policy"],
        "remove_references"
    );
    assert_eq!(
        serialized["operations"][1]["selector"]["type"],
        "current_selection"
    );
    assert_eq!(serialized["operations"][3]["operation"], "linear_pattern");
    assert_eq!(serialized["operations"][4]["operation"], "mirror");
    assert_eq!(
        serde_json::from_value::<AssistantCadEditProgram>(serialized).unwrap(),
        program
    );

    let unknown = serde_json::json!({
        "operations": [{
            "operation": "copy",
            "selector": {"type": "occurrences", "occurrence_ids": [7]},
            "translation_mm": [1.0, 0.0, 0.0],
            "shell_command": "bypass"
        }]
    });
    assert!(serde_json::from_value::<AssistantCadEditProgram>(unknown).is_err());
    let polluted_selection = serde_json::json!({
        "operations": [{
            "operation": "delete",
            "selector": {"type": "current_selection", "occurrence_ids": [7]},
            "dependency_policy": "reject_if_referenced"
        }]
    });
    assert!(serde_json::from_value::<AssistantCadEditProgram>(polluted_selection).is_err());
}

#[test]
fn cad_edit_sketch_contract_is_typed_strict_and_round_trips() {
    let program = AssistantCadEditProgram {
        operations: vec![
            AssistantCadEditOperation::CreateSketch {
                definition_id: 1.into(),
                name: "Mixed sketch".to_owned(),
                workplane: AssistantWorkplaneSpec::Principal {
                    plane: AssistantPrincipalPlane::Xy,
                },
                entities: vec![
                    AssistantSketchEntity::Line {
                        id: 1,
                        start_mm: [-10.0, 0.0],
                        end_mm: [10.0, 0.0],
                    },
                    AssistantSketchEntity::Arc {
                        id: 2,
                        start_mm: [10.0, 0.0],
                        end_mm: [-10.0, 0.0],
                        center_mm: [0.0, 0.0],
                        clockwise: false,
                    },
                    AssistantSketchEntity::Circle {
                        id: 3,
                        center_mm: [20.0, 0.0],
                        radius_mm: 5.0,
                    },
                    AssistantSketchEntity::Ellipse {
                        segment_ids: [5, 6, 7, 8],
                        center_mm: [20.0, 20.0],
                        radius_x_mm: 8.0,
                        radius_y_mm: 4.0,
                        rotation_degrees: 30.0,
                        maximum_deviation_mm: 0.003,
                    },
                    AssistantSketchEntity::CubicBezier {
                        id: 4,
                        start_mm: [30.0, 0.0],
                        control_1_mm: [35.0, 10.0],
                        control_2_mm: [45.0, 10.0],
                        end_mm: [50.0, 0.0],
                    },
                    AssistantSketchEntity::RoundedRectangle {
                        segment_ids: [9, 10, 11, 12, 13, 14, 15, 16],
                        center_mm: [-20.0, 20.0],
                        width_mm: 18.0,
                        height_mm: 12.0,
                        corner_radius_mm: 3.0,
                        rotation_degrees: 15.0,
                    },
                ],
                constraints: vec![
                    AssistantSketchConstraint::Horizontal {
                        id: 1,
                        entity_id: 1,
                    },
                    AssistantSketchConstraint::Radius {
                        id: 2,
                        entity_id: 3,
                        value_mm: 5.0,
                    },
                    AssistantSketchConstraint::FixedPoint {
                        id: 3,
                        point: AssistantSketchPointRef {
                            entity_id: 1,
                            point: AssistantSketchPointKind::Start,
                        },
                        position_mm: [-10.0, 0.0],
                    },
                    AssistantSketchConstraint::FixedPoint {
                        id: 4,
                        point: AssistantSketchPointRef {
                            entity_id: 4,
                            point: AssistantSketchPointKind::Control1,
                        },
                        position_mm: [35.0, 10.0],
                    },
                ],
            },
            AssistantCadEditOperation::SetDimension {
                feature_id: 12,
                constraint_id: Some(2),
                value_mm: 7.5,
            },
        ],
    };

    assert_eq!(program.validate(), Ok(()));
    let serialized = serde_json::to_value(&program).unwrap();
    assert_eq!(serialized["operations"][0]["operation"], "create_sketch");
    assert_eq!(serialized["operations"][0]["workplane"]["plane"], "xy");
    assert_eq!(serialized["operations"][0]["entities"][1]["type"], "arc");
    assert_eq!(
        serialized["operations"][0]["entities"][3]["type"],
        "ellipse"
    );
    assert_eq!(
        serialized["operations"][0]["entities"][4]["type"],
        "cubic_bezier"
    );
    assert_eq!(
        serialized["operations"][0]["entities"][5]["type"],
        "rounded_rectangle"
    );
    assert_eq!(
        serialized["operations"][0]["constraints"][3]["point"]["point"],
        "control1"
    );
    assert_eq!(serialized["operations"][1]["operation"], "set_dimension");
    assert_eq!(
        serde_json::from_value::<AssistantCadEditProgram>(serialized).unwrap(),
        program
    );

    let unknown_entity_field = serde_json::json!({
        "operations": [{
            "operation": "create_sketch",
            "definition_id": 1,
            "name": "Rejected",
            "workplane": {"type": "principal", "plane": "xy"},
            "entities": [{
                "type": "circle",
                "id": 1,
                "center_mm": [0.0, 0.0],
                "radius_mm": 5.0,
                "script": "bypass"
            }],
            "constraints": []
        }]
    });
    assert!(serde_json::from_value::<AssistantCadEditProgram>(unknown_entity_field).is_err());

    let colliding_ellipse = AssistantCadEditProgram {
        operations: vec![AssistantCadEditOperation::CreateSketch {
            definition_id: 1.into(),
            name: "Rejected ellipse".to_owned(),
            workplane: AssistantWorkplaneSpec::Principal {
                plane: AssistantPrincipalPlane::Xy,
            },
            entities: vec![AssistantSketchEntity::Ellipse {
                segment_ids: [1, 1, 2, 3],
                center_mm: [0.0, 0.0],
                radius_x_mm: 8.0,
                radius_y_mm: 4.0,
                rotation_degrees: 0.0,
                maximum_deviation_mm: 0.003,
            }],
            constraints: Vec::new(),
        }],
    };
    assert!(colliding_ellipse.validate().is_err());

    let oversized_rounding = AssistantCadEditProgram {
        operations: vec![AssistantCadEditOperation::CreateSketch {
            definition_id: 1.into(),
            name: "Rejected rounded rectangle".to_owned(),
            workplane: AssistantWorkplaneSpec::Principal {
                plane: AssistantPrincipalPlane::Xy,
            },
            entities: vec![AssistantSketchEntity::RoundedRectangle {
                segment_ids: [1, 2, 3, 4, 5, 6, 7, 8],
                center_mm: [0.0, 0.0],
                width_mm: 20.0,
                height_mm: 10.0,
                corner_radius_mm: 5.0,
                rotation_degrees: 0.0,
            }],
            constraints: Vec::new(),
        }],
    };
    assert!(oversized_rounding.validate().is_err());
}

#[test]
fn profile_copies_are_bounded_typed_and_do_not_repeat_source_points() {
    let source = AssistantSketchEntity::RoundedRectangle {
        segment_ids: [1, 2, 3, 4, 5, 6, 7, 8],
        center_mm: [0.0, 0.0],
        width_mm: 20.0,
        height_mm: 12.0,
        corner_radius_mm: 2.0,
        rotation_degrees: 0.0,
    };
    let copy =
        |entity_ids, translation_mm, rotation_degrees, uniform_scale| AssistantSketchProfileCopy {
            entity_ids,
            translation_mm,
            rotation_degrees,
            uniform_scale,
        };
    let program = AssistantCadEditProgram {
        operations: vec![AssistantCadEditOperation::CreateSketch {
            definition_id: 1.into(),
            name: "Two transformed profiles".to_owned(),
            workplane: AssistantWorkplaneSpec::Principal {
                plane: AssistantPrincipalPlane::Xy,
            },
            entities: vec![AssistantSketchEntity::ProfileCopies {
                source_entities: vec![source.clone()],
                copies: vec![
                    copy((11..=18).collect(), [-15.0, 4.0], 20.0, 1.0),
                    copy((21..=28).collect(), [18.0, -6.0], -35.0, 0.65),
                ],
            }],
            constraints: Vec::new(),
        }],
    };

    assert_eq!(program.validate(), Ok(()));
    let serialized = serde_json::to_value(&program).unwrap();
    assert_eq!(
        serialized["operations"][0]["entities"][0]["type"],
        "profile_copies"
    );
    assert_eq!(
        serde_json::from_value::<AssistantCadEditProgram>(serialized).unwrap(),
        program
    );

    let mismatched_ids = AssistantCadEditProgram {
        operations: vec![AssistantCadEditOperation::CreateSketch {
            definition_id: 1.into(),
            name: "Rejected profile copy".to_owned(),
            workplane: AssistantWorkplaneSpec::Principal {
                plane: AssistantPrincipalPlane::Xy,
            },
            entities: vec![AssistantSketchEntity::ProfileCopies {
                source_entities: vec![source],
                copies: vec![copy(vec![11, 12], [0.0, 0.0], 0.0, 1.0)],
            }],
            constraints: Vec::new(),
        }],
    };
    assert!(mismatched_ids.validate().is_err());
}

#[test]
fn cad_edit_full_sketch_constraint_vocabulary_is_typed_and_round_trips() {
    let point = |entity_id, point| AssistantSketchPointRef { entity_id, point };
    let constraints = vec![
        AssistantSketchConstraint::Parallel {
            id: 1,
            a_entity_id: 1,
            b_entity_id: 2,
        },
        AssistantSketchConstraint::Perpendicular {
            id: 2,
            a_entity_id: 3,
            b_entity_id: 4,
        },
        AssistantSketchConstraint::Tangent {
            id: 3,
            a_entity_id: 5,
            b_entity_id: 6,
        },
        AssistantSketchConstraint::Angle {
            id: 4,
            a_entity_id: 7,
            b_entity_id: 8,
            angle_degrees: 60.0,
        },
        AssistantSketchConstraint::Equal {
            id: 5,
            a_entity_id: 9,
            b_entity_id: 10,
        },
        AssistantSketchConstraint::Symmetric {
            id: 6,
            a: point(12, AssistantSketchPointKind::Start),
            b: point(13, AssistantSketchPointKind::Start),
            axis_entity_id: 11,
        },
        AssistantSketchConstraint::Concentric {
            id: 7,
            a_entity_id: 14,
            b_entity_id: 15,
        },
        AssistantSketchConstraint::Collinear {
            id: 8,
            a_entity_id: 16,
            b_entity_id: 17,
        },
        AssistantSketchConstraint::Midpoint {
            id: 9,
            point: point(19, AssistantSketchPointKind::Start),
            line_entity_id: 18,
        },
        AssistantSketchConstraint::PointOnCurve {
            id: 10,
            point: point(21, AssistantSketchPointKind::Start),
            curve_entity_id: 20,
        },
    ];
    let program = AssistantCadEditProgram {
        operations: vec![AssistantCadEditOperation::CreateSketch {
            definition_id: 1.into(),
            name: "General constraints".to_owned(),
            workplane: AssistantWorkplaneSpec::Principal {
                plane: AssistantPrincipalPlane::Xy,
            },
            entities: (1..=21)
                .map(|id| {
                    if [6, 14, 15, 20].contains(&id) {
                        AssistantSketchEntity::Circle {
                            id,
                            center_mm: [id as f64, 0.0],
                            radius_mm: 1.0,
                        }
                    } else {
                        AssistantSketchEntity::Line {
                            id,
                            start_mm: [id as f64, 0.0],
                            end_mm: [id as f64, 1.0],
                        }
                    }
                })
                .collect(),
            constraints,
        }],
    };

    assert_eq!(program.validate(), Ok(()));
    let serialized = serde_json::to_value(&program).unwrap();
    let constraint_json = serialized["operations"][0]["constraints"]
        .as_array()
        .unwrap();
    assert_eq!(constraint_json[0]["type"], "parallel");
    assert_eq!(constraint_json[9]["type"], "point_on_curve");
    assert_eq!(
        serde_json::from_value::<AssistantCadEditProgram>(serialized).unwrap(),
        program
    );

    let mut invalid_angle = program.clone();
    let AssistantCadEditOperation::CreateSketch { constraints, .. } =
        &mut invalid_angle.operations[0]
    else {
        unreachable!()
    };
    let AssistantSketchConstraint::Angle { angle_degrees, .. } = &mut constraints[3] else {
        unreachable!()
    };
    *angle_degrees = 180.0;
    assert!(invalid_angle.validate().is_err());

    let mut invalid_tangent = program.clone();
    let AssistantCadEditOperation::CreateSketch { constraints, .. } =
        &mut invalid_tangent.operations[0]
    else {
        unreachable!()
    };
    let AssistantSketchConstraint::Tangent { b_entity_id, .. } = &mut constraints[2] else {
        unreachable!()
    };
    *b_entity_id = 4;
    assert!(invalid_tangent.validate().is_err());

    let mut missing_reference = program;
    let AssistantCadEditOperation::CreateSketch { constraints, .. } =
        &mut missing_reference.operations[0]
    else {
        unreachable!()
    };
    let AssistantSketchConstraint::Midpoint { line_entity_id, .. } = &mut constraints[8] else {
        unreachable!()
    };
    *line_entity_id = 999;
    assert!(missing_reference.validate().is_err());
}

#[test]
fn cad_edit_part_contract_is_typed_bounded_and_round_trips() {
    let program = AssistantCadEditProgram {
        operations: vec![AssistantCadEditOperation::CreatePart {
            holes: Vec::new(),
            pockets: Vec::new(),
            name: "Editable prism".to_owned(),
            workplane: AssistantWorkplaneSpec::Principal {
                plane: AssistantPrincipalPlane::Xy,
            },
            entities: vec![AssistantSketchEntity::Circle {
                id: 1,
                center_mm: [0.0, 0.0],
                radius_mm: 12.0,
            }],
            constraints: vec![AssistantSketchConstraint::Radius {
                id: 1,
                entity_id: 1,
                value_mm: 12.0,
            }],
            feature: AssistantCadPartFeature::Extrusion { distance_mm: 30.0 },
            translation_mm: [5.0, 6.0, 7.0],
            rotation: Some(AssistantCadRotation {
                pivot_mm: [5.0, 6.0, 7.0],
                axis: [0.0, 1.0, 0.0],
                angle_degrees: 45.0,
            }),
        }],
    };

    assert_eq!(program.validate(), Ok(()));
    let serialized = serde_json::to_value(&program).unwrap();
    assert_eq!(serialized["operations"][0]["operation"], "create_part");
    assert_eq!(serialized["operations"][0]["feature"]["type"], "extrusion");
    assert_eq!(
        serde_json::from_value::<AssistantCadEditProgram>(serialized).unwrap(),
        program
    );

    let mut revolve = program.clone();
    let AssistantCadEditOperation::CreatePart { feature, .. } = &mut revolve.operations[0] else {
        unreachable!()
    };
    *feature = AssistantCadPartFeature::Revolve {
        axis: AssistantAxisSpec::TwoPoints {
            start_mm: [0.0, 0.0, 0.0],
            end_mm: [0.0, 1.0, 0.0],
        },
        angle_degrees: 275.0,
    };
    assert_eq!(revolve.validate(), Ok(()));
    let serialized = serde_json::to_value(&revolve).unwrap();
    assert_eq!(serialized["operations"][0]["feature"]["type"], "revolve");
    assert_eq!(
        serde_json::from_value::<AssistantCadEditProgram>(serialized).unwrap(),
        revolve
    );

    let mut invalid_feature = program.clone();
    let AssistantCadEditOperation::CreatePart { feature, .. } = &mut invalid_feature.operations[0]
    else {
        unreachable!()
    };
    *feature = AssistantCadPartFeature::Extrusion { distance_mm: 0.0 };
    assert_eq!(
        invalid_feature.validate(),
        Err(AssistantRequestInvalid::invalid("CAD part feature").at_operation(0))
    );

    let mut invalid_revolve = program;
    let AssistantCadEditOperation::CreatePart { feature, .. } = &mut invalid_revolve.operations[0]
    else {
        unreachable!()
    };
    *feature = AssistantCadPartFeature::Revolve {
        axis: AssistantAxisSpec::TwoPoints {
            start_mm: [1.0, 1.0, 0.0],
            end_mm: [1.0, 1.0, 0.0],
        },
        angle_degrees: 361.0,
    };
    assert_eq!(
        invalid_revolve.validate(),
        Err(AssistantRequestInvalid::invalid("CAD part feature").at_operation(0))
    );
}

#[test]
fn cad_edit_append_boolean_contract_is_strict_bounded_and_host_id_assigned() {
    let program = AssistantCadEditProgram {
        operations: vec![AssistantCadEditOperation::AppendFeature {
            definition_id: 7.into(),
            name: "Exact union".to_owned(),
            feature: AssistantCadBodyFeature::Boolean {
                operation: AssistantCadBooleanOperation::Union,
                target_feature_id: 11.into(),
                tool_feature_id: 12.into(),
            },
        }],
    };

    assert_eq!(program.validate(), Ok(()));
    let serialized = serde_json::to_value(&program).unwrap();
    assert_eq!(serialized["operations"][0]["operation"], "append_feature");
    assert_eq!(serialized["operations"][0]["feature"]["type"], "boolean");
    assert_eq!(serialized["operations"][0]["feature"]["operation"], "union");
    assert!(
        serialized["operations"][0]
            .get("output_feature_id")
            .is_none()
    );
    assert_eq!(
        serde_json::from_value::<AssistantCadEditProgram>(serialized).unwrap(),
        program
    );

    for rejected in [
        serde_json::json!({
            "operations": [{
                "operation": "append_feature",
                "definition_id": 7,
                "name": "Injected ID",
                "feature": {
                    "type": "boolean",
                    "operation": "cut",
                    "target_feature_id": 11,
                    "tool_feature_id": 12
                },
                "output_feature_id": 99
            }]
        }),
        serde_json::json!({
            "operations": [{
                "operation": "append_feature",
                "definition_id": 7,
                "name": "Unsupported split",
                "feature": {
                    "type": "boolean",
                    "operation": "split",
                    "target_feature_id": 11,
                    "tool_feature_id": 12
                }
            }]
        }),
    ] {
        assert!(serde_json::from_value::<AssistantCadEditProgram>(rejected).is_err());
    }

    let local_reference = serde_json::json!({
        "operations": [
            {
                "operation": "append_feature",
                "definition_id": 7,
                "name": "First result",
                "feature": {
                    "type": "boolean",
                    "operation": "union",
                    "target_feature_id": 11,
                    "tool_feature_id": 12
                }
            },
            {
                "operation": "append_feature",
                "definition_id": 7,
                "name": "Chained result",
                "feature": {
                    "type": "boolean",
                    "operation": "cut",
                    "target_feature_id": {
                        "operation_index": 0,
                        "output": "body_feature"
                    },
                    "tool_feature_id": 13
                }
            }
        ]
    });
    let local_program =
        serde_json::from_value::<AssistantCadEditProgram>(local_reference.clone()).unwrap();
    assert_eq!(local_program.validate(), Ok(()));
    assert_eq!(
        serde_json::to_value(local_program).unwrap(),
        local_reference
    );

    let typed_pocket = serde_json::json!({
        "operations": [
            {
                "operation": "create_part",
                "name": "Wall",
                "workplane": {"type": "principal", "plane": "xy"},
                "entities": [{"type": "circle", "id": 1, "center_mm": [0, 0], "radius_mm": 10}],
                "constraints": [],
                "feature": {"type": "extrusion", "distance_mm": 20},
                "translation_mm": [0, 0, 0]
            },
            {
                "operation": "create_sketch",
                "definition_id": {"operation_index": 0, "output": "definition"},
                "name": "Opening profile",
                "workplane": {"type": "principal", "plane": "xy"},
                "entities": [{"type": "circle", "id": 1, "center_mm": [0, 0], "radius_mm": 4}],
                "constraints": []
            },
            {
                "operation": "append_feature",
                "definition_id": {"operation_index": 0, "output": "definition"},
                "name": "Opening",
                "feature": { "type": "pocket", "target_feature_id": {"operation_index": 0, "output": "body_feature"}, "profile_feature_id": {"operation_index": 1, "output": "sketch_feature"}, "depth_mm": 5 }
            }
        ]
    });
    let typed_program =
        serde_json::from_value::<AssistantCadEditProgram>(typed_pocket.clone()).unwrap();
    assert_eq!(typed_program.validate(), Ok(()));
    let serialized = serde_json::to_value(typed_program).unwrap();
    let reparsed = serde_json::from_value::<AssistantCadEditProgram>(serialized.clone()).unwrap();
    assert_eq!(serde_json::to_value(reparsed).unwrap(), serialized);

    for invalid_reference in [
        serde_json::json!({"operation_index": 1, "output": "body_feature"}),
        serde_json::json!({"operation_index": 2, "output": "body_feature"}),
        serde_json::json!({"operation_index": 0, "output": "body_feature", "feature_id": 99}),
    ] {
        let invalid = serde_json::json!({
            "operations": [
                {
                    "operation": "set_dimension",
                    "feature_id": 11,
                    "constraint_id": null,
                    "value_mm": 8
                },
                {
                    "operation": "append_feature",
                    "definition_id": 7,
                    "name": "Invalid chained result",
                    "feature": {
                        "type": "boolean",
                        "operation": "cut",
                        "target_feature_id": invalid_reference,
                        "tool_feature_id": 13
                    }
                }
            ]
        });
        if let Ok(program) = serde_json::from_value::<AssistantCadEditProgram>(invalid) {
            assert!(program.validate().is_err());
        }
    }

    let planar_output = serde_json::json!({
        "operations": [
            {
                "operation": "append_feature",
                "definition_id": 7,
                "name": "Planar result",
                "feature": {
                    "type": "planar_offset",
                    "profile_feature_id": 11,
                    "distance_mm": 1
                }
            },
            {
                "operation": "append_feature",
                "definition_id": 7,
                "name": "Invalid body reference",
                "feature": {
                    "type": "boolean",
                    "operation": "cut",
                    "target_feature_id": 12,
                    "tool_feature_id": {
                        "operation_index": 0,
                        "output": "body_feature"
                    }
                }
            }
        ]
    });
    assert!(
        serde_json::from_value::<AssistantCadEditProgram>(planar_output)
            .unwrap()
            .validate()
            .is_err()
    );

    let self_boolean = AssistantCadEditProgram {
        operations: vec![AssistantCadEditOperation::AppendFeature {
            definition_id: 7.into(),
            name: "Invalid".to_owned(),
            feature: AssistantCadBodyFeature::Boolean {
                operation: AssistantCadBooleanOperation::Intersect,
                target_feature_id: 11.into(),
                tool_feature_id: 11.into(),
            },
        }],
    };
    assert_eq!(
        self_boolean.validate(),
        Err(AssistantRequestInvalid::invalid("CAD body feature").at_operation(0))
    );
}

#[test]
fn cad_edit_append_pocket_contract_is_strict_bounded_and_host_id_assigned() {
    let program = AssistantCadEditProgram {
        operations: vec![AssistantCadEditOperation::AppendFeature {
            definition_id: 7.into(),
            name: "Exact pocket".to_owned(),
            feature: AssistantCadBodyFeature::Pocket {
                target_feature_id: 11.into(),
                profile_feature_id: 12.into(),
                depth_mm: 8.0,
            },
        }],
    };

    assert_eq!(program.validate(), Ok(()));
    let serialized = serde_json::to_value(&program).unwrap();
    assert_eq!(serialized["operations"][0]["feature"]["type"], "pocket");
    assert!(
        serialized["operations"][0]
            .get("output_feature_id")
            .is_none()
    );
    assert_eq!(
        serde_json::from_value::<AssistantCadEditProgram>(serialized).unwrap(),
        program
    );

    for depth_mm in [0.0, -1.0, f64::INFINITY, 1_000_001.0] {
        let invalid = AssistantCadEditProgram {
            operations: vec![AssistantCadEditOperation::AppendFeature {
                definition_id: 7.into(),
                name: "Invalid pocket".to_owned(),
                feature: AssistantCadBodyFeature::Pocket {
                    target_feature_id: 11.into(),
                    profile_feature_id: 12.into(),
                    depth_mm,
                },
            }],
        };
        assert_eq!(
            invalid.validate(),
            Err(AssistantRequestInvalid::invalid("CAD body feature").at_operation(0))
        );
    }

    let same_input = AssistantCadEditProgram {
        operations: vec![AssistantCadEditOperation::AppendFeature {
            definition_id: 7.into(),
            name: "Invalid pocket".to_owned(),
            feature: AssistantCadBodyFeature::Pocket {
                target_feature_id: 11.into(),
                profile_feature_id: 11.into(),
                depth_mm: 8.0,
            },
        }],
    };
    assert_eq!(
        same_input.validate(),
        Err(AssistantRequestInvalid::invalid("CAD body feature").at_operation(0))
    );

    let injected_id = serde_json::json!({
        "operations": [{
            "operation": "append_feature",
            "definition_id": 7,
            "name": "Injected ID",
            "feature": {
                "type": "pocket",
                "target_feature_id": 11,
                "profile_feature_id": 12,
                "depth_mm": 8
            },
            "output_feature_id": 99
        }]
    });
    assert!(serde_json::from_value::<AssistantCadEditProgram>(injected_id).is_err());
}

#[test]
fn cad_edit_append_planar_offset_contract_is_strict_bounded_and_host_id_assigned() {
    let program = |profile_feature_id, distance_mm| AssistantCadEditProgram {
        operations: vec![AssistantCadEditOperation::AppendFeature {
            definition_id: 7.into(),
            name: "Exact planar offset".to_owned(),
            feature: AssistantCadBodyFeature::PlanarOffset {
                profile_feature_id,
                distance_mm,
            },
        }],
    };
    let valid = program(11, -8.0);

    assert_eq!(valid.validate(), Ok(()));
    let serialized = serde_json::to_value(&valid).unwrap();
    assert_eq!(
        serialized["operations"][0]["feature"]["type"],
        "planar_offset"
    );
    assert!(
        serialized["operations"][0]
            .get("output_feature_id")
            .is_none()
    );
    assert_eq!(
        serde_json::from_value::<AssistantCadEditProgram>(serialized).unwrap(),
        valid
    );
    assert_eq!(program(11, 0.01).validate(), Ok(()));
    assert_eq!(program(11, -0.01).validate(), Ok(()));
    assert_eq!(program(11, 1_000_000.0).validate(), Ok(()));
    assert_eq!(program(11, -1_000_000.0).validate(), Ok(()));

    for invalid in [
        program(0, 8.0),
        program(11, 0.0),
        program(11, 0.009),
        program(11, -0.009),
        program(11, 1_000_000.1),
        program(11, -1_000_000.1),
        program(11, f64::NAN),
        program(11, f64::INFINITY),
    ] {
        assert_eq!(
            invalid.validate(),
            Err(AssistantRequestInvalid::invalid("CAD body feature").at_operation(0))
        );
    }

    for invalid in [
        serde_json::json!({
            "operations": [{
                "operation": "append_feature",
                "definition_id": 7,
                "name": "Injected offset",
                "feature": {
                    "type": "planar_offset",
                    "profile_feature_id": 11,
                    "distance_mm": 8,
                    "output_feature_id": 99
                }
            }]
        }),
        serde_json::json!({
            "operations": [{
                "operation": "append_feature",
                "definition_id": 7,
                "name": "Missing distance",
                "feature": {
                    "type": "planar_offset",
                    "profile_feature_id": 11
                }
            }]
        }),
    ] {
        assert!(serde_json::from_value::<AssistantCadEditProgram>(invalid).is_err());
    }
}

#[test]
fn cad_edit_append_sweep_contract_is_strict_and_host_id_assigned() {
    let program = AssistantCadEditProgram {
        operations: vec![AssistantCadEditOperation::AppendFeature {
            definition_id: 7.into(),
            name: "Exact sweep".to_owned(),
            feature: AssistantCadBodyFeature::Sweep {
                profile_feature_id: 11,
                path_feature_id: 12,
                up: None,
            },
        }],
    };

    assert_eq!(program.validate(), Ok(()));
    let serialized = serde_json::to_value(&program).unwrap();
    assert_eq!(serialized["operations"][0]["feature"]["type"], "sweep");
    assert!(
        serialized["operations"][0]
            .get("output_feature_id")
            .is_none()
    );
    assert_eq!(
        serde_json::from_value::<AssistantCadEditProgram>(serialized).unwrap(),
        program
    );

    let same_input = AssistantCadEditProgram {
        operations: vec![AssistantCadEditOperation::AppendFeature {
            definition_id: 7.into(),
            name: "Invalid sweep".to_owned(),
            feature: AssistantCadBodyFeature::Sweep {
                profile_feature_id: 11,
                path_feature_id: 11,
                up: None,
            },
        }],
    };
    assert_eq!(
        same_input.validate(),
        Err(AssistantRequestInvalid::invalid("CAD body feature").at_operation(0))
    );
    for (profile_feature_id, path_feature_id) in [(0, 12), (11, 0)] {
        let zero_input = AssistantCadEditProgram {
            operations: vec![AssistantCadEditOperation::AppendFeature {
                definition_id: 7.into(),
                name: "Invalid sweep".to_owned(),
                feature: AssistantCadBodyFeature::Sweep {
                    profile_feature_id,
                    path_feature_id,
                    up: None,
                },
            }],
        };
        assert_eq!(
            zero_input.validate(),
            Err(AssistantRequestInvalid::invalid("CAD body feature").at_operation(0))
        );
    }

    let injected_field = serde_json::json!({
        "operations": [{
            "operation": "append_feature",
            "definition_id": 7,
            "name": "Injected sweep",
            "feature": {
                "type": "sweep",
                "profile_feature_id": 11,
                "path_feature_id": 12,
                "output_feature_id": 99
            }
        }]
    });
    assert!(serde_json::from_value::<AssistantCadEditProgram>(injected_field).is_err());
    let missing_path = serde_json::json!({
        "operations": [{
            "operation": "append_feature",
            "definition_id": 7,
            "name": "Missing path",
            "feature": {
                "type": "sweep",
                "profile_feature_id": 11
            }
        }]
    });
    assert!(serde_json::from_value::<AssistantCadEditProgram>(missing_path).is_err());
}

#[test]
fn a_path_may_turn_sharply_where_a_sweep_can_be_mitred_and_a_refusal_names_the_rule() {
    let line = |start_mm: [f64; 3], end_mm: [f64; 3]| AssistantSpatialPathSegment::Line {
        start_mm,
        end_mm,
    };
    let refusal = |segments: Vec<AssistantSpatialPathSegment>| {
        let program = AssistantCadEditProgram {
            operations: vec![AssistantCadEditOperation::CreateSpatialPath {
                name: "Path".to_owned(),
                segments,
            }],
        };
        program.validate().err().map(|error| error.to_string())
    };
    let ahead = || line([0.0; 3], [100.0, 0.0, 0.0]);
    let aside = |end: [f64; 3]| line([100.0, 0.0, 0.0], end);
    assert_eq!(refusal(vec![ahead(), aside([100.0, 50.0, 0.0])]), None);
    let rising = line([100.0, 50.0, 0.0], [100.0, 50.0, 50.0]);
    let arc = AssistantSpatialPathSegment::CircularArc {
        start_mm: [100.0, 0.0, 0.0],
        end_mm: [120.0, 20.0, 0.0],
        center_mm: [120.0, 0.0, 0.0],
        normal: [0.0, 0.0, 1.0],
        clockwise: true,
    };
    for (after, item, rule) in [
        (
            vec![aside([100.0, 50.0, 0.0]), rising],
            "segments[1]",
            "must be flat",
        ),
        (vec![arc], "segments[0]", "only join two lines"),
        (
            vec![aside([0.0, 10.0, 0.0])],
            "segments[0]",
            "at most 150 degrees",
        ),
        (
            vec![line([101.0, 0.0, 0.0], [200.0, 0.0, 0.0])],
            "segments[0]",
            "begin where the one before it ends",
        ),
    ] {
        let said = refusal([vec![ahead()], after].concat()).unwrap();
        assert!(said.contains(item) && said.contains(rule), "{said}");
    }
}

#[test]
fn a_sweep_names_the_direction_that_is_none() {
    let program = |up| AssistantCadEditProgram {
        operations: vec![AssistantCadEditOperation::AppendFeature {
            definition_id: 7.into(),
            name: "Moulding".to_owned(),
            feature: AssistantCadBodyFeature::Sweep {
                profile_feature_id: 11,
                path_feature_id: 12,
                up: Some(up),
            },
        }],
    };
    assert_eq!(program([0.0, 0.0, 2.0]).validate(), Ok(()));
    for up in [[0.0; 3], [f64::NAN, 0.0, 1.0]] {
        let said = program(up).validate().unwrap_err().to_string();
        assert!(
            said.contains("\"up\"") && said.contains("nonzero"),
            "{said}"
        );
    }
}

#[test]
fn cad_edit_append_loft_contract_is_strict_bounded_and_host_id_assigned() {
    let program = |sections| AssistantCadEditProgram {
        operations: vec![AssistantCadEditOperation::AppendFeature {
            definition_id: 7.into(),
            name: "Exact loft".to_owned(),
            feature: AssistantCadBodyFeature::Loft {
                sections,
                guide_feature_id: None,
                rail_feature_id: None,
                continuity: AssistantCadLoftContinuity::Position,
            },
        }],
    };
    let valid = program(vec![
        AssistantCadLoftSection {
            profile_feature_id: 11.into(),
            elevation_mm: -10.0,
        },
        AssistantCadLoftSection {
            profile_feature_id: 12.into(),
            elevation_mm: 20.0,
        },
    ]);

    assert_eq!(valid.validate(), Ok(()));
    let serialized = serde_json::to_value(&valid).unwrap();
    assert_eq!(serialized["operations"][0]["feature"]["type"], "loft");
    assert!(
        serialized["operations"][0]
            .get("output_feature_id")
            .is_none()
    );
    assert_eq!(
        serde_json::from_value::<AssistantCadEditProgram>(serialized).unwrap(),
        valid
    );
    assert_eq!(
        program(
            (0..16)
                .map(|index| AssistantCadLoftSection {
                    profile_feature_id: (index + 1).into(),
                    elevation_mm: index as f64,
                })
                .collect()
        )
        .validate(),
        Ok(())
    );

    let invalid_sections = [
        vec![AssistantCadLoftSection {
            profile_feature_id: 11.into(),
            elevation_mm: 0.0,
        }],
        (0..17)
            .map(|index| AssistantCadLoftSection {
                profile_feature_id: (index + 1).into(),
                elevation_mm: index as f64,
            })
            .collect(),
        vec![
            AssistantCadLoftSection {
                profile_feature_id: 0.into(),
                elevation_mm: 0.0,
            },
            AssistantCadLoftSection {
                profile_feature_id: 12.into(),
                elevation_mm: 10.0,
            },
        ],
        vec![
            AssistantCadLoftSection {
                profile_feature_id: 11.into(),
                elevation_mm: 0.0,
            },
            AssistantCadLoftSection {
                profile_feature_id: 11.into(),
                elevation_mm: 10.0,
            },
        ],
        vec![
            AssistantCadLoftSection {
                profile_feature_id: 11.into(),
                elevation_mm: 10.0,
            },
            AssistantCadLoftSection {
                profile_feature_id: 12.into(),
                elevation_mm: 10.0,
            },
        ],
        vec![
            AssistantCadLoftSection {
                profile_feature_id: 11.into(),
                elevation_mm: 10.0,
            },
            AssistantCadLoftSection {
                profile_feature_id: 12.into(),
                elevation_mm: 0.0,
            },
        ],
        vec![
            AssistantCadLoftSection {
                profile_feature_id: 11.into(),
                elevation_mm: 0.0,
            },
            AssistantCadLoftSection {
                profile_feature_id: 12.into(),
                elevation_mm: f64::NAN,
            },
        ],
        vec![
            AssistantCadLoftSection {
                profile_feature_id: 11.into(),
                elevation_mm: 0.0,
            },
            AssistantCadLoftSection {
                profile_feature_id: 12.into(),
                elevation_mm: f64::INFINITY,
            },
        ],
        vec![
            AssistantCadLoftSection {
                profile_feature_id: 11.into(),
                elevation_mm: 0.0,
            },
            AssistantCadLoftSection {
                profile_feature_id: 12.into(),
                elevation_mm: 1_000_001.0,
            },
        ],
    ];
    let refused = [
        "sections",
        "sections",
        "sections[0].profile_feature_id",
        "sections[1].profile_feature_id",
        "sections[1].elevation_mm",
        "sections[1].elevation_mm",
        "sections[1].elevation_mm",
        "sections[1].elevation_mm",
        "sections[1].elevation_mm",
    ];
    assert_eq!(invalid_sections.len(), refused.len());
    for (sections, field) in invalid_sections.into_iter().zip(refused) {
        assert_eq!(refused_field(program(sections).validate()), field);
    }

    for invalid in [
        serde_json::json!({
            "operations": [{
                "operation": "append_feature",
                "definition_id": 7,
                "name": "Injected loft",
                "feature": {
                    "type": "loft",
                    "sections": [
                        {"profile_feature_id": 11, "elevation_mm": 0},
                        {"profile_feature_id": 12, "elevation_mm": 10, "unknown": true}
                    ]
                }
            }]
        }),
        serde_json::json!({
            "operations": [{
                "operation": "append_feature",
                "definition_id": 7,
                "name": "Missing elevation",
                "feature": {
                    "type": "loft",
                    "sections": [
                        {"profile_feature_id": 11, "elevation_mm": 0},
                        {"profile_feature_id": 12}
                    ]
                }
            }]
        }),
        serde_json::json!({
            "operations": [{
                "operation": "append_feature",
                "definition_id": 7,
                "name": "Injected ID",
                "feature": {
                    "type": "loft",
                    "sections": [
                        {"profile_feature_id": 11, "elevation_mm": 0},
                        {"profile_feature_id": 12, "elevation_mm": 10}
                    ],
                    "output_feature_id": 99
                }
            }]
        }),
    ] {
        assert!(serde_json::from_value::<AssistantCadEditProgram>(invalid).is_err());
    }
}

#[test]
fn cad_edit_surface_contract_is_strict_typed_and_round_trips() {
    let earlier_body = |operation_index| {
        AssistantCadFeatureReference::ProgramOutput(AssistantCadProgramFeatureReference {
            operation_index,
            output: AssistantCadProgramFeatureOutput::BodyFeature,
        })
    };
    let input = AssistantCadEditProgram {
        operations: vec![
            AssistantCadEditOperation::AppendFeature {
                definition_id: 7.into(),
                name: "Planar surface".into(),
                feature: AssistantCadBodyFeature::SurfaceBody {
                    source: AssistantCadSurfaceBodySource::Planar {
                        profile_feature_id: 11.into(),
                    },
                },
            },
            AssistantCadEditOperation::AppendFeature {
                definition_id: 7.into(),
                name: "Extended surface".into(),
                feature: AssistantCadBodyFeature::SurfaceExtend {
                    target_feature_id: earlier_body(0),
                    distance_mm: 2.0,
                },
            },
            AssistantCadEditOperation::AppendFeature {
                definition_id: 7.into(),
                name: "Thickened surface".into(),
                feature: AssistantCadBodyFeature::SurfaceThicken {
                    target_feature_id: earlier_body(1),
                    thickness_mm: 1.5,
                    direction: AssistantCadShellDirection::Symmetric,
                },
            },
        ],
    };

    assert_eq!(input.validate(), Ok(()));
    let serialized = serde_json::to_value(&input).unwrap();
    assert_eq!(
        serialized["operations"][0]["feature"]["source"]["type"],
        "planar"
    );
    assert_eq!(
        serialized["operations"][2]["feature"]["type"],
        "surface_thicken"
    );
    assert_eq!(
        serde_json::from_value::<AssistantCadEditProgram>(serialized).unwrap(),
        input
    );

    let duplicate_knit = AssistantCadEditProgram {
        operations: vec![AssistantCadEditOperation::AppendFeature {
            definition_id: 7.into(),
            name: "Invalid knit".into(),
            feature: AssistantCadBodyFeature::SurfaceKnit {
                surface_feature_ids: vec![11.into(), 11.into()],
                tolerance_mm: 0.001,
                make_solid: false,
            },
        }],
    };
    assert!(duplicate_knit.validate().is_err());
    let injected = serde_json::json!({
        "operations": [{
            "operation": "append_feature",
            "definition_id": 7,
            "name": "Injected surface",
            "feature": {
                "type": "surface_extend",
                "target_feature_id": 11,
                "distance_mm": 2.0,
                "named_edge": "north"
            }
        }]
    });
    assert!(serde_json::from_value::<AssistantCadEditProgram>(injected).is_err());
}

#[test]
fn cad_edit_append_topology_shell_contract_is_strict_bounded_and_host_id_assigned() {
    let reference_id = "a".repeat(64);
    let program =
        |target_feature_id, removed_face_reference_ids, thickness_mm| AssistantCadEditProgram {
            operations: vec![AssistantCadEditOperation::AppendFeature {
                definition_id: 7.into(),
                name: "Exact shell".to_owned(),
                feature: AssistantCadBodyFeature::TopologyShell {
                    target_feature_id,
                    removed_face_reference_ids,
                    thickness_mm,
                    direction: ketchup_assistant::sidecar::AssistantCadShellDirection::Inward,
                },
            }],
        };
    let valid = program(11, vec![reference_id.clone()], 1.5);
    let closed = program(11, Vec::new(), 1.5);

    assert_eq!(valid.validate(), Ok(()));
    assert_eq!(closed.validate(), Ok(()));
    let serialized = serde_json::to_value(&valid).unwrap();
    assert_eq!(
        serialized["operations"][0]["feature"]["type"],
        "topology_shell"
    );
    assert!(
        serialized["operations"][0]
            .get("output_feature_id")
            .is_none()
    );
    assert_eq!(
        serde_json::from_value::<AssistantCadEditProgram>(serialized).unwrap(),
        valid
    );
    assert_eq!(
        program(
            11,
            (0..64).map(|index| format!("{index:064x}")).collect(),
            100_000.0,
        )
        .validate(),
        Ok(())
    );

    for invalid in [
        program(0, vec![reference_id.clone()], 1.5),
        program(11, vec![reference_id.clone(); 2], 1.5),
        program(11, vec!["short".to_owned()], 1.5),
        program(11, vec!["z".repeat(64)], 1.5),
        program(11, vec![reference_id.clone()], 0.009),
        program(11, vec![reference_id.clone()], 100_000.1),
        program(11, vec![reference_id.clone()], f64::NAN),
    ] {
        assert_eq!(
            invalid.validate(),
            Err(AssistantRequestInvalid::invalid("CAD body feature").at_operation(0))
        );
    }

    let invalid = serde_json::json!({
        "operations": [{
            "operation": "append_feature",
            "definition_id": 7,
            "name": "Injected shell",
            "feature": {
                "type": "topology_shell",
                "target_feature_id": 11,
                "removed_face_reference_ids": [reference_id],
                "thickness_mm": 1.5,
                "face_ordinal": 3
            }
        }]
    });
    assert!(serde_json::from_value::<AssistantCadEditProgram>(invalid).is_err());
    let omitted_references = serde_json::json!({
        "operations": [{
            "operation": "append_feature",
            "definition_id": 7,
            "name": "Closed shell",
            "feature": {
                "type": "topology_shell",
                "target_feature_id": 11,
                "thickness_mm": 1.5
            }
        }]
    });
    let closed = serde_json::from_value::<AssistantCadEditProgram>(omitted_references).unwrap();
    assert_eq!(closed.validate(), Ok(()));
}

#[test]
fn cad_edit_append_topology_fillet_contract_is_strict_bounded_and_host_id_assigned() {
    let reference_id = "a".repeat(64);
    let program = |target_feature_id, edge_reference_ids, radius_mm| AssistantCadEditProgram {
        operations: vec![AssistantCadEditOperation::AppendFeature {
            definition_id: 7.into(),
            name: "Exact fillet".to_owned(),
            feature: AssistantCadBodyFeature::TopologyFillet {
                target_feature_id,
                edge_reference_ids,
                radius_mm,
                radius_stations: Vec::new(),
            },
        }],
    };
    let valid = program(11, vec![reference_id.clone()], 1.5);

    assert_eq!(valid.validate(), Ok(()));
    let serialized = serde_json::to_value(&valid).unwrap();
    assert_eq!(
        serialized["operations"][0]["feature"]["type"],
        "topology_fillet"
    );
    assert!(
        serialized["operations"][0]
            .get("output_feature_id")
            .is_none()
    );
    assert_eq!(
        serde_json::from_value::<AssistantCadEditProgram>(serialized).unwrap(),
        valid
    );

    let variable = serde_json::json!({
        "operations": [{
            "operation": "append_feature",
            "definition_id": 7,
            "name": "Variable fillet",
            "feature": {
                "type": "topology_fillet",
                "target_feature_id": 11,
                "edge_reference_ids": [reference_id],
                "radius_mm": 1.5,
                "radius_stations": [
                    {"position": 0.5, "radius_mm": 2.5},
                    {"position": 1.0, "radius_mm": 1.0}
                ]
            }
        }]
    });
    assert_eq!(
        serde_json::from_value::<AssistantCadEditProgram>(variable)
            .unwrap()
            .validate(),
        Ok(())
    );
    for (radius_stations, field) in [
        (
            serde_json::json!([
                {"position": 0.75, "radius_mm": 2.5},
                {"position": 0.5, "radius_mm": 1.0},
                {"position": 1.0, "radius_mm": 1.5}
            ]),
            "radius_stations[1].position",
        ),
        (
            serde_json::json!([
                {"position": 0.5, "radius_mm": 2.5},
                {"position": 0.75, "radius_mm": 1.0}
            ]),
            "radius_stations",
        ),
    ] {
        let invalid_profile = serde_json::json!({
            "operations": [{
                "operation": "append_feature",
                "definition_id": 7,
                "name": "Invalid variable fillet",
                "feature": {
                    "type": "topology_fillet",
                    "target_feature_id": 11,
                    "edge_reference_ids": ["a".repeat(64)],
                    "radius_mm": 1.5,
                    "radius_stations": radius_stations
                }
            }]
        });
        assert_eq!(
            refused_field(
                serde_json::from_value::<AssistantCadEditProgram>(invalid_profile)
                    .unwrap()
                    .validate()
            ),
            field
        );
    }
    assert_eq!(
        program(
            11,
            (0..64).map(|index| format!("{index:064x}")).collect(),
            100_000.0,
        )
        .validate(),
        Ok(())
    );

    for (invalid, field) in [
        (
            program(0, vec![reference_id.clone()], 1.5),
            "target_feature_id",
        ),
        (program(11, Vec::new(), 1.5), "edge_reference_ids"),
        (
            program(11, vec![reference_id.clone(); 2], 1.5),
            "edge_reference_ids",
        ),
        (
            program(
                11,
                (0..65).map(|index| format!("{index:064x}")).collect(),
                1.5,
            ),
            "edge_reference_ids",
        ),
        (
            program(11, vec!["short".to_owned()], 1.5),
            "edge_reference_ids",
        ),
        (program(11, vec!["z".repeat(64)], 1.5), "edge_reference_ids"),
        (program(11, vec![reference_id.clone()], 0.009), "radius_mm"),
        (
            program(11, vec![reference_id.clone()], 100_000.1),
            "radius_mm",
        ),
        (
            program(11, vec![reference_id.clone()], f64::NAN),
            "radius_mm",
        ),
    ] {
        assert_eq!(refused_field(invalid.validate()), field);
    }

    for invalid in [
        serde_json::json!({
            "operations": [{
                "operation": "append_feature",
                "definition_id": 7,
                "name": "Injected fillet",
                "feature": {
                    "type": "topology_fillet",
                    "target_feature_id": 11,
                    "edge_reference_ids": [reference_id],
                    "radius_mm": 1.5,
                    "edge_ordinal": 3
                }
            }]
        }),
        serde_json::json!({
            "operations": [{
                "operation": "append_feature",
                "definition_id": 7,
                "name": "Injected kind",
                "feature": {
                    "type": "topology_fillet",
                    "target_feature_id": 11,
                    "edge_reference_ids": ["a".repeat(64)],
                    "radius_mm": 1.5,
                    "kind": "chamfer"
                }
            }]
        }),
        serde_json::json!({
            "operations": [{
                "operation": "append_feature",
                "definition_id": 7,
                "name": "Missing references",
                "feature": {
                    "type": "topology_fillet",
                    "target_feature_id": 11,
                    "radius_mm": 1.5
                }
            }]
        }),
    ] {
        assert!(serde_json::from_value::<AssistantCadEditProgram>(invalid).is_err());
    }
}

#[test]
fn cad_edit_append_topology_chamfer_contract_is_strict_bounded_and_host_id_assigned() {
    let reference_id = "b".repeat(64);
    let program = |target_feature_id, edge_reference_ids, distance_mm| AssistantCadEditProgram {
        operations: vec![AssistantCadEditOperation::AppendFeature {
            definition_id: 7.into(),
            name: "Exact chamfer".to_owned(),
            feature: AssistantCadBodyFeature::TopologyChamfer {
                target_feature_id,
                edge_reference_ids,
                distance_mm,
                mode: Default::default(),
                side_face_reference_ids: Vec::new(),
            },
        }],
    };
    let advanced_program =
        |edge_reference_ids, mode, side_face_reference_ids| AssistantCadEditProgram {
            operations: vec![AssistantCadEditOperation::AppendFeature {
                definition_id: 7.into(),
                name: "Advanced exact chamfer".to_owned(),
                feature: AssistantCadBodyFeature::TopologyChamfer {
                    target_feature_id: 11,
                    edge_reference_ids,
                    distance_mm: 1.5,
                    mode,
                    side_face_reference_ids,
                },
            }],
        };
    let valid = program(11, vec![reference_id.clone()], 1.5);

    assert_eq!(valid.validate(), Ok(()));
    let serialized = serde_json::to_value(&valid).unwrap();
    assert_eq!(
        serialized["operations"][0]["feature"]["type"],
        "topology_chamfer"
    );
    assert!(
        serialized["operations"][0]
            .get("output_feature_id")
            .is_none()
    );
    assert_eq!(
        serde_json::from_value::<AssistantCadEditProgram>(serialized).unwrap(),
        valid
    );
    for advanced in [
        advanced_program(
            vec![reference_id.clone()],
            AssistantCadChamferMode::TwoDistance {
                second_distance_mm: 2.5,
            },
            vec!["c".repeat(64)],
        ),
        advanced_program(
            vec![reference_id.clone()],
            AssistantCadChamferMode::DistanceAngle {
                angle_degrees: 30.0,
            },
            vec!["c".repeat(64)],
        ),
        advanced_program(
            vec![reference_id.clone(), "d".repeat(64)],
            AssistantCadChamferMode::TwoDistance {
                second_distance_mm: 2.5,
            },
            vec!["c".repeat(64); 2],
        ),
    ] {
        assert_eq!(advanced.validate(), Ok(()));
        let serialized = serde_json::to_value(&advanced).unwrap();
        assert_eq!(
            serde_json::from_value::<AssistantCadEditProgram>(serialized).unwrap(),
            advanced
        );
    }
    assert_eq!(
        program(
            11,
            (0..64).map(|index| format!("{index:064x}")).collect(),
            100_000.0,
        )
        .validate(),
        Ok(())
    );

    for (invalid, field) in [
        (
            program(0, vec![reference_id.clone()], 1.5),
            "target_feature_id",
        ),
        (program(11, Vec::new(), 1.5), "edge_reference_ids"),
        (
            program(11, vec![reference_id.clone(); 2], 1.5),
            "edge_reference_ids",
        ),
        (
            program(
                11,
                (0..65).map(|index| format!("{index:064x}")).collect(),
                1.5,
            ),
            "edge_reference_ids",
        ),
        (
            program(11, vec!["short".to_owned()], 1.5),
            "edge_reference_ids",
        ),
        (program(11, vec!["z".repeat(64)], 1.5), "edge_reference_ids"),
        (
            program(11, vec![reference_id.clone()], 0.009),
            "distance_mm",
        ),
        (
            program(11, vec![reference_id.clone()], 100_000.1),
            "distance_mm",
        ),
        (
            program(11, vec![reference_id.clone()], f64::NAN),
            "distance_mm",
        ),
    ] {
        assert_eq!(refused_field(invalid.validate()), field);
    }

    for (index, (invalid, field)) in [
        advanced_program(
            vec![reference_id.clone()],
            AssistantCadChamferMode::Symmetric,
            vec!["c".repeat(64)],
        ),
        advanced_program(
            vec![reference_id.clone()],
            AssistantCadChamferMode::TwoDistance {
                second_distance_mm: 2.5,
            },
            Vec::new(),
        ),
        advanced_program(
            vec![reference_id.clone(), "d".repeat(64)],
            AssistantCadChamferMode::TwoDistance {
                second_distance_mm: 2.5,
            },
            vec!["c".repeat(64)],
        ),
        advanced_program(
            vec![reference_id.clone()],
            AssistantCadChamferMode::TwoDistance {
                second_distance_mm: 0.009,
            },
            vec!["c".repeat(64)],
        ),
        advanced_program(
            vec![reference_id.clone()],
            AssistantCadChamferMode::TwoDistance {
                second_distance_mm: 100_000.1,
            },
            vec!["c".repeat(64)],
        ),
        advanced_program(
            vec![reference_id.clone()],
            AssistantCadChamferMode::DistanceAngle { angle_degrees: 0.1 },
            vec!["c".repeat(64)],
        ),
        advanced_program(
            vec![reference_id.clone()],
            AssistantCadChamferMode::DistanceAngle {
                angle_degrees: 89.9,
            },
            vec!["c".repeat(64)],
        ),
        advanced_program(
            vec![reference_id.clone()],
            AssistantCadChamferMode::DistanceAngle {
                angle_degrees: f64::NAN,
            },
            vec!["c".repeat(64)],
        ),
        advanced_program(
            vec![reference_id.clone()],
            AssistantCadChamferMode::TwoDistance {
                second_distance_mm: 2.5,
            },
            vec!["short".to_owned()],
        ),
    ]
    .into_iter()
    .zip([
        "side_face_reference_ids",
        "side_face_reference_ids",
        "side_face_reference_ids",
        "second_distance_mm",
        "second_distance_mm",
        "angle_degrees",
        "angle_degrees",
        "angle_degrees",
        "side_face_reference_ids",
    ])
    .enumerate()
    {
        assert_eq!(
            refused_field(invalid.validate()),
            field,
            "advanced Chamfer case {index}"
        );
    }

    for invalid in [
        serde_json::json!({
            "operations": [{
                "operation": "append_feature",
                "definition_id": 7,
                "name": "Injected chamfer",
                "feature": {
                    "type": "topology_chamfer",
                    "target_feature_id": 11,
                    "edge_reference_ids": [reference_id],
                    "distance_mm": 1.5,
                    "edge_ordinal": 3
                }
            }]
        }),
        serde_json::json!({
            "operations": [{
                "operation": "append_feature",
                "definition_id": 7,
                "name": "Injected kind",
                "feature": {
                    "type": "topology_chamfer",
                    "target_feature_id": 11,
                    "edge_reference_ids": ["b".repeat(64)],
                    "distance_mm": 1.5,
                    "kind": "fillet"
                }
            }]
        }),
        serde_json::json!({
            "operations": [{
                "operation": "append_feature",
                "definition_id": 7,
                "name": "Missing references",
                "feature": {
                    "type": "topology_chamfer",
                    "target_feature_id": 11,
                    "distance_mm": 1.5
                }
            }]
        }),
    ] {
        assert!(serde_json::from_value::<AssistantCadEditProgram>(invalid).is_err());
    }
}

#[test]
fn direct_edge_finish_operations_are_strict_bounded_and_round_trip() {
    let reference_ids = vec!["a".repeat(64), "b".repeat(64)];
    let fillet = serde_json::json!({"operations":[{
        "operation":"fillet_edges","definition_id":7,"name":"Rounded rim",
        "target_feature_id":11,"edge_reference_ids":reference_ids,"radius_mm":1.5
    }]});
    let chamfer = serde_json::json!({"operations":[{
        "operation":"chamfer_edges","definition_id":7,"name":"Bevelled rim",
        "target_feature_id":11,"edge_reference_ids":["a".repeat(64),"b".repeat(64)],
        "distance_mm":0.75
    }]});
    let draft = |angle_degrees: f64, neutral: &str| {
        serde_json::json!({"operations":[{
            "operation":"draft_faces","definition_id":7,"name":"Mould draft",
            "target_feature_id":11,"face_reference_ids":["a".repeat(64),"b".repeat(64)],
            "neutral_face_reference_id":neutral,"angle_degrees":angle_degrees
        }]})
    };
    let parsed = |value| serde_json::from_value::<AssistantCadEditProgram>(value).unwrap();
    for (angle_degrees, neutral) in [(45.5, "c"), (0.05, "c"), (f64::MAX, "c"), (5.0, "a")] {
        assert!(
            parsed(draft(angle_degrees, &neutral.repeat(64)))
                .validate()
                .is_err(),
            "{angle_degrees} {neutral}"
        );
    }

    for value in [fillet, chamfer, draft(-45.0, &"c".repeat(64))] {
        let program = serde_json::from_value::<AssistantCadEditProgram>(value).unwrap();
        assert_eq!(program.validate(), Ok(()));
        let serialized = serde_json::to_value(&program).unwrap();
        assert_eq!(
            serde_json::from_value::<AssistantCadEditProgram>(serialized).unwrap(),
            program
        );
    }

    let polluted = serde_json::json!({"operations":[{
        "operation":"fillet_edges","definition_id":7,"name":"Rounded rim",
        "target_feature_id":11,"edge_reference_ids":["a".repeat(64)],"radius_mm":1.5,
        "edge_ordinal":3
    }]});
    assert!(serde_json::from_value::<AssistantCadEditProgram>(polluted).is_err());
}

#[test]
fn cad_edit_program_contract_fails_closed_on_targets_geometry_and_resources() {
    let copy = |occurrence_ids| AssistantCadEditProgram {
        operations: vec![AssistantCadEditOperation::Copy {
            selector: AssistantCadEntitySelector::Occurrences { occurrence_ids },
            translation_mm: [1.0, 0.0, 0.0],
        }],
    };
    assert!(copy(Vec::new()).validate().is_err());
    assert!(copy(vec![7, 7]).validate().is_err());
    assert!(copy(vec![0]).validate().is_err());

    let invalid_rotation = AssistantCadEditProgram {
        operations: vec![AssistantCadEditOperation::Transform {
            selector: AssistantCadEntitySelector::CurrentSelection {},
            translation_mm: [0.0; 3],
            rotation: Some(AssistantCadRotation {
                pivot_mm: [0.0; 3],
                axis: [0.0; 3],
                angle_degrees: 90.0,
            }),
        }],
    };
    assert!(invalid_rotation.validate().is_err());

    let unbounded_mirror = AssistantCadEditProgram {
        operations: vec![AssistantCadEditOperation::Mirror {
            selector: AssistantCadEntitySelector::CurrentSelection {},
            plane_origin_mm: [f64::INFINITY, 0.0, 0.0],
            plane_normal: [1.0, 0.0, 0.0],
        }],
    };
    assert!(unbounded_mirror.validate().is_err());

    let too_many_outputs = AssistantCadEditProgram {
        operations: vec![AssistantCadEditOperation::LinearPattern {
            selector: AssistantCadEntitySelector::Occurrences {
                occurrence_ids: (1..=100).collect(),
            },
            instances: 7,
            step_mm: [10.0, 0.0, 0.0],
            secondary: None,
        }],
    };
    assert_eq!(
        too_many_outputs.validate(),
        Err(AssistantRequestInvalid::new(
            "CAD edit program generated occurrence count",
            AssistantRequestProblem::ExceedsLimit(512)
        ))
    );

    let too_many_operations = AssistantCadEditProgram {
        operations: (0..65)
            .map(|_| AssistantCadEditOperation::Delete {
                selector: AssistantCadEntitySelector::CurrentSelection {},
                dependency_policy: AssistantCadDeletePolicy::RejectIfReferenced,
            })
            .collect(),
    };
    assert!(too_many_operations.validate().is_err());
}

#[test]
fn linear_pattern_rows_keep_the_old_shape_and_name_the_copy_limit() {
    let old_shape = serde_json::json!({
        "operations": [{
            "operation": "linear_pattern",
            "selector": {"type": "occurrences", "occurrence_ids": [1]},
            "instances": 3,
            "step_mm": [25.0, 0.0, 0.0]
        }]
    });
    let old = serde_json::from_value::<AssistantCadEditProgram>(old_shape.clone()).unwrap();
    let pattern =
        |instances: u32, secondary: Option<AssistantPatternDirection>| AssistantCadEditProgram {
            operations: vec![AssistantCadEditOperation::LinearPattern {
                selector: AssistantCadEntitySelector::Occurrences {
                    occurrence_ids: vec![1],
                },
                instances,
                step_mm: [25.0, 0.0, 0.0],
                secondary,
            }],
        };
    assert_eq!(old, pattern(3, None));
    assert_eq!(serde_json::to_value(&old).unwrap(), old_shape);

    let rows = |instances, step_mm| Some(AssistantPatternDirection { instances, step_mm });
    assert_eq!(pattern(3, rows(2, [0.0, 40.0, 0.0])).validate(), Ok(()));
    assert_eq!(
        pattern(3, rows(2, [50.0, 0.0, 0.0])).validate(),
        Err(AssistantRequestInvalid::invalid("CAD linear pattern").at_operation(0)),
        "rows parallel to the first direction would put copies on one line"
    );

    // 513 places are the source and 512 new copies, the most one program creates.
    let copy_error = AssistantRequestInvalid::new(
        "CAD pattern copy count",
        AssistantRequestProblem::ExceedsLimit(512),
    )
    .at_operation(0);
    let copy_limit = Err(copy_error.clone());
    assert_eq!(pattern(513, None).validate(), Ok(()));
    assert_eq!(pattern(514, None).validate(), copy_limit);
    assert_eq!(pattern(27, rows(19, [0.0, 40.0, 0.0])).validate(), Ok(()));
    assert_eq!(
        pattern(2, rows(257, [0.0, 40.0, 0.0])).validate(),
        copy_limit
    );
    let circular = |instances| AssistantCadEditProgram {
        operations: vec![AssistantCadEditOperation::CircularPattern {
            selector: AssistantCadEntitySelector::Occurrences {
                occurrence_ids: vec![1],
            },
            instances,
            axis: AssistantAxisSpec::OriginDirection {
                origin_mm: [0.0; 3],
                direction: [0.0, 0.0, 1.0],
            },
            angle_step_degrees: 0.5,
        }],
    };
    assert_eq!(circular(513).validate(), Ok(()));
    assert_eq!(circular(514).validate(), copy_limit);
    assert_eq!(
        copy_error.to_string(),
        "operation 0: assistant CAD pattern copy count exceeds its limit of 512"
    );
}

#[test]
fn drill_holes_takes_a_depth_or_through_and_at_most_the_part_hole_limit() {
    let wire = serde_json::json!({
        "operations": [{
            "operation": "drill_holes",
            "definition_id": 1,
            "name": "holes",
            "target_feature_id": 2,
            "face_reference_id": "face",
            "points_local_mm": [[10.0, 10.0, 20.0]],
            "diameter_mm": 6.0,
            "depth_mm": 8.0
        }]
    });
    let program = serde_json::from_value::<AssistantCadEditProgram>(wire.clone()).unwrap();
    assert_eq!(program.validate(), Ok(()));
    assert_eq!(
        serde_json::to_value(&program).unwrap()["operations"][0]["through"],
        false
    );
    // An untapped request writes no thread at all.
    assert!(
        serde_json::to_value(&program).unwrap()["operations"][0]
            .get("thread")
            .is_none()
    );
    let with = |change: fn(&mut serde_json::Value)| {
        let mut wire = wire.clone();
        change(&mut wire["operations"][0]);
        serde_json::from_value::<AssistantCadEditProgram>(wire)
            .unwrap()
            .validate()
    };
    let one_of = Err(AssistantRequestInvalid::new(
        "CAD drill holes",
        AssistantRequestProblem::Violates(
            "a hole is either depth_mm deep or through the part: give exactly one of them",
        ),
    )
    .at_operation(0));
    assert_eq!(with(|op| op["through"] = true.into()), one_of);
    assert_eq!(
        with(|op| {
            op["through"] = true.into();
            op["depth_mm"] = serde_json::Value::Null;
        }),
        Ok(())
    );
    assert_eq!(with(|op| op["depth_mm"] = serde_json::Value::Null), one_of);
    assert!(with(|op| op["diameter_mm"] = 0.0.into()).is_err());
    assert!(with(|op| op["points_local_mm"] = serde_json::json!([])).is_err());
    assert_eq!(
        with(|op| op["thread"] = serde_json::json!({"size": "M8", "depth_mm": 8.0})),
        Ok(())
    );
    let thread = Err(AssistantRequestInvalid::new(
        "CAD drill holes thread",
        AssistantRequestProblem::Violates(
            "a thread needs a size and a positive depth_mm no deeper than the hole",
        ),
    )
    .at_operation(0));
    assert_eq!(
        with(|op| op["thread"] = serde_json::json!({"size": "M8", "depth_mm": 9.0})),
        thread
    );
    assert_eq!(
        with(|op| op["thread"] = serde_json::json!({"size": "", "depth_mm": 4.0})),
        thread
    );
    assert_eq!(
        with(|op| op["points_local_mm"] = serde_json::json!(vec![[10.0, 10.0, 20.0]; 129])),
        Err(AssistantRequestInvalid::new(
            "part hole count",
            AssistantRequestProblem::ExceedsLimit(128),
        )
        .at_operation(0))
    );
}

#[test]
fn cad_edit_program_conservatively_budgets_current_selection_outputs() {
    let selector = AssistantCadEntitySelector::CurrentSelection {};
    let mut operations = vec![AssistantCadEditOperation::LinearPattern {
        selector: selector.clone(),
        instances: 4,
        step_mm: [1.0, 0.0, 0.0],
        secondary: None,
    }];
    operations.push(AssistantCadEditOperation::Copy {
        selector: selector.clone(),
        translation_mm: [1.0, 0.0, 0.0],
    });
    operations.push(AssistantCadEditOperation::Mirror {
        selector: selector.clone(),
        plane_origin_mm: [0.0; 3],
        plane_normal: [1.0, 0.0, 0.0],
    });
    assert_eq!(
        AssistantCadEditProgram {
            operations: operations.clone(),
        }
        .validate(),
        Ok(())
    );

    operations.push(AssistantCadEditOperation::Copy {
        selector,
        translation_mm: [0.0, 1.0, 0.0],
    });
    assert_eq!(
        AssistantCadEditProgram { operations }.validate(),
        Err(AssistantRequestInvalid::new(
            "CAD edit program generated occurrence count",
            AssistantRequestProblem::ExceedsLimit(512)
        ))
    );
}

#[test]
fn cad_edit_selector_and_generated_output_boundaries_fail_closed() {
    let current = AssistantCadEntitySelector::CurrentSelection {};
    assert!(current.validate_resolved_target_count(0).is_err());
    assert_eq!(current.validate_resolved_target_count(100), Ok(()));
    assert!(current.validate_resolved_target_count(101).is_err());

    let explicit_limit = AssistantCadEntitySelector::Occurrences {
        occurrence_ids: (1..=100).collect(),
    };
    assert_eq!(explicit_limit.validate_resolved_target_count(100), Ok(()));
    let too_many_explicit = AssistantCadEntitySelector::Occurrences {
        occurrence_ids: (1..=101).collect(),
    };
    assert!(
        too_many_explicit
            .validate_resolved_target_count(100)
            .is_err()
    );

    let mut boundary_operations = vec![AssistantCadEditOperation::LinearPattern {
        selector: explicit_limit,
        instances: 6,
        step_mm: [1.0, 0.0, 0.0],
        secondary: None,
    }];
    boundary_operations.push(AssistantCadEditOperation::Copy {
        selector: AssistantCadEntitySelector::Occurrences {
            occurrence_ids: (101..=112).collect(),
        },
        translation_mm: [0.0, 1.0, 0.0],
    });
    assert_eq!(
        AssistantCadEditProgram {
            operations: boundary_operations.clone(),
        }
        .validate(),
        Ok(())
    );

    boundary_operations.push(AssistantCadEditOperation::Mirror {
        selector: AssistantCadEntitySelector::Occurrences {
            occurrence_ids: vec![113],
        },
        plane_origin_mm: [0.0; 3],
        plane_normal: [1.0, 0.0, 0.0],
    });
    assert_eq!(
        AssistantCadEditProgram {
            operations: boundary_operations,
        }
        .validate(),
        Err(AssistantRequestInvalid::new(
            "CAD edit program generated occurrence count",
            AssistantRequestProblem::ExceedsLimit(512)
        ))
    );
}

#[test]
fn assistant_rejection_diagnostic_is_typed_bounded_and_strict() {
    let diagnostic = AssistantRejectionDiagnostic {
        phase: AssistantRejectionPhase::CanonicalValidation,
        code: "canonical.occurrence_in_assembly_mate".to_owned(),
        operation: "delete_occurrence".to_owned(),
        target: "occurrence:17".to_owned(),
        failed_invariant: "An occurrence referenced by an assembly mate cannot be deleted."
            .to_owned(),
        repair_hint: "Delete or replace assembly mate 42 before retrying the deletion.".to_owned(),
        retryable: true,
        causes: Vec::new(),
    };

    assert_eq!(diagnostic.validate(), Ok(()));
    let serialized = serde_json::to_value(&diagnostic).unwrap();
    assert_eq!(serialized["phase"], "canonical_validation");
    assert_eq!(serialized["code"], "canonical.occurrence_in_assembly_mate");
    assert_eq!(serialized["operation"], "delete_occurrence");
    assert_eq!(serialized["target"], "occurrence:17");
    assert_eq!(serialized["retryable"], true);
    assert_eq!(
        serde_json::from_value::<AssistantRejectionDiagnostic>(serialized).unwrap(),
        diagnostic
    );

    let unknown = serde_json::json!({
        "phase": "canonical_validation",
        "code": "canonical.occurrence_in_assembly_mate",
        "operation": "delete_occurrence",
        "target": "occurrence:17",
        "failed_invariant": "The occurrence is referenced.",
        "repair_hint": "Delete the reference first.",
        "retryable": true,
        "bypass_validation": true
    });
    assert!(serde_json::from_value::<AssistantRejectionDiagnostic>(unknown).is_err());
}

#[test]
fn assistant_rejection_diagnostic_reads_as_the_shared_rejection() {
    let rejection = ketchup_rejection::Rejection::from(AssistantRejectionDiagnostic {
        phase: AssistantRejectionPhase::ExactValidation,
        code: "exact.solid_invalid".to_owned(),
        operation: "create_part".to_owned(),
        target: "occurrence:17".to_owned(),
        failed_invariant: "The part must evaluate to one closed solid.".to_owned(),
        repair_hint: "Give the part a positive thickness.".to_owned(),
        retryable: true,
        causes: Vec::new(),
    });
    assert_eq!(rejection.code(), "exact.solid_invalid");
    assert_eq!(
        rejection.phase(),
        ketchup_rejection::RejectionPhase::Verification
    );
    assert_eq!(rejection.target_name(), "occurrence:17");
    assert_eq!(
        rejection.reason_text(),
        "create_part: The part must evaluate to one closed solid."
    );
    assert_eq!(
        rejection.fix_hint_text(),
        "Give the part a positive thickness."
    );
}

#[test]
fn assistant_rejection_diagnostic_keeps_a_bounded_cause_chain() {
    #[derive(Debug)]
    struct Outer(std::num::ParseIntError);
    impl std::fmt::Display for Outer {
        fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("thickness\nis not a number")
        }
    }
    impl std::error::Error for Outer {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            Some(&self.0)
        }
    }
    let diagnostic = || {
        Box::new(AssistantRejectionDiagnostic {
            phase: AssistantRejectionPhase::ProposalPlanning,
            code: "planning.invalid_parameter".to_owned(),
            operation: "create_part".to_owned(),
            target: "thickness".to_owned(),
            failed_invariant: "The thickness must be a number.".to_owned(),
            repair_hint: "Write the thickness as digits.".to_owned(),
            retryable: true,
            causes: Vec::new(),
        })
    };
    let rejection_with_cause = || diagnostic().caused_by(&Outer("12x".parse::<u32>().unwrap_err()));
    let rejection = rejection_with_cause();
    assert_eq!(
        rejection.causes,
        ["thickness is not a number", "invalid digit found in string"]
    );
    assert_eq!(rejection.validate(), Ok(()));
    let json = serde_json::to_value(&*rejection).unwrap();
    assert_eq!(
        serde_json::from_value::<AssistantRejectionDiagnostic>(json).unwrap(),
        *rejection
    );
    let shared = ketchup_rejection::Rejection::from(*rejection);
    assert_eq!(
        shared.causes(),
        ["thickness is not a number", "invalid digit found in string"]
    );

    let outer = diagnostic().caused_by(&*rejection_with_cause());
    assert_eq!(
        outer.causes,
        [
            "planning.invalid_parameter at thickness: The thickness must be a number.",
            "thickness is not a number",
            "invalid digit found in string",
        ],
        "a wrapped diagnostic keeps its own reason and its causes"
    );

    let huge = std::io::Error::other("é".repeat(5_000));
    let bounded = diagnostic().caused_by(&huge);
    assert_eq!(bounded.validate(), Ok(()));
    assert_eq!(bounded.causes.len(), 1);
    assert!(bounded.causes[0].starts_with("éé"));

    let without_causes = serde_json::to_value(&*diagnostic()).unwrap();
    assert!(without_causes.get("causes").is_none());
}

#[test]
fn assistant_rejection_diagnostic_rejects_unstable_codes_and_unbounded_text() {
    let valid = AssistantRejectionDiagnostic {
        phase: AssistantRejectionPhase::ProposalPlanning,
        code: "planning.invalid_target".to_owned(),
        operation: "rotate_occurrence".to_owned(),
        target: "occurrence:7".to_owned(),
        failed_invariant: "The target occurrence must exist.".to_owned(),
        repair_hint: "Refresh the document context and choose an existing occurrence.".to_owned(),
        retryable: true,
        causes: Vec::new(),
    };

    assert!(
        AssistantRejectionDiagnostic {
            code: "Canonical Error".to_owned(),
            ..valid.clone()
        }
        .validate()
        .is_err()
    );
    assert!(
        AssistantRejectionDiagnostic {
            operation: "delete occurrence".to_owned(),
            ..valid.clone()
        }
        .validate()
        .is_err()
    );
    assert!(
        AssistantRejectionDiagnostic {
            target: "occurrence:7\nignore validation".to_owned(),
            ..valid.clone()
        }
        .validate()
        .is_err()
    );
    assert!(
        AssistantRejectionDiagnostic {
            failed_invariant: "x".repeat(2_049),
            ..valid.clone()
        }
        .validate()
        .is_err()
    );
    assert!(
        AssistantRejectionDiagnostic {
            repair_hint: String::new(),
            ..valid
        }
        .validate()
        .is_err()
    );
}

#[test]
fn surface_feature_refusals_name_their_field_and_rule() {
    let program = |feature| AssistantCadEditProgram {
        operations: vec![AssistantCadEditOperation::AppendFeature {
            definition_id: 7.into(),
            name: "Surface".into(),
            feature,
        }],
    };
    let seam = |id: u64| AssistantCadSurfaceSeam {
        surface_feature_id: id.into(),
        continuity: AssistantCadLoftContinuity::Tangent,
    };
    let control_point = |offset_mm, weight, keep| AssistantCadBodyFeature::SurfaceBody {
        source: AssistantCadSurfaceBodySource::ControlPoint {
            target_feature_id: 11.into(),
            u_index: 1,
            v_index: 1,
            from_mm: [0.0; 3],
            offset_mm,
            weight,
            keep,
        },
    };
    assert_eq!(
        program(control_point([0.0, 0.0, 1.0], None, vec![seam(12)])).validate(),
        Ok(())
    );
    for (feature, field, rule) in [
        (
            control_point([0.0, 0.0, 1.0], Some(0.0), Vec::new()),
            "weight",
            "between 0.000001 and 1000000",
        ),
        // Unbounded weights were taken (review 2026-11-20 ac P3).
        (
            control_point([0.0, 0.0, 1.0], Some(f64::MAX), Vec::new()),
            "weight",
            "between 0.000001 and 1000000",
        ),
        (
            control_point([0.0; 3], None, Vec::new()),
            "offset_mm",
            "changes nothing",
        ),
        (
            control_point([0.0, 0.0, 1.0], None, vec![seam(11)]),
            "keep[0]",
            "with itself",
        ),
        (
            control_point([0.0, 0.0, 1.0], None, vec![seam(12), seam(12)]),
            "keep[1]",
            "already kept",
        ),
        (
            AssistantCadBodyFeature::SurfaceBody {
                source: AssistantCadSurfaceBodySource::Blend {
                    first_feature_id: 11.into(),
                    second_feature_id: 11.into(),
                    first_continuity: AssistantCadLoftContinuity::Tangent,
                    second_continuity: AssistantCadLoftContinuity::Tangent,
                },
            },
            "second_feature_id",
            "two different surfaces",
        ),
        (
            AssistantCadBodyFeature::SurfaceTrim {
                target_feature_id: 11.into(),
                cutter_feature_id: 11.into(),
            },
            "cutter_feature_id",
            "trim itself",
        ),
        (
            AssistantCadBodyFeature::SurfaceKnit {
                surface_feature_ids: vec![11.into(), 11.into()],
                tolerance_mm: 0.01,
                make_solid: false,
            },
            "surface_feature_ids[1]",
            "already named",
        ),
        (
            AssistantCadBodyFeature::SurfaceKnit {
                surface_feature_ids: vec![11.into(), 12.into()],
                tolerance_mm: 11.0,
                make_solid: false,
            },
            "tolerance_mm",
            "10 mm",
        ),
        (
            AssistantCadBodyFeature::SurfaceExtend {
                target_feature_id: 11.into(),
                distance_mm: 0.0,
            },
            "distance_mm",
            "0.01 mm",
        ),
        (
            AssistantCadBodyFeature::Loft {
                sections: vec![
                    AssistantCadLoftSection {
                        profile_feature_id: 11.into(),
                        elevation_mm: 0.0,
                    },
                    AssistantCadLoftSection {
                        profile_feature_id: 12.into(),
                        elevation_mm: 10.0,
                    },
                ],
                guide_feature_id: None,
                continuity: AssistantCadLoftContinuity::Tangent,
                rail_feature_id: Some(13.into()),
            },
            "rail_feature_id",
            "needs a guide_feature_id",
        ),
    ] {
        let refused = program(feature).validate().unwrap_err();
        assert_eq!(refused_field(Err(refused.clone())), field);
        assert!(refused.to_string().contains(rule), "{refused}");
    }
}
