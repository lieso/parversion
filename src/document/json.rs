use serde_json::map::Entry;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLock};

use crate::basis_network::{BasisNetwork, NetworkShape};
use crate::context::Context;
use crate::data_node::{DataNode, DataNodeFields};
use crate::document::{Document, DocumentMetadata, DocumentType};
use crate::document_node::{DocumentNode, DocumentNodeData};
use crate::graph_node::{Graph, GraphNode};
use crate::json_node::JsonNode;
use crate::meta_context::MetaContext;
use crate::network::Network;
use crate::normal_context::NormalContext;
use crate::normal_meta_context::NormalMetaContext;
use crate::prelude::*;

pub struct Json {}

impl Json {
    pub fn to_meta_context(
        metadata: &DocumentMetadata,
        data: String,
    ) -> Result<(Vec<MetaContext>, Vec<Document>), Errors> {
        log::trace!("In to_meta_context");

        let document_root = Self::get_document_node(data)?;
        let document_root = Arc::new(RwLock::new(document_root.clone()));

        let mut contexts: HashMap<ContextID, Arc<Context>> = HashMap::new();
        let mut contexts_lookup: HashMap<ID, Arc<Context>> = HashMap::new();

        fn recurse(
            document_node: Arc<RwLock<DocumentNode>>,
            parent_lineage: &Lineage,
            contexts: &mut HashMap<ContextID, Arc<Context>>,
            contexts_lookup: &mut HashMap<ID, Arc<Context>>,
            parents: Vec<Arc<RwLock<GraphNode>>>,
        ) -> Arc<RwLock<GraphNode>> {
            let (hash, lineage, fields, description, network_name) = {
                let lock = read_lock!(document_node);
                let hash = lock.get_hash();
                let lineage = parent_lineage.with_hash(hash.clone());
                (
                    hash,
                    lineage,
                    lock.get_fields(),
                    lock.get_description(),
                    lock.get_network_name(),
                )
            };

            let data_node = Arc::new(DataNode::new(fields, description));

            let indexed_lineages = Arc::new(RwLock::new(HashMap::new()));

            let graph_node = Arc::new(RwLock::new(GraphNode {
                id: ID::new(),
                parents: parents.clone(),
                description: data_node.description.clone(),
                hash: hash.clone(),
                lineage: lineage.clone(),
                acyclic_lineage: lineage.acyclic(),
                indexed_lineages,
                subgraph_hash: Hash::new(),
                children: Vec::new(),
            }));

            let context = Arc::new(Context {
                id: ID::new(),
                document_node: Arc::clone(&document_node),
                graph_node: Arc::clone(&graph_node),
                data_node: Arc::clone(&data_node),
                network: Arc::new(Network {
                    id: ID::new(),
                    name: network_name.clone(),
                    description: None,
                }),
            });

            contexts.insert(context.id.clone(), Arc::clone(&context));
            contexts_lookup.insert(data_node.id.clone(), Arc::clone(&context));
            contexts_lookup.insert(read_lock!(document_node).id.clone(), Arc::clone(&context));
            contexts_lookup.insert(read_lock!(graph_node).id.clone(), Arc::clone(&context));

            {
                let children: Vec<Arc<RwLock<GraphNode>>> = read_lock!(document_node)
                    .get_children()
                    .into_iter()
                    .map(|child| {
                        recurse(
                            Arc::new(RwLock::new(child)),
                            &lineage,
                            contexts,
                            contexts_lookup,
                            vec![Arc::clone(&graph_node)],
                        )
                    })
                    .collect();

                let mut write_lock = graph_node.write().unwrap();

                let child_hashes: Vec<Hash> = children
                    .iter()
                    .map(|child| read_lock!(child).hash.clone())
                    .collect();

                let mut subgraph_hash = Hash::from_items(child_hashes.clone());
                let subgraph_hash = subgraph_hash
                    .sort()
                    .push(write_lock.hash.clone())
                    .finalize();

                write_lock.subgraph_hash = subgraph_hash.clone();
                write_lock.children.extend(children);
            }

            graph_node
        }

        let graph_root = recurse(
            Arc::clone(&document_root),
            &metadata.lineage,
            &mut contexts,
            &mut contexts_lookup,
            Vec::new(),
        );

        let acyclic_subgraph_hash = {
            let lock = read_lock!(graph_root);
            lock.acyclic_subgraph_hash()
        };

        Ok((
            vec![MetaContext {
                contexts: Arc::new(contexts),
                graph_root,
                contexts_lookup: Arc::new(contexts_lookup),
                document_type: DocumentType::Json,
                document_metadata: metadata.clone(),
                acyclic_subgraph_hash,
            }],
            Vec::new(),
        ))
    }

