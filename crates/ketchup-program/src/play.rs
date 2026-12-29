//! How much room a part has in the recess of another: how far it can go each
//! way along its own axes before it meets a wall (capability review 1942). The
//! contact area and the least gap of a part resting on the floor of its pocket
//! stay the same however wide the pocket is made. The walls are looked for in
//! the solids, whichever operation made them, on lines from the middle and near
//! the ends of what the part shares with the box of the other, and beside every
//! corner in it ([`marks`]).

mod marks;

use crate::faces::FaceKind;
use crate::frame::{self, Obb};
use crate::material::{KnownTest, bisect};
use crate::model::Part;
use crate::relations::GAP_LIMIT_MM;
use crate::workshop::{Effect, Prism, drawn, effects};
use ketchup_geometry::linalg::{add, dot, scale, sub};
use ketchup_model::tolerance::CONTACT_FIT_MM;
use marks::{Marks, Stations};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::cell::{Cell, OnceCell};

/// How finely a line is walked where a face is round or sloped along it; a wall
/// thinner than this can be missed there.
// not a tolerance: the probe step along the line, refined by bisection.
const STEP_MM: f64 = 0.2;

/// Operations looked at for one report, about a second of work: a part with a
/// thousand holes and another part in each would take minutes. What is left then
/// is said to be unmeasured.
const MOST_WORK: usize = 50_000_000;

/// The room of a part in the recess of another along one of its axes.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Play {
    /// World unit vector.
    pub axis: [f64; 3],
    /// How far the part can go against `axis` and along it; `None` where no
    /// wall was found within [`GAP_LIMIT_MM`].
    pub sides_mm: [Option<f64>; 2],
}

/// What was found of one part in the other.
#[derive(Default)]
pub(crate) struct Room {
    /// One for each axis with a wall on at least one side.
    pub(crate) play: Vec<Play>,
    /// Whether a line met what is not followed, or a wall may lie further off or
    /// nearer between two lines.
    pub(crate) unmeasured: bool,
}

impl Room {
    fn walls(&self) -> usize {
        (self.play.iter())
            .flat_map(|play| play.sides_mm)
            .flatten()
            .count()
    }
}

/// The parts with the finishes of their inner corners in their outlines, which
/// [`Solids`] asks (capability review 1948: a recess with its corners rounded to
/// the cutter is narrower at the corners of what is in it).
pub(crate) fn finished(parts: &[Part]) -> Vec<Cow<'_, Part>> {
    parts.iter().map(|part| drawn(part).part).collect()
}

/// What a finished edge took off that the solids still have.
enum Strip {
    /// In the frame of the part.
    Prism(Prism),
    /// All less than `depth` under each of the planes, given by a point of the
    /// world and the way out.
    Under {
        planes: Vec<[[f64; 3]; 2]>,
        depth: f64,
    },
}

fn strips(part: &Part) -> Vec<Strip> {
    let under = |size: f64, faces: &[&str]| {
        let planes: Vec<_> = (faces.iter())
            .filter_map(|face| part.face_frame(face).ok())
            .filter(|face| face.kind == FaceKind::Planar)
            .map(|face| part.world_face(&face))
            .map(|face| [face.origin_mm, face.normal])
            .collect();
        // A rounding meets each side r(1 + cos) under the other one, of the
        // angle between them.
        let depth = match planes[..] {
            [[_, a], [_, b]] => size * (1.0 - dot(a, b)).max(1.0),
            _ if faces.len() == 1 => size,
            _ => 2.0 * size,
        };
        Strip::Under { planes, depth }
    };
    let mut strips = Vec::new();
    for (finish, _, effect) in effects(part) {
        match effect {
            Effect::Takes {
                prisms: Some(prisms),
                ..
            } => strips.extend(prisms.into_iter().map(Strip::Prism)),
            Effect::Takes { faces, .. } => strips.push(under(finish.radius_mm, &faces)),
            _ => {}
        }
    }
    strips
}

