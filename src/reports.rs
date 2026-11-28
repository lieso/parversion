use rand::seq::IndexedRandom;
use std::sync::{Arc, RwLock};

use crate::basis_graph::BasisGraphNode;
use crate::basis_network::BasisNetwork;
use crate::document::{Document, DocumentType};
use crate::document_format::DocumentFormat;
use crate::graph_node::GraphNode;
use crate::group_analysis::resolve_context_groups;
use crate::normalization_context::NormalizationContext;
use crate::prelude::*;
use crate::traversal::TraversalKind;
use crate::xpath::XPath;

const CYAN: &str = "\x1b[36m";
const MAGENTA: &str = "\x1b[35m";
const GREEN: &str = "\x1b[32m";
const RESET: &str = "\x1b[0m";
const YELLOW: &str = "\x1b[33m";
const RED: &str = "\x1b[31m";
const ORANGE: &str = "\x1b[38;5;208m";

pub async fn report_basis_fields(
    normalization_context: Arc<RwLock<NormalizationContext>>,
) -> Result<(), Errors> {
    let basis_fields = {
        let lock = read_lock!(normalization_context);
        lock.basis_fields
            .as_ref()
            .ok_or_else(|| {
                Errors::DeficientNormalizationContextError(
                    "Basis fields not provided in normalization context".to_string(),
                )
            })?
            .values()
            .cloned()
            .collect::<Vec<_>>()
    };

    let meta_context = {
        let lock = read_lock!(normalization_context);
        lock.meta_context
            .as_ref()
            .ok_or_else(|| {
                Errors::DeficientNormalizationContextError(
                    "Meta context not provided in normalization context".to_string(),
                )
            })?
            .clone()
    };

    println!(
        "{}=== Basis Field Report ({} fields) ==={}",
        CYAN,
        basis_fields.len(),
        RESET
    );
    println!(
        "{}Total contexts analyzed: {}{}",
        CYAN,
        meta_context.contexts.len(),
        RESET
    );

    for field in &basis_fields {
        let contexts_with_field: usize = meta_context
            .contexts
            .values()
            .filter(|ctx| ctx.data_node.fields.contains_key(&field.name))
            .count();

        let percentage = if meta_context.contexts.is_empty() {
            0.0
        } else {
            (contexts_with_field as f64 / meta_context.contexts.len() as f64) * 100.0
        };

        println!("{}{}{}", CYAN, "-----------------------------------------------------------------------------------------------------", RESET);
        println!("{}--- Field [{}] ---{}", CYAN, field.name, RESET);
        println!("{}  id: {}{}", CYAN, field.id.to_string(), RESET);
        println!(
            "{}  contexts with field: {} / {} ({:.1}%){}",
            CYAN,
            contexts_with_field,
            meta_context.contexts.len(),
            percentage,
            RESET
        );
        println!(
            "{}  subgraph_hash: {}{}",
            CYAN, field.acyclic_subgraph_hash, RESET
        );
        println!("{}  prompts: {:?}{}", CYAN, field.metadata.prompts, RESET);
        println!("{}{}{}", CYAN, "-----------------------------------------------------------------------------------------------------", RESET);
    }

    println!();
    println!("{}=== End Basis Field Report ==={}", CYAN, RESET);

    Ok(())
}

