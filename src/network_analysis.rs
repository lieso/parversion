use futures::future::try_join_all;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, RwLock};
use tokio::task;
use rayon::prelude::*;

use crate::basis_network::BasisNetwork;
use crate::basis_node::BasisNode;
use crate::classification::Classification;
use crate::graph_node::Graph;
use crate::node_relationship::{NodeRelationship, NodeRelationshipType};
use crate::normalization_context::NormalizationContext;
use crate::prelude::*;
use crate::provider::Provider;
use crate::translation_network::TranslationNetwork;

pub async fn generate_translation_networks<P: Provider, R: Reasoner>(
    provider: Arc<P>,
    reasoner: Arc<R>,
    translation_context: Arc<RwLock<TranslationContext>>,
    options: &Options,
    stage_context: &StageContext,
) -> Result<HashMap<TranslationNetworkID, Arc<TranslationNetwork>>, Errors> {



    let (source_networks, target_networks): (
        Vec<(Arc<RwLock<NormalizationContext>>, Arc<BasisNetwork>)>,
        Vec<(Arc<RwLock<NormalizationContext>>, Arc<BasisNetwork>)>
    ) = {
        let lock = read_lock!(translation_context);

        let source_networks = lock.source
            .iter()
            .map(|normalization_context| {
                let inner_lock = read_lock!(normalization_context);

                inner_lock
                    .basis_networks
                    .as_ref()
                    .map(|networks| {
                        networks
                            .values()
                            .cloned()
                            .map(|network| (Arc::clone(normalization_context), network))
                            .collect::<Vec<_>>()
                    })
                    .ok_or_else(|| Errors::DeficientNormalizationContextError(
                        "Basis networks not found in normalization context".to_string()
                    ))
            })
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .flatten()
            .collect();

        let target_networks = lock.target
            .iter()
            .map(|normalization_context| {
                let inner_lock = read_lock!(normalization_context);

                inner_lock
                    .basis_networks
                    .as_ref()
                    .map(|networks| {
                        networks
                            .values()
                            .cloned()
                            .map(|network| (Arc::clone(normalization_context), network))
                            .collect::<Vec<_>>()
                    })
                    .ok_or_else(|| Errors::DeficientNormalizationContextError(
                        "Basis networks not found in normalization context".to_string()
                    ))
            })
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .flatten()
            .collect();

        (source_networks, target_networks)
    };




    let target_nodes: Vec<(Arc<RwLock<NormalizationContext>>, Arc<BasisNode>)> = {
        let lock = read_lock!(translation_context);

        lock.target
            .iter()
            .map(|normalization_context| {
                let inner_lock = read_lock!(normalization_context);

                inner_lock
                    .basis_nodes
                    .as_ref()
                    .map(|nodes| {
                        nodes
                            .values()
                            .cloned()
                            .map(|node| (Arc::clone(normalization_context), node))
                            .collect::<Vec<_>>()
                    })
                    .ok_or_else(|| Errors::DeficientNormalizationContextError(
                        "Basis nodes not found in normalization context".to_string()
                    ))
            })
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .flatten()
            .collect()
    };






    // Cartesian product of source networks and target networks + target nodes
    // An entire enumeration network may need to map to a single node

    let cartesian_product: Vec<(
        (Arc<RwLock<NormalizationContext>>, Arc<BasisNetwork>),
        (Arc<RwLock<NormalizationContext>>, BasisNodeOrNetwork)
    )> = source_networks
        .iter()
        .flat_map(|source| {
            let networks = target_networks
                .iter()
                .cloned()
                .map(|(context, network)| (context, BasisNodeOrNetwork::BasisNetwork(network)));

            let nodes = target_nodes
                .iter()
                .cloned()
                .map(|(context, node)| (context, BasisNodeOrNetwork::BasisNode(node)));

            networks
                .chain(nodes)
                .map(move |target| (source.clone(), target))
        })
        .collect();



    log::info!("cartesian product length: {}", cartesian_product.len());



    // TEMPORARY: Only compare networks with matching recursive structure.
    let cartesian_product = {
        let is_recursive = |
            context: &Arc<RwLock<NormalizationContext>>,
            network: &Arc<BasisNetwork>,
            | -> Option<bool> {
                let graph = read_lock!(context).basis_graph.clone()?;

                let root = graph.graph_roots.iter().find(|root| {
                    read_lock!(root).basis_network.lineage == network.lineage
                })?;

                let recursive = read_lock!(root).children.iter().any(|child| {
                    read_lock!(child).basis_network.lineage == network.lineage
                });

                Some(recursive)
            };

        let mut filtered = cartesian_product;

        filtered.retain(|((left_context, left), (right_context, right))| {
            let BasisNodeOrNetwork::BasisNetwork(right) = right else {
                return true;
            };

            match (
                is_recursive(left_context, left),
                is_recursive(right_context, right),
            ) {
                (Some(left), Some(right)) => left == right,
                _ => true,
            }
        });

        log::info!("Filtered cartesian product length: {}", filtered.len());

        filtered
    };







    let mut handles = Vec::new();

    for (source_network, basis_node_or_network) in cartesian_product {
        let cloned_provider = Arc::clone(&provider);
        let cloned_reasoner = Arc::clone(&reasoner);
        let cloned_translation_context = Arc::clone(&translation_context);
        let cloned_stage_context = stage_context.clone();
        let cloned_options = options.clone();

        let handle: tokio::task::JoinHandle<Result<_, Errors>> = task::spawn(async move {
            generate_translation_network(
                cloned_provider,
                cloned_reasoner,
                cloned_translation_context,
                source_network,
                basis_node_or_network,
                &cloned_options,
                &cloned_stage_context,
            )
            .await
        });

        handles.push(handle);
    }

    let results = try_join_all(handles).await?;

    let translation_networks: Vec<Arc<TranslationNetwork>> = results
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .flatten()
        .map(Arc::new)
        .collect();

    let hashmap: HashMap<TranslationNetworkID, Arc<TranslationNetwork>> = translation_networks
        .into_iter()
        .map(|translation_network| (translation_network.id.clone(), translation_network))
        .collect();

    Ok(hashmap)
}

