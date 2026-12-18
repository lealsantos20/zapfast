//! Encrypted, account-local CRM storage, independent of message history.

use std::path::Path;

use anyhow::{Result, ensure};
use rusqlite::{Connection, params};

use super::encryption;

/// A manually entered lead. No WhatsApp message content is imported.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lead {
    pub id: i64,
    pub name: String,
    pub notes: String,
    pub stage: i64,
}

/// Persistent CRM repository. Each account has a separate credential and file.
pub struct Store {
    connection: Connection,
}

impl Store {
    /// Opens the CRM in a dedicated subdirectory of the account state.
    /// A missing or inaccessible encryption key is an error, not a reset.
    pub fn open(account_state: &Path) -> Result<Self> {
        let path = account_state.join("crm").join("crm.db");
        let key = encryption::key_for(&path)?;
        Self::with_key(&path, &key)
    }

    fn with_key(path: &Path, key: &[u8; 32]) -> Result<Self> {
        let connection = encryption::open(path, key)?;
        connection.execute_batch(
            "CREATE TABLE IF NOT EXISTS leads (
                id INTEGER PRIMARY KEY,
                name TEXT NOT NULL CHECK(length(trim(name)) > 0),
                notes TEXT NOT NULL,
                stage INTEGER NOT NULL CHECK(stage BETWEEN 0 AND 4)
            );",
        )?;
        Ok(Self { connection })
    }

    /// Reads only manually entered CRM records, in stable insertion order.
    pub fn leads(&self) -> Result<Vec<Lead>> {
        let mut statement = self
            .connection
            .prepare("SELECT id, name, notes, stage FROM leads ORDER BY id")?;
        let rows = statement.query_map([], |row| {
            Ok(Lead {
                id: row.get(0)?,
                name: row.get(1)?,
                notes: row.get(2)?,
                stage: row.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Inserts a new lead in the first stage and returns its persistent ID.
    pub fn insert(&self, name: &str, notes: &str) -> Result<i64> {
        let name = name.trim();
        ensure!(!name.is_empty(), "Lead name is required");
        self.connection.execute(
            "INSERT INTO leads (name, notes, stage) VALUES (?1, ?2, 0)",
            params![name, notes],
        )?;
        Ok(self.connection.last_insert_rowid())
    }

    /// Atomically updates the notes and stage of an existing lead.
    pub fn update(&self, id: i64, notes: &str, stage: i64) -> Result<()> {
        ensure!((0..=4).contains(&stage), "Invalid lead stage");
        let changed = self.connection.execute(
            "UPDATE leads SET notes = ?1, stage = ?2 WHERE id = ?3",
            params![notes, stage, id],
        )?;
        ensure!(changed == 1, "Lead not found");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crm_persists_and_rejects_wrong_key() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("crm.db");
        let key = [7; 32];
        let store = Store::with_key(&path, &key).unwrap();
        assert!(store.insert("  ", "").is_err());
        let id = store.insert(" Example ", "fixture note").unwrap();
        store.update(id, "updated fixture", 3).unwrap();
        assert!(store.update(id, "invalid", 5).is_err());
        assert!(store.update(id + 1, "", 0).is_err());
        drop(store);
        let bytes = std::fs::read(&path).unwrap();
        assert!(!bytes.starts_with(b"SQLite format 3\0"));
        assert!(Store::with_key(&path, &[8; 32]).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        let store = Store::with_key(&path, &key).unwrap();
        assert_eq!(
            store.leads().unwrap(),
            vec![Lead {
                id,
                name: "Example".into(),
                notes: "updated fixture".into(),
                stage: 3,
            }]
        );
    }

    #[test]
    fn crm_accounts_are_isolated() {
        let dir = tempfile::tempdir().unwrap();
        let a = Store::with_key(&dir.path().join("a.db"), &[1; 32]).unwrap();
        let b = Store::with_key(&dir.path().join("b.db"), &[2; 32]).unwrap();
        a.insert("Account A fixture", "").unwrap();
        assert!(b.leads().unwrap().is_empty());
    }
}
