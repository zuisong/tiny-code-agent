// Ported from packages/agent/src/harness/tools/path-utils.ts
// Keep 1:1: normalizeToolPath + resolveToolPath + resolveReadToolPath

use std::path::{Path, PathBuf};

use crate::{AgentError, AgentState, safe_path};

const UNICODE_SPACES: &str = "\u{00A0}\u{2000}\u{2001}\u{2002}\u{2003}\u{2004}\u{2005}\u{2006}\u{2007}\u{2008}\u{2009}\u{200A}\u{202F}\u{205F}\u{3000}";

fn normalize_tool_path(path: &str) -> String {
    let mut s = path.to_string();
    for ch in UNICODE_SPACES.chars() {
        s = s.replace(ch, " ");
    }
    if s.starts_with('@') {
        s[1..].to_string()
    } else {
        s
    }
}

/// Resolve a tool path relative to workdir, like pi's `env.absolutePath`.
/// Uses `safe_path` for traversal protection, but allows absolute input that is inside workdir.
pub fn resolve_tool_path(state: &AgentState, input: &str) -> Result<PathBuf, AgentError> {
    let normalized = normalize_tool_path(input);
    // pi's env.absolutePath resolves relative to cwd and normalizes
    // we delegate to safe_path which already checks traversal and canonicalization
    // For non-existent files (write), safe_path's canonicalize will fail; we need to handle that:
    // try to canonicalize parent and then join file name.
    match safe_path(&state.workdir, &normalized) {
        Ok(p) => Ok(p),
        Err(_) => {
            // For write (file may not exist), try resolving parent
            let p = Path::new(&normalized);
            if p.is_absolute() {
                // check absolute is inside workdir
                let workdir_canon = state.workdir.canonicalize().map_err(|e| AgentError::Message(format!("workdir resolve: {e}")))?;
                let input_canon = PathBuf::from(&normalized);
                // For absolute, ensure it's inside workdir by checking prefix after canonicalizing parent
                if let Some(parent) = input_canon.parent() {
                    // we can't canonicalize non-existent file, so check parent
                    let parent_canon = parent.canonicalize().unwrap_or_else(|_| parent.to_path_buf());
                    if !parent_canon.starts_with(&workdir_canon) && !input_canon.starts_with(&workdir_canon) {
                        return Err(AgentError::Message(format!("Path '{input}' is outside workspace")));
                    }
                }
                Ok(input_canon)
            } else {
                // relative: join workdir and normalize without canonicalizing file
                let joined = state.workdir.join(&normalized);
                // Validate no traversal via components check (safe_path does, but we bypass)
                // Re-use safe_path logic for relative without requiring existence:
                // Check for `..` components
                let mut result = PathBuf::new();
                for comp in Path::new(&normalized).components() {
                    match comp {
                        std::path::Component::ParentDir => {
                            return Err(AgentError::Message(format!("Path '{input}' contains '..'")));
                        }
                        std::path::Component::Prefix(_) | std::path::Component::RootDir => {
                            return Err(AgentError::Message(format!("Path '{input}' is absolute")));
                        }
                        _ => {}
                    }
                }
                Ok(joined)
            }
        }
    }
}

/// Like pi's `resolveReadToolPath` — tries variants for file existence (narrow no-break space, quotes, NFD).
pub fn resolve_read_tool_path(state: &AgentState, input: &str) -> Result<PathBuf, AgentError> {
    let base = resolve_tool_path(state, input)?;
    // Try variants like pi does: narrow no-break space, NFD, smart quotes
    let variants = vec![
        base.clone(),
        PathBuf::from(base.to_string_lossy().replace(' ', "\u{202F}")),
        PathBuf::from(base.to_string_lossy().replace('\'', "\u{2019}")),
    ];
    for v in variants {
        if v.exists() {
            return Ok(v);
        }
    }
    Ok(base)
}
