use ketchup_interaction::projection::CanonicalInteractionProjection;
use ketchup_interaction::{
    Axis, ElementId, InteractionError, InteractionScene, LocaleCatalog, Ray, Side, SnapKind,
    SnapPolicy, SnapTracker, Vec3,
};
use ketchup_model::document::{
    CanonicalCommand, CommandBatch, DefinitionId, Dimension, DocumentStore, FeatureId, FeatureKind,
    InstancePath, OccurrenceId, Transform,
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy)]
struct BoxDefinition {
    id: DefinitionId,
    profile_id: FeatureId,
    extrusion_id: FeatureId,
    size_mm: Vec3,
}

fn projected_scene(
    definitions: &[BoxDefinition],
    occurrences: &[(OccurrenceId, DefinitionId, Vec3)],
) -> InteractionScene {
    let mut commands = Vec::new();
    for definition in definitions {
        commands.extend([
            CanonicalCommand::CreateDefinition {
                id: definition.id,
                name: format!("Definition {}", definition.id.0),
            },
            CanonicalCommand::CreateFeature {
                id: definition.profile_id,
                definition_id: definition.id,
                name: format!("Profile {}", definition.profile_id.0),
                kind: FeatureKind::polygon(&[
                    [0.0, 0.0],
                    [definition.size_mm.x, 0.0],
                    [definition.size_mm.x, definition.size_mm.y],
                    [0.0, definition.size_mm.y],
                ]),
            },
            CanonicalCommand::CreateFeature {
                id: definition.extrusion_id,
                definition_id: definition.id,
                name: format!("Extrusion {}", definition.extrusion_id.0),
                kind: FeatureKind::extrusion(
                    definition.profile_id,
                    Dimension::new(definition.size_mm.z.to_string(), definition.size_mm.z).unwrap(),
                ),
            },
        ]);
    }
    commands.extend(occurrences.iter().map(|(id, definition_id, origin_mm)| {
        CanonicalCommand::CreateOccurrence {
            id: *id,
            definition_id: *definition_id,
            name: format!("Occurrence {}", id.0),
            transform: Transform::from_translation(origin_mm.x, origin_mm.y, origin_mm.z).unwrap(),
            parent: None,
            tags: Default::default(),
            visible: true,
        }
    }));
    let mut store = DocumentStore::new();
    store.apply_batch(&CommandBatch::new(commands)).unwrap();
    CanonicalInteractionProjection::from_snapshot(&store.current())
        .scene()
        .unwrap()
}

#[test]
fn ten_thousand_occurrences_share_one_authoritative_geometry() {
    let scene = projected_scene(
        &[BoxDefinition {
            id: DefinitionId(1),
            profile_id: FeatureId(1),
            extrusion_id: FeatureId(2),
            size_mm: Vec3::new(100.0, 60.0, 20.0),
        }],
        &(0..10_000_u64)
            .map(|index| {
                (
                    OccurrenceId(index + 1),
                    DefinitionId(1),
                    Vec3::new(
                        (index % 100) as f64 * 125.0,
                        (index / 100) as f64 * 85.0,
                        0.0,
                    ),
                )
            })
            .collect::<Vec<_>>(),
    );
    assert_eq!(scene.occurrence_count(), 10_000);
    assert_eq!(scene.authoritative_geometry_count(), 1);
}

