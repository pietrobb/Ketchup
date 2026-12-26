//! The paths `sweep()` and `helix()` take and return.
use super::{bezier_controls, items, numbers};
use crate::model::{ProgramPathArc, ProgramPathSegment, ProgramProfileSegment};
use ketchup_geometry::helix::Helix;
use ketchup_geometry::linalg::normalize_within;
use ketchup_model::tolerance::CONTACT_FIT_MM;
use ketchup_tolerance::limits;
use starlark::values::dict::{AllocDict, DictRef};
use starlark::values::float::UnpackFloat;
use starlark::values::{Heap, UnpackValue, Value};

const FORMS: &str = "path must be a list of 3D points, or of segments [start, end] / [start, end, {\"through\": p}] / [start, end, {\"center\": c, \"normal\": n}] / [start, end, {\"controls\": [c1, c2]}]";

/// Whether two points typed for the same one differ only in the last digits.
fn is_same_point(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|axis| (a[axis] - b[axis]).abs() <= CONTACT_FIT_MM)
}

/// A sweep path: 3D points (a polyline whose corners `bend` rounds), or
/// segments `[start, end]` and `[start, end, curve]` with the curve an arc
/// `{"through": p}` or `{"center": c, "normal": n}` (counter-clockwise
/// about `n`), or a cubic Bezier `{"controls": [c1, c2]}` (what `helix()`
/// returns). With `up` the corners of a point path without `bend` stay. It is
/// for `profile`.
pub(super) fn sweep_path<'v>(
    value: Value<'v>,
    profile: &[ProgramProfileSegment],
    bend: Option<f64>,
    up: Option<[f64; 3]>,
    heap: &'v Heap,
) -> anyhow::Result<Vec<ProgramPathSegment>> {
    let entries = items(value, heap, "path")?;
    let is_point = |entry: &Value<'v>| {
        entry
            .iterate(heap)
            .ok()
            .and_then(|mut fields| fields.next())
            .is_some_and(|first| UnpackFloat::unpack_value(first).ok().flatten().is_some())
    };
    if entries.iter().all(is_point) {
        let points = entries
            .into_iter()
            .map(|point| numbers::<3>(point, heap, "path point"))
            .collect::<anyhow::Result<Vec<_>>>()?;
        return Ok(crate::path::polyline(&points, bend, up.is_some())?);
    }
    if bend.is_some() {
        anyhow::bail!("bend rounds the corners of a point path; segments give their arcs");
    }
    let read = |index: usize, entry: Value<'v>, ends: [Option<[f64; 3]>; 2]| {
        let what = format!("path segment {}", index + 1);
        path_segment(entry, &what, ends, heap)
    };
    let mut path = Vec::<ProgramPathSegment>::with_capacity(entries.len());
    for (index, entry) in entries.iter().enumerate() {
        let before = path.last().map(|piece| piece.end_mm);
        path.push(read(index, *entry, [before, None])?);
    }
    // The last one is read again to end where the first begins, as moving the end of an arc
    // moves its centre. A ring that is no path then stays open.
    if let ([first, .., last], Some(entry)) = (&path[..], entries.last())
        && last.end_mm != first.start_mm
        && is_same_point(last.end_mm, first.start_mm)
        && let Ok(closing) = read(
            path.len() - 1,
            *entry,
            [Some(last.start_mm), Some(first.start_mm)],
        )
    {
        let is_path = |path: &[_]| crate::path::validate(path, profile, up).is_ok();
        let mut ring = path.clone();
        ring.pop();
        ring.push(closing);
        if is_path(&ring) || !is_path(&path) {
            return Ok(ring);
        }
    }
    Ok(path)
}

