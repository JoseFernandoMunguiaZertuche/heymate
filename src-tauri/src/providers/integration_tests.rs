#[cfg(test)]
mod integration_tests {
    use super::*;
    use tempfile::TempDir;
    use rstest::*;
    use std::collections::HashMap;

    #[fixture]
    fn temp_dir() -> TempDir {
        TempDir::new().unwrap()
    }

    #[fixture]
    fn registry() -> DefaultProviderRegistry {
        DefaultProviderRegistry::with_defaults()
    }

    #[tokio::test]
    async fn test_full_workflow_with_providers() {
        let temp_dir = TempDir::new().unwrap();
        let mut registry = DefaultProviderRegistry::new();

        // Register providers
        registry.register_ai_provider(
            "mock".to_string(),
            Box::new(LocalAIProvider::new(heymate_core::local_model()))
        );

        registry.register_screenshot_provider(
            "mock".to_string(),
            Box::new(MockScreenshotProvider::new(temp_dir.path().to_path_buf()))
        );

        registry.register_text_processor(
            "basic".to_string(),
            Box::new(BasicTextProcessor::new())
        );

        registry.register_embedding_provider(
            "local".to_string(),
            Box::new(LocalEmbeddingProvider::new(128, "test".to_string()))
        );

        registry.register_queue_provider(
            "memory".to_string(),
            Box::new(MemoryQueueProvider::new())
        );

        // Test workflow: Screenshot -> Text Analysis -> AI Processing -> Queue

        // 1. Take screenshot
        let screenshot_provider = registry.get_screenshot_provider("mock").unwrap();
        let screenshot = screenshot_provider.capture_screen(None).await.unwrap();
        assert!(screenshot.path.exists());

        // 2. Analyze text content
        let text_processor = registry.get_text_processor("basic").unwrap();
        let test_text = "function hello() { return 'world'; }";
        let analysis = text_processor.analyze_text(test_text).await.unwrap();
        assert_eq!(analysis.content_type, "code");

        // 3. Generate embeddings
        let embedding_provider = registry.get_embedding_provider("local").unwrap();
        let embedding = embedding_provider.embed_text(test_text).await.unwrap();
        assert_eq!(embedding.dimensions, 128);

        // 4. Process with AI
        let ai_provider = registry.get_ai_provider("mock").unwrap();
        let messages = vec![AIMessage {
            role: "user".to_string(),
            content: test_text.to_string(),
            metadata: None,
        }];
        let ai_response = ai_provider.chat(messages).await.unwrap();
        assert!(!ai_response.content.is_empty());

        // 5. Queue processing
        let queue_provider = registry.get_queue_provider("memory").unwrap();
        let queue_item = QueueItem {
            id: "".to_string(),
            payload: ai_response.content.into_bytes(),
            priority: 1,
            retry_count: 0,
            max_retries: 3,
            created_at: chrono::Utc::now(),
            scheduled_at: None,
            metadata: HashMap::new(),
        };

        let item_id = queue_provider.enqueue(queue_item).await.unwrap();
        let dequeued = queue_provider.dequeue().await.unwrap().unwrap();
        assert_eq!(dequeued.id, item_id);

        queue_provider.complete(&item_id, Some(b"processed".to_vec())).await.unwrap();

        let stats = queue_provider.get_stats().await.unwrap();
        assert_eq!(stats.completed_count, 1);
    }

