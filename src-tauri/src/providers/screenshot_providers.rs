use super::traits::{ScreenshotProvider, ScreenshotInfo, ScreenshotOptions, ProviderError, ProviderResult};
use async_trait::async_trait;
use std::path::PathBuf;

#[cfg(not(any(target_os = "android", target_os = "ios")))]
use xcap::Monitor;

#[derive(Debug, Clone)]
pub struct XCapScreenshotProvider {
    temp_dir: PathBuf,
}

#[derive(Debug, Clone)]
pub struct MockScreenshotProvider {
    temp_dir: PathBuf,
    should_fail: bool,
}

impl XCapScreenshotProvider {
    pub fn new(temp_dir: PathBuf) -> Self {
        Self { temp_dir }
    }

    fn get_temp_path(&self, format: &str) -> PathBuf {
        let timestamp = chrono::Utc::now().format("%Y%m%d_%H%M%S_%3f");
        self.temp_dir.join(format!("screenshot_{}.{}", timestamp, format))
    }

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    fn get_monitor_under_cursor() -> Option<Monitor> {
        // Get cursor position using core graphics (macOS specific)
        #[cfg(target_os = "macos")]
        {
            use core_graphics::event::{CGEvent, CGEventSource, CGEventSourceStateID};

            if let Ok(event_source) = CGEventSource::new(CGEventSourceStateID::HIDSystemState) {
                if let Ok(event) = CGEvent::new(event_source) {
                    let location = event.location();
                    let (cx, cy) = (location.x, location.y);

                    if let Ok(monitors) = Monitor::all() {
                        for monitor in monitors {
                            let mx = monitor.x() as f64;
                            let my = monitor.y() as f64;
                            let mw = monitor.width() as f64;
                            let mh = monitor.height() as f64;

                            if cx >= mx && cx < mx + mw && cy >= my && cy < my + mh {
                                return Some(monitor);
                            }
                        }
                    }
                }
            }
        }

        // Fallback: get primary monitor
        Monitor::all().ok()?.into_iter().next()
    }

