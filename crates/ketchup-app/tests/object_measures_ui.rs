//! What the dock says about a selected component and a selected nested group: the size,
//! volume and mass of all parts in it.

use crate::explode_ui::program_window;
use crate::harness::Shell;
use eframe::egui::Modifiers;
use ketchup_interaction::Vec3;
use std::collections::BTreeMap;

fn click(shell: &mut Shell, x: f64, y: f64) {
    let at = shell.app().viewport_position(Vec3::new(x, y, 40.0));
    shell.click_at_with(at.unwrap(), Modifiers::NONE);
    shell.settle();
}

#[track_caller]
fn assert_measured(shell: &mut Shell, litres: &str, cubic: &str, kg: &str, centre: [&str; 3]) {
    let catalog = shell.catalog().clone();
    let [x, y, z] = centre.map(str::to_owned);
    let said = [
        catalog.format(
            "selection-measures-volume",
            &BTreeMap::from([("litres", litres.to_owned()), ("cubic", cubic.to_owned())]),
        ),
        catalog.format("selection-mass", &BTreeMap::from([("kg", kg.to_owned())])),
        catalog.format(
            "selection-mass-centre",
            &BTreeMap::from([("x", x), ("y", y), ("z", z)]),
        ),
    ];
    for line in said {
        assert!(shell.has_visible_label(&line), "{line}");
    }
}

/// A second copy of a component of two parts 40 mm high: 64 cm³ and 96 cm³ of steel.
#[test]
fn a_selected_component_is_measured_and_weighed_with_all_its_parts() {
    let mut shell = program_window(
        "leg = box(\"leg\", (40, 40, 40), material = \"steel\")\n\
         top = box(\"top\", (60, 40, 40), at = (60, 0, 0), material = \"steel\")\n\
         table = component(\"table\", [group(\"legs\", [leg]), top])\n\
         instance(\"second\", table, at = (0, 200, 0))\n",
    );
    click(&mut shell, 80.0, 220.0);
    assert_eq!(shell.app().selected_occurrence_count(), 1);
    // (64 × 20 + 96 × 90) / 160 = 62.
    assert_measured(
        &mut shell,
        "0.160",
        "0.0002",
        "1.256",
        ["62.0", "220.0", "20.0"],
    );
}

/// A group with a group in it: what the inner group holds counts once.
#[test]
fn a_selected_group_is_measured_and_weighed_with_the_groups_in_it() {
    let mut shell = program_window(
        "a = box(\"a\", (40, 40, 40), material = \"steel\")\n\
         b = box(\"b\", (60, 40, 40), at = (60, 0, 0), material = \"steel\")\n\
         group(\"Outer\", [group(\"Inner\", [a]), b])\n",
    );
    click(&mut shell, 80.0, 20.0);
    assert_eq!(shell.app().selected_groups().len(), 1);
    assert_measured(
        &mut shell,
        "0.160",
        "0.0002",
        "1.256",
        ["62.0", "20.0", "20.0"],
    );
}
