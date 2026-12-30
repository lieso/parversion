use schemars::JsonSchema;
use serde::Deserialize;
use std::sync::{Arc, RwLock};

use crate::prelude::*;
use crate::translation_network::{TranslationNetwork, TranslationNetworkMetadata};
use crate::basis_network::BasisNetwork;
use crate::reasoner::{Capability, Reasoner, ReasonerErrors, ReasonerMetadata};
use super::sampling::sample_random;
use crate::graph_node::GraphNode;
use crate::normal_context::NormalContext;
use crate::basis_node::BasisNode;

#[derive(Debug, Deserialize, JsonSchema)]
pub struct TranslationNetworkResponse {
    /// What a single LEFT instance represents, in one sentence, ignoring RIGHT.
    pub left_entity: String,
    /// What a single RIGHT instance represents, in one sentence, ignoring LEFT.
    pub right_entity: String,
    /// If LEFT and RIGHT match
    pub translatable: bool,
}

pub async fn translation_network<R: Reasoner>(
    reasoner: &R,
    translation_context: Arc<RwLock<TranslationContext>>,
    left: (Arc<RwLock<NormalizationContext>>, Arc<BasisNetwork>),
    right: (Arc<RwLock<NormalizationContext>>, BasisNodeOrNetwork),
) -> Result<(Option<TranslationNetwork>, ReasonerMetadata), Errors> {
    log::trace!("In translation_network");

    let schema = serde_json::to_value(schemars::schema_for!(TranslationNetworkResponse))
        .expect("Failed to serialise TranslationNetworkResponse schema");
    let capability = Capability::Classify;
    let user_prompt = get_user_prompt(
        Arc::clone(&translation_context),
        left.clone(),
        right.clone(),
)?;
    let system_prompt = get_system_prompt(reasoner).await?;

    log::debug!("");
    log::debug!("╔═══════════════════════════════════════════════════════════════╗");
    log::debug!("║                                                               ║");
    log::debug!("║                   TRANSLATION NETWORK                         ║");
    log::debug!("║                                                               ║");
    log::debug!("╚═══════════════════════════════════════════════════════════════╝");
    log::debug!("");
    log::debug!("  Capability : {:?}", capability);
    log::debug!("");
    log::debug!("┌─── SYSTEM PROMPT ─────────────────────────────────────────────┐");
    log::debug!("{}", system_prompt);
    log::debug!("└───────────────────────────────────────────────────────────────┘");
    log::debug!("");
    log::debug!("┌─── USER PROMPT ───────────────────────────────────────────────┐");
    log::debug!("{}", user_prompt);
    log::debug!("└───────────────────────────────────────────────────────────────┘");
    log::debug!("");
    log::debug!("┌─── SCHEMA ────────────────────────────────────────────────────┐");
    log::debug!(
        "{}",
        serde_json::to_string_pretty(&schema).unwrap_or_default()
    );
    log::debug!("└───────────────────────────────────────────────────────────────┘");
    log::debug!("");

    let (result, metadata) = reasoner
        .execute::<TranslationNetworkResponse>(&capability, &system_prompt, &user_prompt, schema)
        .await?;

    let reasoner_metadata = ReasonerMetadata {
        tokens: metadata.input_tokens + metadata.output_tokens,
        prompts: vec![metadata.prompt_hash.clone()],
        cost: metadata.cost.unwrap_or(0.0),
    };

    if result.translatable {
        let translation_network = TranslationNetwork {
            id: ID::new(),
            left_lineage: left.1.lineage.clone(),
            right_lineage: match right.1 {
                BasisNodeOrNetwork::BasisNode(ref basis_node) => basis_node.lineage.clone(),
                BasisNodeOrNetwork::BasisNetwork(ref basis_network) => basis_network.lineage.clone()
            },
            metadata: TranslationNetworkMetadata {
                prompts: vec![metadata.prompt_hash.clone()],
            }
        };

        Ok((Some(translation_network), reasoner_metadata))
    } else {
        Ok((None, reasoner_metadata))
    }
}

