//! Scheduler side of the typed exact-worker protocol: one request, one reply,
//! each checked against the request that produced it.
use super::*;
use crate::protocol::{
    ANY_FRAME_BYTES, DwgInput, DwgOutcome, EvaluatedProgram, ExportReceipt, Frame, GraphInput,
    MAX_REPLY_FRAME_BYTES, MAX_REQUEST_FRAME_BYTES, MeshReceipt, ProgramInput, ProgramOutcome,
    RefineInput, RefineOutcome, ReportOutcome, SkpInput, SkpOutcome, SourceFile,
    SurfaceControlNetWire, UnderlayInput, UnderlayOutcome, UnderlayWriteInput,
    UnderlayWriteOutcome, WorkerFailure, WorkerImportPart, WorkerReply, WorkerRequest,
    encode_frame, protocol_identity, read_frame,
};
use ketchup_rejection::{Reason, dropped};
use std::sync::{Arc, Mutex, PoisonError};

// The handshake is a new worker's first request: its budget also covers starting the
// process and loading the OCCT libraries, which on a loaded machine takes seconds.
pub(crate) const WORKER_START_UP_TIMEOUT: Duration = Duration::from_secs(30);

pub(crate) struct WorkerWriteRequest {
    pub(crate) frame: Vec<u8>,
    pub(crate) acknowledgment: Sender<std::io::Result<()>>,
}

pub(crate) enum WorkerResponse {
    Reply(Box<WorkerReply>),
    Exited,
    TooLarge,
    Malformed(String),
    Transport(String),
}

impl ExactWorkerClient {
    /// Reads an output the worker wrote, whole and with no size limit.
    pub(crate) fn read_output(&mut self, path: &Path, label: &str) -> Result<Vec<u8>, WorkerError> {
        match read_regular_file(path, label) {
            Ok(bytes) => Ok(bytes),
            Err(error) => self.fail(error),
        }
    }

    pub fn spawn(executable: impl AsRef<Path>) -> Result<Self, WorkerError> {
        let executable = guarded_exact_worker_identity(executable.as_ref())?;
        Self::spawn_guarded(executable)
    }

    /// Like [`Self::spawn`], in `budget` instead of the window's memory budget.
    pub fn spawn_within(
        executable: impl AsRef<Path>,
        budget: &std::sync::Arc<memory_budget::MemoryBudget>,
    ) -> Result<Self, WorkerError> {
        let executable = guarded_exact_worker_identity(executable.as_ref())?;
        Self::spawn_guarded_within(executable, exact_worker_memory_bytes(), budget)
    }

    pub(crate) fn spawn_guarded(executable: GuardedExactWorker) -> Result<Self, WorkerError> {
        Self::spawn_guarded_with(executable, exact_worker_memory_bytes())
    }

    /// The worker may commit `memory_limit` bytes; past them it is stopped and the
    /// request fails with [`WorkerError::MemoryLimit`]. What it uses counts in the
    /// window's memory budget, which may stop it too ([`WorkerError::MemoryBudget`]).
    pub(crate) fn spawn_guarded_with(
        executable: GuardedExactWorker,
        memory_limit: usize,
    ) -> Result<Self, WorkerError> {
        Self::spawn_guarded_within(
            executable,
            memory_limit,
            memory_budget::window_memory_budget(),
        )
    }