/// The solids of a model, each built once for all the parts it is asked with.
pub(crate) struct Solids<'a> {
    parts: &'a [Cow<'a, Part>],
    tests: Vec<OnceCell<KnownTest<'a>>>,
    marks: Vec<OnceCell<Marks>>,
    strips: Vec<OnceCell<Vec<Strip>>>,
    work: Cell<usize>,
}

impl<'a> Solids<'a> {
    /// The solids of [`finished`] parts.
    pub(crate) fn new(parts: &'a [Cow<'a, Part>]) -> Self {
        Self {
            parts,
            tests: parts.iter().map(|_| OnceCell::new()).collect(),
            marks: parts.iter().map(|_| OnceCell::new()).collect(),
            strips: parts.iter().map(|_| OnceCell::new()).collect(),
            work: Cell::new(MOST_WORK),
        }
    }

    /// Whether a world point is in the part; `None` where that is not known.
    fn holds(&self, part: usize, at: [f64; 3]) -> Option<bool> {
        let solid = &self.parts[part];
        let left = self.work.get().checked_sub(1 + solid.operations.len())?;
        self.work.set(left);
        self.tests[part].get_or_init(|| solid.solid_test())(solid.to_local(at))
    }

    fn marks(&self, part: usize) -> &Marks {
        self.marks[part].get_or_init(|| Marks::new(&self.parts[part]))
    }

    /// Whether a finished edge of the part took off what is at a world point.
    fn eased(&self, part: usize, at: [f64; 3]) -> bool {
        let strips = self.strips[part].get_or_init(|| strips(&self.parts[part]));
        strips.iter().any(|strip| match strip {
            Strip::Prism(prism) => prism.covers(self.parts[part].to_local(at)),
            Strip::Under { planes, depth } => {
                (planes.iter()).all(|[from, out]| dot(sub(*from, at), *out) < *depth)
            }
        })
    }

    /// The room one of the two parts has in the other: of the one that finds
    /// more walls around it.
    pub(crate) fn room(&self, a: usize, b: usize) -> Room {
        if ![a, b].iter().all(|part| self.parts[*part].is_solid()) {
            return Room {
                unmeasured: true,
                ..Room::default()
            };
        }
        let (in_a, in_b) = (self.room_in(a, b), self.room_in(b, a));
        let mut room = if in_b.walls() > in_a.walls() {
            in_b
        } else {
            in_a
        };
        room.unmeasured |= room.play.is_empty();
        room
    }

    fn room_in(&self, host: usize, guest: usize) -> Room {
        let host_box = self.parts[host].obb();
        let part = &self.parts[guest];
        let pieces: Vec<(Obb, [[f64; 2]; 3])> = (part.piece_bounds())
            .map(|(min, max)| Obb::new(part.at_mm, &part.rotation, min, max))
            .filter(|piece| piece.separation(&host_box) < -CONTACT_FIT_MM)
            .map(|piece| (piece, shared_spans(&host_box, &piece)))
            .collect();
        let round = |mm: f64| (mm * 1000.0).round() / 1000.0 + 0.0;
        let mut room = Room::default();
        for across in 0..3 {
            let mut sides_mm = [None, None];
            // The nearest where a finished edge left less than the solids have.
            let mut eased_mm = [f64::INFINITY; 2];
            let mut whole = [true; 2];
            for (piece, spans) in &pieces {
                let (around, inside) = (self.marks(host), self.marks(guest));
                let stations = marks::stations(around, inside, &piece.axes, spans, across);
                for (side, out) in [-1.0, 1.0].into_iter().enumerate() {
                    let end = dot(piece.centre, piece.axes[across]) + out * piece.half[across];
                    let own_end = (spans[across][side] - end).abs() <= CONTACT_FIT_MM;
                    whole[side] &= stations.whole || !own_end;
                    for start in starts(piece, spans[across][side], across, &stations) {
                        // No wall is nearer than one it touches.
                        if sides_mm[side].is_some_and(|mm| round(mm) == 0.0) {
                            break;
                        }
                        let line = Line {
                            start,
                            out: scale(piece.axes[across], out),
                            levels: (stations.levels.each_ref()).map(|levels| {
                                levels.as_deref().map(|at| (at, spans[across][side], out))
                            }),
                            width: spans[across][1] - spans[across][0],
                            own_end,
                        };
                        match self.wall(host, &host_box, guest, &line, sides_mm[side]) {
                            Met::Wall(mm) => sides_mm[side] = Some(mm),
                            Met::Eased(mm) => eased_mm[side] = eased_mm[side].min(mm),
                            Met::Nothing => {}
                            Met::Unknown => room.unmeasured = true,
                        }
                    }
                }
            }
            let mut sides_mm = sides_mm.map(|side| side.map(round));
            for (side, eased) in sides_mm.iter_mut().zip(eased_mm.map(round)) {
                if eased < side.unwrap_or(f64::INFINITY) {
                    *side = Some(eased);
                    room.unmeasured = true;
                }
            }
            // No wall between the lines is nearer than one it touches.
            room.unmeasured |=
                (sides_mm.iter().zip(whole)).any(|(side, whole)| !whole && *side != Some(0.0));
            if let (Some((piece, _)), true) = (pieces.first(), sides_mm != [None, None]) {
                room.play.push(upright(piece.axes[across], sides_mm));
            }
        }
        room
    }

    /// The wall of `host` nearer to the surface of `guest` than `nearest` on
    /// one line.
    fn wall(
        &self,
        host: usize,
        host_box: &Obb,
        guest: usize,
        line: &Line,
        nearest: Option<f64>,
    ) -> Met {
        let at = |mm: f64| add(line.start, scale(line.out, mm));
        if !line.own_end {
            // The part goes on out of the box of the other, past all its walls.
            return if host_box.contains(at(2.0 * CONTACT_FIT_MM), 0.0) {
                Met::Unknown
            } else {
                Met::Nothing
            };
        }
        // In to the part's own surface: a round one has it at its box only in
        // the middle.
        let step = STEP_MM.max(line.width / 64.0);
        let own = |mm: f64| self.holds(guest, at(-mm));
        let own_surface = match line.levels[1] {
            Some((levels, end, out)) => between(
                own,
                levels.iter().map(|level| (end - level) * out),
                line.width,
            ),
            None => first(own, step, line.width),
        };
        let surface = match own_surface {
            Met::Wall(mm) => -mm,
            other => return other,
        };
        let edge = (host_box.planes().iter())
            .filter_map(|(normal, offset)| {
                let along = dot(*normal, line.out);
                (along > ketchup_model::tolerance::ROUNDING)
                    .then(|| (offset - dot(*normal, at(surface))) / along)
            })
            .fold(f64::INFINITY, f64::min);
        let most = nearest.unwrap_or(GAP_LIMIT_MM).min(edge);
        if most <= CONTACT_FIT_MM / 10.0 {
            // It ends where the box of the other does: no wall is out there.
            return Met::Nothing;
        }
        let wall = |mm: f64| self.holds(host, at(surface + mm));
        let met = match line.levels[0] {
            Some((levels, end, out)) => {
                let walls = levels.iter().map(|level| (level - end) * out - surface);
                between(wall, walls, most)
            }
            None => first(wall, STEP_MM, most),
        };
        match met {
            // A wall further off is not told from none.
            Met::Nothing if nearest.is_none() && edge > GAP_LIMIT_MM => Met::Unknown,
            // Just under both surfaces, as what was taken off ends in them.
            Met::Wall(mm)
                if self.eased(guest, at(surface - CONTACT_FIT_MM))
                    || self.eased(host, at(surface + mm + CONTACT_FIT_MM)) =>
            {
                Met::Eased(mm)
            }
            met => met,
        }
    }
}

