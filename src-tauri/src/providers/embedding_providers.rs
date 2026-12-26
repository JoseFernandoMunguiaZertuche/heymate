use super::traits::{EmbeddingProvider, EmbeddingResponse, EmbeddingUsage, ProviderError, ProviderResult};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

#[derive(Debug, Clone)]
pub struct OpenAIEmbeddingProvider {
    api_key: String,
    model: String,
    base_url: String,
    client: reqwest::Client,
}

#[derive(Debug, Clone)]
pub struct LocalEmbeddingProvider {
    dimensions: usize,
    model_name: String,
}

#[derive(Debug, Clone)]
pub struct MockEmbeddingProvider {
    dimensions: usize,
    should_fail: bool,
}

// OpenAI API structures
#[derive(Debug, Serialize, Deserialize)]
struct OpenAIEmbeddingRequest {
    input: Vec<String>,
    model: String,
    encoding_format: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct OpenAIEmbeddingResponse {
    data: Vec<OpenAIEmbeddingData>,
    usage: OpenAIEmbeddingUsageData,
}

#[derive(Debug, Serialize, Deserialize)]
struct OpenAIEmbeddingData {
    embedding: Vec<f32>,
    index: usize,
}

#[derive(Debug, Serialize, Deserialize)]
struct OpenAIEmbeddingUsageData {
    prompt_tokens: u32,
    total_tokens: u32,
}

impl OpenAIEmbeddingProvider {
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

    fn get_dimensions_for_model(&self) -> usize {
        match self.model.as_str() {
            "text-embedding-ada-002" => 1536,
            "text-embedding-3-small" => 1536,
            "text-embedding-3-large" => 3072,
            _ => 1536, // Default
        }
    }

    fn get_max_input_for_model(&self) -> usize {
        match self.model.as_str() {
            "text-embedding-ada-002" => 8191,
            "text-embedding-3-small" => 8191,
            "text-embedding-3-large" => 8191,
            _ => 8191, // Default
        }
    }
}

#[async_trait]
impl EmbeddingProvider for OpenAIEmbeddingProvider {
    async fn embed_text(&self, text: &str) -> ProviderResult<EmbeddingResponse> {
        let request = OpenAIEmbeddingRequest {
            input: vec![text.to_string()],
            model: self.model.clone(),
            encoding_format: Some("float".to_string()),
        };

        let response = self
            .client
            .post(&format!("{}/embeddings", self.base_url))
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

        let embedding_response: OpenAIEmbeddingResponse = response
            .json()
            .await
            .map_err(|e| ProviderError::Processing(e.to_string()))?;

        let data = embedding_response
            .data
            .into_iter()
            .next()
            .ok_or_else(|| ProviderError::Processing("No embedding data returned".to_string()))?;

        Ok(EmbeddingResponse {
            embedding: data.embedding,
            dimensions: self.get_dimensions_for_model(),
            model: self.model.clone(),
            usage: Some(EmbeddingUsage {
                prompt_tokens: embedding_response.usage.prompt_tokens,
                total_tokens: embedding_response.usage.total_tokens,
            }),
        })
    }

    async fn embed_batch(&self, texts: Vec<String>) -> ProviderResult<Vec<EmbeddingResponse>> {
        let request = OpenAIEmbeddingRequest {
            input: texts.clone(),
            model: self.model.clone(),
            encoding_format: Some("float".to_string()),
        };

        let response = self
            .client
            .post(&format!("{}/embeddings", self.base_url))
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

        let embedding_response: OpenAIEmbeddingResponse = response
            .json()
            .await
            .map_err(|e| ProviderError::Processing(e.to_string()))?;

        let mut results = Vec::new();
        for data in embedding_response.data {
            results.push(EmbeddingResponse {
                embedding: data.embedding,
                dimensions: self.get_dimensions_for_model(),
                model: self.model.clone(),
                usage: Some(EmbeddingUsage {
                    prompt_tokens: embedding_response.usage.prompt_tokens / texts.len() as u32,
                    total_tokens: embedding_response.usage.total_tokens / texts.len() as u32,
                }),
            });
        }

        Ok(results)
    }

    fn embedding_dimensions(&self) -> usize {
        self.get_dimensions_for_model()
    }

    fn max_input_length(&self) -> usize {
        self.get_max_input_for_model()
    }

    fn provider_name(&self) -> &str {
        "openai"
    }
}

impl LocalEmbeddingProvider {
    pub fn new(dimensions: usize, model_name: String) -> Self {
        Self {
            dimensions,
            model_name,
        }
    }

