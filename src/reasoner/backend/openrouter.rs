use async_trait::async_trait;
use http::StatusCode;
use openrouter_rs::error::OpenRouterError;
use openrouter_rs::types::Effort;
use openrouter_rs::{
    api::chat::*,
    api::embeddings::*,
    types::{ResponseFormat, Role},
    OpenRouterClient,
};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::Semaphore;

use crate::config::CONFIG;
use crate::environment::get_env_variable;
use crate::hash::Hash;
use crate::prelude::*;
use crate::prompt_registry::PromptRegistry;
use crate::reasoner::{
    Capability, CompletionMetadata, EmbeddingMetadata, Reasoner, ReasonerErrors,
};

#[cfg(feature = "openrouter-reasoner")]
pub struct OpenRouterReasoner {
    client: OpenRouterClient,
    prompts: PromptRegistry,
    concurrency_limit: Arc<Semaphore>,
}

#[cfg(feature = "openrouter-reasoner")]
impl OpenRouterReasoner {
    pub fn new(prompts: PromptRegistry) -> Self {
        let api_key = get_env_variable("OPENROUTER_API_KEY");
        let client = OpenRouterClient::builder()
            .api_key(api_key)
            .build()
            .expect("Could not build OpenRouter client");

        OpenRouterReasoner {
            client,
            prompts,
            concurrency_limit: Arc::new(Semaphore::new(37)),
        }
    }
}

#[async_trait]
#[cfg(feature = "openrouter-reasoner")]
impl Reasoner for OpenRouterReasoner {
    fn prompts(&self) -> &PromptRegistry {
        &self.prompts
    }

    async fn complete(
        &self,
        capability: &Capability,
        system_prompt: &str,
        user_prompt: &str,
        schema: serde_json::Value,
    ) -> Result<(String, CompletionMetadata), Errors> {
        let _permit = self
            .concurrency_limit
            .acquire()
            .await
            .expect("Semaphore should never be closed");

        let combined_prompt = format!("{}{}", system_prompt, user_prompt);
        let prompt_hash = Hash::from_str(&combined_prompt);

        let (model, effort, completion_budget) = match capability {
            Capability::Text => ("gpt-6-luna", Effort::Low, 4_096),
            Capability::Label => ("deepseek-v4.1-flash-1017", Effort::Low, 2_048),
            Capability::Classify => ("gpt-6-luna", Effort::Low, 2_048),
            Capability::XPath => ("claude-haiku-5.5", Effort::Xhigh, 32_000),
            Capability::Scheme => ("claude-haiku-5.5", Effort::Xhigh, 32_000),
        };

        // Clone and fix the schema - additionalProperties causes problems
        let mut schema = schema.clone();
        ensure_valid_json_schema(&mut schema);

        let response_format = ResponseFormat::json_schema("structured_response", true, schema);

        let request = ChatCompletionRequest::builder()
            .model(model)
            .messages(vec![
                Message::new(Role::System, system_prompt),
                Message::new(Role::User, user_prompt),
            ])
            .response_format(response_format)
            .reasoning_effort(effort)
            .max_completion_tokens(completion_budget)
            .temperature(0.0)
            .build()
            .expect("Could not construct ChatCompletionRequest");

        match self.client.send_chat_completion(&request).await {
            Ok(response) => {
                log::debug!("┌─── RAW LLM RESPONSE ──────────────────────────────────────────┐");
                log::debug!("{:?}", response);
                log::debug!("└───────────────────────────────────────────────────────────────┘");
                log::debug!("");

                if let Some(content) = response.choices[0].content() {
                    log::debug!(
                        "┌─── LLM RESPONSE CONTENT ──────────────────────────────────────┐"
                    );
                    log::debug!("{}", content);
                    log::debug!(
                        "└───────────────────────────────────────────────────────────────┘"
                    );
                    log::debug!("");

                    #[cfg(debug_assertions)]
                    write_debug_log(system_prompt, user_prompt, &response, &prompt_hash);

                    let metadata = if let Some(usage) = response.usage {
                        CompletionMetadata {
                            input_tokens: usage.prompt_tokens as u32,
                            output_tokens: usage.completion_tokens as u32,
                            cost: usage.cost,
                            prompt_hash,
                        }
                    } else {
                        CompletionMetadata {
                            input_tokens: 0,
                            output_tokens: 0,
                            cost: None,
                            prompt_hash,
                        }
                    };

                    return Ok((content.to_string(), metadata));
                } else {
                    log::error!(
                        "╔═══════════════════════════════════════════════════════════════╗"
                    );
                    log::error!(
                        "║                    NO CONTENT ERROR                           ║"
                    );
                    log::error!(
                        "╚═══════════════════════════════════════════════════════════════╝"
                    );
                    log::error!("No content in LLM response");
                    Err(Errors::UnexpectedError(
                        "No content in LLM response".to_string(),
                    ))
                }
            }
            Err(error) => {
                log::error!("╔═══════════════════════════════════════════════════════════════╗");
                log::error!("║                    REQUEST ERROR                              ║");
                log::error!("╚═══════════════════════════════════════════════════════════════╝");
                log::error!("Failed to get response from OpenRouter: {}", error);

                match error {
                    OpenRouterError::Api(ref api_error) => {
                        match api_error.status {
                            StatusCode::BAD_REQUEST => {
                                log::error!("┌─── 400 BAD REQUEST DETAILS ──────────────────────────────────┐");
                                log::error!("Model: {}", model);
                                log::error!("System prompt length: {} chars", system_prompt.len());
                                log::error!("User prompt length: {} chars", user_prompt.len());
                                log::error!("Raw error: {:?}", api_error);
                                log::error!("└───────────────────────────────────────────────────────────────┘");
                                Err(Errors::UnexpectedError(
                                    "400 Bad Request from OpenRouter".to_string(),
                                ))
                            }
                            StatusCode::PAYMENT_REQUIRED => {
                                Err(ReasonerErrors::InsufficientBackendQuota(error.to_string())
                                    .into())
                            }
                            StatusCode::TOO_MANY_REQUESTS => {
                                Err(ReasonerErrors::RateLimitError(error.to_string()).into())
                            }
                            StatusCode::BAD_GATEWAY
                            | StatusCode::SERVICE_UNAVAILABLE
                            | StatusCode::GATEWAY_TIMEOUT => {
                                Err(ReasonerErrors::TransientBackendError(error.to_string()).into())
                            }
                            _ => Err(Errors::UnexpectedError(format!(
                                "Unexpected OpenRouter error: {}",
                                api_error.status
                            ))),
                        }
                    }
                    _ => Err(Errors::UnexpectedError(format!(
                        "OpenRouter error: {}",
                        error
                    ))),
                }
            }
        }
    }

