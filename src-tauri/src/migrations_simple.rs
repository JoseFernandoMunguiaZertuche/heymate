use crate::database::DatabaseManager;
use std::collections::HashMap;
use sha2::{Digest, Sha256};

pub struct Migration {
    pub version: i64,
    pub name: String,
    pub up_sql: String,
}

impl Migration {
    pub fn new(version: i64, name: &str, up_sql: &str) -> Self {
        Self {
            version,
            name: name.to_string(),
            up_sql: up_sql.to_string(),
        }
    }

    pub fn checksum(&self) -> String {
        let mut hasher = Sha256::new();
        hasher.update(self.up_sql.as_bytes());
        format!("{:x}", hasher.finalize())
    }
}

pub struct MigrationManager {
    migrations: HashMap<i64, Migration>,
}

impl MigrationManager {
    pub fn new() -> Self {
        let mut manager = Self {
            migrations: HashMap::new(),
        };
        manager.register_migrations();
        manager
    }

    fn register_migrations(&mut self) {
        // Migration 1: Add user authentication tables
        self.add_migration(Migration::new(
            1,
            "add_user_auth_tables",
            "CREATE TABLE IF NOT EXISTS users (id TEXT PRIMARY KEY, username TEXT UNIQUE NOT NULL, email TEXT UNIQUE, created_at INTEGER NOT NULL, is_active BOOLEAN DEFAULT 1);"
        ));

        // Migration 2: Add action logging
        self.add_migration(Migration::new(
            2,
            "enhance_action_logging",
            "ALTER TABLE action_logs ADD COLUMN session_id TEXT; ALTER TABLE action_logs ADD COLUMN ip_address TEXT;"
        ));

        // Migration 3: Add version tracking
        self.add_migration(Migration::new(
            3,
            "add_version_tracking",
            "CREATE TABLE IF NOT EXISTS version_info (component TEXT PRIMARY KEY, current_version TEXT NOT NULL, latest_version TEXT, last_checked INTEGER, update_available BOOLEAN DEFAULT 0);"
        ));
    }

    fn add_migration(&mut self, migration: Migration) {
        self.migrations.insert(migration.version, migration);
    }

    pub async fn run_migrations(&self, db: &DatabaseManager) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let current_version = db.get_current_version().await?;
        println!("Current database version: {}", current_version);

        let mut versions: Vec<i64> = self.migrations.keys().copied().collect();
        versions.sort();

        for version in versions {
            if version <= current_version {
                continue;
            }

            if let Some(migration) = self.migrations.get(&version) {
                println!("Running migration v{}: {}", version, migration.name);

                // Execute the migration SQL
                if let Err(e) = self.execute_migration_sql(db, &migration.up_sql).await {
                    eprintln!("Migration v{} failed: {}", version, e);
                    return Err(e);
                }

                // Record the migration
                db.record_migration(version, &migration.name, &migration.checksum()).await?;
                println!("Migration v{} completed", version);
            }
        }

        let new_version = db.get_current_version().await?;
        if new_version > current_version {
            println!("Database upgraded from v{} to v{}", current_version, new_version);
        } else {
            println!("Database is up to date (v{})", new_version);
        }

        Ok(())
    }

    async fn execute_migration_sql(&self, db: &DatabaseManager, sql: &str) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let statements: Vec<&str> = sql.split(';')
            .map(|s| s.trim())
            .filter(|s| !s.is_empty() && !s.starts_with("--"))
            .collect();

        for statement in statements {
            if !statement.is_empty() {
                sqlx::query(statement).execute(&db.pool).await?;
            }
        }

        Ok(())
    }
}

impl Default for MigrationManager {
    fn default() -> Self {
        Self::new()
    }
}