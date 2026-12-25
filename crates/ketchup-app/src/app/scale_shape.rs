//! The Scale features a Scale writes into the shapes of the parts it grows.
use crate::refusal::Refuse;
use crate::*;

impl KetchupApp {
    /// The features that grow what `applies` picks. In an open component a part cannot be made
    /// unique, so there every copy of its shape grows with it.
    pub(crate) fn scale_batch(
        &self,
        snapshot: &Snapshot,
        applies: &dyn Fn(&InstancePath) -> bool,
        centre_mm: Vec3,
        factors: [f64; 3],
    ) -> Result<CommandBatch, Rejection> {
        let copies_follow = !self.component_is_closed();
        let catalog = &self.catalog;
        scale_feature_batch(
            snapshot,
            applies,
            centre_mm,
            factors,
            catalog,
            copies_follow,
        )
    }

    /// Says that `shapes` were scaled by `factors`, and how many copies changed with them.
    pub(crate) fn say_scaled(&mut self, factors: [f64; 3], shapes: &BTreeSet<DefinitionId>) {
        self.status_key = "status-object-scaled";
        self.digest = self.catalog.format(
            "digest-scale-committed",
            &self.scale_digest_arguments(factors),
        );
        self.note_changed_copies_of(shapes);
    }
}

/// The shapes `batch` scales.
pub(crate) fn scaled_shapes(batch: &CommandBatch) -> BTreeSet<DefinitionId> {
    let commands = batch.commands().iter();
    commands
        .filter_map(|command| match command {
            CanonicalCommand::CreateFeature { definition_id, .. } => Some(*definition_id),
            _ => None,
        })
        .collect()
}

/// The Scale features that grow every visible part `applies` picks about
/// `centre_mm` by the world `factors`, one per axis. Each part stretches
/// its own definition along that definition's axes, so its placement still
/// only moves and turns it. Refuses a part whose
/// definition other copies share unless `copies_follow`, a component, a part without an exact solid,
/// a tapped thread, a stretch the part's axes cannot carry (a shear), and a
/// placement that already scales.
fn scale_feature_batch(
    snapshot: &Snapshot,
    applies: &dyn Fn(&InstancePath) -> bool,
    centre_mm: Vec3,
    world: [f64; 3],
    catalog: &LocaleCatalog,
    copies_follow: bool,
) -> Result<CommandBatch, Rejection> {
    use ketchup_model::exact_product::{
        ExactProductError, exact_body_terminal_features, producer_exact_graph,
    };
    if !world
        .iter()
        .all(|factor| factor.is_finite() && *factor > 0.0)
    {
        return Err(catalog.refusal("digest-scale-invalid-factor"));
    }
    let change = world
        .iter()
        .map(|factor| (factor - 1.0).abs())
        .fold(0.0, f64::max);
    let snap = |value: f64| {
        world
            .into_iter()
            .chain([1.0])
            .find(|exact| (value - exact).abs() <= ROUNDING * exact)
            .unwrap_or(value)
    };
    let mut next_id = snapshot
        .features()
        .map(|feature| feature.id().0)
        .max()
        .unwrap_or(0);
    let mut commands = Vec::new();
    let mut scaled = BTreeSet::new();
    for part in snapshot.scene_query() {
        if !applies(&part.instance_path) {
            continue;
        }
        let definition = snapshot
            .definition(part.definition_id)
            .ok_or_else(|| catalog.refusal("digest-scale-start-missed"))?;
        if !definition.local_occurrence_ids().is_empty() {
            return Err(catalog.refusal("digest-scale-refused-component"));
        }
        if part.shared_occurrence_count > 1 && !copies_follow {
            return Err(catalog.refusal("digest-scale-refused-shared"));
        }
        if !scaled.insert(part.definition_id) {
            return Err(catalog.refusal("digest-scale-refused-shared-twice"));
        }
        // A modelled bolt's thread is cut before the Scale, which would stretch it too.
        let threaded = |id: FeatureId| {
            snapshot
                .feature(id)
                .is_some_and(|feature| feature.definition_id() == part.definition_id)
        };
        if snapshot.hole_threads().any(|(id, _)| threaded(id))
            || snapshot.shaft_threads().any(|(id, _)| threaded(id))
        {
            return Err(catalog.refusal("digest-scale-refused-thread"));
        }
        if snapshot.features().any(|feature| {
            feature.definition_id() == part.definition_id
                && matches!(feature.kind(), FeatureKind::SheetMetal(_))
        }) {
            return Err(catalog.refusal("digest-scale-refused-sheet-metal"));
        }
        if !part.transform.is_rigid() {
            return Err(catalog.refusal("digest-scale-refused-placement"));
        }
        // Definition coordinates y map to the world as R y + t: the world
        // stretch S about p is R^T S R about R^T (p - t) in the definition,
        // and only a diagonal R^T S R stretches along its own axes.
        let m = part.transform.matrix();
        let r = |row: usize, column: usize| m[row * 4 + column];
        let mut factors = [1.0; 3];
        for (i, local) in factors.iter_mut().enumerate() {
            for j in 0..3 {
                let value: f64 = (0..3).map(|k| r(k, i) * world[k] * r(k, j)).sum();
                if i == j {
                    *local = snap(value);
                } else if change > 0.0 && value.abs() > APPROXIMATION * change {
                    return Err(catalog.refusal("digest-scale-refused-shear"));
                }
            }
        }
        let offset = [
            centre_mm.x - r(0, 3),
            centre_mm.y - r(1, 3),
            centre_mm.z - r(2, 3),
        ];
        let origin_mm = std::array::from_fn(|i| (0..3).map(|k| r(k, i) * offset[k]).sum());
        // A definition whose features end in no solid has nothing to stretch.
        let no_solid = |cause: ExactProductError| {
            (catalog.refusal("digest-scale-refused-no-solid")).caused_by(cause)
        };
        let bodies =
            exact_body_terminal_features(snapshot, part.definition_id).map_err(no_solid)?;
        if bodies.is_empty() {
            return Err(catalog.refusal("digest-scale-refused-no-solid"));
        }
        for target in bodies.values() {
            producer_exact_graph(snapshot, part.definition_id, *target).map_err(no_solid)?;
        }
        for target in bodies.into_values() {
            next_id += 1;
            commands.push(CanonicalCommand::CreateFeature {
                id: FeatureId(next_id),
                definition_id: part.definition_id,
                name: catalog.text("model-scale-feature"),
                kind: FeatureKind::Scale {
                    target,
                    origin_mm,
                    factors,
                },
            });
        }
    }
    if commands.is_empty() {
        return Err(catalog.refusal("digest-scale-start-missed"));
    }
    Ok(CommandBatch::new(commands))
}
