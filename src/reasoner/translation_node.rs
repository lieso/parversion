use futures::future::try_join_all;
use schemars::JsonSchema;
use serde::Deserialize;
use std::sync::{Arc, RwLock};

use super::sampling::sample_random;
use crate::normal_context::NormalContext;
use crate::prelude::*;
use crate::reasoner::{Capability, Reasoner, ReasonerErrors, ReasonerMetadata};
use crate::transformation::Transformation;
use crate::translation_node::TranslationNode;
use crate::translation_network::TranslationNetwork;
use crate::basis_node::BasisNode;
use crate::basis_network::BasisNetwork;

#[derive(Deserialize, JsonSchema)]
pub struct TranslationNodeResponse {
    /// One or two sentences comparing the LEFT property with the RIGHT candidates considered
    pub reasoning: String,
    /// A NODE ID copied exactly from [RIGHT], or null if no RIGHT field matches
    pub right_node_id: Option<String>,
    /// The key of the matching RIGHT node, or null if no RIGHT field matches
    pub right_field: Option<String>,
}

pub async fn translation_node<R: Reasoner>(
    reasoner: &R,
    translation_context: Arc<RwLock<TranslationContext>>,
    translation_network: Arc<TranslationNetwork>,
    basis_node: Arc<BasisNode>
) -> Result<(Option<TranslationNode>, ReasonerMetadata), Errors> {
    log::trace!("In translation_node");

    let schema = serde_json::to_value(schemars::schema_for!(TranslationNodeResponse))
        .expect("Failed to serialise TranslationNodeResponse schema");
    let capability = Capability::Classify;
    let user_prompt = get_user_prompt(
        Arc::clone(&translation_context),
        translation_network,
        basis_node,
    )?;
    let system_prompt = get_system_prompt(reasoner).await?;

    log::debug!("");
    log::debug!("╔═══════════════════════════════════════════════════════════════╗");
    log::debug!("║                                                               ║");
    log::debug!("║                   TRANSLATION NODE                            ║");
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
        .execute::<TranslationNodeResponse>(&capability, &system_prompt, &user_prompt, schema)
        .await?;

    let mut total_tokens: u32 = metadata.input_tokens + metadata.output_tokens;
    let mut total_cost: f64 = metadata.cost.unwrap_or(0.0);
    let mut total_prompts = vec![metadata.prompt_hash.clone()];

    let Some(right_node_id) = result.right_node_id else {
        log::info!("Nodes did not match");

        let reasoner_metadata = ReasonerMetadata {
            tokens: metadata.input_tokens + metadata.output_tokens,
            prompts: vec![metadata.prompt_hash.clone()],
            cost: metadata.cost.unwrap_or(0.0),
        };

        return Ok((None, reasoner_metadata));
    };

    unimplemented!()



    //let mut futures = Vec::new();

    //for response_match in result.matches {
    //    let cloned_translation_context = Arc::clone(&translation_context);
    //    let cloned_left_contexts = left_contexts.clone();
    //    let cloned_right_contexts = right_contexts.clone();

    //    futures.push(async move {
    //        reasoner
    //            .translation(
    //                cloned_translation_context,
    //                response_match.left_field,
    //                cloned_left_contexts,
    //                response_match.right_field,
    //                cloned_right_contexts,
    //            )
    //            .await
    //    });
    //}

    //let results = try_join_all(futures).await?;

    //let mut transformations: Vec<Transformation> = Vec::new();

    //for result in results {
    //    let (transformation, metadata) = result;

    //    total_tokens += metadata.tokens;
    //    total_cost += metadata.cost;
    //    total_prompts.extend(metadata.prompts);

    //    transformations.push(transformation);
    //}

    //let reasoner_metadata = ReasonerMetadata {
    //    tokens: total_tokens,
    //    prompts: total_prompts,
    //    cost: total_cost,
    //};

    //if transformations.is_empty() {
    //    Ok((None, reasoner_metadata))
    //} else {
    //    let translation_node = TranslationNode {
    //        id: ID::new(),
    //        left_lineage: left_lineage.clone(),
    //        right_lineage: right_lineage.clone(),
    //        transformations,
    //    };

    //    Ok((Some(translation_node), reasoner_metadata))
    //}
}