    pub fn from_normal_meta_context(
        normal_meta_context: &NormalMetaContext,
    ) -> Result<String, Errors> {
        let graph_root = normal_meta_context.graph_root.clone();

        let mut result: Value = Value::Object(Map::new());

        // TODO: would be cleaner if root context had a Network

        fn recurse(
            normal_meta_context: &NormalMetaContext,
            graph_node: Graph,
            network: Option<Arc<Network>>,
            result: &mut Value,
        ) {
            if let Some(context) = normal_meta_context
                .contexts_lookup
                .get(&read_lock!(graph_node).id)
            {
                let data_node = &context.data_node;
                let json_nodes: Vec<JsonNode> = data_node.to_json_nodes();
                for json_node in json_nodes {
                    let json = json_node.json;
                    let value = json.value;

                    if let Value::Object(ref mut map) = result {
                        match map.get_mut(&json.key) {
                            Some(Value::Array(arr)) => {
                                arr.push(value);
                            }
                            Some(existing) => {
                                let existing_value = existing.clone();
                                *existing = json!(vec![existing_value, value]);
                            }
                            None => {
                                map.insert(json.key, value);
                            }
                        }
                    }
                }
            }

            for child in &read_lock!(graph_node).children {
                let child_context = normal_meta_context
                    .contexts_lookup
                    .get(&read_lock!(child).id)
                    .unwrap();

                let is_network_boundary = network
                    .as_ref()
                    .is_none_or(|network| {
                        if let Some(child_network) = &child_context.network {
                            child_network.id != network.id
                        } else {
                            false
                        }
                    });

                if is_network_boundary {
                    let mut inner_result: Value = Value::Object(Map::new());

                    recurse(
                        normal_meta_context,
                        Arc::clone(child),
                        child_context.network.clone(),
                        &mut inner_result,
                    );

                    let inner_result_value = inner_result.clone();

                    if let Value::Object(ref mut map) = result {
                        if let Some(existing_object) = map.get_mut(&child_context.network.clone().unwrap().name) {
                            if let Value::Array(ref mut arr) = existing_object {
                                arr.push(inner_result_value.clone());
                            } else {
                                *existing_object = json!(vec![
                                    existing_object.clone(),
                                    inner_result_value.clone()
                                ]);
                            }
                        } else {
                            map.insert(child_context.network.clone().unwrap().name.clone(), inner_result_value);
                        }
                    }
                } else {
                    recurse(
                        normal_meta_context,
                        Arc::clone(child),
                        network.clone(),
                        result,
                    );
                }
            }
        }

        recurse(
            normal_meta_context,
            Arc::clone(&graph_root),
            None,
            &mut result,
        );

        let data = serde_json::to_string_pretty(&result).expect("Could not make a JSON string");

        Ok(data)
    }

    pub fn from_denormalization(
        normal_meta_context: &NormalMetaContext,
        normalization_context: Arc<RwLock<NormalizationContext>>,
        translation_context: Option<Arc<RwLock<TranslationContext>>>,
    ) -> Result<String, Errors> {
        log::trace!("In from_denormalization");

        let denormalizer = Denormalizer {
            normal_meta_context,
            layout: TargetLayout::new(normalization_context)?,
            translation_context,
        };

        // Fields that sit outside of every network instance have no place in the target document
        let mut orphan_fields = DataNodeFields::new();
        let mut instances: Vec<(Arc<BasisNetwork>, Map<String, Value>)> = Vec::new();

        denormalizer.collect(
            &normal_meta_context.graph_root,
            &mut orphan_fields,
            &mut instances,
        )?;

        let mut result: Map<String, Value> = Map::new();

        for (network, object) in instances {
            denormalizer.layout.place(None, &network, object, &mut result);
        }

        let data = serde_json::to_string_pretty(&Value::Object(result))
            .expect("Could not make a JSON string");

        Ok(data)
    }

