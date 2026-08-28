use tca_harness::skills::SkillRegistry;

/// Slash 命令分类，供 REPL 分流。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplSlash {
    Help,
    Clear,
    Exit,
    PickSkill,
    Unknown(String),
}

pub fn classify_slash(input: &str) -> ReplSlash {
    match input {
        "/help" => ReplSlash::Help,
        "/clear" => ReplSlash::Clear,
        "/exit" | "/quit" => ReplSlash::Exit,
        "/skills" | "/plan" | "/skill" => ReplSlash::PickSkill,
        s if s.starts_with('/') => ReplSlash::Unknown(s.to_string()),
        _ => ReplSlash::Unknown(input.to_string()),
    }
}

/// skill 选择器的展示项："name — description"。
pub fn skill_choice_labels(skills: &SkillRegistry) -> Vec<String> {
    skills
        .all()
        .iter()
        .map(|s| format!("{} — {}", s.name, s.description))
        .collect()
}

/// 单次调用（非交互 CLI）的 slash 派发。
pub fn dispatch_slash_cli(input: &str, _skills: &SkillRegistry) -> Option<String> {
    if input.starts_with("/help") {
        return Some("Available slash commands: /help, /skills, /clear".into());
    }
    if input.starts_with("/skills") {
        return Some("No skills loaded (stub)".into());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use tca_harness::skills::Skill;

    fn reg() -> SkillRegistry {
        SkillRegistry::from_skills(vec![
            Skill { name: "commit".into(), description: "git commit".into(), content: String::new() },
            Skill { name: "rust".into(), description: "rust tips".into(), content: String::new() },
        ])
    }

    #[test]
    fn classify_variants() {
        assert_eq!(classify_slash("/help"), ReplSlash::Help);
        assert_eq!(classify_slash("/clear"), ReplSlash::Clear);
        assert_eq!(classify_slash("/exit"), ReplSlash::Exit);
        assert_eq!(classify_slash("/quit"), ReplSlash::Exit);
        assert_eq!(classify_slash("/skills"), ReplSlash::PickSkill);
        assert_eq!(classify_slash("/plan"), ReplSlash::PickSkill);
        assert_eq!(classify_slash("/skill"), ReplSlash::PickSkill);
        assert_eq!(classify_slash("/foo"), ReplSlash::Unknown("/foo".into()));
        assert_eq!(classify_slash("hello"), ReplSlash::Unknown("hello".into()));
    }

    #[test]
    fn labels_match_skills() {
        let reg = reg();
        let labels = skill_choice_labels(&reg);
        assert_eq!(labels, vec!["commit — git commit", "rust — rust tips"]);
        assert_eq!(labels.len(), reg.all().len());
    }
}
