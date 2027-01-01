//! Whether the tools a program declares (`workshop()`) can make its holes,
//! pockets and cuts, and whether the walls left between them are thick enough.
//! Kečup knows no tools of its own: without a declaration nothing is reported
//! as wrong, and the machining section says the tools were not checked.
//!
//! A hole is made by a drill of its diameter or milled by a cutter no wider
//! than it. A cutter must pass the narrowest place of a recess (`width`) and
//! leaves its radius in every inner corner. Where a part's own outline turns
//! inwards it is judged as a cut is (`outline`). A part changed by
//! a boolean, a shell or a pushed face, or whose body is no extrusion, is
//! listed as unverified; an outline that only bulges out is not checked.
//! Without `min_wall` the
//! walls are not measured against a limit, and the machined parts are listed
//! for that; so are the edge finishes the walls are not measured to.

use crate::eval::number_text;
use crate::faces::profile_outline;
use crate::material::leaves;
use crate::model::{
    Hole, Part, ProgramModel, ProgramOperation, ProgramPartBody, ProgramProfileSegment,
    smallest_enclosing_rectangle,
};
use crate::validate::{HOLE_WALL_TOO_THIN, Issue, Severity, THIN_WALL_MM};
use ketchup_geometry::linalg::{add, cross, dot, length, scale, sub};
use ketchup_model::tolerance::{CONTACT_FIT_MM, ROUNDING};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

mod accepted;
mod between_sides;
mod between_two;
mod bores;
mod faces_met;
mod finishes;
mod outline;
mod unchecked;
mod walls;
mod width;

pub use accepted::{ACCEPTED_LIMIT_UNUSED, AcceptedLimit, LimitAccepted, WallSide};
pub(crate) use accepted::{Exceptions, KINDS, Miss};
pub(crate) use finishes::{Drawn, Effect, Prism, drawn, effects};
pub(crate) use unchecked::{Unchecked, unchecked};

/// No declared drill or cutter makes a hole of this diameter.
pub const DRILL_MISSING: &str = "drill_missing";
/// The tools that fit do not reach the depth.
pub const TOOL_TOO_SHORT: &str = "tool_too_short";
/// A pocket or cut is narrower than every cutter.
pub const CUTTER_TOO_WIDE: &str = "cutter_too_wide";
/// A cutter leaves a larger radius in an inner corner than the model has.
pub const INNER_CORNER_TOO_TIGHT: &str = "inner_corner_too_tight";
/// Less material than `min_wall` is left beside machining, under a recess,
/// between two, or to a chamfered or rounded edge;
/// `wall_kept` gives the limit for the material behind a hole.
pub const WALL_TOO_THIN: &str = "wall_too_thin";

/// How far beside a wall the material is probed.
const PROBE_MM: f64 = 2.0 * CONTACT_FIT_MM;
/// Directions a hole's wall is measured in.
// not a tolerance: a sampling count.
const RIM_LINES: u32 = 32;
/// Places along a recess's wall it is looked for at, and down a hole's depth
/// its wall is measured at.
// not a tolerance: sampling places.
const ALONG: [f64; 5] = [0.02, 0.25, 0.5, 0.75, 0.98];
const DOWN: [f64; 3] = [0.1, 0.5, 0.9];
/// The sine of the least turn that is a corner, not a smooth joint. The exact
/// kernel carries a chamfer or fillet on through a joint up to the same turn.
// not a tolerance: about 6 degrees.
const CORNER_SINE: f64 = 0.1;
/// Most operations one issue names.
const MAX_NAMED: usize = 8;

/// A drill or cutter: its diameter and the depth it reaches.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
pub struct ShopTool {
    pub diameter_mm: f64,
    pub reach_mm: f64,
}

/// The tools of the workshop that makes the parts of `materials` (empty:
/// every part no other workshop names).
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct Workshop {
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub materials: BTreeSet<String>,
    pub drills: Vec<ShopTool>,
    pub cutters: Vec<ShopTool>,
    /// The largest radius left in a sharp inner corner that is accepted.
    pub corner_radius_mm: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_wall_mm: Option<f64>,
}

/// One finding about one operation, before the like ones of a part are joined.
struct Finding {
    miss: Miss,
    /// What the like findings share, and the sentence after the names.
    detail: String,
    /// Smaller is worse; the worst gives the place.
    rank: f64,
    where_mm: [[f64; 3]; 2],
    hint: String,
    /// Measured with the tool that accepting the finding before it takes for
    /// granted, so it is told only once that one is accepted.
    follows: bool,
}

fn text(value: f64) -> String {
    number_text((value * 1000.0).round() / 1000.0 + 0.0)
}

