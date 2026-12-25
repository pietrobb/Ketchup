//! A trim is the open interval between the two crossings around the pick.
//! Each piece spans one parameter unit, including a clockwise or counterclockwise arc.
use super::drawn::{AddedObject, DrawnShape, stretch, then};
use super::edits::{
    IDENTITY, UnderlayEdits, UnderlayObjectError as Error, current_read, top_level, with_edits,
};
use super::follow_dimensions::{Moved, follow_dimensions};
use super::line_edit::{joined, uncutting};
use super::object_query::ObjectIndex;
use super::{Underlay, UnderlayId, UnderlayLines};
use crate::document::{CommandBatch, Snapshot};
use ketchup_geometry::linalg::{cross2 as cross, dot2, sub2 as sub};
use std::collections::BTreeSet;
use std::f64::consts::TAU;

type Point = [f64; 2];
use crate::tolerance::ACCUMULATED_ROUNDING as EPS;
fn at(p: Point, d: Point, t: f64) -> Point {
    [p[0] + t * d[0], p[1] + t * d[1]]
}
fn norm(p: Point) -> f64 {
    p[0].hypot(p[1])
}
fn angle(p: Point) -> f64 {
    p[1].atan2(p[0])
}

#[derive(Clone, Copy)]
pub(super) struct Arc {
    pub(super) c: Point,
    pub(super) r: f64,
    pub(super) start: f64,
    pub(super) span: f64,
}
impl Arc {
    // Imported circular entities are stored as sampled runs, not as centres.
    // Reject a non-circular run rather than turning a projected ellipse into a circle.
    pub(super) fn fit(points: &[Point], circle: bool) -> Option<Self> {
        if points.len() < 3 {
            return None;
        }
        let a = points[0];
        let u = sub(
            points[if circle {
                points.len() / 3
            } else {
                points.len() / 2
            }],
            a,
        );
        let v = sub(
            if circle {
                points[points.len() * 2 / 3]
            } else {
                *points.last()?
            },
            a,
        );
        let det = 2. * cross(u, v);
        if det.abs() <= EPS * norm(u) * norm(v) {
            return None;
        }
        let c = at(
            a,
            [
                (dot2(u, u) * v[1] - dot2(v, v) * u[1]) / det,
                (dot2(v, v) * u[0] - dot2(u, u) * v[0]) / det,
            ],
            1.,
        );
        let r = norm(sub(a, c));
        if r <= EPS
            || points
                .iter()
                .any(|&p| (norm(sub(p, c)) - r).abs() > EPS * r.max(1.))
        {
            return None;
        }
        let (mut start, mut end) = (angle(sub(a, c)), angle(sub(*points.last()?, c)));
        if cross(u, v) < 0. {
            std::mem::swap(&mut start, &mut end);
        }
        Some(Self {
            c,
            r,
            start,
            span: if circle {
                TAU
            } else {
                (end - start).rem_euclid(TAU)
            },
        })
    }
    /// Where it begins and ends; nowhere for a whole circle.
    pub(super) fn ends(self) -> Vec<Point> {
        if self.is_whole() {
            return Vec::new();
        }
        vec![self.point(0.), self.point(1.)]
    }

    fn is_whole(self) -> bool {
        self.span.abs() >= TAU - EPS
    }

    /// Whether `p`, a point of its circle, lies between its ends.
    pub(super) fn reaches(self, p: Point) -> bool {
        self.is_whole() || self.param(p) <= 1.
    }

    /// Whether `p` lies on it, not at an end of it.
    pub(super) fn passes(self, p: Point) -> bool {
        (norm(sub(p, self.c)) - self.r).abs() <= EPS * self.r.max(1.)
            && self.reaches(p)
            && !self.ends().iter().any(|end| super::rehatch::same(*end, p))
    }

    fn param(self, p: Point) -> f64 {
        let t = ((angle(sub(p, self.c)) - self.start) * self.span.signum()).rem_euclid(TAU);
        if t > TAU - EPS {
            0.
        } else {
            t / self.span.abs()
        }
    }
    fn point(self, t: f64) -> Point {
        let (s, c) = (self.start + t * self.span).sin_cos();
        at(self.c, [c, s], self.r)
    }
}

