// Ported from packages/agent/src/harness/tools/file-mutation-queue.ts
// Serialize file mutations targeting the same canonical path.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use once_cell::sync::Lazy;
use tokio::sync::Mutex;

static QUEUES: Lazy<Mutex<HashMap<String, Arc<Mutex<()>>>>> = Lazy::new(|| Mutex::new(HashMap::new()));

async fn key_for_path(path: &Path) -> String {
    // Try to canonicalize; if not found, use absolute
    if let Ok(canon) = tokio::fs::canonicalize(path).await {
        canon.to_string_lossy().to_string()
    } else {
        // fallback to absolute (workdir-relative already)
        path.to_string_lossy().to_string()
    }
}

/// Serialize file mutations targeting the same path — like pi's `withFileMutationQueue`.
pub async fn with_file_mutation_queue<F, T, E>(path: &Path, f: F) -> Result<T, E>
where
    F: std::future::Future<Output = Result<T, E>>,
{
    let key = key_for_path(path).await;
    let mutex = {
        let mut map = QUEUES.lock().await;
        map.entry(key.clone()).or_insert_with(|| Arc::new(Mutex::new(()))).clone()
    };

    let _guard = mutex.lock().await;
    let result = f.await;
    // Clean up if no one else is waiting (pi deletes queue when chainedQueue is current)
    // We keep it simple: leave mutex in map (cheap), or remove if not locked.
    // To mimic pi's cleanup, we could remove if try_lock succeeds, but not needed for correctness.
    result
}
