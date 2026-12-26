//! How the surfaces a mesh stands for light it, and its part of the transported mesh.

use super::StepMeshError;
use std::collections::BTreeSet;

/// How a mesh is lit and which of its sides draw no line, as the surfaces it stands for
/// run: the triangles alone cannot tell a bend from the chord of a curve.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeshShading {
    /// The surface's outward unit normal at each vertex, zero where it has none; empty
    /// when no surface was measured.
    pub normals: Vec<[f32; 3]>,
    /// The triangle sides, by vertices, along edges where two faces meet smoothly.
    pub smooth_sides: Vec<[u32; 2]>,
}

impl MeshShading {
    /// The normal measured at `vertex`, when its surface has one.
    #[must_use]
    pub fn normal(&self, vertex: u32) -> Option<[f32; 3]> {
        let normal = *self
            .normals
            .get(usize::try_from(vertex).unwrap_or(usize::MAX))?;
        normal.iter().any(|value| *value != 0.0).then_some(normal)
    }

    /// The smooth sides, each with its lower vertex first.
    #[must_use]
    pub fn smooth_edges(&self) -> BTreeSet<[u32; 2]> {
        self.smooth_sides
            .iter()
            .map(|[first, second]| [*first.min(second), *first.max(second)])
            .collect()
    }

    /// How many smooth sides there are.
    #[must_use]
    pub fn smooth_side_count(&self) -> u32 {
        u32::try_from(self.smooth_sides.len()).unwrap_or(u32::MAX)
    }

    /// Appends the normals of `vertices` vertices, then the smooth sides.
    pub(super) fn encode(&self, vertices: usize, bytes: &mut Vec<u8>) {
        for index in 0..vertices {
            let normal = self.normals.get(index).map_or([0.0; 3], |normal| *normal);
            for value in normal {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
        }
        for index in self.smooth_sides.iter().flatten() {
            bytes.extend_from_slice(&index.to_le_bytes());
        }
    }

    /// Reads what [`Self::encode`] wrote for a mesh of `vertex_count` vertices.
    pub(super) fn decode(
        normals: &[u8],
        smooth_sides: &[u8],
        vertex_count: u32,
    ) -> Result<Self, StepMeshError> {
        let normals = normals
            .as_chunks::<12>()
            .0
            .iter()
            .map(|normal| {
                [0, 4, 8].map(|at| {
                    f32::from_le_bytes([normal[at], normal[at + 1], normal[at + 2], normal[at + 3]])
                })
            })
            .collect::<Vec<_>>();
        let smooth_sides = smooth_sides
            .as_chunks::<8>()
            .0
            .iter()
            .map(|side| {
                [0, 4].map(|at| {
                    u32::from_le_bytes([side[at], side[at + 1], side[at + 2], side[at + 3]])
                })
            })
            .collect::<Vec<_>>();
        if normals.iter().flatten().any(|value| !value.is_finite())
            || (smooth_sides.iter().flatten()).any(|index| *index >= vertex_count)
        {
            return Err(StepMeshError::Malformed);
        }
        Ok(Self {
            normals,
            smooth_sides,
        })
    }
}
