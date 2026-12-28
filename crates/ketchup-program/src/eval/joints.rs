//! Physical connections and independent rigid assembly motion declarations.
use super::*;
use crate::model::{JointLink, JointOperationRef, JointRating};

fn link_field<'v>(value: Value<'v>, name: &str, heap: &'v Heap) -> anyhow::Result<Value<'v>> {
    value
        .get_attr(name, heap)
        .map_err(|error| anyhow::anyhow!("joint link field {name}: {error}"))?
        .ok_or_else(|| anyhow::anyhow!("joint link is missing {name}; use joint_link() and operation references from hole() or struct(part=..., id=...)"))
}

fn parse_links<'v>(value: Option<Value<'v>>, heap: &'v Heap) -> anyhow::Result<Vec<JointLink>> {
    let Some(value) = given(value) else {
        return Ok(Vec::new());
    };
    iterate(
        value,
        heap,
        format_args!("links must be a list of joint_link() values"),
    )?
    .map(|link| {
        let operations = iterate(
            link_field(link, "operations", heap)?,
            heap,
            format_args!("operations must be a list of operation references"),
        )?
        .map(|operation| {
            let part = part_name(link_field(operation, "part", heap)?, heap)?;
            let id = link_field(operation, "id", heap)?
                .unpack_str()
                .ok_or_else(|| {
                    anyhow::anyhow!("operation id must be text; use the result of hole()")
                })?
                .to_owned();
            Ok(JointOperationRef { part, id })
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
        let hardware_parts = iterate(
            link_field(link, "hardware", heap)?,
            heap,
            format_args!("hardware must be a list of existing physical parts"),
        )?
        .map(|part| part_name(part, heap))
        .collect::<anyhow::Result<Vec<_>>>()?;
        Ok(JointLink {
            operations,
            hardware_parts,
        })
    })
    .collect()
}

const RATING_BASES: [&str; 3] = ["allowable", "characteristic", "design"];

/// A `connector_rating()` struct: a published load with its basis and source.
fn parse_rating<'v>(
    value: Option<Value<'v>>,
    heap: &'v Heap,
) -> anyhow::Result<Option<JointRating>> {
    let Some(value) = given(value) else {
        return Ok(None);
    };
    let field = |name: &str| {
        value.get_attr(name, heap).ok().flatten().ok_or_else(|| {
            anyhow::anyhow!(
                "rating is missing {name}; use connector_rating(load_n=, basis=, source=)"
            )
        })
    };
    let positive = |name: &str| -> anyhow::Result<Option<f64>> {
        match value.get_attr(name, heap).ok().flatten() {
            Some(value) if !value.is_none() => {
                let n = number(value, &format!("rating {name}"))?;
                if !n.is_finite() || n <= 0.0 {
                    let unit = if name.ends_with("_n") {
                        "newtons"
                    } else {
                        "kg/m³"
                    };
                    anyhow::bail!("rating {name} must be a positive number of {unit}, got {n}");
                }
                Ok(Some(n))
            }
            _ => Ok(None),
        }
    };
    let load_n = positive("load_n")?;
    let tension_n = positive("tension_n")?;
    if load_n.is_none() && tension_n.is_none() {
        anyhow::bail!("rating gives neither load_n nor tension_n (newtons)");
    }
    let text_field = |name: &str| -> anyhow::Result<String> {
        Ok(field(name)?
            .unpack_str()
            .ok_or_else(|| anyhow::anyhow!("rating {name} must be text"))?
            .trim()
            .to_owned())
    };
    let basis = text_field("basis")?;
    if !RATING_BASES.contains(&basis.as_str()) {
        anyhow::bail!("rating basis must be one of {RATING_BASES:?}, got {basis:?}");
    }
    let source = text_field("source")?;
    if source.is_empty() {
        anyhow::bail!("rating source must name the published table or document");
    }
    let given_field = |name: &str| given(value.get_attr(name, heap).ok().flatten());
    let service_classes = match given_field("service_classes") {
        None => Vec::new(),
        Some(list) => iterate(
            list,
            heap,
            format_args!("rating service_classes must be a list of 1, 2 or 3"),
        )?
        .map(|class| {
            class
                .unpack_i32()
                .and_then(|number| u8::try_from(number).ok())
                .filter(|number| (1..=3).contains(number))
                .ok_or_else(|| {
                    anyhow::anyhow!(
                        "rating service_classes must be a list of 1, 2 or 3, got {class}"
                    )
                })
        })
        .collect::<anyhow::Result<Vec<u8>>>()?,
    };
    let hardware = parse_hardware(given_field("hardware"), "rating hardware")?;
    Ok(Some(JointRating {
        load_n,
        basis,
        source,
        note: text_field("note").unwrap_or_default(),
        tension_n,
        density_kg_m3: positive("density_kg_m3")?,
        service_classes,
        hardware,
    }))
}

