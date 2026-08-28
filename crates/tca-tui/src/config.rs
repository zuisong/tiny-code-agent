use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub struct AgentConfig {
    pub model: String,
    pub max_turns: usize,
    pub max_output_bytes: usize,
    pub compaction: CompactionConfig,
    pub permissions: PermissionConfig,
    pub providers: ProviderConfig,
    #[serde(default)]
    pub skills_dirs: Vec<String>,
    /// pi `toolExecution` — "sequential" | "parallel" (default parallel)
    #[serde(default)]
    pub tool_execution: String,
    /// Direct rig concurrency override (0/1 = sequential). If set, wins over tool_execution.
    #[serde(default)]
    pub tool_concurrency: Option<usize>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub struct CompactionConfig {
    pub enabled: bool,
    pub threshold_tokens: usize,
    pub retain_tail: usize,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub struct PermissionConfig {
    /// "plan" | "ask" | "allow"
    pub default_mode: String,
    #[serde(default)]
    pub allow_tools: Vec<String>,
    #[serde(default)]
    pub deny_tools: Vec<String>,
    #[serde(default)]
    pub allow_commands: Vec<String>,
    #[serde(default)]
    pub deny_commands: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq, Default)]
pub struct ProviderConfig {
    #[serde(default)]
    pub active: String,
    #[serde(default)]
    pub openai: OpenAiProviderConfig,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub struct OpenAiProviderConfig {
    pub base_url: Option<String>,
    pub api_key_env: String,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            model: "gpt-4o-mini".to_string(),
            max_turns: 32,
            max_output_bytes: 16_000,
            compaction: CompactionConfig::default(),
            permissions: PermissionConfig::default(),
            providers: ProviderConfig::default(),
            // pi parity: only project and global ~/.agents/skills (user request)
            skills_dirs: vec![".agents/skills".to_string()],
            tool_execution: "parallel".to_string(),
            tool_concurrency: None,
        }
    }
}

impl AgentConfig {
    /// Effective rig `tool_concurrency` (mirrors pi default: parallel => 4, sequential => 1)
    pub fn effective_concurrency(&self) -> usize {
        if let Some(c) = self.tool_concurrency {
            return c.max(1);
        }
        match self.tool_execution.to_lowercase().as_str() {
            "sequential" | "seq" => 1,
            _ => 4,
        }
    }
}

impl Default for CompactionConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            threshold_tokens: 120_000,
            retain_tail: 10,
        }
    }
}

impl Default for PermissionConfig {
    fn default() -> Self {
        Self {
            default_mode: "allow".to_string(),
            allow_tools: vec![],
            deny_tools: vec![],
            allow_commands: vec![],
            deny_commands: vec![],
        }
    }
}

impl Default for OpenAiProviderConfig {
    fn default() -> Self {
        Self {
            base_url: None,
            api_key_env: "OPENAI_API_KEY".to_string(),
        }
    }
}

impl AgentConfig {
    pub fn from_toml_str(s: &str) -> Result<Self> {
        Ok(toml::from_str(s)?)
    }

    pub fn load_layered(workdir: &Path) -> Result<Self> {
        let mut cfg = Self::default();

        // 1. global: ~/.tiny-code-agent/config.toml or $TINY_AGENT_HOME
        if let Some(global) = global_config_path() {
            if global.exists() {
                if let Ok(text) = std::fs::read_to_string(&global) {
                    if let Ok(loaded) = Self::from_toml_str(&text) {
                        cfg = cfg.merge(loaded);
                    }
                }
            }
        }

        // 2. workspace: <workdir>/.tiny-code-agent.toml and <workdir>/tiny-agent.toml
        for name in [".tiny-code-agent.toml", "tiny-agent.toml", ".tiny-agent.toml"] {
            let p = workdir.join(name);
            if p.exists() {
                if let Ok(text) = std::fs::read_to_string(&p) {
                    if let Ok(loaded) = Self::from_toml_str(&text) {
                        cfg = cfg.merge(loaded);
                    }
                }
            }
        }

        // 3. env overrides
        cfg.apply_env_overrides();
        Ok(cfg)
    }