    pub fn from_meta_context(
        meta_context: &MetaContext,
        render_ids: Option<&HashSet<GraphNodeID>>,
        context_string_target_ids: Option<&HashSet<GraphNodeID>>,
    ) -> Result<String, Errors> {
        let graph_root = meta_context.graph_root.clone();

        let mut result: Value = Value::Object(Map::new());

        fn recurse(
            meta_context: &MetaContext,
            render_ids: Option<&HashSet<GraphNodeID>>,
            graph_node: Graph,
            network_name: &str,
            context_string_target_ids: Option<&HashSet<GraphNodeID>>,
            result: &mut Value,
        ) {
            let current_id = read_lock!(graph_node).id.clone();
            let should_render = if let Some(render_ids) = render_ids {
                render_ids.contains(&read_lock!(graph_node).id)
            } else {
                true
            };

            let context = meta_context
                .contexts_lookup
                .get(&read_lock!(graph_node).id)
                .unwrap();

            let is_target = context_string_target_ids
                .map(|ids| ids.contains(&current_id))
                .unwrap_or(false);

            if should_render {
                if !result.is_object() {
                    *result = Value::Object(Map::new());
                }
                let data_node = &context.data_node;
                let json_nodes: Vec<JsonNode> = data_node.to_json_nodes();
                for json_node in json_nodes {
                    let json = json_node.json;
                    let value = json.value;
                    if let Value::Object(ref mut map) = result {
                        map.insert(json.key, value);
                    }
                }

                if is_target {
                    if let Value::Object(ref mut map) = result {
                        map.insert("__target__".to_string(), json!(true));
                    }
                }
            }

            for child in &read_lock!(graph_node).children {
                let child_context = meta_context
                    .contexts_lookup
                    .get(&read_lock!(child).id)
                    .unwrap();
                let next_network_name = if child_context.network.name.is_empty() {
                    network_name
                } else {
                    &child_context.network.name
                };

                let should_render_child = if let Some(render_ids) = render_ids {
                    render_ids.contains(&read_lock!(child).id)
                } else {
                    true
                };

                if should_render_child {
                    if child_context.network.name.is_empty() {
                        let mut inner_result: Value = Value::Object(Map::new());

                        recurse(
                            meta_context,
                            render_ids,
                            Arc::clone(child),
                            next_network_name,
                            context_string_target_ids,
                            result,
                        );
                    } else {
                        let mut inner_result: Value = Value::Object(Map::new());

                        recurse(
                            meta_context,
                            render_ids,
                            Arc::clone(child),
                            next_network_name,
                            context_string_target_ids,
                            &mut inner_result,
                        );

                        let inner_result_value = inner_result.clone();

                        if !result.is_object() {
                            *result = Value::Object(Map::new());
                        }

                        if let Value::Object(ref mut map) = result {
                            if let Some(existing_object) = map.get_mut(next_network_name) {
                                if let Value::Array(ref mut arr) = existing_object {
                                    arr.push(inner_result_value.clone());
                                } else {
                                    *existing_object = json!(vec![
                                        existing_object.clone(),
                                        inner_result_value.clone()
                                    ]);
                                }
                            } else {
                                map.insert(next_network_name.to_string(), inner_result_value);
                            }
                        }
                    }
                } else {
                    if let Value::Object(ref mut map) = result {
                        map.insert("_omitted".to_string(), json!(true));
                    }
                    recurse(
                        meta_context,
                        render_ids,
                        Arc::clone(child),
                        next_network_name,
                        context_string_target_ids,
                        result,
                    );
                }
            }
        }

        recurse(
            meta_context,
            render_ids,
            Arc::clone(&graph_root),
            "test",
            context_string_target_ids,
            &mut result,
        );

        let data = serde_json::to_string_pretty(&result).expect("Could not make a JSON string");

        Ok(data)
    }

