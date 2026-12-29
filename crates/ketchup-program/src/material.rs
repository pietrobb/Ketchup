//! How much of a part's material lies along a straight line from a point on
//! it: the extruded profile less the cuts and pockets in it, not the reach of
//! the profile before them (review 2026-10-17 PG-4). A 12 mm hole in an
//! 18 mm thick part on the line of a 10 mm groove in its back meets the groove
//! after 8 mm; in an L profile it ends where the 18 mm leg does. A drill of
//! radius r is followed on its axis and on its rim (review 2026-10-18 PG-11):
//! a 12 mm hole whose axis misses a groove by 4 mm still cuts 2 mm into it.
//! Booleans count as cuts do (review run 1754: a 30 mm thick part trimmed to
//! 18 mm was drilled as one of 30 mm). What is not followed gives no measure.

use crate::contact::polygon::{self, Rings};
use crate::extent;
use crate::faces::profile_outline;
use crate::frame;
use crate::model::{
    Hole, Part, Pocket, ProgramBooleanKind, ProgramCut, ProgramOperation, ProgramPartBody,
    ProgramShell,
};
use ketchup_geometry::linalg::{add, cross, dot, length, point_segment_distance2, scale, sub};
use ketchup_model::tolerance::CONTACT_FIT_MM;
use std::cell::Cell;
use std::collections::BTreeSet;

/// Steps along the line between material tests; a gap thinner than this
/// can be missed.
// not a tolerance: the probe step along the line, refined by bisection.
const STEP_MM: f64 = 0.2;

/// Lines on a drill's rim; a cut reaching less than r·(1 − cos(π/32)),
/// 0.03 mm for a 12 mm drill, into the rim between two of them is missed.
// not a tolerance: a sampling count.
const RIM_LINES: u32 = 32;

impl Part {
    /// Distance in mm from `entry` along unit `inward` (both in the part's
    /// frame) to where a drill of `radius` (0 for the line alone) first
    /// leaves the part's material, on its axis or its rim, looked for up to
    /// `limit`. A line starting in a recess of the entry face is followed from
    /// its floor if that lies within `recess`, else it has 0 mm, as one in an
    /// opening has. The rim is taken `CONTACT_FIT_MM` inside, so that a hole
    /// touching a face's edge keeps the material of that face. `None` when
    /// the drill meets what is not followed (see [`Part::known_test`]); other
    /// holes and rounded or chamfered edges are left out.
    #[must_use]
    pub fn material_along(
        &self,
        entry: [f64; 3],
        inward: [f64; 3],
        radius: f64,
        recess: f64,
        limit: f64,
    ) -> Option<f64> {
        if let Some(material) = self.material_test(true) {
            return Some(along(&material, entry, inward, radius, recess, limit));
        }
        known(&self.known_test(Voids::Machined), |material| {
            along(&material, entry, inward, radius, recess, limit)
        })
    }

    /// The material a blind hole `depth` deep is drilled in, up to `limit`, and
    /// whether the hole runs into a recess of the part. One that drills material
    /// and then runs into a pocket or cut-out of the same part ends there,
    /// inside the part: only leaving its outer surface breaks through, so that
    /// is what it is measured to (owner 2026-11-23, a fitting's pin hole into
    /// the pocket of its support unit). What took off all the part beyond it is
    /// no recess. `None` as for [`Part::material_along`].
    pub(crate) fn behind_blind(
        &self,
        entry: [f64; 3],
        inward: [f64; 3],
        radius: f64,
        depth: f64,
        limit: f64,
    ) -> Option<(f64, bool)> {
        // A recess as deep as the hole still has material past the hole's end.
        let recess = depth + 2.0 * CONTACT_FIT_MM;
        let material = self.material_along(entry, inward, radius, recess, limit)?;
        if material <= CONTACT_FIT_MM || depth < material - CONTACT_FIT_MM {
            return Some((material, false));
        }
        let shape = known(&self.known_test(Voids::Shape), |shape| {
            along(&shape, entry, inward, radius, 0.0, limit)
        })?;
        if shape <= material + CONTACT_FIT_MM {
            return Some((shape, false));
        }
        // Where the recess took the end of the part, the hole leaves it past
        // what is left.
        let world = frame::apply(&self.rotation, inward);
        let start = dot(self.to_world(entry), world);
        let (least, most) = extent::finished_reach(self, world);
        if depth >= most - start - CONTACT_FIT_MM {
            Some(((most - start).max(material), false))
        } else if depth > least - start {
            None
        } else {
            Some((shape, true))
        }
    }