pub async fn report_basis_groups(
    normalization_context: Arc<RwLock<NormalizationContext>>,
) -> Result<(), Errors> {
    let context_groups = {
        let lock = read_lock!(normalization_context);
        lock.context_groups.clone().ok_or_else(|| {
            Errors::DeficientNormalizationContextError(
                "Context groups not provided in meta context".to_string(),
            )
        })?
    };
    let basis_groups = {
        let lock = read_lock!(normalization_context);
        lock.basis_groups
            .as_ref()
            .ok_or_else(|| {
                Errors::DeficientNormalizationContextError(
                    "Basis groups not provided in meta context".to_string(),
                )
            })?
            .values()
            .cloned()
            .collect::<Vec<_>>()
    };

    println!(
        "{}=== Basis Group Report ({} groups) ==={}",
        MAGENTA,
        basis_groups.len(),
        RESET
    );

    for group in &basis_groups {
        let acyclic = group.acyclic_lineage.to_string();
        let lineage_desc = match (&group.lineage, &group.indexed_lineage) {
            (Some(l), Some(il)) => format!(
                "acyclic={} lineage={} indexed_lineage={}",
                acyclic,
                l.to_string(),
                il.to_string()
            ),
            (Some(l), None) => format!("acyclic={} lineage={}", acyclic, l.to_string()),
            (None, _) => format!("acyclic={}", acyclic),
        };

        let contexts = context_groups
            .get(&group.id)
            .map(|v| v.as_slice())
            .unwrap_or(&[]);

        println!("{}{}{}", MAGENTA, "-----------------------------------------------------------------------------------------------------", RESET);
        println!("{}--- Group [{}] ---{}", MAGENTA, lineage_desc, RESET);
        println!("{}  total contexts: {}{}", MAGENTA, contexts.len(), RESET);
        println!(
            "{}  prompts: {:?}{}",
            MAGENTA, group.metadata.prompts, RESET
        );
        println!("{}{}{}", MAGENTA, "-----------------------------------------------------------------------------------------------------", RESET);

        for (i, context) in contexts.iter().enumerate() {
            let fields: Vec<String> = context
                .data_node
                .fields
                .iter()
                .map(|(k, v)| format!("{}={:?}", k, v))
                .collect();
            println!("{}  [{}] {}{}", MAGENTA, i + 1, fields.join(", "), RESET);
        }

        println!();
    }

    println!("{}=== End Basis Group Report ==={}", MAGENTA, RESET);

    Ok(())
}

pub async fn report_basis_nodes(
    normalization_context: Arc<RwLock<NormalizationContext>>,
) -> Result<(), Errors> {
    let (context_groups, _context_to_group) =
        resolve_context_groups(Arc::clone(&normalization_context))?;

    let basis_groups = {
        let lock = read_lock!(normalization_context);
        lock.basis_groups
            .as_ref()
            .ok_or_else(|| {
                Errors::DeficientNormalizationContextError(
                    "Basis groups not provided in normalization context".to_string(),
                )
            })?
            .clone()
    };

    let basis_nodes = {
        let lock = read_lock!(normalization_context);
        lock.basis_nodes
            .as_ref()
            .ok_or_else(|| {
                Errors::DeficientNormalizationContextError(
                    "Basis nodes not provided in normalization context".to_string(),
                )
            })?
            .clone()
    };

    // Collect each distinct covered basis node once, with its contexts.
    let mut covered_nodes = std::collections::HashSet::new();
    let mut covered = Vec::new();

    for (group_id, contexts) in &context_groups {
        let basis_group = basis_groups.get(group_id).ok_or_else(|| {
            Errors::DeficientNormalizationContextError(format!(
                "Basis group not found for id {}",
                group_id.to_string()
            ))
        })?;

        let basis_lineage = basis_group.get_basis_lineage();

        let basis_node = basis_nodes
            .values()
            .find(|node| node.lineage == basis_lineage)
            .ok_or_else(|| {
                Errors::DeficientNormalizationContextError(format!(
                    "Basis node not found for lineage {}",
                    basis_lineage.to_string()
                ))
            })?;

        if covered_nodes.insert(basis_node.id.clone()) {
            covered.push((Arc::clone(basis_node), contexts.to_vec()));
        }
    }

    // Split into nodes with no transformations and nodes with at least one.
    let (empty, non_empty): (Vec<_>, Vec<_>) = covered
        .into_iter()
        .partition(|(node, _)| node.transformations.is_empty());

    println!("{}=== Basis Node Report ==={}", GREEN, RESET);
    println!(
        "{}Number of basis nodes: {} (empty transformations: {}, non-empty: {}){}",
        GREEN,
        basis_nodes.len(),
        empty.len(),
        non_empty.len(),
        RESET
    );
    println!();

    for (title, entries) in [
        ("Basis Nodes With Empty Transformations", &empty),
        ("Basis Nodes With Non-Empty Transformations", &non_empty),
    ] {
        println!("{}=== {} ({}) ==={}", GREEN, title, entries.len(), RESET);

        for (basis_node, contexts) in entries {
            println!("{}{}{}", GREEN, "-----------------------------------------------------------------------------------------------------", RESET);
            println!(
                "{}--- Node [{}] ---{}",
                GREEN,
                basis_node.id.to_string(),
                RESET
            );
            println!(
                "{}  lineage: {}{}",
                GREEN,
                basis_node.lineage.to_string(),
                RESET
            );
            println!(
                "{}  transformations: {} count{}",
                GREEN,
                basis_node.transformations.len(),
                RESET
            );
            println!(
                "{}  prompts: {:?}{}",
                GREEN, basis_node.metadata.prompts, RESET
            );
            println!("{}{}{}", GREEN, "-----------------------------------------------------------------------------------------------------", RESET);

            for (ctx_idx, context) in contexts.iter().take(20).enumerate() {
                println!("{}  [Context {}]{}", GREEN, ctx_idx + 1, RESET);
                println!(
                    "{}    Before: {:?}{}",
                    GREEN, context.data_node.fields, RESET
                );

                for (txn_idx, transformation) in basis_node.transformations.iter().enumerate() {
                    println!(
                        "{}    [Transformation {}] {}{}",
                        GREEN,
                        txn_idx + 1,
                        transformation.description,
                        RESET
                    );
                    println!(
                        "{}      field: {}, image: {}{}",
                        GREEN, transformation.field, transformation.image, RESET
                    );

                    match transformation.transform(Arc::clone(&context.data_node)) {
                        Ok(transformed) => {
                            println!("{}      After: {:?}{}", GREEN, transformed.fields, RESET);
                        }
                        Err(e) => {
                            println!("{}      Error: {:?}{}", GREEN, e, RESET);
                        }
                    }
                }

                println!();
            }

            println!();
        }

        println!("{}=== End {} ==={}", GREEN, title, RESET);
        println!();
    }

    println!("{}=== End Basis Node Report ==={}", GREEN, RESET);

    Ok(())
}