async fn generate_translation_network<P: Provider, R: Reasoner>(
    provider: Arc<P>,
    reasoner: Arc<R>,
    translation_context: Arc<RwLock<TranslationContext>>,
    source_network: (Arc<RwLock<NormalizationContext>>, Arc<BasisNetwork>),
    target: (Arc<RwLock<NormalizationContext>>, BasisNodeOrNetwork),
    options: &Options,
    stage_context: &StageContext,
) -> Result<Option<TranslationNetwork>, Errors> {
    let target_lineage = {
        match target.1 {
            BasisNodeOrNetwork::BasisNode(ref basis_node) => basis_node.lineage.clone(),
            BasisNodeOrNetwork::BasisNetwork(ref basis_network) => basis_network.lineage.clone(),
        }
    };

    if !options.regenerate {
        if let Some(translation_network) = provider
            .get_translation_network(&source_network.1.lineage, &target_lineage)
            .await?
        {
            stage_context.record_events("Network translation", 0, 0.0);
            return Ok(translation_network);
        }
    }

    let (maybe_translation_network, metadata) = reasoner
        .translation_network(
            Arc::clone(&translation_context),
            source_network.clone(),
            target.clone(),
        )
        .await?;

    stage_context.record_events("Network translation", metadata.tokens.into(), metadata.cost);

    provider
        .save_translation_network(
            &source_network.1.lineage,
            &target_lineage,
            maybe_translation_network.clone()
        )
        .await?;

    Ok(maybe_translation_network)
}

pub async fn _generate_basis_networks<P: Provider, R: Reasoner>(
    provider: Arc<P>,
    reasoner: Arc<R>,
    normalization_context: Arc<RwLock<NormalizationContext>>,
    options: &Options,
    stage_context: &StageContext,
) -> Result<(HashMap<BasisNetworkID, Arc<BasisNetwork>>,), Errors> {
    unimplemented!()
}

