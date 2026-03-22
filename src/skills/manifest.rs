use std::{collections::BTreeMap, fs, path::Path, path::PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, thiserror::Error)]
pub enum SkillManifestError {
    #[error("failed to read skill manifest {path}: {source}")]
    Read {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("skill file {path} is missing YAML frontmatter")]
    MissingFrontmatter { path: String },
    #[error("failed to parse skill frontmatter {path}: {source}")]
    ParseFrontmatter {
        path: String,
        #[source]
        source: serde_yaml::Error,
    },
    #[error("invalid skill name `{name}` in {path}")]
    InvalidName { path: String, name: String },
    #[error("skill name `{name}` does not match parent directory `{directory}` in {path}")]
    DirectoryMismatch {
        path: String,
        name: String,
        directory: String,
    },
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct SkillFrontmatter {
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub license: Option<String>,
    #[serde(default)]
    pub compatibility: Option<String>,
    #[serde(default)]
    pub metadata: BTreeMap<String, String>,
    #[serde(rename = "allowed-tools", default)]
    pub allowed_tools: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillManifest {
    pub root: PathBuf,
    pub skill_md_path: PathBuf,
    pub frontmatter: SkillFrontmatter,
    pub instructions: String,
}

impl SkillManifest {
    pub fn from_skill_markdown(
        input: &str,
        root: PathBuf,
        skill_md_path: PathBuf,
    ) -> Result<Self, SkillManifestError> {
        let (frontmatter, instructions) =
            parse_skill_markdown(input).ok_or_else(|| SkillManifestError::MissingFrontmatter {
                path: skill_md_path.display().to_string(),
            })?;

        let frontmatter: SkillFrontmatter =
            serde_yaml::from_str(frontmatter).map_err(|source| {
                SkillManifestError::ParseFrontmatter {
                    path: skill_md_path.display().to_string(),
                    source,
                }
            })?;

        validate_skill_name(&frontmatter.name).map_err(|_| SkillManifestError::InvalidName {
            path: skill_md_path.display().to_string(),
            name: frontmatter.name.clone(),
        })?;

        let directory = root
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
            .to_string();

        if frontmatter.name != directory {
            return Err(SkillManifestError::DirectoryMismatch {
                path: skill_md_path.display().to_string(),
                name: frontmatter.name.clone(),
                directory,
            });
        }

        Ok(Self {
            root,
            skill_md_path,
            frontmatter,
            instructions: instructions.trim().to_string(),
        })
    }

    pub fn from_path(path: impl AsRef<Path>) -> Result<Self, SkillManifestError> {
        let path = path.as_ref();
        let text = fs::read_to_string(path).map_err(|source| SkillManifestError::Read {
            path: path.display().to_string(),
            source,
        })?;

        let root = path.parent().unwrap_or(path).to_path_buf();
        Self::from_skill_markdown(&text, root, path.to_path_buf())
    }

    pub fn allowed_tools(&self) -> Vec<&str> {
        self.frontmatter
            .allowed_tools
            .as_deref()
            .map(|tools| tools.split_whitespace().collect())
            .unwrap_or_default()
    }
}

#[derive(Debug, Clone, Default)]
pub struct SkillRegistry {
    manifests: BTreeMap<String, SkillManifest>,
}

impl SkillRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, manifest: SkillManifest) -> Option<SkillManifest> {
        self.manifests
            .insert(manifest.frontmatter.name.clone(), manifest)
    }

    pub fn get(&self, name: &str) -> Option<&SkillManifest> {
        self.manifests.get(name)
    }

    pub fn all(&self) -> Vec<&SkillManifest> {
        self.manifests.values().collect()
    }

    pub fn descriptions_for_system_prompt(&self) -> String {
        if self.manifests.is_empty() {
            return "(no skills available)".to_string();
        }

        self.manifests
            .values()
            .map(|skill| {
                format!(
                    "  - {}: {}",
                    skill.frontmatter.name, skill.frontmatter.description
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn load_dir(path: impl AsRef<Path>) -> Result<Self, SkillManifestError> {
        let mut registry = Self::new();
        let path = path.as_ref();

        if !path.exists() {
            return Ok(registry);
        }

        let mut dirs: Vec<PathBuf> = fs::read_dir(path)
            .map_err(|source| SkillManifestError::Read {
                path: path.display().to_string(),
                source,
            })?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect();

        dirs.sort();

        for dir in dirs {
            let skill_md = dir.join("SKILL.md");
            if skill_md.exists() {
                registry.register(SkillManifest::from_path(skill_md)?);
            }
        }

        Ok(registry)
    }
}

fn parse_skill_markdown(input: &str) -> Option<(&str, &str)> {
    let trimmed = input.trim_start_matches('\u{feff}');
    let remainder = trimmed.strip_prefix("---\n")?;
    let (frontmatter, body) = remainder.split_once("\n---\n")?;
    Some((frontmatter, body))
}

fn validate_skill_name(name: &str) -> Result<(), ()> {
    if name.is_empty() || name.len() > 64 {
        return Err(());
    }

    if name.starts_with('-') || name.ends_with('-') || name.contains("--") {
        return Err(());
    }

    if !name
        .chars()
        .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
    {
        return Err(());
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_SKILL: &str = r#"---
name: rust
description: Rust development workflows
license: MIT
compatibility: Requires cargo
allowed-tools: Bash(cargo:*) Read
metadata:
  author: tiny-code-agent
---

# Rust Skill

Use this skill when working on Rust projects.
"#;

    #[test]
    fn parse_skill_manifest() {
        let manifest = SkillManifest::from_skill_markdown(
            SAMPLE_SKILL,
            PathBuf::from("rust"),
            PathBuf::from("rust/SKILL.md"),
        )
        .expect("manifest should parse");

        assert_eq!(manifest.frontmatter.name, "rust");
        assert_eq!(manifest.frontmatter.license.as_deref(), Some("MIT"));
        assert_eq!(manifest.allowed_tools(), vec!["Bash(cargo:*)", "Read"]);
        assert!(manifest.instructions.contains("Use this skill"));
    }

    #[test]
    fn registry_register_and_get() {
        let manifest = SkillManifest::from_skill_markdown(
            SAMPLE_SKILL,
            PathBuf::from("rust"),
            PathBuf::from("rust/SKILL.md"),
        )
        .expect("manifest should parse");
        let mut registry = SkillRegistry::new();
        registry.register(manifest);

        let loaded = registry.get("rust").expect("skill should exist");
        assert_eq!(loaded.frontmatter.description, "Rust development workflows");
    }

    #[test]
    fn reject_invalid_skill_name() {
        let invalid = SAMPLE_SKILL.replace("name: rust", "name: Rust");
        let error = SkillManifest::from_skill_markdown(
            &invalid,
            PathBuf::from("rust"),
            PathBuf::from("rust/SKILL.md"),
        )
        .expect_err("invalid name should fail");

        assert!(matches!(error, SkillManifestError::InvalidName { .. }));
    }
}
