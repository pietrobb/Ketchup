//! The vertices of a geometry the scene draws: in memory until they are wholly on the
//! GPU, then only there. Kept in memory as well, a 10M-triangle STL held 1.7 GB in the
//! window besides the GPU's copy (review 2026-12-02 R1202ac-STL-1301).
//!
//! A corner its triangles share is one vertex, which they name by index: three vertices
//! a triangle, the GPU held 1.68 GB of that STL's, its 5M corners once with the indices
//! some 0.4 GB.

use super::{EDGE_VERTEX_BYTES, EdgeVertex, RENDER_VERTEX_BYTES, RenderVertex, byte_count};
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// `kind` and a 128-bit hash of the geometry: short to clone and compare,
/// where the geometry written out as text took ~100 MB on a 655k-triangle
/// import and the plan cloned and compared it in every rebuild (~120 ms in
/// each frame after an edit).
pub(super) fn geometry_fingerprint(
    kind: &str,
    vertices: &[RenderVertex],
    indices: &[u32],
    edge_vertices: &[EdgeVertex],
) -> String {
    let mut hash = GeometryHash::new();
    hash.count(vertices.len());
    for vertex in vertices {
        hash.floats(vertex.position.into_iter().chain(vertex.normal));
    }
    hash.count(indices.len());
    for index in indices {
        hash.word(*index);
    }
    let pictures = vertices.iter().any(|vertex| vertex.picture[2] > 0.0);
    hash.count(usize::from(pictures));
    if pictures {
        for vertex in vertices {
            hash.floats(vertex.picture);
        }
    }
    let colors = vertices.iter().any(|vertex| vertex.color[3] > 0.0);
    hash.count(usize::from(colors));
    if colors {
        for vertex in vertices.iter().step_by(3) {
            hash.floats(vertex.color);
        }
    }
    hash.count(edge_vertices.len());
    for edge in edge_vertices.iter().step_by(6) {
        hash.floats(edge.start.into_iter().chain(edge.end));
    }
    hash.finish(kind)
}

/// Two SipHashes of the same words, apart by their first byte.
struct GeometryHash {
    hashers: [std::hash::DefaultHasher; 2],
    buffer: Vec<u8>,
}

impl GeometryHash {
    const BUFFER: usize = 1 << 16;

    fn new() -> Self {
        use std::hash::Hasher as _;
        let mut hashers = [
            std::hash::DefaultHasher::new(),
            std::hash::DefaultHasher::new(),
        ];
        hashers[0].write_u8(0);
        hashers[1].write_u8(1);
        Self {
            hashers,
            buffer: Vec::with_capacity(Self::BUFFER),
        }
    }

    fn word(&mut self, word: u32) {
        self.buffer.extend_from_slice(&word.to_le_bytes());
        if self.buffer.len() >= Self::BUFFER {
            self.flush();
        }
    }

    fn floats(&mut self, values: impl IntoIterator<Item = f32>) {
        for value in values {
            self.word(value.to_bits());
        }
    }

    fn count(&mut self, count: usize) {
        for word in (count as u64).to_le_bytes().chunks_exact(4) {
            self.word(u32::from_le_bytes([word[0], word[1], word[2], word[3]]));
        }
    }

    fn flush(&mut self) {
        use std::hash::Hasher as _;
        for hasher in &mut self.hashers {
            hasher.write(&self.buffer);
        }
        self.buffer.clear();
    }

    fn finish(mut self, kind: &str) -> String {
        use std::hash::Hasher as _;
        self.flush();
        let [first, second] = self.hashers.map(|hasher| hasher.finish());
        format!("{kind}:{first:016x}{second:016x}")
    }
}

/// Vertex buffers of whole triangles, each with its vertex count.
pub(super) type Buffers = Vec<(wgpu::Buffer, u32)>;

/// The face buffers of a geometry, a vertex and an index buffer for each of its parts.
pub(super) type FaceBuffers = Vec<FaceBuffer>;