pub async fn generate_basis_networks<P: Provider, R: Reasoner>(
    provider: Arc<P>,
    reasoner: Arc<R>,
    normalization_context: Arc<RwLock<NormalizationContext>>,
    options: &Options,
    stage_context: &StageContext,
) -> Result<(HashMap<BasisNetworkID, Arc<BasisNetwork>>,), Errors> {
    let meta_context = {
        let lock = read_lock!(normalization_context);
        lock.meta_context
            .clone()
            .ok_or(Errors::DeficientNormalizationContextError(
                "Meta context not provided in normalization context".to_string(),
            ))?
    };

    fn recurse(
        normalization_context: Arc<RwLock<NormalizationContext>>,
        current: Graph,
        comparisons: &mut Vec<(Arc<BasisNode>, Arc<BasisNode>)>,
    ) -> Result<(), Errors> {
        log::trace!("recurse");
        let meta_context = {
            let lock = read_lock!(normalization_context);
            lock.meta_context
                .clone()
                .ok_or(Errors::DeficientNormalizationContextError(
                    "Meta context not provided in normalization context".to_string(),
                ))?
        };

        let context = meta_context
            .contexts_lookup
            .get(&read_lock!(current).id)
            .unwrap();

        if let Some(basis_node) = {
            let lock = read_lock!(normalization_context);
            lock.context_basis_node
                .as_ref()
                .and_then(|lookup| lookup.get(&context.id).cloned())
        } {
            log::debug!("basis_node id: {}", basis_node.id.to_string());

            if !basis_node.transformations.is_empty() {
                let neighbours = get_basis_node_neighbours(
                    Arc::clone(&normalization_context),
                    Arc::clone(&current),
                )?;

                let next_comparisons: Vec<(Arc<BasisNode>, Arc<BasisNode>)> = neighbours
                    .into_iter()
                    .map(|neighbour| (basis_node.clone(), neighbour))
                    .collect();

                comparisons.extend(next_comparisons);
            }
        }

        log::debug!("comparisons: {}", comparisons.len());

        let children = read_lock!(current).children.clone();

        let child_results: Vec<_> = children
            .par_iter()
            .map(|child| {
                let mut child_comparisons = Vec::new();

                recurse(
                    Arc::clone(&normalization_context),
                    Arc::clone(child),
                    &mut child_comparisons,
                )?;

                log::debug!("child_comparisons: {}", child_comparisons.len());

                Ok::<_, Errors>(child_comparisons)
            })
        .collect();

        for result in child_results {
            comparisons.extend(result?);
        }

        Ok(())
    }

    let mut comparisons = Vec::new();

    recurse(
        Arc::clone(&normalization_context),
        Arc::clone(&meta_context.graph_root),
        &mut comparisons,
    )?;

    let mut seen: HashSet<(String, String)> = HashSet::new();

    let mut unique_comparisons: Vec<(Arc<BasisNode>, Arc<BasisNode>)> = Vec::new();

    for (a, b) in &comparisons {
        let key_a = a.id.to_string();
        let key_b = b.id.to_string();

        let key = if key_a < key_b {
            (key_a, key_b)
        } else {
            (key_b, key_a)
        };

        if seen.insert(key) {
            unique_comparisons.push((a.clone(), b.clone()));
        }
    }

    log::debug!("Number of unique comparisons: {}", unique_comparisons.len());

    let mut node_relationships: Vec<Arc<NodeRelationship>> = Vec::new();

    for comparisons in unique_comparisons.chunks(100) {
        let mut handles = Vec::new();

        for comparison in comparisons {
            let left = comparison.0.clone();
            let right = comparison.1.clone();

            if has_transitivity(&node_relationships, &left, &right) {
                continue;
            }

            let cloned_provider = Arc::clone(&provider);
            let cloned_reasoner = Arc::clone(&reasoner);
            let cloned_normalization_context = Arc::clone(&normalization_context);
            let cloned_stage_context = stage_context.clone();
            let cloned_options = options.clone();

            let handle = task::spawn(async move {
                generate_node_relationship(
                    cloned_provider,
                    cloned_reasoner,
                    cloned_normalization_context,
                    &cloned_options,
                    &cloned_stage_context,
                    left,
                    right,
                )
                .await
            });

            handles.push(handle);
        }

        let results = try_join_all(handles).await?;

        for result in results {
            for relationship in result? {
                node_relationships.push(Arc::new(relationship));
            }
        }
    }

    let basis_nodes: Vec<Arc<BasisNode>> = {
        let lock = read_lock!(normalization_context);
        lock.basis_nodes
            .as_ref()
            .ok_or_else(|| {
                Errors::DeficientNormalizationContextError(
                    "Basis nodes not provided in normalization context".to_string(),
                )
            })?
            .values()
            .cloned()
            .collect()
    };

    let non_empty_basis_nodes: Vec<Arc<BasisNode>> = basis_nodes
        .iter()
        .filter(|basis_node| !basis_node.transformations.is_empty())
        .cloned()
        .collect();

    if non_empty_basis_nodes.is_empty() {
        log::info!("All basis nodes are empty. Zero basis networks generated");
        return Ok((HashMap::new(),));
    }

    let basis_networks = resolve_basis_networks(
        Arc::clone(&provider),
        Arc::clone(&reasoner),
        Arc::clone(&normalization_context),
        options,
        stage_context,
        non_empty_basis_nodes.clone(),
        node_relationships,
    )
    .await?;

    let hashmap: HashMap<BasisNetworkID, Arc<BasisNetwork>> = basis_networks
        .into_iter()
        .map(|network| (network.id.clone(), network))
        .collect();

    Ok((hashmap,))
}

