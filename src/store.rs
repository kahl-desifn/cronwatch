//! SQLite persistence, so a restart does not forget which jobs are quiet.

use std::path::Path;

use anyhow::{Context, Result};
use rusqlite::{params, Connection};

use crate::check::Check;

/// The database handle.
pub struct Store {
    connection: Connection,
}

impl Store {
    /// Open (or create) the database at `path`.
    ///
    /// # Errors
    ///
    /// Returns an error when the file cannot be opened or the schema fails.
    pub fn open(path: &Path) -> Result<Self> {
        let connection =
            Connection::open(path).with_context(|| format!("opening {}", path.display()))?;
        connection.execute_batch(
            "CREATE TABLE IF NOT EXISTS checks (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                period_seconds INTEGER NOT NULL,
                grace_seconds INTEGER NOT NULL,
                webhook TEXT NOT NULL,
                last_ping INTEGER,
                last_alert INTEGER
             );",
        )?;
        Ok(Self { connection })
    }

    /// An in-memory store, for tests.
    ///
    /// # Errors
    ///
    /// Returns an error when the schema cannot be created.
    pub fn in_memory() -> Result<Self> {
        let connection = Connection::open_in_memory()?;
        connection.execute_batch(
            "CREATE TABLE checks (
                id TEXT PRIMARY KEY, name TEXT NOT NULL, period_seconds INTEGER NOT NULL,
                grace_seconds INTEGER NOT NULL, webhook TEXT NOT NULL,
                last_ping INTEGER, last_alert INTEGER
             );",
        )?;
        Ok(Self { connection })
    }

    /// Insert or replace a check.
    ///
    /// # Errors
    ///
    /// Returns an error when the write fails.
    pub fn upsert(&self, check: &Check) -> Result<()> {
        self.connection.execute(
            "INSERT INTO checks (id, name, period_seconds, grace_seconds, webhook, last_ping, last_alert)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                period_seconds = excluded.period_seconds,
                grace_seconds = excluded.grace_seconds,
                webhook = excluded.webhook",
            params![
                check.id,
                check.name,
                check.period_seconds,
                check.grace_seconds,
                check.webhook,
                check.last_ping,
                check.last_alert
            ],
        )?;
        Ok(())
    }

    /// Record a ping for a check.
    ///
    /// # Errors
    ///
    /// Returns an error when the write fails.
    pub fn ping(&self, id: &str, now: i64) -> Result<bool> {
        let changed = self.connection.execute(
            "UPDATE checks SET last_ping = ?2 WHERE id = ?1",
            params![id, now],
        )?;
        Ok(changed > 0)
    }

    /// Record that an alert was sent.
    ///
    /// # Errors
    ///
    /// Returns an error when the write fails.
    pub fn mark_alerted(&self, id: &str, now: i64) -> Result<()> {
        self.connection.execute(
            "UPDATE checks SET last_alert = ?2 WHERE id = ?1",
            params![id, now],
        )?;
        Ok(())
    }

    /// Every check, ordered by id.
    ///
    /// # Errors
    ///
    /// Returns an error when the read fails.
    pub fn all(&self) -> Result<Vec<Check>> {
        let mut statement = self.connection.prepare(
            "SELECT id, name, period_seconds, grace_seconds, webhook, last_ping, last_alert
             FROM checks ORDER BY id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(Check {
                id: row.get(0)?,
                name: row.get(1)?,
                period_seconds: row.get(2)?,
                grace_seconds: row.get(3)?,
                webhook: row.get(4)?,
                last_ping: row.get(5)?,
                last_alert: row.get(6)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
    }

    /// One check by id.
    ///
    /// # Errors
    ///
    /// Returns an error when the read fails.
    pub fn get(&self, id: &str) -> Result<Option<Check>> {
        Ok(self.all()?.into_iter().find(|check| check.id == id))
    }
}
