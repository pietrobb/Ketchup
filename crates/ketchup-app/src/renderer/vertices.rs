//! The vertices of a geometry the scene draws: in memory until they are wholly on the
//! GPU, then only there. Kept in memory as well, a 10M-triangle STL held 1.7 GB in the
//! window besides the GPU's copy (review 2026-12-02 R1202ac-STL-1301).

use super::{EDGE_VERTEX_BYTES, EdgeVertex, RENDER_VERTEX_BYTES, RenderVertex, byte_count};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Vertex buffers of whole triangles, each with its vertex count.
pub(super) type Buffers = Vec<(wgpu::Buffer, u32)>;

/// A geometry's face and edge vertices, and where they are.
pub(super) struct GeometryVertices {
    faces: usize,
    edges: usize,
    place: Mutex<Place>,
}

enum Place {
    Memory {
        faces: Vec<RenderVertex>,
        edges: Vec<EdgeVertex>,
    },
    /// Written whole into these buffers of `device`; every renderer on it draws from
    /// them, the window's and the one that makes the AI's picture of it.
    Gpu {
        device: wgpu::Device,
        faces: Buffers,
        edges: Buffers,
    },
}

impl std::fmt::Debug for GeometryVertices {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("GeometryVertices")
            .field("faces", &self.faces)
            .field("edges", &self.edges)
            .finish_non_exhaustive()
    }
}

impl GeometryVertices {
    pub(super) fn new(faces: Vec<RenderVertex>, edges: Vec<EdgeVertex>) -> Self {
        Self {
            faces: faces.len(),
            edges: edges.len(),
            place: Mutex::new(Place::Memory { faces, edges }),
        }
    }

    /// How many face vertices it has, three a triangle.
    pub(super) const fn faces(&self) -> usize {
        self.faces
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

    /// What `read` makes of the vertices while they are in memory.
    pub(super) fn in_memory<R>(
        &self,
        read: impl FnOnce(&[RenderVertex], &[EdgeVertex]) -> R,
    ) -> Option<R> {
        match &*self.place() {
            Place::Memory { faces, edges } => Some(read(faces, edges)),
            Place::Gpu { .. } => None,
        }
    }

    /// Its buffers on `device`, once written whole there.
    pub(super) fn on_gpu(&self, device: &wgpu::Device) -> Option<(Buffers, Buffers)> {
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
    pub(super) fn buffers(&self, device: &wgpu::Device) -> (Buffers, Buffers) {
        (
            triangle_buffers(
                device,
                "Ketchup derived geometry vertices",
                self.faces,
                RENDER_VERTEX_BYTES,
            ),
            triangle_buffers(
                device,
                "Ketchup derived geometry edges",
                self.edges,
                EDGE_VERTEX_BYTES,
            ),
        )
    }

    /// Writes into `faces` and `edges`, made by [`Self::buffers`] on `device`, the
    /// vertices past the `written` ones that `budget` bytes allow, taking those bytes
    /// from it. Whether all of them are on the GPU then: once they are, those buffers
    /// are where the vertices stay and none is kept in memory. Written whole by another
    /// renderer meanwhile, `faces` and `edges` become its buffers.
    pub(super) fn write(
        &self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        faces: &mut Buffers,
        edges: &mut Buffers,
        written: &mut [usize; 2],
        budget: &mut u64,
    ) -> bool {
        let mut place = self.place();
        let Place::Memory {
            faces: face_vertices,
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
        write_vertices(
            queue,
            faces,
            face_vertices,
            faces_written,
            RENDER_VERTEX_BYTES,
            vertex_bytes,
            budget,
        );
        write_vertices(
            queue,
            edges,
            edge_vertices,
            edges_written,
            EDGE_VERTEX_BYTES,
            edge_vertex_bytes,
            budget,
        );
        let whole = *faces_written == face_vertices.len() && *edges_written == edge_vertices.len();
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
