use async_trait::async_trait;
use std::fmt;
use std::sync::{Arc, RwLock};

use crate::basis_field::BasisField;
use crate::basis_group::BasisGroup;
use crate::basis_network::BasisNetwork;
use crate::basis_node::BasisNode;
use crate::classification::Classification;
use crate::hash::Hash;
use crate::network_relationship::NetworkRelationship;
use crate::node_relationship::NodeRelationship;
use crate::normal_context::NormalContext;
use crate::prelude::*;
use crate::prompt_registry::PromptRegistry;
use crate::transformation::Transformation;
use crate::translation_node::TranslationNode;
use crate::traversal::Traversal;
use crate::translation_network::TranslationNetwork;

mod backend;
mod basis_field;
mod basis_group;
mod basis_network;
mod basis_node;
mod classify;
mod document;
mod errors;
mod network_relationship;
mod network_traversal;
mod node_relationship;
mod sampling;
mod transformation;
mod translation;
mod translation_node;
mod traversal;
mod translation_network;

#[cfg(feature = "openrouter-reasoner")]
pub use backend::openrouter;
#[cfg(feature = "void-reasoner")]
pub use backend::voidreasoner;
pub use errors::ReasonerErrors;

pub struct CompletionMetadata {
    pub input_tokens: u32,
    pub output_tokens: u32,
    pub cost: Option<f64>,
    pub prompt_hash: Hash,
}

pub struct EmbeddingMetadata {
    pub input_tokens: u32,
}

#[derive(Debug)]
pub enum Capability {
    Text,
    Label,
    Classify,
    XPath,
    Scheme,
}

pub struct ReasonerMetadata {
    pub tokens: u32,
    pub cost: f64,
    pub prompts: Vec<Hash>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptName {
    SchemaToInstance,
    Transformation,
    Translation,
    TranslationNode,
    BasisField,
    BasisGroup,
    BasisNetwork,
    BasisNode,
    NetworkRelationshipSelf,
    NodeRelationshipOther,
    NodeRelationshipSelf,
    TraversalXPath,
    NetworkTraversalSelf,
}

impl fmt::Display for PromptName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            PromptName::SchemaToInstance => "schema_to_instance",
            PromptName::Transformation => "transformation",
            PromptName::Translation => "translation",
            PromptName::TranslationNode => "translation_node",
            PromptName::BasisField => "basis_field",
            PromptName::BasisGroup => "basis_group",
            PromptName::BasisNetwork => "basis_network",
            PromptName::BasisNode => "basis_node",
            PromptName::NetworkRelationshipSelf => "network_relationship_self",
            PromptName::NodeRelationshipOther => "node_relationship_other",
            PromptName::NodeRelationshipSelf => "node_relationship_self",
            PromptName::TraversalXPath => "traversal_xpath",
            PromptName::NetworkTraversalSelf => "network_traversal_self",
        };
        write!(f, "{}", name)
    }
}