    fn spawn_guarded_within(
        executable: GuardedExactWorker,
        memory_limit: usize,
        budget: &std::sync::Arc<memory_budget::MemoryBudget>,
    ) -> Result<Self, WorkerError> {
        let working_directory = executable
            .executable
            .parent()
            .expect("canonical exact worker executable has a parent");
        let temp_directory =
            tempfile::tempdir().map_err(|error| WorkerError::Spawn(error.to_string()))?;
        let mut command = Command::new(&executable.executable);
        command
            .current_dir(working_directory)
            .env_clear()
            .env("TEMP", temp_directory.path())
            .env("TMP", temp_directory.path())
            .env("TMPDIR", temp_directory.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // Review 2026-10-26 EX-40: a worker given a share of the budget runs beside
        // others, so OCCT takes one thread in it instead of one per core in each; and
        // on Linux glibc keeps two malloc arenas, not 64 MiB more per thread.
        if memory_limit < exact_worker_memory_bytes() {
            command.env("KETCHUP_EXACT_ONE_THREAD", "1");
        }
        #[cfg(target_os = "linux")]
        command.env("MALLOC_ARENA_MAX", "2");
        let mut child = spawn_limited_worker_command(command, Some(memory_limit))
            .map_err(|error| WorkerError::Spawn(error.to_string()))?;
        let budget = memory_budget::track(budget, &*child);
        let stderr_tail = Some(stderr_tail(child.stderr().take()));
        let stdin = child
            .stdin()
            .take()
            .ok_or_else(|| WorkerError::Spawn("worker stdin was not piped".to_owned()))?;
        let stdout = child
            .stdout()
            .take()
            .ok_or_else(|| WorkerError::Spawn("worker stdout was not piped".to_owned()))?;
        let (write_sender, write_receiver) = mpsc::channel();
        let (response_sender, response_receiver) = mpsc::sync_channel(1);
        spawn_worker_writer(stdin, write_receiver);
        spawn_worker_reader(stdout, response_sender);
        let client = Self {
            child,
            terminated: false,
            write_sender,
            response_receiver,
            memory_limit,
            stderr_tail,
            budget,
            _temp_directory: temp_directory,
        };
        Ok(client)
    }

    pub(crate) fn is_alive(&mut self) -> bool {
        !self.terminated && matches!(self.child.try_wait(), Ok(None))
    }

    /// Handshake: the worker must speak the protocol of this exact build. It is the
    /// first request to a new worker, so its budget includes the worker's start-up.
    pub fn ping(&mut self) -> Result<(), WorkerError> {
        self.ping_with_cancellation(&NEVER_CANCELLED)
    }

    pub(crate) fn ping_with_cancellation(
        &mut self,
        cancelled: &AtomicBool,
    ) -> Result<(), WorkerError> {
        self.ping_within(cancelled, WORKER_START_UP_TIMEOUT)
    }

    /// The handshake within `time`: a caller with a deadline of its own gives it only
    /// what is left of it.
    pub(crate) fn ping_within(
        &mut self,
        cancelled: &AtomicBool,
        time: Duration,
    ) -> Result<(), WorkerError> {
        match self.call(&WorkerRequest::Hello, cancelled, time)? {
            WorkerReply::Hello { protocol } if protocol == protocol_identity() => Ok(()),
            WorkerReply::Hello { protocol } => self.fail_protocol(format!(
                "worker protocol {protocol} differs from scheduler protocol {}",
                protocol_identity()
            )),
            reply => self.unexpected(reply),
        }
    }

    pub(crate) fn simulate_cam_with_cancellation(
        &mut self,
        graph: &ExactBRepGraph,
        request: &CamSimulationWireRequest,
        cancelled: &AtomicBool,
    ) -> Result<CamSimulationWireEvidence, WorkerError> {
        validated_graph(graph)?;
        let request = WorkerRequest::SimulateCam {
            graph: graph.clone(),
            request: Box::new(request.clone()),
        };
        match self.call(&request, cancelled, EXACT_BREP_GRAPH_REQUEST_TIMEOUT)? {
            WorkerReply::Cam(evidence) => Ok(evidence),
            reply => self.unexpected(reply),
        }
    }

    pub(crate) fn evaluate_exact_brep_graph_with_cancellation(
        &mut self,
        graph: &ExactBRepGraph,
        imported_sources: &[(&str, &Path)],
        cancelled: &AtomicBool,
    ) -> Result<WorkerExactBRepGraphResult, WorkerError> {
        let input = graph_input(graph, imported_sources)?;
        let budget = input.budget();
        let request = WorkerRequest::EvaluateGraph(input);
        match self.call(&request, cancelled, budget)? {
            WorkerReply::Graph(result) => Ok(result),
            reply => self.unexpected(reply),
        }
    }

    pub(crate) fn tessellate_exact_brep_graph_with_cancellation(
        &mut self,
        graph: &ExactBRepGraph,
        result_fingerprint: &str,
        output_path: &Path,
        imported_sources: &[(&str, &Path)],
        cancelled: &AtomicBool,
    ) -> Result<StepImportMesh, WorkerError> {
        let input = graph_input(graph, imported_sources)?;
        let budget = input.budget();
        let request = WorkerRequest::TessellateGraph {
            input,
            result_fingerprint: result_fingerprint.to_owned(),
            output: output_path.to_owned(),
        };
        match self.call(&request, cancelled, budget)? {
            WorkerReply::Mesh(receipt) => self.verified_mesh(
                receipt,
                result_fingerprint,
                output_path,
                "exact B-Rep graph mesh",
            ),
            reply => self.unexpected(reply),
        }
    }

    pub(crate) fn volume_mesh_exact_brep_graph_with_cancellation(
        &mut self,
        graph: &ExactBRepGraph,
        result_fingerprint: &str,
        options: ExactVolumeMeshWireOptions,
        output_path: &Path,
        imported_sources: &[(&str, &Path)],
        cancelled: &AtomicBool,
    ) -> Result<WorkerExactVolumeMesh, WorkerError> {
        let input = graph_input(graph, imported_sources)?;
        let budget = input.budget();
        let request = WorkerRequest::VolumeMeshGraph {
            input,
            result_fingerprint: result_fingerprint.to_owned(),
            options,
            output: output_path.to_owned(),
        };
        let receipt = match self.call(&request, cancelled, budget)? {
            WorkerReply::VolumeMesh(receipt) => receipt,
            reply => return self.unexpected(reply),
        };
        let max_tetrahedra = options.max_tetrahedra;
        let maximum_vertices = max_tetrahedra.saturating_mul(4);
        let maximum_boundary_triangles = max_tetrahedra.saturating_mul(4);
        if receipt.result_fingerprint != result_fingerprint
            || !ketchup_model::graph::is_sha256_hex(&receipt.sha256)
            || receipt.vertex_count < 4
            || receipt.tetrahedron_count == 0
            || receipt.tetrahedron_count > max_tetrahedra
            || receipt.boundary_triangle_count == 0
            || receipt.vertex_count > maximum_vertices
            || receipt.boundary_triangle_count > maximum_boundary_triangles
        {
            return self.fail_protocol(format!("invalid volume-mesh receipt {receipt:?}"));
        }
        let encoded = self.read_output(output_path, "volume-mesh output")?;
        if sha256_hex(&encoded) != receipt.sha256 {
            return Err(WorkerError::Transport(
                "exact volume-mesh digest does not match the worker receipt".to_owned(),
            ));
        }
        let mesh = serde_json::from_slice::<WorkerExactVolumeMesh>(&encoded)
            .map_err(|error| WorkerError::Protocol(error.to_string()))?;
        if mesh.schema != EXACT_VOLUME_MESH_WIRE_SCHEMA_V1
            || mesh.graph_digest != graph.graph_digest
            || mesh.source_result_fingerprint != result_fingerprint
            || mesh.mesh_fingerprint != receipt.mesh_fingerprint
            || mesh.vertices_mm.len() as u32 != receipt.vertex_count
            || mesh.tetrahedra.len() as u32 != receipt.tetrahedron_count
            || mesh.boundary_triangles.len() as u32 != receipt.boundary_triangle_count
        {
            return Err(WorkerError::Transport(
                "exact volume mesh does not match the worker receipt or request identity"
                    .to_owned(),
            ));
        }
        Ok(mesh)
    }

    pub(crate) fn export_exact_brep_graph_step_with_cancellation(
        &mut self,
        graph: &ExactBRepGraph,
        result_fingerprint: &str,
        output_path: &Path,
        imported_sources: &[(&str, &Path)],
        cancelled: &AtomicBool,
    ) -> Result<(), WorkerError> {
        let input = graph_input(graph, imported_sources)?;
        let budget = input.budget();
        let request = WorkerRequest::ExportGraphStep {
            input,
            result_fingerprint: result_fingerprint.to_owned(),
            output: output_path.to_owned(),
        };
        match self.call(&request, cancelled, budget)? {
            WorkerReply::Exported(ExportReceipt {
                result_fingerprint: exported,
                sha256: None,
            }) if exported == result_fingerprint => Ok(()),
            reply => self.unexpected(reply),
        }
    }

    pub(crate) fn surface_control_net_with_cancellation(
        &mut self,
        graph: &ExactBRepGraph,
        imported_sources: &[(&str, &Path)],
        cancelled: &AtomicBool,
    ) -> Result<SurfaceControlNetWire, WorkerError> {
        let input = graph_input(graph, imported_sources)?;
        let budget = input.budget();
        match self.call(&WorkerRequest::SurfaceControlNet(input), cancelled, budget)? {
            WorkerReply::ControlNet(net) => {
                let count = usize::try_from(u64::from(net.u_count) * u64::from(net.v_count));
                if count.ok() != Some(net.points_mm.len())
                    || net.weights.len() != net.points_mm.len()
                    || !(net.match_tolerance_mm.is_finite() && net.match_tolerance_mm > 0.0)
                {
                    return self.fail_protocol(format!(
                        "invalid control net of {} x {} with {} points",
                        net.u_count,
                        net.v_count,
                        net.points_mm.len()
                    ));
                }
                Ok(net)
            }
            reply => self.unexpected(reply),
        }
    }

    pub(crate) fn inspect_step_xde_request_with_cancellation(
        &mut self,
        path: &Path,
        source_sha256: &str,
        cancelled: &AtomicBool,
    ) -> Result<StepXdeImportEvidence, WorkerError> {
        let request = WorkerRequest::InspectStepXde(source_file(source_sha256, path));
        let evidence = self.inspect_xde(&request, source_sha256, cancelled)?;
        let (source_sha256, source_unit) = self.xde_identity(&evidence, source_sha256)?;
        let source_byte_len = evidence.source_byte_len;
        let parts = evidence
            .parts
            .into_iter()
            .map(|part| StepXdePartEvidence {
                index: part.index,
                name: part.name.clone(),
                name_from_source: part.name_from_source,
                color: part.color,
                rejected_shapes: rejected_shapes(&part.rejected_shapes),
                repaired_shapes: rejected_shapes(&part.repaired_shapes),
                exact: xde_part_evidence(part, source_sha256, source_byte_len, source_unit),
            })
            .collect();
        let rejected_parts = rejected_parts(evidence.rejected_parts);
        let nodes = evidence
            .nodes
            .into_iter()
            .map(|node| {
                let transform = Transform::from_matrix(node.transform)
                    .ok()
                    .filter(|transform| transform.rigid_inverse().is_some())?;
                Some(StepXdeNodeEvidence {
                    id: node.id,
                    parent_id: node.parent_id,
                    part_index: node.part_index,
                    name: node.name,
                    name_from_source: node.name_from_source,
                    color: node.color,
                    transform,
                })
            })
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| WorkerError::Protocol("STEP XDE transform is not rigid".to_owned()))?;
        Ok(StepXdeImportEvidence {
            source_sha256,
            source_byte_len,
            parts,
            nodes,
            rejected_parts,
        })
    }