fn sizes(tools: &[ShopTool]) -> String {
    tools
        .iter()
        .map(|tool| format!("d{}", text(tool.diameter_mm)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The workshop that makes `part`: the one naming its material, else the one
/// for every material.
fn shop_of<'a>(model: &'a ProgramModel, part: &Part) -> Option<&'a Workshop> {
    let named = part.material.as_ref().and_then(|material| {
        (model.workshops.iter()).find(|shop| shop.materials.contains(material.as_str()))
    });
    named.or_else(|| {
        model
            .workshops
            .iter()
            .find(|shop| shop.materials.is_empty())
    })
}

/// The least material kept behind a blind hole of `part` and between its holes
/// from opposite sides: what its workshop declares, never less than
/// `THIN_WALL_MM`. The hole checks of `validate` report those walls.
pub(crate) fn wall_kept(model: &ProgramModel, part: &Part) -> f64 {
    wall_declared(model, part).map_or(THIN_WALL_MM, |least| least.max(THIN_WALL_MM))
}

/// The `min_wall` of the workshop that makes `part`.
fn wall_declared(model: &ProgramModel, part: &Part) -> Option<f64> {
    (part.made() && model.in_production(part))
        .then(|| shop_of(model, part)?.min_wall_mm)
        .flatten()
}

fn machined(part: &Part) -> bool {
    part.operations.iter().any(|operation| {
        matches!(
            operation,
            ProgramOperation::Hole(_) | ProgramOperation::Pocket(_) | ProgramOperation::Cut(_)
        )
    })
}

/// Whether `part` was given a shape by an operation the tools are not checked
/// against, or is no extrusion, so that a recess in it can go unseen.
fn unjudged(part: &Part) -> bool {
    !matches!(part.body, ProgramPartBody::Extrusion { .. })
        || part.operations.iter().any(|operation| {
            matches!(
                operation,
                ProgramOperation::Boolean(_)
                    | ProgramOperation::Shell(_)
                    | ProgramOperation::FaceOffset(_)
            )
        })
}

/// The made parts whose machining was not all checked: it was made by an
/// operation not judged here, no workshop is declared for the part or lists no
/// such tools, the material around the machining is not known, or no cutter
/// reaches along the whole of an outline that turns inwards.
#[must_use]
pub fn unverified_parts(model: &ProgramModel) -> Vec<String> {
    model
        .parts
        .iter()
        .filter(|part| part.made() && model.in_production(part))
        .filter(|part| {
            if unjudged(part) {
                return true;
            }
            let drawn = drawn(part);
            let part = &*drawn.part;
            let outline = outline::recess(&drawn);
            if !machined(part) && outline.is_none() {
                return false;
            }
            let Some(shop) = shop_of(model, part) else {
                return true;
            };
            let milled = outline.is_some()
                || part.operations.iter().any(|operation| {
                    matches!(
                        operation,
                        ProgramOperation::Pocket(_) | ProgramOperation::Cut(_)
                    )
                });
            part.holes().next().is_some() && shop.drills.is_empty()
                || !drawn.all_known() && radius_matters(shop)
                || milled && shop.cutters.is_empty()
                || (milled || shop.min_wall_mm.is_some()) && part.material_test(true).is_none()
                || outline::out_of_reach(&drawn, shop)
        })
        .map(|part| part.name.clone())
        .collect()
}

/// Whether some cutter leaves more in an inner corner than is accepted: only
/// then does one whose finish is not worked out leave anything to check.
fn radius_matters(shop: &Workshop) -> bool {
    (shop.cutters.iter())
        .any(|cutter| cutter.diameter_mm / 2.0 > shop.corner_radius_mm + CONTACT_FIT_MM)
}

/// The made parts with holes, pockets, cuts or an outline that turns inwards
/// whose workshop declares no `min_wall`: how thin a wall may be left in them was not said.
#[must_use]
pub fn walls_unverified(model: &ProgramModel) -> Vec<String> {
    model
        .parts
        .iter()
        .filter(|part| part.made() && model.in_production(part))
        .filter(|part| shop_of(model, part).is_some_and(|shop| shop.min_wall_mm.is_none()))
        .filter(|part| machined(part) || outline::recess(&drawn(part)).is_some())
        .map(|part| part.name.clone())
        .collect()
}

/// The chamfers and fillets, as "bevel in plate", of machined parts with a
/// `min_wall` that the walls were not all measured to.
#[must_use]
pub fn finishes_unverified(model: &ProgramModel) -> Vec<String> {
    model
        .parts
        .iter()
        .filter(|part| part.made() && model.in_production(part))
        .filter_map(|part| {
            let least = shop_of(model, part)?.min_wall_mm?;
            let drawn = drawn(part);
            let material = drawn.part.material_test(true)?;
            let mut open: BTreeSet<&str> = outline::recess(&drawn)
                .map_or_else(BTreeSet::new, |outline| {
                    outline::finishes_near(&drawn.part, &outline, &material, least)
                });
            if machined(part) {
                let unsure = walls::unsure(&drawn.part, part, &recesses(&drawn), &material, least);
                open.extend(finishes::unmeasured(part, &unsure).map(|finish| finish.name.as_str()));
            }
            let named = open.into_iter();
            Some(
                named
                    .map(|finish| format!("{finish} in {}", part.name))
                    .collect::<Vec<_>>(),
            )
        })
        .flatten()
        .collect()
}

pub(crate) fn issues(
    model: &ProgramModel,
    exceptions: &mut Exceptions<'_>,
    issues: &mut Vec<Issue>,
) {
    if model.workshops.is_empty() {
        return;
    }
    for part in &model.parts {
        if !part.made() || !model.in_production(part) {
            continue;
        }
        let Some(shop) = shop_of(model, part) else {
            continue;
        };
        let drawn = drawn(part);
        let outline = outline::recess(&drawn);
        if !machined(part) && outline.is_none() {
            continue;
        }
        // The part as given is read only for what its finishes take away.
        let (given, part) = (part, &*drawn.part);
        let mut found = Vec::new();
        for (hole, (entry, inward)) in part.finished_holes() {
            drilled(part, shop, hole, entry, inward, &mut found);
        }
        if let Some(material) = part.material_test(true) {
            let recesses = recesses(&drawn);
            if !shop.cutters.is_empty() {
                for recess in recesses.iter().chain(&outline) {
                    milled(part, shop, recess, &material, &mut found);
                }
            }
            if let Some(least) = shop.min_wall_mm {
                walls::find(part, given, &recesses, &material, least, &mut found);
                hole_walls(part, &material, least, &mut found);
                for recess in recesses.iter().chain(&outline) {
                    between_sides::find(part, recess, &recesses, &material, least, &mut found);
                }
            }
        }
        // Before like findings are joined: accepting one hides no other.
        let mut notes = notes(&part.name, &found, exceptions).into_iter();
        let mut open = false;
        found.retain_mut(|finding| {
            let note = notes.next().flatten();
            if !finding.follows {
                open = note.is_some();
            } else if open {
                return false;
            }
            let Some(note) = note else {
                return false;
            };
            finding.detail += &note;
            true
        });
        report(part, found, issues);
    }
}

/// What `Exceptions::missed` says of each finding in `part`. An acceptance that
/// names no face is of the thinnest wall there without one of its own, and of
/// that alone: the others are still told (review run 1803).
fn notes(part: &str, found: &[Finding], exceptions: &mut Exceptions<'_>) -> Vec<Option<String>> {
    let mut thinnest: BTreeMap<String, usize> = BTreeMap::new();
    for (index, Finding { miss, .. }) in found.iter().enumerate() {
        if miss.face.is_some() && !exceptions.names_face(part, miss) {
            let kept = thinnest.entry(miss.place()).or_insert(index);
            if miss.measured_mm < found[*kept].miss.measured_mm {
                *kept = index;
            }
        }
    }
    (found.iter().enumerate())
        .map(|(index, Finding { miss, .. })| {
            let faceless = thinnest.get(&miss.place()) == Some(&index);
            let face = miss.face.as_deref().filter(|_| !faceless);
            exceptions.missed(part, miss, face)
        })
        .collect()
}

/// What the machining does not keep to of the declared workshops: by issue
/// kind the parts, one entry per issue, and what `accept_limit()` accepts. The
/// walls at holes count as missed only against a declared `min_wall`, not
/// against the `THIN_WALL_MM` kept without one.
#[must_use]
pub fn limits(model: &ProgramModel) -> (BTreeMap<String, Vec<String>>, Vec<LimitAccepted>) {
    let mut exceptions = Exceptions::of(model);
    let mut found = Vec::new();
    issues(model, &mut exceptions, &mut found);
    for part in &model.parts {
        if exceptions.names(&part.name) {
            // Accepted is also what is under the wall kept without a workshop.
            let least = wall_kept(model, part);
            crate::validate::part_holes(part, least, &mut exceptions, &mut Vec::new());
        }
        if let Some(least) = wall_declared(model, part) {
            let mut holes = Vec::new();
            crate::validate::part_holes(part, least, &mut exceptions, &mut holes);
            found.extend((holes.into_iter()).filter(|issue| KINDS.contains(&issue.kind)));
        }
    }
    let mut missed = BTreeMap::<String, Vec<String>>::new();
    for issue in found {
        let parts = missed.entry(issue.kind.to_owned()).or_default();
        parts.extend(issue.parts);
    }
    (missed, exceptions.found())
}

/// The walls at holes that `report` tells as too thin in parts no `min_wall` is
/// declared for: whether one so thin is meant was not said. Against a declared
/// one `limits` tells what is missed.
#[must_use]
pub fn undeclared_thin_walls<'a>(
    report: &'a crate::Report,
    model: &ProgramModel,
) -> Vec<&'a Issue> {
    let declared: BTreeSet<&str> = (model.parts.iter())
        .filter(|part| wall_declared(model, part).is_some())
        .map(|part| part.name.as_str())
        .collect();
    (report.issues.iter())
        .filter(|issue| {
            [HOLE_WALL_TOO_THIN, crate::opposing_holes::WALL_TOO_THIN].contains(&issue.kind)
        })
        .filter(|issue| !(issue.parts.iter()).any(|part| declared.contains(part.as_str())))
        .collect()
}

