use tca_harness::skills::SkillRegistry;

// Port of pi-oxidized/crates/pi/src/core/resources/slash.rs BUILTIN_STATIC (22)
const BUILTIN: &[(&str, &str)] = &[
    ("settings", "Open settings menu"),
    ("model", "Select model (opens selector UI)"),
    ("scoped-models", "Enable/disable models for Ctrl+P cycling"),
    ("export", "Export session (HTML default, or specify path: .html/.jsonl)"),
    ("import", "Import and resume a session from a JSONL file"),
    ("share", "Share session as a secret GitHub gist"),
    ("copy", "Copy last agent message to clipboard"),
    ("name", "Set session display name"),
    ("session", "Show session info and stats"),
    ("changelog", "Show changelog entries"),
    ("hotkeys", "Show all keyboard shortcuts"),
    ("fork", "Create a new fork from a previous user message"),
    ("clone", "Duplicate the current session at the current position"),
    ("tree", "Navigate session tree (switch branches)"),
    ("trust", "Save project trust decision for future sessions"),
    ("login", "Configure provider authentication"),
    ("logout", "Remove provider authentication"),
    ("new", "Start a new session"),
    ("compact", "Manually compact the session context"),
    ("resume", "Resume a different session"),
    ("reload", "Reload keybindings, extensions, skills, prompts, themes, and context files"),
    ("quit", "Quit tiny-code-agent"),
    ("help", "Show help for slash commands"),
    ("clear", "Clear messages (local)"),
    ("skills", "List available skills"),
    ("tools", "List available tools"),
];

pub fn dispatch_slash_cli(input: &str, skills: &SkillRegistry) -> Option<String> {
    let trimmed = input.trim();
    if trimmed == "/help" || trimmed.starts_with("/help ") {
        let mut out = String::from("Available slash commands:\n");
        for (name, desc) in BUILTIN {
            out.push_str(&format!("  /{:<15} — {}\n", name, desc));
        }
        return Some(out);
    }
    if trimmed == "/skills" || trimmed.starts_with("/skills ") {
        let all = skills.all();
        if all.is_empty() {
            return Some("No skills loaded.".into());
        }
        let mut out = String::from("Skills:\n");
        for s in all {
            out.push_str(&format!("  - {}: {}\n", s.name, s.description.lines().next().unwrap_or(""))); 
        }
        return Some(out);
    }
    if trimmed == "/clear" { return Some("__CLEAR__".into()); }
    if trimmed == "/tools" { return Some("Tools: bash, read, write, edit, delete_file, create_directory, move_file, list_files, search_files, load_skill (via harness)".into()); }
    // For the remaining 22, return a stub that will be handled by the TUI's ViewState/overlay
    // The TUI's run_loop will match these and show a placeholder; real pi would route via SessionHost
    for (name, _) in BUILTIN {
        if trimmed == format!("/{}", name) || trimmed.starts_with(&format!("/{} ", name)) {
            return Some(format!("(slash /{} — pi-oxidized parity: would dispatch via SessionHost::{})", name, name));
        }
    }
    None
}

pub fn slash_commands(_names: &[String]) -> Vec<SlashCommand> {
    BUILTIN.iter().map(|(n, d)| SlashCommand { name: n.to_string(), description: d.to_string() }).collect()
}
pub fn slash_suggestions(input: &str, commands: &[SlashCommand]) -> Vec<AutocompleteItem> {
    if !input.starts_with('/') { return vec![]; }
    let prefix = input.trim_start_matches('/');
    commands.iter().filter(|c| c.name.starts_with(prefix)).map(|c| AutocompleteItem { text: format!("/{}", c.name), description: c.description.clone() }).collect()
}
pub fn apply_slash_completion(_input: &str, item: &AutocompleteItem) -> String { item.text.clone() }

#[derive(Debug, Clone)]
pub struct SlashCommand { pub name: String, pub description: String }
#[derive(Debug, Clone)]
pub struct AutocompleteItem { pub text: String, pub description: String }
