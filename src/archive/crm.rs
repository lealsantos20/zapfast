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
    pub chat_id: Option<String>,
}

/// The file has its own keyring entry, independent of the message archive.
pub fn database_path(account_state: &Path) -> std::path::PathBuf {
    account_state.join("crm").join("crm.db")
}

/// Persistent CRM repository. Each account has a separate credential and file.
pub struct Store {
    connection: Connection,
    owner: String,
}

impl Store {
    /// Opens the CRM in a dedicated subdirectory of the account state.
    /// A missing or inaccessible encryption key is an error, not a reset.
    pub fn open(account_state: &Path, owner: &str) -> Result<Self> {
        let path = database_path(account_state);
        let key = encryption::key_for(&path)?;
        Self::with_key(&path, &key, owner)
    }

    fn with_key(path: &Path, key: &[u8; 32], owner: &str) -> Result<Self> {
        ensure!(
            !owner.is_empty() && owner.bytes().all(|b| b.is_ascii_digit()),
            "Invalid CRM owner"
        );
        let connection = encryption::open(path, key)?;
        connection.execute_batch(
            "CREATE TABLE IF NOT EXISTS leads (
                id INTEGER PRIMARY KEY,
                owner TEXT NOT NULL,
                name TEXT NOT NULL CHECK(length(trim(name)) > 0),
                notes TEXT NOT NULL,
                stage INTEGER NOT NULL CHECK(stage BETWEEN 0 AND 4)
            );
            CREATE INDEX IF NOT EXISTS leads_owner ON leads(owner, id);",
        )?;
        let has_chat_id = {
            let mut statement = connection.prepare("PRAGMA table_info(leads)")?;
            let names = statement.query_map([], |row| row.get::<_, String>(1))?;
            names
                .collect::<rusqlite::Result<Vec<_>>>()?
                .iter()
                .any(|name| name == "chat_id")
        };
        if !has_chat_id {
            connection.execute_batch("ALTER TABLE leads ADD COLUMN chat_id TEXT;")?;
        }
        connection.execute_batch(
            "CREATE UNIQUE INDEX IF NOT EXISTS leads_owner_chat ON leads(owner, chat_id);",
        )?;
        Ok(Self {
            connection,
            owner: owner.to_owned(),
        })
    }

    /// Reads only manually entered CRM records, in stable insertion order.
    pub fn leads(&self) -> Result<Vec<Lead>> {
        let mut statement = self.connection.prepare(
            "SELECT id, name, notes, stage, chat_id FROM leads WHERE owner = ?1 ORDER BY id",
        )?;
        let rows = statement.query_map([&self.owner], |row| {
            Ok(Lead {
                id: row.get(0)?,
                name: row.get(1)?,
                notes: row.get(2)?,
                stage: row.get(3)?,
                chat_id: row.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Inserts a new lead in the first stage and returns its persistent ID.
    pub fn insert(&self, name: &str, notes: &str) -> Result<i64> {
        let name = name.trim();
        ensure!(!name.is_empty(), "Lead name is required");
        self.connection.execute(
            "INSERT INTO leads (owner, name, notes, stage) VALUES (?1, ?2, ?3, 0)",
            params![self.owner, name, notes],
        )?;
        Ok(self.connection.last_insert_rowid())
    }

    /// Creates or retrieves a lead linked to an explicitly selected conversation.
    pub fn insert_linked(&self, name: &str, chat_id: &str) -> Result<Lead> {
        ensure!(!name.trim().is_empty(), "Lead name is required");
        ensure!(!chat_id.trim().is_empty(), "Chat ID is required");
        self.connection.execute(
            "INSERT INTO leads (owner, name, notes, stage, chat_id) VALUES (?1, ?2, '', 0, ?3) ON CONFLICT(owner, chat_id) DO NOTHING",
            params![self.owner, name.trim(), chat_id],
        )?;
        self.leads()?
            .into_iter()
            .find(|lead| lead.chat_id.as_deref() == Some(chat_id))
            .ok_or_else(|| anyhow::anyhow!("Linked lead not found"))
    }

    /// Atomically updates the editable fields without changing the chat link.
    pub fn update(&self, id: i64, name: &str, notes: &str, stage: i64) -> Result<()> {
        let name = name.trim();
        ensure!(!name.is_empty(), "Lead name is required");
        ensure!((0..=4).contains(&stage), "Invalid lead stage");
        let changed = self.connection.execute(
            "UPDATE leads SET name = ?1, notes = ?2, stage = ?3 WHERE id = ?4 AND owner = ?5",
            params![name, notes, stage, id, self.owner],
        )?;
        ensure!(changed == 1, "Lead not found");
        Ok(())
    }

    /// Deletes only the account's CRM record. The WhatsApp chat is untouched.
    pub fn delete(&self, id: i64) -> Result<()> {
        let changed = self.connection.execute(
            "DELETE FROM leads WHERE id = ?1 AND owner = ?2",
            params![id, self.owner],
        )?;
        ensure!(changed == 1, "Lead not found");
        Ok(())
    }
}

/// Work requested by the CRM view. No operation accesses chat history.
#[derive(Clone, PartialEq)]
pub enum Operation {
    Load,
    Delete {
        id: i64,
    },
    Add {
        name: String,
        notes: String,
    },
    AddLinked {
        name: String,
        chat_id: String,
    },
    Update {
        id: i64,
        name: String,
        notes: String,
        stage: i64,
    },
}

#[derive(Clone, PartialEq)]
pub struct Request {
    pub owner: String,
    pub token: u64,
    pub operation: Operation,
}

impl std::fmt::Debug for Request {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Do not include the account number or lead details in diagnostics.
        f.debug_struct("CrmRequest")
            .field("token", &self.token)
            .finish()
    }
}

pub enum Change {
    Loaded(Vec<Lead>),
    Deleted {
        id: i64,
    },
    Added(Lead),
    Updated {
        id: i64,
        name: String,
        notes: String,
        stage: i64,
    },
}

pub struct Response {
    pub owner: String,
    pub token: u64,
    pub result: std::result::Result<Change, ()>,
}

impl std::fmt::Debug for Response {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CrmResponse")
            .field("token", &self.token)
            .finish()
    }
}

/// Called on the account worker. Recheck the authenticated account before
/// opening the keyring or touching a file, including delayed UI requests.
pub fn execute(account_state: &Path, owner: Option<&str>, request: Request) -> Response {
    let result = if owner == Some(request.owner.as_str()) {
        Store::open(account_state, &request.owner)
            .and_then(|store| store.apply(request.operation))
            .map_err(|_| ())
    } else {
        Err(())
    };
    Response {
        owner: request.owner,
        token: request.token,
        result,
    }
}

impl Store {
    fn apply(&self, operation: Operation) -> Result<Change> {
        Ok(match operation {
            Operation::Load => Change::Loaded(self.leads()?),
            Operation::Delete { id } => {
                self.delete(id)?;
                Change::Deleted { id }
            }
            Operation::Add { name, notes } => {
                let id = self.insert(&name, &notes)?;
                Change::Added(Lead {
                    id,
                    name: name.trim().to_owned(),
                    notes,
                    stage: 0,
                    chat_id: None,
                })
            }
            Operation::AddLinked { name, chat_id } => {
                Change::Added(self.insert_linked(&name, &chat_id)?)
            }
            Operation::Update {
                id,
                name,
                notes,
                stage,
            } => {
                self.update(id, &name, &notes, stage)?;
                Change::Updated {
                    id,
                    name: name.trim().to_owned(),
                    notes,
                    stage,
                }
            }
        })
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
        let store = Store::with_key(&path, &key, "111").unwrap();
        assert!(store.insert("  ", "").is_err());
        let id = store.insert(" Example ", "fixture note").unwrap();
        store.update(id, " Example ", "updated fixture", 3).unwrap();
        assert!(store.update(id, "  ", "invalid", 0).is_err());
        assert!(store.update(id, "Example", "invalid", 5).is_err());
        assert!(store.update(id + 1, "Example", "", 0).is_err());
        drop(store);
        let bytes = std::fs::read(&path).unwrap();
        assert!(!bytes.starts_with(b"SQLite format 3\0"));
        assert!(Store::with_key(&path, &[8; 32], "111").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        let store = Store::with_key(&path, &key, "111").unwrap();
        assert_eq!(
            store.leads().unwrap(),
            vec![Lead {
                id,
                name: "Example".into(),
                notes: "updated fixture".into(),
                stage: 3,
                chat_id: None,
            }]
        );
    }

    #[test]
    fn crm_accounts_are_isolated() {
        let dir = tempfile::tempdir().unwrap();
        let a = Store::with_key(&dir.path().join("a.db"), &[1; 32], "111").unwrap();
        let b = Store::with_key(&dir.path().join("b.db"), &[2; 32], "111").unwrap();
        a.insert("Account A fixture", "").unwrap();
        assert!(b.leads().unwrap().is_empty());
    }

    #[test]
    fn relinking_same_slot_does_not_expose_previous_owner() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("crm.db");
        let key = [7; 32];
        let a = Store::with_key(&path, &key, "111").unwrap();
        let id = a.insert("First owner fixture", "").unwrap();
        drop(a);
        let b = Store::with_key(&path, &key, "222").unwrap();
        assert!(b.leads().unwrap().is_empty());
        assert!(b.update(id, "Example", "wrong owner", 3).is_err());
        assert!(b.delete(id).is_err());
        b.insert("Second owner fixture", "").unwrap();
        drop(b);
        let a = Store::with_key(&path, &key, "111").unwrap();
        assert_eq!(a.leads().unwrap().len(), 1);
        assert_eq!(a.leads().unwrap()[0].id, id);
    }

    #[test]
    fn linked_leads_are_unique_per_owner() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("crm.db");
        let store = Store::with_key(&path, &[7; 32], "111").unwrap();
        let first = store
            .insert_linked("Example", "fixture@s.whatsapp.net")
            .unwrap();
        let again = store
            .insert_linked("Other", "fixture@s.whatsapp.net")
            .unwrap();
        assert_eq!(first, again);
        store.update(first.id, " Renamed ", "notes", 2).unwrap();
        let renamed = store.leads().unwrap().pop().unwrap();
        assert_eq!(renamed.name, "Renamed");
        assert_eq!(renamed.chat_id, first.chat_id);
        assert_eq!(renamed.stage, 2);
        assert_eq!(store.leads().unwrap().len(), 1);
        let other = Store::with_key(&path, &[7; 32], "222").unwrap();
        assert_ne!(
            other
                .insert_linked("Example", "fixture@s.whatsapp.net")
                .unwrap()
                .id,
            first.id
        );
    }

    #[test]
    fn deleting_a_linked_lead_allows_recreation() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::with_key(&dir.path().join("crm.db"), &[7; 32], "111").unwrap();
        let lead = store
            .insert_linked("Example", "fixture@s.whatsapp.net")
            .unwrap();
        store.delete(lead.id).unwrap();
        assert!(store.leads().unwrap().is_empty());
        assert!(store.delete(lead.id).is_err());
        let recreated = store
            .insert_linked("Example", "fixture@s.whatsapp.net")
            .unwrap();
        assert_eq!(recreated.chat_id, lead.chat_id);
    }

    #[test]
    fn stale_request_never_opens_storage() {
        let dir = tempfile::tempdir().unwrap();
        let request = Request {
            owner: "111".into(),
            token: 1,
            operation: Operation::Load,
        };
        assert!(execute(dir.path(), Some("222"), request).result.is_err());
        assert!(!database_path(dir.path()).exists());
    }
}
