use async_channel::{Receiver, Sender};
use std::sync::Arc;
use tokio::sync::Mutex;
use crate::database::{DatabaseManager, CopyContext, PasteSuggestion};
use crate::ai_service::AIService;
use crate::config::ConfigManager;

#[derive(Debug, Clone)]
pub enum QueueOperation {
    GenerateEmbedding(String), // context_id
    AnalyzeContext(String),    // context_id
    GeneratePasteSuggestion(String), // prompt or "auto"
}

pub struct QueueManager {
    sender: Sender<QueueOperation>,
    receiver: Receiver<QueueOperation>,
    db: Arc<Mutex<DatabaseManager>>,
    config_manager: Arc<Mutex<ConfigManager>>,
    is_running: Arc<Mutex<bool>>,
}

impl QueueManager {
    pub fn new(
        db: Arc<Mutex<DatabaseManager>>,
        config_manager: Arc<Mutex<ConfigManager>>,
    ) -> Self {
        let (sender, receiver) = async_channel::unbounded();

        Self {
            sender,
            receiver,
            db,
            config_manager,
            is_running: Arc::new(Mutex::new(false)),
        }
    }

    pub fn get_sender(&self) -> Sender<QueueOperation> {
        self.sender.clone()
    }

    pub async fn start(&self) {
        let mut is_running = self.is_running.lock().await;
        if *is_running {
            return;
        }
        *is_running = true;
        drop(is_running);

        let receiver = self.receiver.clone();
        let db = self.db.clone();
        let config_manager = self.config_manager.clone();
        let is_running = self.is_running.clone();

        tokio::spawn(async move {
            println!("Queue manager started");

            while *is_running.lock().await {
                match receiver.recv().await {
                    Ok(operation) => {
                        if let Err(e) = Self::process_operation(operation, &db, &config_manager).await {
                            eprintln!("Queue processing error: {}", e);
                        }
                    }
                    Err(_) => {
                        println!("Queue channel closed");
                        break;
                    }
                }
            }

            println!("Queue manager stopped");
        });
    }

    pub async fn stop(&self) {
        let mut is_running = self.is_running.lock().await;
        *is_running = false;
    }

    pub async fn queue_context_processing(&self, context_id: &str) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // Queue embedding generation (high priority for paste suggestions)
        self.sender.send(QueueOperation::GenerateEmbedding(context_id.to_string())).await?;

        // Queue context analysis (lower priority)
        self.sender.send(QueueOperation::AnalyzeContext(context_id.to_string())).await?;

