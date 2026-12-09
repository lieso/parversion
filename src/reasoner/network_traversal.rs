use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, RwLock};

use super::sampling::sample_random;
use crate::basis_network::BasisNetwork;
use crate::graph_node::Graph;
use crate::prelude::*;
use crate::reasoner::{get_system_prompt, Capability, PromptName, Reasoner, ReasonerMetadata};
use crate::traversal::{Traversal, TraversalKind, TraversalMetadata};
use crate::xpath::{Diagnostics as XPathDiagnostics, XPath, Variables};

pub async fn network_traversal<R: Reasoner>(
    reasoner: &R,
    normalization_context: Arc<RwLock<NormalizationContext>>,
    left: Arc<BasisNetwork>,
    right: Arc<BasisNetwork>,
) -> Result<(Traversal, ReasonerMetadata), Errors> {
    log::trace!("In traversal");

    unimplemented!()
}
