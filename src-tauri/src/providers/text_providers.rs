use super::traits::{TextProcessor, TextAnalysis, ProviderError, ProviderResult};
use async_trait::async_trait;
use std::collections::HashMap;
use regex::Regex;

#[derive(Debug, Clone)]
pub struct BasicTextProcessor;

#[derive(Debug, Clone)]
pub struct AdvancedTextProcessor {
    enable_language_detection: bool,
    enable_entity_extraction: bool,
}

#[derive(Debug, Clone)]
pub struct MockTextProcessor {
    should_fail: bool,
    mock_content_type: String,
}

impl BasicTextProcessor {
    pub fn new() -> Self {
        Self
    }

    fn detect_content_type_basic(&self, text: &str) -> String {
        let text = text.trim();

        // URL detection
        if text.starts_with("http://") || text.starts_with("https://") || text.starts_with("ftp://") {
            return "url".to_string();
        }

        // Email detection
        if text.contains('@') && text.split_whitespace().count() == 1 && text.contains('.') {
            return "email".to_string();
        }

        // Code detection
        if self.looks_like_code(text) {
            return "code".to_string();
        }

        // JSON detection
        if (text.starts_with('{') && text.ends_with('}')) || (text.starts_with('[') && text.ends_with(']')) {
            if serde_json::from_str::<serde_json::Value>(text).is_ok() {
                return "json".to_string();
            }
        }

        // Markdown detection
        if text.contains("##") || text.contains("**") || text.contains("```") || text.contains("- ") {
            return "markdown".to_string();
        }

        // CSV detection
        if text.lines().count() > 1 && text.lines().all(|line| line.matches(',').count() > 0) {
            return "csv".to_string();
        }

        // Default to plain text
        "text".to_string()
    }

    fn looks_like_code(&self, text: &str) -> bool {
        let code_indicators = [
            "function", "class", "import", "export", "const", "let", "var",
            "def", "return", "if", "else", "for", "while", "try", "catch",
            "public", "private", "static", "void", "int", "string", "bool",
            "#include", "using", "namespace", "struct", "enum",
            "fn", "impl", "trait", "use", "mod", "pub", "mut",
        ];

        let code_patterns = [
            r"^\s*//.*$", // Single line comments
            r"^\s*/\*.*\*/$", // Block comments
            r".*\{.*\}.*", // Braces
            r".*\[.*\].*", // Brackets
            r".*\(.*\).*", // Parentheses with some complexity
            r".*[;:]$", // Ends with semicolon or colon
            r".*=>\s*", // Arrow functions
            r".*\|\|.*", // Logical operators
            r".*&&.*", // Logical operators
        ];

        // Check for code keywords
        let text_lower = text.to_lowercase();
        let keyword_count = code_indicators.iter()
            .filter(|&&keyword| text_lower.contains(keyword))
            .count();

        if keyword_count >= 2 {
            return true;
        }

        // Check for code patterns
        for pattern in &code_patterns {
            if let Ok(regex) = Regex::new(pattern) {
                if regex.is_match(text) {
                    return true;
                }
            }
        }

        false
    }

    fn detect_language(&self, text: &str) -> Option<String> {
        let text_lower = text.to_lowercase();

        // Programming languages
        if text_lower.contains("function") && text_lower.contains("=>") {
            return Some("javascript".to_string());
        }
        if text_lower.contains("def ") && text_lower.contains("return") {
            return Some("python".to_string());
        }
        if text_lower.contains("fn ") && text_lower.contains("impl") {
            return Some("rust".to_string());
        }
        if text_lower.contains("public class") || text_lower.contains("private void") {
            return Some("java".to_string());
        }
        if text_lower.contains("#include") || text_lower.contains("cout") {
            return Some("cpp".to_string());
        }

        // Natural languages (very basic detection)
        let english_words = ["the", "and", "or", "but", "in", "on", "at", "to", "for", "of", "with", "by"];
        let spanish_words = ["el", "la", "y", "o", "pero", "en", "de", "con", "por", "para"];
        let french_words = ["le", "la", "et", "ou", "mais", "dans", "de", "avec", "par", "pour"];

        let english_count = english_words.iter().filter(|&&word| text_lower.contains(word)).count();
        let spanish_count = spanish_words.iter().filter(|&&word| text_lower.contains(word)).count();
        let french_count = french_words.iter().filter(|&&word| text_lower.contains(word)).count();

        if english_count > spanish_count && english_count > french_count && english_count > 2 {
            return Some("english".to_string());
        }
        if spanish_count > english_count && spanish_count > french_count && spanish_count > 2 {
            return Some("spanish".to_string());
        }
        if french_count > english_count && french_count > spanish_count && french_count > 2 {
            return Some("french".to_string());
        }

        None
    }

