use futures::future::try_join_all;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use tokio::task;

use crate::basis_group::BasisGroup;
use crate::basis_node::BasisNode;
use crate::basis_network::{NetworkShape, BasisNetwork};
use crate::context::Context;
use crate::group_analysis::resolve_context_groups;
use crate::normal_context::NormalContext;
use crate::normalization_context::NormalizationContext;
use crate::prelude::*;
use crate::provider::Provider;
use crate::translation_node::TranslationNode;
use crate::translation_network::TranslationNetwork;

pub async fn generate_translation_nodes<P: Provider, R: Reasoner>(
    provider: Arc<P>,
    reasoner: Arc<R>,
    translation_context: Arc<RwLock<TranslationContext>>,
    options: &Options,
    stage_context: &StageContext,
) -> Result<
    (
        HashMap<TranslationNodeID, Arc<TranslationNode>>,
        HashMap<Lineage, Arc<TranslationNode>>,
    ),
    Errors,
> {
    log::trace!("In generate_translation_nodes");

    let translation_networks: Vec<Arc<TranslationNetwork>> = {
        let lock = read_lock!(translation_context);

        lock.translation_networks
            .as_ref()
            .ok_or_else(|| {
                Errors::DeficientTranslationContextError(
                    "Translation networks not provided in translation context".to_string()
                )
            })?
            .values()
            .cloned()
            .collect()
    };

    let mut handles = Vec::new();

    for translation_network in translation_networks {
        let basis_network: Arc<BasisNetwork> = {
            let lock = read_lock!(translation_context);
            lock.source
                .iter()
                .find_map(|normalization_context| {
                    let inner = read_lock!(normalization_context);
                    inner
                        .basis_networks
                        .as_ref()?
                        .values()
                        .find(|bn| bn.lineage == translation_network.left_lineage)
                        .cloned()
                })
                .ok_or_else(|| Errors::DeficientNormalizationContextError(
                    "Could not find a basis network for the translation network's left lineage".to_string()
                ))?
        };






        if basis_network.shape == NetworkShape::Enumeration {

            // TODO: Seeing networks translate to both a basis node on the target network
            // and a basis network.
            // best fit network ?
            // ensure networks are not translatable if entire network maps to one node ?

            continue;
        }




        let Some(target_network) = ({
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
        }) else {
            // TODO: this code path implies an entire network, probably an enumeration network, matches a basis node on
            // the target document. Have no general theory for what to do about such translations. Going to concatenate
            // node values for now.
            log::info!("Encountered a translation network going from a basis network (LEFT) to a basis node (RIGHT)");
            continue;
        };









        for basis_node in basis_network.basis_nodes.clone() {
            let cloned_provider = Arc::clone(&provider);
            let cloned_reasoner = Arc::clone(&reasoner);
            let cloned_translation_context = Arc::clone(&translation_context);
            let cloned_stage_context = stage_context.clone();
            let cloned_options = options.clone();
            let cloned_translation_network = translation_network.clone();

            let handle = task::spawn(async move {
                generate_translation_node(
                    cloned_provider,
                    cloned_reasoner,
                    cloned_translation_context,
                    cloned_translation_network,
                    basis_node,
                    &cloned_options,
                    &cloned_stage_context
                )
                .await
            });

            handles.push(handle);
        }
    }

    let results = try_join_all(handles).await?;

    let translation_nodes: Vec<Arc<TranslationNode>> = results
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .flatten()
        .map(Arc::new)
        .collect();

    let hashmap: HashMap<TranslationNodeID, Arc<TranslationNode>> = translation_nodes
        .iter()
        .map(|translation_node| (translation_node.id.clone(), translation_node.clone()))
        .collect();

    let lookup: HashMap<Lineage, Arc<TranslationNode>> = translation_nodes
        .iter()
        .flat_map(|translation_node| {
            vec![
                (translation_node.left_lineage.clone(), translation_node.clone()),
                (translation_node.right_lineage.clone(), translation_node.clone()),
            ]
        })
        .collect();

    Ok((hashmap, lookup))
}

async fn generate_translation_node<P: Provider, R: Reasoner>(
    provider: Arc<P>,
    reasoner: Arc<R>,
    translation_context: Arc<RwLock<TranslationContext>>,
    translation_network: Arc<TranslationNetwork>,
    basis_node: Arc<BasisNode>,
    options: &Options,
    stage_context: &StageContext,
) -> Result<Option<TranslationNode>, Errors> {
    log::trace!("In generate_translation_node");

    if !options.regenerate {
        if let Some(translation_node) = provider
            .get_translation_node(Arc::clone(&translation_network), Arc::clone(&basis_node))
            .await?
        {
            stage_context.record_events("Node translation", 0, 0.0);
            return Ok(translation_node);
        }
    }

    let (translation_node, metadata) = reasoner
        .translation_node(
            Arc::clone(&translation_context),
            Arc::clone(&translation_network),
            Arc::clone(&basis_node),
        )
        .await?;

    stage_context.record_events("Node translation", metadata.tokens.into(), metadata.cost);

    provider
        .save_translation_node(
            Arc::clone(&translation_network),
            Arc::clone(&basis_node),
            translation_node.clone()
        )
        .await?;

    Ok(translation_node)
}

