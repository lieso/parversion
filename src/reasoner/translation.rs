use schemars::JsonSchema;
use serde::Deserialize;
use serde_json;
use std::sync::{Arc, RwLock};

use super::sampling::sample_random;
use crate::normal_context::NormalContext;
use crate::prelude::*;
use crate::reasoner::{Capability, Reasoner, ReasonerErrors, ReasonerMetadata};
use crate::scheme::eval;
use crate::transformation::Transformation;
use crate::basis_node::BasisNode;

#[derive(Deserialize, JsonSchema)]
pub struct TranslationResponse {
    /// Scheme program that translates from LEFT to RIGHT
    pub forward_program: String,
    /// Scheme program that translates from RIGHT to LEFT
    pub inverse_program: String,
}

pub async fn translation<R: Reasoner>(
    reasoner: &R,
    translation_context: Arc<RwLock<TranslationContext>>,
    left: Arc<BasisNode>,
    right: Arc<BasisNode>
) -> Result<(Transformation, ReasonerMetadata), Errors> {
    log::trace!("In translation");

    let (transformation, reasoner_metadata) = determine_translation(
        reasoner,
        Arc::clone(&translation_context),
        left.clone(),
        right.clone(),
        Capability::Scheme,
    )
    .await?;

    match validate_transformation(&transformation) {
        Ok(true) => {
            log::info!("Transformation is valid");
            Ok((transformation, reasoner_metadata))
        }
        _ => {
            log::warn!("Transformation did not validate");

            let (transformation, next_reasoner_metadata) = determine_translation(
                reasoner,
                Arc::clone(&translation_context),
                left.clone(),
                right.clone(),
                Capability::Scheme,
            )
            .await?;

            let reasoner_metadata = ReasonerMetadata {
                tokens: reasoner_metadata.tokens + next_reasoner_metadata.tokens,
                prompts: [reasoner_metadata.prompts, next_reasoner_metadata.prompts].concat(),
                cost: reasoner_metadata.cost + next_reasoner_metadata.cost,
            };

            Ok((transformation, reasoner_metadata))
        }
    }
}

fn validate_transformation(transformation: &Transformation) -> Result<bool, Errors> {
    match eval(&transformation.forward) {
        Ok(_compiled) => Ok(true),
        Err(error) => {
            log::error!(
                "Failed to compile scheme peogram: {:?}",
                transformation.forward
            );
            log::error!("{}", error);
            Ok(false)
        }
    }
}

async fn determine_translation<R: Reasoner>(
    reasoner: &R,
    translation_context: Arc<RwLock<TranslationContext>>,
    left: Arc<BasisNode>,
    right: Arc<BasisNode>,
    capability: Capability,
) -> Result<(Transformation, ReasonerMetadata), Errors> {
    log::trace!("determine_translation");

    let user_prompt = get_user_prompt(
        Arc::clone(&translation_context),
        left.clone(),
        right.clone()
    )
    .await?;
    let system_prompt = get_system_prompt(reasoner).await?;
    let schema = serde_json::to_value(schemars::schema_for!(TranslationResponse))
        .expect("Failed to serialise TranslationResponse schema");

    log::debug!("");
    log::debug!("╔═══════════════════════════════════════════════════════════════╗");
    log::debug!("║                                                               ║");
    log::debug!("║                   TRANSLATION                                 ║");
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
        .execute::<TranslationResponse>(&capability, &system_prompt, &user_prompt, schema)
        .await?;

    let reasoner_metadata = ReasonerMetadata {
        tokens: metadata.input_tokens + metadata.output_tokens,
        prompts: vec![metadata.prompt_hash.clone()],
        cost: metadata.cost.unwrap_or(0.0),
    };

    let left_field = left.transformations.first().unwrap().image.clone();
    let right_field = right.transformations.first().unwrap().image.clone();

    let transformation = Transformation {
        id: ID::new(),
        description: "placeholder".to_string(),
        field: left_field,
        image: right_field,
        forward: result.forward_program.clone(),
        inverse: result.inverse_program.clone(),
    };

    Ok((transformation, reasoner_metadata))
}

async fn get_system_prompt<R: Reasoner>(reasoner: &R) -> Result<String, Errors> {
    reasoner
        .prompts()
        .get("", "translation")
        .await?
        .ok_or_else(|| {
            ReasonerErrors::UnavailableSystemPrompt(
                "Expected a translation.txt system prompt in prompts directory".to_string(),
            )
            .into()
        })
}

async fn get_user_prompt(
    translation_context: Arc<RwLock<TranslationContext>>,
    left: Arc<BasisNode>,
    right: Arc<BasisNode>
) -> Result<String, Errors> {
    if left.transformations.len() > 1 {
        unimplemented!();
    }

    fn render(
        normalization_context: Arc<RwLock<NormalizationContext>>,
        contexts: Vec<Arc<Context>>,
        basis_node: Arc<BasisNode>
    ) -> Result<String, Errors> {
        let sample_size = read_lock!(normalization_context).context_sample_size.clone();
        let sample = sample_random(contexts, sample_size);
        let snippets = sample
            .iter()
            .map(|context| {
                context.generate_context_string_translation(
                    Arc::clone(&normalization_context),
                    basis_node.clone(),
                )
            })
            .collect::<Result<Vec<String>, Errors>>()?;

        Ok(snippets.join("\n\n---EXAMPLE SEPARATOR---\n\n"))
    }

    let left_contexts: (Arc<RwLock<NormalizationContext>>, Vec<Arc<Context>>) =  {
        let lock = read_lock!(translation_context);
        lock.source
            .iter()
            .find_map(|normalization_context| {
                let inner = read_lock!(normalization_context);
                inner.basis_node_contexts
                    .as_ref()?
                    .get(&left.id)
                    .cloned()
                    .map(|contexts| (Arc::clone(normalization_context), contexts))
            })
            .ok_or_else(|| Errors::DeficientNormalizationContextError(
                "Could not find basis node contexts in any normalization context".to_string()
            ))?
    };
    let right_contexts: (Arc<RwLock<NormalizationContext>>, Vec<Arc<Context>>) =  {
        let lock = read_lock!(translation_context);
        lock.target
            .iter()
            .find_map(|normalization_context| {
                let inner = read_lock!(normalization_context);
                inner.basis_node_contexts
                    .as_ref()?
                    .get(&right.id)
                    .cloned()
                    .map(|contexts| (Arc::clone(normalization_context), contexts))
            })
            .ok_or_else(|| Errors::DeficientNormalizationContextError(
                "Could not find basis node contexts in any normalization context".to_string()
            ))?
    };

    let left_context_string = render(left_contexts.0, left_contexts.1, left.clone())?;
    let right_context_string = render(right_contexts.0, right_contexts.1, right.clone())?;

    let context_string = format!(
r##"
[LEFT]
{}

[RIGHT]
{}
"##, left_context_string, right_context_string);

    Ok(context_string)
}
