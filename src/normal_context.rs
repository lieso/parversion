use serde_json::{json, Map, Value};
use std::sync::{Arc, RwLock};

use crate::context::Context;
use crate::data_node::DataNode;
use crate::graph_node::GraphNode;
use crate::json_node::JsonNode;
use crate::network::Network;
use crate::prelude::*;

#[derive(Clone, Debug)]
pub struct NormalContext {
    pub id: ID,
    pub graph_node: Arc<RwLock<GraphNode>>,
    pub network: Arc<Network>,
    pub data_node: Arc<DataNode>,
    pub contexts: Vec<Arc<Context>>,
}

impl NormalContext {
    pub fn generate_context_string_translation(&self, field: &str) -> Result<String, Errors> {
        let binding = self.data_node.fields.get(field);
        let value = binding.first().unwrap();

        let result = format!(
            r##"
[NAME]
{}

[TYPE]
{}

[VALUE]
{}
        "##,
            field,
            value.to_string(),
            value.type_name()
        );

        Ok(result)
    }

    pub fn generate_context_string_translation_network(
        &self,
        normalization_context: Arc<RwLock<NormalizationContext>>,
    ) -> Result<String, Errors> {
        let object = self
            .data_node
            .to_json_nodes()
            .into_iter()
            .fold(Map::new(), |mut map, json_node| {
                let json = json_node.json;
                match map.remove(&json.key) {
                    Some(Value::Array(mut arr)) => {
                        arr.push(json.value);
                        map.insert(json.key, Value::Array(arr));
                    }
                    Some(existing) => {
                        map.insert(json.key, json!([existing, json.value]));
                    }
                    None => {
                        map.insert(json.key, json.value);
                    }
                }
                map
            });

        let json = serde_json::to_string_pretty(&Value::Object(object))?;

        Ok(format!(
            r##"
[NETWORK]
{}
"##,
            json,
        ))
    }

    pub fn generate_context_string_translation_node(
        &self,
        translation_context: Arc<RwLock<TranslationContext>>,
    ) -> Result<String, Errors> {
        let groups = Self::group_contexts_by_normalization_context(
            self.contexts.clone(),
            read_lock!(translation_context).source.clone(),
        )?;

        let source_document = groups.iter().try_fold(
            String::new(),
            |acc, (normalization_context, contexts)| -> Result<String, Errors> {
                let context_string = Context::generate_spatial_context_multi(
                    Arc::clone(normalization_context),
                    contexts.clone(),
                    None,
                )?;

                if acc.is_empty() {
                    Ok(context_string)
                } else {
                    Ok(format!("{}\n\n{}", acc, context_string))
                }
            },
        )?;

        let mut result: Value = Value::Object(Map::new());

        let json_nodes: Vec<JsonNode> = self.data_node.to_json_nodes();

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

        let object: String = serde_json::to_string_pretty(&result)?;

        let result = format!(
            r##"
[OBJECT]
{}

[SOURCE DOCUMENT]
{}
        "##,
            object, source_document
        );

        Ok(result)
    }

    fn group_contexts_by_normalization_context(
        contexts: Vec<Arc<Context>>,
        normalization_contexts: Vec<Arc<RwLock<NormalizationContext>>>,
    ) -> Result<Vec<(Arc<RwLock<NormalizationContext>>, Vec<Arc<Context>>)>, Errors> {
        let mut groups = Vec::with_capacity(normalization_contexts.len());

        for normalization_context in normalization_contexts {
            let contexts_lookup = {
                let lock = read_lock!(normalization_context);
                let contexts_lookup = &lock
                    .meta_context
                    .as_ref()
                    .ok_or_else(|| {
                        Errors::DeficientNormalizationContextError(
                            "Meta context not provided in normalization context".to_string(),
                        )
                    })?
                    .contexts_lookup;

                Arc::clone(contexts_lookup)
            };

            let members: Vec<Arc<Context>> = contexts
                .iter()
                .filter(|context| contexts_lookup.contains_key(&context.id))
                .cloned()
                .collect();

            groups.push((Arc::clone(&normalization_context), members));
        }

        Ok(groups)
    }
}