/// What one connection is bought as, `items` {item name: count}; `what` names it in errors.
fn parse_hardware(items: Option<Value<'_>>, what: &str) -> anyhow::Result<BTreeMap<String, usize>> {
    let mut hardware = BTreeMap::new();
    let Some(items) = items else {
        return Ok(hardware);
    };
    let dict = DictRef::from_value(items)
        .ok_or_else(|| anyhow::anyhow!("{what} must be a dict of item name to count"))?;
    for (item, count) in dict.iter() {
        let item = item
            .unpack_str()
            .ok_or_else(|| anyhow::anyhow!("{what} must be a dict of item name to count"))?;
        let count = count
            .unpack_i32()
            .and_then(|count| usize::try_from(count).ok())
            .filter(|count| *count > 0)
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "{what} {item:?}: the count must be a positive whole number, got {count}"
                )
            })?;
        hardware.insert(item.to_owned(), count);
    }
    Ok(hardware)
}

/// Referential integrity only: ownership is explicit, never reconstructed by proximity.
pub(super) fn validate(model: &ProgramModel) -> anyhow::Result<()> {
    let mut owned = BTreeSet::new();
    let mut hardware = BTreeSet::new();
    for joint in &model.joints {
        for part in &joint.parts {
            if model.part(part).is_none() {
                anyhow::bail!(
                    "joint {:?} refers to missing part {part:?}; keep the part or remove its joint",
                    joint.name
                );
            }
        }
        for link in &joint.links {
            for operation in &link.operations {
                let part = model.part(&operation.part).ok_or_else(|| {
                    anyhow::anyhow!(
                        "joint {:?} operation refers to unknown part {:?}; declare the part first",
                        joint.name,
                        operation.part
                    )
                })?;
                if !joint.parts.contains(&operation.part)
                    && !link.hardware_parts.contains(&operation.part)
                {
                    anyhow::bail!(
                        "joint {:?}: operation part {:?} is neither an endpoint nor linked hardware; correct the operation reference",
                        joint.name,
                        operation.part
                    );
                }
                if !part
                    .operations
                    .iter()
                    .any(|item| item.name() == operation.id)
                {
                    anyhow::bail!(
                        "joint {:?}: unknown operation {:?} on {:?}; declare the operation first and use its exact id",
                        joint.name,
                        operation.id,
                        operation.part
                    );
                }
                if !owned.insert(operation) {
                    anyhow::bail!(
                        "joint {:?}: operation {:?} on {:?} is already owned; associate each operation with only one joint link",
                        joint.name,
                        operation.id,
                        operation.part
                    );
                }
            }
            for part in &link.hardware_parts {
                if model.part(part).is_none() {
                    anyhow::bail!(
                        "joint {:?}: unknown hardware part {part:?}; declare a physical part first or leave hardware empty for metadata only",
                        joint.name
                    );
                }
                if joint.parts.contains(part) || !hardware.insert(part) {
                    anyhow::bail!(
                        "joint {:?}: hardware part {part:?} is an endpoint or already linked; use a separate physical part for each link",
                        joint.name
                    );
                }
            }
        }
    }
    Ok(())
}
use ketchup_model::assembly_joint::{AssemblyJointAxis, AssemblyJointKind, AssemblyJointLimits};

fn motion_value<'v>(
    kind: &str,
    axis: Value<'v>,
    min: Value<'v>,
    max: Value<'v>,
    pivot: Option<Value<'v>>,
    heap: &'v Heap,
) -> anyhow::Result<Value<'v>> {
    let direction = numbers::<3>(axis, heap, "motion axis")?;
    let pivot = given(pivot)
        .map(|v| numbers::<3>(v, heap, "motion pivot"))
        .transpose()?
        .unwrap_or([0.0; 3]);
    let axis = AssemblyJointAxis::new(direction, pivot);
    let (min, max) = (number(min, "motion min")?, number(max, "motion max")?);
    if !axis.is_valid() || min > max {
        anyhow::bail!("motion requires a non-zero axis, finite pivot and min <= max");
    }
    Ok(heap.alloc(AllocStruct([
        ("kind", heap.alloc(kind)),
        ("axis", heap.alloc(axis.direction_in_parent().to_vec())),
        ("pivot", heap.alloc(pivot.to_vec())),
        ("min", heap.alloc(min)),
        ("max", heap.alloc(max)),
    ])))
}

