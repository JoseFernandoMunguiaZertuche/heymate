use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use base64::{Engine as _, engine::general_purpose};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AIConfig {
    pub provider: AIProvider,
    pub api_key: String,
    pub model: String,
    pub temperature: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum AIProvider {
    OpenAI,
    Anthropic,
    Local,
}

pub use heymate_core::{ChatMessage, OpenAIChatResponse, OpenAIChoice};

#[derive(Debug, Serialize, Deserialize)]
pub struct OpenAIChatRequest {
    pub model: String,
    pub messages: Vec<ChatMessage>,
    pub temperature: f32,
    pub max_tokens: Option<u32>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct AnthropicMessage {
    pub role: String,
    pub content: Vec<AnthropicContent>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum AnthropicContent {
    #[serde(rename = "text")]
    Text { text: String },
    #[serde(rename = "image")]
    Image {
        source: AnthropicImageSource
    },
}

#[derive(Debug, Serialize, Deserialize)]
pub struct AnthropicImageSource {
    #[serde(rename = "type")]
    pub source_type: String,
    pub media_type: String,
    pub data: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct AnthropicRequest {
    pub model: String,
    pub max_tokens: u32,
    pub temperature: f32,
    pub messages: Vec<AnthropicMessage>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct AnthropicResponse {
    pub content: Vec<AnthropicResponseContent>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum AnthropicResponseContent {
    #[serde(rename = "text")]
    Text { text: String },
}

pub struct AIService {
    config: AIConfig,
    client: reqwest::Client,
}

impl AIService {
    pub fn new(config: AIConfig) -> Self {
        Self {
            config,
            client: reqwest::Client::new(),
        }
    }

    pub async fn chat(&self, message: &str) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
        match self.config.provider {
            AIProvider::OpenAI => self.chat_openai(message, None).await,
            AIProvider::Anthropic => self.chat_anthropic(message, None).await,
            AIProvider::Local => self.chat_local(message).await,
        }
    }

    pub async fn chat_with_image(&self, message: &str, image_path: &PathBuf) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
        match self.config.provider {
            AIProvider::OpenAI => self.chat_openai(message, Some(image_path)).await,
            AIProvider::Anthropic => self.chat_anthropic(message, Some(image_path)).await,
            AIProvider::Local => {
                Err("Local image analysis is unavailable".into())
            }
        }
    }

    async fn chat_openai(&self, message: &str, image_path: Option<&PathBuf>) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
        let url = "https://api.openai.com/v1/chat/completions";

        let mut messages = vec![];

        if let Some(img_path) = image_path {
            // For OpenAI, we need to encode the image as base64
            let image_data = std::fs::read(img_path)?;
            let base64_image = general_purpose::STANDARD.encode(&image_data);

            let content = format!(
                r#"[
                    {{"type": "text", "text": "{}"}},
                    {{"type": "image_url", "image_url": {{"url": "data:image/png;base64,{}"}}}}
                ]"#,
                message, base64_image
            );

            messages.push(ChatMessage {
                role: "user".to_string(),
                content,
            });
        } else {
            messages.push(ChatMessage {
                role: "user".to_string(),
                content: message.to_string(),
            });
        }

        let request = OpenAIChatRequest {
            model: self.config.model.clone(),
            messages,
            temperature: self.config.temperature,
            max_tokens: Some(2000),
        };

        let response = self.client
            .post(url)
            .header("Authorization", format!("Bearer {}", self.config.api_key))
            .header("Content-Type", "application/json")
            .json(&request)
            .send()
            .await?;

        if !response.status().is_success() {
            let error_text = response.text().await?;
            return Err(format!("OpenAI API error: {}", error_text).into());
        }

        let chat_response: OpenAIChatResponse = response.json().await?;

        if let Some(choice) = chat_response.choices.first() {
            Ok(choice.message.content.clone())
        } else {
            Err("No response from OpenAI".into())
        }
    }

    async fn chat_anthropic(&self, message: &str, image_path: Option<&PathBuf>) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
        let url = "https://api.anthropic.com/v1/messages";

        let mut content = vec![AnthropicContent::Text {
            text: message.to_string()
        }];

        if let Some(img_path) = image_path {
            let image_data = std::fs::read(img_path)?;
            let base64_image = general_purpose::STANDARD.encode(&image_data);

            content.push(AnthropicContent::Image {
                source: AnthropicImageSource {
                    source_type: "base64".to_string(),
                    media_type: "image/png".to_string(),
                    data: base64_image,
                }
            });
        }

        let messages = vec![AnthropicMessage {
            role: "user".to_string(),
            content,
        }];

        let request = AnthropicRequest {
            model: self.config.model.clone(),
            max_tokens: 2000,
            temperature: self.config.temperature,
            messages,
        };

        let response = self.client
            .post(url)
            .header("x-api-key", &self.config.api_key)
            .header("Content-Type", "application/json")
            .header("anthropic-version", "2023-06-01")
            .json(&request)
            .send()
            .await?;

        if !response.status().is_success() {
            let error_text = response.text().await?;
            return Err(format!("Anthropic API error: {}", error_text).into());
        }

        let chat_response: AnthropicResponse = response.json().await?;

        if let Some(content) = chat_response.content.first() {
            match content {
                AnthropicResponseContent::Text { text } => Ok(text.clone()),
            }
        } else {
            Err("No response from Anthropic".into())
        }
    }

    async fn chat_local(&self, message: &str) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
        let messages = vec![ChatMessage { role: "user".into(), content: message.into() }];
        Ok(heymate_core::complete(&self.config.model, messages, self.config.temperature).await?)
    }
}

