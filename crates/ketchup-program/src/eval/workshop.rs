//! The builtins `workshop`, which declares the tools the parts are made with,
//! `accept_limit`, which states a miss of their limits as meant, and
//! `snap_fit`, which marks a printed tongue to check.
use super::*;

#[starlark_module]
pub(super) fn builtins(builder: &mut GlobalsBuilder) {
    /// The tools the parts are made with, which holes, pockets and cuts are
    /// checked against: `drills` and `cutters` as (diameter, reach) in mm, or
    /// a bare diameter reaching `depth_ratio` times itself. `corner_radius`
    /// is the radius left in a sharp inner corner that is accepted,
    /// `min_wall` the least material kept beside and under machining.
    /// `materials` names the materials this workshop makes; else all others.
    fn workshop<'v>(
        #[starlark(require = named)] drills: Option<Value<'v>>,
        #[starlark(require = named)] cutters: Option<Value<'v>>,
        #[starlark(require = named)] depth_ratio: Option<Value<'v>>,
        #[starlark(require = named)] corner_radius: Option<Value<'v>>,
        #[starlark(require = named)] min_wall: Option<Value<'v>>,
        #[starlark(require = named)] materials: Option<Value<'v>>,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> anyhow::Result<NoneType> {
        let heap = eval.heap();
        let positive = |value: Option<Value<'v>>, what: &str| -> anyhow::Result<Option<f64>> {
            let value = given(value).map(|value| number(value, what)).transpose()?;
            if let Some(value) = value.filter(|value| *value <= 0.0) {
                anyhow::bail!("workshop(): {what} must be positive, got {value}");
            }
            Ok(value)
        };
        let ratio = positive(depth_ratio, "depth_ratio")?;
        let tools = |value: Option<Value<'v>>, what: &str| {
            let Some(value) = given(value) else {
                return Ok(Vec::new());
            };
            items(value, heap, what)?
                .into_iter()
                .enumerate()
                .map(|(index, tool)| {
                    let what = format!("{what}[{index}]");
                    let bare = matches!(tool.get_type(), "int" | "float");
                    let [diameter_mm, reach_mm] = if bare {
                        let diameter = number(tool, &what)?;
                        let ratio = ratio.ok_or_else(|| {
                            anyhow::anyhow!(
                                "workshop(): {what} gives no reach; write (diameter, reach) or give depth_ratio="
                            )
                        })?;
                        [diameter, diameter * ratio]
                    } else {
                        numbers::<2>(tool, heap, &what)?
                    };
                    if diameter_mm <= 0.0 || reach_mm <= 0.0 {
                        anyhow::bail!("workshop(): {what} must have a positive diameter and reach");
                    }
                    Ok(crate::workshop::ShopTool {
                        diameter_mm,
                        reach_mm,
                    })
                })
                .collect::<anyhow::Result<Vec<_>>>()
        };
        let shop = crate::workshop::Workshop {
            drills: tools(drills, "drills")?,
            cutters: tools(cutters, "cutters")?,
            corner_radius_mm: positive(corner_radius, "corner_radius")?.unwrap_or(0.0),
            min_wall_mm: positive(min_wall, "min_wall")?,
            materials: given(materials)
                .map(|materials| tag_names(materials, heap))
                .transpose()?
                .into_iter()
                .flatten()
                .collect(),
        };
        if shop.drills.is_empty() && shop.cutters.is_empty() && shop.min_wall_mm.is_none() {
            anyhow::bail!("workshop(): give drills=, cutters= or min_wall=");
        }
        let state = state(eval)?;
        let mut model = state.model.borrow_mut();
        for earlier in &model.workshops {
            if earlier.materials.is_empty() && shop.materials.is_empty() {
                anyhow::bail!("workshop(): given before for every material; name materials=");
            }
            if let Some(material) = earlier.materials.intersection(&shop.materials).next() {
                anyhow::bail!("workshop(): the tools for {material:?} were given before");
            }
        }
        model.workshops.push(shop);
        Ok(NoneType)
    }

    /// States one miss of a workshop limit as meant: the warning `kind` at the
    /// operation of `part` it names, or at the two a wall stands between.
    /// `value` is the worst measured value accepted, in mm; a worse one is
    /// reported again. `side` tells a wall "beside" one operation from one
    /// "under" it, and `face` names the face of the part a wall ends at, or the
    /// sides it stands between, as the warning does.
    fn accept_limit<'v>(
        #[starlark(require = pos)] part: Value<'v>,
        #[starlark(require = pos)] operations: Value<'v>,
        #[starlark(require = named)] kind: &str,
        #[starlark(require = named)] value: Value<'v>,
        #[starlark(require = named)] reason: &str,
        #[starlark(require = named)] side: Option<Value<'v>>,
        #[starlark(require = named)] face: Option<Value<'v>>,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> anyhow::Result<NoneType> {
        use crate::workshop::{KINDS, WALL_TOO_THIN, WallSide};
        let heap = eval.heap();
        let part = part_name(part, heap)?;
        let operations = match operations.unpack_str() {
            Some(name) => BTreeSet::from([name.to_owned()]),
            None => items(operations, heap, "accept_limit operations")?
                .into_iter()
                .map(|name| {
                    name.unpack_str().map(ToOwned::to_owned).ok_or_else(|| {
                        anyhow::anyhow!(
                            "accept_limit({part:?}): operations are named by their id or name, got {}",
                            name.get_type()
                        )
                    })
                })
                .collect::<anyhow::Result<_>>()?,
        };
        if !KINDS.contains(&kind) {
            anyhow::bail!("accept_limit({part:?}): kind must be one of {KINDS:?}, got {kind:?}");
        }
        let side = match text(side, "accept_limit side")?.as_deref() {
            None => None,
            Some("beside") => Some(WallSide::Beside),
            Some("under") => Some(WallSide::Under),
            Some(other) => anyhow::bail!(
                "accept_limit({part:?}): side is \"beside\" or \"under\", not {other:?}"
            ),
        };
        let expected = match kind {
            crate::opposing_holes::WALL_TOO_THIN => 2,
            WALL_TOO_THIN if side.is_none() => 2,
            _ => 1,
        };
        if operations.len() != expected {
            anyhow::bail!(
                "accept_limit({part:?}): {kind} names {}, got {}",
                match (kind, expected) {
                    (WALL_TOO_THIN, 2) =>
                        "the two operations the wall is between, or one with side=\"beside\" or side=\"under\"",
                    (_, 2) => "the two holes the wall is between",
                    _ => "one operation",
                },
                operations.len()
            );
        }
        if side.is_some() && kind != WALL_TOO_THIN {
            anyhow::bail!("accept_limit({part:?}): side= is only for {WALL_TOO_THIN}");
        }
        let face = text(face, "accept_limit face")?;
        if face.is_some() && kind != WALL_TOO_THIN {
            anyhow::bail!("accept_limit({part:?}): face= is only for {WALL_TOO_THIN}");
        }
        let value_mm = number(value, "accept_limit value")?;
        if !value_mm.is_finite() || value_mm <= 0.0 {
            anyhow::bail!("accept_limit({part:?}): value must be positive mm, got {value_mm}");
        }
        let accepted = crate::workshop::AcceptedLimit {
            operations,
            kind: kind.to_owned(),
            side,
            face,
            value_mm,
            reason: reason.trim().to_owned(),
            part,
        };
        if accepted.reason.is_empty() {
            anyhow::bail!(
                "accept_limit({:?}): say why it is meant in reason=",
                accepted.part
            );
        }
        let state = state(eval)?;
        let mut model = state.model.borrow_mut();
        if model.part(&accepted.part).is_none() {
            anyhow::bail!("accept_limit(): unknown part {:?}", accepted.part);
        }
        if model.accepted_limits.iter().any(|earlier| {
            earlier.part == accepted.part
                && earlier.kind == accepted.kind
                && earlier.side == accepted.side
                && earlier.face == accepted.face
                && earlier.operations == accepted.operations
        }) {
            anyhow::bail!(
                "accept_limit({:?}): {kind} of {:?} was accepted before",
                accepted.part,
                accepted.operations
            );
        }
        model.accepted_limits.push(accepted);
        Ok(NoneType)
    }

    /// Marks a printed snap-fit tongue of `part`: `root` on its surface where
    /// it leaves the body, `tip` at the tip of its tooth, both as the part
    /// stands now, and `bend`, the direction the tip gives way in, by
    /// `deflection` mm. It is opened by `opening_deflection` (else as far) with
    /// a force at `opening_at` (else the tip). `layers` is the direction the
    /// layers are stacked in. The report's snap_fit section says for every
    /// known plastic whether it holds.
    fn snap_fit<'v>(
        #[starlark(require = pos)] name: &str,
        #[starlark(require = pos)] part: Value<'v>,
        #[starlark(require = named)] root: Value<'v>,
        #[starlark(require = named)] tip: Value<'v>,
        #[starlark(require = named)] bend: Value<'v>,
        #[starlark(require = named)] deflection: Value<'v>,
        #[starlark(require = named)] opening_deflection: Option<Value<'v>>,
        #[starlark(require = named)] opening_at: Option<Value<'v>>,
        #[starlark(require = named, default = true)] repeated: bool,
        #[starlark(require = named)] layers: Option<Value<'v>>,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> anyhow::Result<NoneType> {
        let heap = eval.heap();
        let part = part_name(part, heap)?;
        let state = state(eval)?;
        let mut model = state.model.borrow_mut();
        let owner = model
            .part(&part)
            .ok_or_else(|| anyhow::anyhow!("snap_fit({name:?}): unknown part {part:?}"))?;
        let point = |value: Value<'v>, what: &str| {
            numbers::<3>(value, heap, &format!("snap_fit {what}")).map(|at| owner.to_local(at))
        };
        let turned = crate::frame::transposed(&owner.rotation);
        let unit = |value: Value<'v>, what: &str| {
            let given = numbers::<3>(value, heap, &format!("snap_fit {what}"))?;
            ketchup_geometry::linalg::normalize(crate::frame::apply(&turned, given))
                .ok_or_else(|| anyhow::anyhow!("snap_fit({name:?}): {what} must not be zero"))
        };
        let positive = |value: Value<'v>, what: &str| {
            let value = number(value, &format!("snap_fit {what}"))?;
            anyhow::ensure!(
                value > 0.0,
                "snap_fit({name:?}): {what} must be positive mm, got {value}"
            );
            Ok(value)
        };
        let deflection_mm = positive(deflection, "deflection")?;
        let tip_mm = point(tip, "tip")?;
        let tongue = crate::snap_fit::SnapTongue {
            name: name.to_owned(),
            root_mm: point(root, "root")?,
            tip_mm,
            bend: unit(bend, "bend")?,
            deflection_mm,
            opening_deflection_mm: given(opening_deflection)
                .map_or(Ok(deflection_mm), |v| positive(v, "opening_deflection"))?,
            opening_at_mm: given(opening_at).map_or(Ok(tip_mm), |v| point(v, "opening_at"))?,
            repeated,
            layers: given(layers).map(|v| unit(v, "layers")).transpose()?,
            part,
        };
        if crate::snap_fit::runs_along(&tongue).is_none() {
            anyhow::bail!(
                "snap_fit({name:?}): tip must lie further along the tongue than root, not only in the direction of bend"
            );
        }
        if model.snap_fits.iter().any(|earlier| earlier.name == name) {
            anyhow::bail!("snap_fit({name:?}): a tongue of that name is checked already");
        }
        model.snap_fits.push(tongue);
        Ok(NoneType)
    }
}