fn get_basis_node_neighbours(
    normalization_context: Arc<RwLock<NormalizationContext>>,
    graph: Graph,
) -> Result<Vec<Arc<BasisNode>>, Errors> {
    let mut result = Vec::new();

    let meta_context = {
        let lock = read_lock!(normalization_context);
        lock.meta_context.clone().ok_or(
            Errors::DeficientNormalizationContextError(
                "Meta context not provided in normalization context".to_string(),
            ),
        )?
    };

    let graph_id = read_lock!(graph).id.clone();
    let mut queue = VecDeque::new();
    let mut enqueued: HashSet<ID> = HashSet::new();
    let mut processed: HashSet<ID> = HashSet::new();

    queue.push_back(Arc::clone(&graph));
    enqueued.insert(graph_id.clone());

    while let Some(current) = queue.pop_front() {
        let (current_id, parent) = {
            let lock = read_lock!(current);
            (lock.id.clone(), lock.parents.first().cloned())
        };

        processed.insert(current_id.clone());

        let context = meta_context.contexts_lookup.get(&current_id).unwrap();

        let basis_node = {
            let lock = read_lock!(normalization_context);
            lock.context_basis_node
                .as_ref()
                .and_then(|lookup| lookup.get(&context.id).cloned())
        };

        if let Some(basis_node) = basis_node {
            if current_id != graph_id && !basis_node.transformations.is_empty() {
                result.push(basis_node);
                continue;
            }
        }

        {
            let current_lock = read_lock!(current);
            for child in &current_lock.children {
                if enqueued.insert(read_lock!(child).id.clone()) {
                    queue.push_back(Arc::clone(child));
                }
            }
        }

        if let Some(parent) = parent {
            let parent_lock = read_lock!(parent);
            let siblings = &parent_lock.children;

            if let Some(index) = siblings
                .iter()
                .position(|sibling| read_lock!(sibling).id == current_id)
            {
                let all_siblings_processed = siblings
                    .iter()
                    .all(|sibling| processed.contains(&read_lock!(sibling).id));

                if all_siblings_processed && enqueued.insert(parent_lock.id.clone()) {
                    queue.push_back(Arc::clone(&parent));
                }

                let mut left = index;
                let mut right = index + 1;

                while left > 0 || right < siblings.len() {
                    if left > 0 {
                        left -= 1;
                        let sibling = &siblings[left];
                        if enqueued.insert(read_lock!(sibling).id.clone()) {
                            queue.push_back(Arc::clone(sibling));
                        }
                    }

                    if right < siblings.len() {
                        let sibling = &siblings[right];
                        if enqueued.insert(read_lock!(sibling).id.clone()) {
                            queue.push_back(Arc::clone(sibling));
                        }
                        right += 1;
                    }
                }
            }
        }
    }

    Ok(result)
}

