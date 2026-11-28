use schemars::JsonSchema;
use serde::Deserialize;
use std::sync::{Arc, RwLock};

use super::sampling::sample_random;
use crate::basis_group::{BasisGroup, BasisGroupMetadata};
use crate::prelude::*;
use crate::reasoner::{get_system_prompt, Capability, PromptName, Reasoner, ReasonerMetadata};

#[derive(Deserialize, JsonSchema)]
pub struct BasisGroupResponse {
    // Whether snippets represent the same semantic content
    pub is_match: bool,
}

pub async fn basis_group<R: Reasoner>(
    reasoner: &R,
    normalization_context: Arc<RwLock<NormalizationContext>>,
    group: Vec<Arc<Context>>,
    acyclic_lineage: Lineage,
    lineage: Option<Lineage>,
    indexed_lineage: Option<Lineage>,
) -> Result<(Option<BasisGroup>, ReasonerMetadata), Errors> {
    log::trace!("In basis_group");

    assert!(group.len() > 1);

    let meta_context = {
        let lock = read_lock!(normalization_context);
        lock.meta_context.clone().unwrap()
    };
    let hash = read_lock!(group[0].graph_node).hash.clone();

    let document_lineage = read_lock!(meta_context.graph_root).lineage.clone();
    let system_prompt =
        get_system_prompt(reasoner, document_lineage, PromptName::BasisGroup).await?;

    let user_prompt = get_user_prompt(reasoner, Arc::clone(&normalization_context), group).await?;
    let schema = serde_json::to_value(schemars::schema_for!(BasisGroupResponse))
        .expect("Failed to serialise BasisGroupResponse schema");
    let capability = Capability::Fast;

    log::debug!("");
    log::debug!("╔═══════════════════════════════════════════════════════════════╗");
    log::debug!("║                                                               ║");
    log::debug!("║                   BASIS FIELD                                 ║");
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
        .execute::<BasisGroupResponse>(&capability, &system_prompt, &user_prompt, schema)
        .await?;

    let reasoner_metadata = ReasonerMetadata {
        tokens: metadata.input_tokens + metadata.output_tokens,
        prompts: vec![metadata.prompt_hash],
        cost: metadata.cost.unwrap_or(0.0),
    };

    if result.is_match {
        let basis_group = BasisGroup {
            id: ID::new(),
            hash,
            acyclic_lineage,
            lineage,
            indexed_lineage,
            metadata: BasisGroupMetadata {
                prompts: reasoner_metadata.prompts.clone(),
            },
        };

        Ok((Some(basis_group), reasoner_metadata))
    } else {
        Ok((None, reasoner_metadata))
    }
}

async fn get_user_prompt<R: Reasoner>(
    reasoner: &R,
    normalization_context: Arc<RwLock<NormalizationContext>>,
    group: Vec<Arc<Context>>,
) -> Result<String, Errors> {
    let group = sample_most_different(reasoner, Arc::clone(&normalization_context), group).await?;
    let context_strings: Vec<String> = group
        .iter()
        .map(|context| {
            context.generate_context_string_basis_group(Arc::clone(&normalization_context))
        })
        .collect::<Result<Vec<String>, Errors>>()?;
    let merged_samples = context_strings.join("\n\n---SNIPPET SEPARATOR---\n\n");

    Ok(format!(
        r##""
[Snippets]
{}
"##,
        merged_samples
    ))
}

async fn sample_most_different<R: Reasoner>(
    reasoner: &R,
    normalization_context: Arc<RwLock<NormalizationContext>>,
    group: Vec<Arc<Context>>,
) -> Result<Vec<Arc<Context>>, Errors> {
    let sample_size = {
        let lock = read_lock!(normalization_context);
        lock.context_sample_size
    };

    if group.len() <= sample_size {
        return Ok(group);
    }

    let data: Vec<String> = group
        .iter()
        .map(|context| {
            context
                .data_node
                .fields
                .iter()
                .next()
                .map(|(_key, value)| value.to_string())
                .unwrap_or_default()
        })
        .collect();

    let (embeddings, _metadata) = reasoner.embed(data).await?;
    let n = group.len();

    let unit: Vec<Vec<f32>> = embeddings
        .iter()
        .map(|v| {
            let norm = v
                .iter()
                .map(|x| x * x)
                .sum::<f32>()
                .sqrt()
                .max(f32::EPSILON);
            v.iter().map(|x| x / norm).collect()
        })
        .collect();

    let dot =
        |a: usize, b: usize| -> f32 { unit[a].iter().zip(&unit[b]).map(|(x, y)| x * y).sum() };

    let mut max_sim = vec![f32::NEG_INFINITY; n];
    let mut picked: Vec<usize> = Vec::with_capacity(sample_size);

    let mut next = sample_random((0..n).collect(), n)[0];

    loop {
        picked.push(next);
        if picked.len() == sample_size {
            break;
        }
        for i in 0..n {
            let s = dot(i, next);
            if s > max_sim[i] {
                max_sim[i] = s;
            }
        }
        next = (0..n)
            .filter(|i| !picked.contains(i))
            .min_by(|&a, &b| {
                max_sim[a]
                    .partial_cmp(&max_sim[b])
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .expect("sample_size < group.len() guarantees an unchosen candidate remains");
    }

    Ok(picked.into_iter().map(|i| group[i].clone()).collect())
}