    fn get_document_node(data: String) -> Result<DocumentNode, Errors> {
        let value: Value =
            serde_json::from_str(&data).map_err(|e| Errors::JsonParseError(e.to_string()))?;

        match value {
            serde_json::Value::Object(map) => {
                let json = DocumentNode::from_serde_map(map);
                Ok(DocumentNode::new(DocumentNodeData::Json(json)))
            }
            _ => Err(Errors::JsonParseError(
                "JSON root must be an object".to_string(),
            )),
        }
    }
}

fn canonical_context(
    source_context: &Arc<Context>,
    nc: &Arc<RwLock<NormalizationContext>>,
    tc: Option<&Arc<RwLock<TranslationContext>>>,
) -> Result<Option<Arc<Context>>, Errors> {
    let Some(tc) = tc else {
        return Ok(Some(Arc::clone(source_context)));
    };

    let sources = read_lock!(tc).source.clone();
    let mut source_basis_node = None;

    for source in sources {
        let source = read_lock!(source);
        let lookup = source.context_basis_node.as_ref().ok_or_else(|| {
            Errors::DeficientNormalizationContextError(
                "'context_basis_node' not provided in source normalization context".to_string(),
            )
        })?;

        if let Some(node) = lookup.get(&source_context.id) {
            source_basis_node = Some(Arc::clone(node));
            break;
        }
    }

    let Some(source_basis_node) = source_basis_node else {
        return Ok(None);
    };

    let target_lineage = {
        let translation = read_lock!(tc);
        let nodes = translation.translation_nodes.as_ref().ok_or_else(|| {
            Errors::DeficientTranslationContextError(
                "translation nodes not provided in translation context".to_string(),
            )
        })?;

        nodes
            .values()
            .find(|node| node.left_lineage == source_basis_node.lineage)
            .map(|node| node.right_lineage.clone())
    };

    let Some(target_lineage) = target_lineage else {
        return Ok(None);
    };

    let target_context = {
        let target = read_lock!(nc);
        let nodes = target.basis_nodes.as_ref().ok_or_else(|| {
            Errors::DeficientNormalizationContextError(
                "basis nodes not provided in normalization context".to_string(),
            )
        })?;
        let contexts = target.basis_node_contexts.as_ref().ok_or_else(|| {
            Errors::DeficientNormalizationContextError(
                "basis node contexts not provided in normalization context".to_string(),
            )
        })?;

        nodes
            .values()
            .find(|node| node.lineage == target_lineage)
            .and_then(|node| contexts.get(&node.id))
            .and_then(|contexts| contexts.first())
            .cloned()
    };

    Ok(target_context)
}

fn ancestor_network(
    context: &Arc<Context>,
    meta: &MetaContext,
) -> Option<Arc<Network>> {
    use std::collections::{HashSet, VecDeque};

    let mut queue: VecDeque<Graph> = read_lock!(context.graph_node)
        .parents
        .iter()
        .cloned()
        .collect();
    let mut visited = HashSet::new();

    while let Some(graph) = queue.pop_front() {
        let (id, parents) = {
            let node = read_lock!(graph);
            (node.id.clone(), node.parents.clone())
        };

        if !visited.insert(id.clone()) {
            continue;
        }

        if let Some(ancestor) = meta.contexts_lookup.get(&id) {
            if !ancestor.network.name.is_empty() {
                return Some(Arc::clone(&ancestor.network));
            }
        }

        queue.extend(parents);
    }

    None
}

/// One ancestor of a context in the target document
struct TargetStep {
    id: GraphNodeID,
    /// Object key of the node, empty for anonymous containers
    name: String,
    /// Whether the node is an element of an array rather than a plain nested object
    is_array: bool,
}