    /// Distance from `entry` along unit `inward` to where a drill of `radius`
    /// leaves the last of the part's material, looked for from `limit` back to
    /// `from`, which is the answer when there is none past it. `None` as for
    /// [`Part::material_along`].
    pub(crate) fn last_material(
        &self,
        entry: [f64; 3],
        inward: [f64; 3],
        radius: f64,
        from: f64,
        limit: f64,
    ) -> Option<f64> {
        if let Some(material) = self.material_test(true) {
            return Some(last(&material, entry, inward, radius, from, limit));
        }
        known(&self.known_test(Voids::Machined), |material| {
            last(&material, entry, inward, radius, from, limit)
        })
    }

    /// Whether a point in the part's frame is in its material, built once for
    /// all the lines of a drill. Holes and edge finishes are left out of it,
    /// so a part with thousands of holes is not walked through them for
    /// every point (review PRG-7). Without `voids`, cuts and pockets are
    /// left out too.
    pub(crate) fn material_test(&self, voids: bool) -> Option<impl Fn([f64; 3]) -> bool + '_> {
        let ProgramPartBody::Extrusion {
            segments,
            distance_mm,
            ..
        } = &self.body
        else {
            return None;
        };
        let body_z = [distance_mm.min(0.0), distance_mm.max(0.0)];
        // Each cut's outline and the top it is cut down from: the body's
        // top where the mirrors before it left it.
        let mut z = body_z;
        let mut steps: Vec<(&ProgramOperation, Option<(Rings, f64)>)> = Vec::new();
        for operation in &self.operations {
            match operation {
                ProgramOperation::Shell(_)
                | ProgramOperation::Boolean(_)
                | ProgramOperation::FaceOffset(_) => return None,
                ProgramOperation::Mirror(mirror) => {
                    if mirror.axis == 2 {
                        z = [2.0 * mirror.center_mm - z[1], 2.0 * mirror.center_mm - z[0]];
                    }
                    steps.push((operation, None));
                }
                ProgramOperation::Cut(cut) => {
                    steps.push((
                        operation,
                        Some((vec![profile_outline(&cut.segments)], z[1])),
                    ));
                }
                ProgramOperation::Pocket(_) => steps.push((operation, None)),
                _ => {}
            }
        }
        let outline = vec![profile_outline(segments)];
        // Walked back through the operations, each mirror reflecting the
        // point into the frame before it.
        Some(move |mut point: [f64; 3]| {
            for (operation, cut) in steps.iter().rev() {
                let removed = match (operation, cut) {
                    (ProgramOperation::Mirror(mirror), _) => {
                        point[mirror.axis] = 2.0 * mirror.center_mm - point[mirror.axis];
                        false
                    }
                    (ProgramOperation::Cut(cut), Some((rings, top))) => {
                        in_cut(cut, rings, *top, point)
                    }
                    (ProgramOperation::Pocket(pocket), _) => in_pocket(pocket, point),
                    _ => false,
                };
                if voids && removed {
                    return false;
                }
            }
            (body_z[0]..=body_z[1]).contains(&point[2])
                && polygon::contains(&outline, [point[0], point[1]])
        })
    }

    /// Whether a point in the finished part's frame is in its solid, whichever
    /// operations made it: its body, holes, pockets, cuts, booleans and the
    /// [`Part::hollow`] of a shell; rounded and chamfered edges are left out.
    /// `None` as for [`Part::known_test`].
    pub(crate) fn solid_test(&self) -> KnownTest<'_> {
        self.known_test(Voids::All)
    }

    /// As [`Part::solid_test`] less what `voids` leaves out, but `None` for a
    /// point where the solid is not followed: in the box of a body that is
    /// neither an extrusion nor fully revolved, of a shell (but for its hollow
    /// among all voids), or of a part with a face pushed that its bounds do not
    /// follow or that something was taken off before; and in a tool that has
    /// such a body.
    fn known_test(&self, voids: Voids) -> KnownTest<'_> {
        let followed = self.followed(voids);
        let (body, mut z): (KnownTest<'_>, _) = match &self.body {
            ProgramPartBody::Extrusion {
                segments,
                distance_mm,
                caps,
            } if followed => {
                let (profile, span, _) = self.pulled_profile(segments, *distance_mm, caps);
                let outline = vec![profile_outline(&profile)];
                let z = [span[0].min(span[1]), span[0].max(span[1])];
                let body = move |at: [f64; 3]| {
                    Some(
                        (z[0]..=z[1]).contains(&at[2])
                            && polygon::contains(&outline, [at[0], at[1]]),
                    )
                };
                (Box::new(body), z)
            }
            ProgramPartBody::Revolve {
                segments,
                axis_start_mm: origin,
                axis_end_mm: end,
                angle_degrees,
            } if followed && *angle_degrees >= 360.0 => {
                let outline = vec![profile_outline(segments)];
                let origin = [origin[0], origin[1], 0.0];
                let delta = sub([end[0], end[1], 0.0], origin);
                let along = scale(delta, 1.0 / length(delta));
                let body = move |at: [f64; 3]| {
                    let from = sub(at, origin);
                    let axial = dot(from, along);
                    let radius = length(sub(from, scale(along, axial)));
                    let foot = add(origin, scale(along, axial));
                    Some([radius, -radius].into_iter().any(|radius| {
                        let turned = [foot[0] - radius * along[1], foot[1] + radius * along[0]];
                        polygon::contains(&outline, turned)
                    }))
                };
                (Box::new(body), [0.0; 2])
            }
            _ => {
                let (min, max) = self.body_bounds();
                let body = move |at: [f64; 3]| {
                    let inside = (0..3).all(|i| (min[i]..=max[i]).contains(&at[i]));
                    if inside { None } else { Some(false) }
                };
                (Box::new(body), [min[2], max[2]])
            }
        };
        let ends = if voids == Voids::Shape {
            extent::ended_by(self)
        } else {
            BTreeSet::new()
        };
        // What each operation makes of a point in the frame it was written in.
        type Step<'a> = Box<dyn Fn(&mut [f64; 3]) -> Made + 'a>;
        let mut steps: Vec<Step<'_>> = Vec::new();
        for (index, operation) in self.operations.iter().enumerate() {
            let recess = voids == Voids::Shape && !ends.contains(&index);
            match operation {
                ProgramOperation::Mirror(mirror) => {
                    if mirror.axis == 2 {
                        z = [2.0 * mirror.center_mm - z[1], 2.0 * mirror.center_mm - z[0]];
                    }
                    steps.push(Box::new(|at| {
                        at[mirror.axis] = 2.0 * mirror.center_mm - at[mirror.axis];
                        Made::Left
                    }));
                }
                ProgramOperation::Cut(cut) if !recess => {
                    let (rings, top) = (vec![profile_outline(&cut.segments)], z[1]);
                    steps.push(Box::new(move |at| {
                        Made::out_if(Some(in_cut(cut, &rings, top, *at)))
                    }));
                }
                ProgramOperation::Pocket(pocket) if !recess => {
                    steps.push(Box::new(|at| Made::out_if(Some(in_pocket(pocket, *at)))));
                }
                ProgramOperation::Hole(hole) if voids == Voids::All => {
                    steps.push(Box::new(|at| Made::out_if(Some(in_hole(hole, *at)))));
                }
                ProgramOperation::Boolean(boolean)
                    if !(recess && boolean.kind == ProgramBooleanKind::Subtract) =>
                {
                    // A recess in what is joined or kept is one of the part.
                    let filled = voids == Voids::Shape && !ends.contains(&index);
                    let voids = if filled { Voids::Shape } else { Voids::All };
                    let tool = boolean.tool.known_test(voids);
                    steps.push(Box::new(move |at| {
                        let inside = tool(boolean.tool.to_local(self.to_world(*at)));
                        match boolean.kind {
                            ProgramBooleanKind::Subtract => Made::out_if(inside),
                            ProgramBooleanKind::Intersect => Made::out_if(inside.map(|i| !i)),
                            ProgramBooleanKind::Union => match inside {
                                Some(true) => Made::In,
                                Some(false) => Made::Left,
                                None => Made::PerhapsIn,
                            },
                        }
                    }));
                }
                ProgramOperation::Shell(shell) if followed && voids == Voids::All => {
                    if let Some(hollow) = self.hollow(index, shell) {
                        steps.push(Box::new(move |at| Made::out_if(Some(hollow(*at)))));
                    }
                }
                _ => {}
            }
        }
        Box::new(move |mut at| {
            let (mut added, mut removed) = (false, false);
            let mut before = None;
            for step in steps.iter().rev() {
                match step(&mut at) {
                    Made::In => before = Some(Some(true)),
                    Made::Out => before = Some(Some(false)),
                    Made::PerhapsIn => added = true,
                    Made::PerhapsOut => removed = true,
                    Made::Left => {}
                }
                if before.is_some() {
                    break;
                }
            }
            before
                .unwrap_or_else(|| body(at))
                .filter(|inside| !(if *inside { removed } else { added }))
        })
    }

    /// Whether the body is as its profile and the faces pushed say: not hollow,
    /// unless its [`Part::hollow`] is among the `voids`, and no face pushed
    /// that is not followed or was no longer whole.
    fn followed(&self, voids: Voids) -> bool {
        let mut whole = true;
        (self.operations.iter().enumerate()).all(|(index, operation)| match operation {
            ProgramOperation::Shell(shell) => {
                whole = false;
                voids == Voids::All && self.hollow(index, shell).is_some()
            }
            ProgramOperation::FaceOffset(offset) => whole && extent::follows(self, &offset.face),
            ProgramOperation::Mirror(_) | ProgramOperation::Hole(_) => true,
            _ => {
                whole = false;
                true
            }
        })
    }

    /// Whether a point of the body is in the hollow `shell`, operation `index`,
    /// leaves in it: no nearer than its thickness to any face left closed.
    /// `None` unless the body is an extrusion that at most lost its edges
    /// before, open at faces of its own.
    fn hollow(
        &self,
        index: usize,
        shell: &ProgramShell,
    ) -> Option<impl Fn([f64; 3]) -> bool + use<>> {
        let ProgramPartBody::Extrusion {
            segments,
            distance_mm,
            caps,
        } = &self.body
        else {
            return None;
        };
        let whole = (self.operations[..index].iter())
            .all(|operation| matches!(operation, ProgramOperation::Finish(_)));
        let own = |face: &String| {
            caps.contains(face) || segments.iter().any(|segment| segment.name == *face)
        };
        if !whole || !shell.open.iter().all(own) {
            return None;
        }
        let closed = |face: &String| !shell.open.contains(face);
        let sides: Vec<Vec<[f64; 2]>> = (segments.iter())
            .filter(|segment| closed(&segment.name))
            .map(|segment| {
                let mut side = profile_outline(std::slice::from_ref(segment));
                side.push(segment.end_mm);
                side
            })
            .collect();
        let ends: Vec<f64> = (caps.iter().zip([0.0, *distance_mm]))
            .filter(|(cap, _)| closed(cap))
            .map(|(_, z)| z)
            .collect();
        let thickness = shell.thickness_mm;
        Some(move |at: [f64; 3]| {
            ends.iter().all(|z| (at[2] - z).abs() >= thickness)
                && (sides.iter().flat_map(|side| side.windows(2))).all(|edge| {
                    point_segment_distance2([at[0], at[1]], edge[0], edge[1]) >= thickness
                })
        })
    }
}