async fn get_system_prompt<R: Reasoner>(reasoner: &R) -> Result<String, Errors> {
    reasoner
        .prompts()
        .get("", "translation_node")
        .await?
        .ok_or_else(|| {
            ReasonerErrors::UnavailableSystemPrompt(
                "Expected a translation_node.txt system prompt in prompts directory".to_string(),
            )
            .into()
        })
}

fn get_user_prompt(
    translation_context: Arc<RwLock<TranslationContext>>,
    translation_network: Arc<TranslationNetwork>,
    basis_node: Arc<BasisNode>
) -> Result<String, Errors> {
    let target_network: Arc<BasisNetwork> = {
        let lock = read_lock!(translation_context);
        lock.target
            .iter()
            .find_map(|normalization_context| {
                let inner = read_lock!(normalization_context);
                inner
                    .basis_networks
                    .as_ref()?
                    .values()
                    .find(|bn| bn.lineage == translation_network.right_lineage)
                    .cloned()
            })
            .ok_or_else(|| Errors::DeficientNormalizationContextError(
                "Expected a target basis network for node translation".to_string()
            ))?
    };

    let left_contexts: Vec<(Arc<RwLock<NormalizationContext>>, Arc<Context>)> = {
        let lock = read_lock!(translation_context);
        lock.source
            .iter()
            .find_map(|normalization_context| {
                let inner = read_lock!(normalization_context);
                inner.basis_node_contexts
                    .as_ref()?
                    .get(&basis_node.id)
                    .cloned()
                    .as_ref()
                    .map(|ctxs| ctxs
                        .iter()
                        .take(inner.context_sample_size)
                        .cloned()
                        .map(|context| (Arc::clone(normalization_context), Arc::clone(&context)))
                        .collect()
                    )
            })
            .ok_or_else(|| Errors::DeficientNormalizationContextError(
                "Could not find basis node contexts".to_string()
            ))?
    };

    let right_contexts: Vec<(Arc<RwLock<NormalizationContext>>, Arc<Context>)> = target_network
        .basis_nodes
        .iter()
        .map(|bn| {
            let lock = read_lock!(translation_context);
            lock.target
                .iter()
                .find_map(|normalization_context| {
                    let inner = read_lock!(normalization_context);
                    inner.basis_node_contexts
                        .as_ref()?
                        .get(&bn.id)
                        .cloned()
                        .as_ref()
                        .map(|ctxs| ctxs
                            .iter()
                            .take(1)
                            .cloned()
                            .map(|context| (Arc::clone(normalization_context), Arc::clone(&context)))
                            .collect()
                        )
                })
                .ok_or_else(|| Errors::DeficientNormalizationContextError(
                    "Could not find basis node contexts".to_string()
                ))
        })
        .collect::<Result<Vec<Vec<_>>, Errors>>()?
        .into_iter()
        .flatten()
        .collect();

    let left = left_contexts.into_iter().try_fold(String::new(), |acc, (normalization_context, context)| {
        let context_string = context.generate_context_string_translation_node(
            Arc::clone(&normalization_context)
        )?;

        Ok::<String, Errors>(if acc.is_empty() {
            context_string
        } else {
            format!("{}\n\n---SNIPPET SEPARATOR---\n\n{}", acc, context_string)
        })
    })?;

    let right = right_contexts.into_iter().try_fold(String::new(), |acc, (normalization_context, context)| {
        let context_string = context.generate_context_string_translation_node(
            Arc::clone(&normalization_context)
        )?;

        Ok::<String, Errors>(if acc.is_empty() {
            context_string
        } else {
            format!("{}\n\n---SNIPPET SEPARATOR---\n\n{}", acc, context_string)
        })
    })?;


    Ok(format!(r##"
[LEFT]
{}

[RIGHT]
{}
    "##, left, right))
}