/// A part of a geometry's triangles on the GPU: its vertices, and three indices into
/// them a triangle.
#[derive(Clone)]
pub(super) struct FaceBuffer {
    pub(super) vertices: wgpu::Buffer,
    pub(super) indices: wgpu::Buffer,
    pub(super) index_count: u32,
}

/// Most triangles in one part of a geometry: its corners, even none shared, fit in a
/// 256 MiB buffer, the size every GPU allows.
const PART_TRIANGLES: usize = 1 << 20;

const INDEX_BYTES: u64 = 4;

/// A part of a geometry's triangles: each different corner once, and three indices into
/// them a triangle.
pub(super) struct FacePart {
    pub(super) vertices: Vec<RenderVertex>,
    pub(super) indices: Vec<u32>,
}

impl FacePart {
    /// The parts of `corners`, three a triangle, each corner the same in every value
    /// kept once.
    pub(super) fn of(corners: &[RenderVertex]) -> Vec<Self> {
        corners
            .chunks(3 * PART_TRIANGLES)
            .map(|corners| {
                let mut known = HashMap::<[u32; 14], u32>::with_capacity(corners.len() / 2);
                let mut vertices = Vec::new();
                // A part has at most 3 * PART_TRIANGLES corners, so its count fits a u32.
                let mut next = 0_u32;
                let indices = corners
                    .iter()
                    .map(|corner| {
                        *known.entry(bits(corner)).or_insert_with(|| {
                            vertices.push(*corner);
                            next += 1;
                            next - 1
                        })
                    })
                    .collect();
                vertices.shrink_to_fit();
                Self { vertices, indices }
            })
            .collect()
    }
}

fn bits(vertex: &RenderVertex) -> [u32; 14] {
    let mut bits = [0; 14];
    let values = vertex
        .position
        .iter()
        .chain(&vertex.normal)
        .chain(&vertex.color)
        .chain(&vertex.picture);
    for (bit, value) in bits.iter_mut().zip(values) {
        *bit = value.to_bits();
    }
    bits
}

/// A geometry's face and edge vertices, and where they are.
pub(super) struct GeometryVertices {
    /// The vertices and indices of each part of its faces.
    parts: Vec<(usize, usize)>,
    edges: usize,
    place: Mutex<Place>,
}

enum Place {
    Memory {
        faces: Vec<FacePart>,
        edges: Vec<EdgeVertex>,
    },
    /// Written whole into these buffers of `device`; every renderer on it draws from
    /// them, the window's and the one that makes the AI's picture of it.
    Gpu {
        device: wgpu::Device,
        faces: FaceBuffers,
        edges: Buffers,
    },
}

impl std::fmt::Debug for GeometryVertices {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("GeometryVertices")
            .field("parts", &self.parts)
            .field("edges", &self.edges)
            .finish_non_exhaustive()
    }
}

impl GeometryVertices {
    /// Of the face parts `faces` and `edges`.
    pub(super) fn new(faces: Vec<FacePart>, edges: Vec<EdgeVertex>) -> Self {
        Self {
            parts: faces
                .iter()
                .map(|part| (part.vertices.len(), part.indices.len()))
                .collect(),
            edges: edges.len(),
            place: Mutex::new(Place::Memory { faces, edges }),
        }
    }

    /// How many corners its triangles have, three a triangle.
    pub(super) fn corners(&self) -> usize {
        self.parts.iter().map(|(_, indices)| indices).sum()
    }

    /// The bytes of its face vertices and indices.
    #[cfg(test)]
    pub(super) fn face_bytes(&self) -> u64 {
        self.parts
            .iter()
            .map(|(vertices, indices)| {
                byte_count(*vertices, RENDER_VERTEX_BYTES) + byte_count(*indices, INDEX_BYTES)
            })
            .sum()
    }

    /// How many edge vertices it has, six a line.
    #[cfg(test)]
    pub(super) const fn edges(&self) -> usize {
        self.edges
    }

