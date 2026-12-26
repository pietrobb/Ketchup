//! Bracing a program declares where the geometry cannot show it: the edge of
//! a load-path member a brace holds, and sheets that are one anchored stiff plane
//! (review 2026-11-08 PG-240); whose own weight loads the members; the building
//! site their snow comes from and the thermal check of a build-up (§5.3).
use super::*;

/// The least spacing `brace()` takes, in mm.
const MIN_SPACING_MM: f64 = 10.0;

/// A part's attribute `key` given as `value`, none when it is given as None,
/// the statics' own checked: a `length_axis` naming no local axis was dropped
/// without a word, the part's longest axis taken instead (review 2026-11-09
/// PG-305).
pub(super) fn attribute(
    key: String,
    value: Option<String>,
) -> anyhow::Result<Option<(String, String)>> {
    let Some(value) = value else {
        return Ok(None);
    };
    if key == crate::model::LENGTH_AXIS
        && !matches!(value.as_str(), "x" | "y" | "z" | "X" | "Y" | "Z")
    {
        anyhow::bail!(
            "attribute {key:?} must name a local axis, \"x\", \"y\" or \"z\", got {value:?}"
        );
    }
    Ok(Some((key, value)))
}

#[starlark_module]
pub(super) fn builtins(builder: &mut GlobalsBuilder) {
    /// How heavy a material is: kg per m³ of a part, or kg per m² of its
    /// largest face (a roofing layer modelled as one slab), with a source.
    fn material_weight<'v>(
        #[starlark(require = pos)] material: &str,
        #[starlark(require = named)] source: &str,
        #[starlark(require = named)] kg_m3: Option<Value<'v>>,
        #[starlark(require = named)] kg_m2: Option<Value<'v>>,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> anyhow::Result<NoneType> {
        let positive = |value: Option<Value<'v>>, what: &str| {
            given(value)
                .map(|value| {
                    let number = number(value, what)?;
                    if !number.is_finite() || number <= 0.0 {
                        anyhow::bail!("material_weight({material:?}): {what} must be positive");
                    }
                    Ok(number)
                })
                .transpose()
        };
        let weight = crate::loads::MaterialWeight {
            kg_m3: positive(kg_m3, "kg_m3")?,
            kg_m2: positive(kg_m2, "kg_m2")?,
            source: source.trim().to_owned(),
        };
        if weight.kg_m3.is_some() == weight.kg_m2.is_some() {
            anyhow::bail!("material_weight({material:?}): give exactly one of kg_m3 and kg_m2");
        }
        if weight.source.is_empty() {
            anyhow::bail!("material_weight({material:?}): name the source of the weight");
        }
        state(eval)?
            .model
            .borrow_mut()
            .material_weights
            .insert(material.to_owned(), weight);
        Ok(NoneType)
    }

    /// Parts with one of these tags load the members with their own weight.
    fn weight_scope<'v>(
        #[starlark(require = pos)] tags: Value<'v>,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> anyhow::Result<NoneType> {
        let tags = tag_names(tags, eval.heap())?;
        state(eval)?.model.borrow_mut().weight_scope.extend(tags);
        Ok(NoneType)
    }

    /// The own weight of the members and what rests on them with one of these tags
    /// (without tags: of all) that weight_scope() does not cover is
    /// left out on purpose, or is in a declared load: `reason` says which.
    fn weight_left_out<'v>(
        #[starlark(require = pos)] tags: Option<Value<'v>>,
        #[starlark(require = named)] reason: &str,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> anyhow::Result<NoneType> {
        let tags = given(tags)
            .map(|tags| tag_names(tags, eval.heap()))
            .transpose()?;
        let reason = reason.trim().to_owned();
        if tags.as_ref().is_some_and(BTreeSet::is_empty) {
            anyhow::bail!(
                "weight_left_out(): name at least one tag, or none at all for every part"
            );
        }
        if reason.is_empty() {
            anyhow::bail!("weight_left_out(): say why in reason=, or which load it is in");
        }
        state(eval)?
            .model
            .borrow_mut()
            .weights_left_out
            .push(crate::loads::WeightLeftOut { tags, reason });
        Ok(NoneType)
    }

    /// Declares that the parts (or tags) `by` hold the `edge` ("top" or
    /// "bottom") of the load-path `members` sideways, every `spacing` mm along
    /// where each touches a member, or at the joint's fasteners there. A brace
    /// still has to be fastened to the member and anchored: grounded, fastened
    /// to a grounded part, or a sheet of an anchored diaphragm().
    fn brace<'v>(
        #[starlark(require = pos)] members: Value<'v>,
        #[starlark(require = named)] by: Value<'v>,
        #[starlark(require = named)] edge: &str,
        #[starlark(require = named)] spacing: Option<Value<'v>>,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> anyhow::Result<NoneType> {
        let heap = eval.heap();
        if !matches!(edge, "top" | "bottom") {
            anyhow::bail!("brace(): edge must be \"top\" or \"bottom\", got {edge:?}");
        }
        let spacing_mm = given(spacing)
            .map(|value| number(value, "spacing"))
            .transpose()?;
        // A spacing of 0.0001 mm placed billions of points and brought the
        // process down (review 2026-11-09 PG-307); no fastening is that close.
        if let Some(value) = spacing_mm
            && !(value.is_finite() && value >= MIN_SPACING_MM)
        {
            anyhow::bail!("brace(): spacing must be at least {MIN_SPACING_MM} mm, got {value}");
        }
        let brace = crate::loads::DeclaredBrace {
            members: tag_names(members, heap)?.into_iter().collect(),
            by: tag_names(by, heap)?.into_iter().collect(),
            edge: edge.to_owned(),
            spacing_mm,
        };
        if brace.members.is_empty() || brace.by.is_empty() {
            anyhow::bail!("brace(): name at least one member and one brace");
        }
        state(eval)?.model.borrow_mut().declared_braces.push(brace);
        Ok(NoneType)
    }

    /// Declares the parts (or tags) `sheets` one stiff plane anchored to the
    /// grounded parts `anchored_to`: each sheet then holds the load-path
    /// members it is fastened to on the edge it lies on, when every anchor is
    /// declared grounded and fastened to one of the sheets.
    fn diaphragm<'v>(
        #[starlark(require = pos)] sheets: Value<'v>,
        #[starlark(require = named)] anchored_to: Value<'v>,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> anyhow::Result<NoneType> {
        let heap = eval.heap();
        let diaphragm = crate::loads::Diaphragm {
            sheets: tag_names(sheets, heap)?.into_iter().collect(),
            anchored_to: tag_names(anchored_to, heap)?.into_iter().collect(),
        };
        if diaphragm.sheets.is_empty() || diaphragm.anchored_to.is_empty() {
            anyhow::bail!("diaphragm(): name at least one sheet and one anchor");
        }
        state(eval)?.model.borrow_mut().diaphragms.push(diaphragm);
        Ok(NoneType)
    }

    /// The building site: country "SK" or "CZ", municipality, altitude in m, and
    /// the snow zone of the national annex map or s_k read off it (with its
    /// source). Returns struct(country, sk, source, altitude); sk is None when
    /// the annex gives no value for the inputs. The design basis names the site.
    fn site<'v>(
        country: &str,
        #[starlark(require = named)] municipality: Option<Value<'v>>,
        #[starlark(require = named)] altitude: Option<Value<'v>>,
        #[starlark(require = named)] snow_zone: Option<Value<'v>>,
        #[starlark(require = named)] sk: Option<Value<'v>>,
        #[starlark(require = named)] source: Option<Value<'v>>,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> anyhow::Result<Value<'v>> {
        let snow_zone = given(snow_zone)
            .map(|zone| match zone.unpack_i32() {
                Some(n) => Ok(n.to_string()),
                None => zone.unpack_str().map(ToOwned::to_owned).ok_or_else(|| {
                    anyhow::anyhow!(
                        "site(): snow_zone must be a string or a number, got {}",
                        zone.get_type()
                    )
                }),
            })
            .transpose()?;
        let site = crate::site::Site::resolve(crate::site::SiteInput {
            country,
            municipality: text(municipality, "site municipality")?,
            altitude_m: given(altitude).map(|v| number(v, "altitude")).transpose()?,
            snow_zone,
            sk: given(sk).map(|v| number(v, "sk")).transpose()?,
            source: text(source, "site source")?,
        })?;
        let heap = eval.heap();
        let state = state(eval)?;
        let mut model = state.model.borrow_mut();
        if model.site.is_some() {
            anyhow::bail!("site(): a program has one site; it is already given");
        }
        let value = heap.alloc(AllocStruct([
            ("country", heap.alloc(site.country.as_str())),
            (
                "sk",
                site.sk_kn_m2
                    .map_or_else(Value::new_none, |sk| heap.alloc(sk)),
            ),
            ("source", heap.alloc(site.source.as_str())),
            (
                "altitude",
                site.altitude_m
                    .map_or_else(Value::new_none, |a| heap.alloc(a)),
            ),
        ]));
        model.site = Some(site);
        Ok(value)
    }

    /// The thermal check of a build-up (`layers` as buildup() takes them,
    /// inside first, each with "lambda" or "r", and "mu" or "sd"; a framed
    /// layer's "infill_lambda", "infill_mu") separating `element` from the
    /// outside, to the national standard of the site's country. Returns
    /// struct(u, r), None when a layer has no lambda; the report's thermal
    /// section checks U, the inner surface and condensation.
    fn thermal_check<'v>(
        #[starlark(require = pos)] name: &str,
        #[starlark(require = named)] layers: Value<'v>,
        #[starlark(require = named)] element: &str,
        #[starlark(require = named)] theta_e: Option<Value<'v>>,
        #[starlark(require = named)] theta_i: Option<Value<'v>>,
        #[starlark(require = named)] phi_i: Option<Value<'v>>,
        #[starlark(require = named)] phi_e: Option<Value<'v>>,
        #[starlark(require = named)] monthly_climate: Option<Value<'v>>,
        eval: &mut Evaluator<'v, '_, '_>,
    ) -> anyhow::Result<Value<'v>> {
        let heap = eval.heap();
        if !crate::thermal::ELEMENTS.contains(&element) {
            anyhow::bail!(
                "thermal_check({name:?}): element must be one of {:?}, got {element:?}",
                crate::thermal::ELEMENTS
            );
        }
        let within = |value: Option<Value<'v>>,
                      what: &str,
                      range: std::ops::RangeInclusive<f64>| {
            let Some(value) = given(value) else {
                return Ok(None);
            };
            let value = number(value, what)?;
            if !range.contains(&value) {
                anyhow::bail!("thermal_check({name:?}): {what} must lie in {range:?}, got {value}");
            }
            Ok(Some(value))
        };
        let buildup = crate::thermal::Buildup {
            name: name.to_owned(),
            element: element.to_owned(),
            layers: thermal_layers(name, element, layers, heap)?,
            theta_e: within(theta_e, "theta_e", -40.0..=10.0)?,
            theta_i: within(theta_i, "theta_i", 5.0..=30.0)?,
            phi_i: within(phi_i, "phi_i", 1.0..=95.0)?,
            phi_e: within(phi_e, "phi_e", 1.0..=100.0)?,
            monthly_climate: given(monthly_climate)
                .map(|rows| climate_months(name, rows, heap))
                .transpose()?,
        };
        let value = crate::thermal::u_and_r(&buildup);
        let state = state(eval)?;
        let mut model = state.model.borrow_mut();
        if model.thermal.iter().any(|b| b.name == name) {
            anyhow::bail!("thermal_check({name:?}): a build-up of that name is checked already");
        }
        model.thermal.push(buildup);
        let (u, r) = value.map_or((Value::new_none(), Value::new_none()), |(u, r)| {
            (heap.alloc(u), heap.alloc(r))
        });
        Ok(heap.alloc(AllocStruct([("u", u), ("r", r)])))
    }
}

