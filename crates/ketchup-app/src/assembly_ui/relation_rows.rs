//! The motion couplings and springs a document already holds, listed in the
//! joints section under the coupling editor.
use super::{AssemblyUiAction, BTreeMap, KetchupApp, Snapshot, egui};
use crate::number_text::format_height;
use ketchup_model::assembly_spring::{AssemblySpring, AssemblySpringEnd};

impl KetchupApp {
    /// Lists the couplings with an edit button each, then the springs; returns
    /// the edit the user asked for.
    pub(super) fn show_assembly_relation_rows(
        &self,
        ui: &mut egui::Ui,
        snapshot: &Snapshot,
    ) -> Option<AssemblyUiAction> {
        let mut action = None;
        for coupling in snapshot.assembly_motion_couplings() {
            ui.horizontal_wrapped(|ui| {
                ui.label(self.catalog.format(
                    "assembly-coupling-row",
                    &BTreeMap::from([
                        ("id", coupling.id().0.to_string()),
                        ("kind", coupling.transmission().label().to_owned()),
                    ]),
                ));
                if ui
                    .button(self.catalog.format(
                        "assembly-edit-coupling",
                        &BTreeMap::from([("id", coupling.id().0.to_string())]),
                    ))
                    .clicked()
                {
                    action = Some(AssemblyUiAction::EditCoupling(coupling.id()));
                }
            });
        }
        self.show_assembly_springs(ui, snapshot);
        action
    }

    fn show_assembly_springs(&self, ui: &mut egui::Ui, snapshot: &Snapshot) {
        ui.label(self.catalog.text("assembly-spring-title"));
        let mut springs = snapshot.assembly_springs().peekable();
        if springs.peek().is_none() {
            ui.label(self.catalog.text("assembly-spring-none"));
        }
        for spring in springs {
            ui.indent(("assembly-spring", spring.id().0), |ui| {
                for line in self.assembly_spring_lines(snapshot, spring) {
                    ui.label(line);
                }
            });
        }
    }

    /// The spring as the joints section shows it: which parts it joins, what it is, how
    /// it sits in the assembly and, when known, its catalogue item.
    fn assembly_spring_lines(&self, snapshot: &Snapshot, spring: &AssemblySpring) -> Vec<String> {
        let number = |value: f64| self.user_decimal(format_height(value));
        let mut lines = vec![
            self.catalog.format(
                "assembly-spring-row",
                &BTreeMap::from([
                    ("id", spring.id().0.to_string()),
                    (
                        "first",
                        self.assembly_spring_end_label(snapshot, spring.end_a()),
                    ),
                    (
                        "second",
                        self.assembly_spring_end_label(snapshot, spring.end_b()),
                    ),
                ]),
            ),
            self.catalog.format(
                "assembly-spring-characteristic",
                &BTreeMap::from([
                    ("stiffness", number(spring.stiffness_n_per_mm())),
                    ("free", number(spring.free_length_mm())),
                    ("min", number(spring.min_length_mm())),
                    ("max", number(spring.max_length_mm())),
                ]),
            ),
        ];
        let preload = spring.preload_n();
        let installed_key = if format_height(preload) == "0" {
            "assembly-spring-installed-free"
        } else if preload > 0.0 {
            "assembly-spring-installed-push"
        } else {
            "assembly-spring-installed-pull"
        };
        lines.push(self.catalog.format(
            installed_key,
            &BTreeMap::from([
                ("length", number(spring.installed_length_mm())),
                ("force", number(preload.abs())),
            ]),
        ));
        if let Some(reference) = spring.catalogue_reference() {
            lines.push(self.catalog.format(
                "assembly-spring-catalogue",
                &BTreeMap::from([("reference", reference.to_owned())]),
            ));
        }
        lines
    }

    fn assembly_spring_end_label(&self, snapshot: &Snapshot, end: &AssemblySpringEnd) -> String {
        let path = end.instance_path();
        let name = snapshot
            .occurrence(path.root_occurrence())
            .map_or_else(String::new, |occurrence| occurrence.name().to_owned());
        self.catalog.format(
            "assembly-spring-end",
            &BTreeMap::from([("name", name), ("path", Self::instance_path_label(path))]),
        )
    }
}
