//! What an exact package's mesh says of the faces it stands for.

use super::ExactBodyPackage;
use crate::import::MeshShading;

impl ExactBodyPackage {
    /// How the body's surfaces light its mesh and which of its sides draw no line.
    #[must_use]
    pub fn shading(&self) -> &MeshShading {
        match self {
            Self::Graph(package) => &package.shading,
            Self::Imported(package) => &package.shading,
        }
    }

    /// Ordinal among the face references of the face this triangle belongs to.
    #[must_use]
    pub fn triangle_face_ordinal(&self, triangle_index: usize) -> Option<u32> {
        match self {
            Self::Graph(package) => package.triangle_face_ordinals.get(triangle_index),
            Self::Imported(package) => package.triangle_face_ordinals.get(triangle_index),
        }
        .copied()
    }
}
