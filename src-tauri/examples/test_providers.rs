// Simple test to check if our providers compile
use heymate_lib::providers::*;

#[tokio::main]
async fn main() {
    let registry = DefaultProviderRegistry::with_defaults();

    println!("Registry created successfully!");

    // Test that we can list providers
    let providers = registry.list_providers();
    println!("Available providers: {:?}", providers);

    // Test text processor
    if let Some(text_processor) = registry.get_default_text_processor() {
        println!("Default text processor: {}", text_processor.provider_name());

        let result = text_processor.analyze_text("Hello world!").await;
        match result {
            Ok(analysis) => println!("Text analysis successful: {:?}", analysis),
            Err(e) => println!("Text analysis failed: {}", e),
        }
    }

    // Test embedding provider
    if let Some(embedding_provider) = registry.get_default_embedding_provider() {
        println!("Default embedding provider: {}", embedding_provider.provider_name());

        let result = embedding_provider.embed_text("Test text").await;
        match result {
            Ok(embedding) => println!("Embedding successful: {} dimensions", embedding.dimensions),
            Err(e) => println!("Embedding failed: {}", e),
        }
    }

    println!("All provider tests completed!");
}
