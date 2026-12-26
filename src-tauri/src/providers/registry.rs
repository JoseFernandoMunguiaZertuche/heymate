use super::traits::*;
use std::collections::HashMap;

pub struct DefaultProviderRegistry {
    ai_providers: HashMap<String, Box<dyn AIProvider>>,
    screenshot_providers: HashMap<String, Box<dyn ScreenshotProvider>>,
    text_processors: HashMap<String, Box<dyn TextProcessor>>,
    embedding_providers: HashMap<String, Box<dyn EmbeddingProvider>>,
    queue_providers: HashMap<String, Box<dyn QueueProvider>>,
}

impl DefaultProviderRegistry {
    pub fn new() -> Self {
        Self {
            ai_providers: HashMap::new(),
            screenshot_providers: HashMap::new(),
            text_processors: HashMap::new(),
            embedding_providers: HashMap::new(),
            queue_providers: HashMap::new(),
        }
    }

    pub fn with_defaults() -> Self {
        let mut registry = Self::new();

        // Register default providers
        use super::ai_providers::*;
        use super::screenshot_providers::*;
        use super::text_providers::*;
        use super::embedding_providers::*;
        use super::queue_providers::*;

        // AI Providers
        registry.register_ai_provider(
            "local".to_string(),
            Box::new(LocalAIProvider::new(heymate_core::local_model()))
        );

        // Screenshot Providers
        let temp_dir = std::env::temp_dir().join("crail_screenshots");
        registry.register_screenshot_provider(
            "xcap".to_string(),
            Box::new(XCapScreenshotProvider::new(temp_dir.clone()))
        );
        registry.register_screenshot_provider(
            "mock".to_string(),
            Box::new(MockScreenshotProvider::new(temp_dir))
        );

        // Text Processors
        registry.register_text_processor(
            "basic".to_string(),
            Box::new(BasicTextProcessor::new())
        );
        registry.register_text_processor(
            "advanced".to_string(),
            Box::new(AdvancedTextProcessor::new())
        );

        // Embedding Providers
        registry.register_embedding_provider(
            "local".to_string(),
            Box::new(LocalEmbeddingProvider::new(384, "local-embeddings".to_string()))
        );

        // Queue Providers
        registry.register_queue_provider(
            "memory".to_string(),
            Box::new(MemoryQueueProvider::new())
        );

        registry
    }

    pub fn register_openai_provider(&mut self, api_key: String, model: String) -> &mut Self {
        use super::ai_providers::OpenAIProvider;
        use super::embedding_providers::OpenAIEmbeddingProvider;

        self.register_ai_provider(
            "openai".to_string(),
            Box::new(OpenAIProvider::new(api_key.clone(), model.clone()))
        );

        // Register embedding provider if it's an embedding model
        if model.contains("embedding") {
            self.register_embedding_provider(
                "openai".to_string(),
                Box::new(OpenAIEmbeddingProvider::new(api_key, model))
            );
        }

        self
    }

    pub fn register_anthropic_provider(&mut self, api_key: String, model: String) -> &mut Self {
        use super::ai_providers::AnthropicProvider;

        self.register_ai_provider(
            "anthropic".to_string(),
            Box::new(AnthropicProvider::new(api_key, model))
        );

        self
    }

    pub fn get_default_ai_provider(&self) -> Option<&dyn AIProvider> {
        // Priority order: anthropic, openai, local
        self.get_ai_provider("anthropic")
            .or_else(|| self.get_ai_provider("openai"))
            .or_else(|| self.get_ai_provider("local"))
    }

    pub fn get_default_screenshot_provider(&self) -> Option<&dyn ScreenshotProvider> {
        // Priority: xcap, mock
        self.get_screenshot_provider("xcap")
            .or_else(|| self.get_screenshot_provider("mock"))
    }

    pub fn get_default_text_processor(&self) -> Option<&dyn TextProcessor> {
        // Priority: advanced, basic
        self.get_text_processor("advanced")
            .or_else(|| self.get_text_processor("basic"))
    }

    pub fn get_default_embedding_provider(&self) -> Option<&dyn EmbeddingProvider> {
        // Priority: openai, local
        self.get_embedding_provider("openai")
            .or_else(|| self.get_embedding_provider("local"))
    }

    pub fn get_default_queue_provider(&self) -> Option<&dyn QueueProvider> {
        // Priority: database, memory
        self.get_queue_provider("database")
            .or_else(|| self.get_queue_provider("memory"))
    }
}

impl ProviderRegistry for DefaultProviderRegistry {
    fn register_ai_provider(&mut self, name: String, provider: Box<dyn AIProvider>) {
        self.ai_providers.insert(name, provider);
    }

    fn register_screenshot_provider(&mut self, name: String, provider: Box<dyn ScreenshotProvider>) {
        self.screenshot_providers.insert(name, provider);
    }

