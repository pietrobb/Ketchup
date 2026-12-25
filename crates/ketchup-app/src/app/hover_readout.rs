//! What the viewport's readout says is under the pointer, and the meshes a
//! pick under it skips while their triangle index is still being built.

use crate::*;

impl KetchupApp {
    /// Whether `ray`, widened by `tolerance_mm`, passes a mesh of `mesh` whose
    /// triangle index is still being built. A pick then picks nothing rather
    /// than test every triangle on the window's thread (~0.7 s a frame at 10M,
    /// R1202ac-MESH-1300); the readout says so and the frames keep asking
    /// until the index is ready. A click waits for it in `wait_for_scene_snaps`.
    pub(crate) fn mesh_still_indexing(
        &self,
        mesh: &MeshInteractionProjection,
        ray: Ray,
        tolerance_mm: f64,
    ) -> bool {
        let indexing = mesh.indexing_along(ray, tolerance_mm);
        if indexing {
            self.hover.mesh_indexing.set(true);
        }
        indexing
    }

    /// Asks for another frame while the pointer is over a mesh still being
    /// indexed: a later frame picks it once its index is ready.
    pub(crate) fn repaint_while_mesh_indexing(&self, ctx: &egui::Context) {
        if self.hover.mesh_indexing.get() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
    }

    pub(crate) fn hover_readout(&self) -> String {
        if self.hover.target.is_none() && self.hover.mesh_indexing.get() {
            return self.catalog.text("hover-mesh-indexing");
        }
        let Some(hovered) = self
            .hover
            .target
            .as_ref()
            .or(self.selection.primary.as_ref())
        else {
            return self.catalog.text("hover-none");
        };
        if matches!(hovered.element, ElementId::Underlay { .. }) {
            return self.catalog.text("hover-none");
        }
        let (overlap, overlap_count) = self.hovered_overlap_choice().unwrap_or((0, 0));
        if let Some(object) = &self.hover.object {
            let mut arguments = BTreeMap::from([("name", self.object_name(object))]);
            let key = match object {
                PickedObject::Occurrence(_) => "hover-component",
                _ => "hover-group",
            };
            if overlap_count < 2 {
                return self.catalog.format(key, &arguments);
            }
            arguments = BTreeMap::from([
                ("name", self.catalog.format(key, &arguments)),
                ("index", (overlap + 1).to_string()),
                ("count", overlap_count.to_string()),
            ]);
            return self.catalog.format("hover-object-choice", &arguments);
        }
        let name = self.object_name(&PickedObject::Occurrence(hovered.instance_path.clone()));
        if name.is_empty() {
            return self.catalog.text("hover-none");
        }
        if matches!(hovered.element, ElementId::Edge(_)) {
            let name = BTreeMap::from([("name", name)]);
            return self.catalog.format("hover-edge", &name);
        }
        let face = self.catalog.text(match hovered.element {
            ElementId::Face {
                axis: Axis::Z,
                side: Side::Maximum,
            } => "face-top",
            ElementId::Face {
                axis: Axis::Z,
                side: Side::Minimum,
            } => "face-bottom",
            _ => "face-side",
        });
        if let Some(snap) = self.hover.snap.as_ref()
            && (snap.kind != SnapKind::Face || overlap_count > 1)
        {
            return self.catalog.format(
                "hover-inference",
                &BTreeMap::from([
                    ("name", name),
                    ("face", face),
                    (
                        "snap",
                        self.catalog.text(match snap.kind {
                            SnapKind::Endpoint => "snap-endpoint",
                            SnapKind::Intersection => "snap-intersection",
                            SnapKind::Midpoint => "snap-midpoint",
                            SnapKind::Center => "snap-center",
                            SnapKind::Tangent => "snap-tangent",
                            SnapKind::Edge => "snap-edge",
                            SnapKind::Face => "snap-face",
                        }),
                    ),
                    ("index", (overlap + 1).to_string()),
                    ("count", overlap_count.to_string()),
                ]),
            );
        }
        self.catalog.format(
            "hover-face",
            &BTreeMap::from([("name", name), ("face", face)]),
        )
    }
}
