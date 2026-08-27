use std::path::{Path, PathBuf};
use crate::error::AgentError;

pub fn safe_path(workdir: &Path, input: &str) -> Result<PathBuf, AgentError> {
    let normalized = input.replace('\\', "/");
    let path = PathBuf::from(&normalized);
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::ParentDir => return Err(AgentError::Message(format!("Path traversal not allowed: {}", input))),
            std::path::Component::RootDir => return Err(AgentError::Message(format!("Absolute paths not allowed: {}", input))),
            std::path::Component::Normal(c) => result.push(c),
            std::path::Component::Prefix(_) => return Err(AgentError::Message(format!("Absolute paths not allowed: {}", input))),
            std::path::Component::CurDir => {}
        }
    }
    Ok(workdir.join(result))
}

pub fn normalize_path(input: &str) -> String {
    input.replace('\\', "/")
}