    async fn embed(
        &self,
        inputs: Vec<String>,
    ) -> Result<(Vec<Vec<f32>>, EmbeddingMetadata), Errors> {
        let _permit = self
            .concurrency_limit
            .acquire()
            .await
            .expect("Semaphore should never be closed");

        let input_count = inputs.len();
        let request = EmbeddingRequest::new("openai/text-embedding-3-small", inputs);

        let response = self
            .client
            .models()
            .create_embedding(&request)
            .await
            .map_err(|e| {
                log::error!("╔═══════════════════════════════════════════════════════════════╗");
                log::error!("║              EMBEDDING REQUEST ERROR                         ║");
                log::error!("╚═══════════════════════════════════════════════════════════════╝");
                log::error!("Embedding request failed for {} inputs", input_count);

                match e {
                    OpenRouterError::Api(ref api_error) => {
                        log::error!("Status: {:?}", api_error.status);
                        log::error!("Error: {:?}", api_error);

                        match api_error.status {
                            StatusCode::PAYMENT_REQUIRED => Errors::ReasonerError(
                                ReasonerErrors::InsufficientBackendQuota(e.to_string()),
                            ),
                            StatusCode::TOO_MANY_REQUESTS => {
                                Errors::ReasonerError(ReasonerErrors::RateLimitError(e.to_string()))
                            }
                            StatusCode::BAD_REQUEST => {
                                Errors::ReasonerError(ReasonerErrors::EmbeddingError(format!(
                                    "Embedding API 400 Bad Request: {:?}",
                                    api_error
                                )))
                            }
                            StatusCode::BAD_GATEWAY
                            | StatusCode::SERVICE_UNAVAILABLE
                            | StatusCode::GATEWAY_TIMEOUT => Errors::ReasonerError(
                                ReasonerErrors::TransientBackendError(e.to_string()),
                            ),
                            _ => Errors::UnexpectedError(format!(
                                "Unexpected embedding API error: {}",
                                api_error.status
                            )),
                        }
                    }
                    _ => {
                        log::error!("Non-API error: {}", e);
                        Errors::UnexpectedError(format!("Embedding API error: {}", e))
                    }
                }
            })?;

        let data = response.data;

        if data.len() != input_count {
            log::error!(
                "Embedding response count mismatch: expected {}, got {}",
                input_count,
                data.len()
            );
            return Err(ReasonerErrors::EmbeddingError(format!(
                "Embedding response count ({}) doesn't match input count ({})",
                data.len(),
                input_count
            ))
            .into());
        }

        let mut sorted_data = data;
        sorted_data.sort_by_key(|d| d.index.unwrap_or(0));

        let vectors: Result<Vec<Vec<f32>>, Errors> = sorted_data
            .into_iter()
            .enumerate()
            .map(|(idx, d)| match d.embedding {
                EmbeddingVector::Float(v) => {
                    let floats: Vec<f32> = v.into_iter().map(|x| x as f32).collect();
                    Ok(floats)
                }
                _ => {
                    log::error!("Unexpected embedding format at index {}", idx);
                    Err(ReasonerErrors::EmbeddingError(format!(
                        "Unexpected embedding format at index {}: expected Float vector",
                        idx
                    ))
                    .into())
                }
            })
            .collect();

        let vectors = vectors?;

        let metadata = EmbeddingMetadata {
            input_tokens: response.usage.map(|u| u.prompt_tokens).unwrap_or(0),
        };

        log::debug!(
            "Embedding succeeded: {} vectors, {} tokens",
            vectors.len(),
            metadata.input_tokens
        );
        Ok((vectors, metadata))
    }
}