#[derive(Clone, Copy)]
enum Piece {
    Line(Point, Point),
    Round(Arc),
}
impl Piece {
    fn parameter(self, p: Point) -> f64 {
        match self {
            Self::Round(arc) => arc.param(p),
            Self::Line(a, d) => dot2(sub(p, a), d) / dot2(d, d),
        }
    }
    fn point(self, t: f64) -> Point {
        match self {
            Self::Round(arc) => arc.point(t),
            Self::Line(a, d) => at(a, d, t),
        }
    }
    /// Where along this piece `other` crosses or touches it.
    fn intersections(self, other: Self, mut emit: impl FnMut(f64)) {
        self.whole_intersections(other, |t| {
            if (-EPS..=1. + EPS).contains(&t) {
                emit(t.clamp(0., 1.));
            }
        });
    }
    /// The same along the whole line or circle this piece lies on.
    fn whole_intersections(self, other: Self, mut emit: impl FnMut(f64)) {
        let mut accept = |p| {
            if (-EPS..=1. + EPS).contains(&other.parameter(p)) {
                emit(self.parameter(p));
            }
        };
        let (base, dir, half) = match (self, other) {
            (Self::Line(a, d), Self::Line(b, e)) => {
                let det = cross(d, e);
                if det.abs() > EPS * norm(d) * norm(e) {
                    accept(at(a, d, cross(sub(b, a), e) / det));
                }
                return;
            }
            (Self::Line(a, d), Self::Round(arc)) | (Self::Round(arc), Self::Line(a, d)) => {
                let len = norm(d);
                if len <= EPS {
                    return;
                }
                let unit = [d[0] / len, d[1] / len];
                let foot = at(a, unit, dot2(sub(arc.c, a), unit));
                let dist = norm(sub(foot, arc.c));
                (foot, unit, (arc.r - dist) * (arc.r + dist))
            }
            (Self::Round(a), Self::Round(b)) => {
                let d = sub(b.c, a.c);
                let len = norm(d);
                if len <= EPS {
                    return;
                }
                let unit = [d[0] / len, d[1] / len];
                let x = ((a.r - b.r) * (a.r + b.r) + len * len) / (2. * len);
                (at(a.c, unit, x), [-unit[1], unit[0]], (a.r - x) * (a.r + x))
            }
        };
        if half > EPS * EPS {
            for sign in [-1., 1.] {
                accept(at(base, dir, sign * half.sqrt()));
            }
        }
    }
}

struct Curve {
    pieces: Vec<Piece>,
    closed: bool,
}
impl Curve {
    fn from(
        index: &ObjectIndex<'_>,
        lines: &UnderlayLines,
        edits: &UnderlayEdits,
        id: u32,
    ) -> Option<Self> {
        let o = index.object(id)?;
        if o.removed {
            return None;
        }
        let runs = index.own_polylines(id);
        if runs.len() > 1 && o.kind.name() != "LWPOLYLINE" {
            return None;
        }
        // The shared vertices of a dashed one are restored only once, so the source bulge
        // offsets still index the whole path.
        let joined = joined(&runs)?;
        let points = &*joined;
        match o.kind.name() {
            "ARC" | "CIRCLE" => {
                let closed = o.kind.name() == "CIRCLE";
                Some(Self {
                    pieces: vec![Piece::Round(Arc::fit(points, closed)?)],
                    closed,
                })
            }
            "LINE" | "LWPOLYLINE" | "POLYLINE" => {
                if points.len() < 2 {
                    return None;
                }
                let (source, map) = match o.added_by {
                    Some(n) => match edits.added.get(super::objects::index(n))? {
                        AddedObject::Copy { of, map } => (*of, *map),
                        _ => (id, IDENTITY),
                    },
                    None => (id, edits.map_of(id).map_or(IDENTITY, |(m, _)| m)),
                };
                if runs.len() > 1
                    && !lines.read_bulges.contains_key(&source)
                    && !(o.detail == super::ObjectDetail::Corners
                        && runs.iter().all(|r| r.len() == 2))
                {
                    return None;
                }
                let mut pieces = Vec::new();
                let mut at = 0;
                for arc in lines.read_bulges.get(&source).into_iter().flatten() {
                    Self::straight(&mut pieces, points.get(at..=arc.first)?);
                    let c = super::objects::apply(&map, arc.center);
                    let start = sub(points[arc.first], c);
                    let mirrored = map[0][0] * map[1][1] < map[0][1] * map[1][0];
                    let round = Arc {
                        c,
                        r: norm(start),
                        start: angle(start),
                        span: if mirrored { -arc.sweep } else { arc.sweep },
                    };
                    // A clipped or inconsistent run must not be replaced by a different arc.
                    if round.r <= EPS
                        || norm(sub(round.point(1.), *points.get(arc.last)?))
                            > EPS * round.r.max(1.)
                    {
                        return None;
                    }
                    pieces.push(Piece::Round(round));
                    at = arc.last;
                }
                Self::straight(&mut pieces, &points[at..]);
                (!pieces.is_empty()).then_some(Self {
                    pieces,
                    closed: norm(sub(points[0], *points.last()?)) < EPS,
                })
            }
            _ => None,
        }
    }
    /// What cuts of object `id`: its lines and arcs, or the chords it is drawn by where they
    /// are neither, as an ellipse, a spline and a block scaled aslant.
    fn cutting(
        index: &ObjectIndex<'_>,
        lines: &UnderlayLines,
        u: &Underlay,
        id: u32,
    ) -> Vec<Piece> {
        Self::from(index, lines, &u.edits, id).map_or_else(
            || {
                let mut pieces = Vec::new();
                for run in index.own_polylines(id) {
                    Self::straight(&mut pieces, run);
                }
                pieces
            },
            |curve| curve.pieces,
        )
    }
    fn straight(pieces: &mut Vec<Piece>, points: &[Point]) {
        pieces.extend(points.windows(2).filter_map(|pair| {
            let d = sub(pair[1], pair[0]);
            (norm(d) > EPS).then_some(Piece::Line(pair[0], d))
        }));
    }

