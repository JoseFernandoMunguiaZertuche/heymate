use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use crate::ai_service::AIProvider;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrailConfig {
    pub ai: AIConfig,
    pub app: AppConfig,
    pub ui: UIConfig,
    pub context: ContextConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AIConfig {
    pub provider: AIProvider,
    pub default_model: String,
    pub temperature: f32,
    pub max_tokens: u32,
    pub vision_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub version: String,
    pub auto_update: bool,
    pub telemetry: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UIConfig {
    pub theme: String,
    pub voice_feedback: bool,
    pub screenshot_on_copy: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContextConfig {
    pub max_pairs: i32,
    pub max_minutes: i32,
    pub auto_cleanup: bool,
    pub embedding_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserAIConfig {
    pub api_key: String,
    pub custom_model: Option<String>,
    pub custom_temperature: Option<f32>,
}

impl Default for CrailConfig {
    fn default() -> Self {
        Self {
            ai: AIConfig {
                provider: AIProvider::Anthropic,
                default_model: "claude-3-5-sonnet-20241022".to_string(),
                temperature: 0.7,
                max_tokens: 2000,
                vision_enabled: true,
            },
            app: AppConfig {
                version: "0.1.0".to_string(),
                auto_update: true,
                telemetry: false,
            },
            ui: UIConfig {
                theme: "auto".to_string(),
                voice_feedback: true,
                screenshot_on_copy: true,
            },
            context: ContextConfig {
                max_pairs: 15,
                max_minutes: 90,
                auto_cleanup: true,
                embedding_enabled: true,
            },
        }
    }
}

impl Default for UserAIConfig {
    fn default() -> Self {
        Self {
            api_key: String::new(),
            custom_model: None,
            custom_temperature: None,
        }
    }
}

pub struct ConfigManager {
    pub config_dir: PathBuf,
    config_path: PathBuf,
    user_config_path: PathBuf,
}

impl ConfigManager {
    pub fn new() -> Result<Self, Box<dyn std::error::Error>> {
        // Get the project root directory (assuming we're in src-tauri)
        let current_dir = std::env::current_dir()?;
        let project_root = current_dir.parent().unwrap_or(&current_dir);
        let config_dir = project_root.join(".crail");

        // Create config directory if it doesn't exist
        fs::create_dir_all(&config_dir)?;

        let config_path = config_dir.join("config.json");
        let user_config_path = config_dir.join("user_config.json");

        Ok(Self {
            config_dir,
            config_path,
            user_config_path,
        })
    }

    pub fn load_config(&self) -> Result<CrailConfig, Box<dyn std::error::Error>> {
        if self.config_path.exists() {
            let config_str = fs::read_to_string(&self.config_path)?;
            let config: CrailConfig = serde_json::from_str(&config_str)?;
            Ok(config)
        } else {
            // Create default config file
            let default_config = CrailConfig::default();
            self.save_config(&default_config)?;
            Ok(default_config)
        }
    }

    pub fn save_config(&self, config: &CrailConfig) -> Result<(), Box<dyn std::error::Error>> {
        let config_str = serde_json::to_string_pretty(config)?;
        fs::write(&self.config_path, config_str)?;
        Ok(())
    }

    pub fn load_user_config(&self) -> Result<UserAIConfig, Box<dyn std::error::Error>> {
        if self.user_config_path.exists() {
            let config_str = fs::read_to_string(&self.user_config_path)?;
            let config: UserAIConfig = serde_json::from_str(&config_str)?;
            Ok(config)
        } else {
            // Create default user config file
            let default_config = UserAIConfig::default();
            self.save_user_config(&default_config)?;
            Ok(default_config)
        }
    }

    pub fn save_user_config(&self, config: &UserAIConfig) -> Result<(), Box<dyn std::error::Error>> {
        let config_str = serde_json::to_string_pretty(config)?;
        fs::write(&self.user_config_path, config_str)?;
        Ok(())
    }

    pub fn get_effective_ai_config(&self) -> Result<crate::ai_service::AIConfig, Box<dyn std::error::Error>> {
        let crail_config = self.load_config()?;
        let user_config = self.load_user_config()?;

        Ok(crate::ai_service::AIConfig {
            provider: crail_config.ai.provider,
            api_key: user_config.api_key,
            model: user_config.custom_model.unwrap_or(crail_config.ai.default_model),
            temperature: user_config.custom_temperature.unwrap_or(crail_config.ai.temperature),
        })
    }

    pub fn update_user_api_key(&self, api_key: String) -> Result<(), Box<dyn std::error::Error>> {
        let mut user_config = self.load_user_config()?;
        user_config.api_key = api_key;
        self.save_user_config(&user_config)?;
        Ok(())
    }

    pub fn update_user_model(&self, model: Option<String>) -> Result<(), Box<dyn std::error::Error>> {
        let mut user_config = self.load_user_config()?;
        user_config.custom_model = model;
        self.save_user_config(&user_config)?;
        Ok(())
    }

    pub fn update_user_temperature(&self, temperature: Option<f32>) -> Result<(), Box<dyn std::error::Error>> {
        let mut user_config = self.load_user_config()?;
        user_config.custom_temperature = temperature;
        self.save_user_config(&user_config)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;
    use rstest::*;

    #[fixture]
    fn temp_dir() -> TempDir {
        TempDir::new().unwrap()
    }

    #[fixture]
    fn sample_user_config() -> UserAIConfig {
        UserAIConfig {
            api_key: "test-api-key".to_string(),
            custom_model: Some("gpt-4o".to_string()),
            custom_temperature: Some(0.7),
        }
    }

    #[rstest]
    fn test_config_manager_creation() {
        let config_manager = ConfigManager::new();
        assert!(config_manager.is_ok(), "ConfigManager should be created successfully");
    }

    #[rstest]
    fn test_crail_config_default() {
        let config = CrailConfig::default();

        // Test AI config defaults
        assert!(matches!(config.ai.provider, AIProvider::OpenAI));
        assert_eq!(config.ai.default_model, "gpt-4o");
        assert_eq!(config.ai.temperature, 0.7);
        assert_eq!(config.ai.max_tokens, 2000);
        assert!(config.ai.vision_enabled);

        // Test app config defaults
        assert!(!config.app.auto_update);
        assert!(!config.app.telemetry);

        // Test UI config defaults
        assert_eq!(config.ui.theme, "dark");
        assert!(!config.ui.voice_feedback);
        assert!(config.ui.screenshot_on_copy);

        // Test context config defaults
        assert_eq!(config.context.max_pairs, 10);
        assert_eq!(config.context.max_minutes, 60);
        assert!(config.context.auto_cleanup);
        assert!(config.context.embedding_enabled);
    }

    #[rstest]
    fn test_user_ai_config_serialization(sample_user_config: UserAIConfig) {
        let json = serde_json::to_string(&sample_user_config);
        assert!(json.is_ok(), "Should serialize UserAIConfig to JSON");

        let json_str = json.unwrap();
        assert!(json_str.contains("test-api-key"));
        assert!(json_str.contains("gpt-4o"));
        assert!(json_str.contains("0.7"));
    }

    #[rstest]
    fn test_user_ai_config_deserialization() {
        let json = r#"{
            "api_key": "test-key",
            "custom_model": "claude-3-sonnet",
            "custom_temperature": 0.5
        }"#;

        let config: Result<UserAIConfig, _> = serde_json::from_str(json);
        assert!(config.is_ok(), "Should deserialize UserAIConfig from JSON");

        let config = config.unwrap();
        assert_eq!(config.api_key, "test-key");
        assert_eq!(config.custom_model, Some("claude-3-sonnet".to_string()));
        assert_eq!(config.custom_temperature, Some(0.5));
    }

    #[rstest]
    #[tokio::test]
    async fn test_config_manager_api_key_operations() {
        let config_manager = ConfigManager::new().unwrap();

        // Test updating API key
        let result = config_manager.update_user_api_key("new-api-key".to_string());
        assert!(result.is_ok(), "Should update API key successfully");

        // Test loading user config
        let user_config = config_manager.load_user_config();
        assert!(user_config.is_ok(), "Should load user config successfully");

        let user_config = user_config.unwrap();
        assert_eq!(user_config.api_key, "new-api-key");
    }

    #[rstest]
    #[tokio::test]
    async fn test_config_manager_model_operations() {
        let config_manager = ConfigManager::new().unwrap();

        // Test updating model
        let result = config_manager.update_user_model(Some("gpt-4-turbo".to_string()));
        assert!(result.is_ok(), "Should update model successfully");

        let user_config = config_manager.load_user_config().unwrap();
        assert_eq!(user_config.custom_model, Some("gpt-4-turbo".to_string()));

        // Test clearing model
        let result = config_manager.update_user_model(None);
        assert!(result.is_ok(), "Should clear model successfully");

        let user_config = config_manager.load_user_config().unwrap();
        assert_eq!(user_config.custom_model, None);
    }

    #[rstest]
    #[tokio::test]
    async fn test_get_effective_ai_config_with_user_overrides() {
        let config_manager = ConfigManager::new().unwrap();

        // Set user overrides
        config_manager.update_user_api_key("user-key".to_string()).unwrap();
        config_manager.update_user_model(Some("user-model".to_string())).unwrap();
        config_manager.update_user_temperature(Some(0.8)).unwrap();

        let effective_config = config_manager.get_effective_ai_config();
        assert!(effective_config.is_ok(), "Should get effective AI config successfully");

        let effective_config = effective_config.unwrap();
        assert_eq!(effective_config.api_key, "user-key");
        assert_eq!(effective_config.model, "user-model");
        assert_eq!(effective_config.temperature, 0.8);
        assert!(matches!(effective_config.provider, AIProvider::OpenAI)); // Default from base config
    }

    #[rstest]
    fn test_ai_provider_enum_variants() {
        let openai = AIProvider::OpenAI;
        let anthropic = AIProvider::Anthropic;
        let local = AIProvider::Local;

        // Test serialization
        let openai_json = serde_json::to_string(&openai).unwrap();
        let anthropic_json = serde_json::to_string(&anthropic).unwrap();
        let local_json = serde_json::to_string(&local).unwrap();

        assert_eq!(openai_json, "\"OpenAI\"");
        assert_eq!(anthropic_json, "\"Anthropic\"");
        assert_eq!(local_json, "\"Local\"");

        // Test deserialization
        let openai_deser: AIProvider = serde_json::from_str("\"OpenAI\"").unwrap();
        let anthropic_deser: AIProvider = serde_json::from_str("\"Anthropic\"").unwrap();
        let local_deser: AIProvider = serde_json::from_str("\"Local\"").unwrap();

        assert!(matches!(openai_deser, AIProvider::OpenAI));
        assert!(matches!(anthropic_deser, AIProvider::Anthropic));
        assert!(matches!(local_deser, AIProvider::Local));
    }

    #[rstest]
    fn test_crail_config_serialization() {
        let config = CrailConfig::default();
        let json = serde_json::to_string(&config);
        assert!(json.is_ok(), "Should serialize CrailConfig to JSON");

        let json_str = json.unwrap();
        assert!(json_str.contains("OpenAI"));
        assert!(json_str.contains("gpt-4o"));
        assert!(json_str.contains("theme"));
        assert!(json_str.contains("max_pairs"));
    }

    #[rstest]
    fn test_empty_api_key_handling() {
        let config_manager = ConfigManager::new().unwrap();

        // Test with empty API key
        config_manager.update_user_api_key("".to_string()).unwrap();

        let user_config = config_manager.load_user_config().unwrap();
        assert_eq!(user_config.api_key, "");

        let effective_config = config_manager.get_effective_ai_config().unwrap();
        assert_eq!(effective_config.api_key, "");
    }
}