    fn extract_entities_basic(&self, text: &str) -> Vec<String> {
        let mut entities = Vec::new();

        // Extract URLs
        if let Ok(url_regex) = Regex::new(r"https?://[^\s]+") {
            for mat in url_regex.find_iter(text) {
                entities.push(format!("url:{}", mat.as_str()));
            }
        }

        // Extract email addresses
        if let Ok(email_regex) = Regex::new(r"[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\.[a-zA-Z]{2,}") {
            for mat in email_regex.find_iter(text) {
                entities.push(format!("email:{}", mat.as_str()));
            }
        }

        // Extract hashtags
        if let Ok(hashtag_regex) = Regex::new(r"#\w+") {
            for mat in hashtag_regex.find_iter(text) {
                entities.push(format!("hashtag:{}", mat.as_str()));
            }
        }

        // Extract mentions
        if let Ok(mention_regex) = Regex::new(r"@\w+") {
            for mat in mention_regex.find_iter(text) {
                entities.push(format!("mention:{}", mat.as_str()));
            }
        }

        // Extract phone numbers (basic pattern)
        if let Ok(phone_regex) = Regex::new(r"\b\d{3}[-.]?\d{3}[-.]?\d{4}\b") {
            for mat in phone_regex.find_iter(text) {
                entities.push(format!("phone:{}", mat.as_str()));
            }
        }

        entities
    }
}

#[async_trait]
impl TextProcessor for BasicTextProcessor {
    async fn analyze_text(&self, text: &str) -> ProviderResult<TextAnalysis> {
        let content_type = self.detect_content_type_basic(text);
        let language = self.detect_language(text);
        let line_count = text.lines().count() as u32;
        let word_count = text.split_whitespace().count() as u32;
        let char_count = text.chars().count() as u32;

        let mut metadata = HashMap::new();
        metadata.insert("has_urls".to_string(), text.contains("http").to_string());
        metadata.insert("has_emails".to_string(), text.contains('@').to_string());
        metadata.insert("has_code_patterns".to_string(), self.looks_like_code(text).to_string());

        Ok(TextAnalysis {
            content_type,
            language,
            encoding: "utf-8".to_string(),
            line_count,
            word_count,
            char_count,
            metadata,
        })
    }

    async fn detect_content_type(&self, text: &str) -> ProviderResult<String> {
        Ok(self.detect_content_type_basic(text))
    }

    async fn extract_entities(&self, text: &str) -> ProviderResult<Vec<String>> {
        Ok(self.extract_entities_basic(text))
    }

    async fn clean_text(&self, text: &str) -> ProviderResult<String> {
        // Basic text cleaning
        let mut cleaned = text.to_string();

        // Remove extra whitespace
        cleaned = Regex::new(r"\s+").unwrap().replace_all(&cleaned, " ").to_string();

        // Trim leading/trailing whitespace
        cleaned = cleaned.trim().to_string();

        // Remove control characters except newlines and tabs
        cleaned = cleaned.chars()
            .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
            .collect();

        Ok(cleaned)
    }

    fn provider_name(&self) -> &str {
        "basic"
    }
}

impl AdvancedTextProcessor {
    pub fn new() -> Self {
        Self {
            enable_language_detection: true,
            enable_entity_extraction: true,
        }
    }

    pub fn with_language_detection(mut self, enabled: bool) -> Self {
        self.enable_language_detection = enabled;
        self
    }

