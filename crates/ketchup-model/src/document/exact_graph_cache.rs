use super::*;

/// Exact B-Rep graphs, the feature dependency graph and the persisted encoding of
/// one immutable product model. Cached per immutable revision; clones start empty,
/// as with [`DigestCache`].
#[derive(Default)]
pub(crate) struct ExactGraphCache {
    pub(crate) graphs: std::sync::Mutex<ExactGraphsByProducer>,
    pub(crate) dependencies: OnceLock<Result<Arc<FeatureDependencyGraph>, CanonicalError>>,
    /// Snapshot encodings with their SHA-256, by revision id: revisions share products.
    pub(crate) encoded: std::sync::Mutex<BTreeMap<u64, Arc<EncodedSnapshot>>>,
    /// Graphs of the revision before a view-only change, rebased to this revision
    /// on first use instead of compiled again.
    pub(crate) inherited:
        std::sync::Mutex<BTreeMap<(DefinitionId, FeatureId), Arc<ExactBRepGraph>>>,
}

pub(crate) struct EncodedSnapshot {
    pub(crate) bytes: Vec<u8>,
    pub(crate) sha256: [u8; 32],
    /// Content-defined chunks of `bytes`, made on the first history save.
    pub(crate) chunks: OnceLock<Vec<crate::persistence::history_chunks::Chunk>>,
}
type ExactGraphsByProducer = BTreeMap<(u64, DefinitionId, FeatureId), Option<Arc<ExactBRepGraph>>>;

impl Clone for ExactGraphCache {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl ExactGraphCache {
    /// The graphs for a product whose features are the same `Arc`s as this one's.
    /// The encoding is not carried: it covers the whole product.
    pub(crate) fn carried_over(&self) -> Self {
        Self {
            graphs: std::sync::Mutex::new(
                self.graphs
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .clone(),
            ),
            dependencies: self.dependencies.clone(),
            encoded: std::sync::Mutex::default(),
            inherited: std::sync::Mutex::new(
                self.inherited
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .clone(),
            ),
        }
    }

    /// Offers the graphs `previous` compiled, and those it inherited itself, for a
    /// product whose exact inputs are unchanged.
    pub(crate) fn inherit_graphs(&mut self, previous: &Self) {
        let inherited = self
            .inherited
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Ok(earlier) = previous.inherited.lock() {
            inherited.extend(earlier.iter().map(|(key, graph)| (*key, Arc::clone(graph))));
        }
        if let Ok(graphs) = previous.graphs.lock() {
            inherited.extend(graphs.iter().filter_map(
                |((_, definition_id, feature_id), graph)| {
                    Some(((*definition_id, *feature_id), Arc::clone(graph.as_ref()?)))
                },
            ));
        }
    }
}