/// Where instances of a target network sit relative to the enclosing instance (or the
/// document root when `parent` is None)
#[derive(PartialEq)]
struct Placement {
    parent: Option<BasisNetworkID>,
    path: Vec<(String, bool)>,
}

/// The shape of the target document, in terms of its basis networks and basis nodes.
/// Denormalization uses this to lay translated data out like the target document.
struct TargetLayout {
    networks: Vec<Arc<BasisNetwork>>,
    /// Object keys leading from the root of a network instance to the field of a basis node
    field_paths: HashMap<BasisNodeID, Vec<String>>,
    placements: HashMap<BasisNetworkID, Vec<Placement>>,
}

impl TargetLayout {
    fn new(normalization_context: Arc<RwLock<NormalizationContext>>) -> Result<Self, Errors> {
        let lock = read_lock!(normalization_context);

        let deficient =
            |what: &str| Errors::DeficientNormalizationContextError(format!("{} not provided in normalization context", what));

        let meta_context = lock.meta_context.as_ref().ok_or_else(|| deficient("Meta context"))?;
        let normalized = lock.normalized.as_ref().ok_or_else(|| deficient("Normalized graph"))?;
        let context_basis_node = lock
            .context_basis_node
            .as_ref()
            .ok_or_else(|| deficient("'context_basis_node'"))?;
        let networks: Vec<Arc<BasisNetwork>> = lock
            .basis_networks
            .as_ref()
            .ok_or_else(|| deficient("Basis networks"))?
            .values()
            .filter(|network| network.shape == NetworkShape::Reduction)
            .cloned()
            .collect();

        let name_of = |graph: &Graph| -> String {
            meta_context
                .contexts_lookup
                .get(&read_lock!(graph).id)
                .map(|context| read_lock!(context.document_node).get_network_name())
                .unwrap_or_default()
        };

        // Arrays of objects are anonymous containers holding one named node per element.
        // The only other anonymous container is a multi-key root object, whose children
        // all have distinct names.
        let to_step = |graph: &Graph| -> TargetStep {
            let name = name_of(graph);
            let parent = read_lock!(graph).parents.first().cloned();

            let is_array = !name.is_empty()
                && parent.is_some_and(|parent| {
                    let parent_lock = read_lock!(parent);

                    name_of(&parent).is_empty()
                        && (!parent_lock.parents.is_empty()
                            || parent_lock.children.iter().all(|child| name_of(child) == name))
                });

            TargetStep {
                id: read_lock!(graph).id.clone(),
                name,
                is_array,
            }
        };

        let ancestors = |graph: &Graph| -> Vec<TargetStep> {
            let mut steps = Vec::new();
            let mut current = read_lock!(graph).parents.first().cloned();

            while let Some(node) = current {
                steps.push(to_step(&node));
                current = read_lock!(node).parents.first().cloned();
            }

            steps.reverse();
            steps
        };

        // Each instance of a network in the target document: its network, the ancestors of
        // each of its fields, and how many of those ancestors are shared by all fields.
        // The deepest shared ancestor is the root of the instance.
        let mut instances: Vec<(Arc<BasisNetwork>, Vec<(BasisNodeID, Vec<TargetStep>)>, usize)> =
            Vec::new();

        for normal_context in normalized.contexts.values() {
            let members: Vec<(BasisNodeID, Vec<TargetStep>)> = normal_context
                .contexts
                .iter()
                .filter_map(|context| {
                    let basis_node = context_basis_node.get(&context.id)?;
                    Some((basis_node.id.clone(), ancestors(&context.graph_node)))
                })
                .collect();

            let Some((first_basis_node_id, first_steps)) = members.first() else {
                continue;
            };

            let Some(network) = networks.iter().find(|network| {
                network
                    .basis_nodes
                    .iter()
                    .any(|basis_node| basis_node.id == *first_basis_node_id)
            }) else {
                continue;
            };

            let depth = (0..first_steps.len())
                .take_while(|&index| {
                    members.iter().all(|(_, steps)| {
                        steps.get(index).is_some_and(|step| step.id == first_steps[index].id)
                    })
                })
                .count();

            if depth > 0 {
                instances.push((Arc::clone(network), members, depth));
            }
        }

        // An instance with few fields can have a root that is deeper than it should be, so
        // instances with more fields take precedence.
        instances.sort_by_key(|(_, members, _)| std::cmp::Reverse(members.len()));

        let mut field_paths: HashMap<BasisNodeID, Vec<String>> = HashMap::new();
        let mut roots: HashMap<GraphNodeID, BasisNetworkID> = HashMap::new();

        for (network, members, depth) in &instances {
            roots
                .entry(members[0].1[depth - 1].id.clone())
                .or_insert_with(|| network.id.clone());

            for (basis_node_id, steps) in members {
                field_paths.entry(basis_node_id.clone()).or_insert_with(|| {
                    steps[*depth..]
                        .iter()
                        .filter(|step| !step.name.is_empty())
                        .map(|step| step.name.clone())
                        .collect()
                });
            }
        }

        let mut placements: HashMap<BasisNetworkID, Vec<Placement>> = HashMap::new();

        for (network, members, depth) in &instances {
            let mut parent: Option<BasisNetworkID> = None;
            let mut path: Vec<(String, bool)> = Vec::new();

            for (index, step) in members[0].1[..*depth].iter().enumerate().rev() {
                if index + 1 < *depth {
                    if let Some(parent_network_id) = roots.get(&step.id) {
                        parent = Some(parent_network_id.clone());
                        break;
                    }
                }

                if !step.name.is_empty() {
                    path.push((step.name.clone(), step.is_array));
                }
            }

            path.reverse();

            let placement = Placement { parent, path };
            let network_placements = placements.entry(network.id.clone()).or_default();

            if !network_placements.contains(&placement) {
                network_placements.push(placement);
            }
        }

        Ok(TargetLayout {
            networks,
            field_paths,
            placements,
        })
    }

