use std::collections::BTreeSet;
use std::env;
use std::sync::Arc;

use anyhow::{Context, Result};
use rig::{agent::AgentHook, completion::Message};
use rustyline::{error::ReadlineError, Editor};
use rig::tool::ToolSet;
use crate::cli::slash::{slash_commands, slash_suggestions};
use rustyline::completion::{Completer, Pair};
use rustyline::highlight::Highlighter;
use rustyline::hint::Hinter;
use rustyline::validate::Validator;
use rustyline::Helper;
use tiny_code_agent::{
    config::AgentConfig,
    context::compaction::{CompactionPolicy, build_compacted_history, compact_local, estimate_tokens, should_compact},
    session::{SessionManager, manager::{generate_session_id, session_path_for}},
    skills::SkillRegistry,
    agent::permissions::{PermissionMode, PermissionPolicy},
    agent::hooks_ext::PolicyHook,
};

struct SlashHelper { commands: Vec<crate::cli::slash::SlashCommand> }
impl Completer for SlashHelper {
    type Candidate = Pair;
    fn complete(&self, line: &str, pos: usize, _ctx: &rustyline::Context<'_>) -> rustyline::Result<(usize, Vec<Pair>)> {
        let before = &line[..pos];
        let Some((items, prefix)) = slash_suggestions(&self.commands, before) else { return Ok((0, vec![])); };
        let start = pos.saturating_sub(prefix.len());
        let pairs = items.into_iter().map(|it| {
            let display = if let Some(d) = it.description { format!("{} — {}", it.label, d) } else { it.label.clone() };
            let replacement = if prefix.starts_with('/') && !prefix.contains(' ') { format!("/{} ", it.value) } else { it.value.clone() };
            Pair { display, replacement }
        }).collect();
        Ok((start, pairs))
    }
}
impl Hinter for SlashHelper { type Hint = String; }
impl Highlighter for SlashHelper {}
impl Validator for SlashHelper {}
impl Helper for SlashHelper {}

#[allow(dead_code)]
pub async fn run_repl<M, H>(
    agent: rig::agent::Agent<M>,
    hook: H,
    skills: SkillRegistry,
) -> Result<()>
where
    M: rig::completion::CompletionModel + rig::wasm_compat::WasmCompatSend + 'static,
    H: AgentHook<M> + Clone + 'static,
{
    let workdir = env::current_dir().context("failed to determine current directory")?;
    let cfg = AgentConfig::load_layered(&workdir).unwrap_or_default();
    run_repl_enhanced(agent, skills, cfg, hook).await
}

