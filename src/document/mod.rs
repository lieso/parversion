use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fmt;
use std::str::FromStr;
use std::sync::{Arc, RwLock};

mod html;
mod json;
mod xml;

use crate::document_format::DocumentFormat;
use crate::normal_meta_context::NormalMetaContext;
use crate::prelude::*;
use crate::provider::Provider;

use html::Html;
use json::Json;

const ROOT: &str = "root";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum DocumentType {
    Json,
    PlainText,
    JavaScript,
    Xml,
    Html,
    Pdf,
}

impl fmt::Display for DocumentType {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            DocumentType::Json => write!(f, "Json"),
            DocumentType::PlainText => write!(f, "PlainText"),
            DocumentType::JavaScript => write!(f, "JavaScript"),
            DocumentType::Xml => write!(f, "Xml"),
            DocumentType::Html => write!(f, "Html"),
            DocumentType::Pdf => write!(f, "Pdf"),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum DocumentRole {
    Instance,
    Schema,
}

impl FromStr for DocumentRole {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().as_str() {
            "instance" => Ok(DocumentRole::Instance),
            "schema" => Ok(DocumentRole::Schema),
            other => Err(format!("Invalid document role: {}", other)),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DocumentMetadata {
    pub url: Option<String>,
    pub date: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub semantic_content_types: Option<Vec<String>>,
    pub lineage: Lineage,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Document {
    pub document_type: DocumentType,
    pub data: String,
    pub metadata: DocumentMetadata,
}

impl Document {
    pub async fn from_schema_string<P: Provider, R: Reasoner>(
        provider: Arc<P>,
        reasoner: Arc<R>,
        value: String,
        options: &Options,
        metadata: &Metadata,
        stage_context: &StageContext,
    ) -> Result<Self, Errors> {
        log::trace!("In from_schema_string");

        if value.trim().is_empty() {
            return Err(Errors::DocumentNotProvided);
        }

        let mut hash = Hash::from_items(vec![value.to_string()]);
        hash.finalize();

        if !options.regenerate {
            if let Some(instance) = provider.get_instance_document_by_schema_hash(&hash).await? {
                return Ok(instance);
            }
        }

        let (instance, reasoner_metadata) = reasoner.generate_document_from_schema(value).await?;

        stage_context.record_events(
            "Schema to instance",
            reasoner_metadata.tokens.into(),
            reasoner_metadata.cost,
        );

        let lineage = generate_document_lineage(metadata);

        let document = Document {
            document_type: metadata.document_type.clone().unwrap(),
            metadata: DocumentMetadata {
                url: metadata.url.clone(),
                date: metadata.date.clone(),
                name: None,
                description: None,
                semantic_content_types: None,
                lineage,
            },
            data: instance.clone(),
        };

        provider
            .save_schema_instance_document(&hash, document.clone())
            .await?;

        Ok(document)
    }

    pub fn from_string(value: String, metadata: &Metadata) -> Result<Self, Errors> {
        if value.trim().is_empty() {
            return Err(Errors::DocumentNotProvided);
        }

        let lineage = generate_document_lineage(metadata);

        let document = Document {
            document_type: metadata.document_type.clone().unwrap(),
            metadata: DocumentMetadata {
                url: metadata.url.clone(),
                date: metadata.date.clone(),
                name: None,
                description: None,
                semantic_content_types: None,
                lineage,
            },
            data: value,
        };

        Ok(document)
    }

    pub fn to_meta_context(&self) -> Result<(Vec<MetaContext>, Vec<Document>), Errors> {
        log::trace!("In to_meta_context");

        match self.document_type {
            DocumentType::Json => Json::to_meta_context(&self.metadata, self.data.clone()),
            DocumentType::PlainText => unimplemented!(),
            DocumentType::JavaScript => unimplemented!(),
            DocumentType::Xml => unimplemented!(),
            DocumentType::Html => Html::to_meta_context(&self.metadata, self.data.clone()),
            DocumentType::Pdf => unimplemented!(),
        }
    }

    pub fn from_meta_context(
        meta_context: &MetaContext,
        document_format: &DocumentFormat,
        render_ids: Option<&HashSet<GraphNodeID>>,
        context_string_target_ids: Option<&HashSet<GraphNodeID>>,
    ) -> Result<Self, Errors> {
        let data = {
            match document_format.format_type {
                DocumentType::Json => {
                    Json::from_meta_context(meta_context, render_ids, context_string_target_ids)?
                }
                DocumentType::PlainText => unimplemented!(),
                DocumentType::JavaScript => unimplemented!(),
                DocumentType::Xml => unimplemented!(),
                DocumentType::Html => {
                    Html::from_meta_context(meta_context, render_ids, context_string_target_ids)?
                }
                DocumentType::Pdf => unimplemented!(),
            }
        };

        let document = Document {
            document_type: document_format.format_type.clone(),
            data,
            metadata: DocumentMetadata {
                url: None,
                date: None,
                name: None,
                description: None,
                semantic_content_types: None,
                lineage: Lineage::new(),
            },
        };

        Ok(document)
    }

    pub fn from_normal_meta_context(
        normal_meta_context: &NormalMetaContext,
        document_format: &DocumentFormat,
    ) -> Result<Self, Errors> {
        let data = {
            match document_format.format_type {
                DocumentType::Json => Json::from_normal_meta_context(normal_meta_context)?,
                DocumentType::PlainText => unimplemented!(),
                DocumentType::JavaScript => unimplemented!(),
                DocumentType::Xml => unimplemented!(),
                DocumentType::Html => unimplemented!(),
                DocumentType::Pdf => unimplemented!(),
            }
        };

        let document = Document {
            document_type: document_format.format_type.clone(),
            data,
            metadata: DocumentMetadata {
                url: None,
                date: None,
                name: None,
                description: None,
                semantic_content_types: Some(normal_meta_context.semantic_content_types.clone()),
                lineage: Lineage::new(),
            },
        };

        Ok(document)
    }

    pub fn from_normalized_graph(
        normalization_context: Arc<RwLock<NormalizationContext>>,
        document_format: &DocumentFormat,
    ) -> Result<Self, Errors> {
        log::trace!("In from_normalized_graph");

        match document_format.format_type {
            DocumentType::Json => {
                let normalized = {
                    let lock = read_lock!(normalization_context);
                    lock.normalized.clone().unwrap()
                };
                let data = Json::from_normal_meta_context(&normalized)?;

                let document = Document {
                    document_type: DocumentType::Json,
                    data,
                    metadata: DocumentMetadata {
                        url: None,
                        date: None,
                        name: None,
                        description: None,
                        semantic_content_types: Some(normalized.semantic_content_types.clone()),
                        lineage: Lineage::new(),
                    },
                };

                Ok(document)
            }
            DocumentType::PlainText => unimplemented!(),
            DocumentType::JavaScript => unimplemented!(),
            DocumentType::Xml => unimplemented!(),
            DocumentType::Html => unimplemented!(),
            DocumentType::Pdf => unimplemented!(),
        }
    }

    pub fn from_translation(
        translation_context: Arc<RwLock<TranslationContext>>,
        document_format: &DocumentFormat,
    ) -> Result<Self, Errors> {
        log::trace!("In from_translation");

        let normalization_contexts = {
            let lock = read_lock!(translation_context);
            lock.target.clone()
        };

        if normalization_contexts.len() > 1 {
            unimplemented!();
        }

        let normalization_context = normalization_contexts.first().unwrap();

        match document_format.format_type {
            DocumentType::Json => {
                let translated = {
                    let lock = read_lock!(translation_context);
                    lock.translated.clone()
                };

                if translated.len() > 1 {
                    unimplemented!();
                }

                let translated = translated.first().unwrap();

                let data =
                    Json::from_denormalization(&translated, Arc::clone(normalization_context), Some(Arc::clone(&translation_context)))?;

                let document = Document {
                    document_type: DocumentType::Json,
                    data,
                    metadata: DocumentMetadata {
                        url: None,
                        date: None,
                        name: None,
                        description: None,
                        semantic_content_types: None,
                        lineage: Lineage::new(),
                    },
                };

                Ok(document)
            }
            DocumentType::PlainText => unimplemented!(),
            DocumentType::JavaScript => unimplemented!(),
            DocumentType::Xml => unimplemented!(),
            DocumentType::Html => unimplemented!(),
            DocumentType::Pdf => unimplemented!(),
        }
    }
}

impl fmt::Display for Document {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.data)
    }
}

fn generate_document_lineage(metadata: &Metadata) -> Lineage {
    let mut hashes: Vec<Hash> = Vec::new();

    hashes.push(Hash::from_str(ROOT));

    if let Some(document_type) = &metadata.document_type {
        hashes.push(Hash::from_str(&document_type.to_string()));
    }

    if let Some(lineage_hash) = &metadata.lineage {
        hashes.push(lineage_hash.clone());
    }

    Lineage::from_hashes(hashes)
}