/// A line out of a part from the end of what it shares with the other's box.
struct Line<'a> {
    start: [f64; 3],
    out: [f64; 3],
    /// How far the shared region reaches back along it.
    width: f64,
    /// Whether the part itself ends there, not the box of the other.
    own_end: bool,
    /// Where the faces of the other and of the part lie, with where this line
    /// starts and which way it goes along the same axis, if they are all flat.
    levels: [Option<(&'a [f64], f64, f64)>; 2],
}

enum Met {
    Wall(f64),
    /// A wall, or a surface to it, that a finished edge took off.
    Eased(f64),
    Nothing,
    Unknown,
}

/// The first place up to `most` that `solid` holds.
fn first(solid: impl Fn(f64) -> Option<bool>, step: f64, most: f64) -> Met {
    let (mut before, mut mm) = (0.0, 0.0);
    loop {
        match solid(mm) {
            None => return Met::Unknown,
            Some(true) if mm > 0.0 => {
                return Met::Wall(bisect(&|mm| solid(mm) != Some(true), before, mm));
            }
            Some(true) => return Met::Wall(0.0),
            Some(false) if mm >= most => return Met::Nothing,
            Some(false) => {}
        }
        before = mm;
        mm = (mm + step).min(most);
    }
}

/// The first place up to `most` that `solid` holds, which changes only at
/// `levels`: one look between each two of them tells.
fn between(
    solid: impl Fn(f64) -> Option<bool>,
    levels: impl Iterator<Item = f64>,
    most: f64,
) -> Met {
    let mut levels: Vec<f64> = levels.filter(|mm| (0.0..most).contains(mm)).collect();
    levels.push(most);
    levels.sort_by(f64::total_cmp);
    let mut from = 0.0;
    for to in levels {
        // No solid is as thin as this; two faces that meet are one level.
        if to - from <= ketchup_model::tolerance::ROUNDING {
            continue;
        }
        match solid((from + to) / 2.0) {
            None => return Met::Unknown,
            Some(true) => return Met::Wall(from),
            Some(false) => from = to,
        }
    }
    Met::Nothing
}

/// What `piece` shares with `host`, along each axis of the piece.
fn shared_spans(host: &Obb, piece: &Obb) -> [[f64; 2]; 3] {
    let shared = frame::intersection_vertices(&[*host, *piece], CONTACT_FIT_MM);
    piece.axes.map(|axis| {
        (shared.iter().map(|at| dot(*at, axis)))
            .fold([f64::INFINITY, f64::NEG_INFINITY], |[low, high], at| {
                [low.min(at), high.max(at)]
            })
    })
}

/// Where the lines to the side of `piece` at `end` along `across` start.
fn starts(
    piece: &Obb,
    end: f64,
    across: usize,
    stations: &Stations,
) -> impl Iterator<Item = [f64; 3]> {
    let axes = piece.axes;
    let start = scale(axes[across], end);
    let [on_j, on_k] = &stations.at;
    on_j.iter().flat_map(move |j| {
        let start = add(start, scale(axes[(across + 1) % 3], *j));
        (on_k.iter()).map(move |k| add(start, scale(axes[(across + 2) % 3], *k)))
    })
}

/// The play along `axis` or its opposite, whichever points along the world
/// axis it is nearest to: a part turned end for end sits as it did.
fn upright(axis: [f64; 3], [against, along]: [Option<f64>; 2]) -> Play {
    let round = |axis: [f64; 3]| axis.map(|v| (v * 1000.0).round() / 1000.0 + 0.0);
    let largest = (axis.into_iter()).fold(0.0, |most: f64, v| {
        if v.abs() > most.abs() + CONTACT_FIT_MM {
            v
        } else {
            most
        }
    });
    if largest < 0.0 {
        Play {
            axis: round(axis.map(|v| -v)),
            sides_mm: [along, against],
        }
    } else {
        Play {
            axis: round(axis),
            sides_mm: [against, along],
        }
    }
}

#[cfg(test)]
mod tests;
