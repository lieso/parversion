use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, RwLock};

use super::sampling::sample_random;
use crate::basis_network::BasisNetwork;
use crate::graph_node::{Graph, GraphNode};
use crate::normal_context::NormalContext;
use crate::prelude::*;
use crate::reasoner::{get_system_prompt, Capability, PromptName, Reasoner, ReasonerMetadata};
use crate::traversal::{Traversal, TraversalKind, TraversalMetadata};
use crate::xpath::{Diagnostics as XPathDiagnostics, Variables, XPath};

#[derive(Deserialize, JsonSchema, Debug)]
pub struct NetworkTraversalSelfResponse {
    // XSLT that, starting from a child instance's anchor element, locates its parent's anchor element, if PARENT_CHILD
    pub child_to_parent_xslt: String,
    // XSLT that, starting from a parent instance's anchor element, locates its direct children's anchor elements, if PARENT_CHILD
    pub parent_to_child_xslt: String,
    // XSLT that locates anchor element
    pub anchor_xpath: String,
}

pub async fn network_traversal<R: Reasoner>(
    reasoner: &R,
    normalization_context: Arc<RwLock<NormalizationContext>>,
    left: Arc<BasisNetwork>,
    right: Arc<BasisNetwork>,
) -> Result<(Traversal, ReasonerMetadata), Errors> {
    log::trace!("In traversal");

    let feedback_loop_size = {
        let lock = read_lock!(normalization_context);
        lock.feedback_loop_size
    };

    let mut reasoner_metadata = ReasonerMetadata {
        tokens: 0,
        prompts: Vec::new(),
        cost: 0.0,
    };
    let mut previous_feedback: Option<String> = None;
    let mut previous_traversal: Option<Traversal> = None;

    for _ in 0..feedback_loop_size {
        let (next_traversal, next_reasoner_metadata) = determine_traversal(
            reasoner,
            Arc::clone(&normalization_context),
            Arc::clone(&left),
            Arc::clone(&right),
            Capability::XPath,
            previous_feedback,
        )
        .await?;

        reasoner_metadata = ReasonerMetadata {
            tokens: reasoner_metadata.tokens + next_reasoner_metadata.tokens,
            prompts: [reasoner_metadata.prompts, next_reasoner_metadata.prompts].concat(),
            cost: reasoner_metadata.cost + next_reasoner_metadata.cost,
        };

        if let Some(previous_traversal) = previous_traversal {
            if next_traversal.kind == previous_traversal.kind {
                return Ok((next_traversal, reasoner_metadata));
            }
        }

        let next_feedback = generate_feedback(
            Arc::clone(&normalization_context),
            Arc::clone(&left),
            Arc::clone(&right),
            &next_traversal,
        )?;

        previous_traversal = Some(next_traversal);
        previous_feedback = Some(next_feedback);
    }

    //Err(ReasonerErrors::Unreasonable("Could not reason a traversal".to_string()).into())
    Ok((previous_traversal.unwrap(), reasoner_metadata))
}

fn generate_feedback(
    normalization_context: Arc<RwLock<NormalizationContext>>,
    left: Arc<BasisNetwork>,
    right: Arc<BasisNetwork>,
    traversal: &Traversal,
) -> Result<String, Errors> {
    log::trace!("In generate_feedback");
    Ok(String::new())
}

async fn determine_traversal<R: Reasoner>(
    reasoner: &R,
    normalization_context: Arc<RwLock<NormalizationContext>>,
    left: Arc<BasisNetwork>,
    right: Arc<BasisNetwork>,
    capability: Capability,
    feedback: Option<String>,
) -> Result<(Traversal, ReasonerMetadata), Errors> {
    if left.id == right.id {
        determine_traversal_reflexive(
            reasoner,
            Arc::clone(&normalization_context),
            Arc::clone(&left),
            capability,
            feedback,
        )
        .await
    } else {
        unimplemented!()
    }
}

async fn determine_traversal_reflexive<R: Reasoner>(
    reasoner: &R,
    normalization_context: Arc<RwLock<NormalizationContext>>,
    network: Arc<BasisNetwork>,
    capability: Capability,
    feedback: Option<String>,
) -> Result<(Traversal, ReasonerMetadata), Errors> {
    let meta_context = {
        let lock = read_lock!(normalization_context);
        lock.meta_context.clone().unwrap()
    };
    let document_lineage = read_lock!(meta_context.graph_root).lineage.clone();

    let system_prompt =
        get_system_prompt(reasoner, document_lineage, PromptName::NetworkTraversalSelf).await?;
    let user_prompt =
        get_user_prompt_reflexive(Arc::clone(&normalization_context), network.clone())?;
    let schema = serde_json::to_value(schemars::schema_for!(NetworkTraversalSelfResponse))
        .expect("Failed to serialise NetworkTraversalSelfResponse schema");

    log::debug!("");
    log::debug!("╔═══════════════════════════════════════════════════════════════╗");
    log::debug!("║                                                               ║");
    log::debug!("║                   NODE RELATIONSHIP (OTHER)                   ║");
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
        .execute::<NetworkTraversalSelfResponse>(&capability, &system_prompt, &user_prompt, schema)
        .await?;

    let reasoner_metadata = ReasonerMetadata {
        tokens: metadata.input_tokens + metadata.output_tokens,
        prompts: vec![metadata.prompt_hash.clone()],
        cost: metadata.cost.unwrap_or(0.0),
    };

    let traversal = Traversal {
        id: ID::new(),
        left_basis_lineage: None,
        right_basis_lineage: None,
        kind: TraversalKind::Xslt {
            anchor_xpath: result.anchor_xpath.clone(),
            xslt_ctp: result.child_to_parent_xslt.clone(),
            xslt_ptc: result.parent_to_child_xslt.clone(),
        },
        metadata: TraversalMetadata {
            prompts: vec![metadata.prompt_hash.clone()],
        },
    };

    Ok((traversal, reasoner_metadata))
}

fn get_user_prompt_reflexive(
    normalization_context: Arc<RwLock<NormalizationContext>>,
    network: Arc<BasisNetwork>,
) -> Result<String, Errors> {
    let parent = Arc::new(RwLock::new(GraphNode::detached()));

    let normal_meta_context =
        network.apply(Arc::clone(&normalization_context), Arc::clone(&parent), None)?;

    let normal_contexts: Vec<Arc<NormalContext>> = {
        let root = read_lock!(normal_meta_context.graph_root);
        let sample = sample_random(
            root.children.clone(),
            read_lock!(normalization_context).context_sample_size,
        );

        sample
            .iter()
            .map(|child| {
                let id = read_lock!(child).id.clone();
                normal_meta_context.contexts_lookup.get(&id).cloned().ok_or(
                    Errors::DeficientNormalizationContextError(format!(
                        "No normal context found for graph node {}",
                        id.to_string()
                    )),
                )
            })
            .collect::<Result<Vec<_>, Errors>>()?
    };

    let context_string =
        normal_contexts
            .iter()
            .try_fold(String::new(), |acc, normal_context| {
                let context_string = Context::generate_context_string_network_relationship(
                    Arc::clone(&normalization_context),
                    normal_context.contexts.clone(),
                )?;

                Ok::<String, Errors>(if acc.is_empty() {
                    context_string
                } else {
                    format!("{}\n\n---SNIPPET SEPARATOR---\n\n{}", acc, context_string)
                })
            })?;

    let result = format!(
        r##"
[ENTITIES]
{}
    "##,
        context_string
    );

    Ok(result)
}