    /// Puts an instance of a network into the object of its enclosing instance, or into the
    /// document root if there isn't one
    fn place(
        &self,
        parent: Option<&BasisNetworkID>,
        network: &BasisNetwork,
        instance: Map<String, Value>,
        object: &mut Map<String, Value>,
    ) {
        let placements = self.placements.get(&network.id);

        let placement = placements.and_then(|placements| {
            placements
                .iter()
                .find(|placement| placement.parent.as_ref() == parent)
                .or_else(|| placements.first())
        });

        let Some(placement) = placement else {
            log::warn!("Network {:?} has no place in the target document", network.name);
            return;
        };

        let Some(((name, is_array), intermediate)) = placement.path.split_last() else {
            // The instance is the enclosing object itself
            object.extend(instance);
            return;
        };

        let object = descend(object, intermediate.iter().map(|(name, _)| name));
        let instance = Value::Object(instance);

        match object.get_mut(name) {
            Some(Value::Array(array)) => array.push(instance),
            Some(existing) => {
                let existing_value = existing.take();
                *existing = Value::Array(vec![existing_value, instance]);
            }
            None if *is_array => {
                object.insert(name.clone(), Value::Array(vec![instance]));
            }
            None => {
                object.insert(name.clone(), instance);
            }
        }
    }
}

struct Denormalizer<'a> {
    normal_meta_context: &'a NormalMetaContext,
    layout: TargetLayout,
    translation_context: Option<Arc<RwLock<TranslationContext>>>,
}