/// One issue for the like findings of a part, at the worst of them. Of the thin
/// walls only those read more than once are alike, those of the same operations,
/// side and face: joined with others, all but the thinnest would go unsaid, and so
/// would an edit that thins them (review run 1802).
fn report(part: &Part, found: Vec<Finding>, issues: &mut Vec<Issue>) {
    let mut groups: Vec<Vec<Finding>> = Vec::new();
    for finding in found {
        let like = groups.iter_mut().find(|group| {
            group[0].miss.kind == finding.miss.kind
                && if finding.miss.kind == WALL_TOO_THIN {
                    group[0].miss.subject() == finding.miss.subject()
                } else {
                    group[0].detail == finding.detail
                }
        });
        match like {
            Some(group) => group.push(finding),
            None => groups.push(vec![finding]),
        }
    }
    for mut group in groups {
        group.sort_by(|a, b| a.rank.total_cmp(&b.rank));
        let worst = &group[0];
        let mut names: Vec<String> = Vec::new();
        for finding in &group {
            let name = finding.miss.operations.join(" and ");
            if !names.contains(&name) {
                names.push(name);
            }
        }
        let subject = if worst.miss.kind == WALL_TOO_THIN {
            worst.miss.subject()
        } else {
            names.join(", ")
        };
        let more = names.len().saturating_sub(MAX_NAMED);
        names.truncate(MAX_NAMED);
        let mut named = names.join(", ");
        if more > 0 {
            named += &format!(" and {more} more");
        }
        let corners = worst.where_mm.map(|at| part.to_world(at));
        let round = |value: f64| (value * 1000.0).round() / 1000.0 + 0.0;
        issues.push(Issue {
            measured: Some(worst.miss.measured()),
            source_lines: Vec::new(),
            subject: Some(subject),
            severity: Severity::Warning,
            kind: worst.miss.kind,
            parts: vec![part.name.clone()],
            message: format!("{named} in {}: {}", part.name, worst.detail),
            where_mm: Some((
                std::array::from_fn(|i| round(corners[0][i].min(corners[1][i]))),
                std::array::from_fn(|i| round(corners[0][i].max(corners[1][i]))),
            )),
            hint: worst.hint.clone() + &worst.miss.offer(&part.name),
        });
    }
}

/// The tool that is taken for one the workshop lacks, once that is accepted.
fn assumed(tool: &str, diameter: f64, reach: f64) -> String {
    format!(
        "a d{} {tool} that reaches {} mm",
        text(diameter),
        text(reach)
    )
}

/// The tools that make `hole`, how deep they reach, and how deep they have to:
/// `None` when what is left of the part on its line is not known.
fn drilling<'a>(
    part: &Part,
    shop: &'a Workshop,
    hole: &Hole,
    (entry, inward): ([f64; 3], [f64; 3]),
) -> (Vec<&'a ShopTool>, f64, Option<f64>) {
    let world = crate::frame::apply(&part.rotation, inward);
    let span = part.reach(world) - dot(part.to_world(entry), world);
    let mut depth = if hole.through {
        hole.depth_mm.min(span)
    } else {
        hole.depth_mm
    };
    let fitting: Vec<&ShopTool> = (shop.drills.iter())
        .filter(|drill| (drill.diameter_mm - hole.diameter_mm).abs() <= CONTACT_FIT_MM)
        .chain(
            (shop.cutters.iter())
                .filter(|cutter| cutter.diameter_mm <= hole.diameter_mm + CONTACT_FIT_MM),
        )
        .collect();
    let reach = fitting.iter().map(|tool| tool.reach_mm).fold(0.0, f64::max);
    // The tool need only reach through what is left of the part on its line.
    if hole.through && reach < depth - CONTACT_FIT_MM {
        match part.last_material(entry, inward, hole.diameter_mm / 2.0, 0.0, depth) {
            Some(crossed) => depth = crossed,
            // `unverified_parts` lists the part.
            None if unjudged(part) && !fitting.is_empty() => return (fitting, reach, None),
            None => {}
        }
    }
    (fitting, reach, Some(depth))
}