#[async_trait]
pub trait Reasoner: Send + Sync + Sized + 'static {
    fn prompts(&self) -> &PromptRegistry;

    async fn complete(
        &self,
        capability: &Capability,
        system_prompt: &str,
        user_prompt: &str,
        schema: serde_json::Value,
    ) -> Result<(String, CompletionMetadata), Errors>;

    async fn execute<T: for<'de> serde::Deserialize<'de>>(
        &self,
        capability: &Capability,
        system_prompt: &str,
        user_prompt: &str,
        schema: serde_json::Value,
    ) -> Result<(T, CompletionMetadata), Errors> {
        let mut backoff = std::time::Duration::from_millis(100);
        let max_backoff = std::time::Duration::from_secs(30);
        let max_retries = 5;

        for attempt in 0..=max_retries {
            match self
                .complete(capability, system_prompt, user_prompt, schema.clone())
                .await
            {
                Ok((content, metadata)) => {
                    let parsed = serde_json::from_str::<T>(&content).map_err(|e| {
                        log::error!("Failed to parse reasoner response: {}", e);
                        Errors::UnexpectedError("Failed to parse reasoner response".to_string())
                    })?;

                    return Ok((parsed, metadata));
                }
                Err(e) if is_retryable(&e) => {
                    log::warn!(
                        "Retryable error on attempt {}, backing off: {:?}",
                        attempt + 1,
                        e
                    );
                    let jitter = std::time::Duration::from_millis(rand::random::<u64>() % 100);
                    tokio::time::sleep(backoff + jitter).await;
                    backoff = (backoff * 2).min(max_backoff);
                }
                Err(e) => return Err(e),
            }
        }

        unreachable!()
    }

    async fn embed(
        &self,
        inputs: Vec<String>,
    ) -> Result<(Vec<Vec<f32>>, EmbeddingMetadata), Errors>;

    async fn classify(
        &self,
        meta_context: Arc<MetaContext>,
    ) -> Result<(Classification, ReasonerMetadata), Errors> {
        Ok(classify::classify(self, meta_context).await?)
    }

    async fn basis_field(
        &self,
        normalization_context: Arc<RwLock<NormalizationContext>>,
        group: Vec<Arc<Context>>,
        candidate: String,
    ) -> Result<(Option<BasisField>, ReasonerMetadata), Errors> {
        Ok(basis_field::basis_field(self, normalization_context, group, candidate).await?)
    }

    async fn basis_group(
        &self,
        normalization_context: Arc<RwLock<NormalizationContext>>,
        group: Vec<Arc<Context>>,
        acyclic_lineage: Lineage,
        lineage: Option<Lineage>,
        indexed_lineage: Option<Lineage>,
    ) -> Result<(Option<BasisGroup>, ReasonerMetadata), Errors> {
        Ok(basis_group::basis_group(
            self,
            normalization_context,
            group,
            acyclic_lineage,
            lineage,
            indexed_lineage,
        )
        .await?)
    }

    async fn basis_node(
        &self,
        normalization_context: Arc<RwLock<NormalizationContext>>,
        basis_group: Arc<BasisGroup>,
        context_group: Vec<Arc<Context>>,
    ) -> Result<(BasisNode, ReasonerMetadata), Errors> {
        Ok(basis_node::basis_node(self, normalization_context, basis_group, context_group).await?)
    }

    async fn node_relationship(
        &self,
        normalization_context: Arc<RwLock<NormalizationContext>>,
        left: Arc<BasisNode>,
        right: Arc<BasisNode>,
    ) -> Result<(Vec<NodeRelationship>, ReasonerMetadata), Errors> {
        Ok(node_relationship::node_relationship(self, normalization_context, left, right).await?)
    }

    async fn basis_network(
        &self,
        normalization_context: Arc<RwLock<NormalizationContext>>,
        basis_nodes: Vec<Arc<BasisNode>>,
        relationships: Vec<Arc<NodeRelationship>>,
    ) -> Result<(BasisNetwork, ReasonerMetadata), Errors> {
        Ok(
            basis_network::basis_network(self, normalization_context, basis_nodes, relationships)
                .await?,
        )
    }

    async fn network_relationship(
        &self,
        normalization_context: Arc<RwLock<NormalizationContext>>,
        left: Arc<BasisNetwork>,
        right: Arc<BasisNetwork>,
    ) -> Result<(NetworkRelationship, ReasonerMetadata), Errors> {
        Ok(
            network_relationship::network_relationship(self, normalization_context, left, right)
                .await?,
        )
    }

    async fn generate_document_from_schema(
        &self,
        schema: String,
    ) -> Result<(String, ReasonerMetadata), Errors> {
        document::generate_document_from_schema(self, schema).await
    }

    async fn translation_node(
        &self,
        translation_context: Arc<RwLock<TranslationContext>>,
        left_lineage: Lineage,
        left_contexts: Vec<Arc<NormalContext>>,
        right_lineage: Lineage,
        right_contexts: Vec<Arc<NormalContext>>,
    ) -> Result<(Option<TranslationNode>, ReasonerMetadata), Errors> {
        translation_node::translation_node(
            self,
            translation_context,
            left_lineage,
            left_contexts,
            right_lineage,
            right_contexts,
        )
        .await
    }

    async fn transformation(
        &self,
        normalization_context: Arc<RwLock<NormalizationContext>>,
        field: String,
        image: String,
        description: String,
        contexts: Vec<Arc<Context>>,
    ) -> Result<(Transformation, ReasonerMetadata), Errors> {
        transformation::transformation(
            self,
            normalization_context,
            field,
            image,
            description,
            contexts,
        )
        .await
    }

    async fn translation(
        &self,
        translation_context: Arc<RwLock<TranslationContext>>,
        left_field: String,
        left_contexts: Vec<Arc<NormalContext>>,
        right_field: String,
        right_contexts: Vec<Arc<NormalContext>>,
    ) -> Result<(Transformation, ReasonerMetadata), Errors> {
        translation::translation(
            self,
            translation_context,
            left_field,
            left_contexts,
            right_field,
            right_contexts,
        )
        .await
    }

    async fn traversal(
        &self,
        normalization_context: Arc<RwLock<NormalizationContext>>,
        left: Arc<BasisNode>,
        right: Arc<BasisNode>,
    ) -> Result<(Traversal, ReasonerMetadata), Errors> {
        traversal::traversal(self, normalization_context, left, right).await
    }

    async fn network_traversal(
        &self,
        normalization_context: Arc<RwLock<NormalizationContext>>,
        left: Arc<BasisNetwork>,
        right: Arc<BasisNetwork>,
    ) -> Result<(Traversal, ReasonerMetadata), Errors> {
        network_traversal::network_traversal(self, normalization_context, left, right).await
    }

    async fn translation_network(
        &self,
        translation_context: Arc<RwLock<TranslationContext>>,
        left: (Arc<RwLock<NormalizationContext>>, Arc<BasisNetwork>),
        right: (Arc<RwLock<NormalizationContext>>, BasisNodeOrNetwork),
    ) -> Result<(Option<TranslationNetwork>, ReasonerMetadata), Errors> {
        translation_network::translation_network(self, translation_context, left, right).await
    }
}

fn is_retryable(error: &Errors) -> bool {
    matches!(
        error,
        Errors::ReasonerError(
            ReasonerErrors::RateLimitError(_) | ReasonerErrors::TransientBackendError(_)
        )
    )
}

async fn get_system_prompt<R: Reasoner>(
    reasoner: &R,
    lineage: Lineage,
    name: PromptName,
) -> Result<String, Errors> {
    for index in (0..lineage.source_hashes.len()).rev() {
        let path = lineage.source_hashes[0..index + 1]
            .iter()
            .fold(String::new(), |acc, hash| {
                let hash_str = hash.to_string().unwrap();

                if acc.is_empty() {
                    hash_str
                } else {
                    format!("{}/{}", acc, hash_str)
                }
            });

        log::debug!("path: {}", path);

        if let Some(system_prompt) = reasoner.prompts().get(&path, &name.to_string()).await? {
            return Ok(system_prompt);
        }
    }

    Err(ReasonerErrors::UnavailableSystemPrompt(format!(
        "Expected a {} system prompt in the prompts directory",
        name
    ))
    .into())
}
