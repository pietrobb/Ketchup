//! A part's own outline, judged as a cut is where it turns inwards: a slot drawn
//! in the profile of `extrude()` takes the same cutter as the one `cut()` makes
//! (review run 1796: the drawn one passed). All that is outside the outline is
//! one recess, as deep as the extrusion is long.
//!
//! Such an outline can also be a section, a rebate or groove along a bar, that
//! is milled from the side: where no cutter reaches along the extrusion the part
//! is listed as unverified, not as wrong. An outline that only bulges out lets
//! any cutter by and is not judged.

use super::walls::OWN_SIDE;
use super::{Drawn, Finding, Recess, ShopTool, WallSide, Workshop, prism_recess, thin, width};
use crate::faces::profile_outline;
use crate::model::{Part, ProgramOperation, ProgramPartBody, ProgramProfileSegment};
use ketchup_geometry::linalg::{CubicBezier, cross2, sub2};
use ketchup_model::tolerance::{CONTACT_FIT_MM, ROUNDING};
use std::collections::BTreeSet;

/// What findings, and `accept_limit()`, call the outline.
const NAME: &str = "own outline";
/// Places a free curve's radius is read at.
// not a tolerance: a sampling count.
const PLACES: u32 = 256;

/// What is outside the outline of `part`, if that turns inwards anywhere.
pub(super) fn recess(drawn: &Drawn<'_>) -> Option<Recess<'static>> {
    let part = &*drawn.part;
    let ProgramPartBody::Extrusion {
        segments,
        distance_mm,
        ..
    } = &part.body
    else {
        return None;
    };
    if part.body.cuboid_size().is_some() || !turns_inwards(segments) {
        return None;
    }
    let z = [distance_mm.min(0.0), distance_mm.max(0.0)];
    Some(prism_recess(
        part,
        (NAME, 0),
        (segments, &drawn.open("")),
        z,
        true,
    ))
}

fn turns_inwards(segments: &[ProgramProfileSegment]) -> bool {
    let sense = ProgramProfileSegment::doubled_signed_area(segments).signum();
    let hollow = |segment: &ProgramProfileSegment| {
        (segment.arc).is_some_and(|arc| arc.clockwise == (sense > 0.0))
            || tightest(segment, -sense).is_some()
    };
    let points = profile_outline(segments);
    let count = points.len();
    segments.iter().any(hollow)
        || (0..count).any(|index| {
            let [before, at, after] =
                [index + count - 1, index, index + 1].map(|index| points[index % count]);
            let chord = sub2(after, before);
            let off = cross2(chord, sub2(at, before)) * sense;
            off > CONTACT_FIT_MM * chord[0].hypot(chord[1])
        })
}

/// Where a free curve bends most towards the side `sense` names, 1 for its
/// left, and its radius there.
pub(super) fn tightest(segment: &ProgramProfileSegment, sense: f64) -> Option<(f64, f64)> {
    let [c1, c2] = segment.bezier?;
    let curve = CubicBezier::new([segment.start_mm, c1, c2, segment.end_mm]);
    let powers = [0, 1].map(|axis| curve.power_coefficients(axis));
    (0..=PLACES)
        .map(|place| f64::from(place) / f64::from(PLACES))
        .filter_map(|t| {
            let speed = curve.derivative(t);
            let bend = powers.map(|[_, _, square, cube]| 2.0 * square + 6.0 * cube * t);
            let size = speed[0].hypot(speed[1]);
            let curvature = cross2(speed, bend) * sense / size.powi(3);
            (size > ROUNDING && curvature > ROUNDING).then(|| (t, 1.0 / curvature))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// Whether the cutters narrow enough for `outline` all end before the
/// extrusion does.
pub(super) fn too_long(
    part: &Part,
    shop: &Workshop,
    outline: &Recess<'_>,
    material: &impl Fn([f64; 3]) -> bool,
) -> bool {
    let short = |cutter: &&ShopTool| cutter.reach_mm < outline.depth_mm - CONTACT_FIT_MM;
    if !shop.cutters.iter().any(|cutter| short(&cutter)) {
        return false;
    }
    let width = (outline.narrowest(part, material)).map_or(f64::INFINITY, |found| found.width);
    let mut fitting = (shop.cutters.iter())
        .filter(|cutter| cutter.diameter_mm <= width + CONTACT_FIT_MM)
        .peekable();
    fitting.peek().is_some() && fitting.all(|cutter| short(&cutter))
}

/// The thinnest place of the part between two sides of its outline.
fn thinnest(
    part: &Part,
    outline: &Recess<'_>,
    material: &impl Fn([f64; 3]) -> bool,
) -> Option<width::Passage> {
    let opening = &outline.opening;
    let own = width::Outline::new(&opening.points, &opening.pieces).of_material();
    outline.standing(own, part, material).across()
}

/// The wall thinner than `least` that the outline leaves.
pub(super) fn wall(
    part: &Part,
    outline: &Recess<'_>,
    material: &impl Fn([f64; 3]) -> bool,
    least: f64,
) -> Option<Finding> {
    let found = thinnest(part, outline, material)?;
    let place = [
        outline.opening.at(found.from),
        outline.deep(outline.opening.at(found.to), 1.0),
    ];
    (found.width < least - CONTACT_FIT_MM).then(|| {
        thin(
            Some((WallSide::Beside, OWN_SIDE)),
            &[NAME],
            found.width,
            least,
            place,
        )
    })
}

/// The chamfers and fillets of `part`, when one on either side of the thinnest
/// place of its outline could leave less than `least` there.
pub(super) fn finishes_near<'a>(
    part: &'a Part,
    outline: &Recess<'_>,
    material: &impl Fn([f64; 3]) -> bool,
    least: f64,
) -> BTreeSet<&'a str> {
    let finishes = || {
        (part.operations.iter()).filter_map(|operation| match operation {
            // One without edges is drawn into the outline.
            ProgramOperation::Finish(finish) if !finish.edges.is_empty() => Some(finish),
            _ => None,
        })
    };
    let Some(size) = (finishes().map(|finish| finish.radius_mm)).max_by(f64::total_cmp) else {
        return BTreeSet::new();
    };
    let left = thinnest(part, outline, material).map_or(f64::INFINITY, |found| found.width);
    if left - 2.0 * size >= least - CONTACT_FIT_MM {
        return BTreeSet::new();
    }
    finishes().map(|finish| finish.name.as_str()).collect()
}
