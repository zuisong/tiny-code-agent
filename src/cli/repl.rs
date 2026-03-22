use std::collections::BTreeSet;
use std::env;

use anyhow::{Context, Result};
use rig::{
    agent::PromptHook,
    completion::{Message, Prompt},
};
use rustyline::{DefaultEditor, error::ReadlineError};
use tiny_code_agent::{DEFAULT_MAX_TURNS, mcp::McpConfig, skills::SkillRegistry};

pub async fn run_repl<M, H>(
    agent: rig::agent::Agent<M>,
    hook: H,
    skills: SkillRegistry,
    mcp: McpConfig,
) -> Result<()>
where
    M: rig::completion::CompletionModel + rig::wasm_compat::WasmCompatSend + 'static,
    H: PromptHook<M> + Clone + 'static,
{
    let mut history = Vec::<Message>::new();
    let mut enabled_skills = BTreeSet::<String>::new();
    let mut editor = DefaultEditor::new().context("failed to initialize line editor")?;
    let history_path = env::current_dir()
        .context("failed to determine current directory")?
        .join(".tiny-code-agent-history");

    if history_path.exists() {
        let _ = editor.load_history(&history_path);
    }

    print_banner();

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

        if matches!(prompt, ".exit" | "exit" | "quit" | "q") {
            println!("👋 Goodbye!");
            break;
        }

        if matches!(prompt, ".help" | "help") {
            print_help();
            continue;
        }

        if matches!(prompt, ".skills list" | ".skills") {
            print_skills(&skills);
            continue;
        }

        if matches!(prompt, ".mcp list" | ".mcp") {
            print_mcp_servers(&mcp);
            continue;
        }

        if let Some(name) = prompt.strip_prefix(".skills show ").map(str::trim) {
            show_skill(&skills, name);
            continue;
        }

        if let Some(name) = prompt.strip_prefix(".skills enable ").map(str::trim) {
            enable_skill(&skills, &mut enabled_skills, name);
            continue;
        }

        if let Some(name) = prompt.strip_prefix(".skills disable ").map(str::trim) {
            disable_skill(&mut enabled_skills, name);
            continue;
        }

        if matches!(prompt, ".clear" | "clear") {
            history.clear();
            println!("✅ Conversation history cleared");
            continue;
        }

        let _ = editor.add_history_entry(prompt);
        let _ = editor.save_history(&history_path);

        let enriched_prompt = inject_enabled_skills(prompt, &skills, &enabled_skills);

        let response = agent
            .prompt(enriched_prompt)
            .with_history(&mut history)
            .with_hook(hook.clone())
            .max_turns(DEFAULT_MAX_TURNS)
            .extended_details()
            .await?;

        println!("{}", response.output.trim());
        eprintln!(
            "📊 Usage: input={} output={} total={}",
            response.usage.input_tokens, response.usage.output_tokens, response.usage.total_tokens
        );
    }

    Ok(())
}

fn print_banner() {
    println!("🤖 Tiny Code Agent");
    println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
    println!("Available commands:");
    println!("  .help    - Show this help message");
    println!("  .skills  - List loaded skills");
    println!("  .mcp     - List configured MCP servers");
    println!("  .skills show <name>     - Show a skill");
    println!("  .skills enable <name>   - Enable a skill for future prompts");
    println!("  .skills disable <name>  - Disable an enabled skill");
    println!("  .clear   - Clear conversation history");
    println!("  .exit    - Exit the agent");
    println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━\n");
}

fn print_help() {
    println!("📖 Available Commands:");
    println!("  .help    - Show this help message");
    println!("  .skills  - List loaded skills");
    println!("  .mcp     - List configured MCP servers");
    println!("  .skills show <name>     - Show a skill");
    println!("  .skills enable <name>   - Enable a skill for future prompts");
    println!("  .skills disable <name>  - Disable an enabled skill");
    println!("  .clear   - Clear conversation history");
    println!("  .exit    - Exit the agent");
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

fn print_mcp_servers(mcp: &McpConfig) {
    let servers = mcp.list_servers();
    if servers.is_empty() {
        println!("No MCP servers configured.");
        return;
    }

    println!("Configured MCP servers:");
    for (name, config) in servers {
        let target = match config.transport {
            tiny_code_agent::mcp::McpTransport::Stdio => {
                config.command.as_deref().unwrap_or("(missing command)")
            }
            tiny_code_agent::mcp::McpTransport::StreamableHttp => {
                config.url.as_deref().unwrap_or("(missing url)")
            }
        };
        let status = if config.enabled {
            "enabled"
        } else {
            "disabled"
        };
        println!(
            "  {} [{}] {} {}",
            name,
            status,
            format_transport(&config.transport),
            target
        );
    }
}

fn format_transport(transport: &tiny_code_agent::mcp::McpTransport) -> &'static str {
    match transport {
        tiny_code_agent::mcp::McpTransport::Stdio => "stdio",
        tiny_code_agent::mcp::McpTransport::StreamableHttp => "streamable_http",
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
