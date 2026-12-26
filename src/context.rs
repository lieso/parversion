use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashSet};
use std::sync::{Arc, RwLock};

use crate::basis_node::BasisNode;
use crate::data_node::DataNode;
use crate::document::{Document, DocumentType};
use crate::document_format::DocumentFormat;
use crate::document_node::DocumentNode;
use crate::graph_node::{Graph, GraphNode, GraphNodeID};
use crate::network::Network;
use crate::normalization_context::NormalizationContext;
use crate::prelude::*;

#[derive(Clone, Debug)]
pub struct Context {
    pub id: ContextID,
    pub document_node: Arc<RwLock<DocumentNode>>,
    pub graph_node: Arc<RwLock<GraphNode>>,
    pub data_node: Arc<DataNode>,
    pub network: Arc<Network>,
}

impl Context {
    pub fn generate_context_string_translation(
        &self,
        normalization_context: Arc<RwLock<NormalizationContext>>,
        basis_node: Arc<BasisNode>,
    ) -> Result<String, Errors> {
        let meta_context = {
            let lock = read_lock!(normalization_context);
            lock.meta_context
                .as_ref()
                .ok_or_else(|| Errors::DeficientNormalizationContextError(
                        "Meta context not provided in normalization context".to_string(),
                ))?
                .clone()
        };

        let spatial_context = self.generate_spatial_context(Arc::clone(&normalization_context))?;
        let positional_context = self.generate_positional_context(&meta_context)?;

        let mut extracted_data = String::new();
        for transformation in &basis_node.transformations {
            let transformed = transformation.transform(self.data_node.clone())?;
            for value in transformed.fields.get(&transformation.image) {
                extracted_data.push_str(&format!(
                    "[NAME]\n{}\n\n[TYPE]\n{}\n\n[VALUE]\n{}\n\n",
                    transformation.image,
                    value.type_name(),
                    value.truncate(),
                ));
            }
        }

        Ok(format!(
                r##"
[SPATIAL CONTEXT]
{}

[POSITIONAL CONTEXT]
{}

[EXTRACTED DATA]
{}
"##,
spatial_context, positional_context, extracted_data
        ))
    }

