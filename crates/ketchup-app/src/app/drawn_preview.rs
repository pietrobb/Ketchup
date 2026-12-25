//! What one frame draws from a preview and not from the document. It is worked out once, then
//! asked for every box, face and body of the scene.

use crate::*;

pub(crate) struct DrawnPreview<'a> {
    /// Push/Pull with its new extent, and whether a box shows it or an exact solid.
    stretched: Option<&'a EphemeralBoxPreview>,
    stretched_as_box: bool,
    /// Where Move shows the parts it takes.
    moved: BTreeMap<InstancePath, Transform>,
    /// A solid tool or a pattern.
    pub(crate) operation: Option<&'a OccurrenceOperationPreview>,
}

impl KetchupApp {
    pub(crate) fn drawn_preview(&self) -> DrawnPreview<'_> {
        let stretched = self
            .tool_preview
            .get::<EphemeralBoxPreview>()
            .filter(|_| self.has_preview());
        DrawnPreview {
            stretched,
            stretched_as_box: self.push_pull.face_offset_evaluation.is_none()
                && stretched
                    .is_some_and(|preview| preview.plan.source.topological_reference.is_none()),
            moved: self.move_preview_transform_overrides(),
            operation: self.operation_preview(),
        }
    }

    /// The shape Push/Pull works on.
    #[cfg(test)]
    pub(crate) fn push_pull_preview_definition(&self) -> Option<DefinitionId> {
        let preview = self.tool_preview.get::<EphemeralBoxPreview>()?;
        Some(preview.plan.source.target.definition_id)
    }

    /// `item` as the preview shows it, for a test with one box.
    #[cfg(test)]
    pub(crate) fn render_box(&self, item: RenderBox) -> RenderBox {
        self.drawn_preview().render_box(item)
    }
}

impl DrawnPreview<'_> {
    /// Whether Push/Pull shows the shape `definition_id` with a new extent.
    pub(crate) fn stretches(&self, definition_id: DefinitionId) -> bool {
        self.stretched
            .is_some_and(|preview| preview.plan.source.target.definition_id == definition_id)
    }

    /// Whether a solid tool or a pattern shows its own box for the part at `path`.
    pub(crate) fn replaces(&self, path: &InstancePath) -> bool {
        self.operation
            .is_some_and(|preview| preview.boxes.contains_key(path))
    }

    /// Whether Move takes the part at `path`.
    pub(crate) fn moves(&self, path: &InstancePath) -> bool {
        self.moved.contains_key(path)
    }

    /// Whether `item` is drawn as its box although the part has an exact solid.
    pub(crate) fn is_proxy(&self, item: &RenderBox) -> bool {
        (self.stretched_as_box && self.stretches(item.definition_id))
            || self.moves(&item.instance_path)
            || self.replaces(&item.instance_path)
    }

    /// `item` as the preview shows it.
    pub(crate) fn render_box(&self, item: RenderBox) -> RenderBox {
        let replaced = self.operation.map(|operation| &operation.boxes);
        if let Some(preview) = replaced.and_then(|boxes| boxes.get(&item.instance_path)) {
            return preview.clone();
        }
        let Some(ephemeral) = self.stretched else {
            return item;
        };
        let preview = &ephemeral.plan.preview_box;
        let selection = &ephemeral.plan.source.target;
        if preview.definition_id != item.definition_id {
            return item;
        }
        if item.instance_path == selection.instance_path {
            return preview.clone();
        }
        let preview_element = match &selection.element {
            ElementId::Face {
                axis,
                side: Side::Minimum,
            } => ElementId::Face {
                axis: *axis,
                side: Side::Maximum,
            },
            element => element.clone(),
        };
        face_extent(preview, Some(&selection.element))
            .and_then(|extent| resize_box_from_face(&item, &preview_element, extent))
            .unwrap_or(item)
    }
}
