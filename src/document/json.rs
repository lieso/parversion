use serde_json::map::Entry;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLock};

use crate::basis_node::BasisNode;
use crate::context::Context;
use crate::data_node::DataNode;
use crate::document::{Document, DocumentMetadata, DocumentType};
use crate::document_node::{DocumentNode, DocumentNodeData};
use crate::graph_node::{Graph, GraphNode};
use crate::json_node::JsonNode;
use crate::meta_context::MetaContext;
use crate::network::Network;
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
                    denormalized_name: None,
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
                    .map(|child| read_lock!(child).subgraph_hash.clone())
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
        let graph_root = normal_meta_context.graph_root.clone();

        let mut result: Value = Value::Object(Map::new());

        fn recurse(
            nc: Arc<RwLock<NormalizationContext>>,
            tc: Option<Arc<RwLock<TranslationContext>>>,
            normal_meta_context: &NormalMetaContext,
            graph_node: Graph,
            network: Option<Arc<Network>>,
            result: &mut Value,
        ) -> Result<(), Errors> {
            if let Some(normal_context) = normal_meta_context
                .contexts_lookup
                .get(&read_lock!(graph_node).id)
            {



                if let Some(denormalization_data) = &normal_context.denormalization_data {
                    let transformed = denormalization_data
                        .transformations
                        .iter()
                        .map(|transformation| {
                            transformation
                                .inverse_transform(Arc::clone(&normal_context.data_node))
                        })
                    .collect::<Result<Vec<DataNode>, Errors>>()?;

                    let denormalized = DataNode::from_data_nodes(transformed);

                    let json_nodes: Vec<JsonNode> = denormalized.to_json_nodes();

                    for json_node in json_nodes {
                        let json = json_node.json;
                        let value = json.value;

                        if let Value::Object(ref mut map) = result {
                            match map.get_mut(&json.key) {
                                Some(existing) => {
                                    let suffix = match value {
                                        Value::String(text) => text,
                                        other => other.to_string(),
                                    };
                                    if let Value::String(text) = existing {
                                        text.push_str(&suffix);
                                    } else {
                                        *existing = Value::String(existing.to_string() + &suffix);
                                    }
                                }
                                None => {
                                    map.insert(json.key, value);
                                }
                            }
                        }
                    }
                }


                for source_context in &normal_context.contexts {
                    let Some(canonical_context) = canonical_context(source_context, nc.clone(), tc.clone())? else {
                        continue;
                    };

                    let meta_context = {
                        let lock = read_lock!(nc);
                        lock.meta_context
                            .clone()
                            .ok_or(Errors::DeficientNormalizationContextError(
                                    "Meta context not provided in normalization context".to_string(),
                            ))?
                    };

                    let ancestor = ancestor_network(
                        &canonical_context,
                        &meta_context,
                    );

                    let basis_node = {
                        let normalization = read_lock!(nc);
                        let lookup = normalization.context_basis_node.as_ref().ok_or_else(|| {
                            Errors::DeficientNormalizationContextError(
                                "'context_basis_node' not provided in normalization context"
                                .to_string(),
                            )
                        })?;

                        lookup.get(&canonical_context.id).cloned()
                    };

                    let Some(basis_node) = basis_node else {
                        log::warn!(
                            "No basis node for canonical context {:?}",
                            canonical_context.id
                        );
                        continue;
                    };

                    let transformed = basis_node
                        .transformations
                        .iter()
                        .map(|transformation| {
                            transformation
                                .inverse_transform(Arc::clone(&normal_context.data_node))
                        })
                    .collect::<Result<Vec<DataNode>, Errors>>()?;

                    let denormalized = DataNode::from_data_nodes(transformed);

                    let json_nodes: Vec<JsonNode> = denormalized.to_json_nodes();

                    if network.as_ref().is_some_and(|n| {
                        if let Some(ref ancestor) = ancestor.clone() {
                            *n.denormalized_name.as_ref().unwrap_or(&"".to_string()) == ancestor.name
                        } else {
                            false
                        }
                    }) {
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
                    } else {
                        for json_node in json_nodes {
                            let json = json_node.json;
                            let value = json.value;

                            let key = {
                                if let Some(ref ancestor) = ancestor {
                                    ancestor.name.clone()
                                } else {
                                    json.key.clone()
                                }
                            };

                            if let Value::Object(map) = result {
                                let inner = map
                                    .entry(key)
                                    .or_insert_with(|| Value::Object(Map::new()))
                                    .as_object_mut()
                                    .expect("Expected an object at the network key");

                                match inner.get_mut(&json.key) {
                                    Some(Value::Array(arr)) => arr.push(value),
                                    Some(existing) => {
                                        let previous = existing.take();
                                        *existing = json!([previous, value]);
                                    }
                                    None => {
                                        inner.insert(json.key, value);
                                    }
                                }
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
                        Arc::clone(&nc),
                        tc.clone(),
                        normal_meta_context,
                        Arc::clone(child),
                        child_context.network.clone(),
                        &mut inner_result,
                    );

                    let inner_result_value = inner_result.clone();
                    let network_name = child_context.network.clone().unwrap();
                    let network_name = network_name.denormalized_name.clone().unwrap_or("".to_string());

                    if let Value::Object(ref mut map) = result {
                        if let Some(existing_object) = map.get_mut(&network_name) {
                            if let Value::Array(ref mut arr) = existing_object {
                                arr.push(inner_result_value.clone());
                            } else {
                                *existing_object = json!(vec![
                                    existing_object.clone(),
                                    inner_result_value.clone()
                                ]);
                            }
                        } else {
                            map.insert(network_name, inner_result_value);
                        }
                    }
                } else {
                    recurse(
                        Arc::clone(&nc),
                        tc.clone(),
                        normal_meta_context,
                        Arc::clone(child),
                        network.clone(),
                        result,
                    );
                }
            }

            Ok(())
        }

        recurse(
            Arc::clone(&normalization_context),
            translation_context.clone(),
            normal_meta_context,
            Arc::clone(&graph_root),
            None,
            &mut result,
        );

        let data = serde_json::to_string_pretty(&result).expect("Could not make a JSON string");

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
    nc: Arc<RwLock<NormalizationContext>>,
    tc: Option<Arc<RwLock<TranslationContext>>>,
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
