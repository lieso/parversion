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

#[derive(Deserialize, JsonSchema)]
pub struct TranslationNodeResponseItem {
    /// The field from LEFT that matches right_field
    pub left_field: String,
    /// The field from RIGHT that matches left_field
    pub right_field: String,
}

#[derive(Deserialize, JsonSchema)]
pub struct TranslationNodeResponse {
    /// Matches from LEFT to RIGHT
    pub matches: Vec<TranslationNodeResponseItem>,
}

pub async fn translation_node<R: Reasoner>(
    reasoner: &R,
    translation_context: Arc<RwLock<TranslationContext>>,
    translation_network: Arc<TranslationNetwork>,
    basis_node: Arc<BasisNode>
) -> Result<(TranslationNode, ReasonerMetadata), Errors> {
    log::trace!("In translation_node");

    let schema = serde_json::to_value(schemars::schema_for!(TranslationNodeResponse))
        .expect("Failed to serialise TranslationNodeResponse schema");
    let capability = Capability::Classify;
    let user_prompt = get_user_prompt(
        Arc::clone(&translation_context),
        translation_network,
        basis_node,
    )?;
    log::debug!("┌─── USER PROMPT ───────────────────────────────────────────────┐");
    log::debug!("{}", user_prompt);
    log::debug!("└───────────────────────────────────────────────────────────────┘");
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


    unimplemented!();

    //let (result, metadata) = reasoner
    //    .execute::<TranslationNodeResponse>(&capability, &system_prompt, &user_prompt, schema)
    //    .await?;

    //let mut total_tokens: u32 = metadata.input_tokens + metadata.output_tokens;
    //let mut total_cost: f64 = metadata.cost.unwrap_or(0.0);
    //let mut total_prompts = vec![metadata.prompt_hash.clone()];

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
    unimplemented!()
}
