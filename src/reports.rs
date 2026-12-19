use rand::seq::IndexedRandom;
use std::sync::{Arc, RwLock};

use crate::basis_graph::BasisGraphNode;
use crate::basis_network::BasisNetwork;
use crate::config::{ReportOut, CONFIG};
use crate::document::{Document, DocumentType};
use crate::document_format::DocumentFormat;
use crate::graph_node::GraphNode;
use crate::group_analysis::resolve_context_groups;
use crate::normalization_context::NormalizationContext;
use crate::prelude::*;
use crate::traversal::TraversalKind;
use crate::xpath::{Variables, XPath};

const CYAN: &str = "\x1b[36m";
const MAGENTA: &str = "\x1b[35m";
const GREEN: &str = "\x1b[32m";
const RESET: &str = "\x1b[0m";
const YELLOW: &str = "\x1b[33m";
const RED: &str = "\x1b[31m";
const ORANGE: &str = "\x1b[38;5;208m";
const LIME: &str = "\x1b[38;5;154m";

fn emit(msg: &str) {
    match read_lock!(CONFIG).dev.reports {
        ReportOut::Stdout => println!("{}", msg),
        ReportOut::Log => log::info!("{}", strip_ansi(msg)),
        ReportOut::Off => {}
    }
}

macro_rules! report {
    ($($arg:tt)*) => ({
        emit(&format!($($arg)*));
    });
}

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

    report!(
        "{}=== Basis Field Report ({} fields) ==={}",
        CYAN,
        basis_fields.len(),
        RESET
    );
    report!(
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

        report!("{}-----------------------------------------------------------------------------------------------------{}", CYAN, RESET);
        report!("{}--- Field [{}] ---{}", CYAN, field.name, RESET);
        report!("{}  id: {}{}", CYAN, field.id.to_string(), RESET);
        report!(
            "{}  contexts with field: {} / {} ({:.1}%){}",
            CYAN,
            contexts_with_field,
            meta_context.contexts.len(),
            percentage,
            RESET
        );
        report!(
            "{}  subgraph_hash: {}{}",
            CYAN,
            field.acyclic_subgraph_hash,
            RESET
        );
        report!("{}  prompts: {:?}{}", CYAN, field.metadata.prompts, RESET);
        report!("{}-----------------------------------------------------------------------------------------------------{}", CYAN, RESET);
    }

    report!("");
    report!("{}=== End Basis Field Report ==={}", CYAN, RESET);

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

    report!(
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

        report!("{}-----------------------------------------------------------------------------------------------------{}", MAGENTA, RESET);
        report!("{}--- Group [{}] ---{}", MAGENTA, lineage_desc, RESET);
        report!("{}  total contexts: {}{}", MAGENTA, contexts.len(), RESET);
        report!(
            "{}  prompts: {:?}{}",
            MAGENTA,
            group.metadata.prompts,
            RESET
        );
        report!("{}-----------------------------------------------------------------------------------------------------{}", MAGENTA, RESET);

        for (i, context) in contexts.iter().enumerate() {
            let fields: Vec<String> = context
                .data_node
                .fields
                .iter()
                .map(|(k, v)| format!("{}={:?}", k, v))
                .collect();
            report!("{}  [{}] {}{}", MAGENTA, i + 1, fields.join(", "), RESET);
        }

        report!("");
    }

    report!("{}=== End Basis Group Report ==={}", MAGENTA, RESET);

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

    report!("{}=== Basis Node Report ==={}", GREEN, RESET);
    report!(
        "{}Number of basis nodes: {} (empty transformations: {}, non-empty: {}){}",
        GREEN,
        basis_nodes.len(),
        empty.len(),
        non_empty.len(),
        RESET
    );
    report!("");

    for (title, entries) in [
        ("Basis Nodes With Empty Transformations", &empty),
        ("Basis Nodes With Non-Empty Transformations", &non_empty),
    ] {
        report!("{}=== {} ({}) ==={}", GREEN, title, entries.len(), RESET);

        for (basis_node, contexts) in entries {
            report!("{}-----------------------------------------------------------------------------------------------------{}", GREEN, RESET);
            report!(
                "{}--- Node [{}] ---{}",
                GREEN,
                basis_node.id.to_string(),
                RESET
            );
            report!(
                "{}  lineage: {}{}",
                GREEN,
                basis_node.lineage.to_string(),
                RESET
            );
            report!(
                "{}  transformations: {} count{}",
                GREEN,
                basis_node.transformations.len(),
                RESET
            );
            report!(
                "{}  prompts: {:?}{}",
                GREEN,
                basis_node.metadata.prompts,
                RESET
            );
            report!("{}-----------------------------------------------------------------------------------------------------{}", GREEN, RESET);

            for (ctx_idx, context) in contexts.iter().take(20).enumerate() {
                report!("{}  [Context {}]{}", GREEN, ctx_idx + 1, RESET);
                report!(
                    "{}    Before: {:?}{}",
                    GREEN,
                    context.data_node.fields,
                    RESET
                );

                for (txn_idx, transformation) in basis_node.transformations.iter().enumerate() {
                    report!(
                        "{}    [Transformation {}] {}{}",
                        GREEN,
                        txn_idx + 1,
                        transformation.description,
                        RESET
                    );
                    report!(
                        "{}      field: {}, image: {}{}",
                        GREEN,
                        transformation.field,
                        transformation.image,
                        RESET
                    );

                    match transformation.transform(Arc::clone(&context.data_node)) {
                        Ok(transformed) => {
                            report!("{}      After: {:?}{}", GREEN, transformed.fields, RESET);
                        }
                        Err(e) => {
                            report!("{}      Error: {:?}{}", GREEN, e, RESET);
                        }
                    }
                }

                report!("");
            }

            report!("");
        }

        report!("{}=== End {} ==={}", GREEN, title, RESET);
        report!("");
    }

    report!("{}=== End Basis Node Report ==={}", GREEN, RESET);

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

    report!(
        "{}=== Basis Network Report ({} networks) ==={}",
        CYAN,
        basis_networks.len(),
        RESET
    );

    for network in basis_networks {
        let parent = Arc::new(RwLock::new(GraphNode::detached()));

        report!("{}-----------------------------------------------------------------------------------------------------{}", CYAN, RESET);
        report!(
            "{}--- Network [{}] ---{}",
            CYAN,
            network.id.to_string(),
            RESET
        );
        report!(
            "{}--- Lineage [{}] ---{}",
            CYAN,
            network.lineage.to_string(),
            RESET
        );
        report!(
            "{}  basis nodes: {}{}",
            CYAN,
            network.basis_nodes.len(),
            RESET
        );
        report!(
            "{}  traversals: {}{}",
            CYAN,
            network.traversals.len(),
            RESET
        );
        report!("{}  shape: {:?}{}", CYAN, network.shape, RESET);
        report!("{}-----------------------------------------------------------------------------------------------------{}", CYAN, RESET);

        report!("{}  basis node lineages:{}", CYAN, RESET);
        for basis_node in &network.basis_nodes {
            report!(
                "{}    [{}] {}{}",
                CYAN,
                basis_node.id.to_string(),
                basis_node.lineage.to_string(),
                RESET
            );
        }

        for (t_idx, traversal) in network.traversals.iter().enumerate() {
            report!(
                "{} traversal metadata: {:?}{}",
                CYAN,
                traversal.metadata,
                RESET
            );

            let (Some(left), Some(right)) = (
                &traversal.left_basis_lineage,
                &traversal.right_basis_lineage,
            ) else {
                report!(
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
                report!(
                    "{}  [Traversal {}] not an XPath traversal, skipping{}",
                    CYAN,
                    t_idx + 1,
                    RESET
                );
                continue;
            };

            report!("{}  [Traversal {}]{}", CYAN, t_idx + 1, RESET);
            report!("{}    ltr: {}{}", CYAN, xpath_ltr, RESET);
            report!("{}    rtl: {}{}", CYAN, xpath_rtl, RESET);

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

                report!(
                    "{}    --- {}: {} candidate source contexts, sampling up to 5 ---{}",
                    CYAN,
                    label,
                    candidates.len(),
                    RESET
                );

                let xpath: XPath = match xpath_str.parse() {
                    Ok(x) => x,
                    Err(e) => {
                        report!("{}      XPath parse error: {:?}{}", CYAN, e, RESET);
                        continue;
                    }
                };

                for (s_idx, source) in candidates.sample(&mut rng, 5).enumerate() {
                    report!(
                        "{}      [Sample {}] BEFORE traversal:{}",
                        CYAN,
                        s_idx + 1,
                        RESET
                    );
                    report!(
                        "{}        {}{}",
                        CYAN,
                        read_lock!(source.document_node).to_string(),
                        RESET
                    );

                    let values = match xpath.traverse(
                        Arc::clone(&normalization_context),
                        Arc::clone(&source.graph_node),
                        &Variables::new(),
                        None,
                    ) {
                        Ok(v) => v,
                        Err(e) => {
                            report!("{}      XPath error: {:?}{}", CYAN, e, RESET);
                            continue;
                        }
                    };

                    if values.is_empty() {
                        report!(
                            "{}      Could not find target graph nodes within current network{}",
                            CYAN,
                            RESET
                        );
                        continue;
                    }

                    report!(
                        "{}      AFTER traversal ({} result(s)):{}",
                        CYAN,
                        values.len(),
                        RESET
                    );

                    for value in values {
                        let graph_id = read_lock!(value.graph).id.clone();
                        let Some(target) = meta_context.contexts_lookup.get(&graph_id) else {
                            report!(
                                "{}        [no context for resulting graph node]{}",
                                CYAN,
                                RESET
                            );
                            continue;
                        };

                        report!(
                            "{}        {}{}",
                            CYAN,
                            read_lock!(target.document_node).to_string(),
                            RESET
                        );

                        match context_basis_node.get(&target.id) {
                            None => report!(
                                "{}          WARNING: xpath located context that does not correspond to a basis node in any network{}",
                                CYAN, RESET
                            ),
                            Some(bn) if bn.lineage != *expected_lineage => report!(
                                "{}          WARNING: xpath located basis node that does not correspond to the traversal being applied (got {}, expected {}){}",
                                CYAN,
                                bn.lineage.to_string(),
                                expected_lineage.to_string(),
                                RESET
                            ),
                            Some(_) => {}
                        }
                    }
                    report!("");
                }
            }
            report!("");
        }

        match network.apply(Arc::clone(&normalization_context), Arc::clone(&parent), None) {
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
                        report!("{}{}{}", CYAN, document.data, RESET);
                    }
                    Err(e) => {
                        report!("{}  Error converting to document: {:?}{}", CYAN, e, RESET);
                    }
                }
            }
            Err(e) => {
                report!("{}  Error applying network: {:?}{}", CYAN, e, RESET);
            }
        }

        report!("");
    }

    report!("{}=== End Basis Network Report ==={}", CYAN, RESET);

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

    report!("{}=== Basis Graph Report ==={}", YELLOW, RESET);
    report!("{}-----------------------------------------------------------------------------------------------------{}", YELLOW, RESET);
    report!("{}  id: {}{}", YELLOW, basis_graph.id.to_string(), RESET);
    report!("{}  name: {:?}{}", YELLOW, basis_graph.name, RESET);
    report!(
        "{}  description: {:?}{}",
        YELLOW,
        basis_graph.description,
        RESET
    );
    report!(
        "{}  lineage: {}{}",
        YELLOW,
        basis_graph.lineage.to_string(),
        RESET
    );
    report!(
        "{}  roots: {}{}",
        YELLOW,
        basis_graph.graph_roots.len(),
        RESET
    );
    report!(
        "{}  prompts: {:?}{}",
        YELLOW,
        basis_graph.metadata.prompts,
        RESET
    );
    report!("{}-----------------------------------------------------------------------------------------------------{}", YELLOW, RESET);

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

        report!(
            "{}{}- Node [{}]{}",
            YELLOW,
            indent,
            node.id.to_string(),
            RESET
        );
        report!(
            "{}{}    network id: {}{}",
            YELLOW,
            indent,
            network.id.to_string(),
            RESET
        );
        report!("{}{}    name: {}{}", YELLOW, indent, network.name, RESET);
        report!(
            "{}{}    description: {}{}",
            YELLOW,
            indent,
            network.description,
            RESET
        );
        report!(
            "{}{}    lineage: {}{}",
            YELLOW,
            indent,
            network.lineage.to_string(),
            RESET
        );
        report!(
            "{}{}    shape: {:?}{}",
            YELLOW,
            indent,
            network.shape,
            RESET
        );
        report!(
            "{}{}    prompts: {:?}{}",
            YELLOW,
            indent,
            network.metadata.prompts,
            RESET
        );

        report!(
            "{}{}    basis nodes ({}):{}",
            YELLOW,
            indent,
            network.basis_nodes.len(),
            RESET
        );
        for basis_node in &network.basis_nodes {
            report!(
                "{}{}      - [{}] lineage={} transformations={}{}",
                YELLOW,
                indent,
                basis_node.id.to_string(),
                basis_node.lineage.to_string(),
                basis_node.transformations.len(),
                RESET
            );
            for transformation in &basis_node.transformations {
                report!(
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
        report!(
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

    report!("");
    report!("{}=== End Basis Graph Report ==={}", YELLOW, RESET);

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

    report!("{}=== Translation Node Report ==={}", RED, RESET);
    report!(
        "{}Number of translation nodes: {}{}",
        RED,
        translation_nodes.len(),
        RESET
    );

    for (id, translation_node) in &translation_nodes {
        report!("{}-----------------------------------------------------------------------------------------------------{}", RED, RESET);
        report!("{}--- Node [{}] ---{}", RED, id.to_string(), RESET);
        report!(
            "{}  transformations: {} count{}",
            RED,
            translation_node.transformations.len(),
            RESET
        );

        for (txn_idx, transformation) in translation_node.transformations.iter().enumerate() {
            report!(
                "{}  [Transformation {}] {}{}",
                RED,
                txn_idx + 1,
                transformation.description,
                RESET
            );
            report!(
                "{}    field: {}, image: {}{}",
                RED,
                transformation.field,
                transformation.image,
                RESET
            );
            report!("{}    procedure: {}{}", RED, transformation.forward, RESET);
        }
    }

    report!("");
    report!("{}=== End Translation Node Report ==={}", RED, RESET);

    Ok(())
}

pub async fn report_translated_graph(
    translation_context: Arc<RwLock<TranslationContext>>,
) -> Result<(), Errors> {
    let translated_graphs = {
        let lock = read_lock!(translation_context);
        lock.translated.clone()
    };

    report!("{}=== Translated Graph Report ==={}", ORANGE, RESET);
    report!(
        "{}  translations: {}{}",
        ORANGE,
        translated_graphs.len(),
        RESET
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

    for (index, translated) in translated_graphs.iter().enumerate() {
        report!("{}-----------------------------------------------------------------------------------------------------{}", ORANGE, RESET);
        report!("{}  translation: {}{}", ORANGE, index, RESET);
        report!(
            "{}  contexts: {}{}",
            ORANGE,
            translated.contexts.len(),
            RESET
        );
        report!(
            "{}  contexts_lookup: {}{}",
            ORANGE,
            translated.contexts_lookup.len(),
            RESET
        );
        report!(
            "{}  root id: {}{}",
            ORANGE,
            read_lock!(translated.graph_root).id.to_string(),
            RESET
        );
        report!("{}-----------------------------------------------------------------------------------------------------{}", ORANGE, RESET);

        match Document::from_normal_meta_context(translated, &format) {
            Ok(document) => {
                report!("{}{}{}", ORANGE, document.data, RESET);
            }
            Err(e) => {
                report!("{}  Error converting to document: {:?}{}", ORANGE, e, RESET);
            }
        }
    }

    report!("");
    report!("{}=== End Translated Graph Report ==={}", ORANGE, RESET);

    Ok(())
}

pub async fn report_translation_initialization(
    translation_context: Arc<RwLock<TranslationContext>>,
) -> Result<(), Errors> {
    let (source, target) = {
        let lock = read_lock!(translation_context);
        (lock.source.clone(), lock.target.clone())
    };

    let format = DocumentFormat::default(); // Json

    report!("{}=== Translation Initialization Report ==={}", GREEN, RESET);

    for (label, contexts) in [("Source", &source), ("Target", &target)] {
        for (idx, normalization_context) in contexts.iter().enumerate() {
            let normalized = {
                let lock = read_lock!(normalization_context);
                lock.normalized
                    .as_ref()
                    .ok_or_else(|| {
                        Errors::DeficientNormalizationContextError(format!(
                            "{} normalized graph [{}] not provided in normalization context",
                            label, idx
                        ))
                    })?
                    .clone()
            };

            let document = Document::from_normal_meta_context(&normalized, &format)?;
            let value: serde_json::Value = serde_json::from_str(&document.data)?;
            let pretty = serde_json::to_string_pretty(&value)?;

            report!("{}--- {} normalized graph [{}] ---{}", GREEN, label, idx, RESET);
            report!("{}{}{}", GREEN, pretty, RESET);
        }
    }

    Ok(())
}

pub async fn report_translation_networks(
    translation_context: Arc<RwLock<TranslationContext>>,
) -> Result<(), Errors> {
    let translation_networks = {
        let lock = read_lock!(translation_context);
        lock.translation_networks
            .as_ref()
            .ok_or_else(|| {
                Errors::DeficientTranslationContextError(
                    "Translation networks not provided in translation context".to_string(),
                )
            })?
            .clone()
    };

    report!("{}=== Translation Network Report ==={}", LIME, RESET);
    report!(
        "{}Number of translation networks: {}{}",
        LIME,
        translation_networks.len(),
        RESET
    );

    for (id, translation_network) in &translation_networks {
        report!("{}-----------------------------------------------------------------------------------------------------{}", LIME, RESET);
        report!("{}--- Network [{}] ---{}", LIME, id.to_string(), RESET);
        report!(
            "{}  left lineage: {}{}",
            LIME,
            translation_network.left_lineage.to_string(),
            RESET
        );
        report!(
            "{}  right lineage: {}{}",
            LIME,
            translation_network.right_lineage.to_string(),
            RESET
        );
        report!(
            "{}  prompts: {} count{}",
            LIME,
            translation_network.metadata.prompts.len(),
            RESET
        );

        for (prompt_idx, prompt) in translation_network.metadata.prompts.iter().enumerate() {
            report!(
                "{}    [Prompt {}] {:?}{}",
                LIME,
                prompt_idx + 1,
                prompt.to_string(),
                RESET
            );
        }
    }

    report!("");
    report!("{}=== End Translation Network Report ==={}", LIME, RESET);

    Ok(())
}

fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for c2 in chars.by_ref() {
                if c2.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}