    #[cfg(any(target_os = "android", target_os = "ios"))]
    fn get_monitor_under_cursor() -> Option<Monitor> {
        // Mobile platforms don't support traditional screen capture
        None
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[async_trait]
impl ScreenshotProvider for XCapScreenshotProvider {
    async fn capture_screen(&self, options: Option<ScreenshotOptions>) -> ProviderResult<ScreenshotInfo> {
        let format = options
            .as_ref()
            .and_then(|o| o.format.as_ref())
            .unwrap_or(&"png".to_string())
            .clone();

        // Ensure temp directory exists
        std::fs::create_dir_all(&self.temp_dir)?;

        let monitor = if let Some(monitor_id) = options.as_ref().and_then(|o| o.monitor_id.as_ref()) {
            Monitor::all()
                .map_err(|e| ProviderError::Processing(format!("Failed to get monitors: {}", e)))?
                .into_iter()
                .find(|m| m.id().to_string() == *monitor_id)
                .ok_or_else(|| ProviderError::Configuration(format!("Monitor {} not found", monitor_id)))?
        } else {
            Self::get_monitor_under_cursor()
                .ok_or_else(|| ProviderError::Processing("No monitor found".to_string()))?
        };

        let image = monitor
            .capture_image()
            .map_err(|e| ProviderError::Processing(format!("Failed to capture screen: {}", e)))?;

        let output_path = self.get_temp_path(&format);

        match format.as_str() {
            "png" => image.save(&output_path),
            "jpg" | "jpeg" => image.save(&output_path),
            _ => return Err(ProviderError::Configuration(format!("Unsupported format: {}", format))),
        }
        .map_err(|e| ProviderError::Processing(format!("Failed to save image: {}", e)))?;

        let metadata = std::fs::metadata(&output_path)?;
        let file_size = metadata.len();

        Ok(ScreenshotInfo {
            path: output_path,
            timestamp: chrono::Utc::now(),
            dimensions: (image.width(), image.height()),
            format,
            file_size,
        })
    }

    async fn capture_active_window(&self, options: Option<ScreenshotOptions>) -> ProviderResult<ScreenshotInfo> {
        // For now, fallback to screen capture
        // In a real implementation, you'd capture just the active window
        self.capture_screen(options).await
    }

    async fn capture_region(&self, x: u32, y: u32, width: u32, height: u32, options: Option<ScreenshotOptions>) -> ProviderResult<ScreenshotInfo> {
        let format = options
            .as_ref()
            .and_then(|o| o.format.as_ref())
            .unwrap_or(&"png".to_string())
            .clone();

        // Ensure temp directory exists
        std::fs::create_dir_all(&self.temp_dir)?;

        let monitor = Self::get_monitor_under_cursor()
            .ok_or_else(|| ProviderError::Processing("No monitor found".to_string()))?;

        let full_image = monitor
            .capture_image()
            .map_err(|e| ProviderError::Processing(format!("Failed to capture screen: {}", e)))?;

        // TODO: Fix crop functionality - image version conflict between xcap and image crates
        // For now, just capture the full screen
        let output_path = self.get_temp_path(&format);

        match format.as_str() {
            "png" => full_image.save(&output_path),
            "jpg" | "jpeg" => full_image.save(&output_path),
            _ => return Err(ProviderError::Configuration(format!("Unsupported format: {}", format))),
        }
        .map_err(|e| ProviderError::Processing(format!("Failed to save image: {}", e)))?;

        let metadata = std::fs::metadata(&output_path)?;
        let file_size = metadata.len();

        Ok(ScreenshotInfo {
            path: output_path,
            timestamp: chrono::Utc::now(),
            dimensions: (full_image.width(), full_image.height()),
            format,
            file_size,
        })
    }

    fn supported_formats(&self) -> Vec<String> {
        vec!["png".to_string(), "jpg".to_string(), "jpeg".to_string()]
    }

    fn provider_name(&self) -> &str {
        "xcap"
    }
}

// Mobile implementation that returns errors since mobile platforms don't support traditional screen capture
#[cfg(any(target_os = "android", target_os = "ios"))]
#[async_trait]
impl ScreenshotProvider for XCapScreenshotProvider {
    async fn capture_screen(&self, _options: Option<ScreenshotOptions>) -> ProviderResult<ScreenshotInfo> {
        Err(ProviderError::Configuration("Screen capture not supported on mobile platforms".to_string()))
    }

    async fn capture_active_window(&self, _options: Option<ScreenshotOptions>) -> ProviderResult<ScreenshotInfo> {
        Err(ProviderError::Configuration("Window capture not supported on mobile platforms".to_string()))
    }

    async fn capture_region(&self, _x: u32, _y: u32, _width: u32, _height: u32, _options: Option<ScreenshotOptions>) -> ProviderResult<ScreenshotInfo> {
        Err(ProviderError::Configuration("Region capture not supported on mobile platforms".to_string()))
    }

    fn supported_formats(&self) -> Vec<String> {
        vec![] // No formats supported on mobile
    }

    fn provider_name(&self) -> &str {
        "xcap-mobile"
    }
}

impl MockScreenshotProvider {
    pub fn new(temp_dir: PathBuf) -> Self {
        Self {
            temp_dir,
            should_fail: false,
        }
    }

    pub fn with_failure(mut self, should_fail: bool) -> Self {
        self.should_fail = should_fail;
        self
    }

    fn create_dummy_image(&self, width: u32, height: u32, format: &str) -> ProviderResult<PathBuf> {
        use image::{ImageBuffer, Rgb};

        std::fs::create_dir_all(&self.temp_dir)?;

        let timestamp = chrono::Utc::now().format("%Y%m%d_%H%M%S_%3f");
        let output_path = self.temp_dir.join(format!("mock_screenshot_{}.{}", timestamp, format));

        // Create a simple colored rectangle
        let img = ImageBuffer::from_fn(width, height, |x, y| {
            let r = ((x as f32 / width as f32) * 255.0) as u8;
            let g = ((y as f32 / height as f32) * 255.0) as u8;
            let b = 128;
            Rgb([r, g, b])
        });

        match format {
            "png" => img.save_with_format(&output_path, image::ImageFormat::Png),
            "jpg" | "jpeg" => img.save_with_format(&output_path, image::ImageFormat::Jpeg),
            _ => return Err(ProviderError::Configuration(format!("Unsupported format: {}", format))),
        }
        .map_err(|e| ProviderError::Processing(format!("Failed to save mock image: {}", e)))?;

        Ok(output_path)
    }
}

#[async_trait]
impl ScreenshotProvider for MockScreenshotProvider {
    async fn capture_screen(&self, options: Option<ScreenshotOptions>) -> ProviderResult<ScreenshotInfo> {
        if self.should_fail {
            return Err(ProviderError::Processing("Mock failure".to_string()));
        }

        let format = options
            .as_ref()
            .and_then(|o| o.format.as_ref())
            .unwrap_or(&"png".to_string())
            .clone();

        let output_path = self.create_dummy_image(1920, 1080, &format)?;
        let metadata = std::fs::metadata(&output_path)?;
        let file_size = metadata.len();

        Ok(ScreenshotInfo {
            path: output_path,
            timestamp: chrono::Utc::now(),
            dimensions: (1920, 1080),
            format,
            file_size,
        })
    }

    async fn capture_active_window(&self, options: Option<ScreenshotOptions>) -> ProviderResult<ScreenshotInfo> {
        if self.should_fail {
            return Err(ProviderError::Processing("Mock failure".to_string()));
        }

        let format = options
            .as_ref()
            .and_then(|o| o.format.as_ref())
            .unwrap_or(&"png".to_string())
            .clone();

        let output_path = self.create_dummy_image(800, 600, &format)?;
        let metadata = std::fs::metadata(&output_path)?;
        let file_size = metadata.len();

        Ok(ScreenshotInfo {
            path: output_path,
            timestamp: chrono::Utc::now(),
            dimensions: (800, 600),
            format,
            file_size,
        })
    }

    async fn capture_region(&self, _x: u32, _y: u32, width: u32, height: u32, options: Option<ScreenshotOptions>) -> ProviderResult<ScreenshotInfo> {
        if self.should_fail {
            return Err(ProviderError::Processing("Mock failure".to_string()));
        }

        let format = options
            .as_ref()
            .and_then(|o| o.format.as_ref())
            .unwrap_or(&"png".to_string())
            .clone();

        let output_path = self.create_dummy_image(width, height, &format)?;
        let metadata = std::fs::metadata(&output_path)?;
        let file_size = metadata.len();

        Ok(ScreenshotInfo {
            path: output_path,
            timestamp: chrono::Utc::now(),
            dimensions: (width, height),
            format,
            file_size,
        })
    }

    fn supported_formats(&self) -> Vec<String> {
        vec!["png".to_string(), "jpg".to_string(), "jpeg".to_string()]
    }

    fn provider_name(&self) -> &str {
        "mock"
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

    #[tokio::test]
    async fn test_mock_screenshot_provider_capture_screen() {
        let temp_dir = TempDir::new().unwrap();
        let provider = MockScreenshotProvider::new(temp_dir.path().to_path_buf());

        let result = provider.capture_screen(None).await;
        assert!(result.is_ok());

        let info = result.unwrap();
        assert_eq!(info.dimensions, (1920, 1080));
        assert_eq!(info.format, "png");
        assert!(info.path.exists());
        assert!(info.file_size > 0);
    }

    #[tokio::test]
    async fn test_mock_screenshot_provider_with_options() {
        let temp_dir = TempDir::new().unwrap();
        let provider = MockScreenshotProvider::new(temp_dir.path().to_path_buf());

        let options = ScreenshotOptions {
            format: Some("jpg".to_string()),
            quality: Some(80),
            monitor_id: None,
            region: None,
        };

        let result = provider.capture_screen(Some(options)).await;
        assert!(result.is_ok());

        let info = result.unwrap();
        assert_eq!(info.format, "jpg");
        assert!(info.path.extension().unwrap() == "jpg");
    }

    #[tokio::test]
    async fn test_mock_screenshot_provider_capture_region() {
        let temp_dir = TempDir::new().unwrap();
        let provider = MockScreenshotProvider::new(temp_dir.path().to_path_buf());

        let result = provider.capture_region(100, 100, 400, 300, None).await;
        assert!(result.is_ok());

        let info = result.unwrap();
        assert_eq!(info.dimensions, (400, 300));
    }

    #[tokio::test]
    async fn test_mock_screenshot_provider_failure() {
        let temp_dir = TempDir::new().unwrap();
        let provider = MockScreenshotProvider::new(temp_dir.path().to_path_buf())
            .with_failure(true);

        let result = provider.capture_screen(None).await;
        assert!(result.is_err());

        match result.unwrap_err() {
            ProviderError::Processing(msg) => assert_eq!(msg, "Mock failure"),
            _ => panic!("Expected Processing error"),
        }
    }

    #[test]
    fn test_screenshot_provider_supported_formats() {
        let temp_dir = TempDir::new().unwrap();
        let provider = MockScreenshotProvider::new(temp_dir.path().to_path_buf());

        let formats = provider.supported_formats();
        assert!(formats.contains(&"png".to_string()));
        assert!(formats.contains(&"jpg".to_string()));
        assert!(formats.contains(&"jpeg".to_string()));
    }

    #[test]
    fn test_screenshot_provider_name() {
        let temp_dir = TempDir::new().unwrap();
        let mock_provider = MockScreenshotProvider::new(temp_dir.path().to_path_buf());
        assert_eq!(mock_provider.provider_name(), "mock");

        let xcap_provider = XCapScreenshotProvider::new(temp_dir.path().to_path_buf());
        assert_eq!(xcap_provider.provider_name(), "xcap");
    }
}