/// One segment of a path; an end typed almost at the point given in `ends` is at that point.
fn path_segment<'v>(
    entry: Value<'v>,
    what: &str,
    ends: [Option<[f64; 3]>; 2],
    heap: &'v Heap,
) -> anyhow::Result<ProgramPathSegment> {
    let fields = items(entry, heap, what)?;
    let (start, end, curve) = match fields.as_slice() {
        [start, end] => (*start, *end, None),
        [start, end, curve] => (*start, *end, Some(*curve)),
        _ => anyhow::bail!("{FORMS}"),
    };
    let point = |typed: Value<'v>, met: Option<[f64; 3]>| {
        let typed = numbers::<3>(typed, heap, what)?;
        anyhow::Ok(
            met.filter(|met| is_same_point(*met, typed))
                .unwrap_or(typed),
        )
    };
    let (start_mm, end_mm) = (point(start, ends[0])?, point(end, ends[1])?);
    let named = |error: anyhow::Error| anyhow::anyhow!("{what}: {error}");
    let bezier = curve
        .and_then(|curve| bezier_controls::<3>(curve, heap).transpose())
        .transpose()
        .map_err(named)?;
    let arc = curve
        .filter(|_| bezier.is_none())
        .map(|arc| path_arc(arc, start_mm, end_mm, heap))
        .transpose()
        .map_err(named)?;
    Ok(ProgramPathSegment {
        start_mm,
        end_mm,
        arc,
        bezier,
    })
}

fn path_arc<'v>(
    arc: Value<'v>,
    start_mm: [f64; 3],
    end_mm: [f64; 3],
    heap: &'v Heap,
) -> anyhow::Result<ProgramPathArc> {
    let dict = DictRef::from_value(arc).ok_or_else(|| anyhow::anyhow!("{FORMS}"))?;
    let point = |key: &str| {
        dict.get_str(key)
            .map(|value| numbers::<3>(value, heap, &format!("arc {key}")))
            .transpose()
    };
    if dict
        .keys()
        .any(|key| !matches!(key.unpack_str(), Some("through" | "center" | "normal")))
    {
        anyhow::bail!("{FORMS}");
    }
    let arc = match (point("through")?, point("center")?, point("normal")?) {
        (Some(through), None, None) => crate::path::arc_through(start_mm, end_mm, through),
        (None, Some(center), Some(normal)) => {
            crate::path::arc_about(start_mm, end_mm, center, normal)
        }
        _ => anyhow::bail!("{FORMS}"),
    };
    Ok(arc?)
}

/// A sweep's fixed `up`, normalised.
pub(super) fn sweep_up<'v>(up: Value<'v>, heap: &'v Heap) -> anyhow::Result<[f64; 3]> {
    normalize_within(numbers::<3>(up, heap, "up")?, CONTACT_FIT_MM)
        .ok_or_else(|| anyhow::anyhow!("up must be a non-zero direction"))
}

/// `helix` as path segments `[start, end, {"controls": [c1, c2]}]`.
pub(super) fn helix_path<'v>(helix: &Helix, heap: &'v Heap) -> anyhow::Result<Value<'v>> {
    if helix.radius_mm <= CONTACT_FIT_MM || helix.pitch_mm <= CONTACT_FIT_MM || helix.turns <= 0.0 {
        anyhow::bail!("helix radius, pitch and turns must be positive");
    }
    let pieces = Helix::quarter_turns(helix.turns);
    if pieces > limits::PATH_SEGMENTS {
        anyhow::bail!(
            "a helix of {} turns needs {pieces} quarter turns; a path has at most {}",
            helix.turns,
            limits::PATH_SEGMENTS
        );
    }
    let curves = helix
        .cubic_beziers()
        .ok_or_else(|| anyhow::anyhow!("helix axis must be a non-zero direction"))?;
    let point = |value: [f64; 3]| heap.alloc((value[0], value[1], value[2]));
    Ok(heap.alloc(
        curves
            .into_iter()
            .map(|curve| {
                let [start, first, second, end] = curve.points;
                let controls = AllocDict([("controls", heap.alloc((point(first), point(second))))]);
                heap.alloc((point(start), point(end), heap.alloc(controls)))
            })
            .collect::<Vec<_>>(),
    ))
}
