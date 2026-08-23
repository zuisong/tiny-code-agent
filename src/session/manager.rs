use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use anyhow::Result;
use rig::completion::Message;

use super::store::{JsonlStore, SessionStore};
use super::types::{EntryType, SessionEntry};

static SEQ: AtomicU64 = AtomicU64::new(1);

fn next_seq() -> u64 {
    SEQ.fetch_add(1, Ordering::Relaxed)
}

fn new_id() -> String {
    // simple ulid-like id using timestamp + seq
    format!("{:x}-{:06x}", now_ms(), next_seq() % 0xffffff)
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Manages a single lane's transcript with pluggable storage (memory or jsonl).
/// Mirrors pi's `AgentHarness` lane + `Session` persistence in a simplified form.
pub struct SessionManager {
    pub lane: String,
    pub store: Arc<dyn SessionStore>,
    pub leaf_id: Option<String>,
}

impl SessionManager {
    pub fn new(lane: impl Into<String>, store: Arc<dyn SessionStore>) -> Self {
        Self {
            lane: lane.into(),
            store,
            leaf_id: None,
        }
    }

    pub fn with_jsonl(lane: impl Into<String>, path: impl AsRef<Path>) -> Result<Self> {
        let store = Arc::new(JsonlStore::new(path)?);
        Ok(Self::new(lane, store))
    }

    /// Resume from existing jsonl file by replaying entries
    pub fn resume_from(path: impl AsRef<Path>, lane: impl Into<String>) -> Result<Self> {
        let lane = lane.into();
        let store: Arc<dyn SessionStore> = Arc::new(JsonlStore::new(&path)?);
        let entries = store.read_all()?;
        let leaf_id = entries.last().map(|e| e.id.clone());
        if let Some(max_seq) = entries.iter().map(|e| e.seq).max() {
            SEQ.store(max_seq + 1, Ordering::Relaxed);
        }
        Ok(Self {
            lane,
            store,
            leaf_id,
        })
    }

    /// Append a user/assistant message as an entry and return it
    pub fn append_message(&mut self, role: &str, content: &str) -> Result<SessionEntry> {
        let entry = SessionEntry::new_message(&self.lane, new_id(), next_seq(), role, content);
        self.leaf_id = Some(entry.id.clone());
        self.store.append(&entry)?;
        Ok(entry)
    }

    pub fn append_tool_call(
        &mut self,
        tool_name: &str,
        args: &serde_json::Value,
        call_id: &str,
    ) -> Result<SessionEntry> {
        let entry =
            SessionEntry::new_tool_call(&self.lane, new_id(), next_seq(), tool_name, args, call_id);
        self.leaf_id = Some(entry.id.clone());
        self.store.append(&entry)?;
        Ok(entry)
    }

    pub fn append_tool_result(
        &mut self,
        tool_name: &str,
        result: &str,
        is_error: bool,
    ) -> Result<SessionEntry> {
        let entry =
            SessionEntry::new_tool_result(&self.lane, new_id(), next_seq(), tool_name, result, is_error);
        self.leaf_id = Some(entry.id.clone());
        self.store.append(&entry)?;
        Ok(entry)
    }

    pub fn append_compaction(&mut self, summary: &str, tokens_before: usize) -> Result<SessionEntry> {
        let entry =
            SessionEntry::new_compaction(&self.lane, new_id(), next_seq(), summary, tokens_before);
        self.leaf_id = Some(entry.id.clone());
        self.store.append(&entry)?;
        Ok(entry)
    }

    /// Convert persisted entries into rig `Message` history (lossy but usable for resumption)
    pub fn to_messages(&self) -> Result<Vec<Message>> {
        let entries = self.store.read_all()?;
        let mut messages = Vec::new();
        for e in entries {
            match e.entry_type {
                EntryType::Message => {
                    let role = e.data.get("role").and_then(|v| v.as_str()).unwrap_or("user");
                    let content = e
                        .data
                        .get("content")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default();
                    match role {
                        "user" => messages.push(Message::user(content)),
                        "assistant" => messages.push(Message::assistant(content)),
                        _ => messages.push(Message::user(content)),
                    }
                }
                EntryType::Compaction => {
                    let summary = e
                        .data
                        .get("summary")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default();
                    messages.push(Message::user(format!("[compaction summary]\n{summary}")));
                }
                _ => {}
            }
        }
        Ok(messages)
    }

    /// Number of persisted entries
    pub fn len(&self) -> Result<usize> {
        self.store.len()
    }

    /// Session file location for jsonl stores
    pub fn replay_entries(&self) -> Result<Vec<SessionEntry>> {
        self.store.read_all()
    }
}

/// Helper to pick session dir:  $XDG_DATA_HOME / ~/.tiny-code-agent/sessions
pub fn default_session_dir() -> PathBuf {
    if let Some(dir) = dirs_next() {
        dir.join("sessions")
    } else {
        PathBuf::from(".tiny-code-agent/sessions")
    }
}

fn dirs_next() -> Option<PathBuf> {
    std::env::var("TINY_AGENT_HOME")
        .ok()
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var("HOME")
                .ok()
                .map(|h| PathBuf::from(h).join(".tiny-code-agent"))
        })
}

/// Build a session path for a given id or generate one
pub fn session_path_for(id: &str) -> PathBuf {
    default_session_dir().join(format!("{id}.jsonl"))
}

pub fn generate_session_id() -> String {
    // 8-char hex id
    format!("{:08x}", now_ms() & 0xffffffff)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::MemoryStore;

    #[test]
    fn append_and_replay() {
        let store: Arc<dyn SessionStore> = Arc::new(MemoryStore::new());
        let mut mgr = SessionManager::new("main", store);
        mgr.append_message("user", "hello").unwrap();
        mgr.append_message("assistant", "hi").unwrap();
        assert_eq!(mgr.len().unwrap(), 2);
        let msgs = mgr.to_messages().unwrap();
        assert_eq!(msgs.len(), 2);
    }

    #[test]
    fn jsonl_roundtrip() {
        let dir = std::env::temp_dir().join(format!("tiny-test-{}", now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("test.jsonl");
        let mut mgr = SessionManager::with_jsonl("main", &path).unwrap();
        mgr.append_message("user", "hello jsonl").unwrap();
        mgr.append_compaction("summary here", 1000).unwrap();
        let entries = mgr.replay_entries().unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[1].entry_type, EntryType::Compaction);
        std::fs::remove_dir_all(&dir).ok();
    }
}