    fn place(&self) -> MutexGuard<'_, Place> {
        // A renderer that panicked holding it left the vertices whole: they are
        // replaced at once, never written in part.
        self.place.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What `read` makes of the face parts and edge vertices while they are in memory.
    pub(super) fn in_memory<R>(
        &self,
        read: impl FnOnce(&[FacePart], &[EdgeVertex]) -> R,
    ) -> Option<R> {
        match &*self.place() {
            Place::Memory { faces, edges } => Some(read(faces, edges)),
            Place::Gpu { .. } => None,
        }
    }

    /// Its buffers on `device`, once written whole there.
    pub(super) fn on_gpu(&self, device: &wgpu::Device) -> Option<(FaceBuffers, Buffers)> {
        match &*self.place() {
            Place::Gpu {
                device: on,
                faces,
                edges,
            } if on == device => Some((faces.clone(), edges.clone())),
            _ => None,
        }
    }

    /// Empty face and edge buffers on `device` for all its vertices.
    pub(super) fn buffers(&self, device: &wgpu::Device) -> (FaceBuffers, Buffers) {
        let buffer = |label, count, stride, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: byte_count(count, stride),
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let faces = self
            .parts
            .iter()
            .map(|(vertices, indices)| FaceBuffer {
                vertices: buffer(
                    "Ketchup derived geometry vertices",
                    *vertices,
                    RENDER_VERTEX_BYTES,
                    wgpu::BufferUsages::VERTEX,
                ),
                indices: buffer(
                    "Ketchup derived geometry indices",
                    *indices,
                    INDEX_BYTES,
                    wgpu::BufferUsages::INDEX,
                ),
                index_count: u32::try_from(*indices).unwrap_or(u32::MAX),
            })
            .collect();
        (
            faces,
            triangle_buffers(
                device,
                "Ketchup derived geometry edges",
                self.edges,
                EDGE_VERTEX_BYTES,
            ),
        )
    }

    /// Writes into `faces` and `edges`, made by [`Self::buffers`] on `device`, the
    /// vertices and indices past the `written` ones that `budget` bytes allow, taking
    /// those bytes from it. Whether all of them are on the GPU then: once they are,
    /// those buffers are where they stay and none is kept in memory. Written whole by
    /// another renderer meanwhile, `faces` and `edges` become its buffers.
    pub(super) fn write(
        &self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        faces: &mut FaceBuffers,
        edges: &mut Buffers,
        written: &mut [usize; 2],
        budget: &mut u64,
    ) -> bool {
        let mut place = self.place();
        let Place::Memory {
            faces: face_parts,
            edges: edge_vertices,
        } = &*place
        else {
            if let Place::Gpu {
                device: on,
                faces: on_faces,
                edges: on_edges,
            } = &*place
                && on == device
            {
                faces.clone_from(on_faces);
                edges.clone_from(on_edges);
            } else {
                // Nothing of it is left to write here; drawn by none, not by halves.
                ketchup_rejection::log!("a geometry written on another GPU device is not drawn");
                faces.clear();
                edges.clear();
            }
            return true;
        };
        let [faces_written, edges_written] = written;
        // The parts' vertices and indices one after another, counted together, each
        // written whole before the next.
        let mut first = 0;
        for (part, buffer) in face_parts.iter().zip(faces.iter()) {
            let vertices = (queue, &buffer.vertices);
            if !write_part(
                vertices,
                &part.vertices,
                first,
                faces_written,
                vertex_bytes,
                budget,
            ) {
                break;
            }
            first += part.vertices.len();
            let indices = (queue, &buffer.indices);
            if !write_part(
                indices,
                &part.indices,
                first,
                faces_written,
                index_bytes,
                budget,
            ) {
                break;
            }
            first += part.indices.len();
        }
        write_vertices(
            queue,
            edges,
            edge_vertices,
            edges_written,
            EDGE_VERTEX_BYTES,
            edge_vertex_bytes,
            budget,
        );
        let corners = face_parts
            .iter()
            .map(|part| part.vertices.len() + part.indices.len())
            .sum::<usize>();
        let whole = *faces_written == corners && *edges_written == edge_vertices.len();
        if whole {
            // The queue keeps its own copy of what it was given to write.
            *place = Place::Gpu {
                device: device.clone(),
                faces: faces.clone(),
                edges: edges.clone(),
            };
        }
        whole
    }
}