fn drilled(
    part: &Part,
    shop: &Workshop,
    hole: &Hole,
    entry: [f64; 3],
    inward: [f64; 3],
    found: &mut Vec<Finding>,
) {
    if shop.drills.is_empty() {
        return;
    }
    let (fitting, reach, Some(depth)) = drilling(part, shop, hole, (entry, inward)) else {
        return;
    };
    let place = [entry, add(entry, scale(inward, depth))];
    let miss = |kind, measured_mm, limit_mm, assumes| Miss {
        kind,
        operations: vec![hole.id.clone()],
        side: None,
        face: None,
        measured_mm,
        bound: None,
        limit_mm,
        assumes,
    };
    if fitting.is_empty() {
        let mut near = shop.drills.clone();
        near.sort_by(|a, b| {
            let off = |tool: &ShopTool| (tool.diameter_mm - hole.diameter_mm).abs();
            off(a).total_cmp(&off(b))
        });
        near.truncate(2);
        found.push(Finding {
            miss: miss(
                DRILL_MISSING,
                hole.diameter_mm,
                None,
                Some(assumed("drill", hole.diameter_mm, depth)),
            ),
            detail: format!(
                "d{} is not among the workshop's drills ({}), and no cutter is narrow enough to mill it",
                text(hole.diameter_mm),
                sizes(&shop.drills)
            ),
            rank: 0.0,
            where_mm: place,
            hint: format!(
                "Use a diameter the workshop has (nearest {}), or add the drill to workshop(drills=…).",
                sizes(&near)
            ),
            follows: false,
        });
    } else if reach < depth - CONTACT_FIT_MM {
        found.push(Finding {
            miss: miss(TOOL_TOO_SHORT, depth, Some(reach), None),
            detail: format!(
                "d{} is {} mm deep ({} x its diameter); the workshop's tools for it reach {} mm",
                text(hole.diameter_mm),
                text(depth),
                text((depth / hole.diameter_mm * 10.0).round() / 10.0),
                text(reach)
            ),
            rank: reach - depth,
            where_mm: place,
            hint: if hole.through {
                "Drill it from both sides as two holes, use a larger diameter, or declare a longer drill."
            } else {
                "Drill shallower, use a larger diameter, or declare a longer drill."
            }
            .to_owned(),
            follows: false,
        });
    }
}

/// An inner corner of a recess, on the finished part.
struct Corner {
    at: [f64; 3],
    /// Unit directions from the corner out through each of its two walls.
    out: [[f64; 3]; 2],
    radius_mm: f64,
    /// Whether a finish of it was not worked out: then neither is its radius.
    open: bool,
}

/// One wall of a recess: its ends and middle places at the top, and the unit
/// direction out of the recess there.
struct Wall {
    places: Vec<([f64; 3], [f64; 3])>,
}

/// A pocket or cut on the finished part, or all that is outside its outline.
struct Recess<'a> {
    /// Whether it is what is outside the part's own outline.
    outside: bool,
    name: &'a str,
    /// Unit direction from its top to its floor, and the depth in the part.
    down: [f64; 3],
    depth_mm: f64,
    /// The short side of the rectangle around it as it is drawn. What a cutter
    /// must pass is `narrowest`.
    width_mm: f64,
    /// Whether that rectangle is a square.
    square: bool,
    walls: Vec<Wall>,
    corners: Vec<Corner>,
    bounds: [[f64; 3]; 2],
    /// The outline across the part's z, and the heights it spans.
    outline: Vec<[f64; 2]>,
    /// The curve of the profile each side of the outline is a piece of; none
    /// for a straight side.
    curves: Vec<Option<usize>>,
    sides: between_two::Sides,
    z: [f64; 2],
    opening: Opening,
}

/// The outline of a recess where a cutter goes in, in its own plane: that of a
/// pocket in a side face does not lie across the part's z.
struct Opening {
    origin: [f64; 3],
    axes: [[f64; 3]; 2],
    points: Vec<[f64; 2]>,
    /// The side of the profile each side of `points` is a piece of.
    pieces: Vec<usize>,
    /// The names of those sides; none for a pocket.
    names: Vec<String>,
}

impl Opening {
    fn at(&self, point: [f64; 2]) -> [f64; 3] {
        let [a, b] = self.axes;
        add(self.origin, add(scale(a, point[0]), scale(b, point[1])))
    }

    /// The lines the flat faces of `part`'s body draw in this plane, taken
    /// `by` further: for each its normal and how far along it the line lies.
    fn body_lines(&self, part: &Part, by: [f64; 3]) -> Vec<([f64; 2], f64)> {
        let ProgramPartBody::Extrusion { distance_mm, .. } = part.body else {
            return Vec::new();
        };
        let origin = add(self.origin, by);
        let corners = outline_corners(part);
        let sides = (0..corners.len()).filter_map(|index| {
            let along = sub(corners[(index + 1) % corners.len()], corners[index]);
            let normal = crate::frame::normalized([along[1], -along[0], 0.0])?;
            Some((normal, corners[index]))
        });
        let ends = [0.0, distance_mm].map(|z| {
            let at = [0.0, 0.0, z];
            ([0.0, 0.0, 1.0], part.bounds_after(0, (at, at)).0)
        });
        (sides.chain(ends))
            .map(|(normal, at)| {
                let across = self.axes.map(|axis| dot(normal, axis));
                (across, dot(normal, sub(at, origin)))
            })
            .collect()
    }
}