/// Whether a point is in a solid; `None` where that is not known.
pub(crate) type KnownTest<'a> = Box<dyn Fn([f64; 3]) -> Option<bool> + 'a>;

/// What of a part counts as not there.
#[derive(Clone, Copy, PartialEq)]
enum Voids {
    All,
    /// All but the part's own holes.
    Machined,
    /// Only what takes off all of the part beyond it, no recess in it.
    Shape,
}

/// What an operation makes of a point: in the solid, out of it, maybe either,
/// or as the operations before it left it.
enum Made {
    In,
    Out,
    PerhapsIn,
    PerhapsOut,
    Left,
}

impl Made {
    fn out_if(removed: Option<bool>) -> Self {
        match removed {
            Some(true) => Self::Out,
            Some(false) => Self::Left,
            None => Self::PerhapsOut,
        }
    }
}

/// What `measure` reads off `test`; `None` when it asked for a point where
/// that is not known.
fn known(
    test: &KnownTest<'_>,
    measure: impl FnOnce(&dyn Fn([f64; 3]) -> bool) -> f64,
) -> Option<f64> {
    let unsure = Cell::new(false);
    let measured = measure(&|at| {
        test(at).unwrap_or_else(|| {
            unsure.set(true);
            true
        })
    });
    (!unsure.get()).then_some(measured)
}