    pub fn with_entity_extraction(mut self, enabled: bool) -> Self {
        self.enable_entity_extraction = enabled;
        self
    }
}

#[async_trait]
impl TextProcessor for AdvancedTextProcessor {
    async fn analyze_text(&self, text: &str) -> ProviderResult<TextAnalysis> {
        // Use basic processor as foundation
        let basic = BasicTextProcessor::new();
        let mut analysis = basic.analyze_text(text).await?;

        // Add advanced features
        if self.enable_language_detection {
            // In a real implementation, you might use a proper language detection library
            analysis.metadata.insert("confidence".to_string(), "0.8".to_string());
        }

        if self.enable_entity_extraction {
            let entities = self.extract_entities(text).await?;
            analysis.metadata.insert("entity_count".to_string(), entities.len().to_string());
        }

        Ok(analysis)
    }

    async fn detect_content_type(&self, text: &str) -> ProviderResult<String> {
        let basic = BasicTextProcessor::new();
        basic.detect_content_type(text).await
    }

    async fn extract_entities(&self, text: &str) -> ProviderResult<Vec<String>> {
        if !self.enable_entity_extraction {
            return Ok(vec![]);
        }

        let basic = BasicTextProcessor::new();
        let mut entities = basic.extract_entities_basic(text);

        // Add more advanced entity extraction
        // In a real implementation, you might use NLP libraries like spaCy or similar

        // Extract potential file paths
        if let Ok(path_regex) = Regex::new(r"[/\\][\w\s/\\.-]+\.\w+") {
            for mat in path_regex.find_iter(text) {
                entities.push(format!("filepath:{}", mat.as_str()));
            }
        }

        // Extract IP addresses
        if let Ok(ip_regex) = Regex::new(r"\b(?:[0-9]{1,3}\.){3}[0-9]{1,3}\b") {
            for mat in ip_regex.find_iter(text) {
                entities.push(format!("ip:{}", mat.as_str()));
            }
        }

        Ok(entities)
    }

    async fn clean_text(&self, text: &str) -> ProviderResult<String> {
        let basic = BasicTextProcessor::new();
        let mut cleaned = basic.clean_text(text).await?;

        // Advanced cleaning
        // Remove markdown formatting
        cleaned = Regex::new(r"\*\*(.*?)\*\*").unwrap().replace_all(&cleaned, "$1").to_string();
        cleaned = Regex::new(r"\*(.*?)\*").unwrap().replace_all(&cleaned, "$1").to_string();
        cleaned = Regex::new(r"`(.*?)`").unwrap().replace_all(&cleaned, "$1").to_string();

        // Remove HTML tags (basic)
        cleaned = Regex::new(r"<[^>]*>").unwrap().replace_all(&cleaned, "").to_string();

        Ok(cleaned)
    }

    fn provider_name(&self) -> &str {
        "advanced"
    }
}

impl MockTextProcessor {
    pub fn new() -> Self {
        Self {
            should_fail: false,
            mock_content_type: "text".to_string(),
        }
    }

    pub fn with_failure(mut self, should_fail: bool) -> Self {
        self.should_fail = should_fail;
        self
    }

    pub fn with_content_type(mut self, content_type: String) -> Self {
        self.mock_content_type = content_type;
        self
    }
}

#[async_trait]
impl TextProcessor for MockTextProcessor {
    async fn analyze_text(&self, text: &str) -> ProviderResult<TextAnalysis> {
        if self.should_fail {
            return Err(ProviderError::Processing("Mock failure".to_string()));
        }

        let mut metadata = HashMap::new();
        metadata.insert("mock".to_string(), "true".to_string());

        Ok(TextAnalysis {
            content_type: self.mock_content_type.clone(),
            language: Some("english".to_string()),
            encoding: "utf-8".to_string(),
            line_count: text.lines().count() as u32,
            word_count: text.split_whitespace().count() as u32,
            char_count: text.chars().count() as u32,
            metadata,
        })
    }

    async fn detect_content_type(&self, _text: &str) -> ProviderResult<String> {
        if self.should_fail {
            return Err(ProviderError::Processing("Mock failure".to_string()));
        }
        Ok(self.mock_content_type.clone())
    }