    fn section(&self, lo: f64, hi: f64) -> impl Iterator<Item = (Piece, f64, f64)> + '_ {
        // A circle crossing its seam is still one arc.
        let single = self.pieces.len() == 1;
        let end = if single {
            1
        } else {
            crate::whole_count(hi.ceil())
        };
        let mut offset = lo.floor();
        (crate::whole_count(offset)..end).map(move |i| {
            let start = (lo - offset).max(0.);
            let stop = if single { hi } else { (hi - offset).min(1.) };
            offset += 1.;
            (self.pieces[i % self.pieces.len()], start, stop)
        })
    }

    fn keep(&self, lo: f64, hi: f64, kept: &mut Vec<DrawnShape>) {
        let mut straight = None;
        for (piece, from, to) in self.section(lo, hi) {
            match piece {
                Piece::Round(a) => {
                    straight = None;
                    let degrees = |t: f64| (a.start + a.span * t).to_degrees().rem_euclid(360.);
                    // DXF ARC always travels counterclockwise.
                    let (start, end) = if a.span < 0. { (to, from) } else { (from, to) };
                    kept.push(DrawnShape::Arc {
                        center_mm: a.c,
                        radius_mm: a.r,
                        start_deg: degrees(start),
                        end_deg: degrees(end),
                    });
                }
                Piece::Line(..) => {
                    let i = *straight.get_or_insert_with(|| {
                        kept.push(DrawnShape::Polyline {
                            points_mm: vec![piece.point(from)],
                            closed: false,
                        });
                        kept.len() - 1
                    });
                    if let DrawnShape::Polyline { points_mm, .. } = &mut kept[i] {
                        points_mm.push(piece.point(to));
                    }
                }
            }
        }
    }
}

/// The arcs and circles object `id` of `lines`, drawn with `edits`, draws itself.
pub(super) fn arcs_of(
    index: &ObjectIndex<'_>,
    lines: &UnderlayLines,
    edits: &UnderlayEdits,
    id: u32,
) -> Vec<Arc> {
    let may = index.object(id).is_some_and(|o| match o.kind.name() {
        "ARC" | "CIRCLE" => true,
        "LWPOLYLINE" | "POLYLINE" => !lines.read_bulges.is_empty(),
        _ => false,
    });
    let curve = may.then(|| Curve::from(index, lines, edits, id)).flatten();
    (curve.into_iter().flat_map(|curve| curve.pieces))
        .filter_map(|piece| match piece {
            Piece::Round(arc) => Some(arc),
            Piece::Line(..) => None,
        })
        .collect()
}

pub struct Trim {
    pub removed: Vec<Point>,
    kept: Vec<DrawnShape>,
}

/// The box object `id` lies in, `[low, high]`. Its arcs are drawn by chords, past which each
/// bulges by half its chord at most.
fn extent(index: &ObjectIndex<'_>, id: u32) -> Option<[Point; 2]> {
    let [low, high] = index.bounds(id)?;
    let size = norm(sub(high, low));
    // A crossing may lie past an end by as much of the length ([`Piece::intersections`]).
    let past = EPS * size.max(1.);
    let bulge = if index.object(id)?.kind.name() == "LINE" {
        past
    } else {
        past + size / 2.
    };
    Some([low.map(|v| v - bulge), high.map(|v| v + bulge)])
}

