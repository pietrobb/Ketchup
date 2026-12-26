//! Why a command cannot run now, and what to do so that it can, in the user's words.

use crate::*;

impl KetchupApp {
    /// Why the disabled command `id` cannot run now. What the sentence asks for is what
    /// [`Self::command_enabled`] looks for.
    pub(crate) fn command_unavailable_reason(&self, id: AppCommand) -> String {
        let reason = |refusal: Option<Rejection>| {
            refusal.map_or_else(String::new, |refusal| refusal.reason_text().to_owned())
        };
        if self.stops_at_open_component(id) {
            return self.catalog.text("command-unavailable-open-component");
        }
        match id {
            AppCommand::MakeComponent => reason(self.make_component_source_plan().err()),
            AppCommand::Group => reason(Some(self.group_refusal())),
            AppCommand::Cut => reason(self.cut_source().err()),
            AppCommand::Delete => reason(self.delete_source().err()),
            AppCommand::Copy
            | AppCommand::Duplicate
            | AppCommand::Mirror
            | AppCommand::LinearPattern
            | AppCommand::RectangularPattern
            | AppCommand::CircularPattern => reason(self.selected_copy_source().err()),
            _ => self.catalog.text(self.unavailable_key(id)),
        }
    }

    /// The name of a tool shown as an icon, and why it cannot run now.
    pub(crate) fn unavailable_tooltip(&self, name: &str, id: AppCommand) -> String {
        format!("{name}\n{}", self.command_unavailable_reason(id))
    }

    /// What an open component holds is edited in its definition, and these commands work on
    /// the parts of the document.
    fn stops_at_open_component(&self, id: AppCommand) -> bool {
        let stops = match id {
            AppCommand::Paste => self.clipboard.local.is_some(),
            AppCommand::UnhideAll => self.hidden_occurrence_count() > 0,
            AppCommand::Delete => !self.selected_instance_paths().is_empty(),
            AppCommand::Copy
            | AppCommand::Cut
            | AppCommand::Duplicate
            | AppCommand::Group
            | AppCommand::Ungroup
            | AppCommand::MakeUnique
            | AppCommand::ReplaceComponent
            | AppCommand::ConvertSelectedMeshToExact
            | AppCommand::RenameOccurrence
            | AppCommand::AssignTag
            | AppCommand::GroundOccurrence
            | AppCommand::UngroundOccurrence
            | AppCommand::Mirror
            | AppCommand::LinearPattern
            | AppCommand::RectangularPattern
            | AppCommand::CircularPattern
            | AppCommand::Hide
            | AppCommand::HideOthers
            | AppCommand::Unhide
            | AppCommand::PlanarOffset
            | AppCommand::Sweep => true,
            _ => false,
        };
        stops && !self.component_is_closed()
    }

