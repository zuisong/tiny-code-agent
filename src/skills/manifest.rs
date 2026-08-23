use std::{collections::BTreeMap, fs, path::Path, path::PathBuf};

use serde::{Deserialize, Serialize};

// Ported 1:1 from packages/coding-agent/src/core/skills.ts — keep discovery rules:
// - if a directory contains SKILL.md, treat it as a skill root and do not recurse further
// - otherwise, load direct .md children in the root (single-file skills)
// - recurse into subdirectories to find nested SKILL.md
// - validate name per Agent Skills spec (lowercase, 64, no --, etc.)
// Tiny scope: only project cwd/.agents/skills and global ~/.agents/skills (user request)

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

        // pi also validates that SKILL.md's parent dir name matches skill name for directory skills;
        // for single-file skills (e.g., my-skill.md in skills/ root) the check is skipped — we keep same:
        // if root contains SKILL.md, then root's file_name must match name; otherwise (single-file) skip.
        let is_skill_md = skill_md_path.file_name().and_then(|n| n.to_str()) == Some("SKILL.md");
        if is_skill_md {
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

        // For single-file skills, root is the skills dir, not the file's parent dir? Keep file's parent for consistency
        let root = if path.file_name().and_then(|n| n.to_str()) == Some("SKILL.md") {
            path.parent().unwrap_or(path).to_path_buf()
        } else {
            // single-file: root is the file's parent (skills dir)
            path.parent().unwrap_or(path).to_path_buf()
        };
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

    /// Load from a single skills directory — pi's `loadSkillsFromDir` internal.
    /// Handles both `SKILL.md` directories and single-file `*.md` in the root.
    pub fn load_dir(path: impl AsRef<Path>) -> Result<Self, SkillManifestError> {
        let mut registry = Self::new();
        let path = path.as_ref();
        if !path.exists() {
            return Ok(registry);
        }
        load_dir_recursive(path, path, &mut registry)?;
        Ok(registry)
    }

    /// Pi parity: only project `.agents/skills` + global `~/.agents/skills` (user request).
    /// `cwd` is project root. Global is `~/.agents/skills`.
    pub fn load_pi(cwd: &Path) -> Self {
        let mut registry = Self::new();
        // Global first (so project can override on collision if we insert after)
        if let Some(home) = dirs_home() {
            let global = home.join(".agents").join("skills");
            if global.exists() {
                if let Ok(r) = Self::load_dir(&global) {
                    for m in r.all() {
                        registry.register((*m).clone());
                    }
                }
            }
        }
        // Project
        let project = cwd.join(".agents").join("skills");
        if project.exists() {
            if let Ok(r) = Self::load_dir(&project) {
                for m in r.all() {
                    // project wins on name collision (override)
                    registry.manifests.insert(m.frontmatter.name.clone(), (*m).clone());
                }
            }
        }
        // Legacy `cwd/skills` kept for backward compat (tiny < pi) — only if .agents/skills didn't already provide same name
        let legacy = cwd.join("skills");
        if legacy.exists() && legacy != cwd.join(".agents").join("skills") {
            if let Ok(r) = Self::load_dir(&legacy) {
                for m in r.all() {
                    registry.manifests.entry(m.frontmatter.name.clone()).or_insert_with(|| (*m).clone());
                }
            }
        }
        registry
    }
}

fn dirs_home() -> Option<PathBuf> {
    std::env::var("HOME")
        .ok()
        .map(PathBuf::from)
        .or_else(|| std::env::var("USERPROFILE").ok().map(PathBuf::from))
}

fn load_dir_recursive(root_skills_dir: &Path, dir: &Path, registry: &mut SkillRegistry) -> Result<(), SkillManifestError> {
    // pi: if dir contains SKILL.md, treat as skill root and do not recurse further
    let skill_md = dir.join("SKILL.md");
    if skill_md.exists() {
        // Only treat as skill if dir != root_skills_dir or it's a direct SKILL.md skill
        // For the top-level skills dir itself, SKILL.md would be a single skill at root — but per pi, top-level SKILL.md is not expected;
        // we still handle it as a skill.
        match SkillManifest::from_path(&skill_md) {
            Ok(m) => {
                registry.register(m);
                return Ok(());
            }
            Err(e) => {
                // pi records diagnostic but continues; we propagate error for now, but could log
                return Err(e);
            }
        }
    }

    let entries = fs::read_dir(dir).map_err(|source| SkillManifestError::Read {
        path: dir.display().to_string(),
        source,
    })?;

    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let ft = entry.file_type().map_err(|source| SkillManifestError::Read {
            path: path.display().to_string(),
            source,
        })?;
        if ft.is_file() {
            // pi: otherwise, load direct .md children in the root (single-file skills)
            // Only for the top-level skills dir, not for nested dirs that are not skill roots
            if dir == root_skills_dir && path.extension().and_then(|e| e.to_str()) == Some("md") {
                // single-file skill: file name without .md is skill name? But we still require frontmatter name
                // pi validates name from frontmatter, not file name, so we just try to parse
                if let Ok(m) = SkillManifest::from_path(&path) {
                    // For single-file, we allow name != file name? pi does, but we keep same validation (name must be valid, no directory check)
                    registry.register(m);
                }
            }
        } else if ft.is_dir() {
            // Skip hidden and .git
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                if name.starts_with('.') && name != ".agents" {
                    continue;
                }
                if name == ".git" {
                    continue;
                }
            }
            load_dir_recursive(root_skills_dir, &path, registry)?;
        }
    }
    Ok(())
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

    #[test]
    fn load_pi_skills_from_dirs() {
        let tmp = std::env::temp_dir().join(format!("tiny-skills-test-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis()));
        let proj = tmp.join(".agents").join("skills").join("my-skill");
        std::fs::create_dir_all(&proj).unwrap();
        std::fs::write(proj.join("SKILL.md"), SAMPLE_SKILL.replace("name: rust", "name: my-skill")).unwrap();
        // single-file skill in same dir
        std::fs::write(tmp.join(".agents").join("skills").join("single.md"), SAMPLE_SKILL.replace("name: rust", "name: single")).unwrap();
        let reg = SkillRegistry::load_pi(&tmp);
        assert!(reg.get("my-skill").is_some());
        assert!(reg.get("single").is_some());
        std::fs::remove_dir_all(&tmp).ok();
    }
}
