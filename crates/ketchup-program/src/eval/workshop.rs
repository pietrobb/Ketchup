//! The builtin `workshop`, which declares the tools the parts are made with.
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
}