pub async fn run_repl_enhanced<M, H>(
    agent: rig::agent::Agent<M>,
    skills: SkillRegistry,
    cfg: AgentConfig,
    base_hook: H,
) -> Result<()>
where
    M: rig::completion::CompletionModel + rig::wasm_compat::WasmCompatSend + 'static,
    H: AgentHook<M> + Clone + 'static,
{
    let workdir = env::current_dir().context("failed to determine current directory")?;
    let mut history = Vec::<Message>::new();

    // --- pi-like: session persistence (AgentHarness session) ---
    let session_id = generate_session_id();
    let session_path = session_path_for(&session_id);
    let mut session = SessionManager::with_jsonl("main", &session_path)
        .unwrap_or_else(|_| {
            // fallback to memory
            let store: Arc<dyn tiny_code_agent::session::SessionStore> =
                Arc::new(tiny_code_agent::session::MemoryStore::new());
            SessionManager::new("main", store)
        });
    eprintln!("📝 session {} → {}", session_id, session_path.display());

    // --- pi-like: layered config + compaction policy ---
    let compaction_policy = CompactionPolicy {
        enabled: cfg.compaction.enabled,
        threshold_tokens: cfg.compaction.threshold_tokens,
        retain_tail: cfg.compaction.retain_tail,
    };

    // --- pi-like: permission policy harness (ask/plan/allow) ---
    let mut permission_policy = Arc::new(PermissionPolicy::from_config(&cfg.permissions));
    let max_turns = cfg.max_turns;
    // pi `toolExecution` parallel default → rig `tool_concurrency` (4)
    let mut concurrency = cfg.effective_concurrency();

    let mut enabled_skills = BTreeSet::<String>::new();
    let helper = SlashHelper { commands: slash_commands(&skills.all().iter().map(|s| s.frontmatter.name.clone()).collect::<Vec<_>>()) };
    let mut editor: Editor<SlashHelper, _> = Editor::new().context("failed to initialize line editor")?;
    editor.set_helper(Some(helper));
    let history_path = workdir.join(".tiny-code-agent-history");

    if history_path.exists() {
        let _ = editor.load_history(&history_path);
    }

    print_banner(&cfg, &session_id, &permission_policy);

    loop {
        let input = match editor.readline("agent> ") {
            Ok(line) => line,
            Err(ReadlineError::Interrupted) => {
                eprintln!("^C");
                continue;
            }
            Err(ReadlineError::Eof) => {
                println!("\n👋 Goodbye!");
                break;
            }
            Err(err) => return Err(err).context("failed to read input"),
        };

        let prompt = input.trim();
        if prompt.is_empty() {
            continue;
        }

        if matches!(prompt, "/exit" | "exit" | "quit" | "q") {
            println!("👋 Goodbye!");
            break;
        }

        if matches!(prompt, "/help" | "help") {
            print_help();
            continue;
        }

        if matches!(prompt, "/skills list" | "/skills") {
            print_skills(&skills);
            continue;
        }



        if prompt == "/session info" || prompt == "/session" {
            println!("session: {} ({} entries) → {}", session_id, session.len().unwrap_or(0), session_path.display());
            println!("history: {} messages (~{} tokens)", history.len(), estimate_tokens(&history));
            continue;
        }

        if prompt == "/session new" {
            let new_id = generate_session_id();
            let new_path = session_path_for(&new_id);
            match SessionManager::with_jsonl("main", &new_path) {
                Ok(mgr) => {
                    session = mgr;
                    history.clear();
                    println!("✅ new session {new_id} → {}", new_path.display());
                }
                Err(e) => eprintln!("failed to create session: {e}"),
            }
            continue;
        }

        if prompt == "/session list" {
            let dir = tiny_code_agent::session::manager::default_session_dir();
            println!("sessions in {}:", dir.display());
            if let Ok(entries) = std::fs::read_dir(&dir) {
                for e in entries.flatten() {
                    println!("  {}", e.path().display());
                }
            } else {
                println!("  (no session dir yet)");
            }
            continue;
        }

        if let Some(id) = prompt.strip_prefix("/session load ").map(str::trim) {
            let path = session_path_for(id);
            if !path.exists() {
                eprintln!("session {id} not found at {}", path.display());
                continue;
            }
            match SessionManager::resume_from(&path, "main") {
                Ok(mgr) => {
                    match mgr.to_messages() {
                        Ok(msgs) => {
                            history = msgs;
                            session = mgr;
                            println!("✅ resumed session {id} ({} messages)", history.len());
                        }
                        Err(e) => eprintln!("failed to replay session: {e}"),
                    }
                }
                Err(e) => eprintln!("failed to load session: {e}"),
            }
            continue;
        }

        if prompt == "/compact" {
            if let Some(result) = compact_local(&history, &compaction_policy) {
                let tokens_before = result.tokens_before;
                history = build_compacted_history(&result);
                let _ = session.append_compaction(&result.summary, tokens_before);
                println!("✅ compacted: {} tokens before → {} messages now", tokens_before, history.len());
            } else {
                println!("nothing to compact (history too short)");
            }
            continue;
        }

        if let Some(mode_str) = prompt.strip_prefix("/mode ").map(str::trim) {
            match mode_str.parse::<PermissionMode>() {
                Ok(mode) => {
                    let mut pol = (*permission_policy).clone();
                    pol.mode = mode;
                    permission_policy = Arc::new(pol);
                    println!("✅ permission mode → {:?}", mode);
                }
                Err(e) => eprintln!("{e} (use: plan | ask | allow)"),
            }
            continue;
        }

        if prompt == "/mode" {
            println!("current mode: {:?}", permission_policy.mode);
            continue;
        }

        if prompt == "/config" || prompt == "/config show" {
            println!("{}", toml::to_string_pretty(&cfg).unwrap_or_else(|_| "(failed to serialize)".into()));
            continue;
        }

        if prompt == "/concurrency" {
            println!("concurrency: {} ({})", concurrency, if concurrency == 1 { "sequential" } else { "parallel" });
            continue;
        }

        if let Some(v) = prompt.strip_prefix("/concurrency ").map(str::trim) {
            if let Ok(n) = v.parse::<usize>() {
                concurrency = n.max(1);
                println!("✅ concurrency → {} ({})", concurrency, if concurrency == 1 { "sequential" } else { "parallel" });
            } else {
                eprintln!("usage: .concurrency <1|4>  (1=sequential, >1=parallel)");
            }
            continue;
        }

        if let Some(name) = prompt.strip_prefix("/skills show ").map(str::trim) {
            show_skill(&skills, name);
            continue;
        }

        if let Some(name) = prompt.strip_prefix("/skills enable ").map(str::trim) {
            enable_skill(&skills, &mut enabled_skills, name);
            continue;
        }

        if let Some(name) = prompt.strip_prefix("/skills disable ").map(str::trim) {
            disable_skill(&mut enabled_skills, name);
            continue;
        }

        if matches!(prompt, "/clear" | "clear") {
            history.clear();
            println!("✅ Conversation history cleared");
            continue;
        }

        let _ = editor.add_history_entry(prompt);
        let _ = editor.save_history(&history_path);

        // --- pi-like: auto-compaction before each turn (harness compaction) ---
        if should_compact(&compaction_policy, &history) {
            if let Some(result) = compact_local(&history, &compaction_policy) {
                let tokens_before = result.tokens_before;
                eprintln!("🗜️  auto-compacting history ({} tokens, {} msgs) → retaining {} tail",
                    tokens_before, history.len(), compaction_policy.retain_tail);
                history = build_compacted_history(&result);
                let _ = session.append_compaction(&result.summary, tokens_before);
            }
        }

        let enriched_prompt = inject_enabled_skills(prompt, &skills, &enabled_skills);

        // persist user message to session (pi Entry::Message)
        let _ = session.append_message("user", &enriched_prompt);

        // Use policy hook when config mode is not pure allow/log, else base hook
        // We compose by selecting appropriate hook per-run; for simplicity, use PolicyHook when policy != default allow-less
        let response = if permission_policy.mode != PermissionMode::Allow || !permission_policy.allow_tools.is_empty() || !permission_policy.deny_tools.is_empty() {
            let policy_hook = PolicyHook::new(Arc::clone(&permission_policy));
            agent
                .runner(enriched_prompt.clone())
                .history(history.clone())
                .add_hook(policy_hook)
                .max_turns(max_turns)
                .tool_concurrency(concurrency)
                .run()
                .await?
        } else {
            agent
                .runner(enriched_prompt.clone())
                .history(history.clone())
                .add_hook(base_hook.clone())
                .max_turns(max_turns)
                .tool_concurrency(concurrency)
                .run()
                .await?
        };

        println!("{}", response.output.trim());
        eprintln!(
            "📊 Usage: input={} output={} total={}",
            response.usage.input_tokens, response.usage.output_tokens, response.usage.total_tokens
        );

        // persist assistant response + update in-memory history (rig runner doesn't auto-extend history)
        let output = response.output.trim().to_string();
        let _ = session.append_message("assistant", &output);
        history.push(Message::user(enriched_prompt));
        history.push(Message::assistant(output));
    }

    Ok(())
}