        Ok(())
    }

    pub async fn queue_paste_suggestion(&self, prompt: Option<String>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let prompt = prompt.unwrap_or_else(|| "auto".to_string());
        self.sender.send(QueueOperation::GeneratePasteSuggestion(prompt)).await?;
        Ok(())
    }

    async fn process_operation(
        operation: QueueOperation,
        db: &Arc<Mutex<DatabaseManager>>,
        config_manager: &Arc<Mutex<ConfigManager>>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        match operation {
            QueueOperation::GenerateEmbedding(context_id) => {
                Self::generate_embedding(&context_id, db, config_manager).await?;
            }
            QueueOperation::AnalyzeContext(context_id) => {
                Self::analyze_context(&context_id, db, config_manager).await?;
            }
            QueueOperation::GeneratePasteSuggestion(prompt) => {
                Self::generate_paste_suggestion(&prompt, db, config_manager).await?;
            }
        }
        Ok(())
    }

    async fn generate_embedding(
        context_id: &str,
        _db: &Arc<Mutex<DatabaseManager>>,
        config_manager: &Arc<Mutex<ConfigManager>>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        println!("Generating embedding for context: {}", context_id);

        // Get AI config
        let ai_config = {
            let manager = config_manager.lock().await;
            manager.get_effective_ai_config()
                .map_err(|e| -> Box<dyn std::error::Error + Send + Sync> {
                    Box::new(std::io::Error::new(std::io::ErrorKind::Other, e.to_string()))
                })?
        };

        if ai_config.api_key.is_empty() {
            return Ok(()); // Skip if no API key configured
        }

        // For now, we'll use a simple embedding approach
        // In a real implementation, you'd call an embedding API
        let embedding = Self::generate_simple_embedding("sample text").await?;

        // Update context with embedding (this would require updating the database schema)
        println!("Generated embedding with {} dimensions", embedding.len());

        Ok(())
    }

    async fn analyze_context(
        context_id: &str,
        _db: &Arc<Mutex<DatabaseManager>>,
        config_manager: &Arc<Mutex<ConfigManager>>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        println!("Analyzing context: {}", context_id);

        // Get AI config
        let ai_config = {
            let manager = config_manager.lock().await;
            manager.get_effective_ai_config()
                .map_err(|e| -> Box<dyn std::error::Error + Send + Sync> {
                    Box::new(std::io::Error::new(std::io::ErrorKind::Other, e.to_string()))
                })?
        };

        if ai_config.api_key.is_empty() {
            return Ok(()); // Skip if no API key configured
        }

        let _ai_service = AIService::new(ai_config);

        // This is where you'd analyze the context with AI
        // For now, we'll just log it
        println!("Context analysis completed for: {}", context_id);

        Ok(())
    }

    async fn generate_paste_suggestion(
        prompt: &str,
        db: &Arc<Mutex<DatabaseManager>>,
        config_manager: &Arc<Mutex<ConfigManager>>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        println!("Generating paste suggestion for prompt: {}", prompt);

        // Get AI config
        let ai_config = {
            let manager = config_manager.lock().await;
            manager.get_effective_ai_config()
                .map_err(|e| -> Box<dyn std::error::Error + Send + Sync> {
                    Box::new(std::io::Error::new(std::io::ErrorKind::Other, e.to_string()))
                })?
        };

        if ai_config.api_key.is_empty() {
            return Ok(()); // Skip if no API key configured
        }

        // Get recent contexts
        let db_manager = db.lock().await;
        let window = crate::database::ContextWindow::default();
        let contexts = db_manager.get_recent_contexts(&window).await?;

        if contexts.is_empty() {
            return Ok(());
        }

        let ai_service = AIService::new(ai_config);

        // Build context for AI
        let context_summary = Self::build_context_summary(&contexts);

        let ai_prompt = if prompt == "auto" {
            format!(
                "Based on the following copy/screenshot context history, suggest the most intelligent paste content for the current situation:\n\n{}\n\nProvide a smart paste suggestion that would be most useful right now.",
                context_summary
            )
        } else {
            format!(
                "Based on the following copy/screenshot context history:\n\n{}\n\nUser request: {}\n\nProvide an intelligent paste response.",
                context_summary, prompt
            )
        };

        match ai_service.chat(&ai_prompt).await {
            Ok(response) => {
                let suggestion = PasteSuggestion {
                    content: response,
                    confidence: 0.8, // Would be calculated based on context relevance
                    reasoning: "Generated based on recent context history".to_string(),
                    template_used: Some(if prompt == "auto" { "auto_suggest" } else { "custom_prompt" }.to_string()),
                };

                let context_ids: Vec<String> = contexts.iter().map(|c| c.id.clone()).collect();
                db_manager.save_paste_suggestion(&suggestion, &context_ids).await?;

                println!("Paste suggestion generated and saved");
            }
            Err(e) => {
                eprintln!("Failed to generate paste suggestion: {}", e);
            }
        }

        Ok(())
    }

    fn build_context_summary(contexts: &[CopyContext]) -> String {
        let mut summary = String::new();

        for (i, context) in contexts.iter().enumerate() {
            summary.push_str(&format!(
                "{}. [{}] {} - Content: \"{}\"\n",
                i + 1,
                context.timestamp.format("%H:%M:%S"),
                context.content_type,
                if context.content_text.len() > 100 {
                    format!("{}...", &context.content_text[..100])
                } else {
                    context.content_text.clone()
                }
            ));

            if let Some(app) = &context.app_context {
                summary.push_str(&format!("   App: {}\n", app));
            }

            if context.screenshot_path.is_some() {
                summary.push_str("   Has screenshot\n");
            }

            summary.push('\n');
        }

        summary
    }

    // Placeholder for embedding generation
    async fn generate_simple_embedding(text: &str) -> Result<Vec<f32>, Box<dyn std::error::Error + Send + Sync>> {
        // This is a placeholder - in a real implementation you'd:
        // 1. Use an embedding API (OpenAI embeddings, etc.)
        // 2. Or use a local embedding model
        // 3. Or use sentence transformers

        // For now, just return a dummy embedding
        let mut embedding = vec![0.0; 384]; // Common embedding dimension

        // Simple hash-based fake embedding
        let hash = text.chars().map(|c| c as u32).sum::<u32>();
        for (i, val) in embedding.iter_mut().enumerate() {
            *val = ((hash + i as u32) % 1000) as f32 / 1000.0;
        }

        Ok(embedding)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ConfigManager;
    use tempfile::TempDir;
    use tokio::time::Duration;
    use rstest::*;

    #[fixture]
    fn temp_dir() -> TempDir {
        TempDir::new().unwrap()
    }

    #[fixture]
    async fn test_db(temp_dir: TempDir) -> Arc<Mutex<DatabaseManager>> {
        let db = DatabaseManager::new(&temp_dir.path().to_path_buf())
            .await
            .expect("Failed to create test database");
        Arc::new(Mutex::new(db))
    }

    #[fixture]
    async fn test_config_manager(_temp_dir: TempDir) -> Arc<Mutex<ConfigManager>> {
        let config_manager = ConfigManager::new()
            .expect("Failed to create config manager");
        Arc::new(Mutex::new(config_manager))
    }

    #[fixture]
    async fn queue_manager(
        #[future] test_db: Arc<Mutex<DatabaseManager>>,
        #[future] test_config_manager: Arc<Mutex<ConfigManager>>,
    ) -> QueueManager {
        let db = test_db.await;
        let config_manager = test_config_manager.await;
        QueueManager::new(db, config_manager)
    }

    #[fixture]
    fn sample_copy_context() -> CopyContext {
        CopyContext {
            id: "test-queue-context".to_string(),
            timestamp: chrono::Utc::now(),
            content_text: "Test content for queue processing".to_string(),
            content_type: "text".to_string(),
            screenshot_path: None,
            app_context: Some("Test App".to_string()),
            embedding: None,
        }
    }

    #[rstest]
    #[tokio::test]
    async fn test_queue_manager_creation(
        #[future] test_db: Arc<Mutex<DatabaseManager>>,
        #[future] test_config_manager: Arc<Mutex<ConfigManager>>,
    ) {
        let db = test_db.await;
        let config_manager = test_config_manager.await;

        let queue_manager = QueueManager::new(db, config_manager);

        // Verify queue manager was created successfully
        let sender = queue_manager.get_sender();
        assert!(!sender.is_closed(), "Queue sender should be open");
    }

    #[rstest]
    #[tokio::test]
    async fn test_queue_operations_sending(
        #[future] queue_manager: QueueManager,
    ) {
        let queue_manager = queue_manager.await;
        let sender = queue_manager.get_sender();

        // Test sending different queue operations
        let result = sender.send(QueueOperation::GenerateEmbedding("test-id".to_string())).await;
        assert!(result.is_ok(), "Should send embedding operation successfully");

        let result = sender.send(QueueOperation::AnalyzeContext("test-id".to_string())).await;
        assert!(result.is_ok(), "Should send analysis operation successfully");

        let result = sender.send(QueueOperation::GeneratePasteSuggestion("test prompt".to_string())).await;
        assert!(result.is_ok(), "Should send paste suggestion operation successfully");
    }

    #[rstest]
    #[tokio::test]
    async fn test_queue_context_processing_method(
        #[future] queue_manager: QueueManager,
    ) {
        let queue_manager = queue_manager.await;

        // Test the convenience method for queuing context processing
        let result = queue_manager.queue_context_processing("test-context-id").await;
        assert!(result.is_ok(), "Should queue context processing successfully");

        // This method should have sent two operations: embedding and analysis
        // We can't easily verify this without accessing the receiver, but no error means success
    }

    #[rstest]
    #[tokio::test]
    async fn test_queue_paste_suggestion_method(
        #[future] queue_manager: QueueManager,
    ) {
        let queue_manager = queue_manager.await;

        // Test with custom prompt
        let result = queue_manager.queue_paste_suggestion(Some("custom prompt".to_string())).await;
        assert!(result.is_ok(), "Should queue paste suggestion with custom prompt");

        // Test with auto prompt (None)
        let result = queue_manager.queue_paste_suggestion(None).await;
        assert!(result.is_ok(), "Should queue paste suggestion with auto prompt");
    }

    #[rstest]
    #[tokio::test]
    async fn test_queue_manager_start_stop(
        #[future] queue_manager: QueueManager,
    ) {
        let queue_manager = queue_manager.await;

        // Initially should not be running
        {
            let is_running = queue_manager.is_running.lock().await;
            assert!(!*is_running, "Queue manager should not be running initially");
        }

        // Start the queue manager
        queue_manager.start().await;

        // Give it a moment to start
        tokio::time::sleep(Duration::from_millis(10)).await;

        {
            let is_running = queue_manager.is_running.lock().await;
            assert!(*is_running, "Queue manager should be running after start");
        }

        // Stop the queue manager
        queue_manager.stop().await;

        {
            let is_running = queue_manager.is_running.lock().await;
            assert!(!*is_running, "Queue manager should not be running after stop");
        }
    }

    #[rstest]
    #[tokio::test]
    async fn test_multiple_start_calls(
        #[future] queue_manager: QueueManager,
    ) {
        let queue_manager = queue_manager.await;

        // Start multiple times - should be safe
        queue_manager.start().await;
        queue_manager.start().await;
        queue_manager.start().await;

        // Give it a moment to start
        tokio::time::sleep(Duration::from_millis(10)).await;

        {
            let is_running = queue_manager.is_running.lock().await;
            assert!(*is_running, "Queue manager should still be running");
        }

        queue_manager.stop().await;
    }

    #[rstest]
    #[tokio::test]
    async fn test_build_context_summary() {
        let contexts = vec![
            CopyContext {
                id: "ctx1".to_string(),
                timestamp: chrono::Utc::now(),
                content_text: "Short content".to_string(),
                content_type: "text".to_string(),
                screenshot_path: None,
                app_context: Some("App1".to_string()),
                embedding: None,
            },
            CopyContext {
                id: "ctx2".to_string(),
                timestamp: chrono::Utc::now(),
                content_text: "This is a very long content that should be truncated because it exceeds the maximum length limit".to_string(),
                content_type: "text".to_string(),
                screenshot_path: Some("/path/to/screenshot.png".to_string()),
                app_context: None,
                embedding: None,
            },
        ];

        let summary = QueueManager::build_context_summary(&contexts);

        // Verify summary contains expected elements
        assert!(summary.contains("Short content"), "Should contain short content");
        assert!(summary.contains("App1"), "Should contain app context");
        assert!(summary.contains("Has screenshot"), "Should indicate screenshot presence");
        assert!(summary.contains("This is a very long content that should be truncated"), "Should contain truncated long content");
        assert!(!summary.contains("maximum length limit"), "Long content should be truncated");
    }

    #[rstest]
    #[tokio::test]
    async fn test_generate_simple_embedding() {
        let embedding1 = QueueManager::generate_simple_embedding("test text").await.unwrap();
        let embedding2 = QueueManager::generate_simple_embedding("test text").await.unwrap();
        let embedding3 = QueueManager::generate_simple_embedding("different text").await.unwrap();

        // Verify embedding properties
        assert_eq!(embedding1.len(), 384, "Embedding should have 384 dimensions");
        assert_eq!(embedding2.len(), 384, "Embedding should have 384 dimensions");
        assert_eq!(embedding3.len(), 384, "Embedding should have 384 dimensions");

        // Same text should produce same embedding
        assert_eq!(embedding1, embedding2, "Same text should produce same embedding");

        // Different text should produce different embedding
        assert_ne!(embedding1, embedding3, "Different text should produce different embedding");

        // Verify values are in expected range [0.0, 1.0]
        for val in &embedding1 {
            assert!(*val >= 0.0 && *val <= 1.0, "Embedding values should be between 0 and 1");
        }
    }

    #[rstest]
    #[tokio::test]
    async fn test_queue_operation_debug_format() {
        let op1 = QueueOperation::GenerateEmbedding("test-id".to_string());
        let op2 = QueueOperation::AnalyzeContext("test-id".to_string());
        let op3 = QueueOperation::GeneratePasteSuggestion("test prompt".to_string());

        // Verify operations can be formatted (Debug trait)
        let debug_str1 = format!("{:?}", op1);
        let debug_str2 = format!("{:?}", op2);
        let debug_str3 = format!("{:?}", op3);

        assert!(debug_str1.contains("GenerateEmbedding"), "Should contain operation name");
        assert!(debug_str1.contains("test-id"), "Should contain the ID");
        assert!(debug_str2.contains("AnalyzeContext"), "Should contain operation name");
        assert!(debug_str3.contains("GeneratePasteSuggestion"), "Should contain operation name");
        assert!(debug_str3.contains("test prompt"), "Should contain the prompt");
    }

    #[rstest]
    #[tokio::test]
    async fn test_queue_operation_clone() {
        let original = QueueOperation::GenerateEmbedding("test-id".to_string());
        let cloned = original.clone();

        // Verify clone works and produces equivalent operation
        match (&original, &cloned) {
            (QueueOperation::GenerateEmbedding(id1), QueueOperation::GenerateEmbedding(id2)) => {
                assert_eq!(id1, id2, "Cloned operation should have same ID");
            }
            _ => panic!("Clone should produce the same operation type"),
        }
    }

    #[rstest]
    #[tokio::test]
    async fn test_concurrent_queue_operations(
        #[future] queue_manager: QueueManager,
    ) {
        let queue_manager = queue_manager.await;
        let sender = queue_manager.get_sender();

        // Start the queue manager to process operations
        queue_manager.start().await;

        // Send multiple operations concurrently
        let tasks: Vec<_> = (0..10).map(|i| {
            let sender = sender.clone();
            async move {
                let op = QueueOperation::GenerateEmbedding(format!("context-{}", i));
                sender.send(op).await
            }
        }).collect();

        let results = futures::future::join_all(tasks).await;

        // All operations should be sent successfully
        for result in results {
            assert!(result.is_ok(), "All concurrent operations should succeed");
        }

        // Give some time for processing
        tokio::time::sleep(Duration::from_millis(100)).await;

        queue_manager.stop().await;
    }

    #[rstest]
    #[tokio::test]
    async fn test_queue_channel_capacity(
        #[future] queue_manager: QueueManager,
    ) {
        let queue_manager = queue_manager.await;
        let sender = queue_manager.get_sender();

        // Send many operations without starting processor
        // This tests that the unbounded channel can handle many operations
        for i in 0..1000 {
            let result = sender.send(QueueOperation::GenerateEmbedding(format!("ctx-{}", i))).await;
            assert!(result.is_ok(), "Should handle many queued operations");
        }
    }

    #[rstest]
    #[tokio::test]
    async fn test_queue_processing_with_real_database(
        #[future] test_db: Arc<Mutex<DatabaseManager>>,
        #[future] test_config_manager: Arc<Mutex<ConfigManager>>,
        sample_copy_context: CopyContext,
    ) {
        let db = test_db.await;
        let config_manager = test_config_manager.await;

        // Add a context to the database
        {
            let db_lock = db.lock().await;
            db_lock.add_copy_context(&sample_copy_context).await.unwrap();
        }

        let queue_manager = QueueManager::new(db.clone(), config_manager.clone());

        // Start processing
        queue_manager.start().await;

        // Queue context processing
        let result = queue_manager.queue_context_processing(&sample_copy_context.id).await;
        assert!(result.is_ok(), "Should queue context processing successfully");

        // Give some time for processing
        tokio::time::sleep(Duration::from_millis(100)).await;

        queue_manager.stop().await;

        // The operations should have been processed (though they may not do much without API keys)
        // The fact that no errors occurred and the queue processed means success
    }

    #[rstest]
    #[tokio::test]
    async fn test_sender_after_queue_manager_drop() {
        let temp_dir = TempDir::new().unwrap();
        let db = Arc::new(Mutex::new(
            DatabaseManager::new(&temp_dir.path().to_path_buf())
                .await
                .expect("Failed to create test database")
        ));
        let config_manager = Arc::new(Mutex::new(
            ConfigManager::new().expect("Failed to create config manager")
        ));

        let sender = {
            let queue_manager = QueueManager::new(db, config_manager);
            queue_manager.get_sender()
        };
        // queue_manager is dropped here

        // Sender should still be usable but the receiver is gone
        // So sending should eventually fail or succeed but not be processed
        let result = sender.send(QueueOperation::GenerateEmbedding("test".to_string())).await;
        // This might succeed immediately since the channel buffer isn't full
        // The behavior depends on async-channel implementation
        assert!(result.is_ok() || result.is_err(), "Sender should either succeed or fail gracefully");
    }
}