    #[allow(dead_code)]
    fn merge(self, other: Self) -> Self {
        // Simple: non-default values from other override self.
        // For strings, empty means "not set"; for numbers, 0 means not set.
        let mut out = self;
        if !other.model.is_empty() && other.model != AgentConfig::default().model {
            out.model = other.model;
        }
        if other.max_turns != 0 {
            out.max_turns = other.max_turns;
        }
        if other.max_output_bytes != 0 {
            out.max_output_bytes = other.max_output_bytes;
        }
        if other.compaction != CompactionConfig::default() {
            out.compaction = other.compaction;
        }
        if other.permissions != PermissionConfig::default() {
            out.permissions = other.permissions;
        }
        if !other.skills_dirs.is_empty() {
            out.skills_dirs = other.skills_dirs;
        }
        if other.providers != ProviderConfig::default() {
            out.providers = other.providers;
        }
        if !other.tool_execution.is_empty() {
            out.tool_execution = other.tool_execution;
        }
        if other.tool_concurrency.is_some() {
            out.tool_concurrency = other.tool_concurrency;
        }
        out
    }

    fn apply_env_overrides(&mut self) {
        if let Ok(v) = std::env::var("MODEL_NAME") {
            if !v.is_empty() {
                self.model = v;
            }
        }
        if let Ok(v) = std::env::var("MAX_TURNS") {
            if let Ok(n) = v.parse::<usize>() {
                self.max_turns = n;
            }
        }
        if let Ok(v) = std::env::var("MAX_OUTPUT_TOKENS") {
            if let Ok(n) = v.parse::<usize>() {
                self.max_output_bytes = n * 4; // rough
            }
        }
        if let Ok(v) = std::env::var("OPENAI_BASE_URL") {
            if !v.is_empty() {
                self.providers.openai.base_url = Some(v);
            }
        }
        if let Ok(v) = std::env::var("TOOL_EXECUTION") {
            if !v.is_empty() {
                self.tool_execution = v;
            }
        }
        if let Ok(v) = std::env::var("TOOL_CONCURRENCY") {
            if let Ok(n) = v.parse::<usize>() {
                self.tool_concurrency = Some(n);
            }
        }
    }

    pub fn skills_search_paths(&self, workdir: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        for dir in &self.skills_dirs {
            let p = PathBuf::from(dir);
            if p.is_absolute() {
                out.push(p);
            } else {
                out.push(workdir.join(&p));
            }
        }
        // also include legacy project `skills/` for backward compat (tiny < pi)
        // but user requested only project + global ~/.agents/skills, so keep .agents/skills primary
        let legacy = workdir.join("skills");
        if !out.contains(&legacy) {
            // only add if exists to avoid noise, but include for completeness
            out.push(legacy);
        }
        // pi parity: global ~/.agents/skills (user scope) — not ~/.tiny-code-agent/skills
        if let Ok(home) = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")) {
            out.push(PathBuf::from(home).join(".agents").join("skills"));
        } else if let Some(home) = global_home() {
            // fallback to tiny home if HOME not set (e.g. CI)
            let p = home.join(".agents").join("skills");
            if !out.contains(&p) { out.push(p); }
        }
        // dedup while preserving order
        let mut seen = std::collections::HashSet::new();
        out.retain(|p| seen.insert(p.clone()));
        out
    }
}

fn global_home() -> Option<PathBuf> {
    std::env::var("TINY_AGENT_HOME")
        .ok()
        .map(PathBuf::from)
        .or_else(|| std::env::var("HOME").ok().map(|h| PathBuf::from(h).join(".tiny-code-agent")))
}

fn global_config_path() -> Option<PathBuf> {
    global_home().map(|h| h.join("config.toml"))
}

#[derive(Debug, Clone, Default)]
pub struct ConfigRegistry {
    pub inner: BTreeMap<String, AgentConfig>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_roundtrip() {
        let cfg = AgentConfig::default();
        let s = toml::to_string(&cfg).unwrap();
        let back = AgentConfig::from_toml_str(&s).unwrap();
        assert_eq!(cfg, back);
    }

    #[test]
    fn merge_overrides_model() {
        let base = AgentConfig::default();
        let other = AgentConfig {
            model: "gpt-4o".to_string(),
            ..Default::default()
        };
        let merged = base.merge(other);
        assert_eq!(merged.model, "gpt-4o");
    }
}