fn print_banner(cfg: &AgentConfig, session_id: &str, policy: &PermissionPolicy) {
    println!("🤖 Tiny Code Agent — pi-core edition");
    println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
    println!(" model: {}  max_turns: {}  mode: {:?}  concurrency: {} ({})", cfg.model, cfg.max_turns, policy.mode, cfg.effective_concurrency(), if cfg.effective_concurrency()==1 { "sequential" } else { "parallel" });
    println!(" session: {session_id}  compaction: {} (threshold {} tokens)",
        if cfg.compaction.enabled { "on" } else { "off" }, cfg.compaction.threshold_tokens);
    println!("Available commands:");
    println!("  /help              - Show help");
    println!("  /skills            - List skills");
    println!("  /skills show|enable|disable <name>");
    println!("  /session info|new|list|load <id> - Session persistence (pi harness)");
    println!("  /compact           - Manual compaction");
    println!("  /mode [plan|ask|allow] - Permission mode");
    println!("  /config show       - Show layered config");
    println!("  /clear / /exit");
    println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━\n");
}

fn print_help() {
    println!("📖 Available Commands:");
    println!("  /help    - Show this help message");
    println!("  /skills  - List loaded skills");
    println!("  /skills show <name>     - Show a skill");
    println!("  /skills enable <name>   - Enable a skill for future prompts");
    println!("  /skills disable <name>  - Disable an enabled skill");
    println!("  /session info           - Show current session");
    println!("  /session new            - Start a new persisted session");
    println!("  /session list           - List persisted sessions");
    println!("  /session load <id>      - Resume a session");
    println!("  /compact                - Manually compact history");
    println!("  /mode [plan|ask|allow]  - Switch permission mode");
    println!("  /config show            - Show resolved config");
    println!("  /clear   - Clear conversation history");
    println!("  /exit    - Exit the agent");
    println!("\n🛠️  Available Tools:");
    println!("  bash             - Run shell commands");
    println!("  read_file        - Read file contents");
    println!("  write_file       - Write or overwrite files");
    println!("  edit_file        - Replace text in files");
    println!("  delete_file      - Delete files");
    println!("  list_files       - List directory contents");
    println!("  search_files     - Search for patterns in files");
    println!("  create_directory - Create directories");
    println!("  move_file        - Move or rename files and directories");
}

