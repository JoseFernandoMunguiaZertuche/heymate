use reqwest::{Client, ClientBuilder};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tokio::time::timeout;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BootstrapResponse {
    pub version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub update_url: Option<String>,
    pub features: Vec<String>,
    pub config: serde_json::Value,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
    pub device_info: Option<DeviceInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub platform: String,
    pub version: String,
    pub device_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginResponse {
    pub success: bool,
    pub token: Option<String>,
    pub user: Option<UserInfo>,
    pub message: Option<String>,
    pub expires_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserInfo {
    pub id: String,
    pub username: String,
    pub email: Option<String>,
    pub subscription_level: Option<String>,
    pub features: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogoutRequest {
    pub token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiResponse<T> {
    pub success: bool,
    pub data: Option<T>,
    pub error: Option<String>,
    pub message: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("Network error: {0}")]
    Network(#[from] reqwest::Error),
    #[error("Timeout error")]
    Timeout,
    #[error("Authentication failed: {0}")]
    Auth(String),
    #[error("Server error: {0}")]
    Server(String),
    #[error("Parsing error: {0}")]
    Parse(String),
}

pub struct ApiClient {
    client: Client,
    base_url: String,
    api_key: Option<String>,
    timeout_duration: Duration,
}

impl ApiClient {
    pub fn new(base_url: String, api_key: Option<String>) -> Result<Self, ApiError> {
        let client = ClientBuilder::new()
            .timeout(Duration::from_secs(30))
            .user_agent("HeyMate/0.1.0")
            .build()?;

        Ok(Self {
            client,
            base_url,
            api_key,
            timeout_duration: Duration::from_secs(30),
        })
    }

    pub fn set_timeout(&mut self, timeout_secs: u64) {
        self.timeout_duration = Duration::from_secs(timeout_secs);
    }

    pub fn set_api_key(&mut self, api_key: Option<String>) {
        self.api_key = api_key;
    }

    pub async fn bootstrap(&self, current_version: &str) -> Result<BootstrapResponse, ApiError> {
        let url = format!("{}/bootstrap", self.base_url);

        let mut request = self.client
            .get(&url)
            .query(&[("version", current_version)]);

        if let Some(api_key) = &self.api_key {
            request = request.header("Authorization", format!("Bearer {}", api_key));
        }

        let response = timeout(self.timeout_duration, request.send())
            .await
            .map_err(|_| ApiError::Timeout)?
            .map_err(ApiError::Network)?;

        if !response.status().is_success() {
            return Err(ApiError::Server(format!("HTTP {}", response.status())));
        }

        let bootstrap_response: BootstrapResponse = response
            .json()
            .await
            .map_err(|e| ApiError::Parse(e.to_string()))?;

        println!("📡 Bootstrap response: version={}, update_available={}",
                bootstrap_response.version, bootstrap_response.update_available);

        Ok(bootstrap_response)
    }

    pub async fn login(&self, username: &str, password: &str) -> Result<LoginResponse, ApiError> {
        let url = format!("{}/auth/login", self.base_url);

        let device_info = DeviceInfo {
            platform: std::env::consts::OS.to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            device_id: self.get_device_id(),
        };

        let login_request = LoginRequest {
            username: username.to_string(),
            password: password.to_string(),
            device_info: Some(device_info),
        };

        let response = timeout(
            self.timeout_duration,
            self.client
                .post(&url)
                .json(&login_request)
                .send()
        )
        .await
        .map_err(|_| ApiError::Timeout)?
        .map_err(ApiError::Network)?;

        if !response.status().is_success() {
            let error_text = response.text().await.unwrap_or_default();
            return Err(ApiError::Auth(format!("Login failed: {}", error_text)));
        }

        let login_response: LoginResponse = response
            .json()
            .await
            .map_err(|e| ApiError::Parse(e.to_string()))?;

        if !login_response.success {
            return Err(ApiError::Auth(
                login_response.message.unwrap_or("Login failed".to_string())
            ));
        }

        println!("✅ Login successful for user: {}", username);

        Ok(login_response)
    }

    pub async fn logout(&self, token: &str) -> Result<(), ApiError> {
        let url = format!("{}/auth/logout", self.base_url);

        let logout_request = LogoutRequest {
            token: token.to_string(),
        };

        let response = timeout(
            self.timeout_duration,
            self.client
                .post(&url)
                .header("Authorization", format!("Bearer {}", token))
                .json(&logout_request)
                .send()
        )
        .await
        .map_err(|_| ApiError::Timeout)?
        .map_err(ApiError::Network)?;

        if !response.status().is_success() {
            let error_text = response.text().await.unwrap_or_default();
            return Err(ApiError::Server(format!("Logout failed: {}", error_text)));
        }

        println!("✅ Logout successful");

        Ok(())
    }

    pub async fn validate_token(&self, token: &str) -> Result<UserInfo, ApiError> {
        let url = format!("{}/auth/validate", self.base_url);

        let response = timeout(
            self.timeout_duration,
            self.client
                .get(&url)
                .header("Authorization", format!("Bearer {}", token))
                .send()
        )
        .await
        .map_err(|_| ApiError::Timeout)?
        .map_err(ApiError::Network)?;

        if response.status().as_u16() == 401 {
            return Err(ApiError::Auth("Token expired or invalid".to_string()));
        }

        if !response.status().is_success() {
            return Err(ApiError::Server(format!("HTTP {}", response.status())));
        }

        let api_response: ApiResponse<UserInfo> = response
            .json()
            .await
            .map_err(|e| ApiError::Parse(e.to_string()))?;

        if !api_response.success {
            return Err(ApiError::Auth(
                api_response.error.unwrap_or("Token validation failed".to_string())
            ));
        }

        api_response.data.ok_or_else(|| ApiError::Parse("No user data in response".to_string()))
    }

    fn get_device_id(&self) -> String {
        // Generate a consistent device ID based on system information
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};

        let mut hasher = DefaultHasher::new();

        // Use system information to create a consistent device ID
        std::env::consts::OS.hash(&mut hasher);
        if let Ok(hostname) = hostname::get() {
            hostname.hash(&mut hasher);
        }

        format!("{:x}", hasher.finish())
    }

    pub async fn check_for_updates(&self, current_version: &str) -> Result<bool, ApiError> {
        let bootstrap = self.bootstrap(current_version).await?;
        Ok(bootstrap.update_available)
    }

    pub async fn get_update_info(&self, current_version: &str) -> Result<Option<String>, ApiError> {
        let bootstrap = self.bootstrap(current_version).await?;
        if bootstrap.update_available {
            Ok(bootstrap.update_url)
        } else {
            Ok(None)
        }
    }
}
