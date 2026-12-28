//! Which checks of the machining were not made of a part, and why. An edit after
//! which a check is not made any more did not put right what it had found, and
//! one that lets it be made did not bring what it finds (review run 1912).

use super::{
    CUTTER_TOO_WIDE, DRILL_MISSING, INNER_CORNER_TOO_TIGHT, TOOL_TOO_SHORT, WALL_TOO_THIN, drawn,
    drilling, shop_of,
};
use crate::model::ProgramModel;
use std::collections::BTreeMap;

const NOT_MADE_HERE: &str = "the part is bought or left out of production()";
const NO_WORKSHOP: &str = "no workshop() is declared for the part";
const SHAPED: &str = "a boolean, a shell or a pushed face shapes the part, or its body is no extrusion, so the material around its machining is not known";
const DEPTH_UNKNOWN: &str = "how much of the part is left along the hole is not known";

/// Why the checks of one part were not made; `None` for those that were.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Unchecked {
    walls: Option<&'static str>,
    cutters: Option<&'static str>,
    drills: Option<&'static str>,
    /// Its holes, and whether how deep the tool has to reach is not known.
    holes: BTreeMap<String, bool>,
}

impl Unchecked {
    /// Why no issue of `kind` about `subject`, which the report of `told` has of
    /// the part, could be found here.
    pub fn why(&self, kind: &str, subject: Option<&str>, told: &Self) -> Option<&'static str> {
        let holes = || {
            (subject.into_iter())
                .flat_map(|names| names.split(", "))
                .filter(|name| told.holes.contains_key(*name))
        };
        match kind {
            WALL_TOO_THIN => self.walls,
            CUTTER_TOO_WIDE | INNER_CORNER_TOO_TIGHT => self.cutters,
            DRILL_MISSING => self.drills,
            TOOL_TOO_SHORT if holes().next().is_some() => self.drills.or_else(|| {
                (holes().any(|name| self.holes.get(name) == Some(&true))).then_some(DEPTH_UNKNOWN)
            }),
            TOOL_TOO_SHORT => self.cutters,
            _ => None,
        }
    }
}

/// [`Unchecked`] of every part, by its name.
pub(crate) fn unchecked(model: &ProgramModel) -> BTreeMap<String, Unchecked> {
    let all = |why: &'static str| Unchecked {
        walls: Some(why),
        cutters: Some(why),
        drills: Some(why),
        holes: BTreeMap::new(),
    };
    (model.parts.iter())
        .map(|part| {
            let mut unchecked = if !part.made() || !model.in_production(part) {
                all(NOT_MADE_HERE)
            } else if let Some(shop) = shop_of(model, part) {
                let shaped = part.material_test(true).is_none().then_some(SHAPED);
                let none = |missing: bool, why: &'static str| missing.then_some(why);
                Unchecked {
                    walls: none(shop.min_wall_mm.is_none(), "workshop() gives no min_wall")
                        .or(shaped),
                    cutters: none(shop.cutters.is_empty(), "workshop() lists no cutters")
                        .or(shaped),
                    drills: none(shop.drills.is_empty(), "workshop() lists no drills"),
                    holes: BTreeMap::new(),
                }
            } else {
                all(NO_WORKSHOP)
            };
            if part.holes().next().is_some() {
                let drawn = drawn(part);
                let shop = shop_of(model, part).filter(|_| unchecked.drills.is_none());
                unchecked.holes = (drawn.part.finished_holes())
                    .map(|(hole, placed)| {
                        let open = shop.is_some_and(|shop| {
                            drilling(&drawn.part, shop, hole, placed).2.is_none()
                        });
                        (hole.id.clone(), open)
                    })
                    .collect();
            }
            (part.name.clone(), unchecked)
        })
        .collect()
}