async fn resolve_basis_networks<P: Provider, R: Reasoner>(
    provider: Arc<P>,
    reasoner: Arc<R>,
    normalization_context: Arc<RwLock<NormalizationContext>>,
    options: &Options,
    stage_context: &StageContext,
    basis_nodes: Vec<Arc<BasisNode>>,
    relationships: Vec<Arc<NodeRelationship>>,
) -> Result<Vec<Arc<BasisNetwork>>, Errors> {
    let actual_relationships: Vec<Arc<NodeRelationship>> = relationships
        .iter()
        .filter(|relationship| {
            !matches!(
                relationship.relationship_type,
                NodeRelationshipType::NoRelationship
            )
        })
        .cloned()
        .collect();

    let mut placed: HashSet<Lineage> = HashSet::new();
    let mut handles = Vec::new();

    for basis_node in &basis_nodes {
        if placed.contains(&basis_node.lineage) {
            continue;
        }

        let mixed_content_relationships =
            get_mixed_content_relationships(actual_relationships.clone(), &basis_node.lineage);

        let mut basis_network_nodes: Vec<Arc<BasisNode>> = Vec::new();

        for relationship in &mixed_content_relationships {
            let lineages = vec![
                relationship.left_basis_lineage.clone(),
                relationship.right_basis_lineage.clone(),
            ];

            for lineage in lineages {
                if placed.contains(&lineage) {
                    continue;
                }

                let node: Arc<BasisNode> = basis_nodes
                    .iter()
                    .find(|item| item.lineage == lineage)
                    .unwrap()
                    .clone();

                basis_network_nodes.push(node);
                placed.insert(lineage.clone());
            }
        }

        if basis_network_nodes.is_empty() {
            continue;
        }

        let cloned_provider = Arc::clone(&provider);
        let cloned_reasoner = Arc::clone(&reasoner);
        let cloned_normalization_context = Arc::clone(&normalization_context);
        let cloned_stage_context = stage_context.clone();
        let cloned_options = options.clone();

        let handle = task::spawn(async move {
            generate_basis_network(
                cloned_provider,
                cloned_reasoner,
                cloned_normalization_context,
                &cloned_options,
                &cloned_stage_context,
                basis_network_nodes,
                mixed_content_relationships.clone(),
            )
            .await
        });
        handles.push(handle);
    }

    let enumeration_lineages = placed.clone();

    for basis_node in &basis_nodes {
        if placed.contains(&basis_node.lineage) {
            continue;
        }

        let core_relationships =
            get_core_relationships(actual_relationships.clone(), &basis_node.lineage);
        
        let mut basis_network_nodes: Vec<Arc<BasisNode>> = Vec::new();

        for relationship in &core_relationships {
            let lineages = vec![
                relationship.left_basis_lineage.clone(),
                relationship.right_basis_lineage.clone(),
            ];

            for lineage in lineages {
                if placed.contains(&lineage) {
                    continue;
                }

                let node: Arc<BasisNode> = basis_nodes
                    .iter()
                    .find(|item| item.lineage == lineage)
                    .unwrap()
                    .clone();

                if placed.insert(lineage.clone()) {
                    basis_network_nodes.push(node);
                }
            }
        }

        if basis_network_nodes.is_empty() {
            continue;
        }

        let indirect_relationships = get_indirect_relationships(
            &actual_relationships,
            &basis_network_nodes,
            &enumeration_lineages,
        );

        let mut network_relationships = core_relationships;
        network_relationships.extend(indirect_relationships);

        let cloned_provider = Arc::clone(&provider);
        let cloned_reasoner = Arc::clone(&reasoner);
        let cloned_normalization_context = Arc::clone(&normalization_context);
        let cloned_stage_context = stage_context.clone();
        let cloned_options = options.clone();

        let handle = task::spawn(async move {
            generate_basis_network(
                cloned_provider,
                cloned_reasoner,
                cloned_normalization_context,
                &cloned_options,
                &cloned_stage_context,
                basis_network_nodes,
                network_relationships
            )
            .await
        });
        handles.push(handle);
    }

    let results = try_join_all(handles).await?;

    let basis_networks: Vec<Arc<BasisNetwork>> = results
        .into_iter()
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .map(|basis_network| Arc::new(basis_network))
        .collect();

    Ok(basis_networks)
}