fn parse_motion<'v>(
    value: Value<'v>,
    position: f64,
    heap: &'v Heap,
) -> anyhow::Result<(AssemblyJointKind, AssemblyJointLimits)> {
    let field = |name: &str| {
        value
            .get_attr(name, heap)
            .map_err(|error| anyhow::anyhow!("motion field {name}: {error}"))?
            .ok_or_else(|| {
                anyhow::anyhow!("motion is missing {name}; use slide() or rotate_motion()")
            })
    };
    let axis = AssemblyJointAxis::new(
        numbers::<3>(field("axis")?, heap, "motion axis")?,
        numbers::<3>(field("pivot")?, heap, "motion pivot")?,
    );
    let min = number(field("min")?, "motion min")?;
    let max = number(field("max")?, "motion max")?;
    if min > max {
        anyhow::bail!("motion requires min <= max");
    }
    let kind = match field("kind")?.unpack_str() {
        Some("slide") => AssemblyJointKind::Prismatic {
            axis,
            limits: None,
            position_mm: position,
        },
        Some("rotate") => AssemblyJointKind::Revolute {
            axis,
            limits: None,
            position_degrees: position,
        },
        _ => anyhow::bail!("unknown motion; use slide() or rotate_motion()"),
    };
    if kind.transform_from_zero().is_none() {
        anyhow::bail!(
            "invalid motion axis, pivot or position; use a non-zero direction and finite coordinates within the model range"
        );
    }
    Ok((kind, AssemblyJointLimits::new(min, max)))
}