    pub(crate) fn inspect_iges_xde_request_with_cancellation(
        &mut self,
        path: &Path,
        source_sha256: &str,
        cancelled: &AtomicBool,
    ) -> Result<IgesXdeImportEvidence, WorkerError> {
        let request = WorkerRequest::InspectIgesXde(source_file(source_sha256, path));
        let evidence = self.inspect_xde(&request, source_sha256, cancelled)?;
        let (source_sha256, source_unit) = self.xde_identity(&evidence, source_sha256)?;
        let source_byte_len = evidence.source_byte_len;
        let parts = evidence
            .parts
            .into_iter()
            .map(|part| IgesXdePartEvidence {
                index: part.index,
                name: part.name.clone(),
                name_from_source: part.name_from_source,
                color: part.color,
                rejected_shapes: rejected_shapes(&part.rejected_shapes),
                repaired_shapes: rejected_shapes(&part.repaired_shapes),
                exact: xde_part_evidence(part, source_sha256, source_byte_len, source_unit),
            })
            .collect();
        let rejected_parts = rejected_parts(evidence.rejected_parts);
        let nodes = evidence
            .nodes
            .into_iter()
            .map(|node| {
                if node.parent_id.is_some() {
                    return None;
                }
                let part_index = node.part_index?;
                let transform = Transform::from_matrix(node.transform)
                    .ok()
                    .filter(|transform| *transform == Transform::identity())?;
                Some(IgesXdeNodeEvidence {
                    id: node.id,
                    part_index,
                    name: node.name,
                    name_from_source: node.name_from_source,
                    color: node.color,
                    transform,
                })
            })
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| {
                WorkerError::Protocol(
                    "IGES XDE evidence is not a flat identity-root model".to_owned(),
                )
            })?;
        Ok(IgesXdeImportEvidence {
            source_sha256,
            source_byte_len,
            parts,
            nodes,
            rejected_parts,
        })
    }

    fn inspect_xde(
        &mut self,
        request: &WorkerRequest,
        source_sha256: &str,
        cancelled: &AtomicBool,
    ) -> Result<StepXdeWorkerEvidence, WorkerError> {
        match self.call_exchange(request, cancelled)? {
            WorkerReply::Xde(evidence)
                if evidence.source_sha256 == source_sha256
                    && evidence
                        .parts
                        .iter()
                        .all(|part| parse_import_body_kind(&part.body_kind).is_some()) =>
            {
                Ok(evidence)
            }
            reply => self.unexpected(reply),
        }
    }

    fn xde_identity(
        &mut self,
        evidence: &StepXdeWorkerEvidence,
        source_sha256: &str,
    ) -> Result<([u8; 32], ImportLengthUnit), WorkerError> {
        let digest = decode_sha256(source_sha256)
            .ok_or_else(|| WorkerError::Protocol("invalid import source SHA-256".to_owned()))?;
        match parse_source_unit(&evidence.source_unit) {
            Some(unit) => Ok((digest, unit)),
            None => self.fail_protocol(format!(
                "unsupported import source unit {}",
                evidence.source_unit
            )),
        }
    }

    pub(crate) fn inspect_step_part_request_with_cancellation(
        &mut self,
        path: &Path,
        source_sha256: &str,
        part_index: Option<u32>,
        cancelled: &AtomicBool,
    ) -> Result<StepImportEvidence, WorkerError> {
        let request = WorkerRequest::InspectStepPart {
            source: source_file(source_sha256, path),
            part_index,
        };
        self.inspect_part(&request, path, source_sha256, cancelled)
    }

    pub(crate) fn inspect_iges_part_request_with_cancellation(
        &mut self,
        path: &Path,
        source_sha256: &str,
        part_index: Option<u32>,
        cancelled: &AtomicBool,
    ) -> Result<StepImportEvidence, WorkerError> {
        let request = WorkerRequest::InspectIgesPart {
            source: source_file(source_sha256, path),
            part_index,
        };
        self.inspect_part(&request, path, source_sha256, cancelled)
    }

    fn inspect_part(
        &mut self,
        request: &WorkerRequest,
        path: &Path,
        source_sha256: &str,
        cancelled: &AtomicBool,
    ) -> Result<StepImportEvidence, WorkerError> {
        let part = match self.call_exchange(request, cancelled)? {
            WorkerReply::ImportPart(part) => part,
            reply => return self.unexpected(reply),
        };
        let source_sha256_bytes = decode_sha256(source_sha256)
            .ok_or_else(|| WorkerError::Protocol("invalid import source SHA-256".to_owned()))?;
        let source_byte_len = std::fs::metadata(path)
            .map_err(|error| WorkerError::Transport(error.to_string()))?
            .len();
        let WorkerImportPart {
            result_fingerprint,
            body_kind,
            topology_counts,
            area_mm2,
            volume_mm3,
            bounds_mm,
            source_unit,
            backend,
            tolerance,
        } = part;
        let (Some(body_kind), Some(source_unit)) = (
            parse_import_body_kind(&body_kind),
            parse_source_unit(&source_unit),
        ) else {
            return self.fail_protocol(format!(
                "invalid imported body kind {body_kind} or unit {source_unit}"
            ));
        };
        if !ketchup_geometry::reference::is_fnv1a64_fingerprint(&result_fingerprint) {
            return self.fail_protocol(format!(
                "invalid imported result fingerprint {result_fingerprint}"
            ));
        }
        Ok(StepImportEvidence {
            source_sha256: source_sha256_bytes,
            source_byte_len,
            source_unit,
            result_fingerprint,
            body_kind,
            solid_count: topology_counts[4],
            topology_counts,
            area_mm2,
            volume_mm3,
            bounds_mm,
            backend,
            tolerance,
        })
    }

    pub(crate) fn tessellate_iges_part_request_with_cancellation(
        &mut self,
        path: &Path,
        source_sha256: &str,
        result_fingerprint: &str,
        output_path: &Path,
        part_index: Option<u32>,
        cancelled: &AtomicBool,
    ) -> Result<ImportedBodyMesh, WorkerError> {
        let request = WorkerRequest::TessellateIgesPart {
            source: source_file(source_sha256, path),
            part_index,
            output: output_path.to_owned(),
        };
        match self.call_exchange(&request, cancelled)? {
            WorkerReply::Mesh(receipt) => self.verified_imported_mesh(
                receipt,
                result_fingerprint,
                output_path,
                "imported IGES display mesh",
            ),
            reply => self.unexpected(reply),
        }
    }

    pub(crate) fn tessellate_step_part_request_with_cancellation(
        &mut self,
        path: &Path,
        source_sha256: &str,
        result_fingerprint: &str,
        output_path: &Path,
        part_index: Option<u32>,
        cancelled: &AtomicBool,
    ) -> Result<ImportedBodyMesh, WorkerError> {
        let request = WorkerRequest::TessellateStepPart {
            source: source_file(source_sha256, path),
            part_index,
            output: output_path.to_owned(),
        };
        match self.call_exchange(&request, cancelled)? {
            WorkerReply::Mesh(receipt) => self.verified_imported_mesh(
                receipt,
                result_fingerprint,
                output_path,
                "imported STEP display mesh",
            ),
            reply => self.unexpected(reply),
        }
    }

    /// The verified mesh of an imported body with its measured faces and edges.
    fn verified_imported_mesh(
        &mut self,
        mut receipt: MeshReceipt,
        result_fingerprint: &str,
        output_path: &Path,
        label: &str,
    ) -> Result<ImportedBodyMesh, WorkerError> {
        let faces = std::mem::take(&mut receipt.faces);
        let edges = std::mem::take(&mut receipt.edges);
        Ok(ImportedBodyMesh {
            mesh: self.verified_mesh(receipt, result_fingerprint, output_path, label)?,
            faces: faces.into_iter().map(Into::into).collect(),
            edges: edges.into_iter().map(Into::into).collect(),
        })
    }

    /// Binds a display mesh file to its receipt and the committed result fingerprint.
    fn verified_mesh(
        &mut self,
        receipt: MeshReceipt,
        result_fingerprint: &str,
        output_path: &Path,
        label: &str,
    ) -> Result<StepImportMesh, WorkerError> {
        if receipt.result_fingerprint != result_fingerprint
            || !ketchup_model::graph::is_sha256_hex(&receipt.sha256)
        {
            return self.fail_protocol(format!("{label} receipt {receipt:?} does not match"));
        }
        let encoded = read_step_import_mesh_output(
            output_path,
            receipt.vertex_count,
            receipt.triangle_count,
            receipt.smooth_side_count,
        )?;
        if sha256_hex(&encoded) != receipt.sha256 {
            return Err(WorkerError::Transport(format!(
                "{label} digest does not match the worker receipt"
            )));
        }
        let mesh = StepImportMesh::decode(&encoded)
            .map_err(|error| WorkerError::Protocol(error.to_string()))?;
        if mesh.vertices_mm.len() as u32 != receipt.vertex_count
            || mesh.triangles.len() as u32 != receipt.triangle_count
        {
            return Err(WorkerError::Transport(format!(
                "{label} size does not match the worker receipt"
            )));
        }
        Ok(mesh)
    }

    pub(crate) fn convert_step_to_iges_request_with_cancellation(
        &mut self,
        source_path: &Path,
        source_sha256: &str,
        output_path: &Path,
        occurrences: usize,
        cancelled: &AtomicBool,
    ) -> Result<Vec<u8>, WorkerError> {
        let request = WorkerRequest::ConvertStepXdeToIges {
            source: source_file(source_sha256, source_path),
            output: output_path.to_owned(),
            occurrences,
        };
        match self.call_exchange(&request, cancelled)? {
            WorkerReply::Exported(ExportReceipt {
                result_fingerprint,
                sha256: None,
            }) if ketchup_geometry::reference::is_fnv1a64_fingerprint(&result_fingerprint) => {}
            reply => return self.unexpected(reply),
        }
        self.read_output(output_path, "exact worker IGES output")
    }

    pub(crate) fn export_step_xde_part_request_with_cancellation(
        &mut self,
        source_path: &Path,
        source_sha256: &str,
        part_index: u32,
        result_fingerprint: &str,
        output_path: &Path,
        cancelled: &AtomicBool,
    ) -> Result<(), WorkerError> {
        let request = WorkerRequest::ExportStepXdePart {
            source: source_file(source_sha256, source_path),
            part_index,
            result_fingerprint: result_fingerprint.to_owned(),
            output: output_path.to_owned(),
        };
        let sha256 = match self.call_exchange(&request, cancelled)? {
            WorkerReply::Exported(ExportReceipt {
                result_fingerprint: exported,
                sha256: Some(sha256),
            }) if exported == result_fingerprint
                && ketchup_model::graph::is_sha256_hex(&sha256) =>
            {
                sha256
            }
            reply => return self.unexpected(reply),
        };
        let bytes = self.read_output(output_path, "exact worker STEP output")?;
        if sha256_hex(&bytes) != sha256 {
            return self.fail_protocol("worker STEP XDE part output hash mismatch".to_owned());
        }
        Ok(())
    }

    pub(crate) fn assemble_step_model_request_with_cancellation(
        &mut self,
        manifest: &StepAssemblyManifest,
        sources: &[PathBuf],
        path: &Path,
        cancelled: &AtomicBool,
    ) -> Result<Vec<u8>, WorkerError> {
        if manifest.parts.len() != sources.len() {
            return Err(WorkerError::Protocol(
                "STEP assembly manifest/source count mismatch".to_owned(),
            ));
        }
        let request = WorkerRequest::AssembleStep {
            manifest: manifest.clone(),
            sources: sources.to_vec(),
            output: path.to_owned(),
        };
        let sha256 = match self.call_exchange(&request, cancelled)? {
            WorkerReply::Exported(ExportReceipt {
                result_fingerprint,
                sha256: Some(sha256),
            }) if ketchup_geometry::reference::is_fnv1a64_fingerprint(&result_fingerprint)
                && ketchup_model::graph::is_sha256_hex(&sha256) =>
            {
                sha256
            }
            reply => return self.unexpected(reply),
        };
        let bytes = self.read_output(path, "exact worker STEP output")?;
        if sha256_hex(&bytes) != sha256 {
            return self.fail_protocol("worker STEP output hash mismatch".to_owned());
        }
        Ok(bytes)
    }

    pub(crate) fn evaluate_program(
        &mut self,
        input: ProgramInput,
        cancelled: &AtomicBool,
        timeout: Duration,
    ) -> Result<ProgramOutcome, WorkerError> {
        match self.call(&WorkerRequest::EvaluateProgram(input), cancelled, timeout)? {
            WorkerReply::Program(outcome) => Ok(*outcome),
            reply => self.unexpected(reply),
        }
    }

    /// `before_exact` asks for the report of an edit whose exact check follows.
    pub(crate) fn report_program(
        &mut self,
        input: EvaluatedProgram,
        before_exact: bool,
        cancelled: &AtomicBool,
        timeout: Duration,
    ) -> Result<ReportOutcome, WorkerError> {
        let request = if before_exact {
            WorkerRequest::ReportBeforeExact(Box::new(input))
        } else {
            WorkerRequest::ReportProgram(Box::new(input))
        };
        match self.call(&request, cancelled, timeout)? {
            WorkerReply::Report(outcome) => Ok(*outcome),
            reply => self.unexpected(reply),
        }
    }

    pub(crate) fn refine_report(
        &mut self,
        input: RefineInput,
        cancelled: &AtomicBool,
        timeout: Duration,
    ) -> Result<RefineOutcome, WorkerError> {
        let request = WorkerRequest::RefineReport(Box::new(input));
        match self.call(&request, cancelled, timeout)? {
            WorkerReply::Refined(outcome) => Ok(*outcome),
            reply => self.unexpected(reply),
        }
    }

    pub(crate) fn convert_dwg(
        &mut self,
        input: DwgInput,
        cancelled: &AtomicBool,
        timeout: Duration,
    ) -> Result<DwgOutcome, WorkerError> {
        match self.call(&WorkerRequest::ConvertDwg(input), cancelled, timeout)? {
            WorkerReply::Dwg(outcome) => Ok(*outcome),
            reply => self.unexpected(reply),
        }
    }

    pub(crate) fn convert_skp(
        &mut self,
        input: SkpInput,
        cancelled: &AtomicBool,
        timeout: Duration,
    ) -> Result<SkpOutcome, WorkerError> {
        match self.call(&WorkerRequest::ConvertSkp(input), cancelled, timeout)? {
            WorkerReply::Skp(outcome) => Ok(*outcome),
            reply => self.unexpected(reply),
        }
    }

    pub(crate) fn read_underlay(
        &mut self,
        input: UnderlayInput,
        cancelled: &AtomicBool,
        timeout: Duration,
    ) -> Result<UnderlayOutcome, WorkerError> {
        match self.call(&WorkerRequest::ReadUnderlay(input), cancelled, timeout)? {
            WorkerReply::Underlay(outcome) => Ok(*outcome),
            reply => self.unexpected(reply),
        }
    }

    pub(crate) fn write_underlay(
        &mut self,
        input: UnderlayWriteInput,
        cancelled: &AtomicBool,
        timeout: Duration,
    ) -> Result<UnderlayWriteOutcome, WorkerError> {
        let request = WorkerRequest::WriteUnderlay(Box::new(input));
        match self.call(&request, cancelled, timeout)? {
            WorkerReply::UnderlayWritten(outcome) => Ok(*outcome),
            reply => self.unexpected(reply),
        }
    }

    pub fn exception_probe(&mut self) -> Result<String, WorkerError> {
        match self.request_with_timeout(
            &WorkerRequest::Exception,
            &NEVER_CANCELLED,
            DEFAULT_WORKER_REQUEST_TIMEOUT,
        )? {
            WorkerReply::Failure(WorkerFailure { code, detail: None })
                if is_geometry_error_code(&code) =>
            {
                Ok(code)
            }
            reply => self.unexpected(reply),
        }
    }

    /// Has the worker hold one block of `bytes`.
    pub fn allocate_probe(&mut self, bytes: u64) -> Result<(), WorkerError> {
        self.allocate_probe_holding(bytes, Duration::ZERO, &NEVER_CANCELLED)
    }

    /// Has the worker hold one block of `bytes` and answer only after `hold`, so it
    /// holds the block in the middle of a request.
    pub fn allocate_probe_holding(
        &mut self,
        bytes: u64,
        hold: Duration,
        cancelled: &AtomicBool,
    ) -> Result<(), WorkerError> {
        self.allocate_probe_within(
            bytes,
            hold,
            cancelled,
            DEFAULT_WORKER_REQUEST_TIMEOUT.saturating_add(hold),
        )
    }

    /// [`Self::allocate_probe_holding`] that waits for the answer only `time`.
    pub fn allocate_probe_within(
        &mut self,
        bytes: u64,
        hold: Duration,
        cancelled: &AtomicBool,
        time: Duration,
    ) -> Result<(), WorkerError> {
        self.call_done(&WorkerRequest::Allocate { bytes, hold }, cancelled, time)
    }

    pub fn begin_killable_job(&mut self, duration: Duration) -> Result<(), WorkerError> {
        let deadline = Instant::now() + DEFAULT_WORKER_REQUEST_TIMEOUT;
        let milliseconds = u64::try_from(duration.as_millis()).unwrap_or(u64::MAX);
        self.write_request_until(&WorkerRequest::Sleep { milliseconds }, deadline)
    }

    pub fn crash(&mut self) -> Result<(), WorkerError> {
        let deadline = Instant::now() + DEFAULT_WORKER_REQUEST_TIMEOUT;
        self.write_request_until(&WorkerRequest::Crash, deadline)?;
        match self.next_response_until(deadline)? {
            WorkerResponse::Exited => self
                .child
                .wait()
                .map(|_| ())
                .map_err(|error| WorkerError::Transport(error.to_string())),
            response => self.fail_response(response),
        }
    }

    pub fn cancel(mut self) -> Result<Duration, WorkerError> {
        let started = Instant::now();
        // Terminate the job without waiting for asynchronous Windows teardown.

        child_process::terminate(&mut *self.child)
            .map_err(|error| WorkerError::Transport(error.to_string()))?;

        Ok(started.elapsed())
    }

    /// Sends one request; a failure reply becomes an error and, unless it is a
    /// geometry refusal or a result too large for one reply, retires the worker.
    pub(crate) fn call(
        &mut self,
        request: &WorkerRequest,
        cancelled: &AtomicBool,
        timeout: Duration,
    ) -> Result<WorkerReply, WorkerError> {
        match self.request_with_timeout(request, cancelled, timeout)? {
            WorkerReply::Failure(failure) => {
                let error = failure_error(failure);
                if matches!(error, WorkerError::Geometry(_)) {
                    Err(error)
                } else {
                    self.fail(error)
                }
            }
            WorkerReply::TooLarge { faces } => Err(WorkerError::ResourceLimit { faces }),
            reply => Ok(reply),
        }
    }

    /// Like [`Self::call`] for an exchange file request, within the time its
    /// size is given ([`WorkerRequest::exchange_budget`]).
    fn call_exchange(
        &mut self,
        request: &WorkerRequest,
        cancelled: &AtomicBool,
    ) -> Result<WorkerReply, WorkerError> {
        let budget = request
            .exchange_budget()
            .unwrap_or(DEFAULT_WORKER_REQUEST_TIMEOUT);
        self.call(request, cancelled, budget)
    }

    /// Like [`Self::call`] for requests whose only success is `Done`.
    pub(crate) fn call_done(
        &mut self,
        request: &WorkerRequest,
        cancelled: &AtomicBool,
        timeout: Duration,
    ) -> Result<(), WorkerError> {
        match self.call(request, cancelled, timeout)? {
            WorkerReply::Done => Ok(()),
            reply => self.unexpected(reply),
        }
    }

    pub(crate) fn request_with_timeout(
        &mut self,
        request: &WorkerRequest,
        cancelled: &AtomicBool,
        timeout: Duration,
    ) -> Result<WorkerReply, WorkerError> {
        // Writing and receiving share one budget; cancellation still polls at 10 ms.
        let deadline = Instant::now() + timeout;
        let _guard = self.budget.as_ref().map(memory_budget::Registration::busy);
        self.write_request_until_with_cancellation(request, deadline, cancelled, timeout)?;
        match self.next_response_until_with_cancellation(deadline, cancelled, timeout)? {
            WorkerResponse::Reply(reply) => Ok(*reply),
            WorkerResponse::Exited => self.fail(WorkerError::WorkerExited),
            response => self.fail_response(response),
        }
    }

    fn fail_response<T>(&mut self, response: WorkerResponse) -> Result<T, WorkerError> {
        match response {
            WorkerResponse::Reply(reply) => self.unexpected(*reply),
            WorkerResponse::Exited => self.fail(WorkerError::WorkerExited),
            WorkerResponse::TooLarge => self.fail(WorkerError::ResponseTooLarge {
                max_bytes: MAX_REPLY_FRAME_BYTES,
            }),
            WorkerResponse::Malformed(message) => {
                self.fail(WorkerError::MalformedTransport(message))
            }
            WorkerResponse::Transport(message) => self.fail(WorkerError::Transport(message)),
        }
    }

    fn write_request_until(
        &mut self,
        request: &WorkerRequest,
        deadline: Instant,
    ) -> Result<(), WorkerError> {
        self.write_request_until_with_cancellation(
            request,
            deadline,
            &NEVER_CANCELLED,
            DEFAULT_WORKER_REQUEST_TIMEOUT,
        )
    }

    fn write_request_until_with_cancellation(
        &mut self,
        request: &WorkerRequest,
        deadline: Instant,
        cancelled: &AtomicBool,
        timeout: Duration,
    ) -> Result<(), WorkerError> {
        self.ensure_not_cancelled(cancelled)?;
        // A DWG or SketchUp file, a program or a model of any size goes to the program
        // worker, which reads any frame: the job's memory limit bounds what it holds.
        let max_bytes = match request {
            WorkerRequest::ConvertDwg(_)
            | WorkerRequest::ConvertSkp(_)
            | WorkerRequest::EvaluateProgram(_)
            | WorkerRequest::ReportProgram(_)
            | WorkerRequest::ReportBeforeExact(_)
            | WorkerRequest::RefineReport(_)
            | WorkerRequest::ReadUnderlay(_)
            | WorkerRequest::WriteUnderlay(_) => ANY_FRAME_BYTES,
            _ => MAX_REQUEST_FRAME_BYTES,
        };
        let frame = encode_frame(request, max_bytes)
            .map_err(|error| WorkerError::Protocol(error.to_string()))?;
        let (acknowledgment, receiver) = mpsc::channel();
        if self
            .write_sender
            .send(WorkerWriteRequest {
                frame,
                acknowledgment,
            })
            .is_err()
        {
            self.ensure_not_cancelled(cancelled)?;
            return self.fail(WorkerError::MalformedTransport(
                "worker request writer disconnected".to_owned(),
            ));
        }
        loop {
            self.ensure_not_cancelled(cancelled)?;
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return self.fail(WorkerError::RequestTimedOut(timeout));
            }
            match receiver.recv_timeout(remaining.min(CANCELLATION_POLL_INTERVAL)) {
                Ok(result) => {
                    self.ensure_not_cancelled(cancelled)?;
                    return match result {
                        Ok(()) => Ok(()),
                        Err(error) => self.fail(WorkerError::Transport(error.to_string())),
                    };
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    self.ensure_not_cancelled(cancelled)?;
                    return self.fail(WorkerError::MalformedTransport(
                        "worker request writer disconnected before acknowledging the write"
                            .to_owned(),
                    ));
                }
            }
        }
    }

    fn next_response_until(&mut self, deadline: Instant) -> Result<WorkerResponse, WorkerError> {
        self.next_response_until_with_cancellation(
            deadline,
            &NEVER_CANCELLED,
            DEFAULT_WORKER_REQUEST_TIMEOUT,
        )
    }

    fn next_response_until_with_cancellation(
        &mut self,
        deadline: Instant,
        cancelled: &AtomicBool,
        timeout: Duration,
    ) -> Result<WorkerResponse, WorkerError> {
        loop {
            self.ensure_not_cancelled(cancelled)?;
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return self.fail(WorkerError::RequestTimedOut(timeout));
            }
            match self
                .response_receiver
                .recv_timeout(remaining.min(CANCELLATION_POLL_INTERVAL))
            {
                Ok(response) => {
                    self.ensure_not_cancelled(cancelled)?;
                    return Ok(response);
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    self.ensure_not_cancelled(cancelled)?;
                    return self.fail(WorkerError::MalformedTransport(
                        "worker response reader disconnected without a terminal event".to_owned(),
                    ));
                }
            }
        }
    }

    pub(crate) fn ensure_not_cancelled(
        &mut self,
        cancelled: &AtomicBool,
    ) -> Result<(), WorkerError> {
        if cancelled.load(Ordering::Acquire) {
            self.fail(WorkerError::Cancelled)
        } else {
            Ok(())
        }
    }

    pub(crate) fn unexpected<T>(&mut self, reply: WorkerReply) -> Result<T, WorkerError> {
        self.fail(unexpected_reply(&reply))
    }

    fn fail_protocol<T>(&mut self, response: String) -> Result<T, WorkerError> {
        self.fail(WorkerError::Protocol(response))
    }

    /// Stops the worker; one that died of a failed allocation, or that the memory
    /// watch killed (macOS), fails with [`WorkerError::MemoryLimit`] instead of `error`,
    /// and one the window's memory budget stopped with [`WorkerError::MemoryBudget`].
    /// A timed-out worker is asked too: a failed allocation calls abort(), which on
    /// Windows holds the process for seconds while it files an error report, so the
    /// request's time can run out before the worker exits (R1122ac, review §4 P3).
    fn fail<T>(&mut self, error: WorkerError) -> Result<T, WorkerError> {
        self.terminate_worker();
        if matches!(error, WorkerError::Cancelled) {
            return Err(error);
        }
        if let Some(stop) = self
            .budget
            .as_ref()
            .and_then(memory_budget::Registration::stopped)
        {
            return Err(WorkerError::MemoryBudget(stop));
        }
        if process_wrap::std::memory_limit_exceeded(&*self.child) {
            return Err(WorkerError::MemoryLimit {
                bytes: self.memory_limit,
            });
        }
        let wait = stderr_wait(&error);
        let tail = self
            .stderr_tail
            .take()
            .map(|tail| tail.within(wait))
            .unwrap_or_default();
        if String::from_utf8_lossy(&tail).contains("memory allocation of") {
            return Err(WorkerError::MemoryLimit {
                bytes: self.memory_limit,
            });
        }
        Err(error)
    }

    pub(crate) fn terminate_worker(&mut self) {
        self.terminated = true; // Never reuse a job whose termination has started.
        // It has exited already, or ends with its parent (exit_with_parent).
        dropped(
            child_process::terminate(&mut *self.child),
            Reason::AlreadyEnded,
        );
    }
}

