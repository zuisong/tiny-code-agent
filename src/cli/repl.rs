use std::env;

use anyhow::{Context, Result};
use rig::{
    agent::PromptHook,
    completion::{Message, Prompt},
};
use rustyline::{DefaultEditor, error::ReadlineError};
use tiny_code_agent::{DEFAULT_MAX_TURNS, skills::SkillRegistry};

pub async fn run_repl<M, H>(
    agent: rig::agent::Agent<M>,
    hook: H,
    skills: SkillRegistry,
) -> Result<()>
where
    M: rig::completion::CompletionModel + rig::wasm_compat::WasmCompatSend + 'static,
    H: PromptHook<M> + Clone + 'static,
{
    let mut history = Vec::<Message>::new();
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

        if matches!(prompt, ".clear" | "clear") {
            history.clear();
            println!("✅ Conversation history cleared");
            continue;
        }

        let _ = editor.add_history_entry(prompt);
        let _ = editor.save_history(&history_path);

        let response = agent
            .prompt(prompt)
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
    println!("  .clear   - Clear conversation history");
    println!("  .exit    - Exit the agent");
    println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━\n");
}

fn print_help() {
    println!("📖 Available Commands:");
    println!("  .help    - Show this help message");
    println!("  .skills  - List loaded skills");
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
