use crate::database::DatabaseManager;
use std::collections::HashMap;
use sha2::{Digest, Sha256};

pub struct Migration {
    pub version: i64,
    pub name: String,
    pub up_sql: String,
    pub down_sql: Option<String>,
}

impl Migration {
    pub fn new(version: i64, name: &str, up_sql: &str, down_sql: Option<&str>) -> Self {
        Self {
            version,
            name: name.to_string(),
            up_sql: up_sql.to_string(),
            down_sql: down_sql.map(|s| s.to_string()),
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
            r#"
            CREATE TABLE IF NOT EXISTS users (
                id TEXT PRIMARY KEY,
                username TEXT UNIQUE NOT NULL,
                email TEXT UNIQUE,
                password_hash TEXT,
                created_at INTEGER NOT NULL,
                last_login INTEGER,
                is_active BOOLEAN DEFAULT 1
            );

            CREATE TABLE IF NOT EXISTS user_sessions (
                id TEXT PRIMARY KEY,
                user_id TEXT NOT NULL,
                token TEXT UNIQUE NOT NULL,
                expires_at INTEGER NOT NULL,
                created_at INTEGER NOT NULL,
                FOREIGN KEY (user_id) REFERENCES users (id)
            );

            CREATE INDEX IF NOT EXISTS idx_sessions_token ON user_sessions(token);
            CREATE INDEX IF NOT EXISTS idx_sessions_expires ON user_sessions(expires_at);
            "#,
            Some(r#"
            DROP TABLE IF EXISTS user_sessions;
            DROP TABLE IF EXISTS users;
            "#)
        ));

        // Migration 2: Add enhanced action logging
        self.add_migration(Migration::new(
            2,
            "enhance_action_logging",
            r#"
            ALTER TABLE action_logs ADD COLUMN session_id TEXT;
            ALTER TABLE action_logs ADD COLUMN ip_address TEXT;
            ALTER TABLE action_logs ADD COLUMN user_agent TEXT;

            CREATE INDEX IF NOT EXISTS idx_action_logs_session ON action_logs(session_id);
            CREATE INDEX IF NOT EXISTS idx_action_logs_user ON action_logs(user_id);
            "#,
            Some(r#"
            -- SQLite doesn't support DROP COLUMN, so we would need to recreate the table
            -- For now, just add a comment that this would require table recreation
            "#)
        ));

        // Migration 3: Add version tracking for external API
        self.add_migration(Migration::new(
            3,
            "add_version_tracking",
            r#"
            CREATE TABLE IF NOT EXISTS version_info (
                component TEXT PRIMARY KEY,
                current_version TEXT NOT NULL,
                latest_version TEXT,
                last_checked INTEGER,
                update_available BOOLEAN DEFAULT 0,
                auto_update_enabled BOOLEAN DEFAULT 0
            );

            INSERT OR IGNORE INTO version_info (component, current_version, last_checked)
            VALUES ("app", "0.1.0", strftime("%s", "now"));
            "#,
            Some(r#"
            DROP TABLE IF EXISTS version_info;
            "#),
        ));

        // Migration 4: Add API configuration
        self.add_migration(Migration::new(
            4,
            "add_api_configuration",
            r#"
            CREATE TABLE IF NOT EXISTS api_config (
                id TEXT PRIMARY KEY,
                endpoint_url TEXT NOT NULL,
                api_key TEXT,
                timeout_seconds INTEGER DEFAULT 30,
                retry_attempts INTEGER DEFAULT 3,
                is_enabled BOOLEAN DEFAULT 1,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );

            INSERT OR IGNORE INTO api_config (id, endpoint_url, created_at, updated_at)
            VALUES ("bootstrap", "https://api.crail.dev/bootstrap", strftime("%s", "now"), strftime("%s", "now"));
            "#,
            Some(r#"
            DROP TABLE IF EXISTS api_config;
            "#"),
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
        // Split SQL into individual statements and execute them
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

    pub async fn rollback_migration(&self, db: &DatabaseManager, target_version: i64) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let current_version = db.get_current_version().await?;

        if target_version >= current_version {
            return Err("Target version must be lower than current".into());
        }

        let mut versions: Vec<i64> = self.migrations.keys().copied().collect();
        versions.sort();
        versions.reverse(); // Rollback in reverse order

        for version in versions {
            if version <= target_version {
                break;
            }

            if let Some(migration) = self.migrations.get(&version) {
                if let Some(down_sql) = &migration.down_sql {
                    println!("Rolling back migration v{}: {}", version, migration.name);

                    if let Err(e) = self.execute_migration_sql(db, down_sql).await {
                        eprintln!("Rollback v{} failed: {}", version, e);
                        return Err(e);
                    }

                    // Remove migration record
                    sqlx::query("DELETE FROM migrations WHERE version = ?1")
                        .bind(version)
                        .execute(&db.pool)
                        .await?;

                    println!("Rolled back migration v{}", version);
                } else {
                    eprintln!("No rollback script for migration v{}", version);
                }
            }
        }

        println!("Rollback completed to version {}", target_version);
        Ok(())
    }
}

impl Default for MigrationManager {
    fn default() -> Self {
        Self::new()
    }
}