/// How long a dead worker's standard error may take to arrive.
const STDERR_WAIT: Duration = Duration::from_secs(3);

/// How long a worker that failed with `error` is waited for to end its standard
/// error. A timed-out worker is not: Windows ends a killed process seconds after
/// TerminateJobObject, and a check past its deadline waited here each time
/// (nightly 2026-11-23). A failed allocation names itself before abort() holds
/// the worker, so its line has been read already.
pub(crate) fn stderr_wait(error: &WorkerError) -> Duration {
    if matches!(error, WorkerError::RequestTimedOut(_)) {
        Duration::ZERO
    } else {
        STDERR_WAIT
    }
}

/// Bytes of standard error kept: enough for the allocation failure message.
const STDERR_TAIL_BYTES: usize = 4096;

/// The last bytes of a worker's standard error: those read so far, and the end of
/// the stream, which comes when the worker has exited.
pub(crate) struct StderrTail {
    read: Arc<Mutex<Vec<u8>>>,
    ended: Receiver<Vec<u8>>,
}

impl StderrTail {
    /// The bytes once the stream ends, or those read by then after `wait`.
    fn within(self, wait: Duration) -> Vec<u8> {
        match self.ended.recv_timeout(wait) {
            Ok(tail) => tail,
            // Not ended yet, or its reader is gone: what it read is the tail.
            Err(mpsc::RecvTimeoutError::Timeout | mpsc::RecvTimeoutError::Disconnected) => {
                read_so_far(&self.read)
            }
        }
    }
}

