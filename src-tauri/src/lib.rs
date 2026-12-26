// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
#[cfg(target_os = "macos")]
use core_graphics::event::{CGEvent, CGEventTapLocation};
#[cfg(target_os = "macos")]
use objc::runtime::Object;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{menu::MenuBuilder, tray::TrayIconBuilder, Manager, AppHandle, State};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use xcap::Monitor;
use tauri_plugin_clipboard_manager::ClipboardExt;
use enigo::{Direction::{Click, Press, Release}, Enigo, Key, Keyboard, Settings};

pub mod ai_service;
pub mod config;
pub mod database;
pub mod queue_manager;
pub mod prompt_templates;
pub mod providers;
pub mod migrations_simple;
pub mod api_client;
use ai_service::AIProvider;
use config::{ConfigManager, UserAIConfig};
use database::{DatabaseManager, CopyContext, ContextWindow, ActionLog};
use migrations_simple::MigrationManager;
use api_client::{ApiClient, LoginResponse, BootstrapResponse};
use tauri::Emitter;

#[derive(serde::Serialize)]
pub struct RecentAction {
    pub id: String,
    pub action_type: String,
    pub content: String,
    pub timestamp: String,
    pub app_context: Option<String>,
    pub has_screenshot: bool,
}

#[derive(serde::Serialize)]
pub struct RecentActionsResponse {
    pub actions: Vec<RecentAction>,
    pub total_count: i32,
    pub page: i32,
    pub page_size: i32,
    pub has_more: bool,
}
use queue_manager::{QueueManager, QueueOperation};
use prompt_templates::{PromptTemplate, get_default_templates, apply_template};
use providers::DefaultProviderRegistry;

// Declare the external functions from CoreGraphics framework (macOS only)
#[cfg(target_os = "macos")]
extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
}

/// Check if the user has already granted screen capture access or if the system
/// version is earlier than 10.15. (macOS only)
#[cfg(target_os = "macos")]
pub fn preflight_access() -> bool {
    unsafe { CGPreflightScreenCaptureAccess() }
}

/// Request screen capture access from the user. (macOS only)
#[cfg(target_os = "macos")]
pub fn request_access() -> bool {
    unsafe { CGRequestScreenCaptureAccess() }
}

/// Stub for non-macOS platforms
#[cfg(not(target_os = "macos"))]
pub fn preflight_access() -> bool {
    true // Always return true on non-macOS platforms
}

/// Stub for non-macOS platforms
#[cfg(not(target_os = "macos"))]
pub fn request_access() -> bool {
    true // Always return true on non-macOS platforms
}

#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

#[tauri::command]
async fn handle_command(
    command: String,
    app: AppHandle,
    config_manager: State<'_, Arc<Mutex<ConfigManager>>>,
    provider_registry: State<'_, Arc<Mutex<DefaultProviderRegistry>>>,
) -> Result<String, String> {
    println!("Command received: {}", command);

    // Check if this looks like a request for image analysis
    if command.to_lowercase().contains("analyze") ||
       command.to_lowercase().contains("image") ||
       command.to_lowercase().contains("screenshot") ||
       command.to_lowercase().contains("what do you see") ||
       command.to_lowercase().contains("describe") {

        // Take a screenshot using provider and analyze it
        let screenshot_result = {
            let registry = provider_registry.lock().await;
            if let Some(screenshot_provider) = registry.get_default_screenshot_provider() {
                screenshot_provider.capture_screen(None).await
            } else {
                Err(providers::ProviderError::Configuration("No screenshot provider available".to_string()))
            }
        };

        match screenshot_result {
            Ok(screenshot) => {
                println!("Screenshot taken: {:?}", screenshot.path);
                let ai_messages = vec![providers::AIMessage {
                    role: "user".to_string(),
                    content: command.clone(),
                    metadata: None,
                }];

                let ai_result = {
                    let registry = provider_registry.lock().await;
                    if let Some(ai_provider) = registry.get_default_ai_provider() {
                        ai_provider.chat_with_image(ai_messages, &screenshot.path).await
                    } else {
                        Err(providers::ProviderError::Configuration("No AI provider available".to_string()))
                    }
                };

                match ai_result {
                    Ok(response) => {
                        println!("AI response: {}", response.content);
                        Ok(response.content)
                    }
                    Err(e) => {
                        let error_msg = format!("AI error: {}", e);
                        println!("{}", error_msg);
                        Err(error_msg)
                    }
                }
            }
            Err(e) => {
                let error_msg = format!("Screenshot failed: {}", e);
                println!("{}", error_msg);
                // Fall back to text-only AI
                let ai_messages = vec![providers::AIMessage {
                    role: "user".to_string(),
                    content: command,
                    metadata: None,
                }];

                let ai_result = {
                    let registry = provider_registry.lock().await;
                    if let Some(ai_provider) = registry.get_default_ai_provider() {
                        ai_provider.chat(ai_messages).await
                    } else {
                        Err(providers::ProviderError::Configuration("No AI provider available".to_string()))
                    }
                };

                match ai_result {
                    Ok(response) => Ok(response.content),
                    Err(ai_err) => Err(format!("AI error: {}", ai_err))
                }
            }
        }
    } else {
        // Regular text command
        let ai_messages = vec![providers::AIMessage {
            role: "user".to_string(),
            content: command,
            metadata: None,
        }];

        let ai_result = {
            let registry = provider_registry.lock().await;
            if let Some(ai_provider) = registry.get_default_ai_provider() {
                ai_provider.chat(ai_messages).await
            } else {
                Err(providers::ProviderError::Configuration("No AI provider available".to_string()))
            }
        };

        match ai_result {
            Ok(response) => {
                println!("AI response: {}", response.content);
                Ok(response.content)
            }
            Err(e) => {
                let error_msg = format!("AI error: {}", e);
                println!("{}", error_msg);
                Err(error_msg)
            }
        }
    }
}

