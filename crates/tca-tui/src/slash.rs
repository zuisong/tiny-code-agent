use tca_harness::skills::SkillRegistry;

pub fn dispatch_slash_cli(input: &str, _skills: &SkillRegistry) -> Option<String> {
    if input.starts_with("/help") {
        return Some("Available slash commands: /help, /skills, /compact".into());
    }
    if input.starts_with("/skills") {
        return Some("No skills loaded (stub)".into());
    }
    None
}