/// Writes into `buffer` the `items`, counted from `first` on, past the `written` that
/// `budget` bytes allow, taking those bytes from it. Whether all of them are written.
fn write_part<T>(
    (queue, buffer): (&wgpu::Queue, &wgpu::Buffer),
    items: &[T],
    first: usize,
    written: &mut usize,
    bytes: fn(&[T]) -> Vec<u8>,
    budget: &mut u64,
) -> bool {
    let stride = u64::try_from(std::mem::size_of::<T>()).unwrap_or(u64::MAX);
    let end = first + items.len();
    if *written < end {
        let at = *written - first;
        let affordable = usize::try_from(*budget / stride).unwrap_or(usize::MAX);
        let take = affordable.min(items.len() - at);
        if take > 0 {
            queue.write_buffer(
                buffer,
                byte_count(at, stride),
                &bytes(&items[at..at + take]),
            );
            *written += take;
            *budget -= byte_count(take, stride);
        }
    }
    *written >= end
}

fn vertex_bytes(vertices: &[RenderVertex]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(std::mem::size_of_val(vertices));
    for vertex in vertices {
        for value in vertex
            .position
            .iter()
            .chain(&vertex.normal)
            .chain(&vertex.color)
            .chain(&vertex.picture)
        {
            bytes.extend_from_slice(&value.to_ne_bytes());
        }
    }
    bytes
}

fn index_bytes(indices: &[u32]) -> Vec<u8> {
    indices
        .iter()
        .flat_map(|index| index.to_ne_bytes())
        .collect()
}

fn edge_vertex_bytes(vertices: &[EdgeVertex]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(std::mem::size_of_val(vertices));
    for vertex in vertices {
        for value in vertex.start.iter().chain(&vertex.end).chain(&vertex.corner) {
            bytes.extend_from_slice(&value.to_ne_bytes());
        }
    }
    bytes
}

/// Empty vertex buffers for a triangle list of `count` vertices of `stride` bytes:
/// whole triangles, no buffer larger than `device` allows, each with its vertex count.
fn triangle_buffers(device: &wgpu::Device, label: &str, count: usize, stride: u64) -> Buffers {
    let fitting = usize::try_from(device.limits().max_buffer_size / stride).unwrap_or(usize::MAX);
    let per_buffer = (fitting / 3 * 3).max(3);
    (0..count)
        .step_by(per_buffer)
        .map(|first| {
            let vertices = per_buffer.min(count - first);
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: byte_count(vertices, stride),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            (buffer, u32::try_from(vertices).unwrap_or(u32::MAX))
        })
        .collect()
}

/// Write `vertices` past the `written` first into `buffers` (as [`triangle_buffers`]
/// made them), as many as `budget` bytes allow, taking those bytes from it.
fn write_vertices<T>(
    queue: &wgpu::Queue,
    buffers: &[(wgpu::Buffer, u32)],
    vertices: &[T],
    written: &mut usize,
    stride: u64,
    bytes: fn(&[T]) -> Vec<u8>,
    budget: &mut u64,
) {
    let mut first = 0;
    for (buffer, count) in buffers {
        let end = first + usize::try_from(*count).unwrap_or(usize::MAX);
        while *written < end {
            let affordable = usize::try_from(*budget / stride).unwrap_or(usize::MAX);
            if affordable == 0 {
                return;
            }
            let take = affordable.min(end - *written);
            let offset = byte_count(*written - first, stride);
            queue.write_buffer(buffer, offset, &bytes(&vertices[*written..*written + take]));
            *written += take;
            *budget -= byte_count(take, stride);
        }
        first = end;
    }
}
