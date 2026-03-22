use std::{env, path::Path, sync::Arc};

use anyhow::{Context, Result};
use dotenvy::dotenv;
use rig::{
    agent::{HookAction, PromptHook, ToolCallHookAction},
    completion::{Message, Prompt},
    prelude::*,
    providers::openai,
};
use rustyline::{DefaultEditor, error::ReadlineError};
use tiny_code_agent::{
    AgentState, DEFAULT_MAX_TURNS, DEFAULT_OUTPUT_LIMIT,
    tools::{
        BashTool, CreateDirectoryTool, DeleteFileTool, EditFileTool, ListFilesTool, MoveFileTool,
        ReadFileTool, SearchFilesTool, WriteFileTool,
    },
    truncate_chars,
};

#[derive(Clone)]
struct LoggingHook;

impl<M> PromptHook<M> for LoggingHook
where
    M: rig::completion::CompletionModel,
{
    async fn on_tool_call(
        &self,
        tool_name: &str,
        _tool_call_id: Option<String>,
        _internal_call_id: &str,
        args: &str,
    ) -> ToolCallHookAction {
        eprintln!("tool> {tool_name} {args}");
        ToolCallHookAction::cont()
    }

    async fn on_tool_result(
        &self,
        tool_name: &str,
        _tool_call_id: Option<String>,
        _internal_call_id: &str,
        _args: &str,
        result: &str,
    ) -> HookAction {
        eprintln!("tool< {tool_name} {}", truncate_chars(result, 240));
        HookAction::cont()
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    dotenv().ok();

    let workdir = env::current_dir().context("failed to determine current directory")?;
    let (shell_path, shell_name) = resolve_shell();
    let state = Arc::new(AgentState {
        workdir: workdir.clone(),
        shell_path,
        shell_name,
        max_output_bytes: DEFAULT_OUTPUT_LIMIT,
    });

    let client = openai::CompletionsClient::from_env();
    let model = env::var("MODEL_NAME").unwrap_or_else(|_| openai::GPT_4O_MINI.to_string());
    let preamble = system_prompt(&workdir, &state.shell_name);

    let agent = client
        .agent(&model)
        .preamble(&preamble)
        .max_tokens(2048)
        .tool(BashTool::new(Arc::clone(&state)))
        .tool(ReadFileTool::new(Arc::clone(&state)))
        .tool(WriteFileTool::new(Arc::clone(&state)))
        .tool(EditFileTool::new(Arc::clone(&state)))
        .tool(DeleteFileTool::new(Arc::clone(&state)))
        .tool(ListFilesTool::new(Arc::clone(&state)))
        .tool(SearchFilesTool::new(Arc::clone(&state)))
        .tool(CreateDirectoryTool::new(Arc::clone(&state)))
        .tool(MoveFileTool::new(Arc::clone(&state)))
        .build();

    let cli_args: Vec<String> = env::args().skip(1).collect();
    if !cli_args.is_empty() {
        let mut history = Vec::<Message>::new();
        let response = agent
            .prompt(cli_args.join(" "))
            .with_history(&mut history)
            .with_hook(LoggingHook)
            .max_turns(DEFAULT_MAX_TURNS)
            .extended_details()
            .await?;
        println!("{}", response.output.trim());
        return Ok(());
    }

    run_repl(agent).await
}

async fn run_repl<M>(agent: rig::agent::Agent<M>) -> Result<()>
where
    M: rig::completion::CompletionModel + rig::wasm_compat::WasmCompatSend + 'static,
{
    let mut history = Vec::<Message>::new();
    let mut editor = DefaultEditor::new().context("failed to initialize line editor")?;
    let history_path = env::current_dir()
        .context("failed to determine current directory")?
        .join(".tiny-code-agent-history");

    if history_path.exists() {
        let _ = editor.load_history(&history_path);
    }

    println!("🤖 Tiny Code Agent");
    println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
    println!("Available commands:");
    println!("  .help    - Show this help message");
    println!("  .clear   - Clear conversation history");
    println!("  .exit    - Exit the agent");
    println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━\n");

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
            .with_hook(LoggingHook)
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

fn print_help() {
    println!("📖 Available Commands:");
    println!("  .help    - Show this help message");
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

fn system_prompt(workdir: &Path, shell_name: &str) -> String {
    format!(
        "You are a coding agent working in {}.

Follow these rules:
- Use tools to inspect, edit, and validate code.
- Prefer acting over explaining, but give a concise final answer to the user.
- Stay inside the workspace.
- The shell tool runs commands with {shell_name}.
- Before changing a file, read the relevant file or inspect it with bash.
- Prefer read_file/write_file/edit_file over shell tricks for file manipulation.
- When using bash, avoid destructive commands unless the user clearly asked for them.
- After edits, run lightweight verification such as cargo check or tests when appropriate.
- Use list_files to explore the project structure before making changes.
- Use search_files to find patterns across multiple files.
- Use delete_file carefully as it cannot be undone.",
        workdir.display()
    )
}

fn resolve_shell() -> (String, String) {
    let shell = env::var("SHELL").unwrap_or_default();
    let shell_path = Path::new(&shell);
    let shell_name = shell_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default();

    match shell_name {
        "bash" => (shell, "bash".to_string()),
        "zsh" => (shell, "zsh".to_string()),
        _ => ("/bin/bash".to_string(), "bash".to_string()),
    }
}
