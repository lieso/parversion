use serde::{Deserialize, Serialize};

use crate::prelude::*;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct TranslationNetworkMetadata {
    pub prompts: Vec<Hash>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct TranslationNetwork {
    pub id: ID,
    pub left_lineage: Lineage,
    pub right_lineage: Lineage,
    pub metadata: TranslationNetworkMetadata,
}