async fn get_system_prompt<R: Reasoner>(reasoner: &R) -> Result<String, Errors> {
    reasoner
        .prompts()
        .get("", "translation_network")
        .await?
        .ok_or_else(|| {
            ReasonerErrors::UnavailableSystemPrompt(
                "Expected a translation_network.txt system prompt in prompts directory".to_string(),
            )
            .into()
        })
}

fn get_user_prompt(
    translation_context: Arc<RwLock<TranslationContext>>,
    left: (Arc<RwLock<NormalizationContext>>, Arc<BasisNetwork>),
    right: (Arc<RwLock<NormalizationContext>>, BasisNodeOrNetwork),
) -> Result<String, Errors> {
    let (left_normalization_context, left_network) = left;
    let (right_normalization_context, right_node_or_network) = right;

    let left_context_string = make_network_context(
        Arc::clone(&left_normalization_context),
        Arc::clone(&left_network)
    )?;

    let right_context_string: String = {
        match right_node_or_network {
            BasisNodeOrNetwork::BasisNode(ref basis_node) => {
                make_node_context(
                    Arc::clone(&right_normalization_context),
                    basis_node.clone(),
                )?
            }
            BasisNodeOrNetwork::BasisNetwork(ref basis_network) => {
                make_network_context(
                    Arc::clone(&right_normalization_context),
                    Arc::clone(&basis_network)
                )?
            }
        }
    };

    if right_context_string.is_empty() {
        return Err(ReasonerErrors::UserPromptError("Blank context string for RIGHT translation network".to_string()).into())
    }

    // TODO: enforce limit on size of RIGHT
    // TODO more context for LEFT

    Ok(format!(r##"
[LEFT]
{}

[RIGHT]
{}
"##, left_context_string, right_context_string
    ))

}

fn make_network_context(
    normalization_context: Arc<RwLock<NormalizationContext>>,
    network: Arc<BasisNetwork>,
) -> Result<String, Errors> {
    let parent = Arc::new(RwLock::new(GraphNode::detached()));
    let normal_meta_context = network.apply(Arc::clone(&normalization_context), parent, None)?;

    let sample_size = read_lock!(normalization_context).context_sample_size;
    let children = read_lock!(normal_meta_context.graph_root).children.clone();
    let sample = sample_random(children, sample_size);

    sample.iter().try_fold(String::new(), |acc, child| {
        let id = read_lock!(child).id.clone();
        let normal_context = normal_meta_context.contexts_lookup.get(&id).cloned().ok_or_else(|| {
            Errors::DeficientNormalizationContextError(format!(
                "No normal context found for graph node {}", id.to_string()
            ))
        })?;

        let context_string = normal_context
            .generate_context_string_translation_network(
                Arc::clone(&normalization_context),
                &normal_meta_context
            )?;

        Ok::<String, Errors>(if acc.is_empty() {
            context_string
        } else {
            format!("{}\n\n---SNIPPET SEPARATOR---\n\n{}", acc, context_string)
        })
    })
}

fn make_node_context(
    normalization_context: Arc<RwLock<NormalizationContext>>,
    basis_node: Arc<BasisNode>,
) -> Result<String, Errors> {
    let basis_node_contexts = {
        let lock = read_lock!(normalization_context);
        lock.basis_node_contexts.clone().ok_or_else(|| {
            Errors::DeficientNormalizationContextError(
                "Basis node contexts not provided in meta context".to_string(),
            )
        })?
    };
    let contexts: Vec<Arc<Context>> = basis_node_contexts.get(&basis_node.id).unwrap().to_vec();
    let contexts = sample_random(
        contexts.to_vec(),
        read_lock!(normalization_context).context_sample_size,
    );

    contexts.iter().try_fold(String::new(), |acc, context| {
        let context_string = context.generate_context_string_node_relationship(
            Arc::clone(&normalization_context),
            basis_node.clone(),
        )?;

        Ok::<String, Errors>(if acc.is_empty() {
            context_string
        } else {
            format!("{}\n\n---SNIPPET SEPARATOR---\n\n{}", acc, context_string)
        })
    })
}