fn recesses<'a>(drawn: &'a Drawn<'_>) -> Vec<Recess<'a>> {
    let part = &*drawn.part;
    let mut all: Vec<Recess<'_>> = part
        .finished_pockets()
        .filter_map(|(pocket, corners)| {
            let side = |index: usize| sub(corners[index], corners[0]);
            let sides = [side(1), side(2), side(4)];
            let [u, v, down] = [
                crate::frame::normalized(sides[0])?,
                crate::frame::normalized(sides[1])?,
                crate::frame::normalized(sides[2])?,
            ];
            let world = crate::frame::apply(&part.rotation, down);
            let span = part.reach(world) - dot(part.to_world(corners[0]), world);
            let wall = |from: usize, to: usize, out: [f64; 3]| Wall {
                places: ALONG
                    .map(|t| {
                        let along = scale(sub(corners[to], corners[from]), t);
                        (add(corners[from], along), out)
                    })
                    .to_vec(),
            };
            let back = |axis: [f64; 3]| scale(axis, -1.0);
            let corner = |index: usize, out: [[f64; 3]; 2]| Corner {
                at: corners[index],
                out,
                radius_mm: 0.0,
                open: false,
            };
            let (outline, named) = footprint(&corners);
            Some(Recess {
                outside: false,
                name: &pocket.id,
                down,
                depth_mm: pocket.depth_mm.min(span),
                width_mm: length(sides[0]).min(length(sides[1])),
                square: (length(sides[0]) - length(sides[1])).abs() <= CONTACT_FIT_MM,
                walls: vec![
                    wall(0, 2, back(u)),
                    wall(1, 3, u),
                    wall(0, 1, back(v)),
                    wall(2, 3, v),
                ],
                corners: vec![
                    corner(0, [back(u), back(v)]),
                    corner(1, [u, back(v)]),
                    corner(2, [back(u), v]),
                    corner(3, [u, v]),
                ],
                bounds: [corners[0], corners[7]],
                outline,
                curves: vec![None; 4],
                sides: named,
                z: [
                    corners[0][2].min(corners[7][2]),
                    corners[0][2].max(corners[7][2]),
                ],
                opening: Opening {
                    origin: corners[0],
                    axes: [u, v],
                    points: {
                        let [across, along] = [length(sides[0]), length(sides[1])];
                        vec![[0.0, 0.0], [across, 0.0], [across, along], [0.0, along]]
                    },
                    pieces: (0..4).collect(),
                    names: Vec::new(),
                },
            })
        })
        .collect();
    let ProgramPartBody::Extrusion { distance_mm, .. } = &part.body else {
        return all;
    };
    let mut z = [distance_mm.min(0.0), distance_mm.max(0.0)];
    for (index, operation) in part.operations.iter().enumerate() {
        match operation {
            ProgramOperation::Mirror(mirror) if mirror.axis == 2 => {
                z = z.map(|value| 2.0 * mirror.center_mm - value);
                z.sort_by(f64::total_cmp);
            }
            ProgramOperation::Cut(cut) => {
                let floor = cut.depth_mm.map_or(z[0], |depth| (z[1] - depth).max(z[0]));
                // Mirrors written after the cut carry it on.
                all.push(prism_recess(
                    part,
                    (&cut.name, index + 1),
                    (&cut.segments, &drawn.open(&cut.name)),
                    [floor, z[1]],
                    false,
                ));
            }
            _ => {}
        }
    }
    all
}

/// What the sides of a pocket are called: after the values of its `rect=`, two
/// along each axis of its corners, then where it opens and its floor.
const POCKET_SIDES: [&str; 6] = ["u_min", "u_max", "v_min", "v_max", "opening", "floor"];

/// The outline across z of a pocket with an edge along it, and its sides: every
/// flat face of an extrusion lies across z or along it.
fn footprint(corners: &[[f64; 3]; 8]) -> (Vec<[f64; 2]>, between_two::Sides) {
    let rise = |bit: usize| (corners[1 << bit][2] - corners[0][2]).abs();
    let up = usize::from(rise(1) > rise(0));
    let up = if rise(2) > rise(up) { 2 } else { up };
    let (a, b) = ((up + 1) % 3, (up + 2) % 3);
    let outline = [0, 1 << a, 1 << a | 1 << b, 1 << b]
        .map(|index| [corners[index][0], corners[index][1]])
        .to_vec();
    let low = usize::from(corners[1 << up][2] < corners[0][2]);
    let sides = between_two::Sides {
        names: POCKET_SIDES.map(ToOwned::to_owned).to_vec(),
        edges: vec![2 * b, 2 * a + 1, 2 * b + 1, 2 * a],
        ends: [2 * up + low, 2 * up + 1 - low],
    };
    (outline, sides)
}

/// What the sides of a profile are called; the one a finish put in a corner
/// (`finishes::drawn`) has no name of its own.
fn side_names(segments: &[ProgramProfileSegment]) -> Vec<String> {
    (segments.iter().enumerate())
        .map(|(index, segment)| {
            let before = &segments[(index + segments.len() - 1) % segments.len()];
            if segment.name.is_empty() {
                format!("corner after {}", before.name)
            } else {
                segment.name.clone()
            }
        })
        .collect()
}

/// The unit direction of travel at `t` of a segment, from a short chord.
fn travel(segment: &ProgramProfileSegment, t: f64) -> [f64; 2] {
    let (a, b) = (
        segment.point_at((t - 0.001).max(0.0)),
        segment.point_at((t + 0.001).min(1.0)),
    );
    let step = [b[0] - a[0], b[1] - a[1]];
    let size = step[0].hypot(step[1]).max(ROUNDING);
    [step[0] / size, step[1] / size]
}

