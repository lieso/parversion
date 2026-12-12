use std::sync::Arc;
use tokio::task::JoinError;

use crate::basis_node::BasisNode;
use crate::basis_network::BasisNetwork;

#[derive(Clone, Debug)]
pub enum Errors {
    DocumentNotProvided,
    UnexpectedDocumentType,
    DocumentTypeNotProvided,
    FileInputError,
    XmlParseError,
    YamlParseError(String),
    YamlProviderError,
    JsonParseError(String),
    UnexpectedError(String),
    PathConversionError,
    FetchUrlError(String),
    DeficientNormalizationContextError(String),
    DeficientTranslationContextError(String),
    ClassificationNotFound,
    InsufficientPrerequisites(String),
    XPathParseError(String),
    XPathTraverseError(String),
    ProviderError(String),
    UnexpectedParameter(String),
    TooManyTranslationDocuments,
    InvalidRole(String),
    #[allow(dead_code)]
    ReasonerNotConfigured,
    PromptRegistryError(String),
    TaskJoinError(String),
    XsltParseError(String),
    SchemeError(crate::scheme::Errors),
    ReasonerError(crate::reasoner::ReasonerErrors),
}

impl From<crate::reasoner::ReasonerErrors> for Errors {
    fn from(e: crate::reasoner::ReasonerErrors) -> Self {
        Errors::ReasonerError(e)
    }
}

impl From<crate::scheme::Errors> for Errors {
    fn from(e: crate::scheme::Errors) -> Self {
        Errors::SchemeError(e)
    }
}

impl From<JoinError> for Errors {
    fn from(e: JoinError) -> Self {
        Errors::TaskJoinError(e.to_string())
    }
}

impl From<serde_json::Error> for Errors {
    fn from(e: serde_json::Error) -> Self {
        Errors::JsonParseError(e.to_string())
    }
}

#[derive(Clone, Debug)]
pub enum BasisNodeOrNetwork {
    BasisNetwork(Arc<BasisNetwork>),
    BasisNode(Arc<BasisNode>),
}
