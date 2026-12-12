//! A material name is the user's own text, as set in the window: spaces,
//! brackets, a slash, a comma, `;`, `=` and any letters export, and each file
//! reads it back unchanged. Only a name no file can carry is refused, naming
//! the part and the material.

use crate::fabrication_validation::{
    GRAPH_BOOLEAN, GRAPH_LEFT, GRAPH_RIGHT, circular_drill_document,
    exact_graph_document_fabrication_projection, general_report, project_shown,
};
use ketchup_manufacturing::fabrication::{GeneralFabricationError, MATERIAL_DIMENSION_V1};
use ketchup_model::document::{
    CanonicalCommand, ClassificationCategoryId, ClassificationDimensionId, CommandBatch,
    DocumentStore, InstancePath, OccurrenceId,
};
use ketchup_model::exact_product::ExactResultRegistry;
use ketchup_model::tolerance::TolerancePolicy;

const MATERIAL_DIMENSION: ClassificationDimensionId = ClassificationDimensionId(960);
const MATERIAL_CATEGORY: ClassificationCategoryId = ClassificationCategoryId(961);

/// A veneered board as a supplier names it, in Slovak, with the characters a
/// `key=value;` line, XML and JSON each give a meaning to.
const MATERIAL: &str = "Dyhovaná doska TREND NATUR Dub (JAF 15177/0032, 2800x2070); \
                        hrúbka=19 mm, 100 % <ľščťžýáíéúäôň & \"ÔĽ\"> 'x'";

/// The circular drilling document with `material` on `occurrences`, each
/// piece with a production code.
fn document_with_material(material: &str, occurrences: &[OccurrenceId]) -> DocumentStore {
    let mut document = circular_drill_document();
    document
        .apply_batch(&CommandBatch::new(
            std::iter::once(CanonicalCommand::UpsertClassificationDimension {
                id: MATERIAL_DIMENSION,
                name: MATERIAL_DIMENSION_V1.to_owned(),
                categories: vec![(MATERIAL_CATEGORY, material.to_owned())],
            })
            .chain(occurrences.iter().map(|&occurrence_id| {
                CanonicalCommand::SetOccurrenceClassification {
                    occurrence_id,
                    dimension_id: MATERIAL_DIMENSION,
                    category_id: Some(MATERIAL_CATEGORY),
                }
            }))
            .chain([GRAPH_LEFT, GRAPH_RIGHT].map(|occurrence_id| {
                CanonicalCommand::SetProductionCode {
                    instance_path: InstancePath::root(occurrence_id),
                    code: Some(format!("{:012}", occurrence_id.0)),
                }
            }))
            .collect(),
        ))
        .unwrap();
    document
}

/// The value of `key` in each `key=value;…` line, with `%XX` read back.
fn record_values(text: &str, key: &str) -> Vec<String> {
    text.lines()
        .flat_map(|line| line.split(';'))
        .filter_map(|field| field.strip_prefix(key)?.strip_prefix('='))
        .map(|value| {
            let mut bytes = Vec::new();
            let mut rest = value.as_bytes();
            while let Some((&byte, tail)) = rest.split_first() {
                if byte == b'%' {
                    let hex = std::str::from_utf8(&tail[..2]).unwrap();
                    bytes.push(u8::from_str_radix(hex, 16).unwrap());
                    rest = &tail[2..];
                } else {
                    bytes.push(byte);
                    rest = tail;
                }
            }
            String::from_utf8(bytes).unwrap()
        })
        .collect()
}

/// The XML text between each `before` and the next `"` or `<`, unescaped.
fn xml_values(xml: &str, before: &str) -> Vec<String> {
    xml.split(before)
        .skip(1)
        .map(|rest| {
            rest[..rest.find(['"', '<']).unwrap()]
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&quot;", "\"")
                .replace("&apos;", "'")
                .replace("&amp;", "&")
        })
        .collect()
}

#[test]
fn an_ordinary_material_name_exports_and_reads_back_unchanged_from_every_file() {
    let (snapshot, projection) = exact_graph_document_fabrication_projection(
        document_with_material(MATERIAL, &[GRAPH_LEFT, GRAPH_RIGHT]),
        "material-names",
        GRAPH_BOOLEAN,
    );
    assert_eq!(projection.bom.rows.len(), 1);
    assert_eq!(projection.bom.rows[0].material_key, MATERIAL);

    let bom = String::from_utf8(projection.bom_export(&snapshot).unwrap()).unwrap();
    assert_eq!(record_values(&bom, "material"), [MATERIAL], "{bom}");
    // The name stays inside its own field: the row still ends with its evidence.
    assert_eq!(record_values(&bom, "evidence").len(), 1, "{bom}");

    let svg = String::from_utf8(projection.drawing_svg(&snapshot).unwrap()).unwrap();
    assert_eq!(xml_values(&svg, "material: "), [MATERIAL], "{svg}");

    let btlx = String::from_utf8(projection.btlx_2_3_1_export(&snapshot).unwrap()).unwrap();
    assert_eq!(xml_values(&btlx, " Material=\""), [MATERIAL], "{btlx}");

    let job = projection.production_job(&snapshot, &[]).unwrap();
    let job: serde_json::Value = serde_json::from_str(&job.to_string()).unwrap();
    for part in job["parts"].as_array().unwrap() {
        assert_eq!(part["material_key"], MATERIAL);
    }
}

#[test]
fn a_material_name_with_a_line_break_is_refused_naming_the_part_and_the_material() {
    let material = "Oak board\nsecond line";
    let document = document_with_material(material, &[GRAPH_RIGHT]);
    let snapshot = document.current();
    let tolerance = TolerancePolicy::default();
    let report = general_report(&snapshot, &[], tolerance);
    let refused = project_shown(
        &snapshot,
        &ExactResultRegistry::default(),
        &[],
        &report,
        tolerance,
    );
    assert_eq!(
        refused,
        Err(GeneralFabricationError::MaterialNameUnusable {
            part: "Occurrence 47".to_owned(),
            material: material.to_owned(),
        })
    );
    let message = refused.unwrap_err().to_string();
    for named in ["Occurrence 47", "Oak board\\nsecond line", "line break"] {
        assert!(message.contains(named), "{message}");
    }
}