/// What `segments` take away between the heights `floor` and `top` of `part`,
/// inside them or `outside`, carried on by its operations from `first` on. The
/// radius of the corners at the places `open` is not known.
fn prism_recess<'a>(
    part: &Part,
    (name, first): (&'a str, usize),
    (segments, open): (&[ProgramProfileSegment], &[[f64; 2]]),
    [floor, top]: [f64; 2],
    outside: bool,
) -> Recess<'a> {
    let point = |at: [f64; 3]| part.bounds_after(first, (at, at)).0;
    let turned = |at: [f64; 3], direction: [f64; 3]| sub(point(add(at, direction)), point(at));
    let sense = ProgramProfileSegment::doubled_signed_area(segments).signum()
        * if outside { -1.0 } else { 1.0 };
    // Out of the removed region: to the right of a counter-clockwise loop.
    let outward = |step: [f64; 2]| [step[1] * sense, -step[0] * sense, 0.0];
    let lift = |at: [f64; 2]| [at[0], at[1], top];
    let mut corners = Vec::new();
    let mut walls = Vec::new();
    for (number, segment) in segments.iter().enumerate() {
        let next = &segments[(number + 1) % segments.len()];
        let (before, after) = (travel(segment, 1.0), travel(next, 0.0));
        let turn = (before[0] * after[1] - before[1] * after[0]) * sense;
        if turn > CORNER_SINE {
            let at = lift(segment.end_mm);
            corners.push(Corner {
                at: point(at),
                out: [turned(at, outward(before)), turned(at, outward(after))],
                radius_mm: 0.0,
                open: open.contains(&segment.end_mm),
            });
        }
        if let Some(arc) = segment.arc
            && arc.clockwise == (sense < 0.0)
        {
            let at = segment.point_at(0.5);
            let out = turned(lift(at), outward(travel(segment, 0.5)));
            corners.push(Corner {
                at: point(lift(at)),
                out: [out, out],
                radius_mm: (at[0] - arc.center_mm[0]).hypot(at[1] - arc.center_mm[1]),
                open: false,
            });
        }
        if let Some((t, radius_mm)) = outline::tightest(segment, sense) {
            let at = lift(segment.point_at(t));
            let out = turned(at, outward(travel(segment, t)));
            corners.push(Corner {
                at: point(at),
                out: [out, out],
                radius_mm,
                open: false,
            });
        }
        walls.push(Wall {
            places: ALONG
                .map(|t| {
                    let at = lift(segment.point_at(t));
                    (point(at), turned(at, outward(travel(segment, t))))
                })
                .to_vec(),
        });
    }
    let (_, widths) = smallest_enclosing_rectangle(segments);
    let (min, max) = crate::model::profile_bounds(segments);
    let heights = [floor, top].map(|z| point([min[0], min[1], z])[2]);
    let outline: Vec<[f64; 2]> = (profile_outline(segments).into_iter())
        .map(|at| point(lift(at)))
        .map(|at| [at[0], at[1]])
        .collect();
    let down = turned(lift(min), [0.0, 0.0, -1.0]);
    let pieces: Vec<usize> = (segments.iter().enumerate())
        .flat_map(|(index, segment)| {
            let pieces = profile_outline(std::slice::from_ref(segment)).len();
            std::iter::repeat_n(index, pieces)
        })
        .collect();
    let names = side_names(segments);
    // The floor of a cut and where it opens, as its faces are named.
    let (start, end) = (names.len(), names.len() + 1);
    let sides = between_two::Sides {
        names: (names.iter().cloned())
            .chain(["start", "end"].map(ToOwned::to_owned))
            .collect(),
        edges: pieces.clone(),
        ends: if down[2] < 0.0 {
            [start, end]
        } else {
            [end, start]
        },
    };
    Recess {
        outside,
        name,
        down,
        depth_mm: top - floor,
        width_mm: if outside {
            f64::INFINITY
        } else {
            widths[0].min(widths[1])
        },
        square: (widths[0] - widths[1]).abs() <= CONTACT_FIT_MM,
        walls,
        corners,
        bounds: [point([min[0], min[1], floor]), point([max[0], max[1], top])],
        outline: outline.clone(),
        curves: (segments.iter().enumerate())
            .flat_map(|(index, segment)| {
                let curved = segment.arc.is_some() || segment.bezier.is_some();
                let pieces = profile_outline(std::slice::from_ref(segment)).len();
                std::iter::repeat_n(curved.then_some(index), pieces)
            })
            .collect(),
        sides,
        z: [heights[0].min(heights[1]), heights[0].max(heights[1])],
        opening: Opening {
            origin: [0.0, 0.0, heights[1]],
            axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            points: outline,
            pieces,
            names,
        },
    }
}

impl Recess<'_> {
    /// `at` on the top, taken down to `share` of the depth.
    fn deep(&self, at: [f64; 3], share: f64) -> [f64; 3] {
        add(at, scale(self.down, self.depth_mm * share))
    }

    /// The shares of the depth its walls are looked for at: near the floor, but
    /// a part's outline stands wherever other machining leaves some of it.
    fn looks(&self) -> &'static [f64] {
        if self.outside { &DOWN } else { &[0.9] }
    }

    /// Whether material stands behind both walls of `corner`.
    fn closed(&self, corner: &Corner, material: &impl Fn([f64; 3]) -> bool) -> bool {
        let [a, b] = corner.out;
        let beside = |at: [f64; 3], out: [f64; 3], other: [f64; 3]| {
            let into = if dot(out, other) > 1.0 - ROUNDING {
                [0.0; 3]
            } else {
                scale(other, -PROBE_MM)
            };
            material(add(add(at, scale(out, PROBE_MM)), into))
        };
        (self.looks().iter())
            .map(|share| self.deep(corner.at, *share))
            .any(|at| beside(at, a, b) && beside(at, b, a))
    }

    /// Whether a cutter cannot come in from the side: every wall stands.
    fn enclosed(&self, material: &impl Fn([f64; 3]) -> bool) -> bool {
        self.walls.iter().all(|wall| self.stands(wall, material))
    }

    fn stands(&self, wall: &Wall, material: &impl Fn([f64; 3]) -> bool) -> bool {
        wall.places
            .iter()
            .any(|(at, out)| material(add(self.deep(*at, 0.9), scale(*out, PROBE_MM))))
    }

    /// `outline` with its sides parted where the material behind them ends, at
    /// all of the `shares` of the depth.
    fn standing(
        &self,
        outline: width::Outline,
        part: &Part,
        material: &impl Fn([f64; 3]) -> bool,
        shares: &[f64],
    ) -> width::Outline {
        let lines = (self.opening).body_lines(part, scale(self.down, self.depth_mm * 0.9));
        outline.standing(&lines, |at| {
            (shares.iter()).any(|share| material(self.deep(self.opening.at(at), *share)))
        })
    }

    /// The narrowest place a cutter must pass: between two sides that stand,
    /// or, closed all round, the largest disc in it. None when a cutter of any
    /// width comes in from the side.
    fn narrowest(&self, part: &Part, material: &impl Fn([f64; 3]) -> bool) -> Option<Narrowest> {
        let opening = &self.opening;
        let outline = || {
            let outline = width::Outline::new(&opening.points, &opening.pieces);
            if self.outside {
                outline.outside()
            } else {
                outline
            }
        };
        let passage = (self.standing(outline(), part, material, self.looks())).narrowest();
        if let Some(found) = passage {
            return Some(Narrowest {
                width: found.width,
                place: [opening.at(found.from), self.deep(opening.at(found.to), 1.0)],
                end: found.end,
            });
        }
        (!self.outside && self.enclosed(material)).then(|| Narrowest {
            width: outline().widest(),
            place: self.bounds,
            end: false,
        })
    }
}

/// The narrowest place of a recess on the finished part.
struct Narrowest {
    width: f64,
    /// Across it, from the top to the floor.
    place: [[f64; 3]; 2],
    /// See `width::Passage::end`.
    end: bool,
}