#[test]
fn cpu_query_returns_exact_face_identity_and_endpoint_snap() {
    let scene = projected_scene(
        &[BoxDefinition {
            id: DefinitionId(11),
            profile_id: FeatureId(11),
            extrusion_id: FeatureId(12),
            size_mm: Vec3::new(100.0, 60.0, 20.0),
        }],
        &[(OccurrenceId(7), DefinitionId(11), Vec3::ZERO)],
    );
    let ray = Ray::new(Vec3::new(0.0, 0.0, 100.0), Vec3::new(0.0, 0.0, -1.0)).unwrap();
    let result = scene.exact_pick(ray, 0.01).unwrap();

    assert_eq!(result.primary.reference.definition_id, DefinitionId(11));
    assert_eq!(
        result.primary.reference.instance_path,
        InstancePath::root(OccurrenceId(7))
    );
    assert_eq!(
        result.primary.reference.element,
        ElementId::Face {
            axis: ketchup_interaction::Axis::Z,
            side: Side::Maximum,
        }
    );
    assert_eq!(result.primary.position_mm, Vec3::new(0.0, 0.0, 20.0));
    assert_eq!(result.snap.kind, SnapKind::Endpoint);
    assert_eq!(result.snap.reference.element, ElementId::Endpoint(4));
}

#[test]
fn exact_filters_distinguish_faces_edges_and_points() {
    let scene = projected_scene(
        &[BoxDefinition {
            id: DefinitionId(1),
            profile_id: FeatureId(1),
            extrusion_id: FeatureId(2),
            size_mm: Vec3::new(100.0, 60.0, 20.0),
        }],
        &[(OccurrenceId(1), DefinitionId(1), Vec3::ZERO)],
    );
    let edge_ray = Ray::new(Vec3::new(50.0, 0.0, 100.0), Vec3::new(0.0, 0.0, -1.0)).unwrap();
    let edge = scene
        .exact_pick_filtered(edge_ray, 0.01, ketchup_interaction::SelectionFilter::Edge)
        .unwrap();
    assert!(matches!(edge.primary.reference.element, ElementId::Edge(_)));

    let point_ray = Ray::new(Vec3::new(0.0, 0.0, 100.0), Vec3::new(0.0, 0.0, -1.0)).unwrap();
    let point = scene
        .exact_pick_filtered(point_ray, 0.01, ketchup_interaction::SelectionFilter::Point)
        .unwrap();
    assert_eq!(point.primary.reference.element, ElementId::Endpoint(4));
}

#[test]
fn crossing_exact_edges_produce_an_explicit_intersection_snap() {
    let scene = projected_scene(
        &[BoxDefinition {
            id: DefinitionId(1),
            profile_id: FeatureId(1),
            extrusion_id: FeatureId(2),
            size_mm: Vec3::new(10.0, 10.0, 10.0),
        }],
        &[
            (OccurrenceId(1), DefinitionId(1), Vec3::new(0.0, 5.0, 0.0)),
            (OccurrenceId(2), DefinitionId(1), Vec3::new(5.0, 0.0, 0.0)),
        ],
    );
    let ray = Ray::new(Vec3::new(5.0, 5.0, 100.0), Vec3::new(0.0, 0.0, -1.0)).unwrap();
    let result = scene.exact_pick(ray, 0.01).unwrap();
    assert_eq!(result.snap.kind, SnapKind::Intersection);
    assert!(matches!(
        result.snap.reference.element,
        ElementId::Intersection {
            other_instance_path,
            ..
        } if other_instance_path == InstancePath::root(OccurrenceId(2))
    ));
}

/// The intersection snap is the point where the edges cross, at its true
/// distance from the cursor; it used to be the cursor itself at distance 0 and
/// so beat a nearer real endpoint.
#[test]
fn an_intersection_snap_lands_on_the_crossing_and_yields_to_a_nearer_endpoint() {
    let scene = projected_scene(
        &[BoxDefinition {
            id: DefinitionId(1),
            profile_id: FeatureId(1),
            extrusion_id: FeatureId(2),
            size_mm: Vec3::new(10.0, 10.0, 10.0),
        }],
        &[
            (OccurrenceId(1), DefinitionId(1), Vec3::new(0.0, 5.0, 0.0)),
            (OccurrenceId(2), DefinitionId(1), Vec3::new(5.0, 0.0, 0.0)),
        ],
    );
    let near_crossing = Ray::new(Vec3::new(5.6, 5.3, 100.0), Vec3::new(0.0, 0.0, -1.0)).unwrap();
    let result = scene.exact_pick(near_crossing, 1.0).unwrap();
    assert_eq!(result.snap.kind, SnapKind::Intersection);
    assert_eq!(result.snap.position_mm, Vec3::new(5.0, 5.0, 10.0));
    assert!(result.snap.distance_mm > 0.5, "{:?}", result.snap);

    let near_corner = Ray::new(Vec3::new(9.6, 5.2, 100.0), Vec3::new(0.0, 0.0, -1.0)).unwrap();
    let result = scene.exact_pick(near_corner, 6.0).unwrap();
    assert_eq!(result.snap.kind, SnapKind::Endpoint, "{:?}", result.snap);
    assert_eq!(result.snap.position_mm, Vec3::new(10.0, 5.0, 10.0));
}

