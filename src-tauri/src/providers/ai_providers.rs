use super::traits::{AIProvider, AIMessage, AIResponse, AIUsage, ProviderError, ProviderResult};
use async_trait::async_trait;
use base64::{Engine as _, engine::general_purpose};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct OpenAIProvider {
    api_key: String,
    model: String,
    base_url: String,
    client: reqwest::Client,
}

#[derive(Debug, Clone)]
pub struct AnthropicProvider {
    api_key: String,
    model: String,
    base_url: String,
    client: reqwest::Client,
}

#[derive(Debug, Clone)]
pub struct LocalAIProvider {
    model: String,
}

// OpenAI API structures
#[derive(Debug, Serialize, Deserialize)]
struct OpenAIChatRequest {
    model: String,
    messages: Vec<OpenAIChatMessage>,
    temperature: Option<f32>,
    max_tokens: Option<u32>,
}

#[derive(Debug, Serialize, Deserialize)]
struct OpenAIChatMessage {
    role: String,
    content: serde_json::Value,
}

#[derive(Debug, Serialize, Deserialize)]
struct OpenAIChatResponse {
    choices: Vec<OpenAIChoice>,
    usage: Option<OpenAIUsage>,
}

#[derive(Debug, Serialize, Deserialize)]
struct OpenAIChoice {
    message: OpenAIChatMessage,
}

#[derive(Debug, Serialize, Deserialize)]
struct OpenAIUsage {
    prompt_tokens: u32,
    completion_tokens: u32,
    total_tokens: u32,
}

// Anthropic API structures
#[derive(Debug, Serialize, Deserialize)]
struct AnthropicRequest {
    model: String,
    max_tokens: u32,
    temperature: Option<f32>,
    messages: Vec<AnthropicMessage>,
}

