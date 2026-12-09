use serde_json::{Map, Value};

use crate::data_node::DataNodeFields;
use crate::document::DocumentType;
use crate::prelude::*;

mod json;
mod xml;

use json::Json;
use xml::Xml;

#[derive(Clone, Debug)]
pub enum DocumentNodeData {
    Xml(xmltree::XMLNode),
    Json(json::Json),
}

#[derive(Clone, Debug)]
pub struct DocumentNode {
    pub id: ID,
    data: DocumentNodeData,
}

impl DocumentNode {
    pub fn from_serde_map(map: Map<String, Value>) -> Json {
        Json::from_serde_map(map)
    }

    pub fn new(data: DocumentNodeData) -> Self {
        DocumentNode {
            id: ID::new(),
            data,
        }
    }

    pub fn get_network_name(&self) -> String {
        match &self.data {
            DocumentNodeData::Xml(node) => Xml::get_network_name(node),
            DocumentNodeData::Json(json) => json.get_network_name(),
        }
    }

    pub fn get_document_type(&self) -> DocumentType {
        match &self.data {
            DocumentNodeData::Xml(_node) => DocumentType::Xml,
            DocumentNodeData::Json(_map) => DocumentType::Json,
        }
    }

    pub fn to_string(&self) -> String {
        match &self.data {
            DocumentNodeData::Xml(node) => Xml::to_string(node),
            DocumentNodeData::Json(json) => json.to_string(),
        }
    }

    pub fn to_string_components(&self) -> (String, Option<String>) {
        match &self.data {
            DocumentNodeData::Xml(node) => Xml::to_string_components(node),
            DocumentNodeData::Json(map) => todo!(),
        }
    }

    pub fn get_fields(&self) -> DataNodeFields {
        match &self.data {
            DocumentNodeData::Xml(node) => Xml::get_fields(node),
            DocumentNodeData::Json(json) => json.get_fields(),
        }
    }

    pub fn get_attribute_value(&self, attribute: &str) -> Option<String> {
        match &self.data {
            DocumentNodeData::Xml(node) => Xml::get_attribute_value(node, attribute),
            DocumentNodeData::Json(json) => json.get_attribute_value(attribute),
        }
    }

    pub fn get_description(&self) -> String {
        match &self.data {
            DocumentNodeData::Xml(node) => Xml::get_description(node),
            DocumentNodeData::Json(value) => Json::get_description(value),
        }
    }

    pub fn get_children(&self) -> Vec<DocumentNode> {
        match &self.data {
            DocumentNodeData::Xml(node) => Xml::get_children(node)
                .into_iter()
                .map(|xml_node| DocumentNode::new(DocumentNodeData::Xml(xml_node)))
                .collect(),
            DocumentNodeData::Json(json) => json
                .children
                .clone()
                .into_iter()
                .map(|json| DocumentNode::new(DocumentNodeData::Json(json)))
                .collect(),
        }
    }

    pub fn get_element_name(&self) -> String {
        match &self.data {
            DocumentNodeData::Xml(node) => Xml::get_element_name(node),
            DocumentNodeData::Json(json) => json.get_element_name(),
        }
    }

    pub fn get_hash(&self) -> Hash {
        match &self.data {
            DocumentNodeData::Xml(node) => Xml::get_hash(node),
            DocumentNodeData::Json(json) => json.get_hash(),
        }
    }
}