#[test]
fn overlapping_candidates_are_stable_and_nearest_first() {
    let scene = projected_scene(
        &[
            BoxDefinition {
                id: DefinitionId(2),
                profile_id: FeatureId(21),
                extrusion_id: FeatureId(22),
                size_mm: Vec3::new(10.0, 10.0, 10.0),
            },
            BoxDefinition {
                id: DefinitionId(1),
                profile_id: FeatureId(11),
                extrusion_id: FeatureId(12),
                size_mm: Vec3::new(10.0, 10.0, 10.0),
            },
        ],
        &[
            (OccurrenceId(2), DefinitionId(2), Vec3::new(0.0, 0.0, -20.0)),
            (OccurrenceId(1), DefinitionId(1), Vec3::ZERO),
        ],
    );
    let ray = Ray::new(Vec3::new(5.0, 5.0, 30.0), Vec3::new(0.0, 0.0, -1.0)).unwrap();
    let result = scene.exact_pick(ray, 0.1).unwrap();
    assert_eq!(
        result.primary.reference.instance_path,
        InstancePath::root(OccurrenceId(1))
    );
    assert_eq!(
        result
            .overlapping
            .iter()
            .map(|hit| {
                (
                    hit.reference.instance_path.clone(),
                    hit.reference.element.clone(),
                )
            })
            .collect::<Vec<_>>(),
        vec![
            (
                InstancePath::root(OccurrenceId(1)),
                ElementId::Face {
                    axis: Axis::Z,
                    side: Side::Maximum,
                },
            ),
            (
                InstancePath::root(OccurrenceId(1)),
                ElementId::Face {
                    axis: Axis::Z,
                    side: Side::Minimum,
                },
            ),
            (
                InstancePath::root(OccurrenceId(2)),
                ElementId::Face {
                    axis: Axis::Z,
                    side: Side::Maximum,
                },
            ),
            (
                InstancePath::root(OccurrenceId(2)),
                ElementId::Face {
                    axis: Axis::Z,
                    side: Side::Minimum,
                },
            ),
        ]
    );
    assert_eq!(
        result.overlap_choice(3).unwrap().reference.instance_path,
        InstancePath::root(OccurrenceId(2)),
        "overlap choice must cycle deterministically"
    );
}