pub async fn report_basis_networks(
    normalization_context: Arc<RwLock<NormalizationContext>>,
) -> Result<(), Errors> {
    let basis_networks = {
        let lock = read_lock!(normalization_context);
        lock.basis_networks
            .as_ref()
            .ok_or_else(|| {
                Errors::DeficientNormalizationContextError(
                    "Basis networks not provided in normalization context".to_string(),
                )
            })?
            .values()
            .cloned()
            .collect::<Vec<Arc<BasisNetwork>>>()
    };

    let (meta_context, context_basis_node) = {
        let lock = read_lock!(normalization_context);
        (
            lock.meta_context.clone().ok_or_else(|| {
                Errors::DeficientNormalizationContextError(
                    "Meta context not provided in normalization context".to_string(),
                )
            })?,
            lock.context_basis_node.clone().ok_or_else(|| {
                Errors::DeficientNormalizationContextError(
                    "Context basis node lookup not provided in normalization context".to_string(),
                )
            })?,
        )
    };

    let mut rng = rand::rng();

    println!(
        "{}=== Basis Network Report ({} networks) ==={}",
        CYAN,
        basis_networks.len(),
        RESET
    );

    for network in basis_networks {
        let parent = Arc::new(RwLock::new(GraphNode::detached()));

        println!("{}{}{}", CYAN, "-----------------------------------------------------------------------------------------------------", RESET);
        println!(
            "{}--- Network [{}] ---{}",
            CYAN,
            network.id.to_string(),
            RESET
        );
        println!(
            "{}  basis nodes: {}{}",
            CYAN,
            network.basis_nodes.len(),
            RESET
        );
        println!(
            "{}  traversals: {}{}",
            CYAN,
            network.traversals.len(),
            RESET
        );
        println!("{}  shape: {:?}{}", CYAN, network.shape, RESET);
        println!("{}{}{}", CYAN, "-----------------------------------------------------------------------------------------------------", RESET);

        for (t_idx, traversal) in network.traversals.iter().enumerate() {
            println!(
                "{} traversal metadata: {:?}{}",
                CYAN, traversal.metadata, RESET
            );

            let (Some(left), Some(right)) = (
                &traversal.left_basis_lineage,
                &traversal.right_basis_lineage,
            ) else {
                println!(
                    "{}  [Traversal {}] missing lineage, skipping{}",
                    CYAN,
                    t_idx + 1,
                    RESET
                );
                continue;
            };
            let TraversalKind::XPath {
                xpath_ltr,
                xpath_rtl,
            } = &traversal.kind
            else {
                println!(
                    "{}  [Traversal {}] not an XPath traversal, skipping{}",
                    CYAN,
                    t_idx + 1,
                    RESET
                );
                continue;
            };

            println!("{}  [Traversal {}]{}", CYAN, t_idx + 1, RESET);
            println!("{}    ltr: {}{}", CYAN, xpath_ltr, RESET);
            println!("{}    rtl: {}{}", CYAN, xpath_rtl, RESET);

            for (label, source_lineage, expected_lineage, xpath_str) in [
                ("LTR", left, right, xpath_ltr),
                ("RTL", right, left, xpath_rtl),
            ] {
                let candidates: Vec<Arc<Context>> = meta_context
                    .contexts
                    .values()
                    .filter(|ctx| {
                        context_basis_node
                            .get(&ctx.id)
                            .map(|bn| {
                                bn.lineage == *source_lineage
                                    && network.basis_nodes.iter().any(|n| n.id == bn.id)
                            })
                            .unwrap_or(false)
                    })
                    .cloned()
                    .collect();

                println!(
                    "{}    --- {}: {} candidate source contexts, sampling up to 5 ---{}",
                    CYAN,
                    label,
                    candidates.len(),
                    RESET
                );

                let xpath: XPath = match xpath_str.parse() {
                    Ok(x) => x,
                    Err(e) => {
                        println!("{}      XPath parse error: {:?}{}", CYAN, e, RESET);
                        continue;
                    }
                };

                for (s_idx, source) in candidates.sample(&mut rng, 5).enumerate() {
                    println!(
                        "{}      [Sample {}] BEFORE traversal:{}",
                        CYAN,
                        s_idx + 1,
                        RESET
                    );
                    println!(
                        "{}        {}{}",
                        CYAN,
                        read_lock!(source.document_node).to_string(),
                        RESET
                    );

                    let values = match xpath.traverse(
                        Arc::clone(&normalization_context),
                        Arc::clone(&source.graph_node),
                        None,
                    ) {
                        Ok(v) => v,
                        Err(e) => {
                            println!("{}      XPath error: {:?}{}", CYAN, e, RESET);
                            continue;
                        }
                    };

                    if values.is_empty() {
                        println!(
                            "{}      Could not find target graph nodes within current network{}",
                            CYAN, RESET
                        );
                        continue;
                    }

                    println!(
                        "{}      AFTER traversal ({} result(s)):{}",
                        CYAN,
                        values.len(),
                        RESET
                    );

                    for value in values {
                        let graph_id = read_lock!(value.graph).id.clone();
                        let Some(target) = meta_context.contexts_lookup.get(&graph_id) else {
                            println!(
                                "{}        [no context for resulting graph node]{}",
                                CYAN, RESET
                            );
                            continue;
                        };

                        println!(
                            "{}        {}{}",
                            CYAN,
                            read_lock!(target.document_node).to_string(),
                            RESET
                        );

                        match context_basis_node.get(&target.id) {
                            None => println!(
                                "{}          WARNING: xpath located context that does not correspond to a basis node in any network{}",
                                CYAN, RESET
                            ),
                            Some(bn) if bn.lineage != *expected_lineage => println!(
                                "{}          WARNING: xpath located basis node that does not correspond to the traversal being applied (got {}, expected {}){}",
                                CYAN,
                                bn.lineage.to_string(),
                                expected_lineage.to_string(),
                                RESET
                            ),
                            Some(_) => {}
                        }
                    }
                    println!();
                }
            }
            println!();
        }

        match network.apply(Arc::clone(&normalization_context), Arc::clone(&parent)) {
            Ok(normal_meta_context) => {
                log::debug!(
                    "normal_meta_context contexts: {}",
                    normal_meta_context.contexts.len()
                );
                log::debug!(
                    "normal_meta_context contexts_lookup: {}",
                    normal_meta_context.contexts_lookup.len()
                );

                let format = DocumentFormat {
                    format_type: DocumentType::Json,
                    encoding: None,
                    indent: Some(2),
                    line_ending: None,
                    headers: None,
                    wrap_text: None,
                    exclude_nulls: None,
                    custom_delimiter: None,
                };
                match Document::from_normal_meta_context(&normal_meta_context, &format) {
                    Ok(document) => {
                        println!("{}{}{}", CYAN, document.data, RESET);
                    }
                    Err(e) => {
                        println!("{}  Error converting to document: {:?}{}", CYAN, e, RESET);
                    }
                }
            }
            Err(e) => {
                println!("{}  Error applying network: {:?}{}", CYAN, e, RESET);
            }
        }

        println!();
    }

    println!("{}=== End Basis Network Report ==={}", CYAN, RESET);

    Ok(())
}

