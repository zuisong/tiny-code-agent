use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};

use super::types::SessionEntry;

pub trait SessionStore: Send + Sync {
    fn append(&self, entry: &SessionEntry) -> Result<()>;
    fn read_all(&self) -> Result<Vec<SessionEntry>>;
    fn len(&self) -> Result<usize>;
    fn is_empty(&self) -> Result<bool> {
        Ok(self.len()? == 0)
    }
}

#[derive(Debug, Clone, Default)]
pub struct MemoryStore {
    entries: Arc<Mutex<Vec<SessionEntry>>>,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self {
            entries: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

impl SessionStore for MemoryStore {
    fn append(&self, entry: &SessionEntry) -> Result<()> {
        self.entries.lock().unwrap().push(entry.clone());
        Ok(())
    }

    fn read_all(&self) -> Result<Vec<SessionEntry>> {
        Ok(self.entries.lock().unwrap().clone())
    }

    fn len(&self) -> Result<usize> {
        Ok(self.entries.lock().unwrap().len())
    }
}

pub struct JsonlStore {
    path: PathBuf,
    lock: Mutex<()>,
}

impl JsonlStore {
    pub fn new(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("failed to create session dir {}", parent.display()))?;
        }
        if !path.exists() {
            File::create(&path).with_context(|| format!("failed to create {}", path.display()))?;
        }
        Ok(Self {
            path,
            lock: Mutex::new(()),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl SessionStore for JsonlStore {
    fn append(&self, entry: &SessionEntry) -> Result<()> {
        let _guard = self.lock.lock().unwrap();
        let mut file = OpenOptions::new()
            .append(true)
            .open(&self.path)
            .with_context(|| format!("failed to open {}", self.path.display()))?;
        let line = serde_json::to_string(entry).context("failed to serialize entry")?;
        writeln!(file, "{line}").context("failed to write entry")?;
        file.flush().ok();
        Ok(())
    }

    fn read_all(&self) -> Result<Vec<SessionEntry>> {
        let file = File::open(&self.path)
            .with_context(|| format!("failed to open {}", self.path.display()))?;
        let reader = BufReader::new(file);
        let mut entries = Vec::new();
        for line in reader.lines() {
            let line = line.context("failed to read line")?;
            if line.trim().is_empty() {
                continue;
            }
            let entry: SessionEntry =
                serde_json::from_str(&line).context("failed to parse session entry")?;
            entries.push(entry);
        }
        Ok(entries)
    }

    fn len(&self) -> Result<usize> {
        Ok(self.read_all()?.len())
    }
}

/// Registry of sessions by id (mirrors pi's Session store discovery)
#[derive(Default)]
pub struct SessionRegistry {
    sessions: BTreeMap<String, PathBuf>,
    base_dir: Option<PathBuf>,
}

impl SessionRegistry {
    pub fn new(base_dir: Option<PathBuf>) -> Self {
        Self {
            sessions: BTreeMap::new(),
            base_dir,
        }
    }

    pub fn discover(base_dir: &Path) -> Result<Self> {
        let mut reg = Self::new(Some(base_dir.to_path_buf()));
        if !base_dir.exists() {
            return Ok(reg);
        }
        for entry in std::fs::read_dir(base_dir).context("failed to read session base dir")? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "jsonl") {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    reg.sessions.insert(stem.to_string(), path);
                }
            }
        }
        Ok(reg)
    }

    pub fn list_ids(&self) -> Vec<String> {
        self.sessions.keys().cloned().collect()
    }
}