#[test]
fn snap_scoring_and_hysteresis_are_deterministic() {
    let scene = projected_scene(
        &[BoxDefinition {
            id: DefinitionId(1),
            profile_id: FeatureId(1),
            extrusion_id: FeatureId(2),
            size_mm: Vec3::new(10.0, 10.0, 10.0),
        }],
        &[(OccurrenceId(1), DefinitionId(1), Vec3::ZERO)],
    );
    let pick = |x| {
        scene
            .exact_pick(
                Ray::new(Vec3::new(x, 0.0, 30.0), Vec3::new(0.0, 0.0, -1.0)).unwrap(),
                2.0,
            )
            .unwrap()
    };
    let policy = SnapPolicy::new(1.0, 2.0).unwrap();
    let mut tracker = SnapTracker::default();

    let acquired = pick(0.5);
    assert_eq!(acquired.snap.kind, SnapKind::Endpoint);
    assert_eq!(acquired.snap.score().kind_rank, 0);
    assert_eq!(
        tracker.update(Some(&acquired), policy).unwrap().kind,
        SnapKind::Endpoint
    );

    let retained = pick(1.5);
    assert_eq!(retained.snap.kind, SnapKind::Endpoint);
    assert_eq!(retained.snap.reference, acquired.snap.reference);
    assert_eq!(
        tracker.update(Some(&retained), policy).unwrap().position_mm,
        acquired.snap.position_mm,
        "release tolerance must retain the original stable snap"
    );

    let released = pick(2.5);
    assert_eq!(
        tracker.update(Some(&released), policy).unwrap().kind,
        SnapKind::Face
    );
    tracker.update(None, policy);
    assert!(tracker.locked().is_none());
}

#[test]
fn invalid_snap_hysteresis_policy_fails_closed() {
    assert!(SnapPolicy::new(f64::NAN, 2.0).is_none());
    assert!(SnapPolicy::new(2.0, 1.0).is_none());
    assert!(SnapPolicy::new(-1.0, 2.0).is_none());
}

#[test]
fn real_and_pseudo_locales_match_the_complete_english_key_set() {
    let english = LocaleCatalog::english();
    let slovak = LocaleCatalog::slovak();
    let hungarian = LocaleCatalog::hungarian();
    let romanian = LocaleCatalog::romanian();
    let german = LocaleCatalog::german();
    let pseudo = LocaleCatalog::pseudo();

    assert!(
        english.key_count() > 400,
        "the complete shell resource must be covered"
    );
    assert_eq!(slovak.validate_complete_against(&english), Ok(()));
    assert_eq!(hungarian.validate_complete_against(&english), Ok(()));
    assert_eq!(romanian.validate_complete_against(&english), Ok(()));
    assert_eq!(german.validate_complete_against(&english), Ok(()));
    assert_eq!(pseudo.validate_complete_against(&english), Ok(()));
    assert_eq!(slovak.key_count(), english.key_count());
    assert_eq!(hungarian.key_count(), english.key_count());
    assert_eq!(romanian.key_count(), english.key_count());
    assert_eq!(german.key_count(), english.key_count());
    assert_eq!(pseudo.key_count(), english.key_count());
    assert_eq!(slovak.text("menu-file"), "Súbor");
    assert_ne!(slovak.text("menu-file"), english.text("menu-file"));
    assert_ne!(hungarian.text("menu-file"), english.text("menu-file"));
    assert_eq!(romanian.text("menu-file"), "Fișier");
    assert_eq!(german.text("menu-file"), "Datei");
}

/// The `$arguments` each message of `locale` names.
fn arguments(locale: &str) -> BTreeMap<&str, BTreeSet<&str>> {
    let mut messages = BTreeMap::<_, BTreeSet<_>>::new();
    let mut key = "";
    for line in locale.lines().filter(|line| !line.starts_with('#')) {
        if let Some((head, _)) = line.split_once(" = ").filter(|_| !line.starts_with(' ')) {
            key = head;
        }
        let named = line.split('$').skip(1);
        let named = named.map(|rest| {
            rest.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .next()
                .unwrap()
        });
        messages.entry(key).or_default().extend(named);
    }
    messages
}

/// An argument the code does not give is shown as it is written: every part drawn in the
/// Slovak window was named "Kváder-1 č. { $number }".
#[test]
fn a_translation_names_no_argument_the_english_message_does_not() {
    let english = arguments(include_str!("../../../locales/en-US.ftl"));
    for (language, locale) in [
        ("sk", include_str!("../../../locales/sk-SK.ftl")),
        ("hu", include_str!("../../../locales/hu-HU.ftl")),
        ("ro", include_str!("../../../locales/ro-RO.ftl")),
        ("de", include_str!("../../../locales/de-DE.ftl")),
    ] {
        let mut messages = arguments(locale);
        // Each language writes its own form of the date, all of which the code gives.
        messages.remove("drawings-sheet-date");
        for (key, named) in messages {
            assert!(named.is_subset(&english[key]), "{language}: {key}");
        }
    }
}