#[cfg(debug_assertions)]
fn write_debug_log<T: std::fmt::Debug>(
    system_prompt: &str,
    user_prompt: &str,
    response: &T,
    hash: &Hash,
) {
    use std::fs;

    let debug_dir = {
        let config = CONFIG.read().unwrap();
        PathBuf::from(&config.dev.debug_dir)
    };

    let file_path = debug_dir.join(format!("{}.txt", hash));

    let content = format!(
        "=== SYSTEM PROMPT ===\n{}\n\n=== USER PROMPT ===\n{}\n\n=== LLM RESPONSE ===\n{:#?}",
        system_prompt, user_prompt, response
    );

    if let Err(e) = fs::write(&file_path, content) {
        log::warn!("Failed to write debug log to {:?}: {}", file_path, e);
    }
}

fn ensure_valid_json_schema(schema: &mut serde_json::Value) {
    match schema {
        serde_json::Value::Object(obj) => {
            // Add additionalProperties: false
            if obj.get("type").map(|t| t.as_str()) == Some(Some("object")) {
                if !obj.contains_key("additionalProperties") {
                    obj.insert("additionalProperties".to_string(), serde_json::json!(false));
                }

                // Ensure ALL properties are in required array
                if let Some(serde_json::Value::Object(props)) = obj.get("properties") {
                    let prop_keys: Vec<String> = props.keys().cloned().collect();
                    let required = obj
                        .entry("required".to_string())
                        .or_insert_with(|| serde_json::json!([]));

                    if let serde_json::Value::Array(required_arr) = required {
                        for key in prop_keys {
                            if !required_arr.iter().any(|v| v.as_str() == Some(&key)) {
                                required_arr.push(serde_json::json!(key));
                            }
                        }
                    }
                }
            }

            // Recursively process nested objects
            if let Some(serde_json::Value::Object(props)) = obj.get_mut("properties") {
                for (_, prop_schema) in props.iter_mut() {
                    ensure_valid_json_schema(prop_schema);
                }
            }
            if let Some(serde_json::Value::Object(defs)) = obj.get_mut("$defs") {
                for (_, def_schema) in defs.iter_mut() {
                    ensure_valid_json_schema(def_schema);
                }
            }
            if let Some(items_schema) = obj.get_mut("items") {
                ensure_valid_json_schema(items_schema);
            }
        }
        _ => {}
    }
}