/// Whether a cutter gets into `recess`, reaches its floor and leaves its inner
/// corners as they are modelled. When none gets in or reaches, the corners are
/// judged by the one that accepting this takes for granted (review run 1731).
fn milled(
    part: &Part,
    shop: &Workshop,
    recess: &Recess<'_>,
    material: &impl Fn([f64; 3]) -> bool,
    found: &mut Vec<Finding>,
) {
    let depth = recess.depth_mm;
    let narrowest = recess.narrowest(part, material);
    let binding = narrowest.is_some();
    // The chords of a curve read a little off the width all along.
    let (width, place, end) = narrowest.map_or((recess.width_mm, recess.bounds, false), |found| {
        let like = (found.width - recess.width_mm).abs() <= CONTACT_FIT_MM;
        let width = if like { recess.width_mm } else { found.width };
        (width, found.place, found.end)
    });
    let drilled = |radius: f64| {
        shop.drills.iter().any(|drill| {
            (drill.diameter_mm - 2.0 * radius).abs() <= CONTACT_FIT_MM
                && drill.reach_mm >= depth - CONTACT_FIT_MM
        })
    };
    // A round cut is a hole: a drill of its diameter makes it, but no slot.
    if recess.square
        && !recess.corners.is_empty()
        && (recess.corners.iter())
            .all(|c| (2.0 * c.radius_mm - recess.width_mm).abs() <= CONTACT_FIT_MM)
        && drilled(recess.width_mm / 2.0)
    {
        return;
    }
    let mut push = |kind, [measured_mm, limit_mm]: [f64; 2], detail, rank, hint, assumes| {
        found.push(Finding {
            follows: false,
            miss: Miss {
                kind,
                operations: vec![recess.name.to_owned()],
                side: None,
                face: None,
                measured_mm,
                bound: None,
                limit_mm: Some(limit_mm),
                assumes,
            },
            detail,
            rank,
            where_mm: if kind == CUTTER_TOO_WIDE {
                place
            } else {
                recess.bounds
            },
            hint,
        });
    };
    let narrow: Vec<&ShopTool> = (shop.cutters.iter())
        .filter(|cutter| !binding || cutter.diameter_mm <= width + CONTACT_FIT_MM)
        .collect();
    let mut taken = None;
    let mut left = (narrow.iter())
        .filter(|cutter| cutter.reach_mm >= depth - CONTACT_FIT_MM)
        .map(|cutter| cutter.diameter_mm / 2.0)
        .fold(f64::INFINITY, f64::min);
    if narrow.is_empty() {
        left = width / 2.0;
        taken = Some(assumed("cutter", width, depth));
        let least = (shop.cutters.iter())
            .map(|cutter| cutter.diameter_mm)
            .fold(f64::INFINITY, f64::min);
        push(
            CUTTER_TOO_WIDE,
            [width, least],
            format!(
                "{} mm {}, narrower than the workshop's cutters ({})",
                text(width),
                if end {
                    "across is the widest cutter that reaches the end of a notch in it"
                } else if width < recess.width_mm {
                    "wide at its narrowest"
                } else {
                    "wide"
                },
                sizes(&shop.cutters)
            ),
            width,
            "Widen it to a cutter's diameter, or add the cutter (or saw groove width) to workshop(cutters=…)."
                .to_owned(),
            taken.clone(),
        );
    } else if left.is_infinite() && recess.outside {
        // It may be made from another side: `unverified_parts` lists the part.
        return;
    } else if left.is_infinite() {
        let reach = narrow.iter().map(|tool| tool.reach_mm).fold(0.0, f64::max);
        // The one that comes nearest to the floor, a longer one of its kind.
        let diameter = (narrow.iter())
            .filter(|cutter| cutter.reach_mm >= reach - CONTACT_FIT_MM)
            .map(|cutter| cutter.diameter_mm)
            .fold(f64::INFINITY, f64::min);
        left = diameter / 2.0;
        taken = Some(assumed("cutter", diameter, depth));
        push(
            TOOL_TOO_SHORT,
            [depth, reach],
            format!(
                "{} mm deep; the workshop's cutters that fit reach {} mm",
                text(depth),
                text(reach)
            ),
            reach - depth,
            "Make it shallower or wider, or declare a longer cutter.".to_owned(),
            taken.clone(),
        );
    }
    let tight: Vec<&Corner> = (recess.corners.iter())
        .filter(|corner| {
            !corner.open
                && left > corner.radius_mm.max(shop.corner_radius_mm) + CONTACT_FIT_MM
                && recess.closed(corner, material)
                && !(corner.radius_mm > 0.0 && drilled(corner.radius_mm))
        })
        .collect();
    let least = tight
        .iter()
        .map(|c| c.radius_mm)
        .fold(f64::INFINITY, f64::min);
    if !tight.is_empty() {
        let tool = taken.as_ref().map_or_else(
            || format!("the narrowest cutter reaching {} mm", text(depth)),
            |tool| format!("{tool}, as accepted,"),
        );
        push(
            INNER_CORNER_TOO_TIGHT,
            [left, least.max(shop.corner_radius_mm)],
            format!(
                "{} inner corner{} of radius {} mm; {tool} leaves {} mm",
                tight.len(),
                if tight.len() == 1 { "" } else { "s" },
                text(least),
                text(left)
            ),
            least - left,
            format!(
                "Round the corners to {0} mm or more and the part that fits in them too, or accept them with workshop(corner_radius={0}).",
                text(left)
            ),
            None,
        );
        if let Some(corners) = found.last_mut() {
            corners.follows = taken.is_some();
            if recess.outside {
                // Its bounds are the whole part's: these corners alone.
                let first = tight[0].at;
                corners.where_mm = (tight.iter())
                    .flat_map(|corner| [corner.at, recess.deep(corner.at, 1.0)])
                    .fold([first; 2], |[low, high], at| {
                        [
                            std::array::from_fn(|i| low[i].min(at[i])),
                            std::array::from_fn(|i| high[i].max(at[i])),
                        ]
                    });
            }
        }
    }
}