/// The Czech sheet texts cover every key a sheet is titled with, and no other.
#[test]
fn the_czech_sheet_locale_holds_exactly_the_sheet_keys() {
    let english = LocaleCatalog::english();
    let czech = LocaleCatalog::czech_sheets();
    assert!(czech.key_count() > 40 && czech.key_count() < english.key_count());
    assert_eq!(czech.text("drawings-sheet-plan"), "Půdorys");
    assert_eq!(czech.text("title-field-scale"), "Měřítko");
    assert_ne!(
        czech.text("drawings-view-front"),
        english.text("drawings-view-front")
    );
    assert!(!czech.contains("menu-file"));
    assert!(!czech.contains("drawings-unavailable"));
}

#[test]
fn locale_completeness_rejects_missing_and_extra_keys() {
    let reference = LocaleCatalog::parse("app-title = Ketchup\nmenu-file = File").unwrap();
    let missing = LocaleCatalog::parse("app-title = Kečup").unwrap();
    let extra =
        LocaleCatalog::parse("app-title = Kečup\nmenu-file = Súbor\nmenu-unexpected = Neočakávané")
            .unwrap();

    assert_eq!(
        missing.validate_complete_against(&reference),
        Err(InteractionError::InvalidLocaleResource)
    );
    assert_eq!(
        extra.validate_complete_against(&reference),
        Err(InteractionError::InvalidLocaleResource)
    );
}

#[test]
fn pseudo_locale_expands_visible_text_without_rewriting_arguments() {
    let pseudo = LocaleCatalog::pseudo();
    let rendered = pseudo.format(
        "scene-box-count",
        &std::collections::BTreeMap::from([("count", "7".to_owned())]),
    );

    assert!(rendered.starts_with("[!! "));
    assert!(rendered.ends_with(" !!]"));
    assert!(rendered.len() > "Boxes: 7".len() * 2);
    assert!(rendered.contains('7'));
    assert!(!rendered.contains("{ $count }"));
    assert_eq!(pseudo.text("key-f1"), "[!! F1 !!]");
}

fn counted(catalog: &LocaleCatalog, key: &str, count: &str) -> String {
    catalog.format(
        key,
        &std::collections::BTreeMap::from([("count", count.to_owned())]),
    )
}

#[test]
fn a_placeholder_value_is_inserted_once_and_never_read_as_a_placeholder() {
    let catalog = LocaleCatalog::parse("renamed = Renamed { $name } in { $path }").unwrap();
    let rendered = catalog.format(
        "renamed",
        &std::collections::BTreeMap::from([
            ("name", "{ $path }".to_owned()),
            ("path", "C:\\plans\\house.ketchup".to_owned()),
        ]),
    );

    assert_eq!(rendered, "Renamed { $path } in C:\\plans\\house.ketchup");
}

#[test]
fn a_select_takes_the_variant_of_its_number_and_else_its_default() {
    let catalog = LocaleCatalog::parse(
        "parts = Deleted { $count ->\n    [0] no parts\n    [one] { $count } part\n   *[other] { $count } parts\n} · 1 undo step",
    )
    .unwrap();

    assert_eq!(
        counted(&catalog, "parts", "0"),
        "Deleted no parts · 1 undo step"
    );
    assert_eq!(
        counted(&catalog, "parts", "1"),
        "Deleted 1 part · 1 undo step"
    );
    assert_eq!(
        counted(&catalog, "parts", "2"),
        "Deleted 2 parts · 1 undo step"
    );
    assert_eq!(
        counted(&catalog, "parts", "many"),
        "Deleted many parts · 1 undo step"
    );
    for malformed in [
        "parts = { $count ->\n    [one] a part\n}",
        "parts = { $count ->\n   *[other] parts",
        "parts = { $count ->\n   *[one] a part\n   *[other] parts\n}",
    ] {
        assert_eq!(
            LocaleCatalog::parse(malformed),
            Err(InteractionError::InvalidLocaleResource),
            "{malformed}"
        );
    }
}

