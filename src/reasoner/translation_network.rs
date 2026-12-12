use schemars::JsonSchema;
use serde::Deserialize;
use std::sync::{Arc, RwLock};

use crate::prelude::*;
use crate::translation_network::TranslationNetwork;
use crate::basis_network::BasisNetwork;
use crate::reasoner::{Capability, Reasoner, ReasonerErrors, ReasonerMetadata};

pub async fn translation_network<R: Reasoner>(
    reasoner: &R,
    translation_context: Arc<RwLock<TranslationContext>>,
    left: Arc<BasisNetwork>,
    right: BasisNodeOrNetwork,
) -> Result<(Option<TranslationNetwork>, ReasonerMetadata), Errors> {
    unimplemented!()
}