#[derive(Debug, Serialize, Deserialize)]
struct AnthropicMessage {
    role: String,
    content: Vec<AnthropicContent>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type")]
enum AnthropicContent {
    #[serde(rename = "text")]
    Text { text: String },
    #[serde(rename = "image")]
    Image { source: AnthropicImageSource },
}

#[derive(Debug, Serialize, Deserialize)]
struct AnthropicImageSource {
    #[serde(rename = "type")]
    source_type: String,
    media_type: String,
    data: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct AnthropicResponse {
    content: Vec<AnthropicResponseContent>,
    usage: Option<AnthropicUsage>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type")]
enum AnthropicResponseContent {
    #[serde(rename = "text")]
    Text { text: String },
}

#[derive(Debug, Serialize, Deserialize)]
struct AnthropicUsage {
    input_tokens: u32,
    output_tokens: u32,
}

impl OpenAIProvider {
    pub fn new(api_key: String, model: String) -> Self {
        Self {
            api_key,
            model,
            base_url: "https://api.openai.com/v1".to_string(),
            client: reqwest::Client::new(),
        }
    }

    pub fn with_base_url(mut self, base_url: String) -> Self {
        self.base_url = base_url;
        self
    }
}

#[async_trait]
impl AIProvider for OpenAIProvider {
    async fn chat(&self, messages: Vec<AIMessage>) -> ProviderResult<AIResponse> {
        let openai_messages: Vec<OpenAIChatMessage> = messages
            .into_iter()
            .map(|msg| OpenAIChatMessage {
                role: msg.role,
                content: serde_json::Value::String(msg.content),
            })
            .collect();

        let request = OpenAIChatRequest {
            model: self.model.clone(),
            messages: openai_messages,
            temperature: Some(0.7),
            max_tokens: Some(2000),
        };

        let response = self
            .client
            .post(&format!("{}/chat/completions", self.base_url))
            .header("Authorization", format!("Bearer {}", self.api_key))
            .header("Content-Type", "application/json")
            .json(&request)
            .send()
            .await
            .map_err(|e| ProviderError::Network(e.to_string()))?;

        if !response.status().is_success() {
            let error_text = response.text().await.unwrap_or_default();
            return Err(ProviderError::Network(format!("OpenAI API error: {}", error_text)));
        }

        let chat_response: OpenAIChatResponse = response
            .json()
            .await
            .map_err(|e| ProviderError::Processing(e.to_string()))?;

        let choice = chat_response
            .choices
            .into_iter()
            .next()
            .ok_or_else(|| ProviderError::Processing("No response from OpenAI".to_string()))?;

        let content = match choice.message.content {
            serde_json::Value::String(text) => text,
            _ => return Err(ProviderError::Processing("Invalid response format".to_string())),
        };

        let usage = chat_response.usage.map(|u| AIUsage {
            prompt_tokens: u.prompt_tokens,
            completion_tokens: u.completion_tokens,
            total_tokens: u.total_tokens,
        });

        Ok(AIResponse {
            content,
            confidence: None,
            usage,
            metadata: HashMap::new(),
        })
    }

    async fn chat_with_image(&self, messages: Vec<AIMessage>, image_path: &PathBuf) -> ProviderResult<AIResponse> {
        let image_data = std::fs::read(image_path)?;
        let base64_image = general_purpose::STANDARD.encode(&image_data);

        let mut openai_messages: Vec<OpenAIChatMessage> = Vec::new();

        for msg in messages {
            let content = serde_json::json!([
                {"type": "text", "text": msg.content},
                {"type": "image_url", "image_url": {"url": format!("data:image/png;base64,{}", base64_image)}}
            ]);

            openai_messages.push(OpenAIChatMessage {
                role: msg.role,
                content,
            });
        }

        let request = OpenAIChatRequest {
            model: self.model.clone(),
            messages: openai_messages,
            temperature: Some(0.7),
            max_tokens: Some(2000),
        };

        let response = self
            .client
            .post(&format!("{}/chat/completions", self.base_url))
            .header("Authorization", format!("Bearer {}", self.api_key))
            .header("Content-Type", "application/json")
            .json(&request)
            .send()
            .await
            .map_err(|e| ProviderError::Network(e.to_string()))?;

        if !response.status().is_success() {
            let error_text = response.text().await.unwrap_or_default();
            return Err(ProviderError::Network(format!("OpenAI API error: {}", error_text)));
        }

        let chat_response: OpenAIChatResponse = response
            .json()
            .await
            .map_err(|e| ProviderError::Processing(e.to_string()))?;

        let choice = chat_response
            .choices
            .into_iter()
            .next()
            .ok_or_else(|| ProviderError::Processing("No response from OpenAI".to_string()))?;

        let content = match choice.message.content {
            serde_json::Value::String(text) => text,
            _ => return Err(ProviderError::Processing("Invalid response format".to_string())),
        };

        let usage = chat_response.usage.map(|u| AIUsage {
            prompt_tokens: u.prompt_tokens,
            completion_tokens: u.completion_tokens,
            total_tokens: u.total_tokens,
        });

        Ok(AIResponse {
            content,
            confidence: None,
            usage,
            metadata: HashMap::new(),
        })
    }

    fn supports_vision(&self) -> bool {
        self.model.contains("gpt-4") && (self.model.contains("vision") || self.model.contains("turbo"))
    }

    fn max_tokens(&self) -> u32 {
        if self.model.contains("gpt-4") {
            8192
        } else {
            4096
        }
    }

    fn provider_name(&self) -> &str {
        "openai"
    }
}

impl AnthropicProvider {
    pub fn new(api_key: String, model: String) -> Self {
        Self {
            api_key,
            model,
            base_url: "https://api.anthropic.com/v1".to_string(),
            client: reqwest::Client::new(),
        }
    }
}

#[async_trait]
impl AIProvider for AnthropicProvider {
    async fn chat(&self, messages: Vec<AIMessage>) -> ProviderResult<AIResponse> {
        let anthropic_messages: Vec<AnthropicMessage> = messages
            .into_iter()
            .map(|msg| AnthropicMessage {
                role: msg.role,
                content: vec![AnthropicContent::Text { text: msg.content }],
            })
            .collect();

        let request = AnthropicRequest {
            model: self.model.clone(),
            max_tokens: 2000,
            temperature: Some(0.7),
            messages: anthropic_messages,
        };

        let response = self
            .client
            .post(&format!("{}/messages", self.base_url))
            .header("x-api-key", &self.api_key)
            .header("Content-Type", "application/json")
            .header("anthropic-version", "2023-06-01")
            .json(&request)
            .send()
            .await
            .map_err(|e| ProviderError::Network(e.to_string()))?;

        if !response.status().is_success() {
            let error_text = response.text().await.unwrap_or_default();
            return Err(ProviderError::Network(format!("Anthropic API error: {}", error_text)));
        }

        let chat_response: AnthropicResponse = response
            .json()
            .await
            .map_err(|e| ProviderError::Processing(e.to_string()))?;

        let content = chat_response
            .content
            .into_iter()
            .find_map(|item| match item {
                AnthropicResponseContent::Text { text } => Some(text),
            })
            .ok_or_else(|| ProviderError::Processing("No text response from Anthropic".to_string()))?;

        let usage = chat_response.usage.map(|u| AIUsage {
            prompt_tokens: u.input_tokens,
            completion_tokens: u.output_tokens,
            total_tokens: u.input_tokens + u.output_tokens,
        });

        Ok(AIResponse {
            content,
            confidence: None,
            usage,
            metadata: HashMap::new(),
        })
    }

    async fn chat_with_image(&self, messages: Vec<AIMessage>, image_path: &PathBuf) -> ProviderResult<AIResponse> {
        let image_data = std::fs::read(image_path)?;
        let base64_image = general_purpose::STANDARD.encode(&image_data);

        let anthropic_messages: Vec<AnthropicMessage> = messages
            .into_iter()
            .map(|msg| AnthropicMessage {
                role: msg.role,
                content: vec![
                    AnthropicContent::Text { text: msg.content },
                    AnthropicContent::Image {
                        source: AnthropicImageSource {
                            source_type: "base64".to_string(),
                            media_type: "image/png".to_string(),
                            data: base64_image.clone(),
                        },
                    },
                ],
            })
            .collect();

        let request = AnthropicRequest {
            model: self.model.clone(),
            max_tokens: 2000,
            temperature: Some(0.7),
            messages: anthropic_messages,
        };

        let response = self
            .client
            .post(&format!("{}/messages", self.base_url))
            .header("x-api-key", &self.api_key)
            .header("Content-Type", "application/json")
            .header("anthropic-version", "2023-06-01")
            .json(&request)
            .send()
            .await
            .map_err(|e| ProviderError::Network(e.to_string()))?;

        if !response.status().is_success() {
            let error_text = response.text().await.unwrap_or_default();
            return Err(ProviderError::Network(format!("Anthropic API error: {}", error_text)));
        }

        let chat_response: AnthropicResponse = response
            .json()
            .await
            .map_err(|e| ProviderError::Processing(e.to_string()))?;

        let content = chat_response
            .content
            .into_iter()
            .find_map(|item| match item {
                AnthropicResponseContent::Text { text } => Some(text),
            })
            .ok_or_else(|| ProviderError::Processing("No text response from Anthropic".to_string()))?;

        let usage = chat_response.usage.map(|u| AIUsage {
            prompt_tokens: u.input_tokens,
            completion_tokens: u.output_tokens,
            total_tokens: u.input_tokens + u.output_tokens,
        });

        Ok(AIResponse {
            content,
            confidence: None,
            usage,
            metadata: HashMap::new(),
        })
    }

    fn supports_vision(&self) -> bool {
        self.model.contains("claude-3")
    }

    fn max_tokens(&self) -> u32 {
        if self.model.contains("claude-3") {
            200000
        } else {
            100000
        }
    }

    fn provider_name(&self) -> &str {
        "anthropic"
    }
}

impl LocalAIProvider {
    pub fn new(model: String) -> Self {
        Self { model }
    }
}

#[async_trait]
impl AIProvider for LocalAIProvider {
    async fn chat(&self, messages: Vec<AIMessage>) -> ProviderResult<AIResponse> {
        let messages = messages.into_iter().map(|m| heymate_core::ChatMessage {
            role: m.role,
            content: m.content,
        }).collect();
        let content = heymate_core::complete(&self.model, messages, 0.5)
            .await.map_err(ProviderError::Processing)?;

        Ok(AIResponse {
            content,
            confidence: None,
            usage: None,
            metadata: HashMap::new(),
        })
    }

    async fn chat_with_image(&self, _messages: Vec<AIMessage>, _image_path: &PathBuf) -> ProviderResult<AIResponse> {
        Err(ProviderError::NotAvailable("Local image analysis is unavailable".into()))
    }

    fn supports_vision(&self) -> bool {
        false // Local AI doesn't support vision by default
    }

    fn max_tokens(&self) -> u32 {
        2048
    }

    fn provider_name(&self) -> &str {
        "local"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::*;

    #[tokio::test]
    async fn test_local_ai_provider_is_text_only() {
        let provider = LocalAIProvider::new("local-model".into());
        assert!(!provider.supports_vision());
        let result = provider.chat_with_image(vec![], &PathBuf::new()).await;
        assert!(matches!(result, Err(ProviderError::NotAvailable(_))));
    }

    #[test]
    fn test_openai_provider_supports_vision() {
        let provider = OpenAIProvider::new("test-key".to_string(), "gpt-4-vision-preview".to_string());
        assert!(provider.supports_vision());

        let provider = OpenAIProvider::new("test-key".to_string(), "gpt-3.5-turbo".to_string());
        assert!(!provider.supports_vision());
    }

    #[test]
    fn test_anthropic_provider_supports_vision() {
        let provider = AnthropicProvider::new("test-key".to_string(), "claude-3-sonnet".to_string());
        assert!(provider.supports_vision());

        let provider = AnthropicProvider::new("test-key".to_string(), "claude-2".to_string());
        assert!(!provider.supports_vision());
    }

    #[test]
    fn test_provider_max_tokens() {
        let openai = OpenAIProvider::new("test-key".to_string(), "gpt-4".to_string());
        assert_eq!(openai.max_tokens(), 8192);

        let anthropic = AnthropicProvider::new("test-key".to_string(), "claude-3-sonnet".to_string());
        assert_eq!(anthropic.max_tokens(), 200000);

        let local = LocalAIProvider::new("local".to_string());
        assert_eq!(local.max_tokens(), 2048);
    }
}