    fn generate_simple_embedding(&self, text: &str) -> Vec<f32> {
        // Simple deterministic embedding based on text content
        let mut hasher = DefaultHasher::new();
        text.hash(&mut hasher);
        let base_hash = hasher.finish();

        let mut embedding = Vec::with_capacity(self.dimensions);

        // Generate embedding values based on text characteristics
        for i in 0..self.dimensions {
            let mut hasher = DefaultHasher::new();
            (base_hash + i as u64).hash(&mut hasher);
            text.len().hash(&mut hasher);

            // Add some text-specific features
            let word_count = text.split_whitespace().count();
            let char_diversity = text.chars().collect::<std::collections::HashSet<_>>().len();

            word_count.hash(&mut hasher);
            char_diversity.hash(&mut hasher);

            let hash = hasher.finish();
            let normalized = (hash % 1000) as f32 / 1000.0; // 0.0 to 1.0
            let centered = (normalized - 0.5) * 2.0; // -1.0 to 1.0

            embedding.push(centered);
        }

        // Normalize the embedding vector
        let magnitude: f32 = embedding.iter().map(|x| x * x).sum::<f32>().sqrt();
        if magnitude > 0.0 {
            for val in &mut embedding {
                *val /= magnitude;
            }
        }

        embedding
    }
}

#[async_trait]
impl EmbeddingProvider for LocalEmbeddingProvider {
    async fn embed_text(&self, text: &str) -> ProviderResult<EmbeddingResponse> {
        // Simulate some processing time
        tokio::time::sleep(tokio::time::Duration::from_millis(10)).await;

        let embedding = self.generate_simple_embedding(text);

        Ok(EmbeddingResponse {
            embedding,
            dimensions: self.dimensions,
            model: self.model_name.clone(),
            usage: None, // Local models don't have usage tracking
        })
    }

    async fn embed_batch(&self, texts: Vec<String>) -> ProviderResult<Vec<EmbeddingResponse>> {
        let mut results = Vec::new();

        for text in texts {
            let response = self.embed_text(&text).await?;
            results.push(response);
        }

        Ok(results)
    }

    fn embedding_dimensions(&self) -> usize {
        self.dimensions
    }

    fn max_input_length(&self) -> usize {
        8192 // Reasonable default for local models
    }

    fn provider_name(&self) -> &str {
        "local"
    }
}

impl MockEmbeddingProvider {
    pub fn new(dimensions: usize) -> Self {
        Self {
            dimensions,
            should_fail: false,
        }
    }

    pub fn with_failure(mut self, should_fail: bool) -> Self {
        self.should_fail = should_fail;
        self
    }

    fn generate_mock_embedding(&self, text: &str) -> Vec<f32> {
        // Generate deterministic mock embeddings for testing
        let mut embedding = Vec::with_capacity(self.dimensions);

        for i in 0..self.dimensions {
            let val = ((text.len() + i) % 1000) as f32 / 1000.0;
            embedding.push(val);
        }

        embedding
    }
}

#[async_trait]
impl EmbeddingProvider for MockEmbeddingProvider {
    async fn embed_text(&self, text: &str) -> ProviderResult<EmbeddingResponse> {
        if self.should_fail {
            return Err(ProviderError::Processing("Mock failure".to_string()));
        }

        let embedding = self.generate_mock_embedding(text);

        Ok(EmbeddingResponse {
            embedding,
            dimensions: self.dimensions,
            model: "mock-model".to_string(),
            usage: Some(EmbeddingUsage {
                prompt_tokens: text.split_whitespace().count() as u32,
                total_tokens: text.split_whitespace().count() as u32,
            }),
        })
    }

    async fn embed_batch(&self, texts: Vec<String>) -> ProviderResult<Vec<EmbeddingResponse>> {
        if self.should_fail {
            return Err(ProviderError::Processing("Mock failure".to_string()));
        }

        let mut results = Vec::new();
        for text in texts {
            let response = self.embed_text(&text).await?;
            results.push(response);
        }

        Ok(results)
    }

    fn embedding_dimensions(&self) -> usize {
        self.dimensions
    }

    fn max_input_length(&self) -> usize {
        1000 // Small limit for testing
    }

    fn provider_name(&self) -> &str {
        "mock"
    }
}

// Utility functions for embeddings
pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() {
        return 0.0;
    }

    let dot_product: f32 = a.iter().zip(b.iter()).map(|(x, y)| x * y).sum();
    let magnitude_a: f32 = a.iter().map(|x| x * x).sum::<f32>().sqrt();
    let magnitude_b: f32 = b.iter().map(|x| x * x).sum::<f32>().sqrt();