    async fn extract_entities(&self, _text: &str) -> ProviderResult<Vec<String>> {
        if self.should_fail {
            return Err(ProviderError::Processing("Mock failure".to_string()));
        }
        Ok(vec!["mock:entity".to_string()])
    }

    async fn clean_text(&self, text: &str) -> ProviderResult<String> {
        if self.should_fail {
            return Err(ProviderError::Processing("Mock failure".to_string()));
        }
        Ok(format!("cleaned:{}", text.trim()))
    }

    fn provider_name(&self) -> &str {
        "mock"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::*;

    #[tokio::test]
    async fn test_basic_text_processor_analyze() {
        let processor = BasicTextProcessor::new();
        let text = "Hello world! This is a test.";

        let result = processor.analyze_text(text).await;
        assert!(result.is_ok());

        let analysis = result.unwrap();
        assert_eq!(analysis.content_type, "text");
        assert_eq!(analysis.word_count, 6);
        assert_eq!(analysis.char_count, 28);
        assert_eq!(analysis.line_count, 1);
    }

    #[tokio::test]
    async fn test_basic_text_processor_detect_code() {
        let processor = BasicTextProcessor::new();
        let code = "function hello() { return 'world'; }";

        let result = processor.detect_content_type(code).await;
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), "code");
    }

    #[tokio::test]
    async fn test_basic_text_processor_detect_url() {
        let processor = BasicTextProcessor::new();
        let url = "https://example.com";

        let result = processor.detect_content_type(url).await;
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), "url");
    }

    #[tokio::test]
    async fn test_basic_text_processor_extract_entities() {
        let processor = BasicTextProcessor::new();
        let text = "Contact me at test@example.com or visit https://example.com #hashtag @mention";

        let result = processor.extract_entities(text).await;
        assert!(result.is_ok());

        let entities = result.unwrap();
        assert!(entities.iter().any(|e| e.starts_with("email:")));
        assert!(entities.iter().any(|e| e.starts_with("url:")));
        assert!(entities.iter().any(|e| e.starts_with("hashtag:")));
        assert!(entities.iter().any(|e| e.starts_with("mention:")));
    }

    #[tokio::test]
    async fn test_basic_text_processor_clean_text() {
        let processor = BasicTextProcessor::new();
        let messy_text = "   Hello    world!   \n\n  ";

        let result = processor.clean_text(messy_text).await;
        assert!(result.is_ok());

        let cleaned = result.unwrap();
        assert_eq!(cleaned, "Hello world!");
    }

    #[tokio::test]
    async fn test_advanced_text_processor() {
        let processor = AdvancedTextProcessor::new()
            .with_language_detection(true)
            .with_entity_extraction(true);

        let text = "Check out this file: /path/to/file.txt and IP 192.168.1.1";

        let entities = processor.extract_entities(text).await.unwrap();
        assert!(entities.iter().any(|e| e.starts_with("filepath:")));
        assert!(entities.iter().any(|e| e.starts_with("ip:")));
    }

    #[tokio::test]
    async fn test_mock_text_processor() {
        let processor = MockTextProcessor::new()
            .with_content_type("custom".to_string());

        let result = processor.analyze_text("test").await;
        assert!(result.is_ok());

        let analysis = result.unwrap();
        assert_eq!(analysis.content_type, "custom");
        assert!(analysis.metadata.contains_key("mock"));
    }

    #[tokio::test]
    async fn test_mock_text_processor_failure() {
        let processor = MockTextProcessor::new().with_failure(true);

        let result = processor.analyze_text("test").await;
        assert!(result.is_err());

        match result.unwrap_err() {
            ProviderError::Processing(msg) => assert_eq!(msg, "Mock failure"),
            _ => panic!("Expected Processing error"),
        }
    }

    #[test]
    fn test_text_processor_names() {
        assert_eq!(BasicTextProcessor::new().provider_name(), "basic");
        assert_eq!(AdvancedTextProcessor::new().provider_name(), "advanced");
        assert_eq!(MockTextProcessor::new().provider_name(), "mock");
    }
}