impl Default for AIConfig {
    fn default() -> Self {
        Self {
            provider: AIProvider::OpenAI,
            api_key: String::new(),
            model: "gpt-4o".to_string(),
            temperature: 0.7,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::*;
    use std::path::PathBuf;
    use std::sync::Arc;
    use tempfile::TempDir;

    #[fixture]
    fn openai_config() -> AIConfig {
        AIConfig {
            provider: AIProvider::OpenAI,
            api_key: "test-key".to_string(),
            model: "gpt-4o".to_string(),
            temperature: 0.7,
        }
    }

    #[fixture]
    fn anthropic_config() -> AIConfig {
        AIConfig {
            provider: AIProvider::Anthropic,
            api_key: "test-key".to_string(),
            model: "claude-3-sonnet-20240229".to_string(),
            temperature: 0.5,
        }
    }

    #[fixture]
    fn local_config() -> AIConfig {
        AIConfig {
            provider: AIProvider::Local,
            api_key: String::new(),
            model: "local-model".to_string(),
            temperature: 0.8,
        }
    }

    #[fixture]
    fn temp_dir() -> TempDir {
        TempDir::new().unwrap()
    }

    #[fixture]
    fn test_image_path(temp_dir: TempDir) -> PathBuf {
        let path = temp_dir.path().join("test_image.png");

        // Create a simple PNG file (1x1 pixel)
        let png_data = vec![
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, // PNG signature
            0x00, 0x00, 0x00, 0x0D, // IHDR chunk length
            0x49, 0x48, 0x44, 0x52, // IHDR
            0x00, 0x00, 0x00, 0x01, // Width: 1
            0x00, 0x00, 0x00, 0x01, // Height: 1
            0x08, 0x02, 0x00, 0x00, 0x00, // Bit depth: 8, Color type: 2, Compression: 0, Filter: 0, Interlace: 0
            0x90, 0x77, 0x53, 0xDE, // CRC
            0x00, 0x00, 0x00, 0x0C, // IDAT chunk length
            0x49, 0x44, 0x41, 0x54, // IDAT
            0x08, 0x99, 0x01, 0x01, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0x00, 0x00, 0x00, // Compressed pixel data
            0x02, 0x00, 0x01, // CRC placeholder
            0x00, 0x00, 0x00, 0x00, // IEND chunk length
            0x49, 0x45, 0x4E, 0x44, // IEND
            0xAE, 0x42, 0x60, 0x82, // CRC
        ];

        std::fs::write(&path, png_data).unwrap();
        path
    }

    #[rstest]
    fn test_ai_config_default() {
        let config = AIConfig::default();

        assert!(matches!(config.provider, AIProvider::OpenAI));
        assert_eq!(config.api_key, "");
        assert_eq!(config.model, "gpt-4o");
        assert_eq!(config.temperature, 0.7);
    }

    #[rstest]
    fn test_ai_config_creation(
        openai_config: AIConfig,
        anthropic_config: AIConfig,
        local_config: AIConfig,
    ) {
        // Test different provider configurations
        assert!(matches!(openai_config.provider, AIProvider::OpenAI));
        assert_eq!(openai_config.api_key, "test-key");
        assert_eq!(openai_config.model, "gpt-4o");

        assert!(matches!(anthropic_config.provider, AIProvider::Anthropic));
        assert_eq!(anthropic_config.model, "claude-3-sonnet-20240229");
        assert_eq!(anthropic_config.temperature, 0.5);

        assert!(matches!(local_config.provider, AIProvider::Local));
        assert_eq!(local_config.api_key, "");
        assert_eq!(local_config.temperature, 0.8);
    }

    #[rstest]
    fn test_ai_service_creation(openai_config: AIConfig) {
        let service = AIService::new(openai_config.clone());

        // We can't access private fields, but we can verify the service was created
        // by checking that it doesn't panic and can be used for method calls
        assert_eq!(service.config.provider as u8, openai_config.provider as u8);
    }

    #[rstest]
    #[tokio::test]
    async fn test_local_ai_chat_with_image(
        local_config: AIConfig,
        test_image_path: PathBuf,
    ) {
        let service = AIService::new(local_config);

        let result = service.chat_with_image("Describe this image", &test_image_path).await;
        assert!(result.unwrap_err().to_string().contains("unavailable"));
    }

    #[rstest]
    fn test_chat_message_creation() {
        let message = ChatMessage {
            role: "user".to_string(),
            content: "Test message".to_string(),
        };

        assert_eq!(message.role, "user");
        assert_eq!(message.content, "Test message");
    }

    #[rstest]
    fn test_openai_request_structure() {
        let messages = vec![
            ChatMessage {
                role: "user".to_string(),
                content: "Hello".to_string(),
            }
        ];

        let request = OpenAIChatRequest {
            model: "gpt-4o".to_string(),
            messages,
            temperature: 0.7,
            max_tokens: Some(1000),
        };

        assert_eq!(request.model, "gpt-4o");
        assert_eq!(request.messages.len(), 1);
        assert_eq!(request.temperature, 0.7);
        assert_eq!(request.max_tokens, Some(1000));
    }

    #[rstest]
    fn test_anthropic_message_structure() {
        let content = vec![
            AnthropicContent::Text {
                text: "Hello".to_string()
            }
        ];

        let message = AnthropicMessage {
            role: "user".to_string(),
            content,
        };

        assert_eq!(message.role, "user");
        assert_eq!(message.content.len(), 1);

        if let AnthropicContent::Text { text } = &message.content[0] {
            assert_eq!(text, "Hello");
        } else {
            panic!("Expected text content");
        }
    }

    #[rstest]
    fn test_anthropic_image_content() {
        let image_source = AnthropicImageSource {
            source_type: "base64".to_string(),
            media_type: "image/png".to_string(),
            data: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8/5+hHgAHggJ/PchI7wAAAABJRU5ErkJggg==".to_string(),
        };

        let content = AnthropicContent::Image {
            source: image_source
        };

        if let AnthropicContent::Image { source } = content {
            assert_eq!(source.source_type, "base64");
            assert_eq!(source.media_type, "image/png");
            assert!(!source.data.is_empty());
        } else {
            panic!("Expected image content");
        }
    }

    #[rstest]
    fn test_anthropic_request_structure() {
        let messages = vec![
            AnthropicMessage {
                role: "user".to_string(),
                content: vec![
                    AnthropicContent::Text {
                        text: "Hello".to_string()
                    }
                ],
            }
        ];

        let request = AnthropicRequest {
            model: "claude-3-sonnet".to_string(),
            max_tokens: 1000,
            temperature: 0.5,
            messages,
        };

        assert_eq!(request.model, "claude-3-sonnet");
        assert_eq!(request.max_tokens, 1000);
        assert_eq!(request.temperature, 0.5);
        assert_eq!(request.messages.len(), 1);
    }

    #[rstest]
    fn test_provider_enum_variants() {
        let openai = AIProvider::OpenAI;
        let anthropic = AIProvider::Anthropic;
        let local = AIProvider::Local;

        // Test that variants exist and can be compared
        assert_ne!(openai.clone() as u8, anthropic.clone() as u8);
        assert_ne!(openai as u8, local.clone() as u8);
        assert_ne!(anthropic as u8, local as u8);
    }

    #[rstest]
    #[tokio::test]
    async fn test_error_handling_empty_api_key() {
        let config = AIConfig {
            provider: AIProvider::OpenAI,
            api_key: String::new(), // Empty API key
            model: "gpt-4o".to_string(),
            temperature: 0.7,
        };

        let service = AIService::new(config);

        // This would fail in a real implementation with empty API key
        // For now, it will try to make the request and fail
        let result = service.chat("Hello").await;
        assert!(result.is_err(), "Should fail with empty API key");
    }

    #[rstest]
    #[tokio::test]
    async fn test_error_handling_invalid_model() {
        let config = AIConfig {
            provider: AIProvider::OpenAI,
            api_key: "test-key".to_string(),
            model: "invalid-model-name".to_string(),
            temperature: 0.7,
        };

        let service = AIService::new(config);

        // This would fail with invalid model in real API call
        let result = service.chat("Hello").await;
        assert!(result.is_err(), "Should fail with invalid model");
    }

    #[rstest]
    #[tokio::test]
    async fn test_image_path_validation(
        openai_config: AIConfig,
        temp_dir: TempDir,
    ) {
        let service = AIService::new(openai_config);
        let non_existent_path = temp_dir.path().join("non_existent.png");

        let result = service.chat_with_image("Describe this", &non_existent_path).await;
        assert!(result.is_err(), "Should fail with non-existent image file");
    }

    #[rstest]
    fn test_serialization_openai_request() {
        let request = OpenAIChatRequest {
            model: "gpt-4o".to_string(),
            messages: vec![
                ChatMessage {
                    role: "user".to_string(),
                    content: "Hello".to_string(),
                }
            ],
            temperature: 0.7,
            max_tokens: Some(1000),
        };

        let json = serde_json::to_string(&request);
        assert!(json.is_ok(), "Should serialize OpenAI request to JSON");

        let json_str = json.unwrap();
        assert!(json_str.contains("gpt-4o"));
        assert!(json_str.contains("Hello"));
        assert!(json_str.contains("0.7"));
    }

    #[rstest]
    fn test_serialization_anthropic_request() {
        let request = AnthropicRequest {
            model: "claude-3-sonnet".to_string(),
            max_tokens: 1000,
            temperature: 0.5,
            messages: vec![
                AnthropicMessage {
                    role: "user".to_string(),
                    content: vec![
                        AnthropicContent::Text {
                            text: "Hello".to_string()
                        }
                    ],
                }
            ],
        };

        let json = serde_json::to_string(&request);
        assert!(json.is_ok(), "Should serialize Anthropic request to JSON");

        let json_str = json.unwrap();
        assert!(json_str.contains("claude-3-sonnet"));
        assert!(json_str.contains("Hello"));
        assert!(json_str.contains("0.5"));
    }

    #[rstest]
    fn test_deserialization_openai_response() {
        let json = r#"{
            "choices": [
                {
                    "message": {
                        "role": "assistant",
                        "content": "Hello! How can I help you today?"
                    }
                }
            ]
        }"#;

        let response: Result<OpenAIChatResponse, _> = serde_json::from_str(json);
        assert!(response.is_ok(), "Should deserialize OpenAI response from JSON");

        let response = response.unwrap();
        assert_eq!(response.choices.len(), 1);
        assert_eq!(response.choices[0].message.role, "assistant");
        assert!(response.choices[0].message.content.contains("Hello!"));
    }

    #[rstest]
    fn test_deserialization_anthropic_response() {
        let json = r#"{
            "content": [
                {
                    "type": "text",
                    "text": "Hello! How can I assist you today?"
                }
            ]
        }"#;

        let response: Result<AnthropicResponse, _> = serde_json::from_str(json);
        assert!(response.is_ok(), "Should deserialize Anthropic response from JSON");

        let response = response.unwrap();
        assert_eq!(response.content.len(), 1);

        if let AnthropicResponseContent::Text { text } = &response.content[0] {
            assert!(text.contains("Hello!"));
        } else {
            panic!("Expected text response content");
        }
    }

