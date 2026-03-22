use std::{
    env, fs,
    io::{self, Write},
    path::{Component, Path, PathBuf},
    process::Stdio,
    sync::Arc,
};

use anyhow::{Context, Result};
use dotenvy::dotenv;
use rig::{
    agent::{HookAction, PromptHook, ToolCallHookAction},
    completion::{Message, Prompt, ToolDefinition},
    prelude::*,
    providers::openai,
    tool::Tool,
};
use serde::Deserialize;
use serde_json::json;
use thiserror::Error;
use tokio::process::Command;

const DEFAULT_MAX_TURNS: usize = 24;
const DEFAULT_OUTPUT_LIMIT: usize = 16_000;
const DEFAULT_READ_LIMIT: usize = 400;

#[derive(Clone)]
struct AgentState {
    workdir: PathBuf,
    shell_path: String,
    shell_name: String,
    max_output_bytes: usize,
}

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
        let preview = truncate_chars(result, 240);
        eprintln!("tool< {tool_name} {preview}");
        HookAction::cont()
    }
}

#[derive(Debug, Error)]
enum AgentError {
    #[error("{0}")]
    Message(String),
}

#[derive(Debug, Deserialize)]
struct BashArgs {
    command: String,
}

#[derive(Debug, Deserialize)]
struct ReadFileArgs {
    path: String,
    limit: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct WriteFileArgs {
    path: String,
    content: String,
}

#[derive(Debug, Deserialize)]
struct EditFileArgs {
    path: String,
    old_text: String,
    new_text: String,
}

#[derive(Clone)]
struct BashTool {
    state: Arc<AgentState>,
}

#[derive(Clone)]
struct ReadFileTool {
    state: Arc<AgentState>,
}

#[derive(Clone)]
struct WriteFileTool {
    state: Arc<AgentState>,
}

#[derive(Clone)]
struct EditFileTool {
    state: Arc<AgentState>,
}

impl Tool for BashTool {
    const NAME: &'static str = "bash";
    type Error = AgentError;
    type Args = BashArgs;
    type Output = String;

    async fn definition(&self, _prompt: String) -> ToolDefinition {
        serde_json::from_value(json!({
            "name": Self::NAME,
            "description": "Run a shell command inside the current workspace. Use this to inspect files, run tests, format code, and perform coding work. Destructive or privileged commands are blocked.",
            "parameters": {
                "type": "object",
                "properties": {
                    "command": {
                        "type": "string",
                        "description": "A shell command to run in the workspace."
                    }
                },
                "required": ["command"]
            }
        }))
        .expect("valid tool definition")
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        run_bash(self.state.as_ref(), &args.command).await
    }
}

impl Tool for ReadFileTool {
    const NAME: &'static str = "read_file";
    type Error = AgentError;
    type Args = ReadFileArgs;
    type Output = String;

    async fn definition(&self, _prompt: String) -> ToolDefinition {
        serde_json::from_value(json!({
            "name": Self::NAME,
            "description": "Read a file from the workspace. Prefer this over shelling out for file contents.",
            "parameters": {
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Relative path inside the workspace."
                    },
                    "limit": {
                        "type": "integer",
                        "description": "Optional maximum number of lines to return."
                    }
                },
                "required": ["path"]
            }
        }))
        .expect("valid tool definition")
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let path = safe_path(&self.state.workdir, &args.path)?;
        let text = fs::read_to_string(&path).map_err(|err| {
            AgentError::Message(format!("read_file failed for {}: {err}", args.path))
        })?;
        let limit = args.limit.unwrap_or(DEFAULT_READ_LIMIT);
        Ok(truncate_lines(&text, limit, self.state.max_output_bytes))
    }
}

impl Tool for WriteFileTool {
    const NAME: &'static str = "write_file";
    type Error = AgentError;
    type Args = WriteFileArgs;
    type Output = String;

    async fn definition(&self, _prompt: String) -> ToolDefinition {
        serde_json::from_value(json!({
            "name": Self::NAME,
            "description": "Write a full file inside the workspace. Creates parent directories when needed.",
            "parameters": {
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Relative path inside the workspace."
                    },
                    "content": {
                        "type": "string",
                        "description": "Entire file contents."
                    }
                },
                "required": ["path", "content"]
            }
        }))
        .expect("valid tool definition")
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let path = safe_path(&self.state.workdir, &args.path)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|err| {
                AgentError::Message(format!(
                    "write_file could not create parent dirs for {}: {err}",
                    args.path
                ))
            })?;
        }
        fs::write(&path, args.content.as_bytes()).map_err(|err| {
            AgentError::Message(format!("write_file failed for {}: {err}", args.path))
        })?;
        Ok(format!(
            "Wrote {} bytes to {}",
            args.content.len(),
            args.path
        ))
    }
}

impl Tool for EditFileTool {
    const NAME: &'static str = "edit_file";
    type Error = AgentError;
    type Args = EditFileArgs;
    type Output = String;

