use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

// Common error type for all providers
#[derive(Debug, thiserror::Error)]
pub enum ProviderError {
    #[error("Configuration error: {0}")]
    Configuration(String),
    #[error("Network error: {0}")]
    Network(String),
    #[error("Processing error: {0}")]
    Processing(String),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
    #[error("Provider not available: {0}")]
    NotAvailable(String),
}

pub type ProviderResult<T> = Result<T, ProviderError>;

// AI Provider Traits
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AIMessage {
    pub role: String,
    pub content: String,
    pub metadata: Option<HashMap<String, String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AIResponse {
    pub content: String,
    pub confidence: Option<f32>,
    pub usage: Option<AIUsage>,
    pub metadata: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AIUsage {
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub total_tokens: u32,
}

#[async_trait]
pub trait AIProvider: Send + Sync {
    async fn chat(&self, messages: Vec<AIMessage>) -> ProviderResult<AIResponse>;
    async fn chat_with_image(&self, messages: Vec<AIMessage>, image_path: &PathBuf) -> ProviderResult<AIResponse>;
    fn supports_vision(&self) -> bool;
    fn max_tokens(&self) -> u32;
    fn provider_name(&self) -> &str;
}

// Screenshot Provider Traits
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScreenshotInfo {
    pub path: PathBuf,
    pub timestamp: chrono::DateTime<chrono::Utc>,
    pub dimensions: (u32, u32),
    pub format: String,
    pub file_size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScreenshotOptions {
    pub format: Option<String>, // "png", "jpg", etc.
    pub quality: Option<u8>, // 0-100 for jpg
    pub monitor_id: Option<String>, // specific monitor
    pub region: Option<(u32, u32, u32, u32)>, // x, y, width, height
}

#[async_trait]
pub trait ScreenshotProvider: Send + Sync {
    async fn capture_screen(&self, options: Option<ScreenshotOptions>) -> ProviderResult<ScreenshotInfo>;
    async fn capture_active_window(&self, options: Option<ScreenshotOptions>) -> ProviderResult<ScreenshotInfo>;
    async fn capture_region(&self, x: u32, y: u32, width: u32, height: u32, options: Option<ScreenshotOptions>) -> ProviderResult<ScreenshotInfo>;
    fn supported_formats(&self) -> Vec<String>;
    fn provider_name(&self) -> &str;
}

// Text Processing Provider Traits
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextAnalysis {
    pub content_type: String, // "code", "email", "url", "markdown", etc.
    pub language: Option<String>,
    pub encoding: String,
    pub line_count: u32,
    pub word_count: u32,
    pub char_count: u32,
    pub metadata: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextTransformation {
    pub original: String,
    pub transformed: String,
    pub transformation_type: String,
    pub confidence: f32,
}

#[async_trait]
pub trait TextProcessor: Send + Sync {
    async fn analyze_text(&self, text: &str) -> ProviderResult<TextAnalysis>;
    async fn detect_content_type(&self, text: &str) -> ProviderResult<String>;
    async fn extract_entities(&self, text: &str) -> ProviderResult<Vec<String>>;
    async fn clean_text(&self, text: &str) -> ProviderResult<String>;
    fn provider_name(&self) -> &str;
}

// Embedding Provider Traits
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmbeddingResponse {
    pub embedding: Vec<f32>,
    pub dimensions: usize,
    pub model: String,
    pub usage: Option<EmbeddingUsage>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmbeddingUsage {
    pub prompt_tokens: u32,
    pub total_tokens: u32,
}

#[async_trait]
pub trait EmbeddingProvider: Send + Sync {
    async fn embed_text(&self, text: &str) -> ProviderResult<EmbeddingResponse>;
    async fn embed_batch(&self, texts: Vec<String>) -> ProviderResult<Vec<EmbeddingResponse>>;
    fn embedding_dimensions(&self) -> usize;
    fn max_input_length(&self) -> usize;
    fn provider_name(&self) -> &str;
}

// Queue Provider Traits
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueueItem {
    pub id: String,
    pub payload: Vec<u8>,
    pub priority: i32,
    pub retry_count: u32,
    pub max_retries: u32,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub scheduled_at: Option<chrono::DateTime<chrono::Utc>>,
    pub metadata: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueueStats {
    pub pending_count: u64,
    pub processing_count: u64,
    pub completed_count: u64,
    pub failed_count: u64,
    pub total_processed: u64,
}

#[async_trait]
pub trait QueueProvider: Send + Sync {
    async fn enqueue(&self, item: QueueItem) -> ProviderResult<String>;
    async fn dequeue(&self) -> ProviderResult<Option<QueueItem>>;
    async fn complete(&self, item_id: &str, result: Option<Vec<u8>>) -> ProviderResult<()>;
    async fn fail(&self, item_id: &str, error: &str, retry: bool) -> ProviderResult<()>;
    async fn get_stats(&self) -> ProviderResult<QueueStats>;
    async fn clear_completed(&self, older_than: chrono::DateTime<chrono::Utc>) -> ProviderResult<u64>;
    fn provider_name(&self) -> &str;
}

// Provider Registry Trait
pub trait ProviderRegistry {
    fn register_ai_provider(&mut self, name: String, provider: Box<dyn AIProvider>);
    fn register_screenshot_provider(&mut self, name: String, provider: Box<dyn ScreenshotProvider>);
    fn register_text_processor(&mut self, name: String, provider: Box<dyn TextProcessor>);
    fn register_embedding_provider(&mut self, name: String, provider: Box<dyn EmbeddingProvider>);
    fn register_queue_provider(&mut self, name: String, provider: Box<dyn QueueProvider>);

    fn get_ai_provider(&self, name: &str) -> Option<&dyn AIProvider>;
    fn get_screenshot_provider(&self, name: &str) -> Option<&dyn ScreenshotProvider>;
    fn get_text_processor(&self, name: &str) -> Option<&dyn TextProcessor>;
    fn get_embedding_provider(&self, name: &str) -> Option<&dyn EmbeddingProvider>;
    fn get_queue_provider(&self, name: &str) -> Option<&dyn QueueProvider>;

    fn list_providers(&self) -> HashMap<String, Vec<String>>;
}