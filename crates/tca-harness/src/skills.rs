use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub content: String,
}

#[derive(Debug, Clone, Default)]
pub struct SkillRegistry {
    skills: Vec<Skill>,
}

impl SkillRegistry {
    pub fn load_pi(_workdir: &Path) -> Self {
        Self::default()
    }

    pub fn descriptions_for_system_prompt(&self) -> String {
        if self.skills.is_empty() {
            "No skills loaded".into()
        } else {
            self.skills
                .iter()
                .map(|s| format!("- {}: {}", s.name, s.description))
                .collect::<Vec<_>>()
                .join("\n")
        }
    }

    pub fn all(&self) -> &[Skill] {
        &self.skills
    }
}

pub fn skills_search_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(home) = dirs_next_home() {
        paths.push(home.join(".tiny-code-agent/skills"));
    }
    paths.push(PathBuf::from(".tiny-code-agent/skills"));
    paths
}

fn dirs_next_home() -> Option<PathBuf> {
    std::env::var("HOME").ok().map(PathBuf::from)
}
