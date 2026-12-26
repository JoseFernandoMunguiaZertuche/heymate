use serde::{Deserialize, Serialize};
use sqlx::{sqlite::SqlitePool, Row};
use std::path::PathBuf;
use uuid::Uuid;
use chrono::{DateTime, Utc};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CopyContext {
    pub id: String,
    pub timestamp: DateTime<Utc>,
    pub content_text: String,
    pub content_type: String, // "text", "image", "file", etc.
    pub screenshot_path: Option<String>,
    pub app_context: Option<String>, // Which app was active
    pub embedding: Option<Vec<f32>>, // Vector embedding for similarity search
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PasteSuggestion {
    pub content: String,
    pub confidence: f32,
    pub reasoning: String,
    pub template_used: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContextWindow {
    pub max_pairs: i32,
    pub max_minutes: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionLog {
    pub id: String,
    pub action_type: String, // "copy", "paste", "long_paste"
    pub content: Option<String>,
    pub timestamp: DateTime<Utc>,
    pub app_context: Option<String>,
    pub user_id: Option<String>,
    pub metadata: Option<String>, // JSON string
}

impl Default for ContextWindow {
    fn default() -> Self {
        Self {
            max_pairs: 10,
            max_minutes: 60,
        }
    }
}

pub struct DatabaseManager {
    pub(crate) pool: SqlitePool,
    db_path: PathBuf,
}

impl DatabaseManager {
    pub async fn new(config_dir: &PathBuf) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        // Ensure config directory exists
        match std::fs::create_dir_all(config_dir) {
            Ok(_) => println!("Created config directory: {:?}", config_dir),
            Err(e) => {
                eprintln!("Failed to create config directory {:?}: {}", config_dir, e);
                return Err(Box::new(e));
            }
        }

        let db_path = config_dir.join("context.db");
        println!("Database path: {:?}", db_path);

        // Check if parent directory is writable
        match std::fs::metadata(config_dir) {
            Ok(metadata) => println!("Config dir permissions: readonly={}", metadata.permissions().readonly()),
            Err(e) => eprintln!("Cannot check config dir metadata: {}", e),
        }

        // Create the database file first if it doesn't exist
        if !db_path.exists() {
            if let Err(e) = std::fs::File::create(&db_path) {
                eprintln!("Failed to create database file: {}", e);
                return Err(Box::new(e));
            }
            println!("Created database file: {:?}", db_path);
        }

        // Use file:// protocol for absolute paths with SQLx
        let connection_string = format!("sqlite://{}?mode=rwc", db_path.to_string_lossy());
        println!("Connection string: {}", connection_string);

        match SqlitePool::connect(&connection_string).await {
            Ok(pool) => {
                println!("Successfully connected to database");
                let manager = Self { pool, db_path };
                manager.initialize_schema().await?;
                Ok(manager)
            }
            Err(e) => {
                eprintln!("Failed to connect to database: {}", e);
                Err(Box::new(e))
            }
        }
    }

    async fn initialize_schema(&self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        // Create main context table with FTS5 support
        sqlx::query(r#"
            CREATE TABLE IF NOT EXISTS copy_contexts (
                id TEXT PRIMARY KEY,
                timestamp INTEGER NOT NULL,
                content_text TEXT NOT NULL,
                content_type TEXT NOT NULL,
                screenshot_path TEXT,
                app_context TEXT,
                embedding BLOB
            )
        "#).execute(&self.pool).await?;

        // Create FTS5 virtual table for full-text search
        sqlx::query(r#"
            CREATE VIRTUAL TABLE IF NOT EXISTS contexts_fts USING fts5(
                id UNINDEXED,
                content_text,
                app_context,
                content='copy_contexts',
                content_rowid='rowid'
            )
        "#).execute(&self.pool).await?;

        // Create triggers to keep FTS5 in sync
        sqlx::query(r#"
            CREATE TRIGGER IF NOT EXISTS contexts_ai AFTER INSERT ON copy_contexts BEGIN
                INSERT INTO contexts_fts(id, content_text, app_context)
                VALUES (new.id, new.content_text, new.app_context);
            END
        "#).execute(&self.pool).await?;

        sqlx::query(r#"
            CREATE TRIGGER IF NOT EXISTS contexts_ad AFTER DELETE ON copy_contexts BEGIN
                DELETE FROM contexts_fts WHERE id = old.id;
            END
        "#).execute(&self.pool).await?;

        sqlx::query(r#"
            CREATE TRIGGER IF NOT EXISTS contexts_au AFTER UPDATE ON copy_contexts BEGIN
                UPDATE contexts_fts SET content_text = new.content_text, app_context = new.app_context
                WHERE id = new.id;
            END
        "#).execute(&self.pool).await?;

        // Create processing queue table
        sqlx::query(r#"
            CREATE TABLE IF NOT EXISTS processing_queue (
                id TEXT PRIMARY KEY,
                context_id TEXT NOT NULL,
                operation_type TEXT NOT NULL, -- 'embedding', 'analysis', 'suggestion'
                priority INTEGER DEFAULT 0,
                status TEXT DEFAULT 'pending', -- 'pending', 'processing', 'completed', 'failed'
                created_at INTEGER NOT NULL,
                processed_at INTEGER,
                result BLOB,
                error_message TEXT,
                FOREIGN KEY (context_id) REFERENCES copy_contexts (id)
            )
        "#).execute(&self.pool).await?;

        // Create paste suggestions table
        sqlx::query(r#"
            CREATE TABLE IF NOT EXISTS paste_suggestions (
                id TEXT PRIMARY KEY,
                context_ids TEXT NOT NULL, -- JSON array of context IDs used
                suggestion_content TEXT NOT NULL,
                confidence REAL NOT NULL,
                reasoning TEXT NOT NULL,
                template_used TEXT,
                created_at INTEGER NOT NULL
            )
        "#).execute(&self.pool).await?;

        // Create action logs table for tracking copy, paste, and long paste actions
        sqlx::query(r#"
            CREATE TABLE IF NOT EXISTS action_logs (
                id TEXT PRIMARY KEY,
                action_type TEXT NOT NULL, -- 'copy', 'paste', 'long_paste'
                content TEXT,
                timestamp INTEGER NOT NULL,
                app_context TEXT,
                user_id TEXT,
                metadata TEXT -- JSON for additional data
            )
        "#).execute(&self.pool).await?;

        // Create app metadata table for version info and configuration
        sqlx::query(r#"
            CREATE TABLE IF NOT EXISTS app_metadata (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            )
        "#).execute(&self.pool).await?;

        // Create migrations table to track database schema versions
        sqlx::query(r#"
            CREATE TABLE IF NOT EXISTS migrations (
                version INTEGER PRIMARY KEY,
                name TEXT NOT NULL,
                applied_at INTEGER NOT NULL,
                checksum TEXT
            )
        "#).execute(&self.pool).await?;

        // Create indexes for performance
        sqlx::query("CREATE INDEX IF NOT EXISTS idx_contexts_timestamp ON copy_contexts(timestamp)")
            .execute(&self.pool).await?;

        sqlx::query("CREATE INDEX IF NOT EXISTS idx_queue_status ON processing_queue(status, priority)")
            .execute(&self.pool).await?;

        sqlx::query("CREATE INDEX IF NOT EXISTS idx_action_logs_timestamp ON action_logs(timestamp)")
            .execute(&self.pool).await?;

        sqlx::query("CREATE INDEX IF NOT EXISTS idx_action_logs_type ON action_logs(action_type)")
            .execute(&self.pool).await?;

        Ok(())
    }

    pub async fn add_copy_context(&self, context: &CopyContext) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let timestamp = context.timestamp.timestamp();
        let embedding_blob = context.embedding.as_ref().map(|e| {
            e.iter().flat_map(|f| f.to_le_bytes()).collect::<Vec<u8>>()
        });

        println!("📝 Adding copy context to database:");
        println!("  ID: {}", context.id);
        println!("  Content: {}...", &context.content_text[..context.content_text.len().min(50)]);
        println!("  Type: {}", context.content_type);
        println!("  Screenshot: {:?}", context.screenshot_path);

        let result = sqlx::query(r#"
            INSERT INTO copy_contexts (id, timestamp, content_text, content_type, screenshot_path, app_context, embedding)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
        "#)
        .bind(&context.id)
        .bind(timestamp)
        .bind(&context.content_text)
        .bind(&context.content_type)
        .bind(&context.screenshot_path)
        .bind(&context.app_context)
        .bind(embedding_blob)
        .execute(&self.pool)
        .await?;

        println!("✅ Database insert successful, rows affected: {}", result.rows_affected());
        Ok(())
    }

    pub async fn get_recent_contexts(&self, window: &ContextWindow) -> Result<Vec<CopyContext>, Box<dyn std::error::Error + Send + Sync>> {
        let cutoff_time = Utc::now() - chrono::Duration::minutes(window.max_minutes as i64);
        let cutoff_timestamp = cutoff_time.timestamp();

        let rows = sqlx::query(r#"
            SELECT id, timestamp, content_text, content_type, screenshot_path, app_context, embedding
            FROM copy_contexts
            WHERE timestamp > ?1
            ORDER BY timestamp DESC
            LIMIT ?2
        "#)
        .bind(cutoff_timestamp)
        .bind(window.max_pairs)
        .fetch_all(&self.pool)
        .await?;

        let mut contexts = Vec::new();
        for row in rows {
            let embedding_blob: Option<Vec<u8>> = row.get("embedding");
            let embedding = embedding_blob.map(|blob| {
                blob.chunks(4)
                    .map(|chunk| f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
                    .collect()
            });

            contexts.push(CopyContext {
                id: row.get("id"),
                timestamp: DateTime::from_timestamp(row.get("timestamp"), 0).unwrap_or_default(),
                content_text: row.get("content_text"),
                content_type: row.get("content_type"),
                screenshot_path: row.get("screenshot_path"),
                app_context: row.get("app_context"),
                embedding,
            });
        }

        Ok(contexts)
    }

    pub async fn search_contexts(&self, query: &str, limit: i32) -> Result<Vec<CopyContext>, Box<dyn std::error::Error + Send + Sync>> {
        let rows = sqlx::query(r#"
            SELECT c.id, c.timestamp, c.content_text, c.content_type, c.screenshot_path, c.app_context, c.embedding
            FROM copy_contexts c
            JOIN contexts_fts fts ON c.id = fts.id
            WHERE contexts_fts MATCH ?1
            ORDER BY rank
            LIMIT ?2
        "#)
        .bind(query)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;

        let mut contexts = Vec::new();
        for row in rows {
            let embedding_blob: Option<Vec<u8>> = row.get("embedding");
            let embedding = embedding_blob.map(|blob| {
                blob.chunks(4)
                    .map(|chunk| f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
                    .collect()
            });

            contexts.push(CopyContext {
                id: row.get("id"),
                timestamp: DateTime::from_timestamp(row.get("timestamp"), 0).unwrap_or_default(),
                content_text: row.get("content_text"),
                content_type: row.get("content_type"),
                screenshot_path: row.get("screenshot_path"),
                app_context: row.get("app_context"),
                embedding,
            });
        }

        Ok(contexts)
    }

    pub async fn add_to_processing_queue(
        &self,
        context_id: &str,
        operation_type: &str,
        priority: i32,
    ) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().timestamp();

        sqlx::query(r#"
            INSERT INTO processing_queue (id, context_id, operation_type, priority, created_at)
            VALUES (?1, ?2, ?3, ?4, ?5)
        "#)
        .bind(&id)
        .bind(context_id)
        .bind(operation_type)
        .bind(priority)
        .bind(now)
        .execute(&self.pool)
        .await?;

        Ok(id)
    }

    pub async fn get_next_queue_item(&self) -> Result<Option<(String, String, String)>, Box<dyn std::error::Error + Send + Sync>> {
        let row = sqlx::query(r#"
            SELECT id, context_id, operation_type
            FROM processing_queue
            WHERE status = 'pending'
            ORDER BY priority DESC, created_at ASC
            LIMIT 1
        "#)
        .fetch_optional(&self.pool)
        .await?;

        if let Some(row) = row {
            let queue_id: String = row.get("id");
            let context_id: String = row.get("context_id");
            let operation_type: String = row.get("operation_type");

            // Mark as processing
            sqlx::query("UPDATE processing_queue SET status = 'processing' WHERE id = ?1")
                .bind(&queue_id)
                .execute(&self.pool)
                .await?;

            Ok(Some((queue_id, context_id, operation_type)))
        } else {
            Ok(None)
        }
    }

    pub async fn complete_queue_item(
        &self,
        queue_id: &str,
        result: Option<&[u8]>,
        error: Option<&str>,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let now = Utc::now().timestamp();
        let status = if error.is_some() { "failed" } else { "completed" };

        sqlx::query(r#"
            UPDATE processing_queue
            SET status = ?1, processed_at = ?2, result = ?3, error_message = ?4
            WHERE id = ?5
        "#)
        .bind(status)
        .bind(now)
        .bind(result)
        .bind(error)
        .bind(queue_id)
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    pub async fn save_paste_suggestion(&self, suggestion: &PasteSuggestion, context_ids: &[String]) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().timestamp();
        let context_ids_json = serde_json::to_string(context_ids)?;

        sqlx::query(r#"
            INSERT INTO paste_suggestions (id, context_ids, suggestion_content, confidence, reasoning, template_used, created_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
        "#)
        .bind(&id)
        .bind(&context_ids_json)
        .bind(&suggestion.content)
        .bind(suggestion.confidence)
        .bind(&suggestion.reasoning)
        .bind(&suggestion.template_used)
        .bind(now)
        .execute(&self.pool)
        .await?;

        Ok(id)
    }

    pub async fn cleanup_old_contexts(&self, window: &ContextWindow) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let cutoff_time = Utc::now() - chrono::Duration::minutes(window.max_minutes as i64);
        let cutoff_timestamp = cutoff_time.timestamp();

        // Delete old contexts (this will cascade to FTS via triggers)
        sqlx::query("DELETE FROM copy_contexts WHERE timestamp < ?1")
            .bind(cutoff_timestamp)
            .execute(&self.pool)
            .await?;

        // Keep only the most recent N contexts within the time window
        sqlx::query(r#"
            DELETE FROM copy_contexts
            WHERE id NOT IN (
                SELECT id FROM copy_contexts
                WHERE timestamp > ?1
                ORDER BY timestamp DESC
                LIMIT ?2
            ) AND timestamp > ?1
        "#)
        .bind(cutoff_timestamp)
        .bind(window.max_pairs)
        .execute(&self.pool)
        .await?;

        // Clean up old queue items
        let old_queue_cutoff = Utc::now() - chrono::Duration::hours(24);
        sqlx::query("DELETE FROM processing_queue WHERE created_at < ?1 AND status IN ('completed', 'failed')")
            .bind(old_queue_cutoff.timestamp())
            .execute(&self.pool)
            .await?;

        Ok(())
    }

    pub async fn get_recent_actions_paginated(
        &self,
        limit: i32,
        offset: i32,
    ) -> Result<crate::RecentActionsResponse, Box<dyn std::error::Error + Send + Sync>> {
        // Get total count
        let total_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM copy_contexts")
            .fetch_one(&self.pool)
            .await?;

        println!("📊 Database query: total_count={}, limit={}, offset={}", total_count, limit, offset);

        // Get paginated results
        let rows = sqlx::query(r#"
            SELECT id, content_text, content_type, timestamp, app_context, screenshot_path
            FROM copy_contexts
            ORDER BY timestamp DESC
            LIMIT ?1 OFFSET ?2
        "#)
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await?;

        println!("📊 Retrieved {} rows from database", rows.len());

        let actions: Vec<crate::RecentAction> = rows
            .into_iter()
            .map(|row| {
                let id: String = row.get("id");
                let content_text: String = row.get("content_text");
                let content_type: String = row.get("content_type");
                let timestamp_int: i64 = row.get("timestamp");
                let timestamp = chrono::DateTime::from_timestamp(timestamp_int, 0)
                    .unwrap_or_else(|| chrono::Utc::now());
                let app_context: Option<String> = row.get("app_context");
                let screenshot_path: Option<String> = row.get("screenshot_path");

                crate::RecentAction {
                    id,
                    action_type: content_type,
                    content: if content_text.len() > 100 {
                        format!("{}...", &content_text[..100])
                    } else {
                        content_text
                    },
                    timestamp: timestamp.format("%Y-%m-%d %H:%M:%S").to_string(),
                    app_context,
                    has_screenshot: screenshot_path.is_some(),
                }
            })
            .collect();

        let has_more = (offset + limit) < total_count as i32;

        Ok(crate::RecentActionsResponse {
            actions,
            total_count: total_count as i32,
            page: (offset / limit) + 1,
            page_size: limit,
            has_more,
        })
    }

    // Action logging methods
    pub async fn log_action(&self, action: &ActionLog) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let timestamp = action.timestamp.timestamp();

        sqlx::query(r#"
            INSERT INTO action_logs (id, action_type, content, timestamp, app_context, user_id, metadata)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
        "#)
        .bind(&action.id)
        .bind(&action.action_type)
        .bind(&action.content)
        .bind(timestamp)
        .bind(&action.app_context)
        .bind(&action.user_id)
        .bind(&action.metadata)
        .execute(&self.pool)
        .await?;

        println!("📝 Logged action: {} at {}", action.action_type, action.timestamp);
        Ok(())
    }

    pub async fn get_action_logs(&self, limit: i32, action_type: Option<&str>) -> Result<Vec<ActionLog>, Box<dyn std::error::Error + Send + Sync>> {
        let query = if let Some(action_type) = action_type {
            sqlx::query(r#"
                SELECT id, action_type, content, timestamp, app_context, user_id, metadata
                FROM action_logs
                WHERE action_type = ?1
                ORDER BY timestamp DESC
                LIMIT ?2
            "#)
            .bind(action_type)
            .bind(limit)
        } else {
            sqlx::query(r#"
                SELECT id, action_type, content, timestamp, app_context, user_id, metadata
                FROM action_logs
                ORDER BY timestamp DESC
                LIMIT ?1
            "#)
            .bind(limit)
        };

        let rows = query.fetch_all(&self.pool).await?;

        let mut logs = Vec::new();
        for row in rows {
            logs.push(ActionLog {
                id: row.get("id"),
                action_type: row.get("action_type"),
                content: row.get("content"),
                timestamp: DateTime::from_timestamp(row.get("timestamp"), 0).unwrap_or_default(),
                app_context: row.get("app_context"),
                user_id: row.get("user_id"),
                metadata: row.get("metadata"),
            });
        }

        Ok(logs)
    }

    // Metadata management methods
    pub async fn set_metadata(&self, key: &str, value: &str) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let now = Utc::now().timestamp();

        sqlx::query(r#"
            INSERT OR REPLACE INTO app_metadata (key, value, updated_at)
            VALUES (?1, ?2, ?3)
        "#)
        .bind(key)
        .bind(value)
        .bind(now)
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    pub async fn get_metadata(&self, key: &str) -> Result<Option<String>, Box<dyn std::error::Error + Send + Sync>> {
        let row = sqlx::query("SELECT value FROM app_metadata WHERE key = ?1")
            .bind(key)
            .fetch_optional(&self.pool)
            .await?;

        Ok(row.map(|r| r.get("value")))
    }

    // Migration management methods
    pub async fn get_current_version(&self) -> Result<i64, Box<dyn std::error::Error + Send + Sync>> {
        let row = sqlx::query("SELECT MAX(version) as version FROM migrations")
            .fetch_optional(&self.pool)
            .await?;

        Ok(row.and_then(|r| r.get("version")).unwrap_or(0))
    }

    pub async fn record_migration(&self, version: i64, name: &str, checksum: &str) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let now = Utc::now().timestamp();

        sqlx::query(r#"
            INSERT INTO migrations (version, name, applied_at, checksum)
            VALUES (?1, ?2, ?3, ?4)
        "#)
        .bind(version)
        .bind(name)
        .bind(now)
        .bind(checksum)
        .execute(&self.pool)
        .await?;

        println!("✅ Applied migration: v{} - {}", version, name);
        Ok(())
    }

    pub async fn is_migration_applied(&self, version: i64) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
        let row = sqlx::query("SELECT 1 FROM migrations WHERE version = ?1")
            .bind(version)
            .fetch_optional(&self.pool)
            .await?;

        Ok(row.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;
    use chrono::Utc;
    use rstest::*;

    #[fixture]
    fn temp_dir() -> TempDir {
        TempDir::new().unwrap()
    }

    #[fixture]
    async fn test_db(temp_dir: TempDir) -> DatabaseManager {
        DatabaseManager::new(&temp_dir.path().to_path_buf())
            .await
            .expect("Failed to create test database")
    }

    #[fixture]
    fn sample_copy_context() -> CopyContext {
        CopyContext {
            id: "test-context-1".to_string(),
            timestamp: Utc::now(),
            content_text: "Hello, world! This is test content.".to_string(),
            content_type: "text".to_string(),
            screenshot_path: Some("/tmp/screenshot.png".to_string()),
            app_context: Some("VS Code".to_string()),
            embedding: Some(vec![0.1, 0.2, 0.3, 0.4, 0.5]),
        }
    }

    #[fixture]
    fn sample_action_log() -> ActionLog {
        ActionLog {
            id: "action-1".to_string(),
            action_type: "copy".to_string(),
            content: Some("Test copy content".to_string()),
            timestamp: Utc::now(),
            app_context: Some("Chrome".to_string()),
            user_id: Some("user-123".to_string()),
            metadata: Some(r#"{"source": "test"}"#.to_string()),
        }
    }

    #[rstest]
    #[tokio::test]
    async fn test_database_initialization(temp_dir: TempDir) {
        let db = DatabaseManager::new(&temp_dir.path().to_path_buf()).await;
        assert!(db.is_ok(), "Database should initialize successfully");

        let db = db.unwrap();

        // Verify database file was created
        assert!(db.db_path.exists(), "Database file should exist");

        // Verify tables were created by checking one exists
        let result = sqlx::query("SELECT name FROM sqlite_master WHERE type='table' AND name='copy_contexts'")
            .fetch_one(&db.pool)
            .await;
        assert!(result.is_ok(), "copy_contexts table should exist");
    }

    #[rstest]
    #[tokio::test]
    async fn test_add_and_retrieve_copy_context(
        #[future] test_db: DatabaseManager,
        sample_copy_context: CopyContext,
    ) {
        let db = test_db.await;

        // Add context
        let result = db.add_copy_context(&sample_copy_context).await;
        assert!(result.is_ok(), "Should successfully add copy context");

        // Retrieve recent contexts
        let window = ContextWindow::default();
        let contexts = db.get_recent_contexts(&window).await.unwrap();

        assert_eq!(contexts.len(), 1, "Should retrieve exactly one context");
        let retrieved = &contexts[0];
        assert_eq!(retrieved.id, sample_copy_context.id);
        assert_eq!(retrieved.content_text, sample_copy_context.content_text);
        assert_eq!(retrieved.content_type, sample_copy_context.content_type);
        assert_eq!(retrieved.app_context, sample_copy_context.app_context);
        assert_eq!(retrieved.embedding, sample_copy_context.embedding);
    }

    #[rstest]
    #[tokio::test]
    async fn test_search_contexts(
        #[future] test_db: DatabaseManager,
    ) {
        let db = test_db.await;

        // Add multiple contexts with different content
        let context1 = CopyContext {
            id: "search-1".to_string(),
            timestamp: Utc::now(),
            content_text: "This is about programming in Rust".to_string(),
            content_type: "text".to_string(),
            screenshot_path: None,
            app_context: Some("VS Code".to_string()),
            embedding: None,
        };

        let context2 = CopyContext {
            id: "search-2".to_string(),
            timestamp: Utc::now(),
            content_text: "JavaScript is also a programming language".to_string(),
            content_type: "text".to_string(),
            screenshot_path: None,
            app_context: Some("Chrome".to_string()),
            embedding: None,
        };

        db.add_copy_context(&context1).await.unwrap();
        db.add_copy_context(&context2).await.unwrap();

        // Search for "programming"
        let results = db.search_contexts("programming", 10).await.unwrap();
        assert_eq!(results.len(), 2, "Should find both contexts containing 'programming'");

        // Search for "Rust"
        let results = db.search_contexts("Rust", 10).await.unwrap();
        assert_eq!(results.len(), 1, "Should find only the Rust context");
        assert_eq!(results[0].id, "search-1");
    }

    #[rstest]
    #[tokio::test]
    async fn test_processing_queue_operations(
        #[future] test_db: DatabaseManager,
        sample_copy_context: CopyContext,
    ) {
        let db = test_db.await;

        // Add context first
        db.add_copy_context(&sample_copy_context).await.unwrap();

        // Add to processing queue
        let queue_id = db.add_to_processing_queue(
            &sample_copy_context.id,
            "embedding",
            0
        ).await.unwrap();

        assert!(!queue_id.is_empty(), "Queue ID should not be empty");

        // Get next queue item
        let next_item = db.get_next_queue_item().await.unwrap();
        assert!(next_item.is_some(), "Should have a queue item");

        let (id, context_id, operation) = next_item.unwrap();
        assert_eq!(id, queue_id);
        assert_eq!(context_id, sample_copy_context.id);
        assert_eq!(operation, "embedding");

        // Complete queue item
        let result = db.complete_queue_item(&queue_id, Some(b"test result"), None).await;
        assert!(result.is_ok(), "Should complete queue item successfully");

        // Verify no more items in queue
        let next_item = db.get_next_queue_item().await.unwrap();
        assert!(next_item.is_none(), "Queue should be empty after completion");
    }

    #[rstest]
    #[tokio::test]
    async fn test_action_logging(
        #[future] test_db: DatabaseManager,
        sample_action_log: ActionLog,
    ) {
        let db = test_db.await;

        // Log action
        let result = db.log_action(&sample_action_log).await;
        assert!(result.is_ok(), "Should log action successfully");

        // Retrieve action logs
        let logs = db.get_action_logs(10, None).await.unwrap();
        assert_eq!(logs.len(), 1, "Should retrieve exactly one action log");

        let log = &logs[0];
        assert_eq!(log.id, sample_action_log.id);
        assert_eq!(log.action_type, sample_action_log.action_type);
        assert_eq!(log.content, sample_action_log.content);
        assert_eq!(log.user_id, sample_action_log.user_id);

        // Filter by action type
        let copy_logs = db.get_action_logs(10, Some("copy")).await.unwrap();
        assert_eq!(copy_logs.len(), 1, "Should find copy action");

        let paste_logs = db.get_action_logs(10, Some("paste")).await.unwrap();
        assert_eq!(paste_logs.len(), 0, "Should not find paste actions");
    }

    #[rstest]
    #[tokio::test]
    async fn test_metadata_operations(
        #[future] test_db: DatabaseManager,
    ) {
        let db = test_db.await;

        // Set metadata
        let result = db.set_metadata("test_key", "test_value").await;
        assert!(result.is_ok(), "Should set metadata successfully");

        // Get metadata
        let value = db.get_metadata("test_key").await.unwrap();
        assert_eq!(value, Some("test_value".to_string()), "Should retrieve correct metadata value");

        // Get non-existent metadata
        let value = db.get_metadata("non_existent").await.unwrap();
        assert_eq!(value, None, "Should return None for non-existent key");

        // Update metadata
        db.set_metadata("test_key", "updated_value").await.unwrap();
        let value = db.get_metadata("test_key").await.unwrap();
        assert_eq!(value, Some("updated_value".to_string()), "Should update metadata value");
    }

    #[rstest]
    #[tokio::test]
    async fn test_migration_tracking(
        #[future] test_db: DatabaseManager,
    ) {
        let db = test_db.await;

        let version = 1;
        let name = "test_migration";
        let checksum = "abc123";

        // Initially migration should not be applied
        let applied = db.is_migration_applied(version).await.unwrap();
        assert!(!applied, "Migration should not be applied initially");

        // Record migration
        let result = db.record_migration(version, name, checksum).await;
        assert!(result.is_ok(), "Should record migration successfully");

        // Now migration should be applied
        let applied = db.is_migration_applied(version).await.unwrap();
        assert!(applied, "Migration should be marked as applied");

        // Get current version
        let current_version = db.get_current_version().await.unwrap();
        assert_eq!(current_version, version, "Current version should match recorded migration");
    }
}