#[test]
fn a_select_may_also_close_on_an_indented_line() {
    let catalog = LocaleCatalog::parse(
        "parts = Deleted { $count ->\n    [one] { $count } part\n   *[other] { $count } parts\n    } · 1 undo step\nnext = Next",
    )
    .unwrap();

    assert_eq!(
        counted(&catalog, "parts", "1"),
        "Deleted 1 part · 1 undo step"
    );
    assert_eq!(
        counted(&catalog, "parts", "3"),
        "Deleted 3 parts · 1 undo step"
    );
    assert_eq!(counted(&catalog, "next", "3"), "Next");
}

#[test]
fn only_a_brace_that_closes_an_open_select_continues_a_message() {
    for invalid in [
        // A line that starts with an identifier begins a new message, so the
        // select above it is never closed.
        "parts = { $count ->\n   *[other] parts\nnext = }",
        "parts = Plain text\n}",
        "parts = { $count ->\n   *[other] parts\n}\n}",
    ] {
        assert_eq!(
            LocaleCatalog::parse(invalid),
            Err(InteractionError::InvalidLocaleResource),
            "{invalid}"
        );
    }
}

#[test]
fn counted_messages_take_the_plural_form_of_their_language() {
    let english = LocaleCatalog::english();
    let slovak = LocaleCatalog::slovak();

    assert_eq!(
        counted(&english, "digest-deleted", "1"),
        "Deleted 1 occurrence · 1 undo step"
    );
    assert_eq!(
        counted(&english, "digest-deleted", "3"),
        "Deleted 3 occurrences · 1 undo step"
    );
    assert_eq!(
        counted(&slovak, "viewport-context-shared", "2"),
        "Zdieľaný komponent · 2 inštancie · zmeny ovplyvnia všetky"
    );
    assert_eq!(
        counted(&slovak, "viewport-context-shared", "5"),
        "Zdieľaný komponent · 5 inštancií · zmeny ovplyvnia všetky"
    );
    for (count, expected) in [
        ("1", "Vybraný 1 výskyt bez tagu"),
        ("3", "Vybrané 3 výskyty bez tagu"),
        ("5", "Vybraných 5 výskytov bez tagu"),
    ] {
        assert_eq!(
            counted(&slovak, "digest-selected-untagged", count),
            expected
        );
    }
}