pub async fn report_basis_graph(
    normalization_context: Arc<RwLock<NormalizationContext>>,
) -> Result<(), Errors> {
    let basis_graph = {
        let lock = read_lock!(normalization_context);
        lock.basis_graph.clone().ok_or_else(|| {
            Errors::DeficientNormalizationContextError(
                "Basis graph not provided in normalization context".to_string(),
            )
        })?
    };

    println!("{}=== Basis Graph Report ==={}", YELLOW, RESET);
    println!("{}{}{}", YELLOW, "-----------------------------------------------------------------------------------------------------", RESET);
    println!("{}  id: {}{}", YELLOW, basis_graph.id.to_string(), RESET);
    println!("{}  name: {:?}{}", YELLOW, basis_graph.name, RESET);
    println!(
        "{}  description: {:?}{}",
        YELLOW, basis_graph.description, RESET
    );
    println!(
        "{}  lineage: {}{}",
        YELLOW,
        basis_graph.lineage.to_string(),
        RESET
    );
    println!(
        "{}  roots: {}{}",
        YELLOW,
        basis_graph.graph_roots.len(),
        RESET
    );
    println!(
        "{}  prompts: {:?}{}",
        YELLOW, basis_graph.metadata.prompts, RESET
    );
    println!("{}{}{}", YELLOW, "-----------------------------------------------------------------------------------------------------", RESET);

    let mut stack: Vec<(Arc<RwLock<BasisGraphNode>>, usize)> = basis_graph
        .graph_roots
        .iter()
        .rev()
        .map(|root| (Arc::clone(root), 0))
        .collect();

    while let Some((node, depth)) = stack.pop() {
        let node = read_lock!(node);
        let indent = "  ".repeat(depth);
        let network = &node.basis_network;

        println!(
            "{}{}- Node [{}]{}",
            YELLOW,
            indent,
            node.id.to_string(),
            RESET
        );
        println!(
            "{}{}    network id: {}{}",
            YELLOW,
            indent,
            network.id.to_string(),
            RESET
        );
        println!("{}{}    name: {}{}", YELLOW, indent, network.name, RESET);
        println!(
            "{}{}    description: {}{}",
            YELLOW, indent, network.description, RESET
        );
        println!(
            "{}{}    lineage: {}{}",
            YELLOW,
            indent,
            network.lineage.to_string(),
            RESET
        );
        println!(
            "{}{}    shape: {:?}{}",
            YELLOW, indent, network.shape, RESET
        );
        println!(
            "{}{}    prompts: {:?}{}",
            YELLOW, indent, network.metadata.prompts, RESET
        );

        println!(
            "{}{}    basis nodes ({}):{}",
            YELLOW,
            indent,
            network.basis_nodes.len(),
            RESET
        );
        for basis_node in &network.basis_nodes {
            println!(
                "{}{}      - [{}] lineage={} transformations={}{}",
                YELLOW,
                indent,
                basis_node.id.to_string(),
                basis_node.lineage.to_string(),
                basis_node.transformations.len(),
                RESET
            );
            for transformation in &basis_node.transformations {
                println!(
                    "{}{}          * {} (field: {}, image: {}){}",
                    YELLOW,
                    indent,
                    transformation.description,
                    transformation.field,
                    transformation.image,
                    RESET
                );
            }
        }

        let child_ids: Vec<String> = node
            .children
            .iter()
            .map(|c| read_lock!(c).basis_network.id.to_string())
            .collect();
        println!(
            "{}{}    children: {}{}",
            YELLOW,
            indent,
            if child_ids.is_empty() {
                "none (leaf)".to_string()
            } else {
                format!("{} [{}]", child_ids.len(), child_ids.join(", "))
            },
            RESET
        );
    }

    println!();
    println!("{}=== End Basis Graph Report ==={}", YELLOW, RESET);

    Ok(())
}

