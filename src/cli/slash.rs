//! Slash palette — 1:1 with pi `packages/tui/src/autocomplete.ts` + `components/select-list.ts`
//!
//! pi 触发：`textBeforeCursor.startsWith("/")` 且无空格 → 过滤 `commands` 列表（fuzzy）；
//! 若有空格 → `getArgumentCompletions(argumentText)` 产二级菜单。我们保持同名 API
//! 以便 TUI 与 REPL 共用。

use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct AutocompleteItem {
    pub value: String,
    pub label: String,
    pub description: Option<String>,
}

impl AutocompleteItem {
    pub fn new(value: impl Into<String>, description: impl Into<String>) -> Self {
        let v = value.into();
        Self { label: v.clone(), value: v, description: Some(description.into()) }
    }
    pub fn simple(value: impl Into<String>) -> Self {
        let v = value.into();
        Self { label: v.clone(), value: v, description: None }
    }
}

#[derive(Clone)]
pub struct SlashCommand {
    pub name: String,
    pub description: String,
    pub argument_hint: Option<String>,
    pub get_argument_completions: Option<Arc<dyn Fn(&str) -> Vec<AutocompleteItem> + Send + Sync>>,
}

impl SlashCommand {
    pub fn new(name: &str, desc: &str) -> Self {
        Self { name: name.into(), description: desc.into(), argument_hint: None, get_argument_completions: None }
    }
    pub fn with_hint(mut self, hint: &str) -> Self { self.argument_hint = Some(hint.into()); self }
    pub fn with_completions<F>(mut self, f: F) -> Self
    where F: Fn(&str) -> Vec<AutocompleteItem> + Send + Sync + 'static {
        self.get_argument_completions = Some(Arc::new(f));
        self
    }
}

// pi's fuzzyFilter — we use simple subsequence + word-boundary scoring like pi/fuzzy.ts
fn fuzzy_score(query: &str, text: &str) -> Option<i32> {
    if query.is_empty() { return Some(0); }
    let q = query.to_lowercase();
    let t = text.to_lowercase();
    if q.len() > t.len() { return None; }
    let mut qi = 0;
    let mut score: i32 = 0;
    let mut last = -1i32;
    for (i, ch) in t.chars().enumerate() {
        if qi < q.chars().count() && ch == q.chars().nth(qi).unwrap() {
            let is_boundary = i == 0 || matches!(t.chars().nth(i-1), Some(c) if " -_./:".contains(c));
            if last == i as i32 - 1 { score -= 5; } else if last >= 0 { score += (i as i32 - last - 1) * 2; }
            if is_boundary { score -= 10; }
            score += i as i32;
            last = i as i32;
            qi += 1;
        }
    }
    if qi < q.len() { None } else { Some(score) }
}

fn fuzzy_filter(commands: &[SlashCommand], prefix: &str) -> Vec<SlashCommand> {
    if prefix.is_empty() {
        return commands.to_vec();
    }
    let mut scored: Vec<(i32, &SlashCommand)> = commands.iter().filter_map(|c| fuzzy_score(prefix, &c.name).map(|s| (s, c))).collect();
    scored.sort_by_key(|(s, _)| *s);
    scored.into_iter().map(|(_, c)| SlashCommand {
        name: c.name.clone(),
        description: c.description.clone(),
        argument_hint: c.argument_hint.clone(),
        get_argument_completions: c.get_argument_completions.clone(),
    }).collect()
}

/// Build the full slash command registry — mirrors pi's CombinedAutocompleteProvider.commands
pub fn slash_commands(skills: &[String]) -> Vec<SlashCommand> {
    let mut cmds = vec![
        SlashCommand::new("help", "Show help"),
        SlashCommand::new("clear", "Clear transcript"),
        SlashCommand::new("exit", "Exit agent").with_hint("quit"),
        SlashCommand::new("quit", "Exit agent"),
        SlashCommand::new("compact", "Manually compact history"),
        SlashCommand::new("config", "Show layered config").with_hint("show").with_completions(|p| {
            let opts = ["show"];
            opts.iter().filter(|o| o.starts_with(p)).map(|o| AutocompleteItem::simple(*o)).collect()
        }),
        SlashCommand::new("concurrency", "Switch tool concurrency").with_hint("1|4").with_completions(|p| {
            ["1", "4"].iter().filter(|o| o.starts_with(p)).map(|o| AutocompleteItem::new(*o, if *o=="1" {"sequential"} else {"parallel"})).collect()
        }),
        SlashCommand::new("mode", "Permission mode").with_hint("plan|ask|allow").with_completions(|p| {
            ["plan","ask","allow"].iter().filter(|o| o.starts_with(p)).map(|o| AutocompleteItem::simple(*o)).collect()
        }),
        SlashCommand::new("session", "Session persistence").with_hint("info|new|list|load <id>").with_completions(|p| {
            let subs = ["info","new","list","load"];
            // if prefix contains space after load, could complete ids — stub
            subs.iter().filter(|o| o.starts_with(p.trim())).map(|o| AutocompleteItem::simple(*o)).collect()
        }),
        SlashCommand::new("skills", "Inspect skills").with_hint("list|show|enable|disable <name>").with_completions({
            let skills = skills.to_vec();
            move |p| {
                let subs = ["list","show","enable","disable"];
                if p.is_empty() || !p.contains(' ') {
                    let prefix = p.split_whitespace().next().unwrap_or("");
                    return subs.iter().filter(|s| s.starts_with(prefix)).map(|s| AutocompleteItem::simple(*s)).collect();
                }
                // second level: after `show ` complete skill names
                let parts: Vec<&str> = p.splitn(2, ' ').collect();
                if parts.len()==2 {
                    let (sub, arg) = (parts[0], parts[1]);
                    if matches!(sub, "show"|"enable"|"disable") {
                        return skills.iter().filter(|s| s.starts_with(arg)).map(|s| AutocompleteItem::simple(s.clone())).collect();
                    }
                }
                vec![]
            }
        }),
    ];
    // keep sorted like pi does for stable menu
    cmds.sort_by(|a,b| a.name.cmp(&b.name));
    cmds
}