pub async fn generate_basis_nodes<P: Provider, R: Reasoner>(
    provider: Arc<P>,
    reasoner: Arc<R>,
    normalization_context: Arc<RwLock<NormalizationContext>>,
    options: &Options,
    stage_context: &StageContext,
) -> Result<
    (
        HashMap<ID, Arc<BasisNode>>,
        HashMap<ID, Vec<Arc<Context>>>,
        HashMap<ID, Arc<BasisNode>>,
    ),
    Errors,
> {
    log::trace!("In generate_basis_nodes");

    let basis_groups = {
        let lock = read_lock!(normalization_context);
        lock.basis_groups.clone().ok_or_else(|| {
            Errors::DeficientNormalizationContextError(
                "Basis groups not provided in meta context".to_string(),
            )
        })?
    };
    let (context_groups, _context_to_group) =
        resolve_context_groups(Arc::clone(&normalization_context))?;

    log::info!("Number of groups: {}", context_groups.len());

    let mut handles = Vec::new();

    for (basis_group_id, context_group) in context_groups {
        let basis_group = basis_groups.get(&basis_group_id).unwrap().clone();
        let cloned_provider = Arc::clone(&provider);
        let cloned_reasoner = Arc::clone(&reasoner);
        let cloned_normalization_context = Arc::clone(&normalization_context);
        let cloned_stage_context = stage_context.clone();
        let cloned_options = options.clone();

        let handle = task::spawn(async move {
            let basis_node = generate_basis_node(
                cloned_provider,
                cloned_reasoner,
                cloned_normalization_context,
                basis_group.clone(),
                context_group.clone(),
                &cloned_options,
                &cloned_stage_context,
            )
            .await?;

            Ok::<_, Errors>((
                basis_node.id.clone(),
                Arc::new(basis_node),
                context_group.clone(),
            ))
        });

        handles.push(handle);
    }

    let results = try_join_all(handles).await?;

    let mut basis_nodes = HashMap::new();
    let mut basis_node_to_context_group = HashMap::new();
    let mut context_to_basis_node = HashMap::new();

    for result in results {
        let (id, basis_node, context_group) = result?;
        basis_nodes.insert(id.clone(), basis_node.clone());
        basis_node_to_context_group.insert(id, context_group.clone());

        for context in context_group {
            context_to_basis_node.insert(context.id.clone(), basis_node.clone());
        }
    }

    Ok((
        basis_nodes,
        basis_node_to_context_group,
        context_to_basis_node,
    ))
}

async fn generate_basis_node<P: Provider, R: Reasoner>(
    provider: Arc<P>,
    reasoner: Arc<R>,
    normalization_context: Arc<RwLock<NormalizationContext>>,
    basis_group: Arc<BasisGroup>,
    context_group: Vec<Arc<Context>>,
    options: &Options,
    stage_context: &StageContext,
) -> Result<BasisNode, Errors> {
    let basis_lineage: BasisLineage = basis_group.get_basis_lineage();

    if !options.regenerate {
        if let Some(basis_node) = provider.get_basis_node_by_lineage(&basis_lineage).await? {
            stage_context.record_events("Node analysis", 0, 0.0);
            return Ok(basis_node);
        }
    }

    let (basis_node, metadata) = reasoner
        .basis_node(
            Arc::clone(&normalization_context),
            basis_group,
            context_group,
        )
        .await?;

    stage_context.record_events("Node analysis", metadata.tokens.into(), metadata.cost);

    provider
        .save_basis_node(&basis_lineage, basis_node.clone())
        .await?;

    Ok(basis_node)
}

fn group_by_acyclic_lineage(
    normalization_contexts: Vec<Arc<RwLock<NormalizationContext>>>,
) -> Result<HashMap<Lineage, Vec<Arc<NormalContext>>>, Errors> {
    let groups: HashMap<Lineage, Vec<Arc<NormalContext>>> = normalization_contexts
        .iter()
        .map(|normalization_context| {
            let lock = read_lock!(normalization_context);
            let normal_contexts: Vec<Arc<NormalContext>> = lock
                .normalized
                .as_ref()
                .ok_or_else(|| {
                    Errors::DeficientNormalizationContextError(
                        "Normalized graph not provided in normalization context".to_string(),
                    )
                })?
                .contexts
                .values()
                .cloned()
                .collect();

            Ok::<_, Errors>(normal_contexts)
        })
        .collect::<Result<Vec<_>, Errors>>()?
        .into_iter()
        .flatten()
        .filter(|normal_context| !normal_context.data_node.is_empty())
        .fold(HashMap::new(), |mut acc, normal_context| {
            let graph_node = read_lock!(normal_context.graph_node);

            acc.entry(graph_node.acyclic_lineage.clone())
                .or_insert_with(Vec::new)
                .push(normal_context.clone());

            acc
        });

    Ok(groups)
}