/// Where the lines of a drill of `radius` start: its axis and its rim.
fn starts(entry: [f64; 3], inward: [f64; 3], radius: f64) -> impl Iterator<Item = [f64; 3]> {
    let rim = radius - CONTACT_FIT_MM;
    // Two unit vectors across `inward`, from the world axis least along it.
    let axis = if inward[0].abs() < 0.9 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let u = cross(inward, axis);
    let u = scale(u, 1.0 / length(u));
    let v = cross(inward, u);
    let lines = if rim > 0.0 { RIM_LINES } else { 0 };
    std::iter::once(entry).chain((0..lines).map(move |i| {
        let angle = std::f64::consts::TAU * f64::from(i) / f64::from(RIM_LINES);
        let across = add(scale(u, rim * angle.cos()), scale(v, rim * angle.sin()));
        add(entry, across)
    }))
}

fn along(
    material: &impl Fn([f64; 3]) -> bool,
    entry: [f64; 3],
    inward: [f64; 3],
    radius: f64,
    recess: f64,
    limit: f64,
) -> f64 {
    starts(entry, inward, radius).fold(limit, |least, start| {
        leaves(material, start, inward, recess, least)
    })
}

fn last(
    material: &impl Fn([f64; 3]) -> bool,
    entry: [f64; 3],
    inward: [f64; 3],
    radius: f64,
    from: f64,
    limit: f64,
) -> f64 {
    starts(entry, inward, radius).fold(from, |most, start| {
        let material = |t: f64| material(add(start, scale(inward, t)));
        let first = most + CONTACT_FIT_MM;
        let mut past = limit;
        while past > first {
            let next = (past - STEP_MM).max(first);
            if material(next) {
                return bisect(&material, next, past);
            }
            past = next;
        }
        most
    })
}