impl Denormalizer<'_> {
    /// Walks the children of a node of the translated graph. Contexts without a network
    /// contribute their fields to the enclosing instance. Contexts with a network are
    /// instances of their own, which get built and handed back for placement.
    fn collect(
        &self,
        graph_node: &Graph,
        fields: &mut DataNodeFields,
        instances: &mut Vec<(Arc<BasisNetwork>, Map<String, Value>)>,
    ) -> Result<(), Errors> {
        let children = read_lock!(graph_node).children.clone();

        for child in &children {
            let normal_context = self
                .normal_meta_context
                .contexts_lookup
                .get(&read_lock!(child).id);

            let Some(normal_context) = normal_context.filter(|nc| nc.network.is_some()) else {
                if let Some(normal_context) = normal_context {
                    fields.extend(normal_context.data_node.fields.clone());
                }

                self.collect(child, fields, instances)?;
                continue;
            };

            let Some(network) = self.target_network(normal_context) else {
                log::warn!(
                    "No target network for translated context {:?}",
                    normal_context.id.to_string()
                );
                continue;
            };

            let mut instance_fields = normal_context.data_node.fields.clone();
            let mut nested: Vec<(Arc<BasisNetwork>, Map<String, Value>)> = Vec::new();

            self.collect(child, &mut instance_fields, &mut nested)?;

            let mut object = self.denormalize_fields(&network, instance_fields)?;

            for (nested_network, nested_object) in nested {
                self.layout
                    .place(Some(&network.id), &nested_network, nested_object, &mut object);
            }

            instances.push((network, object));
        }

        Ok(())
    }

    /// Turns the normalized fields of an instance back into the fields of the target
    /// document, by inverting the transformations of the target network's basis nodes
    fn denormalize_fields(
        &self,
        network: &BasisNetwork,
        fields: DataNodeFields,
    ) -> Result<Map<String, Value>, Errors> {
        let data_node = Arc::new(DataNode::new(fields, String::new()));
        let mut object: Map<String, Value> = Map::new();

        for basis_node in &network.basis_nodes {
            let path = self.layout.field_paths.get(&basis_node.id);

            for transformation in &basis_node.transformations {
                let denormalized = transformation.inverse_transform(Arc::clone(&data_node))?;

                let mut values: Vec<Value> = denormalized
                    .fields
                    .get(&transformation.field)
                    .into_iter()
                    .map(|value| value.to_json_value())
                    .collect();

                // The target document holds a single value per field
                let value = match values.len() {
                    0 => continue,
                    1 => values.remove(0),
                    _ if values.iter().all(Value::is_string) => Value::String(
                        values
                            .iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<&str>>()
                            .join("\n"),
                    ),
                    _ => Value::Array(values),
                };

                descend(&mut object, path.into_iter().flatten())
                    .insert(transformation.field.clone(), value);
            }
        }

        Ok(object)
    }

    /// The target network that the network of a translated context was translated to
    fn target_network(&self, normal_context: &NormalContext) -> Option<Arc<BasisNetwork>> {
        let by_translation = self.translation_context.as_ref().and_then(|translation_context| {
            let lock = read_lock!(translation_context);

            let source_network: Arc<BasisNetwork> =
                normal_context.contexts.iter().find_map(|context| {
                    lock.source.iter().find_map(|source| {
                        let source_lock = read_lock!(source);
                        let basis_node = source_lock.context_basis_node.as_ref()?.get(&context.id)?;
                        let network = source_lock
                            .basis_networks
                            .as_ref()?
                            .values()
                            .find(|network| {
                                network.basis_nodes.iter().any(|node| node.id == basis_node.id)
                            })
                            .cloned();
                        network
                    })
                })?;

            let right_lineage = lock
                .translation_networks
                .as_ref()?
                .values()
                .find(|translation_network| translation_network.left_lineage == source_network.lineage)
                .map(|translation_network| translation_network.right_lineage.clone())?;

            self.layout
                .networks
                .iter()
                .find(|network| network.lineage == right_lineage)
                .cloned()
        });

        by_translation.or_else(|| {
            let name = &normal_context.network.as_ref()?.name;

            self.layout
                .networks
                .iter()
                .find(|network| network.name == *name)
                .cloned()
        })
    }
}

/// Follows a path of keys through nested objects, creating them as needed
fn descend<'a, 'b>(
    object: &'a mut Map<String, Value>,
    path: impl IntoIterator<Item = &'b String>,
) -> &'a mut Map<String, Value> {
    let mut current = object;

    for name in path {
        let slot = current
            .entry(name.clone())
            .or_insert_with(|| Value::Object(Map::new()));

        if !slot.is_object() {
            *slot = Value::Object(Map::new());
        }

        current = slot.as_object_mut().expect("Slot should be a JSON object");
    }

    current
}
