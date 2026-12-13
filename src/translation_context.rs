use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use crate::normal_context::NormalContext;
use crate::normal_meta_context::NormalMetaContext;
use crate::prelude::*;
use crate::translation_node::TranslationNode;
use crate::translation_network::TranslationNetwork;

pub struct TranslationContext {
    pub source: Vec<Arc<RwLock<NormalizationContext>>>,
    pub target: Vec<Arc<RwLock<NormalizationContext>>>,
    pub translation_networks: Option<HashMap<TranslationNetworkID, Arc<TranslationNetwork>>>,
    pub translation_nodes: Option<HashMap<TranslationNodeID, Arc<TranslationNode>>>,
    pub translation_nodes_lookup: Option<HashMap<Lineage, Arc<TranslationNode>>>,
    pub target_node_lookup: Option<HashMap<Lineage, Vec<Arc<NormalContext>>>>,
    pub translated: Option<NormalMetaContext>,
}

impl TranslationContext {
    pub fn new(
        source: Vec<Arc<RwLock<NormalizationContext>>>,
        target: Vec<Arc<RwLock<NormalizationContext>>>,
    ) -> Self {
        Self {
            source,
            target,
            translation_networks: None,
            translation_nodes: None,
            translation_nodes_lookup: None,
            target_node_lookup: None,
            translated: None,
        }
    }

    pub fn update_translation_networks(
        &mut self,
        translation_networks: HashMap<TranslationNetworkID, Arc<TranslationNetwork>>
    ) {
        self.translation_networks = Some(translation_networks);
    }

    pub fn update_translation_nodes(
        &mut self,
        translation_nodes: HashMap<TranslationNodeID, Arc<TranslationNode>>,
        lookup: HashMap<Lineage, Arc<TranslationNode>>,
        target_lookup: HashMap<Lineage, Vec<Arc<NormalContext>>>,
    ) {
        self.translation_nodes = Some(translation_nodes);
        self.translation_nodes_lookup = Some(lookup);
        self.target_node_lookup = Some(target_lookup);
    }

    pub fn update_translated_graph(&mut self, translated: NormalMetaContext) {
        self.translated = Some(translated);
    }

    pub fn get_context_sample_size(&self) -> usize {
        self.source
            .iter()
            .chain(self.target.iter())
            .map(|normalization_context| read_lock!(normalization_context).context_sample_size)
            .max()
            .unwrap()
    }
}
