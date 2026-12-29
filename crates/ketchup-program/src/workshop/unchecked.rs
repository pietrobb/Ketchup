//! Which checks of the machining were not made of a part, and why. An edit after
//! which a check is not made any more did not put right what it had found, and
//! one that lets it be made did not bring what it finds (review runs 1912, 1914).
//! Nor did one put right what it only eased the limit of (review run 1932).

use super::{
    CUTTER_TOO_WIDE, DRILL_MISSING, INNER_CORNER_TOO_TIGHT, TOOL_TOO_SHORT, WALL_TOO_THIN, drawn,
    drilling, outline, radius_matters, shop_of, text, wall_kept,
};
use crate::model::ProgramModel;
use crate::opposing_holes::WALL_TOO_THIN as OPPOSING_WALL_TOO_THIN;
use crate::validate::HOLE_WALL_TOO_THIN;
use std::collections::BTreeMap;

const NOT_MADE_HERE: &str = "the part is bought or left out of production()";
const NO_WORKSHOP: &str = "no workshop() is declared for the part";
const SHAPED: &str = "a boolean, a shell or a pushed face shapes the part, or its body is no extrusion, so the material around its machining is not known";
const DEPTH_UNKNOWN: &str = "how much of the part is left along the hole is not known";
const OUT_OF_REACH: &str = "no cutter that fits reaches along the whole outline";
const FINISH_UNKNOWN: &str = "what a chamfer or fillet leaves of an inner corner is not known";

/// Why the checks of one part were not made, `None` for those that were, and the
/// limits of those that depend on one.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Unchecked {
    walls: Option<&'static str>,
    cutters: Option<&'static str>,
    drills: Option<&'static str>,
    /// Its holes, and whether how deep the tool has to reach is not known.
    holes: BTreeMap<String, bool>,
    /// Whether no cutter reaches along its own outline.
    outline_too_long: bool,
    /// The inner corners whose finish is not known: what each is in, and its
    /// place in the profile.
    corners: Vec<(String, [f64; 2])>,
    /// The `min_wall` and the `corner_radius` of its workshop.
    wall_mm: Option<f64>,
    corner_radius_mm: Option<f64>,
    /// The least wall kept behind its holes, with a workshop or without.
    hole_wall_mm: f64,
}

impl Unchecked {
    /// Why no issue of `kind` about `subject`, which the report of `told` has of
    /// the part, could be found here.
    pub fn why(&self, kind: &str, subject: Option<&str>, told: &Self) -> Option<&'static str> {
        let names = || subject.into_iter().flat_map(|names| names.split(", "));
        let holes = || names().filter(|name| told.holes.contains_key(*name));
        match kind {
            WALL_TOO_THIN => self.walls,
            CUTTER_TOO_WIDE => self.cutters,
            INNER_CORNER_TOO_TIGHT => self.cutters.or_else(|| {
                // One left open in both reports hides nothing of the edit.
                let open = |corner: &(String, [f64; 2])| {
                    names().any(|name| name == corner.0) && !told.corners.contains(corner)
                };
                if self.outline_too_long && names().any(|name| name == outline::NAME) {
                    Some(OUT_OF_REACH)
                } else {
                    self.corners.iter().any(open).then_some(FINISH_UNKNOWN)
                }
            }),
            DRILL_MISSING => self.drills,
            TOOL_TOO_SHORT if holes().next().is_some() => self.drills.or_else(|| {
                (holes().any(|name| self.holes.get(name) == Some(&true))).then_some(DEPTH_UNKNOWN)
            }),
            TOOL_TOO_SHORT => self.cutters,
            _ => None,
        }
    }

    /// How the limit an issue of `kind` misses in the report of `told` is eased
    /// here: that the issue is gone does not say that the old limit is kept.
    pub fn eased(&self, kind: &str, told: &Self) -> Option<String> {
        let wall = |now: f64, was: f64| {
            (now < was).then(|| {
                format!(
                    "the least wall kept is {} mm, not {} mm",
                    text(now),
                    text(was)
                )
            })
        };
        match kind {
            WALL_TOO_THIN => wall(self.wall_mm?, told.wall_mm?),
            HOLE_WALL_TOO_THIN | OPPOSING_WALL_TOO_THIN => {
                wall(self.hole_wall_mm, told.hole_wall_mm)
            }
            INNER_CORNER_TOO_TIGHT => {
                let (now, was) = (self.corner_radius_mm?, told.corner_radius_mm?);
                (now > was).then(|| {
                    format!(
                        "workshop() accepts a radius of {} mm in an inner corner, not {} mm",
                        text(now),
                        text(was)
                    )
                })
            }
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
        ..Unchecked::default()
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
                    wall_mm: shop.min_wall_mm,
                    corner_radius_mm: Some(shop.corner_radius_mm),
                    ..Unchecked::default()
                }
            } else {
                all(NO_WORKSHOP)
            };
            unchecked.hole_wall_mm = wall_kept(model, part);
            let drawn = drawn(part);
            if let Some(shop) = shop_of(model, part).filter(|_| unchecked.cutters.is_none()) {
                unchecked.outline_too_long = outline::out_of_reach(&drawn, shop);
                if radius_matters(shop) {
                    unchecked.corners = (drawn.all_open())
                        .map(|(cut, at)| {
                            let name = if cut.is_empty() { outline::NAME } else { cut };
                            (name.to_owned(), at)
                        })
                        .collect();
                }
            }
            if part.holes().next().is_some() {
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
