use async_trait::async_trait;

use crate::prelude::*;
use crate::prompt_registry::PromptRegistry;
use crate::reasoner::{
    Capability, CompletionMetadata, EmbeddingMetadata, Reasoner, ReasonerErrors,
};

pub struct VoidReasoner {
    prompts: PromptRegistry,
}

#[cfg(feature = "openrouter-reasoner")]
impl VoidReasoner {
    pub fn new(prompts: PromptRegistry) -> Self {
        VoidReasoner {
            prompts,
        }
    }
}

#[async_trait]
#[cfg(feature = "void-reasoner")]
impl Reasoner for VoidReasoner {
    fn prompts(&self) -> &PromptRegistry {
        &self.prompts
    }

    async fn complete(
        &self,
        _capability: &Capability,
        _system_prompt: &str,
        _user_prompt: &str,
        _schema: serde_json::Value,
    ) -> Result<(String, CompletionMetadata), Errors> {
        Err(ReasonerErrors::Unreasonable("A reasoner is not configured".to_string()).into())
    }

    async fn embed(
        &self,
        _inputs: Vec<String>,
    ) -> Result<(Vec<Vec<f32>>, EmbeddingMetadata), Errors> {
        Err(ReasonerErrors::Unreasonable("A reasoner is not configured".to_string()).into())
    }
}