    if magnitude_a == 0.0 || magnitude_b == 0.0 {
        return 0.0;
    }

    dot_product / (magnitude_a * magnitude_b)
}

pub fn euclidean_distance(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() {
        return f32::INFINITY;
    }

    a.iter()
        .zip(b.iter())
        .map(|(x, y)| (x - y).powi(2))
        .sum::<f32>()
        .sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::*;

    #[tokio::test]
    async fn test_local_embedding_provider() {
        let provider = LocalEmbeddingProvider::new(384, "test-model".to_string());

        let result = provider.embed_text("Hello world").await;
        assert!(result.is_ok());

        let response = result.unwrap();
        assert_eq!(response.dimensions, 384);
        assert_eq!(response.embedding.len(), 384);
        assert_eq!(response.model, "test-model");
        assert!(response.usage.is_none());
    }

    #[tokio::test]
    async fn test_local_embedding_deterministic() {
        let provider = LocalEmbeddingProvider::new(128, "test".to_string());

        let result1 = provider.embed_text("same text").await.unwrap();
        let result2 = provider.embed_text("same text").await.unwrap();

        assert_eq!(result1.embedding, result2.embedding);
    }

    #[tokio::test]
    async fn test_local_embedding_different_texts() {
        let provider = LocalEmbeddingProvider::new(128, "test".to_string());

        let result1 = provider.embed_text("first text").await.unwrap();
        let result2 = provider.embed_text("second text").await.unwrap();

        assert_ne!(result1.embedding, result2.embedding);
    }

    #[tokio::test]
    async fn test_mock_embedding_provider() {
        let provider = MockEmbeddingProvider::new(256);

        let result = provider.embed_text("test").await;
        assert!(result.is_ok());

        let response = result.unwrap();
        assert_eq!(response.dimensions, 256);
        assert_eq!(response.embedding.len(), 256);
        assert!(response.usage.is_some());
    }

    #[tokio::test]
    async fn test_mock_embedding_batch() {
        let provider = MockEmbeddingProvider::new(128);
        let texts = vec!["first".to_string(), "second".to_string()];

        let result = provider.embed_batch(texts).await;
        assert!(result.is_ok());

        let responses = result.unwrap();
        assert_eq!(responses.len(), 2);
        assert_ne!(responses[0].embedding, responses[1].embedding);
    }

    #[tokio::test]
    async fn test_mock_embedding_failure() {
        let provider = MockEmbeddingProvider::new(128).with_failure(true);

        let result = provider.embed_text("test").await;
        assert!(result.is_err());

        match result.unwrap_err() {
            ProviderError::Processing(msg) => assert_eq!(msg, "Mock failure"),
            _ => panic!("Expected Processing error"),
        }
    }

    #[test]
    fn test_cosine_similarity() {
        let a = vec![1.0, 0.0, 0.0];
        let b = vec![1.0, 0.0, 0.0];
        assert!((cosine_similarity(&a, &b) - 1.0).abs() < 1e-6);

        let a = vec![1.0, 0.0, 0.0];
        let b = vec![0.0, 1.0, 0.0];
        assert!((cosine_similarity(&a, &b) - 0.0).abs() < 1e-6);

        let a = vec![1.0, 1.0];
        let b = vec![1.0, 1.0];
        assert!((cosine_similarity(&a, &b) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn test_euclidean_distance() {
        let a = vec![0.0, 0.0];
        let b = vec![3.0, 4.0];
        assert!((euclidean_distance(&a, &b) - 5.0).abs() < 1e-6);

        let a = vec![1.0, 1.0];
        let b = vec![1.0, 1.0];
        assert!((euclidean_distance(&a, &b) - 0.0).abs() < 1e-6);
    }

    #[test]
    fn test_provider_dimensions() {
        let openai = OpenAIEmbeddingProvider::new("test".to_string(), "text-embedding-ada-002".to_string());
        assert_eq!(openai.embedding_dimensions(), 1536);

        let local = LocalEmbeddingProvider::new(512, "test".to_string());
        assert_eq!(local.embedding_dimensions(), 512);

        let mock = MockEmbeddingProvider::new(128);
        assert_eq!(mock.embedding_dimensions(), 128);
    }

    #[test]
    fn test_provider_names() {
        let openai = OpenAIEmbeddingProvider::new("test".to_string(), "test".to_string());
        assert_eq!(openai.provider_name(), "openai");

        let local = LocalEmbeddingProvider::new(128, "test".to_string());
        assert_eq!(local.provider_name(), "local");

        let mock = MockEmbeddingProvider::new(128);
        assert_eq!(mock.provider_name(), "mock");
    }
}