fn climate_months<'v>(
    name: &str,
    rows: Value<'v>,
    heap: &'v Heap,
) -> anyhow::Result<[crate::thermal::ClimateMonth; 12]> {
    let input = format!("thermal_check({name:?}): monthly_climate");
    let rows = iterate(
        rows,
        heap,
        format_args!("{input} must be a list of 12 months"),
    )?;
    let mut months = Vec::with_capacity(12);
    for (month, row) in (1_u8..).zip(rows) {
        anyhow::ensure!(month <= 12, "{input} requires exactly 12 months");
        let at = format!("{input} month {month}");
        let dict =
            DictRef::from_value(row).ok_or_else(|| anyhow::anyhow!("{at} must be a dict"))?;
        anyhow::ensure!(
            dict.get_str("month").and_then(|v| v.unpack_i32()) == Some(i32::from(month)),
            "{at} expected in calendar order"
        );
        let read = |key: &str| {
            let value =
                given(dict.get_str(key)).ok_or_else(|| anyhow::anyhow!("{at} needs {key}"))?;
            number(value, &format!("{at} {key}"))
        };
        let humidity = |key: &str| -> anyhow::Result<f64> {
            let value = read(key)?;
            anyhow::ensure!(
                (0.0..=100.0).contains(&value),
                "{at} {key} must be 0..100 %, got {value}"
            );
            Ok(value)
        };
        months.push(crate::thermal::ClimateMonth {
            month,
            theta_i: read("theta_i")?,
            theta_e: read("theta_e")?,
            phi_i: humidity("phi_i")?,
            phi_e: humidity("phi_e")?,
        });
    }
    months.try_into().map_err(|months: Vec<_>| {
        anyhow::anyhow!("{input} requires exactly 12 months, got {}", months.len())
    })
}

/// The layers of `thermal_check()` from buildup()'s layer dicts.
fn thermal_layers<'v>(
    name: &str,
    element: &str,
    layers: Value<'v>,
    heap: &'v Heap,
) -> anyhow::Result<Vec<crate::thermal::Layer>> {
    let layers = items(layers, heap, "thermal_check layers")?;
    if layers.is_empty() {
        anyhow::bail!("thermal_check({name:?}): give at least one layer");
    }
    layers
        .into_iter()
        .enumerate()
        .map(|(index, layer)| {
            let dict = DictRef::from_value(layer).ok_or_else(|| {
                anyhow::anyhow!("thermal_check({name:?}): layer {index} must be a dict")
            })?;
            let label = dict
                .get_str("name")
                .and_then(|v| v.unpack_str().map(ToOwned::to_owned))
                .unwrap_or_else(|| format!("{index}"));
            let read = |key: &str| given(dict.get_str(key)).map(|v| number(v, key)).transpose();
            let ventilated = given(dict.get_str("ventilated")).is_some_and(|v| v.to_bool());
            crate::thermal::layer(name, element, label, ventilated, read)
        })
        .collect()
}
