use super::traits::{QueueProvider, QueueItem, QueueStats, ProviderError, ProviderResult};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use tokio::sync::Mutex;
use uuid::Uuid;
use sqlx::Row;

#[derive(Debug, Clone)]
pub struct MemoryQueueProvider {
    queues: Arc<Mutex<HashMap<String, VecDeque<QueueItem>>>>,
    processing: Arc<Mutex<HashMap<String, QueueItem>>>,
    completed: Arc<Mutex<Vec<CompletedItem>>>,
    failed: Arc<Mutex<Vec<FailedItem>>>,
    default_queue: String,
}

#[derive(Debug, Clone)]
pub struct DatabaseQueueProvider {
    pool: sqlx::SqlitePool,
}

#[derive(Debug, Clone)]
pub struct MockQueueProvider {
    items: Arc<Mutex<VecDeque<QueueItem>>>,
    should_fail: bool,
    processing_delay_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CompletedItem {
    id: String,
    result: Option<Vec<u8>>,
    completed_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct FailedItem {
    id: String,
    error: String,
    failed_at: chrono::DateTime<chrono::Utc>,
    retry_count: u32,
}

impl MemoryQueueProvider {
    pub fn new() -> Self {
        Self {
            queues: Arc::new(Mutex::new(HashMap::new())),
            processing: Arc::new(Mutex::new(HashMap::new())),
            completed: Arc::new(Mutex::new(Vec::new())),
            failed: Arc::new(Mutex::new(Vec::new())),
            default_queue: "default".to_string(),
        }
    }

    pub fn with_default_queue(mut self, queue_name: String) -> Self {
        self.default_queue = queue_name;
        self
    }

    async fn get_queue_name(&self, item: &QueueItem) -> String {
        item.metadata
            .get("queue")
            .cloned()
            .unwrap_or_else(|| self.default_queue.clone())
    }

    async fn ensure_queue_exists(&self, queue_name: &str) {
        let mut queues = self.queues.lock().await;
        if !queues.contains_key(queue_name) {
            queues.insert(queue_name.to_string(), VecDeque::new());
        }
    }
}

#[async_trait]
impl QueueProvider for MemoryQueueProvider {
    async fn enqueue(&self, mut item: QueueItem) -> ProviderResult<String> {
        if item.id.is_empty() {
            item.id = Uuid::new_v4().to_string();
        }

        let queue_name = self.get_queue_name(&item).await;
        self.ensure_queue_exists(&queue_name).await;

        let mut queues = self.queues.lock().await;
        let queue = queues.get_mut(&queue_name).unwrap();

        // Insert based on priority (higher priority first)
        let position = queue
            .iter()
            .position(|existing| existing.priority < item.priority)
            .unwrap_or(queue.len());

        queue.insert(position, item.clone());

        Ok(item.id)
    }

    async fn dequeue(&self) -> ProviderResult<Option<QueueItem>> {
        let mut queues = self.queues.lock().await;

        // Find the highest priority item across all queues
        let mut best_item = None;
        let mut best_queue = None;
        let mut best_priority = i32::MIN;

        for (queue_name, queue) in queues.iter() {
            if let Some(item) = queue.front() {
                if item.priority > best_priority {
                    best_priority = item.priority;
                    best_item = Some(item.clone());
                    best_queue = Some(queue_name.clone());
                }
            }
        }

        if let (Some(_item), Some(queue_name)) = (best_item, best_queue) {
            // Remove from queue and add to processing
            let queue = queues.get_mut(&queue_name).unwrap();
            let item = queue.pop_front().unwrap();

            drop(queues); // Release the lock

            let mut processing = self.processing.lock().await;
            processing.insert(item.id.clone(), item.clone());

            Ok(Some(item))
        } else {
            Ok(None)
        }
    }

    async fn complete(&self, item_id: &str, result: Option<Vec<u8>>) -> ProviderResult<()> {
        let mut processing = self.processing.lock().await;

        if let Some(_item) = processing.remove(item_id) {
            drop(processing); // Release the lock

            let mut completed = self.completed.lock().await;
            completed.push(CompletedItem {
                id: item_id.to_string(),
                result,
                completed_at: chrono::Utc::now(),
            });

            Ok(())
        } else {
            Err(ProviderError::Processing(format!("Item {} not found in processing", item_id)))
        }
    }

    async fn fail(&self, item_id: &str, error: &str, retry: bool) -> ProviderResult<()> {
        let mut processing = self.processing.lock().await;

        if let Some(mut item) = processing.remove(item_id) {
            item.retry_count += 1;

            if retry && item.retry_count < item.max_retries {
                // Re-queue for retry
                drop(processing); // Release the lock
                self.enqueue(item).await?;
            } else {
                // Mark as failed
                drop(processing); // Release the lock

                let mut failed = self.failed.lock().await;
                failed.push(FailedItem {
                    id: item_id.to_string(),
                    error: error.to_string(),
                    failed_at: chrono::Utc::now(),
                    retry_count: item.retry_count,
                });
            }

            Ok(())
        } else {
            Err(ProviderError::Processing(format!("Item {} not found in processing", item_id)))
        }
    }

    async fn get_stats(&self) -> ProviderResult<QueueStats> {
        let queues = self.queues.lock().await;
        let processing = self.processing.lock().await;
        let completed = self.completed.lock().await;
        let failed = self.failed.lock().await;

        let pending_count = queues.values().map(|q| q.len()).sum::<usize>() as u64;
        let processing_count = processing.len() as u64;
        let completed_count = completed.len() as u64;
        let failed_count = failed.len() as u64;

        Ok(QueueStats {
            pending_count,
            processing_count,
            completed_count,
            failed_count,
            total_processed: completed_count + failed_count,
        })
    }

    async fn clear_completed(&self, older_than: chrono::DateTime<chrono::Utc>) -> ProviderResult<u64> {
        let mut completed = self.completed.lock().await;
        let initial_count = completed.len();

        completed.retain(|item| item.completed_at > older_than);

        let removed_count = initial_count - completed.len();
        Ok(removed_count as u64)
    }

    fn provider_name(&self) -> &str {
        "memory"
    }
}

impl DatabaseQueueProvider {
    pub async fn new(database_url: &str) -> ProviderResult<Self> {
        let pool = sqlx::SqlitePool::connect(database_url)
            .await
            .map_err(|e| ProviderError::Configuration(format!("Database connection failed: {}", e)))?;

        // Initialize tables
        sqlx::query(r#"
            CREATE TABLE IF NOT EXISTS queue_items (
                id TEXT PRIMARY KEY,
                payload BLOB NOT NULL,
                priority INTEGER NOT NULL DEFAULT 0,
                retry_count INTEGER NOT NULL DEFAULT 0,
                max_retries INTEGER NOT NULL DEFAULT 3,
                created_at INTEGER NOT NULL,
                scheduled_at INTEGER,
                metadata TEXT,
                status TEXT NOT NULL DEFAULT 'pending'
            )
        "#)
        .execute(&pool)
        .await
        .map_err(|e| ProviderError::Configuration(format!("Table creation failed: {}", e)))?;

        sqlx::query(r#"
            CREATE TABLE IF NOT EXISTS queue_results (
                id TEXT PRIMARY KEY,
                item_id TEXT NOT NULL,
                result BLOB,
                error TEXT,
                completed_at INTEGER NOT NULL,
                FOREIGN KEY (item_id) REFERENCES queue_items (id)
            )
        "#)
        .execute(&pool)
        .await
        .map_err(|e| ProviderError::Configuration(format!("Table creation failed: {}", e)))?;

        Ok(Self { pool })
    }
}

#[async_trait]
impl QueueProvider for DatabaseQueueProvider {
    async fn enqueue(&self, mut item: QueueItem) -> ProviderResult<String> {
        if item.id.is_empty() {
            item.id = Uuid::new_v4().to_string();
        }

        let metadata_json = serde_json::to_string(&item.metadata)?;
        let created_at = item.created_at.timestamp();
        let scheduled_at = item.scheduled_at.map(|dt| dt.timestamp());

        sqlx::query(r#"
            INSERT INTO queue_items (id, payload, priority, retry_count, max_retries, created_at, scheduled_at, metadata)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
        "#)
        .bind(&item.id)
        .bind(&item.payload)
        .bind(item.priority)
        .bind(item.retry_count)
        .bind(item.max_retries)
        .bind(created_at)
        .bind(scheduled_at)
        .bind(metadata_json)
        .execute(&self.pool)
        .await
        .map_err(|e| ProviderError::Processing(format!("Enqueue failed: {}", e)))?;

        Ok(item.id)
    }

    async fn dequeue(&self) -> ProviderResult<Option<QueueItem>> {
        let now = chrono::Utc::now().timestamp();

        // Start a transaction to atomically get and update an item
        let mut tx = self.pool.begin().await
            .map_err(|e| ProviderError::Processing(format!("Transaction failed: {}", e)))?;

        let row = sqlx::query(r#"
            SELECT id, payload, priority, retry_count, max_retries, created_at, scheduled_at, metadata
            FROM queue_items
            WHERE status = 'pending' AND (scheduled_at IS NULL OR scheduled_at <= ?1)
            ORDER BY priority DESC, created_at ASC
            LIMIT 1
        "#)
        .bind(now)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| ProviderError::Processing(format!("Dequeue query failed: {}", e)))?;

        if let Some(row) = row {
            let item_id: String = row.get("id");

            // Mark as processing
            sqlx::query("UPDATE queue_items SET status = 'processing' WHERE id = ?1")
                .bind(&item_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| ProviderError::Processing(format!("Status update failed: {}", e)))?;

            tx.commit().await
                .map_err(|e| ProviderError::Processing(format!("Transaction commit failed: {}", e)))?;

            let payload: Vec<u8> = row.get("payload");
            let priority: i32 = row.get("priority");
            let retry_count: u32 = row.get("retry_count");
            let max_retries: u32 = row.get("max_retries");
            let created_at: i64 = row.get("created_at");
            let scheduled_at: Option<i64> = row.get("scheduled_at");
            let metadata_json: String = row.get("metadata");

            let metadata: HashMap<String, String> = serde_json::from_str(&metadata_json)
                .unwrap_or_default();

            Ok(Some(QueueItem {
                id: item_id,
                payload,
                priority,
                retry_count,
                max_retries,
                created_at: chrono::DateTime::from_timestamp(created_at, 0).unwrap_or_default(),
                scheduled_at: scheduled_at.and_then(|ts| chrono::DateTime::from_timestamp(ts, 0)),
                metadata,
            }))
        } else {
            tx.rollback().await.ok();
            Ok(None)
        }
    }

    async fn complete(&self, item_id: &str, result: Option<Vec<u8>>) -> ProviderResult<()> {
        let mut tx = self.pool.begin().await
            .map_err(|e| ProviderError::Processing(format!("Transaction failed: {}", e)))?;

        // Update item status
        sqlx::query("UPDATE queue_items SET status = 'completed' WHERE id = ?1")
            .bind(item_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| ProviderError::Processing(format!("Status update failed: {}", e)))?;

        // Insert result
        let result_id = Uuid::new_v4().to_string();
        let completed_at = chrono::Utc::now().timestamp();

        sqlx::query(r#"
            INSERT INTO queue_results (id, item_id, result, completed_at)
            VALUES (?1, ?2, ?3, ?4)
        "#)
        .bind(result_id)
        .bind(item_id)
        .bind(result)
        .bind(completed_at)
        .execute(&mut *tx)
        .await
        .map_err(|e| ProviderError::Processing(format!("Result insert failed: {}", e)))?;

        tx.commit().await
            .map_err(|e| ProviderError::Processing(format!("Transaction commit failed: {}", e)))?;

        Ok(())
    }

    async fn fail(&self, item_id: &str, error: &str, retry: bool) -> ProviderResult<()> {
        let mut tx = self.pool.begin().await
            .map_err(|e| ProviderError::Processing(format!("Transaction failed: {}", e)))?;

        if retry {
            // Check current retry count
            let row = sqlx::query("SELECT retry_count, max_retries FROM queue_items WHERE id = ?1")
                .bind(item_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(|e| ProviderError::Processing(format!("Retry count query failed: {}", e)))?;

            if let Some(row) = row {
                let retry_count: u32 = row.get("retry_count");
                let max_retries: u32 = row.get("max_retries");

                if retry_count < max_retries {
                    // Increment retry count and reset to pending
                    sqlx::query("UPDATE queue_items SET status = 'pending', retry_count = retry_count + 1 WHERE id = ?1")
                        .bind(item_id)
                        .execute(&mut *tx)
                        .await
                        .map_err(|e| ProviderError::Processing(format!("Retry update failed: {}", e)))?;

                    tx.commit().await
                        .map_err(|e| ProviderError::Processing(format!("Transaction commit failed: {}", e)))?;

                    return Ok(());
                }
            }
        }

        // Mark as failed
        sqlx::query("UPDATE queue_items SET status = 'failed' WHERE id = ?1")
            .bind(item_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| ProviderError::Processing(format!("Status update failed: {}", e)))?;

        // Insert error result
        let result_id = Uuid::new_v4().to_string();
        let completed_at = chrono::Utc::now().timestamp();

        sqlx::query(r#"
            INSERT INTO queue_results (id, item_id, error, completed_at)
            VALUES (?1, ?2, ?3, ?4)
        "#)
        .bind(result_id)
        .bind(item_id)
        .bind(error)
        .bind(completed_at)
        .execute(&mut *tx)
        .await
        .map_err(|e| ProviderError::Processing(format!("Error result insert failed: {}", e)))?;

        tx.commit().await
            .map_err(|e| ProviderError::Processing(format!("Transaction commit failed: {}", e)))?;

        Ok(())
    }

    async fn get_stats(&self) -> ProviderResult<QueueStats> {
        let row = sqlx::query(r#"
            SELECT
                COUNT(CASE WHEN status = 'pending' THEN 1 END) as pending_count,
                COUNT(CASE WHEN status = 'processing' THEN 1 END) as processing_count,
                COUNT(CASE WHEN status = 'completed' THEN 1 END) as completed_count,
                COUNT(CASE WHEN status = 'failed' THEN 1 END) as failed_count
            FROM queue_items
        "#)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| ProviderError::Processing(format!("Stats query failed: {}", e)))?;

        let pending_count: i64 = row.get("pending_count");
        let processing_count: i64 = row.get("processing_count");
        let completed_count: i64 = row.get("completed_count");
        let failed_count: i64 = row.get("failed_count");

        Ok(QueueStats {
            pending_count: pending_count as u64,
            processing_count: processing_count as u64,
            completed_count: completed_count as u64,
            failed_count: failed_count as u64,
            total_processed: (completed_count + failed_count) as u64,
        })
    }

    async fn clear_completed(&self, older_than: chrono::DateTime<chrono::Utc>) -> ProviderResult<u64> {
        let cutoff = older_than.timestamp();

        let result = sqlx::query(r#"
            DELETE FROM queue_items
            WHERE status IN ('completed', 'failed')
            AND id IN (
                SELECT item_id FROM queue_results WHERE completed_at < ?1
            )
        "#)
        .bind(cutoff)
        .execute(&self.pool)
        .await
        .map_err(|e| ProviderError::Processing(format!("Cleanup failed: {}", e)))?;

        Ok(result.rows_affected())
    }

    fn provider_name(&self) -> &str {
        "database"
    }
}

impl MockQueueProvider {
    pub fn new() -> Self {
        Self {
            items: Arc::new(Mutex::new(VecDeque::new())),
            should_fail: false,
            processing_delay_ms: 0,
        }
    }

    pub fn with_failure(mut self, should_fail: bool) -> Self {
        self.should_fail = should_fail;
        self
    }

    pub fn with_processing_delay(mut self, delay_ms: u64) -> Self {
        self.processing_delay_ms = delay_ms;
        self
    }
}

#[async_trait]
impl QueueProvider for MockQueueProvider {
    async fn enqueue(&self, mut item: QueueItem) -> ProviderResult<String> {
        if self.should_fail {
            return Err(ProviderError::Processing("Mock enqueue failure".to_string()));
        }

        if item.id.is_empty() {
            item.id = Uuid::new_v4().to_string();
        }

        let mut items = self.items.lock().await;

        // Insert based on priority
        let position = items
            .iter()
            .position(|existing| existing.priority < item.priority)
            .unwrap_or(items.len());

        items.insert(position, item.clone());

        Ok(item.id)
    }

    async fn dequeue(&self) -> ProviderResult<Option<QueueItem>> {
        if self.should_fail {
            return Err(ProviderError::Processing("Mock dequeue failure".to_string()));
        }

        if self.processing_delay_ms > 0 {
            tokio::time::sleep(tokio::time::Duration::from_millis(self.processing_delay_ms)).await;
        }

        let mut items = self.items.lock().await;
        Ok(items.pop_front())
    }

    async fn complete(&self, _item_id: &str, _result: Option<Vec<u8>>) -> ProviderResult<()> {
        if self.should_fail {
            return Err(ProviderError::Processing("Mock complete failure".to_string()));
        }
        Ok(())
    }

    async fn fail(&self, _item_id: &str, _error: &str, _retry: bool) -> ProviderResult<()> {
        if self.should_fail {
            return Err(ProviderError::Processing("Mock fail failure".to_string()));
        }
        Ok(())
    }

    async fn get_stats(&self) -> ProviderResult<QueueStats> {
        if self.should_fail {
            return Err(ProviderError::Processing("Mock stats failure".to_string()));
        }

        let items = self.items.lock().await;
        Ok(QueueStats {
            pending_count: items.len() as u64,
            processing_count: 0,
            completed_count: 0,
            failed_count: 0,
            total_processed: 0,
        })
    }

    async fn clear_completed(&self, _older_than: chrono::DateTime<chrono::Utc>) -> ProviderResult<u64> {
        Ok(0)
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
    async fn test_memory_queue_provider() {
        let provider = MemoryQueueProvider::new();

        let item = QueueItem {
            id: "".to_string(),
            payload: b"test data".to_vec(),
            priority: 5,
            retry_count: 0,
            max_retries: 3,
            created_at: chrono::Utc::now(),
            scheduled_at: None,
            metadata: HashMap::new(),
        };

        let item_id = provider.enqueue(item).await.unwrap();
        assert!(!item_id.is_empty());

        let dequeued = provider.dequeue().await.unwrap();
        assert!(dequeued.is_some());

        let dequeued_item = dequeued.unwrap();
        assert_eq!(dequeued_item.id, item_id);
        assert_eq!(dequeued_item.payload, b"test data");

        provider.complete(&item_id, Some(b"result".to_vec())).await.unwrap();

        let stats = provider.get_stats().await.unwrap();
        assert_eq!(stats.completed_count, 1);
    }

    #[tokio::test]
    async fn test_memory_queue_priority() {
        let provider = MemoryQueueProvider::new();

        let low_priority = QueueItem {
            id: "low".to_string(),
            payload: b"low".to_vec(),
            priority: 1,
            retry_count: 0,
            max_retries: 3,
            created_at: chrono::Utc::now(),
            scheduled_at: None,
            metadata: HashMap::new(),
        };

        let high_priority = QueueItem {
            id: "high".to_string(),
            payload: b"high".to_vec(),
            priority: 10,
            retry_count: 0,
            max_retries: 3,
            created_at: chrono::Utc::now(),
            scheduled_at: None,
            metadata: HashMap::new(),
        };

        provider.enqueue(low_priority).await.unwrap();
        provider.enqueue(high_priority).await.unwrap();

        let first = provider.dequeue().await.unwrap().unwrap();
        assert_eq!(first.id, "high");

        let second = provider.dequeue().await.unwrap().unwrap();
        assert_eq!(second.id, "low");
    }

    #[tokio::test]
    async fn test_memory_queue_retry() {
        let provider = MemoryQueueProvider::new();

        let item = QueueItem {
            id: "retry_test".to_string(),
            payload: b"test".to_vec(),
            priority: 1,
            retry_count: 0,
            max_retries: 2,
            created_at: chrono::Utc::now(),
            scheduled_at: None,
            metadata: HashMap::new(),
        };

        provider.enqueue(item).await.unwrap();
        let dequeued = provider.dequeue().await.unwrap().unwrap();

        // Fail with retry
        provider.fail(&dequeued.id, "test error", true).await.unwrap();

        // Should be back in queue
        let stats = provider.get_stats().await.unwrap();
        assert_eq!(stats.pending_count, 1);

        // Dequeue again
        let retried = provider.dequeue().await.unwrap().unwrap();
        assert_eq!(retried.id, "retry_test");
        assert_eq!(retried.retry_count, 1);
    }

    #[tokio::test]
    async fn test_mock_queue_provider() {
        let provider = MockQueueProvider::new();

        let item = QueueItem {
            id: "".to_string(),
            payload: b"mock data".to_vec(),
            priority: 1,
            retry_count: 0,
            max_retries: 3,
            created_at: chrono::Utc::now(),
            scheduled_at: None,
            metadata: HashMap::new(),
        };

        let item_id = provider.enqueue(item).await.unwrap();
        let dequeued = provider.dequeue().await.unwrap().unwrap();

        assert_eq!(dequeued.id, item_id);
        assert_eq!(dequeued.payload, b"mock data");
    }

    #[tokio::test]
    async fn test_mock_queue_failure() {
        let provider = MockQueueProvider::new().with_failure(true);

        let item = QueueItem {
            id: "".to_string(),
            payload: b"test".to_vec(),
            priority: 1,
            retry_count: 0,
            max_retries: 3,
            created_at: chrono::Utc::now(),
            scheduled_at: None,
            metadata: HashMap::new(),
        };

        let result = provider.enqueue(item).await;
        assert!(result.is_err());
    }

    #[test]
    fn test_provider_names() {
        let memory = MemoryQueueProvider::new();
        assert_eq!(memory.provider_name(), "memory");

        let mock = MockQueueProvider::new();
        assert_eq!(mock.provider_name(), "mock");
    }
}