/// Get suggestions like pi's CombinedAutocompleteProvider.getSuggestions for slash
pub fn slash_suggestions(commands: &[SlashCommand], text_before_cursor: &str) -> Option<(Vec<AutocompleteItem>, String)> {
    if !text_before_cursor.starts_with('/') {
        return None;
    }
    if let Some(space) = text_before_cursor.find(' ') {
        let name = &text_before_cursor[1..space];
        let arg = &text_before_cursor[space+1..];
        let cmd = commands.iter().find(|c| c.name == name)?;
        let f = cmd.get_argument_completions.as_ref()?;
        let items = f(arg);
        if items.is_empty() { return None; }
        return Some((items, arg.to_string()));
    }
    let prefix = &text_before_cursor[1..];
    let filtered = fuzzy_filter(commands, prefix);
    if filtered.is_empty() { return None; }
    let items = filtered.into_iter().map(|c| {
        let desc = if let Some(h) = c.argument_hint { if c.description.is_empty() { h } else { format!("{} — {}", h, c.description) } } else { c.description };
        AutocompleteItem { value: c.name.clone(), label: c.name, description: if desc.is_empty() { None } else { Some(desc) } }
    }).collect();
    Some((items, text_before_cursor.to_string()))
}

/// Dispatch slash commands locally for CLI single-shot (like REPL/TUI handle_slash) — returns Some(output) if handled, None to fall through to LLM
pub fn dispatch_slash_cli(prompt: &str, skills: &tiny_code_agent::skills::SkillRegistry) -> Option<String> {
    let p = prompt.trim();
    if p == "/help" || p == "help" {
        return Some("Available slash commands:\n  /help, /clear, /skills list|show|enable|disable, /session info|new|list|load, /mode, /config show, /compact, /concurrency, /exit".into());
    }
    if p == "/skills list" || p == "/skills" {
        let mut out = String::new();
        for s in skills.all() {
            out.push_str(&format!("  {} - {}\n", s.frontmatter.name, s.frontmatter.description));
        }
        if out.is_empty() { out = "No skills loaded. (checked .agents/skills and ~/.agents/skills)\n".into(); }
        return Some(out);
    }
    if let Some(name) = p.strip_prefix("/skills show ").map(str::trim) {
        if let Some(s) = skills.get(name) {
            return Some(format!("Skill: {}\nDescription: {}\n\n{}", s.frontmatter.name, s.frontmatter.description, s.instructions));
        } else {
            return Some(format!("Unknown skill: {name}"));
        }
    }
    None
}

/// Apply completion like pi's applyCompletion for slash — returns new line + cursor
pub fn apply_slash_completion(line: &str, cursor: usize, item: &AutocompleteItem, prefix: &str) -> (String, usize) {
    let before = &line[..cursor.saturating_sub(prefix.len())];
    let after = &line[cursor..];
    let is_slash = prefix.starts_with('/') && before.trim().is_empty() && !prefix[1..].contains('/');
    if is_slash {
        let new_line = format!("{}/{}{}", before, item.value, if after.starts_with(' ') { "" } else { " " });
        let new_line = format!("{}{}", new_line, after.trim_start_matches(' '));
        // preserve one space after command (pi adds " ")
        let new_cursor = before.len() + 1 + item.value.len() + 1;
        return (new_line, new_cursor);
    }
    // argument completion
    let new_line = format!("{}{}{}", before, item.value, after);
    let new_cursor = before.len() + item.value.len();
    (new_line, new_cursor)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slash_filter() {
        let cmds = slash_commands(&[]);
        let (items, _) = slash_suggestions(&cmds, "/ses").unwrap();
        assert!(items.iter().any(|i| i.value=="session"));
    }
    #[test]
    fn slash_arg() {
        let cmds = slash_commands(&["rust".into()]);
        let (items, _) = slash_suggestions(&cmds, "/skills show ").unwrap();
        assert!(items.iter().any(|i| i.value=="rust"));
    }
}
