//! The paths `sweep()` and `helix()` take and return.
use super::{bezier_controls, items, numbers};
use crate::model::ProgramPathSegment;
use ketchup_geometry::helix::Helix;
use ketchup_geometry::linalg::normalize_within;
use ketchup_model::tolerance::CONTACT_FIT_MM;
use ketchup_tolerance::limits;
use starlark::values::dict::{AllocDict, DictRef};
use starlark::values::float::UnpackFloat;
use starlark::values::{Heap, UnpackValue, Value};

/// A sweep path: 3D points (a polyline whose corners `bend` rounds), or
/// segments `[start, end]` and `[start, end, curve]` with the curve an arc
/// `{"through": p}` or `{"center": c, "normal": n}` (counter-clockwise
/// about `n`), or a cubic Bezier `{"controls": [c1, c2]}` (what `helix()`
/// returns). With `up` the corners of a point path without `bend` stay.
pub(super) fn sweep_path<'v>(
    value: Value<'v>,
    bend: Option<f64>,
    up: Option<[f64; 3]>,
    heap: &'v Heap,
) -> anyhow::Result<Vec<ProgramPathSegment>> {
    const FORMS: &str = "path must be a list of 3D points, or of segments [start, end] / [start, end, {\"through\": p}] / [start, end, {\"center\": c, \"normal\": n}] / [start, end, {\"controls\": [c1, c2]}]";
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
        Ok(crate::path::polyline(&points, bend, up.is_some())?)
    } else {
        if bend.is_some() {
            anyhow::bail!("bend rounds the corners of a point path; segments give their arcs");
        }
        let mut previous_end: Option<[f64; 3]> = None;
        let mut path = entries
            .into_iter()
            .enumerate()
            .map(|(index, entry)| {
                let what = format!("path segment {}", index + 1);
                let fields = items(entry, heap, &what)?;
                let (start, end, arc) = match fields.as_slice() {
                    [start, end] => (*start, *end, None),
                    [start, end, arc] => (*start, *end, Some(*arc)),
                    _ => anyhow::bail!("{FORMS}"),
                };
                let mut start_mm = numbers::<3>(start, heap, &what)?;
                // Endpoints typed twice may differ in the last digits.
                if let Some(previous) = previous_end
                    && (0..3).all(|axis| (previous[axis] - start_mm[axis]).abs() <= CONTACT_FIT_MM)
                {
                    start_mm = previous;
                }
                let end_mm = numbers::<3>(end, heap, &what)?;
                previous_end = Some(end_mm);
                let bezier = arc
                    .and_then(|curve| bezier_controls::<3>(curve, heap).transpose())
                    .transpose()
                    .map_err(|error| anyhow::anyhow!("{what}: {error}"))?;
                let arc = arc
                    .filter(|_| bezier.is_none())
                    .map(|arc| {
                        let dict =
                            DictRef::from_value(arc).ok_or_else(|| anyhow::anyhow!("{FORMS}"))?;
                        let point = |key: &str| {
                            dict.get_str(key)
                                .map(|value| numbers::<3>(value, heap, &format!("arc {key}")))
                                .transpose()
                        };
                        if dict.keys().any(|key| {
                            !matches!(key.unpack_str(), Some("through" | "center" | "normal"))
                        }) {
                            anyhow::bail!("{FORMS}");
                        }
                        match (point("through")?, point("center")?, point("normal")?) {
                            (Some(through), None, None) => {
                                crate::path::arc_through(start_mm, end_mm, through)
                            }
                            (None, Some(center), Some(normal)) => {
                                crate::path::arc_about(start_mm, end_mm, center, normal)
                            }
                            _ => return Err(anyhow::anyhow!("{FORMS}")),
                        }
                        .map_err(anyhow::Error::new)
                    })
                    .transpose()
                    .map_err(|error| anyhow::anyhow!("{what}: {error}"))?;
                Ok(ProgramPathSegment {
                    start_mm,
                    end_mm,
                    arc,
                    bezier,
                })
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        crate::path::close(&mut path, CONTACT_FIT_MM);
        Ok(path)
    }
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