#[tauri::command]
async fn paste_hardcoded(
    app: AppHandle,
    db_manager: State<'_, Arc<Mutex<DatabaseManager>>>,
) -> Result<(), String> {
    let content = "🚀 Hello from HeyMate! 🚀".to_string();

    // 1) write your hard‑coded text to the clipboard
    app.clipboard()
        .write_text(content.clone())
        .map_err(|e| format!("clipboard write failed: {}", e))?;

    // 2) simulate Cmd+V / Ctrl+V
    let mut enigo = Enigo::new(&Settings::default()).map_err(|e| format!("enigo init failed: {}", e))?;

    #[cfg(target_os = "macos")]
    {
        enigo.key(Key::Meta, Press).map_err(|e| format!("key press failed: {}", e))?;
        enigo.key(Key::Unicode('v'), Click).map_err(|e| format!("key click failed: {}", e))?;
        enigo.key(Key::Meta, Release).map_err(|e| format!("key release failed: {}", e))?;
    }
    #[cfg(not(target_os = "macos"))]
    {
        enigo.key(Key::Control, Press).map_err(|e| format!("key press failed: {}", e))?;
        enigo.key(Key::Unicode('v'), Click).map_err(|e| format!("key click failed: {}", e))?;
        enigo.key(Key::Control, Release).map_err(|e| format!("key release failed: {}", e))?;
    }

    // Log the paste action
    let user_id = {
        let db = db_manager.lock().await;
        db.get_metadata("current_user_id").await.unwrap_or_default()
    };

    let action = ActionLog {
        id: uuid::Uuid::new_v4().to_string(),
        action_type: "paste".to_string(),
        content: Some(content),
        timestamp: chrono::Utc::now(),
        app_context: None,
        user_id,
        metadata: None,
    };

    if let Err(e) = {
        let db = db_manager.lock().await;
        db.log_action(&action).await
    } {
        eprintln!("Failed to log paste action: {}", e);
    }

    Ok(())
}

#[tauri::command]
async fn get_ai_config(config_manager: State<'_, Arc<Mutex<ConfigManager>>>) -> Result<UserAIConfig, String> {
    let manager = config_manager.lock().await;
    manager.load_user_config().map_err(|e| format!("Failed to load user config: {}", e))
}

#[tauri::command]
async fn update_ai_config(
    api_key: String,
    model: Option<String>,
    temperature: Option<f32>,
    config_manager: State<'_, Arc<Mutex<ConfigManager>>>,
) -> Result<(), String> {
    let manager = config_manager.lock().await;

    manager.update_user_api_key(api_key).map_err(|e| format!("Failed to update API key: {}", e))?;
    manager.update_user_model(model).map_err(|e| format!("Failed to update model: {}", e))?;
    manager.update_user_temperature(temperature).map_err(|e| format!("Failed to update temperature: {}", e))?;

    println!("AI configuration updated");
    Ok(())
}

#[tauri::command]
async fn test_ai_connection(
    config_manager: State<'_, Arc<Mutex<ConfigManager>>>,
    provider_registry: State<'_, Arc<Mutex<DefaultProviderRegistry>>>,
) -> Result<String, String> {
    let ai_messages = vec![providers::AIMessage {
        role: "user".to_string(),
        content: "Hello! This is a test message.".to_string(),
        metadata: None,
    }];

    let ai_result = {
        let registry = provider_registry.lock().await;
        if let Some(ai_provider) = registry.get_default_ai_provider() {
            ai_provider.chat(ai_messages).await
        } else {
            Err(providers::ProviderError::Configuration("No AI provider available".to_string()))
        }
    };

    match ai_result {
        Ok(response) => Ok(format!("✅ Connection successful! Response: {}", response.content)),
        Err(e) => Err(format!("❌ Connection failed: {}", e))
    }
}

#[tauri::command]
async fn get_app_info(config_manager: State<'_, Arc<Mutex<ConfigManager>>>) -> Result<config::CrailConfig, String> {
    let manager = config_manager.lock().await;
    manager.load_config().map_err(|e| format!("Failed to load config: {}", e))
}

#[tauri::command]
async fn get_paste_suggestion(
    prompt: Option<String>,
    db_manager: State<'_, Arc<Mutex<DatabaseManager>>>,
    config_manager: State<'_, Arc<Mutex<ConfigManager>>>,
    provider_registry: State<'_, Arc<Mutex<DefaultProviderRegistry>>>,
) -> Result<String, String> {
    // We'll get the AI provider later when we need it

    // Get recent contexts
    let contexts = {
        let db = db_manager.lock().await;
        let config = {
            let manager = config_manager.lock().await;
            manager.load_config().map_err(|e| format!("Failed to load config: {}", e))?
        };
        let window = ContextWindow {
            max_pairs: config.context.max_pairs,
            max_minutes: config.context.max_minutes,
        };
        db.get_recent_contexts(&window).await.map_err(|e| format!("Failed to get contexts: {}", e))?
    };

    if contexts.is_empty() {
        return Ok("No recent copy history available for context.".to_string());
    }

    // Build context summary
    let context_summary = build_context_summary(&contexts);

    let ai_prompt = if let Some(custom_prompt) = prompt {
        format!(
            "Based on the following copy/screenshot context history:\n\n{}\n\nUser request: {}\n\nProvide an intelligent paste response that fulfills the user's request using the context.",
            context_summary, custom_prompt
        )
    } else {
        format!(
            "Based on the following copy/screenshot context history, suggest the most intelligent paste content for the current situation:\n\n{}\n\nProvide a smart paste suggestion that would be most useful right now. Focus on the most recent and relevant content.",
            context_summary
        )
    };

    let ai_messages = vec![providers::AIMessage {
        role: "user".to_string(),
        content: ai_prompt,
        metadata: None,
    }];

    let ai_result = {
        let registry = provider_registry.lock().await;
        if let Some(ai_provider) = registry.get_default_ai_provider() {
            ai_provider.chat(ai_messages).await
        } else {
            Err(providers::ProviderError::Configuration("No AI provider available".to_string()))
        }
    };

    match ai_result {
        Ok(response) => Ok(response.content),
        Err(e) => Err(format!("AI processing failed: {}", e))
    }
}

#[tauri::command]
async fn get_context_history(
    limit: Option<i32>,
    db_manager: State<'_, Arc<Mutex<DatabaseManager>>>,
    config_manager: State<'_, Arc<Mutex<ConfigManager>>>,
) -> Result<Vec<CopyContext>, String> {
    let db = db_manager.lock().await;
    let config = {
        let manager = config_manager.lock().await;
        manager.load_config().map_err(|e| format!("Failed to load config: {}", e))?
    };

    let window = ContextWindow {
        max_pairs: limit.unwrap_or(config.context.max_pairs),
        max_minutes: config.context.max_minutes,
    };

    db.get_recent_contexts(&window).await.map_err(|e| format!("Failed to get context history: {}", e))
}