    async fn definition(&self, _prompt: String) -> ToolDefinition {
        serde_json::from_value(json!({
            "name": Self::NAME,
            "description": "Replace the first exact occurrence of old_text with new_text in a file.",
            "parameters": {
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Relative path inside the workspace."
                    },
                    "old_text": {
                        "type": "string",
                        "description": "Exact text to replace."
                    },
                    "new_text": {
                        "type": "string",
                        "description": "Replacement text."
                    }
                },
                "required": ["path", "old_text", "new_text"]
            }
        }))
        .expect("valid tool definition")
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let path = safe_path(&self.state.workdir, &args.path)?;
        let original = fs::read_to_string(&path).map_err(|err| {
            AgentError::Message(format!("edit_file failed to read {}: {err}", args.path))
        })?;
        let Some(index) = original.find(&args.old_text) else {
            return Err(AgentError::Message(format!(
                "edit_file could not find old_text in {}",
                args.path
            )));
        };

        let mut updated =
            String::with_capacity(original.len() - args.old_text.len() + args.new_text.len());
        updated.push_str(&original[..index]);
        updated.push_str(&args.new_text);
        updated.push_str(&original[index + args.old_text.len()..]);

        fs::write(&path, updated.as_bytes()).map_err(|err| {
            AgentError::Message(format!("edit_file failed to write {}: {err}", args.path))
        })?;

        Ok(format!("Edited {}", args.path))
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
    let model = env::var("MODEL_NAME").unwrap_or_else(|_| openai::GPT_4O.to_string());

    let preamble = system_prompt(&workdir, &state.shell_name);

    let agent = client
        .agent(&model)
        .preamble(&preamble)
        .tool(BashTool {
            state: Arc::clone(&state),
        })
        .tool(ReadFileTool {
            state: Arc::clone(&state),
        })
        .tool(WriteFileTool {
            state: Arc::clone(&state),
        })
        .tool(EditFileTool {
            state: Arc::clone(&state),
        })
        .build();

    let cli_args: Vec<String> = env::args().skip(1).collect();
    if !cli_args.is_empty() {
        let prompt = cli_args.join(" ");
        let mut history = Vec::<Message>::new();
        let response = agent
            .prompt(prompt.as_str())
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

    println!("tiny-code-agent");
    println!("输入任务开始执行，输入 exit 退出。");

    loop {
        print!("agent> ");
        io::stdout().flush().context("failed to flush stdout")?;

        let mut input = String::new();
        let read = io::stdin()
            .read_line(&mut input)
            .context("failed to read stdin")?;
        if read == 0 {
            break;
        }

        let prompt = input.trim();
        if prompt.is_empty() {
            continue;
        }
        if matches!(prompt, "exit" | "quit" | "q") {
            break;
        }

        let response = agent
            .prompt(prompt)
            .with_history(&mut history)
            .with_hook(LoggingHook)
            .max_turns(DEFAULT_MAX_TURNS)
            .extended_details()
            .await?;

        println!("{}", response.output.trim());
        eprintln!(
            "usage> input={} output={} total={}",
            response.usage.input_tokens, response.usage.output_tokens, response.usage.total_tokens
        );
    }

    Ok(())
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
- After edits, run lightweight verification such as cargo check or tests when appropriate.",
        workdir.display()
    )
}

async fn run_bash(state: &AgentState, command: &str) -> Result<String, AgentError> {
    reject_dangerous_command(command)?;

    let output = Command::new(&state.shell_path)
        .arg("-lc")
        .arg(command)
        .current_dir(&state.workdir)
        .stdin(Stdio::null())
        .output()
        .await
        .map_err(|err| AgentError::Message(format!("bash failed to start: {err}")))?;

    let mut text = String::new();
    if !output.stdout.is_empty() {
        text.push_str(&String::from_utf8_lossy(&output.stdout));
    }
    if !output.stderr.is_empty() {
        text.push_str(&String::from_utf8_lossy(&output.stderr));
    }
    if text.trim().is_empty() {
        text = "(no output)".to_string();
    }

    let status = output
        .status
        .code()
        .map(|code| code.to_string())
        .unwrap_or_else(|| "terminated by signal".to_string());

    Ok(format!(
        "exit_code: {status}\n{}",
        truncate_bytes(&text, state.max_output_bytes)
    ))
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

fn reject_dangerous_command(command: &str) -> Result<(), AgentError> {
    let blocked = [
        "rm -rf /",
        "sudo ",
        "shutdown",
        "reboot",
        "mkfs",
        ":(){:|:&};:",
        "dd if=",
        "> /dev/",
    ];

    if blocked.iter().any(|needle| command.contains(needle)) {
        return Err(AgentError::Message(format!(
            "blocked dangerous command: {command}"
        )));
    }

    Ok(())
}

fn safe_path(workdir: &Path, input: &str) -> Result<PathBuf, AgentError> {
    let raw = Path::new(input);
    let joined = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        workdir.join(raw)
    };
    let normalized = normalize_path(&joined);

    if !normalized.starts_with(workdir) {
        return Err(AgentError::Message(format!(
            "path escapes workspace: {input}"
        )));
    }

    Ok(normalized)
}

fn normalize_path(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();

    for component in path.components() {
        match component {
            Component::Prefix(prefix) => normalized.push(prefix.as_os_str()),
            Component::RootDir => normalized.push(Path::new("/")),
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            Component::Normal(part) => normalized.push(part),
        }
    }

    normalized
}

fn truncate_lines(text: &str, max_lines: usize, max_bytes: usize) -> String {
    let mut lines: Vec<&str> = text.lines().take(max_lines).collect();
    if text.lines().count() > max_lines {
        lines.push("... (truncated)");
    }
    truncate_bytes(&lines.join("\n"), max_bytes)
}

fn truncate_bytes(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_string();
    }

    let mut end = max_bytes;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}...(truncated)", &text[..end])
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.replace('\n', "\\n");
    }

    let shortened: String = text.chars().take(max_chars).collect();
    format!("{}...(truncated)", shortened.replace('\n', "\\n"))
}