/// Whether two boxes share a point.
fn meet(a: [Point; 2], b: [Point; 2]) -> bool {
    (0..2).all(|axis| a[0][axis] <= b[1][axis] && b[0][axis] <= a[1][axis])
}

/// What cuts `object` where a line is trimmed or extended to (R1223og-UL-9): each shown
/// object but itself and hatches, fills and dimensions, those a block places too, of
/// `boundaries` when any are chosen, a block by any of its lines.
struct Cutters<'a> {
    snapshot: &'a Snapshot,
    u: &'a Underlay,
    lines: &'a UnderlayLines,
    index: &'a ObjectIndex<'a>,
    object: u32,
    boundaries: &'a BTreeSet<(UnderlayId, u32)>,
}
impl Cutters<'_> {
    /// Hands `visit` the pieces of each whose box is `near`.
    fn each(&self, near: impl Fn([Point; 2]) -> bool, mut visit: impl FnMut(&[Piece])) {
        let uncutting = uncutting(self.lines);
        for (id, o) in (0_u32..).zip(&self.lines.objects().objects) {
            let chosen = || {
                let top = self.index.top_level_of(id);
                self.boundaries.is_empty() || self.boundaries.contains(&(self.u.id, top))
            };
            let hidden = || {
                o.parts.iter().any(|p| {
                    (self.u.layers.get(super::objects::index(p.layer)))
                        .and_then(|l| self.snapshot.tag(l.tag))
                        .is_some_and(|t| !t.visible())
                })
            };
            if id == self.object
                || uncutting[super::objects::index(id)]
                || !extent(self.index, id).is_some_and(&near)
                || !chosen()
                || hidden()
            {
                continue;
            }
            visit(&Curve::cutting(self.index, self.lines, self.u, id));
        }
    }
}

/// Where along the endless line through `a` and `b` (0 at a, 1 at b), the straight line
/// `object`, the shown lines of the drawing cross or touch it.
pub(super) fn line_crossings(
    snapshot: &Snapshot,
    u: &Underlay,
    lines: &UnderlayLines,
    index: &ObjectIndex<'_>,
    object: u32,
    [a, b]: [Point; 2],
) -> Vec<f64> {
    let line = Piece::Line(a, sub(b, a));
    // A box all on one side of the line is not crossed by it.
    let near = |[low, high]: [Point; 2]| {
        let sides = [low, [high[0], low[1]], high, [low[0], high[1]]]
            .map(|corner| cross(sub(b, a), sub(corner, a)));
        sides.iter().any(|side| *side <= 0.) && sides.iter().any(|side| *side >= 0.)
    };
    let mut found = Vec::new();
    let all = BTreeSet::new();
    let cutters = Cutters {
        snapshot,
        u,
        lines,
        index,
        object,
        boundaries: &all,
    };
    cutters.each(near, |pieces| {
        for piece in pieces {
            line.whole_intersections(*piece, |t| found.push(t));
        }
    });
    found
}