    #[rstest]
    #[tokio::test]
    #[ignore = "requires a running Mullama model"]
    async fn test_concurrent_ai_requests(mut local_config: AIConfig) {
        local_config.model = heymate_core::local_model();
        let service = Arc::new(AIService::new(local_config));

        // Test multiple concurrent requests
        let tasks: Vec<_> = (0..5).map(|i| {
            let service = service.clone();
            async move {
                service.chat(&format!("Request {}", i)).await
            }
        }).collect();

        let results = futures::future::join_all(tasks).await;

        for (i, result) in results.into_iter().enumerate() {
            assert!(result.is_ok(), "Request {} should succeed", i);
            let response = result.unwrap();
            assert!(!response.is_empty());
        }
    }

    #[rstest]
    fn test_ai_config_clone() {
        let original = AIConfig {
            provider: AIProvider::OpenAI,
            api_key: "test".to_string(),
            model: "gpt-4o".to_string(),
            temperature: 0.5,
        };

        let cloned = original.clone();

        assert_eq!(original.api_key, cloned.api_key);
        assert_eq!(original.model, cloned.model);
        assert_eq!(original.temperature, cloned.temperature);
        assert_eq!(original.provider as u8, cloned.provider as u8);
    }

    #[rstest]
    fn test_temperature_bounds() {
        // Test various temperature values
        let configs = vec![
            (0.0, true),   // Minimum valid
            (0.5, true),   // Normal
            (1.0, true),   // Maximum valid
            (2.0, true),   // Above normal (but may be valid for some models)
        ];

        for (temp, should_create) in configs {
            let config = AIConfig {
                provider: AIProvider::OpenAI,
                api_key: "test".to_string(),
                model: "gpt-4o".to_string(),
                temperature: temp,
            };

            if should_create {
                assert_eq!(config.temperature, temp, "Temperature should be set correctly");
            }
        }
    }
}