// TODO:
/// Each network is cached in the provider keyed by its *exact* set of basis node
/// lineages, so a cache hit requires an identical node set. A frequent cause of
/// cache misses is that network subsets are captured between runs of documents
/// of the same type: a run whose group contains only part of a previously cached
/// set gets a different key and is regenerated, even when the shared nodes are
/// the same. Lookups do not match subsets or supersets.
async fn generate_basis_network<P: Provider, R: Reasoner>(
    provider: Arc<P>,
    reasoner: Arc<R>,
    normalization_context: Arc<RwLock<NormalizationContext>>,
    options: &Options,
    stage_context: &StageContext,
    basis_nodes: Vec<Arc<BasisNode>>,
    relationships: Vec<Arc<NodeRelationship>>,
) -> Result<BasisNetwork, Errors> {
    if !options.regenerate {
        if let Some(mut basis_network) = provider.get_basis_network(basis_nodes.clone()).await? {

            // Basis node ids in function signature are not expected to match basis node ids
            // in provider cache
            basis_network.basis_nodes = basis_nodes.clone();

            // TODO: inconsistent traversals between cached and current

            stage_context.record_events("Network analysis", 0, 0.0);
            return Ok(basis_network);
        }
    }

    let (basis_network, metadata) = reasoner
        .basis_network(
            Arc::clone(&normalization_context),
            basis_nodes.clone(),
            relationships,
        )
        .await?;

    stage_context.record_events("Network analysis", metadata.tokens.into(), metadata.cost);

    provider
        .save_basis_network(basis_nodes.clone(), basis_network.clone())
        .await?;

    Ok(basis_network)
}

async fn generate_node_relationship<P: Provider, R: Reasoner>(
    provider: Arc<P>,
    reasoner: Arc<R>,
    normalization_context: Arc<RwLock<NormalizationContext>>,
    options: &Options,
    stage_context: &StageContext,
    left: Arc<BasisNode>,
    right: Arc<BasisNode>,
) -> Result<Vec<NodeRelationship>, Errors> {
    if !options.regenerate {
        if let Some(node_relationships) = provider
            .get_node_relationships(&left.lineage, &right.lineage)
            .await?
        {
            stage_context.record_events("Node relationship", 0, 0.0);
            return Ok(node_relationships);
        }
    }

    let (relationships, metadata) = reasoner
        .node_relationship(
            Arc::clone(&normalization_context),
            left.clone(),
            right.clone(),
        )
        .await?;

    stage_context.record_events("Node relationship", metadata.tokens.into(), metadata.cost);

    provider
        .save_node_relationships(
            left.lineage.clone(),
            right.lineage.clone(),
            relationships.clone(),
        )
        .await?;

    Ok(relationships)
}

pub async fn get_classification<P: Provider, R: Reasoner>(
    provider: Arc<P>,
    reasoner: Arc<R>,
    normalization_context: Arc<RwLock<NormalizationContext>>,
    options: &Options,
    stage_context: &StageContext,
) -> Result<Arc<Classification>, Errors> {
    log::trace!("In get_classification");

    let meta_context = {
        let lock = read_lock!(normalization_context);
        lock.meta_context
            .clone()
            .ok_or(Errors::DeficientNormalizationContextError(
                "Meta context not provided in normalization context".to_string(),
            ))?
    };
    let lineage = read_lock!(meta_context.graph_root).lineage.clone();

    if !options.regenerate {
        if let Some(classification) = provider.get_classification_by_lineage(&lineage).await? {
            log::info!("Provider has supplied classification");

            stage_context.record_events("Document classification", 0, 0.0);

            return Ok(Arc::new(classification));
        };
    }

    let (classification, metadata) = reasoner.classify(Arc::clone(&meta_context)).await?;

    provider
        .save_classification(&lineage, classification.clone())
        .await?;

    stage_context.record_events(
        "Document classification",
        metadata.tokens.into(),
        metadata.cost,
    );

    Ok(Arc::new(classification))
}

fn get_indirect_relationships(
    relationships: &[Arc<NodeRelationship>],
    basis_nodes: &[Arc<BasisNode>],
    enumeration_lineages: &HashSet<Lineage>,
) -> Vec<Arc<NodeRelationship>> {
    let reduction_lineages: HashSet<Lineage> = basis_nodes
        .iter()
        .map(|node| node.lineage.clone())
        .collect();

    relationships
        .iter()
        .filter(|relationship| {
            matches!(
                relationship.relationship_type,
                NodeRelationshipType::IndirectRelationship { .. }
            )
        })
        .filter(|relationship| {
            let left = &relationship.left_basis_lineage;
            let right = &relationship.right_basis_lineage;

            (reduction_lineages.contains(left)
                && enumeration_lineages.contains(right))
                || (reduction_lineages.contains(right)
                    && enumeration_lineages.contains(left))
        })
        .cloned()
        .collect()
}

