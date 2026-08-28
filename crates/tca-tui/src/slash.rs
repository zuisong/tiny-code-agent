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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlashAction {
    Message(String),
    Clear,
    Quit,
    NewSession,
}

pub fn dispatch_slash_cli(input: &str, skills: &SkillRegistry) -> Option<SlashAction> {
    let trimmed = input.trim();
    // split into name and args
    let (cmd, args) = if let Some(sp) = trimmed.find(' ') {
        (&trimmed[..sp], trimmed[sp+1..].trim())
    } else {
        (trimmed, "")
    };
    match cmd {
        "/help" => {
            let mut out = String::from("Available slash commands:\n");
            for (name, desc) in BUILTIN {
                out.push_str(&format!("  /{:<15} — {}\n", name, desc));
            }
            Some(SlashAction::Message(out))
        }
        "/skills" => {
            let all = skills.all();
            if all.is_empty() {
                Some(SlashAction::Message("No skills loaded.".into()))
            } else {
                let mut out = String::from("Skills:\n");
                for s in all {
                    out.push_str(&format!("  - {}: {}\n", s.name, s.description.lines().next().unwrap_or("")));
                }
                Some(SlashAction::Message(out))
            }
        }
        "/clear" => Some(SlashAction::Clear),
        "/tools" => Some(SlashAction::Message("Tools: bash, read, write, edit, delete_file, create_directory, move_file, list_files, search_files, load_skill (via harness)".into())),
        "/quit" | "/exit" | "/q" => Some(SlashAction::Quit),
        "/new" => Some(SlashAction::NewSession),
        "/model" => {
            if args.is_empty() {
                let cur = std::env::var("MODEL_NAME").or_else(|_| std::env::var("OPENAI_MODEL")).unwrap_or_else(|_| "gpt-5.4-mini".into());
                Some(SlashAction::Message(format!("Current model: {}\nUsage: /model <provider/model>  e.g. /model openai/gpt-4o\n(sets MODEL_NAME for next turn, pi-oxidized parity via SessionHost::cycle_model)", cur)))
            } else {
                // Set for next turn — we set env var and report
                // Note: tca's Agent reads MODEL_NAME at prompt time via config, so this will take effect next turn
                unsafe { std::env::set_var("MODEL_NAME", args); }
                Some(SlashAction::Message(format!("Model switched to: {} (next turn)", args)))
            }
        }
        "/settings" => {
            let cfg = std::env::var("OPENAI_BASE_URL").unwrap_or_else(|_| "https://api.openai.com/v1".into());
            let model = std::env::var("MODEL_NAME").unwrap_or_else(|_| "gpt-5.4-mini".into());
            Some(SlashAction::Message(format!("Settings:\n  MODEL_NAME={}\n  OPENAI_BASE_URL={}\n  (from env/.env, pi parity: /settings opens selector)", model, cfg)))
        }
        "/session" => {
            Some(SlashAction::Message(format!("Session: tca (tools: bash/read/write/edit/..., skills: {} loaded)\nUse /new to start new, /clear to clear view", skills.all().len())))
        }
        "/hotkeys" => {
            Some(SlashAction::Message("Hotkeys:\n  Enter — send\n  Ctrl+C — quit\n  Ctrl+L — (pi: model selector, tca: not yet)\n  Esc — clear input\n  /help — slash list".into()))
        }
        "/compact" => Some(SlashAction::Message("(compact: pi would trigger compaction via SessionHost::compact; tca: manual compaction not yet wired, use /new)".into())),
        "/reload" => Some(SlashAction::Message("(reload: pi would reload keybindings/extensions; tca: restart tca to reload)".into())),
        _ => {
            // Check if it's one of the 22 but we haven't given specific behavior — return generic pi parity message
            for (name, _) in BUILTIN {
                if cmd == format!("/{}", name) {
                    return Some(SlashAction::Message(format!("(slash /{} — pi-oxidized parity: handled via SessionHost::{}, tca: stub)", name, name)));
                }
            }
            None
        }
    }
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