fn rendered(catalog: &LocaleCatalog, key: &str, arguments: &[(&'static str, &str)]) -> String {
    catalog.format(
        key,
        &arguments
            .iter()
            .map(|(name, value)| (*name, (*value).to_owned()))
            .collect(),
    )
}

#[test]
fn every_count_inside_an_inflected_phrase_takes_its_plural_form() {
    let english = LocaleCatalog::english();
    let slovak = LocaleCatalog::slovak();
    let column = [("name", "Stĺp")];

    for (count, expected) in [
        ("1", "Vybraný jediný výskyt „Stĺp“"),
        ("2", "Vybrané všetky 2 výskyty „Stĺp“"),
        ("5", "Vybraných všetkých 5 výskytov „Stĺp“"),
    ] {
        let arguments = [column[0], ("count", count)];
        assert_eq!(
            rendered(&slovak, "digest-selected-definition", &arguments),
            expected
        );
    }
    for (count, expected) in [
        ("1", "Selected the only occurrence of “Stĺp”"),
        ("2", "Selected all 2 occurrences of “Stĺp”"),
    ] {
        let arguments = [column[0], ("count", count)];
        assert_eq!(
            rendered(&english, "digest-selected-definition", &arguments),
            expected
        );
    }
    for (count, expected) in [
        ("1", "Jedinečný komponent · 1 inštancia"),
        ("2", "Jedinečný komponent · 2 inštancie"),
        ("5", "Jedinečný komponent · 5 inštancií"),
    ] {
        assert_eq!(counted(&slovak, "viewport-context-unique", count), expected);
    }
    for (dof, expected) in [
        ("1", "zostáva 1 stupeň voľnosti"),
        ("2", "zostávajú 2 stupne voľnosti"),
        ("5", "zostáva 5 stupňov voľnosti"),
    ] {
        let arguments = [("entities", "e1"), ("dof", dof)];
        assert_eq!(
            rendered(
                &slovak,
                "feature-history-sketch-diagnostic-under",
                &arguments
            ),
            format!("Náčrt je nedourčený: na entitách e1 {expected}")
        );
    }
    for (sides, expected) in [("4", "4 strany"), ("6", "6 strán")] {
        let arguments = [("sides", sides)];
        assert_eq!(
            rendered(&slovak, "digest-polygon-sides", &arguments),
            format!("Ďalší mnohouholník: {expected}")
        );
    }
    for (total, expected) in [("1", "z 1 výskytu"), ("3", "z 3 výskytov")] {
        let arguments = [("hidden", "0"), ("total", total)];
        assert_eq!(
            rendered(&slovak, "tags-visibility", &arguments),
            format!("skrytých 0 {expected}")
        );
    }
    for (count, expected) in [
        ("1", "presné: 1 aktuálne teleso / 1 stabilná referencia"),
        ("3", "presné: 3 aktuálne telesá / 3 stabilné referencie"),
        ("5", "presné: 5 aktuálnych telies / 5 stabilných referencií"),
    ] {
        let arguments = [("bodies", count), ("refs", count)];
        assert_eq!(
            rendered(&slovak, "status-exact-current", &arguments),
            expected
        );
    }
    assert_eq!(
        rendered(
            &english,
            "status-exact-current",
            &[("bodies", "1"), ("refs", "1")]
        ),
        "exact: 1 current body / 1 stable ref"
    );
    for (key, one) in [
        (
            "selection-mass-more-missing",
            "…and 1 more part without mass",
        ),
        ("digest-selected-all", "Selected 1 occurrence"),
        ("digest-selected-all-tagged", "Selected 1 tagged occurrence"),
        ("viewport-context-unique", "Unique component · 1 instance"),
    ] {
        assert_eq!(counted(&english, key, "1"), one);
    }
    for (key, one) in [
        ("digest-selected-group", "Selected group “Stĺp” · 1 member"),
        ("outliner-group", "▸ Stĺp    1 member"),
        ("tags-row", "Stĺp (1 occurrence)"),
    ] {
        let arguments = [column[0], ("count", "1")];
        assert_eq!(rendered(&english, key, &arguments), one);
    }
    assert_eq!(
        rendered(
            &english,
            "drawings-parts-not-evaluated",
            &[("count", "1"), ("parts", "Stĺp")]
        ),
        "1 visible part has no exact solid, so the sheet would leave it out: Stĺp. Fix or hide it, or wait until the model is evaluated."
    );
}

#[test]
fn every_narrow_ui_string_is_resolved_from_the_english_resource() {
    let catalog = LocaleCatalog::english();
    for key in [
        "app-title",
        "viewport-label",
        "tool-select",
        "tool-push-pull",
        "help-push-pull",
        "help-camera",
        "selection-none",
        "selection-top-face",
        "selection-other-face",
        "status-ready",
        "status-preview",
        "status-exact-pending",
        "action-smart-push-pull-height",
        "error-preview-stale",
    ] {
        assert!(catalog.contains(key), "missing locale key {key}");
    }
}