fn get_core_relationships(
    relationships: Vec<Arc<NodeRelationship>>,
    basis_lineage: &Lineage,
) -> Vec<Arc<NodeRelationship>> {
    let mut visited_lineages: HashSet<Lineage> = HashSet::new();
    let mut queue: VecDeque<Lineage> = VecDeque::new();
    let mut collected: HashMap<ID, Arc<NodeRelationship>> = HashMap::new();

    visited_lineages.insert(basis_lineage.clone());
    queue.push_back(basis_lineage.clone());

    while let Some(current) = queue.pop_front() {
        for relationship in &relationships {
            if relationship.left_basis_lineage == current
                || relationship.right_basis_lineage == current
            {
                if matches!(
                    relationship.relationship_type,
                    NodeRelationshipType::Combine { .. }
                ) {
                    collected
                        .entry(relationship.id.clone())
                        .or_insert_with(|| Arc::clone(relationship));

                    let neighbour = if relationship.left_basis_lineage == current {
                        relationship.right_basis_lineage.clone()
                    } else {
                        relationship.left_basis_lineage.clone()
                    };

                    if visited_lineages.insert(neighbour.clone()) {
                        queue.push_back(neighbour);
                    }
                }
            }
        }
    }

    collected.into_values().collect()
}

fn get_mixed_content_relationships(
    relationships: Vec<Arc<NodeRelationship>>,
    basis_lineage: &Lineage,
) -> Vec<Arc<NodeRelationship>> {
    let mut visited_lineages: HashSet<Lineage> = HashSet::new();
    let mut queue: VecDeque<Lineage> = VecDeque::new();
    let mut collected: HashMap<ID, Arc<NodeRelationship>> = HashMap::new();

    visited_lineages.insert(basis_lineage.clone());
    queue.push_back(basis_lineage.clone());

    while let Some(current) = queue.pop_front() {
        for relationship in &relationships {
            if relationship.left_basis_lineage == current
                || relationship.right_basis_lineage == current
            {
                if matches!(
                    relationship.relationship_type,
                    NodeRelationshipType::MixedContent { .. }
                ) {
                    collected
                        .entry(relationship.id.clone())
                        .or_insert_with(|| Arc::clone(relationship));

                    let neighbour = if relationship.left_basis_lineage == current {
                        relationship.right_basis_lineage.clone()
                    } else {
                        relationship.left_basis_lineage.clone()
                    };

                    if visited_lineages.insert(neighbour.clone()) {
                        queue.push_back(neighbour);
                    }
                }
            }
        }
    }

    collected.into_values().collect()
}

fn has_transitivity(
    node_relationships: &Vec<Arc<NodeRelationship>>,
    left: &Arc<BasisNode>,
    right: &Arc<BasisNode>,
) -> bool {
    let mut queue: VecDeque<Arc<NodeRelationship>> = node_relationships
        .iter()
        .filter(|item| {
            item.left_basis_lineage == left.lineage || item.right_basis_lineage == left.lineage
        })
        .cloned()
        .collect();

    let mut seen: HashSet<ID> = HashSet::new();

    while let Some(current) = queue.pop_front() {
        if !seen.insert(current.id.clone()) {
            continue;
        }

        if current.right_basis_lineage == right.lineage
            || current.left_basis_lineage == right.lineage
        {
            if !matches!(
                current.relationship_type,
                NodeRelationshipType::NoRelationship
            ) {
                let next_relationships: Vec<Arc<NodeRelationship>> = node_relationships
                    .iter()
                    .filter(|item| {
                        item.left_basis_lineage == current.left_basis_lineage
                            || item.right_basis_lineage == current.left_basis_lineage
                            || item.left_basis_lineage == current.right_basis_lineage
                            || item.right_basis_lineage == current.right_basis_lineage
                    })
                    .cloned()
                    .collect();

                for relationship in next_relationships {
                    queue.push_back(relationship);
                }
            } else {
                return true;
            }
        } else {
            let next_relationships: Vec<Arc<NodeRelationship>> = node_relationships
                .iter()
                .filter(|item| {
                    item.left_basis_lineage == current.left_basis_lineage
                        || item.right_basis_lineage == current.left_basis_lineage
                        || item.left_basis_lineage == current.right_basis_lineage
                        || item.right_basis_lineage == current.right_basis_lineage
                })
                .cloned()
                .collect();

            for relationship in next_relationships {
                queue.push_back(relationship);
            }
        }
    }

    false
}