    fn register_text_processor(&mut self, name: String, provider: Box<dyn TextProcessor>) {
        self.text_processors.insert(name, provider);
    }

    fn register_embedding_provider(&mut self, name: String, provider: Box<dyn EmbeddingProvider>) {
        self.embedding_providers.insert(name, provider);
    }

    fn register_queue_provider(&mut self, name: String, provider: Box<dyn QueueProvider>) {
        self.queue_providers.insert(name, provider);
    }

    fn get_ai_provider(&self, name: &str) -> Option<&dyn AIProvider> {
        self.ai_providers.get(name).map(|p| p.as_ref())
    }

    fn get_screenshot_provider(&self, name: &str) -> Option<&dyn ScreenshotProvider> {
        self.screenshot_providers.get(name).map(|p| p.as_ref())
    }

    fn get_text_processor(&self, name: &str) -> Option<&dyn TextProcessor> {
        self.text_processors.get(name).map(|p| p.as_ref())
    }

    fn get_embedding_provider(&self, name: &str) -> Option<&dyn EmbeddingProvider> {
        self.embedding_providers.get(name).map(|p| p.as_ref())
    }

    fn get_queue_provider(&self, name: &str) -> Option<&dyn QueueProvider> {
        self.queue_providers.get(name).map(|p| p.as_ref())
    }

    fn list_providers(&self) -> HashMap<String, Vec<String>> {
        let mut providers = HashMap::new();

        providers.insert(
            "ai".to_string(),
            self.ai_providers.keys().cloned().collect()
        );

        providers.insert(
            "screenshot".to_string(),
            self.screenshot_providers.keys().cloned().collect()
        );

        providers.insert(
            "text".to_string(),
            self.text_processors.keys().cloned().collect()
        );

        providers.insert(
            "embedding".to_string(),
            self.embedding_providers.keys().cloned().collect()
        );

        providers.insert(
            "queue".to_string(),
            self.queue_providers.keys().cloned().collect()
        );

        providers
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::ai_providers::*;
    use crate::providers::text_providers::*;

    #[test]
    fn test_provider_registry_creation() {
        let registry = DefaultProviderRegistry::new();
        let providers = registry.list_providers();

        assert!(providers.contains_key("ai"));
        assert!(providers.contains_key("screenshot"));
        assert!(providers.contains_key("text"));
        assert!(providers.contains_key("embedding"));
        assert!(providers.contains_key("queue"));
    }

    #[test]
    fn test_provider_registry_with_defaults() {
        let registry = DefaultProviderRegistry::with_defaults();
        let providers = registry.list_providers();

        assert!(!providers["ai"].is_empty());
        assert!(!providers["screenshot"].is_empty());
        assert!(!providers["text"].is_empty());
        assert!(!providers["embedding"].is_empty());
        assert!(!providers["queue"].is_empty());
    }

    #[test]
    fn test_register_and_get_providers() {
        let mut registry = DefaultProviderRegistry::new();

        // Register providers
        registry.register_ai_provider(
            "test".to_string(),
            Box::new(LocalAIProvider::new("test".to_string()))
        );

        registry.register_text_processor(
            "test".to_string(),
            Box::new(BasicTextProcessor::new())
        );

        // Get providers
        assert!(registry.get_ai_provider("test").is_some());
        assert!(registry.get_text_processor("test").is_some());
        assert!(registry.get_ai_provider("nonexistent").is_none());
    }

    #[test]
    fn test_default_provider_selection() {
        let mut registry = DefaultProviderRegistry::with_defaults();

        // Register anthropic provider (should become default)
        registry.register_anthropic_provider("test-key".to_string(), "claude-3".to_string());

        let default_ai = registry.get_default_ai_provider();
        assert!(default_ai.is_some());
        assert_eq!(default_ai.unwrap().provider_name(), "anthropic");

        let default_text = registry.get_default_text_processor();
        assert!(default_text.is_some());
        assert_eq!(default_text.unwrap().provider_name(), "advanced");
    }

    #[test]
    fn test_openai_provider_registration() {
        let mut registry = DefaultProviderRegistry::new();

        registry.register_openai_provider("test-key".to_string(), "gpt-4".to_string());

        assert!(registry.get_ai_provider("openai").is_some());
        assert_eq!(registry.get_ai_provider("openai").unwrap().provider_name(), "openai");
    }

    #[test]
    fn test_provider_list() {
        let mut registry = DefaultProviderRegistry::new();

        registry.register_ai_provider(
            "test1".to_string(),
            Box::new(LocalAIProvider::new("test".to_string()))
        );

        registry.register_ai_provider(
            "test2".to_string(),
            Box::new(LocalAIProvider::new("test".to_string()))
        );

        let providers = registry.list_providers();
        let ai_providers = &providers["ai"];

        assert_eq!(ai_providers.len(), 2);
        assert!(ai_providers.contains(&"test1".to_string()));
        assert!(ai_providers.contains(&"test2".to_string()));
    }
}