pub async fn report_translation_nodes(
    translation_context: Arc<RwLock<TranslationContext>>,
) -> Result<(), Errors> {
    let translation_nodes = {
        let lock = read_lock!(translation_context);
        lock.translation_nodes
            .as_ref()
            .ok_or_else(|| {
                Errors::DeficientTranslationContextError(
                    "Translation nodes not provided in translation context".to_string(),
                )
            })?
            .clone()
    };

    println!("{}=== Translation Node Report ==={}", RED, RESET);
    println!(
        "{}Number of translation nodes: {}{}",
        RED,
        translation_nodes.len(),
        RESET
    );

    for (id, translation_node) in &translation_nodes {
        println!("{}{}{}", RED, "-----------------------------------------------------------------------------------------------------", RESET);
        println!("{}--- Node [{}] ---{}", RED, id.to_string(), RESET);
        println!(
            "{}  transformations: {} count{}",
            RED,
            translation_node.transformations.len(),
            RESET
        );

        for (txn_idx, transformation) in translation_node.transformations.iter().enumerate() {
            println!(
                "{}  [Transformation {}] {}{}",
                RED,
                txn_idx + 1,
                transformation.description,
                RESET
            );
            println!(
                "{}    field: {}, image: {}{}",
                RED, transformation.field, transformation.image, RESET
            );
            println!("{}    procedure: {}{}", RED, transformation.forward, RESET);
        }
    }

    println!();
    println!("{}=== End Translation Node Report ==={}", RED, RESET);

    Ok(())
}