#[tauri::command]
async fn get_recent_actions(
    page: Option<i32>,
    page_size: Option<i32>,
    db_manager: State<'_, Arc<Mutex<DatabaseManager>>>,
) -> Result<RecentActionsResponse, String> {
    let db = db_manager.lock().await;
    let page = page.unwrap_or(1);
    let page_size = page_size.unwrap_or(20);
    let offset = (page - 1) * page_size;

    db.get_recent_actions_paginated(page_size, offset).await
        .map_err(|e| format!("Failed to get recent actions: {}", e))
}

#[tauri::command]
async fn refresh_recent_actions(
    db_manager: State<'_, Arc<Mutex<DatabaseManager>>>,
) -> Result<RecentActionsResponse, String> {
    let db = db_manager.lock().await;
    db.get_recent_actions_paginated(20, 0).await
        .map_err(|e| format!("Failed to refresh recent actions: {}", e))
}

#[tauri::command]
async fn get_prompt_templates() -> Result<Vec<PromptTemplate>, String> {
    Ok(get_default_templates())
}

#[tauri::command]
async fn apply_prompt_template(
    template_name: String,
    custom_params: Option<std::collections::HashMap<String, String>>,
    db_manager: State<'_, Arc<Mutex<DatabaseManager>>>,
    config_manager: State<'_, Arc<Mutex<ConfigManager>>>,
    provider_registry: State<'_, Arc<Mutex<DefaultProviderRegistry>>>,
) -> Result<String, String> {
    // Get template
    let template = get_default_templates()
        .into_iter()
        .find(|t| t.name == template_name)
        .ok_or_else(|| format!("Template '{}' not found", template_name))?;

    // Get recent contexts
    let contexts = {
        let db = db_manager.lock().await;
        let config = {
            let manager = config_manager.lock().await;
            manager.load_config().map_err(|e| format!("Failed to load config: {}", e))?
        };
        let window = ContextWindow {
            max_pairs: config.context.max_pairs,
            max_minutes: config.context.max_minutes,
        };
        db.get_recent_contexts(&window).await.map_err(|e| format!("Failed to get contexts: {}", e))?
    };

    if contexts.is_empty() {
        return Err("No recent copy history available for context.".to_string());
    }

    // Build context and apply template
    let context_summary = build_context_summary(&contexts);
    let prompt = apply_template(&template, &context_summary, custom_params.as_ref());

    // Get AI response
    let ai_messages = vec![providers::AIMessage {
        role: "user".to_string(),
        content: prompt,
        metadata: None,
    }];

    let ai_result = {
        let registry = provider_registry.lock().await;
        if let Some(ai_provider) = registry.get_default_ai_provider() {
            ai_provider.chat(ai_messages).await
        } else {
            Err(providers::ProviderError::Configuration("No AI provider available".to_string()))
        }
    };

    match ai_result {
        Ok(response) => Ok(response.content),
        Err(e) => Err(format!("AI processing failed: {}", e))
    }
}

#[tauri::command]
async fn bootstrap_app(
    db_manager: State<'_, Arc<Mutex<DatabaseManager>>>,
) -> Result<BootstrapResponse, String> {
    let db = db_manager.lock().await;

    // Get API configuration from database
    let api_url = db.get_metadata("api_bootstrap_url").await
        .map_err(|e| format!("Failed to get API URL: {}", e))?
        .unwrap_or_else(|| "https://api.crail.dev".to_string());

    let api_key = db.get_metadata("api_key").await
        .map_err(|e| format!("Failed to get API key: {}", e))?;

    let current_version = env!("CARGO_PKG_VERSION");

    let client = ApiClient::new(api_url, api_key)
        .map_err(|e| format!("Failed to create API client: {}", e))?;

    client.bootstrap(current_version).await
        .map_err(|e| format!("Bootstrap failed: {}", e))
}

#[tauri::command]
async fn login_user(
    username: String,
    password: String,
    db_manager: State<'_, Arc<Mutex<DatabaseManager>>>,
) -> Result<LoginResponse, String> {
    let db = db_manager.lock().await;

    let api_url = db.get_metadata("api_bootstrap_url").await
        .map_err(|e| format!("Failed to get API URL: {}", e))?
        .unwrap_or_else(|| "https://api.crail.dev".to_string());

    let client = ApiClient::new(api_url, None)
        .map_err(|e| format!("Failed to create API client: {}", e))?;

    let response = client.login(&username, &password).await
        .map_err(|e| format!("Login failed: {}", e))?;

    // Store token if login successful
    if response.success {
        if let Some(token) = &response.token {
            db.set_metadata("auth_token", token).await
                .map_err(|e| format!("Failed to store token: {}", e))?;
        }

        if let Some(user) = &response.user {
            db.set_metadata("current_user_id", &user.id).await
                .map_err(|e| format!("Failed to store user ID: {}", e))?;
        }
    }

    Ok(response)
}

#[tauri::command]
async fn logout_user(
    db_manager: State<'_, Arc<Mutex<DatabaseManager>>>,
) -> Result<(), String> {
    let db = db_manager.lock().await;

    let token = db.get_metadata("auth_token").await
        .map_err(|e| format!("Failed to get token: {}", e))?;

    if let Some(token) = token {
        let api_url = db.get_metadata("api_bootstrap_url").await
            .map_err(|e| format!("Failed to get API URL: {}", e))?
            .unwrap_or_else(|| "https://api.crail.dev".to_string());

        let client = ApiClient::new(api_url, Some(token.clone()))
            .map_err(|e| format!("Failed to create API client: {}", e))?;

        // Attempt logout (don't fail if it fails)
        let _ = client.logout(&token).await;
    }

    // Clear stored credentials
    db.set_metadata("auth_token", "").await
        .map_err(|e| format!("Failed to clear token: {}", e))?;
    db.set_metadata("current_user_id", "").await
        .map_err(|e| format!("Failed to clear user ID: {}", e))?;

    Ok(())
}