    pub fn generate_context_string_translation_node(
        &self,
        normalization_context: Arc<RwLock<NormalizationContext>>,
    ) -> Result<String, Errors> {
        let basis_node: Arc<BasisNode> = {
            let lock = read_lock!(normalization_context);
            lock.context_basis_node
                .as_ref()
                .ok_or_else(|| Errors::DeficientNormalizationContextError(
                    "Context to basis node mapping not provided in normalization context".to_string(),
                ))?
                .get(&self.id)
                .cloned()
                .ok_or_else(|| Errors::UnexpectedError(
                    "Expected context to have a basis node".to_string()
                ))?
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

        let spatial_context: String =
            self.generate_spatial_context(Arc::clone(&normalization_context))?;
        let positional_context: String = self.generate_positional_context(&meta_context)?;

        let mut transformed_context = String::new();

        for transformation in &basis_node.transformations {
            let transformed = transformation.transform(self.data_node.clone())?;

            for value in transformed.fields.get(&transformation.image) {
                let truncated = value.truncate();
                transformed_context
                    .push_str(&format!("{} => {}\n", transformation.image, truncated));
            }
        }

        let result = format!(
r##"
[NODE ID]
{}

[SPATIAL CONTEXT]
{}

[POSITIONAL CONTEXT]
{}

[EXTRACTED DATA]
{}
"##, basis_node.id.to_string(), spatial_context, positional_context, transformed_context);

        Ok(result)
    }

    pub fn generate_context_string_traversal(
        self: &Arc<Self>,
        normalization_context: Arc<RwLock<NormalizationContext>>,
        basis_node: Arc<BasisNode>,
        other_contexts: &[Arc<Context>],
    ) -> Result<String, Errors> {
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

        let mut contexts = other_contexts.to_vec();
        contexts.push(Arc::clone(self));

        let spatial_context = Self::generate_spatial_context_multi(
            Arc::clone(&normalization_context),
            contexts.clone(),
            Some(self.id.clone()),
        )?;
        let positional_context: String = self.generate_positional_context(&meta_context)?;

        let mut transformed_context = String::new();
        for transformation in &basis_node.transformations {
            let transformed = transformation.transform(self.data_node.clone())?;

            for value in transformed.fields.get(&transformation.image) {
                let truncated = value.truncate();

                if truncated.is_empty() {
                    return Err(Errors::UnexpectedError("Basis node transformation resulting in an empty value during context string generation".to_string()));
                }

                transformed_context
                    .push_str(&format!("{} => {}\n", transformation.image, truncated));
            }
        }

        let result = format!(
            r##"
[SPATIAL CONTEXT]
{}

[POSITIONAL CONTEXT]
{}

[TRANSFORMED FIELDS]
{}
"##,
            spatial_context, positional_context, transformed_context
        );

        Ok(result)
    }

    pub fn generate_context_string_network_relationship(
        normalization_context: Arc<RwLock<NormalizationContext>>,
        contexts: Vec<Arc<Context>>,
    ) -> Result<String, Errors> {
        let spatial_context = Self::generate_spatial_context_multi(
            Arc::clone(&normalization_context),
            contexts.clone(),
            None,
        )?;

        let result = format!(
            r##"
[SPATIAL CONTEXT]
{}
"##,
            spatial_context
        );

        Ok(result)
    }

    pub fn generate_context_string_basis_node(
        &self,
        normalization_context: Arc<RwLock<NormalizationContext>>,
    ) -> Result<String, Errors> {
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

        let spatial_context: String =
            self.generate_spatial_context(Arc::clone(&normalization_context))?;
        let positional_context: String = self.generate_positional_context(&meta_context)?;

        let fields_context: String = basis_fields.iter().fold(String::new(), |acc, item| {
            let field = item.name.clone();
            let values = self.data_node.fields.get(&field);

            if values.is_empty() {
                acc
            } else {
                let values_context = values
                    .iter()
                    .map(|v| {
                        let s = v.to_string();
                        if s.len() > 400 {
                            format!("{}...", s.chars().take(397).collect::<String>())
                        } else {
                            s
                        }
                    })
                    .filter(|v| !v.is_empty())
                    .collect::<Vec<_>>()
                    .join(",");

                if values_context.is_empty() {
                    return acc;
                }

                if acc.is_empty() {
                    format!("FIELD: {}, VALUE: {}", field, values_context)
                } else {
                    format!("{}\nFIELD: {}, VALUE: {}", acc, field, values_context)
                }
            }
        });

        let result = format!(
            r##"
[SPATIAL CONTEXT]
{}

[POSITIONAL CONTEXT]
{}

[EXTRACTED FIELDS]
{}
"##,
            spatial_context, positional_context, fields_context
        );

        Ok(result)
    }

    pub fn generate_context_string_basis_network(
        &self,
        normalization_context: Arc<RwLock<NormalizationContext>>,
        basis_node: Arc<BasisNode>,
    ) -> Result<String, Errors> {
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

        let spatial_context: String =
            self.generate_spatial_context(Arc::clone(&normalization_context))?;
        let positional_context: String = self.generate_positional_context(&meta_context)?;

        let mut transformed_context = String::new();

        for transformation in &basis_node.transformations {
            let transformed = transformation.transform(self.data_node.clone())?;

            for value in transformed.fields.get(&transformation.image) {
                let truncated = value.truncate();
                transformed_context
                    .push_str(&format!("{} => {}\n", transformation.image, truncated));
            }
        }

        let result = format!(
            r##"
[SPATIAL CONTEXT]
{}

[POSITIONAL CONTEXT]
{}

[TRANSFORMED FIELDS]
{}
"##,
            spatial_context, positional_context, transformed_context
        );

        Ok(result)
    }

    pub fn generate_context_string_node_relationship(
        &self,
        normalization_context: Arc<RwLock<NormalizationContext>>,
        basis_node: Arc<BasisNode>,
    ) -> Result<String, Errors> {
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

        let spatial_context: String =
            self.generate_spatial_context(Arc::clone(&normalization_context))?;
        let positional_context: String = self.generate_positional_context(&meta_context)?;

        let mut transformed_context = String::new();
        for transformation in &basis_node.transformations {
            let transformed = transformation.transform(self.data_node.clone())?;

            for value in transformed.fields.get(&transformation.image) {
                let truncated = value.truncate();

                if truncated.is_empty() {
                    return Err(Errors::UnexpectedError("Basis node transformation resulting in an empty value during context string generation".to_string()));
                }

                transformed_context
                    .push_str(&format!("{} => {}\n", transformation.image, truncated));
            }
        }

        let result = format!(
            r##"
[SPATIAL CONTEXT]
{}

[POSITIONAL CONTEXT]
{}

[TRANSFORMED FIELDS]
{}
"##,
            spatial_context, positional_context, transformed_context
        );

        Ok(result)
    }

    pub fn generate_context_string_basis_group(
        &self,
        normalization_context: Arc<RwLock<NormalizationContext>>,
    ) -> Result<String, Errors> {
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

        let spatial_context: String =
            self.generate_spatial_context(Arc::clone(&normalization_context))?;
        let positional_context: String = self.generate_positional_context(&meta_context)?;

        let fields_context: String = self
            .data_node
            .fields
            .iter()
            .fold(String::new(), |acc, (field, value)| {
                format!("{}\nFIELD: {}, VALUE: {}", acc, field, value)
            });

        let result = format!(
            r##"
[SPATIAL CONTEXT]
{}

[POSITIONAL CONTEXT]
{}

[EXTRACTED FIELDS]{}
"##,
            spatial_context, positional_context, fields_context
        );

        Ok(result)
    }

    pub fn generate_context_string(
        &self,
        normalization_context: Arc<RwLock<NormalizationContext>>,
    ) -> Result<String, Errors> {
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
        let spatial_context: String =
            self.generate_spatial_context(Arc::clone(&normalization_context))?;
        let positional_context: String = self.generate_positional_context(&meta_context)?;

        let result = format!(
            r##"
[SPATIAL CONTEXT]
{}

[POSITIONAL CONTEXT]
{}
"##,
            spatial_context, positional_context
        );

        Ok(result)
    }

    fn generate_positional_context(&self, meta_context: &MetaContext) -> Result<String, Errors> {
        match meta_context.document_type {
            DocumentType::Json => self.generate_positional_context_json(meta_context),
            DocumentType::Html => self.generate_positional_context_html(meta_context),
            _ => unimplemented!(),
        }
    }

    fn generate_positional_context_html(
        &self,
        meta_context: &MetaContext,
    ) -> Result<String, Errors> {
        let xpath = {
            let lock = read_lock!(self.graph_node);
            lock.to_xpath(meta_context)?
        };

        Ok(xpath.to_string())
    }

    fn generate_positional_context_json(
        &self,
        meta_context: &MetaContext,
    ) -> Result<String, Errors> {
        let root_to_target = get_path_to_target(Arc::clone(&self.graph_node));
        let context_string = root_to_target.iter().fold(String::new(), |acc, graph| {
            let current_context = meta_context
                .contexts_lookup
                .get(&read_lock!(graph).id)
                .unwrap();

            if current_context.network.name.is_empty() {
                acc
            } else if acc.is_empty() {
                current_context.network.name.to_string()
            } else {
                format!("{} -> {}", acc, current_context.network.name)
            }
        });
        if self.data_node.fields.is_empty() {
            if self.network.name.is_empty() {
                panic!("network name is empty");
            } else if context_string.is_empty() {
                let positional_context = self.network.name.to_string();
                return Ok(positional_context);
            } else {
                let positional_context = format!("{} -> {}", context_string, self.network.name);
                return Ok(positional_context);
            }
        }

        let context_strings: Vec<String> = self
            .data_node
            .fields
            .keys()
            .map(|key| format!("{} -> {}", context_string, key))
            .collect();

        Ok(context_strings.join("\n"))
    }

    pub fn generate_spatial_context(
        &self,
        normalization_context: Arc<RwLock<NormalizationContext>>,
    ) -> Result<String, Errors> {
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
        let spatial_context_size = {
            let lock = read_lock!(normalization_context);
            lock.spatial_context_size
        };

        let mut neighbourhood = HashSet::new();
        traverse_structural_envelope(self.clone(), &mut neighbourhood, spatial_context_size);

        let target_id = read_lock!(self.graph_node).id.clone();
        let target_ids: HashSet<GraphNodeID> = HashSet::from([target_id]);

        let partial_document = Document::from_meta_context(
            &meta_context,
            &DocumentFormat {
                format_type: meta_context.document_type.clone(),
                encoding: Some(String::from("UTF-8")),
                indent: None,
                line_ending: None,
                headers: None,
                wrap_text: None,
                exclude_nulls: None,
                custom_delimiter: None,
            },
            Some(&neighbourhood),
            Some(&target_ids),
        )?;

        Ok(partial_document.to_string())
    }

    pub fn generate_spatial_context_multi(
        normalization_context: Arc<RwLock<NormalizationContext>>,
        contexts: Vec<Arc<Context>>,
        target_context_id: Option<ContextID>,
    ) -> Result<String, Errors> {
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
        let spatial_context_size = {
            let lock = read_lock!(normalization_context);
            lock.spatial_context_size
        };

        let mut neighbourhood = HashSet::new();
        let mut target_ids: HashSet<GraphNodeID> = HashSet::new();

        for context in contexts {
            let mut envelope: HashSet<GraphNodeID> = HashSet::new();
            traverse_structural_envelope(
                context.as_ref().clone(),
                &mut envelope,
                spatial_context_size,
            );
            neighbourhood.extend(envelope);

            if let Some(ref target_context_id) = target_context_id {
                if *target_context_id == context.id {
                    target_ids.insert(read_lock!(context.graph_node).id.clone());
                }
            } else {
                target_ids.insert(read_lock!(context.graph_node).id.clone());
            }
        }

        let partial_document = Document::from_meta_context(
            &meta_context,
            &DocumentFormat {
                format_type: meta_context.document_type.clone(),
                encoding: Some(String::from("UTF-8")),
                indent: None,
                line_ending: None,
                headers: None,
                wrap_text: None,
                exclude_nulls: None,
                custom_delimiter: None,
            },
            Some(&neighbourhood),
            Some(&target_ids),
        )?;

        Ok(partial_document.to_string())
    }
}

impl Context {
    pub fn get_indexed_lineage(&self, depth: usize) -> Option<Lineage> {
        let graph_node = read_lock!(self.graph_node);

        {
            let cache = read_lock!(graph_node.indexed_lineages);
            if let Some(lineage) = cache.get(&depth) {
                return Some(lineage.clone());
            }
        }

        if let Some(lineage) = graph_node.get_indexed_lineage_at_depth(depth) {
            let mut cache = write_lock!(graph_node.indexed_lineages);
            cache.insert(depth, lineage.clone());
            Some(lineage)
        } else {
            None
        }
    }
}

fn get_path_to_target(target_node: Graph) -> Vec<Graph> {
    let mut ancestors: Vec<Graph> = Vec::new();
    let mut current_parents = read_lock!(target_node).parents.clone();

    while !current_parents.is_empty() {
        let parent = current_parents[0].clone();
        ancestors.push(parent.clone());
        current_parents = read_lock!(parent).parents.clone();
    }

    ancestors.reverse();
    ancestors
}

#[derive(Clone)]
struct QueueItem {
    cost: usize,
    node: Graph,
    came_from_id: Option<ID>,
}

impl PartialEq for QueueItem {
    fn eq(&self, other: &Self) -> bool {
        self.cost == other.cost
    }
}
impl Eq for QueueItem {}
impl PartialOrd for QueueItem {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(other.cost.cmp(&self.cost))
    }
}
impl Ord for QueueItem {
    fn cmp(&self, other: &Self) -> Ordering {
        other.cost.cmp(&self.cost)
    }
}

fn traverse_structural_envelope(
    context: Context,
    neighbourhood: &mut HashSet<GraphNodeID>,
    max_neighbours: usize,
) {
    let target_node = context.graph_node;

    let mut queue: BinaryHeap<QueueItem> = BinaryHeap::new();

    queue.push(QueueItem {
        cost: 0,
        node: Arc::clone(&target_node),
        came_from_id: None,
    });

    while let Some(item) = queue.pop() {
        let lock = read_lock!(item.node);

        // Standard Dijkstra: if we already finalized this node, skip it
        if neighbourhood.contains(&lock.id) {
            continue;
        }

        neighbourhood.insert(lock.id.clone());

        if neighbourhood.len() >= max_neighbours {
            return;
        }

        // 1. Traverse UP to parents (Cost always increases by 1)
        for parent in &lock.parents {
            let parent_lock = read_lock!(parent);
            if !neighbourhood.contains(&parent_lock.id) {
                queue.push(QueueItem {
                    cost: item.cost + 1,
                    node: Arc::clone(parent),
                    came_from_id: Some(lock.id.clone()),
                });
            }
        }

        // 2. Traverse DOWN / ACROSS to children
        // First, check if we arrived at this parent from one of its children
        let mut source_index = None;
        if let Some(came_from) = &item.came_from_id {
            for (idx, child) in lock.children.iter().enumerate() {
                if read_lock!(child).id == *came_from {
                    source_index = Some(idx);
                    break;
                }
            }
        }

        for (idx, child) in lock.children.iter().enumerate() {
            let child_lock = read_lock!(child);
            if !neighbourhood.contains(&child_lock.id) {
                // Calculate how much distance to add
                let step_cost = match source_index {
                    // We are radiating outwards from a sibling!
                    // Distance is the array index difference.
                    Some(src_idx) => src_idx.abs_diff(idx),

                    // We are traversing normally down from a parent.
                    None => 1,
                };

                queue.push(QueueItem {
                    cost: item.cost + step_cost,
                    node: Arc::clone(child),
                    came_from_id: Some(lock.id.clone()),
                });
            }
        }
    }
}