pub async fn report_translated_graph(
    translation_context: Arc<RwLock<TranslationContext>>,
) -> Result<(), Errors> {
    let translated = {
        let lock = read_lock!(translation_context);
        lock.translated.clone().ok_or_else(|| {
            Errors::DeficientTranslationContextError(
                "Translated graph not provided in translation context".to_string(),
            )
        })?
    };

    println!("{}=== Translated Graph Report ==={}", ORANGE, RESET);
    println!("{}{}{}", ORANGE, "-----------------------------------------------------------------------------------------------------", RESET);
    println!(
        "{}  contexts: {}{}",
        ORANGE,
        translated.contexts.len(),
        RESET
    );
    println!(
        "{}  contexts_lookup: {}{}",
        ORANGE,
        translated.contexts_lookup.len(),
        RESET
    );
    println!(
        "{}  root id: {}{}",
        ORANGE,
        read_lock!(translated.graph_root).id.to_string(),
        RESET
    );
    println!("{}{}{}", ORANGE, "-----------------------------------------------------------------------------------------------------", RESET);

    let format = DocumentFormat {
        format_type: DocumentType::Json,
        encoding: None,
        indent: Some(2),
        line_ending: None,
        headers: None,
        wrap_text: None,
        exclude_nulls: None,
        custom_delimiter: None,
    };

    match Document::from_normal_meta_context(&translated, &format) {
        Ok(document) => {
            println!("{}{}{}", ORANGE, document.data, RESET);
        }
        Err(e) => {
            println!("{}  Error converting to document: {:?}{}", ORANGE, e, RESET);
        }
    }

    println!();
    println!("{}=== End Translated Graph Report ==={}", ORANGE, RESET);

    Ok(())
}