/// What a click at `pick` on `object` of `lines`, the lines of `u` as `index` indexes them,
/// trims away: its piece between the lines crossing it on both sides, of `boundaries` or,
/// with none chosen, of all shown.
pub fn trim_span(
    snapshot: &Snapshot,
    u: &Underlay,
    lines: &UnderlayLines,
    index: &ObjectIndex<'_>,
    object: u32,
    pick: Point,
    boundaries: &BTreeSet<(UnderlayId, u32)>,
) -> Result<Trim, Error> {
    let curve = (index.object(object))
        .filter(|own| own.parent.is_none())
        .and_then(|_| Curve::from(index, lines, &u.edits, object))
        .ok_or(Error::NotALine(object))?;
    let extent = extent(index, object).ok_or(Error::NotALine(object))?;
    let end = f64::from(
        u32::try_from(curve.pieces.len())
            .map_err(|_out_of_range: std::num::TryFromIntError| Error::NotALine(object))?,
    );
    let (_, picked) = (0_u32..)
        .zip(&curve.pieces)
        .map(|(i, p)| {
            let t = p.parameter(pick).clamp(0., 1.);
            (norm(sub(p.point(t), pick)), f64::from(i) + t)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .ok_or(Error::NotALine(object))?;
    let mut hits = Vec::new();
    // A line whose bounds are off those of the one trimmed does not cross it.
    let near = |own| meet(own, extent);
    let cutters = Cutters {
        snapshot,
        u,
        lines,
        index,
        object,
        boundaries,
    };
    cutters.each(near, |cutter| {
        for (j, &p) in (0_u32..).zip(&curve.pieces) {
            for &q in cutter {
                p.intersections(q, |t| {
                    let t = t + f64::from(j);
                    if curve.closed {
                        hits.push(if end - t < EPS { 0. } else { t });
                    } else if t > EPS && t < end - EPS {
                        hits.push(t);
                    }
                });
            }
        }
    });
    hits.sort_by(f64::total_cmp);
    hits.dedup_by(|a, b| (*a - *b).abs() < EPS);
    if hits.is_empty()
        || (curve.closed && hits.len() < 2)
        || hits.iter().any(|t| (t - picked).abs() < EPS)
    {
        return Err(Error::NoCrossing(object));
    }
    let n = hits.partition_point(|&t| t < picked);
    let mut kept = Vec::new();
    let (lo, hi) = if curve.closed {
        let lo = if n == 0 {
            hits[hits.len() - 1]
        } else {
            hits[n - 1]
        };
        let hi = if n == 0 || n == hits.len() {
            hits[0] + end
        } else {
            hits[n]
        };
        curve.keep(
            hi.rem_euclid(end),
            if hi >= end { lo } else { lo + end },
            &mut kept,
        );
        (lo, hi)
    } else {
        let lo = if n == 0 { 0. } else { hits[n - 1] };
        let hi = hits.get(n).copied().unwrap_or(end);
        if lo > 0. {
            curve.keep(0., lo, &mut kept);
        }
        if hi < end {
            curve.keep(hi, end, &mut kept);
        }
        (lo, hi)
    };
    if kept.is_empty() || !kept.iter().all(DrawnShape::is_valid) {
        return Err(Error::NoCrossing(object));
    }
    let mut removed = Vec::new();
    for (piece, from, to) in curve.section(lo, hi) {
        if removed.is_empty() {
            removed.push(piece.point(from));
        }
        if let Piece::Round(a) = piece {
            let steps = u32::try_from(super::arc_chords(a.r, a.span * (to - from)))
                .map_err(|_out_of_range: std::num::TryFromIntError| Error::NotALine(object))?;
            for i in 1..steps {
                removed.push(a.point(from + (to - from) * f64::from(i) / f64::from(steps)));
            }
        }
        removed.push(piece.point(to));
    }
    Ok(Trim { removed, kept })
}

pub fn plan_trim(
    snapshot: &Snapshot,
    id: UnderlayId,
    lines: &UnderlayLines,
    object: u32,
    pick: Point,
    boundaries: &BTreeSet<(UnderlayId, u32)>,
) -> Result<CommandBatch, Error> {
    let u = snapshot.underlay(id).ok_or(Error::NoObjects)?;
    let objects = lines.objects();
    let old = top_level(&objects.objects, object)?;
    let index = ObjectIndex::new(lines);
    let trim = trim_span(snapshot, u, lines, &index, object, pick, boundaries)?;
    let mut edits = u.edits.clone();
    let runs = index.own_polylines(object);
    // The dimensions of a straight line cut at one end go along with that end; what a cut in
    // its middle leaves them measuring is for the user to say.
    let ends = match (runs.as_slice(), trim.kept.as_slice()) {
        ([[a, b]], [DrawnShape::Polyline { points_mm, .. }]) if points_mm.len() == 2 => {
            Some(([*a, *b], points_mm.clone()))
        }
        _ => None,
    };
    let follow = |edits: &mut UnderlayEdits| match &ends {
        Some((before, after)) => {
            let moved = Moved::Corners {
                before,
                after,
                closed: false,
            };
            let ids = BTreeSet::from([object]);
            follow_dimensions(edits, u, (lines, &index), &ids, &moved)
        }
        None => Ok(()),
    };
    if let [[a, b]] = runs.as_slice() {
        let current = match old.added_by {
            Some(n) => edits.added[super::objects::index(n)].clone(),
            None => current_read(&edits, object),
        };
        if let AddedObject::Copy { of, map } | AddedObject::Stretched { of, map } = current {
            if trim.kept.len() > 1 {
                super::weights::carry_to_copies(
                    &u.edits,
                    lines,
                    &[(object, 1)],
                    &IDENTITY,
                    &mut edits,
                    u32::try_from(objects.objects.len()).unwrap_or(u32::MAX),
                );
            }
            for (i, shape) in trim.kept.into_iter().enumerate() {
                let DrawnShape::Polyline { points_mm, .. } = shape else {
                    return Err(Error::NotALine(object));
                };
                let shift =
                    stretch([*a, *b], [points_mm[0], points_mm[1]]).ok_or(Error::InvalidMap)?;
                let piece = AddedObject::Stretched {
                    of,
                    map: then(&map, &shift),
                };
                if i > 0 {
                    edits.added.push(piece);
                } else if let Some(n) = old.added_by {
                    edits.added[super::objects::index(n)] = piece;
                } else {
                    edits.place_read(object, &piece);
                }
            }
            follow(&mut edits)?;
            return Ok(with_edits(u, edits));
        }
    }
    let mut edits = replace_with_drawn(u, lines, &index, object, trim.kept)?;
    follow(&mut edits)?;
    Ok(with_edits(u, edits))
}

/// The edits of `u` with `object` taken out and `shapes` drawn in its place, on its layer, in
/// its color, weight and linetype and in its groups: the last objects of the drawing.
pub(super) fn replace_with_drawn(
    u: &Underlay,
    lines: &UnderlayLines,
    index: &ObjectIndex<'_>,
    object: u32,
    shapes: Vec<DrawnShape>,
) -> Result<UnderlayEdits, Error> {
    let objects = lines.objects();
    let old = top_level(&objects.objects, object)?;
    let mut edits = u.edits.clone();
    let layer = objects.layer_name(old).to_owned();
    let standard = super::linetypes::standard_linetypes();
    let known = u
        .edits
        .linetypes
        .iter()
        .map(|(k, v)| (k.as_str(), v))
        .chain(standard.iter().map(|(k, v)| (*k, v)));
    let style = super::drawn_style::drawn_style(lines, &u.edits, index, object, known)
        .ok_or(Error::NotALine(object))?;
    // The pieces of a shape drawn in Kečup are drawn with what it was given, as it is; those
    // of a curve read are new shapes that need what it was read with.
    let by_hand = old
        .added_by
        .is_some_and(|n| edits.added[super::objects::index(n)].copy_of().is_none());
    let color = (u.edits.colored_objects.get(&object).copied())
        .or_else(|| (!by_hand).then_some(style.color));
    let weight = (u.edits.weighted_objects.get(&object).copied())
        .or_else(|| (!by_hand).then_some(style.weight));
    let source = old
        .added_by
        .and_then(|n| edits.added[super::objects::index(n)].copy_of())
        .unwrap_or(object);
    let lt = if let Some(given) = edits.linetyped_objects.get(&object) {
        Some(given.clone())
    } else if by_hand {
        None
    } else if let Some(read) = lines.read_linetype(source)
        && read.name.as_deref() == Some(super::linetypes::CONTINUOUS)
    {
        Some(read.clone())
    } else if let Some(read) = lines.read_linetype(source)
        && let Some(name) = &read.name
        && let Some(def) = lines.read_linetype_definition(name)
    {
        // Group 48 scales the file's LTYPE, not the standard pattern with the same name.
        edits.define_linetype(&u.edits, name, def)?;
        Some(read.clone())
    } else {
        Some(super::linetypes::ObjectLinetype {
            name: style.linetype,
            scale: 1.,
        })
    };
    if let Some(name) = lt.as_ref().and_then(|lt| lt.name.as_ref())
        && let Some((_, def)) = standard.iter().find(|(k, _)| *k == name)
    {
        edits
            .linetypes
            .entry(name.clone())
            .or_insert_with(|| def.clone());
    }
    edits.removed_objects.insert(object);
    for (i, shape) in shapes.into_iter().enumerate() {
        let next = u32::try_from(objects.objects.len() + i)
            .map_err(|_out_of_range: std::num::TryFromIntError| Error::InvalidShape(i))?;
        edits.added.push(AddedObject::Drawn {
            layer: layer.clone(),
            shape,
        });
        if let Some(color) = color {
            edits.colored_objects.insert(next, color);
        }
        if let Some(weight) = weight.filter(|weight| super::weights::is_lineweight(*weight)) {
            edits.weighted_objects.insert(next, weight);
        }
        if let Some(lt) = &lt {
            edits.linetyped_objects.insert(next, lt.clone());
        }
        for group in &mut edits.groups {
            if group.contains(&object) {
                group.insert(next);
            }
        }
    }
    Ok(edits)
}