/// Where a thin wall stands.
#[derive(Clone, Copy)]
enum Stands<'a> {
    /// Between two operations, at the sides of them named; two holes have none.
    BetweenTwo(Option<&'a str>),
    /// Beside or under one, to the face of the part named.
    Face(WallSide, &'a str),
    /// Beside one, between the two sides of it named.
    Between(&'a str),
}

fn thin(
    stands: Stands<'_>,
    operations: &[&str],
    wall: f64,
    least: f64,
    where_mm: [[f64; 3]; 2],
) -> Finding {
    let (side, face, stands) = match stands {
        Stands::BetweenTwo(None) => (None, None, "between them".to_owned()),
        Stands::BetweenTwo(Some(sides)) => (None, Some(sides), format!("between them, at {sides}")),
        Stands::Face(side, face) => {
            let stands = format!("{} it to face {face}", side.name());
            (Some(side), Some(face), stands)
        }
        Stands::Between(sides) => {
            let stands = format!("beside it, between its sides {sides}");
            (Some(WallSide::Beside), Some(sides), stands)
        }
    };
    Finding {
        miss: Miss {
            kind: WALL_TOO_THIN,
            operations: operations.iter().map(ToString::to_string).collect(),
            side,
            face: face.map(ToOwned::to_owned),
            measured_mm: wall,
            bound: None,
            limit_mm: Some(least),
            assumes: None,
        },
        detail: format!(
            "{} mm of material is left {stands}; the workshop keeps at least {} mm",
            text(wall),
            text(least)
        ),
        rank: wall,
        where_mm,
        hint: "Move the machining away from the edge or its neighbour, make it smaller, or use a thicker part."
            .to_owned(),
        follows: false,
    }
}

/// The wall `gap` between two operations, at the `sides` of them named.
fn thin_between(
    operations: [&str; 2],
    sides: Option<&str>,
    (wall, from, to): walls::Gap,
    least: f64,
) -> Finding {
    let stands = Stands::BetweenTwo(sides);
    thin(stands, &operations, wall, least, [from, to])
}

/// The walls to the outside of `stock` met from `starts` that are thinner than
/// `least`; one that starts outside the material is open, not thin.
fn thin_from(
    material: &impl Fn([f64; 3]) -> bool,
    stock: &impl Fn([f64; 3]) -> bool,
    starts: impl Iterator<Item = ([f64; 3], [f64; 3])>,
    least: f64,
) -> impl Iterator<Item = walls::Gap> {
    starts
        .map(move |(from, out)| (leaves(material, from, out, 0.0, least + 1.0), from, out))
        .filter(move |(wall, ..)| *wall > PROBE_MM && *wall < least - CONTACT_FIT_MM)
        .filter(|(wall, from, out)| !stock(add(*from, scale(*out, wall + PROBE_MM))))
        .map(|(wall, from, out)| (wall, from, add(from, scale(out, wall))))
}

/// The corners of the finished part's outline across its z.
fn outline_corners(part: &Part) -> Vec<[f64; 3]> {
    let ProgramPartBody::Extrusion { segments, .. } = &part.body else {
        return Vec::new();
    };
    profile_outline(segments)
        .into_iter()
        .map(|at| [at[0], at[1], 0.0])
        .map(|at| part.bounds_after(0, (at, at)).0)
        .collect()
}

fn hole_walls(
    part: &Part,
    material: &impl Fn([f64; 3]) -> bool,
    least: f64,
    found: &mut Vec<Finding>,
) {
    let holes: Vec<_> = part.finished_holes().collect();
    let bores: Vec<_> = (holes.iter())
        .map(|(hole, placed)| walls::Bore::new(part, hole, *placed))
        .collect();
    // The wall to a recess is `walls::find`'s.
    let Some(stock) = part.material_test(false) else {
        return;
    };
    let corners = outline_corners(part);
    let (Some(body), Some(faces)) = (walls::body(part), faces_met::Faces::of(part)) else {
        return;
    };
    for (index, (hole, (entry, inward))) in holes.iter().enumerate() {
        let radius = hole.diameter_mm / 2.0;
        let world = crate::frame::apply(&part.rotation, *inward);
        let span = part.reach(world) - dot(part.to_world(*entry), world);
        let depth = hole.depth_mm.min(span);
        let axis = if inward[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let across = cross(*inward, axis);
        let u = scale(across, 1.0 / length(across));
        let v = cross(*inward, u);
        // Across z the part's outline changes along the hole, at its corners.
        let mut depths = DOWN.map(|share| depth * share).to_vec();
        if inward[2].abs() < 0.5 {
            depths.extend(
                (corners.iter())
                    .map(|corner| dot(sub(*corner, *entry), *inward))
                    .flat_map(|at| [at - PROBE_MM, at + PROBE_MM])
                    .filter(|at| (depth * DOWN[0]..=depth).contains(at)),
            );
        }
        let depths = &depths;
        let round = (0..RIM_LINES).map(|line| {
            let angle = std::f64::consts::TAU * f64::from(line) / f64::from(RIM_LINES);
            add(scale(u, angle.cos()), scale(v, angle.sin()))
        });
        // And straight at the nearest place of each side of the outline.
        let aimed = if inward[2].abs() > 0.5 {
            faces.towards([entry[0], entry[1]], radius + least)
        } else {
            Vec::new()
        };
        let rim = round.chain(aimed).flat_map(|out| {
            depths.iter().map(move |down| {
                let down = scale(*inward, *down);
                (add(add(*entry, down), scale(out, radius)), out)
            })
        });
        let past = bores[index].past_end(part, hole, &body, material, least);
        let mut beside = BTreeMap::new();
        for gap in thin_from(material, &stock, rim, least).chain(past) {
            if let Some(face) = faces.met(&gap) {
                faces_met::keep(&mut beside, face, gap);
            }
        }
        let beside = faces.own_walls(beside, |corner| bores[index].off(corner));
        for (face, (wall, from, to)) in beside {
            let stands = Stands::Face(WallSide::Beside, faces.name(face));
            found.push(thin(stands, &[&hole.id], wall, least, [from, to]));
        }
        // opposing_holes checks the holes from opposite sides.
        for (next, (other, (other_entry, other_inward))) in holes.iter().enumerate().skip(index + 1)
        {
            if crate::opposing_holes::opposed(*inward, *other_inward) {
                continue;
            }
            let names = [hole.id.as_str(), other.id.as_str()];
            if dot(*inward, *other_inward) < 1.0 - ROUNDING {
                let gap = bores::between(&bores[index], &bores[next], material, least);
                found.extend(gap.map(|gap| thin_between(names, None, gap, least)));
                continue;
            }
            let delta = sub(*other_entry, *entry);
            let along = dot(delta, *inward);
            let aside = sub(delta, scale(*inward, along));
            let offset = length(aside);
            let wall = offset - radius - other.diameter_mm / 2.0;
            // One starts past the end of the other, as from a step of the part;
            // `validate` sees the wall when it is straight behind.
            if along >= depth || along + other.depth_mm <= 0.0 {
                if wall > PROBE_MM {
                    let gap = bores::between(&bores[index], &bores[next], material, least);
                    found.extend(gap.map(|gap| thin_between(names, None, gap, least)));
                }
                continue;
            }
            // Bores that run into each other are one shape: a counterbore, a slot.
            if wall <= PROBE_MM || wall >= least - CONTACT_FIT_MM {
                continue;
            }
            let out = scale(aside, 1.0 / offset);
            let from = add(
                add(*entry, scale(*inward, along.max(0.0))),
                scale(out, radius),
            );
            let gap = (wall, from, add(from, scale(out, wall)));
            found.push(thin_between(names, None, gap, least));
        }
    }
}