fn read_so_far(read: &Mutex<Vec<u8>>) -> Vec<u8> {
    read.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// Collects the last bytes of the worker's standard error as they arrive.
pub(crate) fn stderr_tail(stderr: Option<impl std::io::Read + Send + 'static>) -> StderrTail {
    let (sender, ended) = mpsc::sync_channel(1);
    let read = Arc::new(Mutex::new(Vec::new()));
    if let Some(mut stderr) = stderr {
        let tail = Arc::clone(&read);
        std::thread::spawn(move || {
            let mut buffer = [0_u8; 1024];
            while let Ok(read) = stderr.read(&mut buffer) {
                if read == 0 {
                    break;
                }
                let mut tail = tail.lock().unwrap_or_else(PoisonError::into_inner);
                tail.extend_from_slice(&buffer[..read]);
                let excess = tail.len().saturating_sub(STDERR_TAIL_BYTES);
                tail.drain(..excess);
            }
            // The client is gone and no longer reports the worker's end.
            dropped(sender.send(read_so_far(&tail)), Reason::NobodyWaiting);
        });
    }
    StderrTail { read, ended }
}

pub(crate) fn unexpected_reply(reply: &WorkerReply) -> WorkerError {
    let summary = format!("{reply:?}").chars().take(240).collect::<String>();
    WorkerError::Protocol(format!("unexpected worker reply {summary}"))
}

fn failure_error(failure: WorkerFailure) -> WorkerError {
    if !is_geometry_error_code(&failure.code) {
        return WorkerError::Protocol(format!("worker refused the request: {}", failure.code));
    }
    match failure.detail {
        None => WorkerError::Geometry(failure.code),
        Some(detail) => WorkerError::Geometry(format!(
            "{}; operation={}; diagnostic={}; input_digest={}; backend={}",
            failure.code, detail.operation, detail.diagnostic, detail.input_digest, detail.backend
        )),
    }
}

fn validated_graph(graph: &ExactBRepGraph) -> Result<(), WorkerError> {
    graph
        .validate()
        .map_err(|error| WorkerError::Protocol(error.to_string()))
}

fn graph_input(
    graph: &ExactBRepGraph,
    imported_sources: &[(&str, &Path)],
) -> Result<GraphInput, WorkerError> {
    validated_graph(graph)?;
    Ok(GraphInput {
        graph: graph.clone(),
        sources: imported_sources
            .iter()
            .map(|(sha256, path)| source_file(sha256, path))
            .collect(),
    })
}

pub(crate) fn source_file(sha256: &str, path: &Path) -> SourceFile {
    SourceFile {
        sha256: sha256.to_owned(),
        path: path.to_owned(),
    }
}

fn parse_source_unit(unit: &str) -> Option<ImportLengthUnit> {
    match unit {
        "millimetre" => Some(ImportLengthUnit::Millimetre),
        "centimetre" => Some(ImportLengthUnit::Centimetre),
        "metre" => Some(ImportLengthUnit::Metre),
        "inch" => Some(ImportLengthUnit::Inch),
        "foot" => Some(ImportLengthUnit::Foot),
        _ => None,
    }
}

fn xde_part_evidence(
    part: StepXdeWorkerPart,
    source_sha256: [u8; 32],
    source_byte_len: u64,
    source_unit: ImportLengthUnit,
) -> StepImportEvidence {
    StepImportEvidence {
        source_sha256,
        source_byte_len,
        source_unit,
        result_fingerprint: part.result_fingerprint,
        body_kind: parse_import_body_kind(&part.body_kind).expect("worker body kind was validated"),
        solid_count: part.solid_count,
        topology_counts: part.topology_counts,
        area_mm2: part.area_mm2,
        volume_mm3: part.volume_mm3,
        bounds_mm: part.bounds_mm,
        backend: part.backend,
        tolerance: part.tolerance,
    }
}

fn rejected_shapes(
    shapes: &[crate::StepXdeRejectedShape],
) -> Vec<ketchup_model::import::ImportRejectedShape> {
    shapes
        .iter()
        .map(|shape| ketchup_model::import::ImportRejectedShape {
            ordinal: shape.ordinal,
            kind: shape.kind.clone(),
            source_entity: shape.source_entity,
            reason: shape.reason.clone(),
        })
        .collect()
}

fn rejected_parts(
    parts: Vec<crate::StepXdeRejectedPart>,
) -> Vec<ketchup_model::import::ImportRejectedPart> {
    parts
        .into_iter()
        .map(|part| ketchup_model::import::ImportRejectedPart {
            index: part.index,
            name: part.name,
            reason: part.reason,
        })
        .collect()
}

fn spawn_worker_writer(mut stdin: ChildStdin, receiver: Receiver<WorkerWriteRequest>) {
    std::thread::spawn(move || {
        while let Ok(request) = receiver.recv() {
            let result = stdin.write_all(&request.frame).and_then(|()| stdin.flush());
            let failed = result.is_err();
            // The request was given up; a failed write still ends the loop.
            dropped(request.acknowledgment.send(result), Reason::NobodyWaiting);
            if failed {
                break;
            }
        }
    });
}

fn spawn_worker_reader(stdout: ChildStdout, sender: mpsc::SyncSender<WorkerResponse>) {
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        loop {
            let response = match read_frame::<WorkerReply>(&mut reader, MAX_REPLY_FRAME_BYTES) {
                Frame::Message(reply) => WorkerResponse::Reply(Box::new(reply)),
                Frame::Closed => WorkerResponse::Exited,
                Frame::TooLarge => WorkerResponse::TooLarge,
                Frame::Malformed(message) => WorkerResponse::Malformed(message),
                Frame::Transport(message) => WorkerResponse::Transport(message),
            };
            let terminal = !matches!(response, WorkerResponse::Reply(_));
            if sender.send(response).is_err() || terminal {
                break;
            }
        }
    });
}

impl Drop for ExactWorkerClient {
    fn drop(&mut self) {
        // Do not block cancellation on Windows kernel teardown.
        // It has exited already, or ends with its parent (exit_with_parent).
        dropped(
            child_process::terminate(&mut *self.child),
            Reason::AlreadyEnded,
        );
    }
}