    fn unavailable_key(&self, id: AppCommand) -> &'static str {
        let one_part = self.selected_instance_paths().len() == 1;
        let any_part = !self.selected_occurrence_ids().is_empty();
        match id {
            AppCommand::Undo => "command-unavailable-nothing-to-undo",
            AppCommand::Redo => "command-unavailable-nothing-to-redo",
            AppCommand::Paste => "command-unavailable-nothing-to-paste",
            AppCommand::PreviousView => "command-unavailable-no-previous-view",
            AppCommand::ZoomIn | AppCommand::ZoomOut => "command-unavailable-zoom-limit",
            AppCommand::UnhideAll | AppCommand::View(ViewFlag::HiddenObjects) => {
                "command-unavailable-nothing-hidden"
            }
            AppCommand::ViewShaded => "command-unavailable-already-shaded",
            AppCommand::PurgeUnused => "command-unavailable-nothing-unused",
            AppCommand::DeleteGuides => "command-unavailable-no-guides",
            AppCommand::Deselect => "command-unavailable-nothing-selected",
            AppCommand::SelectAll if !self.context_objects().is_empty() => {
                "command-unavailable-all-selected"
            }
            AppCommand::SelectAll | AppCommand::InvertSelection => {
                "command-unavailable-nothing-here"
            }
            AppCommand::Ungroup => "command-unavailable-explode",
            AppCommand::AlignOccurrences => "command-unavailable-align",
            AppCommand::DistributeOccurrences => "command-unavailable-distribute",
            AppCommand::MakeUnique | AppCommand::SelectAllInstances if one_part => {
                "command-unavailable-no-other-copy"
            }
            AppCommand::ReplaceComponent if one_part => "command-unavailable-no-other-component",
            AppCommand::GroundOccurrence if one_part => "command-unavailable-grounded",
            AppCommand::UngroundOccurrence if one_part => "command-unavailable-not-grounded",
            AppCommand::MakeUnique
            | AppCommand::SelectAllInstances
            | AppCommand::ReplaceComponent
            | AppCommand::GroundOccurrence
            | AppCommand::UngroundOccurrence => "command-unavailable-pick-one-part",
            AppCommand::RenameOccurrence => "command-unavailable-pick-one-object",
            AppCommand::RenameDefinition => "command-unavailable-pick-same-parts",
            AppCommand::ConvertSelectedMeshToExact if self.mesh_conversion_active() => {
                "command-unavailable-mesh-converting"
            }
            AppCommand::ConvertSelectedMeshToExact => "command-unavailable-pick-mesh",
            AppCommand::AssignTag if any_part => "command-unavailable-no-layer",
            AppCommand::Hide if any_part => "command-unavailable-already-hidden",
            AppCommand::HideOthers if any_part => "command-unavailable-no-other-visible",
            AppCommand::Unhide => "command-unavailable-pick-hidden",
            AppCommand::PlanarOffset => self
                .profile_unavailable_key()
                .unwrap_or("command-unavailable-no-outline"),
            AppCommand::Revolve => self
                .profile_unavailable_key()
                .unwrap_or("command-unavailable-pick-outline"),
            AppCommand::Sweep => "command-unavailable-no-outline",
            AppCommand::Shell | AppCommand::Fillet | AppCommand::Chamfer => {
                "command-unavailable-no-solid"
            }
            AppCommand::SolidSubtract
            | AppCommand::SolidTrim
            | AppCommand::SolidUnion
            | AppCommand::SolidIntersect
            | AppCommand::SolidSplit
                if self.holds_two_finished_solids() =>
            {
                "command-unavailable-finished-solids"
            }
            AppCommand::SolidSubtract
            | AppCommand::SolidTrim
            | AppCommand::SolidUnion
            | AppCommand::SolidIntersect
            | AppCommand::SolidSplit => "command-unavailable-two-solids",
            _ => self.unavailable_drawing_key(id),
        }
    }

    /// Whether two parts have their solid, so that what stops a solid tool is how they are made:
    /// the edges and faces a fillet or a shell names are not found in the joined part.
    fn holds_two_finished_solids(&self) -> bool {
        let snapshot = self.document.current();
        (self.active_boxes().iter())
            .filter(|part| part.instance_path.is_root())
            .filter(|part| {
                let render = &self.exact.results;
                (render.get_render(&snapshot, part.definition_id)).is_some()
            })
            .count()
            >= 2
    }

    /// [`Self::unavailable_key`] of the commands that work in a drawing, else that they take
    /// any object.
    fn unavailable_drawing_key(&self, id: AppCommand) -> &'static str {
        let snapshot = self.document.current();
        let no_drawing = snapshot.underlays().next().is_none();
        match id {
            AppCommand::DiscardRefusedUnderlayEdit => "command-unavailable-nothing-refused",
            AppCommand::HatchIntoUnderlay if !self.has_drawing_to_draw_into() => {
                "command-unavailable-no-drawing"
            }
            AppCommand::ContinuedDimensionIntoUnderlay
            | AppCommand::BaselineDimensionIntoUnderlay => "command-unavailable-draw-dimension",
            AppCommand::ExportUnderlayDxf
            | AppCommand::ExportUnderlayDwg
            | AppCommand::QuickDimensionIntoUnderlay
            | AppCommand::PrintWindowToPdf
            | AppCommand::MatchProperties
                if no_drawing =>
            {
                "command-unavailable-no-drawing"
            }
            AppCommand::QuickDimensionIntoUnderlay => "command-unavailable-pick-drawing-objects",
            AppCommand::ExportUnderlayDxf
            | AppCommand::ExportUnderlayDwg
            | AppCommand::DrawIntoUnderlay
            | AppCommand::TextIntoUnderlay
            | AppCommand::DimensionIntoUnderlay
            | AppCommand::AlignedDimensionIntoUnderlay
            | AppCommand::AngularDimensionIntoUnderlay
            | AppCommand::RadiusDimensionIntoUnderlay
            | AppCommand::DiameterDimensionIntoUnderlay
            | AppCommand::ElevationMarkIntoUnderlay
            | AppCommand::LeaderIntoUnderlay
            | AppCommand::HatchIntoUnderlay => "command-unavailable-pick-drawing",
            _ => "command-unavailable-pick-object",
        }
    }
}