    #[tokio::test]
    async fn test_provider_error_handling() {
        let temp_dir = TempDir::new().unwrap();
        let mut registry = DefaultProviderRegistry::new();

        // Register failing providers
        registry.register_screenshot_provider(
            "failing".to_string(),
            Box::new(MockScreenshotProvider::new(temp_dir.path().to_path_buf()).with_failure(true))
        );

        registry.register_text_processor(
            "failing".to_string(),
            Box::new(MockTextProcessor::new().with_failure(true))
        );

        registry.register_embedding_provider(
            "failing".to_string(),
            Box::new(MockEmbeddingProvider::new(128).with_failure(true))
        );

        registry.register_queue_provider(
            "failing".to_string(),
            Box::new(MockQueueProvider::new().with_failure(true))
        );

        // Test error handling
        let screenshot_provider = registry.get_screenshot_provider("failing").unwrap();
        let result = screenshot_provider.capture_screen(None).await;
        assert!(result.is_err());

        let text_processor = registry.get_text_processor("failing").unwrap();
        let result = text_processor.analyze_text("test").await;
        assert!(result.is_err());

        let embedding_provider = registry.get_embedding_provider("failing").unwrap();
        let result = embedding_provider.embed_text("test").await;
        assert!(result.is_err());

        let queue_provider = registry.get_queue_provider("failing").unwrap();
        let queue_item = QueueItem {
            id: "".to_string(),
            payload: b"test".to_vec(),
            priority: 1,
            retry_count: 0,
            max_retries: 3,
            created_at: chrono::Utc::now(),
            scheduled_at: None,
            metadata: HashMap::new(),
        };
        let result = queue_provider.enqueue(queue_item).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_batch_processing() {
        let mut registry = DefaultProviderRegistry::new();

        registry.register_embedding_provider(
            "local".to_string(),
            Box::new(LocalEmbeddingProvider::new(64, "batch_test".to_string()))
        );

        registry.register_text_processor(
            "basic".to_string(),
            Box::new(BasicTextProcessor::new())
        );

        let texts = vec![
            "First text to process".to_string(),
            "Second text with different content".to_string(),
            "Third text for batch processing".to_string(),
        ];

        // Test batch embedding
        let embedding_provider = registry.get_embedding_provider("local").unwrap();
        let embeddings = embedding_provider.embed_batch(texts.clone()).await.unwrap();
        assert_eq!(embeddings.len(), 3);

        // Verify embeddings are different
        assert_ne!(embeddings[0].embedding, embeddings[1].embedding);
        assert_ne!(embeddings[1].embedding, embeddings[2].embedding);

        // Test batch text processing
        let text_processor = registry.get_text_processor("basic").unwrap();
        for text in &texts {
            let analysis = text_processor.analyze_text(text).await.unwrap();
            assert!(analysis.word_count > 0);
        }
    }

    #[tokio::test]
    async fn test_provider_capabilities() {
        let mut registry = DefaultProviderRegistry::new();

        // Test AI provider capabilities
        registry.register_ai_provider(
            "openai".to_string(),
            Box::new(OpenAIProvider::new("test".to_string(), "gpt-4-vision-preview".to_string()))
        );

        let ai_provider = registry.get_ai_provider("openai").unwrap();
        assert!(ai_provider.supports_vision());
        assert!(ai_provider.max_tokens() > 0);

        // Test embedding provider capabilities
        registry.register_embedding_provider(
            "openai".to_string(),
            Box::new(OpenAIEmbeddingProvider::new("test".to_string(), "text-embedding-ada-002".to_string()))
        );

        let embedding_provider = registry.get_embedding_provider("openai").unwrap();
        assert_eq!(embedding_provider.embedding_dimensions(), 1536);
        assert!(embedding_provider.max_input_length() > 0);

        // Test screenshot provider capabilities
        let temp_dir = TempDir::new().unwrap();
        registry.register_screenshot_provider(
            "xcap".to_string(),
            Box::new(XCapScreenshotProvider::new(temp_dir.path().to_path_buf()))
        );

        let screenshot_provider = registry.get_screenshot_provider("xcap").unwrap();
        let formats = screenshot_provider.supported_formats();
        assert!(formats.contains(&"png".to_string()));
        assert!(formats.contains(&"jpg".to_string()));
    }

    #[tokio::test]
    async fn test_provider_registry_defaults() {
        let registry = DefaultProviderRegistry::with_defaults();

        // Test that default providers are available
        assert!(registry.get_default_ai_provider().is_some());
        assert!(registry.get_default_screenshot_provider().is_some());
        assert!(registry.get_default_text_processor().is_some());
        assert!(registry.get_default_embedding_provider().is_some());
        assert!(registry.get_default_queue_provider().is_some());

        // Test provider listing
        let providers = registry.list_providers();
        assert!(!providers["ai"].is_empty());
        assert!(!providers["screenshot"].is_empty());
        assert!(!providers["text"].is_empty());
        assert!(!providers["embedding"].is_empty());
        assert!(!providers["queue"].is_empty());
    }

    #[test]
    fn test_embedding_similarity_functions() {
        let vec1 = vec![1.0, 0.0, 0.0];
        let vec2 = vec![1.0, 0.0, 0.0];
        let vec3 = vec![0.0, 1.0, 0.0];

        // Test cosine similarity
        let similarity_identical = cosine_similarity(&vec1, &vec2);
        let similarity_orthogonal = cosine_similarity(&vec1, &vec3);

        assert!((similarity_identical - 1.0).abs() < 1e-6);
        assert!((similarity_orthogonal - 0.0).abs() < 1e-6);

        // Test euclidean distance
        let distance_identical = euclidean_distance(&vec1, &vec2);
        let distance_orthogonal = euclidean_distance(&vec1, &vec3);

        assert!((distance_identical - 0.0).abs() < 1e-6);
        assert!((distance_orthogonal - 2.0_f32.sqrt()).abs() < 1e-6);
    }

    #[tokio::test]
    async fn test_queue_priority_and_retry() {
        let mut registry = DefaultProviderRegistry::new();
        registry.register_queue_provider(
            "memory".to_string(),
            Box::new(MemoryQueueProvider::new())
        );

        let queue_provider = registry.get_queue_provider("memory").unwrap();

        // Enqueue items with different priorities
        let low_priority = QueueItem {
            id: "low".to_string(),
            payload: b"low priority".to_vec(),
            priority: 1,
            retry_count: 0,
            max_retries: 2,
            created_at: chrono::Utc::now(),
            scheduled_at: None,
            metadata: HashMap::new(),
        };

        let high_priority = QueueItem {
            id: "high".to_string(),
            payload: b"high priority".to_vec(),
            priority: 10,
            retry_count: 0,
            max_retries: 2,
            created_at: chrono::Utc::now(),
            scheduled_at: None,
            metadata: HashMap::new(),
        };

        queue_provider.enqueue(low_priority).await.unwrap();
        queue_provider.enqueue(high_priority).await.unwrap();

        // High priority should come first
        let first = queue_provider.dequeue().await.unwrap().unwrap();
        assert_eq!(first.id, "high");

        // Test retry mechanism
        queue_provider.fail(&first.id, "test error", true).await.unwrap();

        // Should be available again for retry
        let stats = queue_provider.get_stats().await.unwrap();
        assert!(stats.pending_count > 0);
    }
}
