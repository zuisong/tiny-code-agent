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
    pub fn load_pi(workdir: &Path) -> Self {
        let mut skills = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for dir in skills_search_paths_with_workdir(workdir) {
            if !dir.exists() || !dir.is_dir() { continue; }
            let entries = match std::fs::read_dir(&dir) {
                Ok(e) => e,
                Err(_) => continue,
            };
            for entry in entries.flatten() {
                let path = entry.path();
                // Case 1: dir with SKILL.md
                if path.is_dir() {
                    let skill_md = path.join("SKILL.md");
                    if skill_md.exists() {
                        if let Some(skill) = load_skill_from_file(&skill_md, &path) {
                            if seen.insert(skill.name.clone()) {
                                skills.push(skill);
                            }
                        }
                        continue;
                    }
                    // Also check for nested skills (one level deep) — pi does recurse
                    // For simplicity, check immediate subdirs of this dir as well
                    if let Ok(subs) = std::fs::read_dir(&path) {
                        for sub in subs.flatten() {
                            let sp = sub.path();
                            if sp.is_dir() {
                                let sm = sp.join("SKILL.md");
                                if sm.exists() {
                                    if let Some(skill) = load_skill_from_file(&sm, &sp) {
                                        if seen.insert(skill.name.clone()) {
                                            skills.push(skill);
                                        }
                                    }
                                }
                            }
                        }
                    }
                } else if path.is_file() && path.extension().map(|e| e == "md").unwrap_or(false) {
                    if let Some(skill) = load_skill_from_file(&path, &path) {
                        if seen.insert(skill.name.clone()) {
                            skills.push(skill);
                        }
                    }
                }
            }
        }
        // Sort by name for stable /skills output
        skills.sort_by(|a,b| a.name.cmp(&b.name));
        Self { skills }
    }

    /// 测试/构造用：直接给定 skill 列表。
    pub fn from_skills(skills: Vec<Skill>) -> Self {
        Self { skills }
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
    skills_search_paths_with_workdir(&std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
}

pub fn skills_search_paths_with_workdir(workdir: &Path) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    // Global: ~/.agents/skills (pi parity, user requested)
    if let Some(home) = dirs_next_home() {
        paths.push(home.join(".agents/skills"));
        // legacy tiny
        paths.push(home.join(".tiny-code-agent/skills"));
    }
    // Project: .agents/skills and .tiny-code-agent/skills
    paths.push(workdir.join(".agents/skills"));
    paths.push(workdir.join(".tiny-code-agent/skills"));
    // Also bare .agents/skills relative (for tests)
    paths.push(PathBuf::from(".agents/skills"));
    paths.push(PathBuf::from(".tiny-code-agent/skills"));
    // Deduplicate while preserving order
    let mut seen = std::collections::HashSet::new();
    paths.retain(|p| seen.insert(p.clone()));
    paths
}

fn dirs_next_home() -> Option<PathBuf> {
    std::env::var("HOME").ok().map(PathBuf::from)
        .or_else(|| std::env::var("USERPROFILE").ok().map(PathBuf::from))
}

fn load_skill_from_file(skill_md: &Path, skill_dir: &Path) -> Option<Skill> {
    let content = std::fs::read_to_string(skill_md).ok()?;
    // Name from directory name or file stem
    let name = skill_dir.file_name().and_then(|n| n.to_str()).unwrap_or("unknown").to_string();
    // Description: try frontmatter `description:` or first non-empty line after frontmatter
    let description = extract_description(&content).unwrap_or_else(|| format!("Skill {}", name));
    // Use directory name as canonical name (lowercase, no spaces)
    let name = name.to_lowercase().replace(' ', "-");
    Some(Skill { name, description, content })
}

fn extract_description(content: &str) -> Option<String> {
    // Try YAML frontmatter between --- lines
    let trimmed = content.trim_start();
    if trimmed.starts_with("---") {
        if let Some(end) = trimmed[3..].find("---") {
            let fm = &trimmed[3..3+end];
            for line in fm.lines() {
                let l = line.trim();
                if l.starts_with("description:") {
                    let desc = l.trim_start_matches("description:").trim().trim_matches('"').trim_matches('\'').trim();
                    if !desc.is_empty() { return Some(desc.to_string()); }
                }
                if l.starts_with("name:") {
                    // name is handled via dir, ignore
                }
            }
        }
    }
    // Fallback: first non-empty, non-heading line
    for line in content.lines() {
        let l = line.trim();
        if l.is_empty() || l.starts_with("---") || l.starts_with('#') { continue; }
        if l.len() > 10 { return Some(l.chars().take(80).collect()); }
    }
    None
}