/// Where `material` ends between a place in it and one past it, to a millionth
/// of a mm, so that an 18 mm thick part turned in space is 18 mm, not
/// 17.99999999999.
pub(crate) fn bisect(material: &impl Fn(f64) -> bool, mut inside: f64, mut past: f64) -> f64 {
    for _ in 0..30 {
        let half = (inside + past) / 2.0;
        if material(half) {
            inside = half;
        } else {
            past = half;
        }
    }
    (past * 1.0e6).round() / 1.0e6
}

/// Whether `cut`, of outline `rings` and down from `top`, removes `point`.
fn in_cut(cut: &ProgramCut, rings: &Rings, top: f64, point: [f64; 3]) -> bool {
    cut.depth_mm.is_none_or(|depth| point[2] >= top - depth)
        && polygon::contains(rings, [point[0], point[1]])
}

fn in_pocket(pocket: &Pocket, point: [f64; 3]) -> bool {
    let offset = sub(point, pocket.corner_mm);
    let [du, dv] = pocket.extent_mm();
    [
        (pocket.u, du),
        (pocket.v, dv),
        (pocket.inward, pocket.depth_mm),
    ]
    .iter()
    .all(|&(axis, length)| (0.0..=length).contains(&dot(offset, axis)))
}

fn in_hole(hole: &Hole, point: [f64; 3]) -> bool {
    let from = sub(point, hole.entry_mm);
    let inward = scale(hole.inward, 1.0 / length(hole.inward));
    let depth = dot(from, inward);
    depth >= 0.0
        && (hole.through || depth <= hole.depth_mm)
        && length(sub(from, scale(inward, depth))) <= hole.diameter_mm / 2.0
}

/// Distance from `entry` along unit `inward` to where the line first leaves
/// `material`, looked for up to `limit`. A line that starts in a recess of
/// the entry face, as the rim of a hole reaching a groove in the face it is
/// drilled from, is followed from the recess's floor: the drill meets
/// material there, not 0 mm in (review 2026-10-24 PG-23). A recess deeper
/// than `recess`, or an opening, leaves the line 0 mm of material
/// (review 2026-10-26 PG-43).
pub(crate) fn leaves(
    material: &impl Fn([f64; 3]) -> bool,
    entry: [f64; 3],
    inward: [f64; 3],
    recess: f64,
    limit: f64,
) -> f64 {
    let material = |t: f64| material(add(entry, scale(inward, t)));
    let mut inside = 0.0;
    // Just past the face, so that a skin thinner than a step still counts.
    if !material(CONTACT_FIT_MM) {
        let deepest = recess.min(limit);
        loop {
            if inside >= deepest {
                return 0.0;
            }
            inside = (inside + STEP_MM).min(deepest);
            if material(inside) {
                break;
            }
        }
    }
    loop {
        let next = inside + STEP_MM;
        if next > limit {
            return (limit * 1.0e6).round() / 1.0e6;
        }
        if !material(next) {
            return bisect(&material, inside, next);
        }
        inside = next;
    }
}