#[tauri::command]
async fn check_for_updates(
    db_manager: State<'_, Arc<Mutex<DatabaseManager>>>,
) -> Result<bool, String> {
    let db = db_manager.lock().await;

    let api_url = db.get_metadata("api_bootstrap_url").await
        .map_err(|e| format!("Failed to get API URL: {}", e))?
        .unwrap_or_else(|| "https://api.crail.dev".to_string());

    let api_key = db.get_metadata("api_key").await
        .map_err(|e| format!("Failed to get API key: {}", e))?;

    let current_version = env!("CARGO_PKG_VERSION");

    let client = ApiClient::new(api_url, api_key)
        .map_err(|e| format!("Failed to create API client: {}", e))?;

    client.check_for_updates(current_version).await
        .map_err(|e| format!("Update check failed: {}", e))
}

#[tauri::command]
async fn log_user_action(
    action_type: String,
    content: Option<String>,
    metadata: Option<String>,
    db_manager: State<'_, Arc<Mutex<DatabaseManager>>>,
) -> Result<(), String> {
    let db = db_manager.lock().await;

    let user_id = db.get_metadata("current_user_id").await
        .map_err(|e| format!("Failed to get user ID: {}", e))?;

    let action = ActionLog {
        id: uuid::Uuid::new_v4().to_string(),
        action_type,
        content,
        timestamp: chrono::Utc::now(),
        app_context: None, // Could be enhanced to detect active app
        user_id,
        metadata,
    };

    db.log_action(&action).await
        .map_err(|e| format!("Failed to log action: {}", e))
}

#[tauri::command]
async fn get_action_logs(
    limit: Option<i32>,
    action_type: Option<String>,
    db_manager: State<'_, Arc<Mutex<DatabaseManager>>>,
) -> Result<Vec<ActionLog>, String> {
    let db = db_manager.lock().await;

    db.get_action_logs(limit.unwrap_or(50), action_type.as_deref()).await
        .map_err(|e| format!("Failed to get action logs: {}", e))
}

#[tauri::command]
async fn paste_suggested_content(content: String, app: AppHandle) -> Result<(), String> {
    // Write content to clipboard
    app.clipboard()
        .write_text(content)
        .map_err(|e| format!("Failed to write to clipboard: {}", e))?;

    // Simulate paste command
    let mut enigo = Enigo::new(&Settings::default()).map_err(|e| format!("enigo init failed: {}", e))?;

    #[cfg(target_os = "macos")]
    {
        enigo.key(Key::Meta, Press).map_err(|e| format!("key press failed: {}", e))?;
        enigo.key(Key::Unicode('v'), Click).map_err(|e| format!("key click failed: {}", e))?;
        enigo.key(Key::Meta, Release).map_err(|e| format!("key release failed: {}", e))?;
    }
    #[cfg(not(target_os = "macos"))]
    {
        enigo.key(Key::Control, Press).map_err(|e| format!("key press failed: {}", e))?;
        enigo.key(Key::Unicode('v'), Click).map_err(|e| format!("key click failed: {}", e))?;
        enigo.key(Key::Control, Release).map_err(|e| format!("key release failed: {}", e))?;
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
            if context.content_text.len() > 150 {
                format!("{}...", &context.content_text[..150])
            } else {
                context.content_text.clone()
            }
        ));

        if let Some(app) = &context.app_context {
            summary.push_str(&format!("   App: {}\n", app));
        }

        if context.screenshot_path.is_some() {
            summary.push_str("   [Screenshot Available]\n");
        }

        summary.push('\n');
    }

    summary
}

