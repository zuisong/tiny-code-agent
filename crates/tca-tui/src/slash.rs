use tca_harness::skills::SkillRegistry;

pub fn dispatch_slash_cli(input: &str, _skills: &SkillRegistry) -> Option<String> {
    if input.starts_with("/help") {
        return Some("Available slash commands: /help, /skills, /clear".into());
    }
    if input.starts_with("/skills") {
        return Some("No skills loaded (stub)".into());
    }
    None
}

// Stub for tui's old slash helpers to keep lib compiling
pub fn slash_commands(_names: &[String]) -> Vec<SlashCommand> { vec![] }
pub fn slash_suggestions(_input: &str, _commands: &[SlashCommand]) -> Vec<AutocompleteItem> { vec![] }
pub fn apply_slash_completion(_input: &str, _item: &AutocompleteItem) -> String { String::new() }

#[derive(Debug, Clone)]
pub struct SlashCommand { pub name: String }
#[derive(Debug, Clone)]
pub struct AutocompleteItem { pub text: String }