#[starlark_module]
pub(super) fn builtins(builder: &mut GlobalsBuilder) {
    /// Describes travel in millimetres along a program-world axis.
    fn slide<'v>(
        #[starlark(require = pos)] axis: Value<'v>,
        #[starlark(require = pos)] min: Value<'v>,
        #[starlark(require = pos)] max: Value<'v>,
        heap: &'v Heap,
    ) -> anyhow::Result<Value<'v>> {
        motion_value("slide", axis, min, max, None, heap)
    }

    /// Describes right-hand travel in degrees about a program-world axis and pivot.
    fn rotate_motion<'v>(
        #[starlark(require = pos)] axis: Value<'v>,
        #[starlark(require = pos)] min: Value<'v>,
        #[starlark(require = pos)] max: Value<'v>,
        #[starlark(require = named)] pivot: Option<Value<'v>>,
        heap: &'v Heap,
    ) -> anyhow::Result<Value<'v>> {
        motion_value("rotate", axis, min, max, pivot, heap)
    }

    /// Append an insertion path. Geometry conflicts are reported by validation,
    /// not rejected while editing. Use the named motion's units for from/to.
    fn assembly_step<'v>(
        #[starlark(require = pos)] motion: &str,
        #[starlark(require = named)] start: Value<'v>,
        #[starlark(require = named)] end: Value<'v>,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> anyhow::Result<NoneType> {
        let step = crate::motion::ProgramAssemblyStep {
            motion: motion.to_owned(),
            from: number(start, "assembly_step start")?,
            to: number(end, "assembly_step end")?,
        };
        state(eval)?.model.borrow_mut().assembly_steps.push(step);
        Ok(NoneType)
    }

    /// States that a named motion runs its whole travel (`start` to `end`, by
    /// default its limits) with at least `clearance` mm to every other part;
    /// 0 allows contact but no collision. `ignore` lists parts and groups that
    /// touch the moving parts by design: they may touch, not collide. `unchecked`
    /// lists those left out of the check. Checked on the exact solids after
    /// every edit; a blocked motion is a `motion_blocked` error.
    fn expect_motion<'v>(
        #[starlark(require = pos)] motion: &str,
        #[starlark(require = named)] start: Option<Value<'v>>,
        #[starlark(require = named)] end: Option<Value<'v>>,
        #[starlark(require = named)] clearance: Option<Value<'v>>,
        #[starlark(require = named)] ignore: Option<Value<'v>>,
        #[starlark(require = named)] unchecked: Option<Value<'v>>,
        #[starlark(require = named)] name: Option<Value<'v>>,
        #[starlark(require = named)] hint: Option<Value<'v>>,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> anyhow::Result<NoneType> {
        let heap = eval.heap();
        let travel = |value: Option<Value<'v>>, what: &str| {
            given(value).map(|value| number(value, what)).transpose()
        };
        let clearance_mm =
            given(clearance).map_or(Ok(0.0), |v| number(v, "expect_motion clearance"))?;
        if !clearance_mm.is_finite() || clearance_mm < 0.0 {
            anyhow::bail!(
                "expect_motion({motion:?}): clearance must be zero or more mm, got {clearance_mm}"
            );
        }
        let listed = |value: Option<Value<'v>>, what: &str| match given(value) {
            None => Ok(BTreeSet::new()),
            Some(value) => items(value, heap, what)?
                .into_iter()
                .map(|part| part_name(part, heap))
                .collect::<anyhow::Result<BTreeSet<_>>>(),
        };
        let condition = crate::motion::MotionCondition {
            name: text(name, "expect_motion name")?
                .unwrap_or_else(|| format!("{motion} runs clear")),
            motion: motion.to_owned(),
            from: travel(start, "expect_motion start")?,
            to: travel(end, "expect_motion end")?,
            clearance_mm,
            ignore: listed(ignore, "expect_motion ignore")?,
            unchecked: listed(unchecked, "expect_motion unchecked")?,
            hint: text(hint, "expect_motion hint")?.unwrap_or_else(|| {
                "Move or resize the part in the way or shorten the travel. A part in ignore= may \
                 touch the moving one, not collide with it; one in unchecked= is left out of the \
                 check, as one that is not really there or gives way."
                    .to_owned()
            }),
        };
        let state = state(eval)?;
        let mut model = state.model.borrow_mut();
        for (list, names) in [
            ("ignore", &condition.ignore),
            ("unchecked", &condition.unchecked),
        ] {
            let known = |name: &String| {
                model.part(name).is_some() || model.groups.iter().any(|group| &group.name == name)
            };
            if let Some(name) = names.iter().find(|name| !known(name)) {
                anyhow::bail!(
                    "expect_motion({motion:?}): {list} names {name:?}, which is no part or group declared above"
                );
            }
        }
        model.motion_conditions.push(condition);
        Ok(NoneType)
    }

    /// Check an auxiliary volume approaching its zero-position working pose.
    fn tool_access<'v>(
        #[starlark(require = pos)] name: &str,
        #[starlark(require = named)] envelope: Option<Value<'v>>,
        #[starlark(require = named)] motion: Option<Value<'v>>,
        #[starlark(require = named)] start: Option<Value<'v>>,
        #[starlark(require = named)] end: Option<Value<'v>>,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> anyhow::Result<NoneType> {
        let heap = eval.heap();
        let parsed = given(motion)
            .map(|v| parse_motion(v, 0.0, heap))
            .transpose()?;
        let access = crate::motion::ProgramToolAccess {
            name: name.to_owned(),
            envelope: given(envelope).map(|v| part_name(v, heap)).transpose()?,
            kind: parsed.map(|(kind, _)| kind),
            limits: parsed.map(|(_, limits)| limits),
            start: given(start)
                .map(|v| number(v, "tool_access start"))
                .transpose()?,
            end: given(end).map_or(Ok(0.0), |v| number(v, "tool_access end"))?,
        };
        state(eval)?.model.borrow_mut().tool_access.push(access);
        Ok(NoneType)
    }

    fn joint<'v>(
        #[starlark(require = pos)] a: Value<'v>,
        #[starlark(require = pos)] b: Value<'v>,
        #[starlark(require = named)] kind: &str,
        #[starlark(require = named)] fasteners: Option<Value<'v>>,
        #[starlark(require = named)] links: Option<Value<'v>>,
        #[starlark(require = named)] fastener: Option<Value<'v>>,
        #[starlark(require = named)] volume: Option<Value<'v>>,
        #[starlark(require = named)] name: Option<Value<'v>>,
        #[starlark(require = named)] max_gap: Option<Value<'v>>,
        #[starlark(require = named)] motion: Option<Value<'v>>,
        #[starlark(require = named)] position: Option<Value<'v>>,
        #[starlark(require = named, default = false)] bearing: bool,
        #[starlark(require = named)] rating: Option<Value<'v>>,
        #[starlark(require = named)] hardware: Option<Value<'v>>,
        #[starlark(require = named)] axis: Option<Value<'v>>,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> anyhow::Result<NoneType> {
        // An empty kind fastened like a screw (review 2026-11-06 P3).
        if kind.trim().is_empty() {
            anyhow::bail!(
                "joint kind is empty; say how the parts join, e.g. kind=\"screw\", or kind=\"none\" for a joint that fastens nothing"
            );
        }
        let heap = eval.heap();
        let rating = parse_rating(rating, heap)?;
        let hardware = parse_hardware(given(hardware), "hardware")?;
        match &rating {
            Some(rating) if rating.load_n.is_some() && !bearing => anyhow::bail!(
                "a rating with load_n applies to a bearing joint; add bearing=True, or rate only tension_n for a connector that holds a part down"
            ),
            Some(rating) if rating.load_n.is_none() && bearing => {
                anyhow::bail!("a bearing joint's rating needs load_n, the load it carries down")
            }
            _ => {}
        }
        let (a, b) = (part_name(a, heap)?, part_name(b, heap)?);
        let name = text(name, "name")?.unwrap_or_else(|| format!("{kind}:{a}+{b}"));
        let state = state(eval)?;
        record_source(eval, &state, &[&a, &b]);
        let mut model = state.model.borrow_mut();
        if let Some(motion) = given(motion) {
            if bearing
                || !hardware.is_empty()
                || [fasteners, fastener, volume, max_gap, links, axis]
                    .into_iter()
                    .any(|v| given(v).is_some())
            {
                anyhow::bail!(
                    "joint {name:?}: motion cannot also specify physical fasteners, links, volume or max_gap; declare physical joints separately"
                );
            }
            let position = given(position).map_or(Ok(0.0), |v| number(v, "position"))?;
            let (kind, limits) = parse_motion(motion, position, heap)?;
            model.motions.push(crate::motion::ProgramMotion {
                name,
                endpoints: [a, b],
                instanced: false,
                kind,
                limits,
                position,
            });
            return Ok(NoneType);
        }
        if given(position).is_some() {
            anyhow::bail!(
                "joint {name:?}: position requires motion=slide(...) or rotate_motion(...)"
            );
        }
        let slide_axis = given(axis)
            .map(|axis| {
                if crate::joint_kind::fastening(kind) != crate::model::JointFastening::Slides {
                    anyhow::bail!(
                        "joint {name:?}: axis= is the travel of a sliding joint kind (see the joint kinds in the program language), not of kind {kind:?}"
                    );
                }
                let axis = numbers::<3>(axis, heap, "axis")?;
                if axis.iter().all(|c| *c == 0.0) || axis.iter().any(|c| !c.is_finite()) {
                    anyhow::bail!("joint {name:?}: axis must be a finite, non-zero (x, y, z)");
                }
                Ok(axis)
            })
            .transpose()?;
        let max_gap = given(max_gap).map_or(Ok(0.0), |gap| number(gap, "max_gap"))?;
        if max_gap < 0.0 {
            anyhow::bail!("max_gap must not be negative");
        }
        if max_gap > ketchup_tolerance::MAX_JOINT_GAP_MM {
            anyhow::bail!(
                "joint {name:?}: max_gap {max_gap} mm is wider than any joint joins across ({} mm); move the parts together, or model the connector between them as a part",
                ketchup_tolerance::MAX_JOINT_GAP_MM
            );
        }
        let fasteners = match given(fasteners) {
            None => Vec::new(),
            Some(list) => iterate(
                list,
                heap,
                format_args!("fasteners must be a list of (x, y, z) points"),
            )?
            .enumerate()
            .map(|(index, point)| numbers::<3>(point, heap, &format!("fasteners[{index}]")))
            .collect::<anyhow::Result<Vec<_>>>()?,
        };
        let volume = given(volume)
            .map(|volume| {
                let corners = iterate(volume, heap, format_args!("volume must be (min, max)"))?
                    .collect::<Vec<_>>();
                let [min, max] = corners.as_slice() else {
                    anyhow::bail!("volume must be (min, max)");
                };
                Ok((
                    numbers::<3>(*min, heap, "volume min")?,
                    numbers::<3>(*max, heap, "volume max")?,
                ))
            })
            .transpose()?;
        for part in [&a, &b] {
            if model.part(part).is_none() {
                anyhow::bail!("joint refers to unknown part {part:?}");
            }
        }
        model.joints.push(Joint {
            name,
            kind: kind.to_owned(),
            parts: [a, b],
            links: parse_links(links, heap)?,
            volume_mm: volume,
            fasteners_mm: fasteners,
            fastener: text(fastener, "fastener")?,
            max_gap_mm: max_gap,
            bearing,
            rating,
            hardware,
            slide_axis,
        });
        Ok(NoneType)
    }
}