fn print_skills(skills: &SkillRegistry) {
    let loaded = skills.all();
    if loaded.is_empty() {
        println!("No skills loaded.");
        return;
    }

    println!("Loaded skills:");
    for skill in loaded {
        println!(
            "  {} - {}",
            skill.frontmatter.name, skill.frontmatter.description
        );
    }
}

fn show_skill(skills: &SkillRegistry, name: &str) {
    let Some(skill) = skills.get(name) else {
        println!("Unknown skill: {name}");
        return;
    };

    println!("Skill: {}", skill.frontmatter.name);
    println!("Description: {}", skill.frontmatter.description);
    if let Some(compatibility) = &skill.frontmatter.compatibility {
        println!("Compatibility: {compatibility}");
    }
    let allowed_tools = skill.allowed_tools();
    if !allowed_tools.is_empty() {
        println!("Allowed tools: {}", allowed_tools.join(", "));
    }
    println!();
    println!("{}", skill.instructions);
}

fn enable_skill(skills: &SkillRegistry, enabled_skills: &mut BTreeSet<String>, name: &str) {
    if skills.get(name).is_none() {
        println!("Unknown skill: {name}");
        return;
    }

    enabled_skills.insert(name.to_string());
    println!("Enabled skill: {name}");
}

fn disable_skill(enabled_skills: &mut BTreeSet<String>, name: &str) {
    if enabled_skills.remove(name) {
        println!("Disabled skill: {name}");
    } else {
        println!("Skill was not enabled: {name}");
    }
}