fn check_accessibility_permissions() -> bool {
    #[cfg(target_os = "macos")]
    {
        use std::process::Command;
        let output = Command::new("osascript")
            .arg("-e")
            .arg("tell application \"System Events\" to get UI elements enabled")
            .output()
            .expect("Failed to execute osascript");
        
        String::from_utf8(output.stdout)
            .map(|s| s.trim() == "true")
            .unwrap_or(false)
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

#[tauri::command]
async fn copy_hardcoded(
    app: AppHandle,
    db_manager: State<'_, Arc<Mutex<DatabaseManager>>>,
    queue_sender: State<'_, async_channel::Sender<QueueOperation>>,
    provider_registry: State<'_, Arc<Mutex<DefaultProviderRegistry>>>,
) -> Result<(), String> {
    // Check accessibility permissions
    if !check_accessibility_permissions() {
        return Err("Accessibility permissions are required for keyboard simulation. Please enable them in System Settings > Privacy & Security > Accessibility.".to_string());
    }

    let mut enigo = Enigo::new(&Settings::default()).map_err(|e| format!("enigo init failed: {}", e))?;

    #[cfg(target_os = "macos")]
    {
        enigo.key(Key::Meta, Press).map_err(|e| format!("key press failed: {}", e))?;
        enigo.key(Key::Unicode('c'), Click).map_err(|e| format!("key click failed: {}", e))?;
        enigo.key(Key::Meta, Release).map_err(|e| format!("key release failed: {}", e))?;
        println!("copy_hardcoded done");
    }
    #[cfg(not(target_os = "macos"))]
    {
        enigo.key(Key::Control, Press).map_err(|e| format!("key press failed: {}", e))?;
        enigo.key(Key::Unicode('c'), Click).map_err(|e| format!("key click failed: {}", e))?;
        enigo.key(Key::Control, Release).map_err(|e| format!("key release failed: {}", e))?;
    }

    // Give time for the copy operation to complete
    tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;

    // Capture context after copy operation
    if let Err(e) = capture_copy_context(app.clone(), db_manager.clone(), queue_sender, provider_registry).await {
        eprintln!("Failed to capture copy context: {}", e);
        // Don't fail the copy operation if context capture fails
    }

    // Log the copy action
    let clipboard_content = app.clipboard().read_text().unwrap_or_default();
    let user_id = {
        let db = db_manager.lock().await;
        db.get_metadata("current_user_id").await.unwrap_or_default()
    };

    let action = ActionLog {
        id: uuid::Uuid::new_v4().to_string(),
        action_type: "copy".to_string(),
        content: Some(clipboard_content),
        timestamp: chrono::Utc::now(),
        app_context: None,
        user_id,
        metadata: None,
    };

    if let Err(e) = {
        let db = db_manager.lock().await;
        db.log_action(&action).await
    } {
        eprintln!("Failed to log copy action: {}", e);
    }

    Ok(())
}

// Simplified version of capture_copy_context that takes direct values instead of State wrappers
async fn capture_copy_context_simple(
    app: AppHandle,
    db_manager: Arc<Mutex<DatabaseManager>>,
    queue_sender: async_channel::Sender<QueueOperation>,
    provider_registry: Arc<Mutex<DefaultProviderRegistry>>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Get clipboard content
    let clipboard_content = app.clipboard().read_text()
        .unwrap_or_else(|_| String::new());

    // Take screenshot using provider
    let screenshot_path = {
        let registry = provider_registry.lock().await;
        match registry.get_default_screenshot_provider() {
            Some(screenshot_provider) => {
                match screenshot_provider.capture_screen(None).await {
                    Ok(screenshot) => Some(screenshot.path.to_string_lossy().to_string()),
                    Err(e) => {
                        eprintln!("Failed to take screenshot: {}", e);
                        None
                    }
                }
            }
            None => {
                eprintln!("No screenshot provider available");
                None
            }
        }
    };

    // Create context record
    let context = CopyContext {
        id: uuid::Uuid::new_v4().to_string(),
        timestamp: chrono::Utc::now(),
        content_text: clipboard_content,
        content_type: "text".to_string(), // Could be enhanced to detect type
        screenshot_path,
        app_context: None, // Could be enhanced to detect active app
        embedding: None, // Will be generated by queue processor
    };

    // Save to database
    {
        let db = db_manager.lock().await;
        db.add_copy_context(&context).await?;
    }

    // Queue for processing
    queue_sender.send(QueueOperation::GenerateEmbedding(context.id.clone())).await?;
    queue_sender.send(QueueOperation::AnalyzeContext(context.id)).await?;

    println!("Copy context captured and queued for processing");
    Ok(())
}

async fn capture_copy_context(
    app: AppHandle,
    db_manager: State<'_, Arc<Mutex<DatabaseManager>>>,
    queue_sender: State<'_, async_channel::Sender<QueueOperation>>,
    provider_registry: State<'_, Arc<Mutex<DefaultProviderRegistry>>>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Get clipboard content
    let clipboard_content = app.clipboard().read_text()
        .unwrap_or_else(|_| String::new());

    // Take screenshot using provider
    let screenshot_path = {
        let registry = provider_registry.lock().await;
        match registry.get_default_screenshot_provider() {
            Some(screenshot_provider) => {
                match screenshot_provider.capture_screen(None).await {
                    Ok(screenshot) => Some(screenshot.path.to_string_lossy().to_string()),
                    Err(e) => {
                        eprintln!("Failed to take screenshot: {}", e);
                        None
                    }
                }
            }
            None => {
                eprintln!("No screenshot provider available");
                None
            }
        }
    };

    // Create context record
    let context = CopyContext {
        id: uuid::Uuid::new_v4().to_string(),
        timestamp: chrono::Utc::now(),
        content_text: clipboard_content,
        content_type: "text".to_string(), // Could be enhanced to detect type
        screenshot_path,
        app_context: None, // Could be enhanced to detect active app
        embedding: None, // Will be generated by queue processor
    };

    // Save to database
    {
        let db = db_manager.lock().await;
        db.add_copy_context(&context).await?;
    }

    // Queue for processing
    queue_sender.send(QueueOperation::GenerateEmbedding(context.id.clone())).await?;
    queue_sender.send(QueueOperation::AnalyzeContext(context.id)).await?;

    println!("Copy context captured and queued for processing");
    Ok(())
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn take_screenshot() -> Result<PathBuf, Box<dyn std::error::Error>> {
    // Check and request screen capture permissions
    if !preflight_access() {
        println!("Requesting screen capture permissions...");
        if !request_access() {
            return Err("Screen capture permission denied".into());
        }
    }

    let temp_dir = std::env::temp_dir().join("crail_screenshots");
    std::fs::create_dir_all(&temp_dir)?;
    let ts = chrono::Local::now().format("%Y%m%d_%H%M%S");

    // detect only the current monitor
    if let Some(mon) = monitor_under_cursor() {
        let image = mon.capture_image()?;
        let filename = format!("screenshot_{}_monitor.png", ts);
        let path = temp_dir.join(filename);
        image.save(&path)?;
        println!(
            "Captured monitor at {}×{} (+{}+{})",
            mon.width(),
            mon.height(),
            mon.x(),
            mon.y()
        );
        Ok(path)
    } else {
        Err("Could not determine monitor under cursor".into())
    }
}

#[cfg(target_os = "macos")]
fn get_cursor_position() -> (f64, f64) {
    let event = CGEvent::new(
        core_graphics::event_source::CGEventSource::new(
            core_graphics::event_source::CGEventSourceStateID::HIDSystemState,
        )
        .unwrap(),
    )
    .expect("failed to create CGEvent");
    let loc = event.location();
    (loc.x, loc.y)
}

#[cfg(not(target_os = "macos"))]
fn get_cursor_position() -> (f64, f64) {
    (0.0, 0.0) // Stub for non-macOS platforms
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn monitor_under_cursor() -> Option<Monitor> {
    let (cx, cy) = get_cursor_position();
    for mon in Monitor::all().ok()? {
        let mx = mon.x() as f64;
        let my = mon.y() as f64;
        let mw = mon.width() as f64;
        let mh = mon.height() as f64;
        if cx >= mx && cx < mx + mw && cy >= my && cy < my + mh {
            return Some(mon);
        }
    }
    None
}

#[cfg(any(target_os = "android", target_os = "ios"))]
fn monitor_under_cursor() -> Option<()> {
    None // No monitor concept on mobile
}

#[cfg(any(target_os = "android", target_os = "ios"))]
fn take_screenshot() -> Result<PathBuf, Box<dyn std::error::Error>> {
    Err("Screenshot not supported on mobile platforms".into())
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn calculate_window_position(
    monitor: &Monitor,
    window_width: f64,
    window_height: f64,
) -> (f64, f64) {
    // Get the monitor's global position and dimensions
    let mx = monitor.x() as f64;
    let my = monitor.y() as f64;
    let mw = monitor.width() as f64; 
    let mh = monitor.height() as f64;
    let scale_factor = monitor.scale_factor() as f64;

    println!("Monitor name: {}", monitor.name());

    let x = (mx + (mw - window_width) / 2.0)*scale_factor;
    let y = (my + (mh - window_height) / 2.0)*scale_factor;

    println!("Monitor position: x={}, y={}, width={}, height={}", mx, my, mw, mh);
    println!("Scale factor: {}", scale_factor);
    println!("Calculated window position: x={}, y={}", x, y);

    (x, y)
}

#[cfg(any(target_os = "android", target_os = "ios"))]
fn calculate_window_position(
    _monitor: &(),
    _window_width: f64,
    _window_height: f64,
) -> (f64, f64) {
    (0.0, 0.0) // Stub for mobile platforms
}

pub fn run() {
    let rt = tokio::runtime::Runtime::new().expect("Failed to create Tokio runtime");

    // Initialize config manager
    let config_manager = Arc::new(Mutex::new(
        ConfigManager::new().expect("Failed to initialize config manager")
    ));

    // Initialize provider registry
    let provider_registry = rt.block_on(async {
        let mut registry = DefaultProviderRegistry::with_defaults();

        // Configure AI providers based on user config
        let manager = config_manager.lock().await;
        if let Ok(ai_config) = manager.get_effective_ai_config() {
            if !ai_config.api_key.is_empty() {
                match ai_config.provider {
                    AIProvider::OpenAI => {
                        registry.register_openai_provider(ai_config.api_key, ai_config.model);
                    }
                    AIProvider::Anthropic => {
                        registry.register_anthropic_provider(ai_config.api_key, ai_config.model);
                    }
                    _ => {} // Local provider already included in defaults
                }
            }
        }

        Arc::new(Mutex::new(registry))
    });

    // Initialize database manager
    let db_manager = rt.block_on(async {
        let config_dir = {
            let manager = config_manager.lock().await;
            println!("Using config directory from manager: {:?}", manager.config_dir);
            manager.config_dir.clone()
        };
        println!("About to initialize database with config_dir: {:?}", config_dir);
        Arc::new(Mutex::new(
            DatabaseManager::new(&config_dir).await.expect("Failed to initialize database")
        ))
    });

    // Initialize queue manager
    let queue_manager = Arc::new(Mutex::new(
        QueueManager::new(db_manager.clone(), config_manager.clone())
    ));

    let queue_sender = {
        let queue_manager_clone = queue_manager.clone();
        rt.block_on(async move {
            let manager = queue_manager_clone.lock().await;
            manager.get_sender()
        })
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_screenshots::init())
        .plugin(tauri_plugin_opener::init())
        .manage(config_manager.clone())
        .manage(provider_registry.clone())
        .manage(db_manager.clone())
        .manage(queue_manager)
        .manage(queue_sender.clone())
        .invoke_handler(tauri::generate_handler![
            greet,
            handle_command,
            paste_hardcoded,
            copy_hardcoded,
            get_ai_config,
            update_ai_config,
            test_ai_connection,
            get_app_info,
            get_paste_suggestion,
            get_context_history,
            get_recent_actions,
            refresh_recent_actions,
            get_prompt_templates,
            apply_prompt_template,
            paste_suggested_content,
            bootstrap_app,
            login_user,
            logout_user,
            check_for_updates,
            log_user_action,
            get_action_logs
        ])
        .setup(move |app| {
            // Run database migrations
            let db_manager: tauri::State<Arc<Mutex<DatabaseManager>>> = app.state();
            let db_manager_clone = db_manager.inner().clone();

            tauri::async_runtime::spawn(async move {
                let migration_manager = MigrationManager::new();
                let db = db_manager_clone.lock().await;
                if let Err(e) = migration_manager.run_migrations(&*db).await {
                    eprintln!("⚠️ Migration failed: {}", e);
                } else {
                    println!("✅ Database migrations completed successfully");
                }
            });

            // Check for updates on startup
            let db_manager_for_updates = db_manager.inner().clone();
            let app_handle_for_updates = app.handle().clone();

            tauri::async_runtime::spawn(async move {
                // Wait a bit for app to be fully initialized
                tokio::time::sleep(tokio::time::Duration::from_secs(5)).await;

                let db = db_manager_for_updates.lock().await;

                // Check last update check time
                let last_check = db.get_metadata("last_update_check").await.unwrap_or_default();
                let now = chrono::Utc::now().timestamp();

                // Only check for updates once per day
                if let Some(last_check_str) = last_check {
                    if let Ok(last_check_time) = last_check_str.parse::<i64>() {
                        if now - last_check_time < 86400 { // 24 hours
                            return;
                        }
                    }
                }

                // Get API configuration
                let api_url = db.get_metadata("api_bootstrap_url").await
                    .unwrap_or_default()
                    .unwrap_or_else(|| "https://api.crail.dev".to_string());

                let api_key = db.get_metadata("api_key").await.unwrap_or_default();
                let current_version = env!("CARGO_PKG_VERSION");

                if let Ok(client) = ApiClient::new(api_url, api_key) {
                    match client.check_for_updates(current_version).await {
                        Ok(true) => {
                            println!("🔄 Update available! Prompting user...");

                            // Show update notification in the main window
                            if let Some(main_window) = app_handle_for_updates.get_webview_window("main") {
                                let _ = main_window.emit("update-available", true);
                            }
                        }
                        Ok(false) => {
                            println!("✅ App is up to date");
                        }
                        Err(e) => {
                            eprintln!("⚠️ Update check failed: {}", e);
                        }
                    }
                }

                // Update last check time
                if let Err(e) = db.set_metadata("last_update_check", &now.to_string()).await {
                    eprintln!("Failed to update last check time: {}", e);
                }
            });

            // Start the queue manager using Tauri's runtime
            let queue_manager: tauri::State<Arc<Mutex<QueueManager>>> = app.state();
            let queue_manager_clone = queue_manager.inner().clone();
            let app_handle = app.handle().clone();

            tauri::async_runtime::spawn(async move {
                let manager = queue_manager_clone.lock().await;
                manager.start().await;
            });

            // Create the Siri-like bar window
            let webview_url = tauri::WebviewUrl::App("toolbar.html".into());

            // Log the webview_url
            println!("Webview URL: {:?}", webview_url);

            let window_w = 500.0;
            let window_h = 60.0;

            let siri_window = tauri::WebviewWindowBuilder::new(
                app,
                "toolbar",
                webview_url
            )
            .title("HeyMate")
            .decorations(false)
            .always_on_top(true)
            .visible(false)
            .inner_size(window_w, window_h)
            .build()?;

            // Create the main window with minimum size constraints
            let main_window = tauri::WebviewWindowBuilder::new(
                app,
                "main",
                tauri::WebviewUrl::App("index.html".into())
            )
            .title("HeyMate - Intelligent Clipboard")
            .visible(true)
            .center()
            .inner_size(1280.0, 800.0)
            .min_inner_size(1000.0, 650.0)
            .resizable(true)
            .build()?;

            // Function to update window position
            let update_window_position = {
                let window_w = window_w;
                let window_h = window_h;
                move |window: &tauri::WebviewWindow| {
                    if let Some(mon) = monitor_under_cursor() {
                        let (pos_x, pos_y) = calculate_window_position(&mon, window_w, window_h);
                        println!("Moving window to position: ({}, {})", pos_x, pos_y);
                        if let Err(e) = window.set_position(tauri::Position::Physical(tauri::PhysicalPosition { x: pos_x as i32, y: pos_y as i32 })) {
                            println!("Failed to set window position: {}", e);
                        }
                    }
                }
            };

            #[cfg(desktop)]
            {
                use tauri_plugin_global_shortcut::{
                    Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState,
                };
                // Option-C shortcut
                let option_c_shortcut = Shortcut::new(Some(Modifiers::ALT), Code::KeyC);
                // Option-V shortcuts
                let option_v_shortcut = Shortcut::new(Some(Modifiers::ALT), Code::KeyV);
                // Test shortcut (Ctrl+Shift+T) to verify global shortcuts work at all
                let test_shortcut = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyT);
                let v_press_time = Arc::new(std::sync::Mutex::new(None::<Instant>));
                const LONG_PRESS_DURATION: Duration = Duration::from_millis(500);

                let v_press_time_clone = Arc::clone(&v_press_time);
                let siri_window_clone = siri_window.clone();
                let app_handle = app.handle().clone();

                // Get state for global shortcuts
                let db_manager: tauri::State<Arc<Mutex<DatabaseManager>>> = app.state();
                let db_manager = db_manager.inner().clone();
                let queue_sender = queue_sender.clone();
                let provider_registry = provider_registry.clone();
                app.handle().plugin(
                    tauri_plugin_global_shortcut::Builder::new()
                        .with_handler(move |_app: &tauri::AppHandle, shortcut: &Shortcut, event: tauri_plugin_global_shortcut::ShortcutEvent| {
                            if shortcut == &test_shortcut {
                                println!("🧪 TEST SHORTCUT TRIGGERED! Global shortcuts are working!");
                            } else if shortcut == &option_c_shortcut {
                                match event.state() {
                                    ShortcutState::Pressed => {
                                        println!("Option-C Pressed!");
                                        // Call the copy_hardcoded function which properly handles the copy operation
                                        // and saves the context to the database
                                        let app_handle = app_handle.clone();
                                        let db_manager_clone = db_manager.clone();
                                        let queue_sender_clone = queue_sender.clone();
                                        let provider_registry_clone = provider_registry.clone();
                                        
                                        tauri::async_runtime::spawn(async move {
                                            // First simulate the copy operation
                                            let mut enigo = Enigo::new(&Settings::default()).map_err(|e| format!("enigo init failed: {}", e)).unwrap();
                                            
                                            #[cfg(target_os = "macos")]
                                            {
                                                enigo.key(Key::Meta, Press).map_err(|e| format!("key press failed: {}", e)).unwrap();
                                                enigo.key(Key::Unicode('c'), Click).map_err(|e| format!("key click failed: {}", e)).unwrap();
                                                enigo.key(Key::Meta, Release).map_err(|e| format!("key release failed: {}", e)).unwrap();
                                                println!("copy_hardcoded done");
                                            }
                                            #[cfg(not(target_os = "macos"))]
                                            {
                                                enigo.key(Key::Control, Press).map_err(|e| format!("key press failed: {}", e)).unwrap();
                                                enigo.key(Key::Unicode('c'), Click).map_err(|e| format!("key click failed: {}", e)).unwrap();
                                                enigo.key(Key::Control, Release).map_err(|e| format!("key release failed: {}", e)).unwrap();
                                            }

                                            // Give time for the copy operation to complete
                                            tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;

                                            // Then capture the context
                                            if let Err(e) = capture_copy_context_simple(
                                                app_handle,
                                                db_manager_clone,
                                                queue_sender_clone,
                                                provider_registry_clone,
                                            ).await {
                                                eprintln!("Failed to capture copy context: {}", e);
                                            }
                                        });
                                    }
                                    ShortcutState::Released => {
                                        println!("Option-C Released!");
                                    }
                                }
                            } else if shortcut == &option_v_shortcut {
                                match event.state() {
                                    ShortcutState::Pressed => {
                                        *v_press_time_clone.lock().unwrap() = Some(Instant::now());
                                        println!("Option-V Pressed!");
                                    }
                                    ShortcutState::Released => {
                                        if let Some(press_time) =
                                            *v_press_time_clone.lock().unwrap()
                                        {
                                            let duration = press_time.elapsed();
                                            println!("Option-V Released! Duration: {:?}ms", duration.as_millis());
                                            if duration >= LONG_PRESS_DURATION {
                                                println!("Option-V Long Press Released! ({:?}ms)", duration.as_millis());
                                                // Update window position before showing
                                                update_window_position(&siri_window_clone);
                                                // Show the Siri-like bar
                                                if let Err(e) = siri_window_clone.show() {
                                                    println!("Failed to show window: {}", e);
                                                }
                                                if let Err(e) = siri_window_clone.set_focus() {
                                                    println!("Failed to set focus: {}", e);
                                                }
                                                // Trigger the paste event with proper logging
                                                let app_handle_paste = app_handle.clone();
                                                let db_manager_paste = db_manager.clone();
                                                tauri::async_runtime::spawn(async move {
                                                    // Perform paste operation with logging
                                                    let content = "🚀 Hello from HeyMate! 🚀".to_string();

                                                    // Write to clipboard
                                                    if let Err(e) = app_handle_paste.clipboard().write_text(content.clone()) {
                                                        eprintln!("Failed to write to clipboard: {}", e);
                                                        return;
                                                    }

                                                    // Simulate Ctrl+V / Cmd+V
                                                    use enigo::{Direction::{Click, Press, Release}, Enigo, Key, Keyboard, Settings};
                                                    if let Ok(mut enigo) = Enigo::new(&Settings::default()) {
                                                        #[cfg(target_os = "macos")]
                                                        {
                                                            let _ = enigo.key(Key::Meta, Press);
                                                            let _ = enigo.key(Key::Unicode('v'), Click);
                                                            let _ = enigo.key(Key::Meta, Release);
                                                        }
                                                        #[cfg(not(target_os = "macos"))]
                                                        {
                                                            let _ = enigo.key(Key::Control, Press);
                                                            let _ = enigo.key(Key::Unicode('v'), Click);
                                                            let _ = enigo.key(Key::Control, Release);
                                                        }
                                                    }

                                                    // Log the paste action to database
                                                    let user_id = {
                                                        let db = db_manager_paste.lock().await;
                                                        db.get_metadata("current_user_id").await.unwrap_or_default()
                                                    };

                                                    let action = ActionLog {
                                                        id: uuid::Uuid::new_v4().to_string(),
                                                        action_type: "paste".to_string(),
                                                        content: Some(content),
                                                        timestamp: chrono::Utc::now(),
                                                        app_context: None,
                                                        user_id,
                                                        metadata: None,
                                                    };

                                                    if let Err(e) = {
                                                        let db = db_manager_paste.lock().await;
                                                        db.log_action(&action).await
                                                    } {
                                                        eprintln!("Failed to log paste action: {}", e);
                                                    } else {
                                                        println!("✅ Paste action logged to database");
                                                    }
                                                });
                                            } else {
                                                println!("Option-V Short Press Released! ({:?}ms)", duration.as_millis());
                                                // Trigger the paste event with proper logging
                                                let app_handle_paste = app_handle.clone();
                                                let db_manager_paste = db_manager.clone();
                                                tauri::async_runtime::spawn(async move {
                                                    // Perform paste operation with logging
                                                    let content = "🚀 Hello from HeyMate! 🚀".to_string();

                                                    // Write to clipboard
                                                    if let Err(e) = app_handle_paste.clipboard().write_text(content.clone()) {
                                                        eprintln!("Failed to write to clipboard: {}", e);
                                                        return;
                                                    }

                                                    // Simulate Ctrl+V / Cmd+V
                                                    use enigo::{Direction::{Click, Press, Release}, Enigo, Key, Keyboard, Settings};
                                                    if let Ok(mut enigo) = Enigo::new(&Settings::default()) {
                                                        #[cfg(target_os = "macos")]
                                                        {
                                                            let _ = enigo.key(Key::Meta, Press);
                                                            let _ = enigo.key(Key::Unicode('v'), Click);
                                                            let _ = enigo.key(Key::Meta, Release);
                                                        }
                                                        #[cfg(not(target_os = "macos"))]
                                                        {
                                                            let _ = enigo.key(Key::Control, Press);
                                                            let _ = enigo.key(Key::Unicode('v'), Click);
                                                            let _ = enigo.key(Key::Control, Release);
                                                        }
                                                    }

                                                    // Log the paste action to database
                                                    let user_id = {
                                                        let db = db_manager_paste.lock().await;
                                                        db.get_metadata("current_user_id").await.unwrap_or_default()
                                                    };

                                                    let action = ActionLog {
                                                        id: uuid::Uuid::new_v4().to_string(),
                                                        action_type: "paste".to_string(),
                                                        content: Some(content),
                                                        timestamp: chrono::Utc::now(),
                                                        app_context: None,
                                                        user_id,
                                                        metadata: None,
                                                    };

                                                    if let Err(e) = {
                                                        let db = db_manager_paste.lock().await;
                                                        db.log_action(&action).await
                                                    } {
                                                        eprintln!("Failed to log paste action: {}", e);
                                                    } else {
                                                        println!("✅ Paste action logged to database");
                                                    }
                                                });
                                            }
                                        } else {
                                            println!("Option-V Released but no press time recorded!");
                                        }
                                        *v_press_time_clone.lock().unwrap() = None;
                                    }
                                }
                            }
                        })
                        .build(),
                )?;

                println!("🔧 Registering global shortcuts...");
                
                match app.global_shortcut().register(option_c_shortcut) {
                    Ok(_) => println!("✅ Alt+C shortcut registered successfully"),
                    Err(e) => println!("❌ Failed to register Alt+C shortcut: {}", e),
                }
                
                match app.global_shortcut().register(option_v_shortcut) {
                    Ok(_) => println!("✅ Alt+V shortcut registered successfully"),
                    Err(e) => println!("❌ Failed to register Alt+V shortcut: {}", e),
                }
                
                match app.global_shortcut().register(test_shortcut) {
                    Ok(_) => println!("✅ Test shortcut (Ctrl+Shift+T) registered successfully"),
                    Err(e) => println!("❌ Failed to register test shortcut: {}", e),
                }
                
                println!("🎯 Global shortcuts registration completed");
                println!("🧪 Try pressing Ctrl+Shift+T to test if global shortcuts work");
            }

            // Create the menu
            let menu = MenuBuilder::new(app)
                .text("show", "Show")
                .text("quit", "Quit")
                .build()?;

            // Create the tray icon
            let tray = TrayIconBuilder::new()
                .menu(&menu)
                .icon(app.default_window_icon().unwrap().clone())
                .show_menu_on_left_click(true)
                .on_menu_event(|app, event| {
                    match event.id().0.as_str() {
                        "show" => {
                            if let Some(window) = app.get_webview_window("main") {
                                println!("Showing existing window");
                                if let Err(e) = window.unminimize() {
                                    println!("Failed to unminimize window: {}", e);
                                }
                                if let Err(e) = window.show() {
                                    println!("Failed to show window: {}", e);
                                }
                                if let Err(e) = window.set_focus() {
                                    println!("Failed to set focus: {}", e);
                                }
                            } else {
                                println!("Creating new window");
                                let window = tauri::WebviewWindowBuilder::new(
                                    app,
                                    "main",
                                    tauri::WebviewUrl::App("index.html".into())
                                )
                                .title("HeyMate")
                                .visible(true)
                                .maximized(true)
                                .inner_size(800.0, 600.0)
                                .build()
                                .expect("Failed to create window");
                                
                                if let Err(e) = window.set_focus() {
                                    println!("Failed to set focus on new window: {}", e);
                                }
                            }
                        }
                        "quit" => {
                            app.exit(0);
                        }
                        _ => {}
                    }
                })
                .build(app)?;

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
