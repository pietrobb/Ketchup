use super::*;

// #2985 SI-1: the review built every part, then inspecting, tessellating
// and exporting each built it again, check, bounds and volume included; on
// a 19-part STEP that was 63 of the 80 s evaluation took. A part is now
// built once for every request about it, and each answers for one result.
#[test]
fn a_worker_builds_an_imported_part_once_for_its_review_inspection_mesh_and_export() {
    let corpus = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../corpora/r0/step/independent-xde-assembly.step");
    let step = SourceFile {
        sha256: sha256_hex(&std::fs::read(&corpus).unwrap()),
        path: corpus,
    };
    let output = tempfile::tempdir().unwrap();
    let backend = ExactBackend::new();
    let mut pairs = pair_query::PairQuerySession::default();
    let mut read = SourceDocument::default();
    let mut send = |request| handle_request(&backend, &mut pairs, &mut read, request).unwrap();

    let before = source_document::parts_built_on_this_thread();
    let WorkerReply::Xde(evidence) = send(WorkerRequest::InspectStepXde(step.clone())) else {
        panic!("the STEP source inspects as XDE");
    };
    assert_eq!(evidence.parts.len(), 2);
    for index in 0..2 {
        let part_index = Some(index);
        let WorkerReply::ImportPart(inspected) = send(WorkerRequest::InspectStepPart {
            source: step.clone(),
            part_index,
        }) else {
            panic!("part {index} inspects");
        };
        let WorkerReply::Mesh(mesh) = send(WorkerRequest::TessellateStepPart {
            source: step.clone(),
            part_index,
            output: output.path().join(format!("part-{index}.bin")),
        }) else {
            panic!("part {index} tessellates");
        };
        assert_eq!(mesh.result_fingerprint, inspected.result_fingerprint);
        // R1223og-PP-16: its faces and edges come measured, every one once.
        assert_eq!(
            [mesh.edges.len(), mesh.faces.len()].map(|count| count as u32),
            [inspected.topology_counts[1], inspected.topology_counts[2]]
        );
        let reviewed = &evidence.parts[index as usize];
        assert_eq!(
            (reviewed.index, &reviewed.result_fingerprint),
            (index, &inspected.result_fingerprint)
        );
        send(WorkerRequest::ExportStepXdePart {
            source: step.clone(),
            part_index: index,
            result_fingerprint: inspected.result_fingerprint.clone(),
            output: output.path().join(format!("part-{index}.step")),
        });
    }
    assert_eq!(source_document::parts_built_on_this_thread() - before, 2);
}