/// pi-style REPL — direct pi_loop (rig only for API), 1:1 with pi's agent loop.
/// Mirrors run_repl_enhanced but replaces `agent.runner(...).tool_concurrency(c).run()`
/// with `pi_loop::run_pi_loop` so rig is only the provider.
pub async fn run_repl_pi<M>(
    model: M,
    preamble: String,
    toolset: Arc<ToolSet>,
    skills: SkillRegistry,
    cfg: AgentConfig,
) -> Result<()>
where
    M: rig::completion::CompletionModel + Clone + Send + Sync + 'static,
    M::Response: Send + Sync,
{
    let workdir = env::current_dir().context("failed to determine current directory")?;
    let mut history: Vec<Message> = vec![];
    let session_id = generate_session_id();
    let session_path = session_path_for(&session_id);
    let mut session = SessionManager::with_jsonl("main", &session_path).unwrap_or_else(|_| {
        let store: Arc<dyn tiny_code_agent::session::SessionStore> = Arc::new(tiny_code_agent::session::MemoryStore::new());
        SessionManager::new("main", store)
    });
    eprintln!("📝 session {} → {}", session_id, session_path.display());
    let compaction_policy = CompactionPolicy { enabled: cfg.compaction.enabled, threshold_tokens: cfg.compaction.threshold_tokens, retain_tail: cfg.compaction.retain_tail };
    let mut permission_policy = Arc::new(PermissionPolicy::from_config(&cfg.permissions));
    let mut enabled_skills = BTreeSet::<String>::new();
    let helper = SlashHelper { commands: slash_commands(&skills.all().iter().map(|s| s.frontmatter.name.clone()).collect::<Vec<_>>()) };
    let mut editor: Editor<SlashHelper, _> = Editor::new().context("failed to initialize line editor")?;
    editor.set_helper(Some(helper));
    let history_path = workdir.join(".tiny-code-agent-history");
    if history_path.exists() { let _ = editor.load_history(&history_path); }
    print_banner(&cfg, &session_id, &permission_policy);
    loop {
        let input = match editor.readline("agent> ") {
            Ok(l) => l, Err(ReadlineError::Interrupted) => { eprintln!("^C"); continue; }
            Err(ReadlineError::Eof) => { println!("\n👋 Goodbye!"); break; }
            Err(e) => return Err(e).context("failed to read input"),
        };
        let prompt = input.trim();
        if prompt.is_empty() { continue; }
        if matches!(prompt, "/exit" | "exit" | "quit" | "q") { println!("👋 Goodbye!"); break; }
        if matches!(prompt, "/help" | "help") { print_help(); continue; }
        if prompt == "/session info" || prompt == "/session" { println!("session: {} ({} entries) → {}", session_id, session.len().unwrap_or(0), session_path.display()); println!("history: {} messages (~{} tokens)", history.len(), estimate_tokens(&history)); continue; }
        if prompt == "/concurrency" { println!("concurrency: {} ({})", cfg.effective_concurrency(), if cfg.effective_concurrency()==1 {"sequential"} else {"parallel"}); continue; }
        if let Some(v) = prompt.strip_prefix("/concurrency ").map(str::trim) { if let Ok(n) = v.parse::<usize>() { println!("(restart to apply) would set concurrency -> {}", n.max(1)); } continue; }
        if prompt == "/mode" { println!("current mode: {:?}", permission_policy.mode); continue; }
        if let Some(m) = prompt.strip_prefix("/mode ").map(str::trim) { if let Ok(mode) = m.parse::<PermissionMode>() { let mut p = (*permission_policy).clone(); p.mode = mode; permission_policy = Arc::new(p); println!("✅ mode → {:?} (affects next turn via pi_loop)", mode); } else { eprintln!("unknown mode {}", m); } continue; }
        if prompt == "/config" || prompt == "/config show" { println!("{}", toml::to_string_pretty(&cfg).unwrap_or_default()); continue; }
        if prompt == "/compact" { if let Some(r) = compact_local(&history, &compaction_policy) { let tb = r.tokens_before; history = build_compacted_history(&r); let _ = session.append_compaction(&r.summary, tb); println!("✅ compacted {} tokens", tb); } else { println!("nothing to compact"); } continue; }
        if matches!(prompt, "/skills list" | "/skills") { print_skills(&skills); continue; }
        if let Some(name) = prompt.strip_prefix("/skills show ").map(str::trim) { show_skill(&skills, name); continue; }
        if let Some(name) = prompt.strip_prefix("/skills enable ").map(str::trim) { enable_skill(&skills, &mut enabled_skills, name); continue; }
        if let Some(name) = prompt.strip_prefix("/skills disable ").map(str::trim) { disable_skill(&mut enabled_skills, name); continue; }
        if matches!(prompt, "/clear" | "clear") { history.clear(); println!("✅ cleared"); continue; }
        let _ = editor.add_history_entry(prompt);
        let _ = editor.save_history(&history_path);
        if should_compact(&compaction_policy, &history) { if let Some(r) = compact_local(&history, &compaction_policy) { let tb = r.tokens_before; eprintln!("🗜️ auto-compacting {} tokens", tb); history = build_compacted_history(&r); let _ = session.append_compaction(&r.summary, tb); } }
        let enriched = inject_enabled_skills(prompt, &skills, &enabled_skills);
        let _ = session.append_message("user", &enriched);
        // pi runLoop directly — rig only for completion API
        let out = tiny_code_agent::agent::pi_loop::run_pi_loop(
            model.clone(), &preamble, history.clone(), &enriched, Arc::clone(&toolset), cfg.max_turns, cfg.effective_concurrency(), Arc::clone(&permission_policy)
        ).await?;
        println!("{}", out.text.trim());
        eprintln!("📊 Usage: input={} output={} total={}  history {}msgs", out.usage.input_tokens, out.usage.output_tokens, out.usage.total_tokens, out.history.len());
        let _ = session.append_message("assistant", &out.text);
        history = out.history;
    }
    Ok(())
}

fn inject_enabled_skills(
    prompt: &str,
    skills: &SkillRegistry,
    enabled_skills: &BTreeSet<String>,
) -> String {
    if enabled_skills.is_empty() {
        return prompt.to_string();
    }

    let mut sections = Vec::new();
    for name in enabled_skills {
        if let Some(skill) = skills.get(name) {
            sections.push(format!(
                "<enabled-skill name=\"{}\">\n{}\n</enabled-skill>",
                skill.frontmatter.name, skill.instructions
            ));
        }
    }

    if sections.is_empty() {
        return prompt.to_string();
    }

    format!(
        "Enabled skill instructions:\n{}\n\nUser request:\n{}",
        sections.join("\n\n"),
        prompt
    )
}
