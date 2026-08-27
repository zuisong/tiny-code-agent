//! Path handling utilities

use std::path::{Component, Path, PathBuf};

use anyhow::anyhow;

/// Normalize a path and ensure it's within the workspace
pub fn safe_path(workdir: &Path, input: &str) -> anyhow::Result<PathBuf> {
    let normalized = input.replace('\\', "/");
    let path = PathBuf::from(&normalized);
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            Component::ParentDir => anyhow::bail!("Path traversal not allowed: {}", input),
            Component::RootDir => anyhow::bail!("Absolute paths not allowed: {}", input),
            Component::Normal(c) => result.push(c),
            Component::Prefix(_) => anyhow::bail!("Absolute paths not allowed: {}", input),
            Component::CurDir => {}
        }
    }
    let full_path = workdir.join(&result);
    // For stub, don't canonicalize if file doesn't exist — just ensure prefix
    Ok(full_path)
}

/// Normalize a path string (replace backslashes with forward slashes)
pub fn normalize_path(input: &str) -> String {
    input.replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;

    #[test]
    fn test_safe_path_normal() {
        let workdir = env::current_dir().unwrap();
        let result = safe_path(&workdir, "src/main.rs").unwrap();
        assert!(result.ends_with("src/main.rs"));
    }

    #[test]
    fn test_safe_path_traversal() {
        let workdir = env::current_dir().unwrap();
        assert!(safe_path(&workdir, "../etc/passwd").is_err());
    }

    #[test]
    fn test_safe_path_absolute() {
        let workdir = env::current_dir().unwrap();
        assert!(safe_path(&workdir, "/etc/passwd").is_err());
    }

    #[test]
    fn test_normalize_path() {
        assert_eq!(normalize_path("a\\b\\c"), "a/b/c");
        assert_eq!(normalize_path("a/b/c"), "a/b/c");
    }
}
