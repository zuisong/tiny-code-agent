use std::{
    env, fs,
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
use rustyline::{DefaultEditor, error::ReadlineError};
use serde::Deserialize;
use serde_json::json;
use thiserror::Error;
use tokio::process::Command;

// Tools module
pub mod tools;

pub const DEFAULT_MAX_TURNS: usize = 1000;
pub const DEFAULT_OUTPUT_LIMIT: usize = 16_000;
pub const DEFAULT_READ_LIMIT: usize = 400;

#[derive(Clone)]
pub struct AgentState {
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
pub enum AgentError {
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
    occurrence: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct DeleteFileArgs {
    path: String,
}

#[derive(Debug, Deserialize)]
struct ListFilesArgs {
    path: Option<String>,
    recursive: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct SearchFilesArgs {
    pattern: String,
    path: Option<String>,
    recursive: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct CreateDirectoryArgs {
    path: String,
    recursive: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct MoveFileArgs {
    source: String,
    destination: String,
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

#[derive(Clone)]
struct DeleteFileTool {
    state: Arc<AgentState>,
}

#[derive(Clone)]
struct ListFilesTool {
    state: Arc<AgentState>,
}

#[derive(Clone)]
struct SearchFilesTool {
    state: Arc<AgentState>,
}

#[derive(Clone)]
struct CreateDirectoryTool {
    state: Arc<AgentState>,
}

#[derive(Clone)]
struct MoveFileTool {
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
            "description": "Replace an exact occurrence of old_text with new_text in a file. By default replaces the first occurrence, but you can specify which occurrence to replace using the occurrence parameter (1-indexed).",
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
                    },
                    "occurrence": {
                        "type": "integer",
                        "description": "Which occurrence to replace (1-indexed). Defaults to 1 (first occurrence)."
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
        
        let occurrence = args.occurrence.unwrap_or(1);
        if occurrence == 0 {
            return Err(AgentError::Message(
                "occurrence must be 1 or greater".to_string()
            ));
        }
        
        // Find the n-th occurrence
        let mut start_idx = 0;
        let mut found_idx = None;
        
        for i in 1..=occurrence {
            match original[start_idx..].find(&args.old_text) {
                Some(idx) => {
                    if i == occurrence {
                        found_idx = Some(start_idx + idx);
                        break;
                    }
                    start_idx += idx + args.old_text.len();
                }
                None => {
                    return Err(AgentError::Message(format!(
                        "edit_file could not find occurrence {} of old_text in {}",
                        occurrence, args.path
                    )));
                }
            }
        }
        
        let Some(index) = found_idx else {
            return Err(AgentError::Message(format!(
                "edit_file could not find occurrence {} of old_text in {}",
                occurrence, args.path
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

        Ok(format!("Edited {} (occurrence {})", args.path, occurrence))
    }
}

impl Tool for DeleteFileTool {
    const NAME: &'static str = "delete_file";
    type Error = AgentError;
    type Args = DeleteFileArgs;
    type Output = String;

    async fn definition(&self, _prompt: String) -> ToolDefinition {
        serde_json::from_value(json!({
            "name": Self::NAME,
            "description": "Delete a file from the workspace. Use with caution as this operation cannot be undone.",
            "parameters": {
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Relative path inside the workspace."
                    }
                },
                "required": ["path"]
            }
        }))
        .expect("valid tool definition")
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let path = safe_path(&self.state.workdir, &args.path)?;
        
        // Check if path exists and is a file (not a directory)
        if !path.exists() {
            return Err(AgentError::Message(format!(
                "delete_file failed: {} does not exist",
                args.path
            )));
        }
        
        if path.is_dir() {
            return Err(AgentError::Message(format!(
                "delete_file failed: {} is a directory, use bash with rm -rf instead",
                args.path
            )));
        }
        
        fs::remove_file(&path).map_err(|err| {
            AgentError::Message(format!("delete_file failed for {}: {err}", args.path))
        })?;
        
        Ok(format!("Deleted {}", args.path))
    }
}

impl Tool for ListFilesTool {
    const NAME: &'static str = "list_files";
    type Error = AgentError;
    type Args = ListFilesArgs;
    type Output = String;

    async fn definition(&self, _prompt: String) -> ToolDefinition {
        serde_json::from_value(json!({
            "name": Self::NAME,
            "description": "List files and directories in the workspace. Can list recursively to explore the project structure.",
            "parameters": {
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Relative path inside the workspace. Defaults to current directory."
                    },
                    "recursive": {
                        "type": "boolean",
                        "description": "If true, list files recursively. Defaults to false."
                    }
                },
                "required": []
            }
        }))
        .expect("valid tool definition")
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let base_path = if let Some(ref p) = args.path {
            safe_path(&self.state.workdir, p)?
        } else {
            self.state.workdir.clone()
        };
        
        if !base_path.exists() {
            return Err(AgentError::Message(format!(
                "list_files failed: {} does not exist",
                args.path.unwrap_or_else(|| ".".to_string())
            )));
        }
        
        let recursive = args.recursive.unwrap_or(false);
        let mut entries = Vec::new();
        
        if recursive {
            // Recursive listing with indentation
            fn list_recursive(path: &Path, base: &Path, indent: usize, entries: &mut Vec<String>) {
                let prefix = "  ".repeat(indent);
                if let Ok(items) = fs::read_dir(path) {
                    let mut items_vec: Vec<_> = items.filter_map(Result::ok).collect();
                    items_vec.sort_by_key(|a| a.file_name());
                    
                    for entry in items_vec {
                        let entry_path = entry.path();
                        let name = entry.file_name().to_string_lossy().to_string();
                        let _relative = entry_path.strip_prefix(base).unwrap_or(&entry_path);
                        
                        let marker = if entry_path.is_dir() { "/" } else { "" };
                        entries.push(format!("{}{}{}", prefix, name, marker));
                        
                        if entry_path.is_dir() {
                            list_recursive(&entry_path, base, indent + 1, entries);
                        }
                    }
                }
            }
            list_recursive(&base_path, &base_path, 0, &mut entries);
        } else {
            // Non-recursive listing
            if let Ok(items) = fs::read_dir(&base_path) {
                let mut items_vec: Vec<_> = items.filter_map(Result::ok).collect();
                items_vec.sort_by_key(|a| a.file_name());
                
                for entry in items_vec {
                    let path = entry.path();
                    let name = entry.file_name().to_string_lossy().to_string();
                    let marker = if path.is_dir() { "/" } else { "" };
                    entries.push(format!("{}{}", name, marker));
                }
            }
        }
        
        if entries.is_empty() {
            Ok("(empty directory)".to_string())
        } else {
            Ok(entries.join("\n"))
        }
    }
}

impl Tool for SearchFilesTool {
    const NAME: &'static str = "search_files";
    type Error = AgentError;
    type Args = SearchFilesArgs;
    type Output = String;

    async fn definition(&self, _prompt: String) -> ToolDefinition {
        serde_json::from_value(json!({
            "name": Self::NAME,
            "description": "Search for a pattern in files within the workspace. Can search recursively to find all matches.",
            "parameters": {
                "type": "object",
                "properties": {
                    "pattern": {
                        "type": "string",
                        "description": "The text pattern to search for in files."
                    },
                    "path": {
                        "type": "string",
                        "description": "Relative path inside the workspace to search. Defaults to current directory."
                    },
                    "recursive": {
                        "type": "boolean",
                        "description": "If true, search recursively in subdirectories. Defaults to false."
                    }
                },
                "required": ["pattern"]
            }
        }))
        .expect("valid tool definition")
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let base_path = if let Some(ref p) = args.path {
            safe_path(&self.state.workdir, p)?
        } else {
            self.state.workdir.clone()
        };
        
        if !base_path.exists() {
            return Err(AgentError::Message(format!(
                "search_files failed: {} does not exist",
                args.path.unwrap_or_else(|| ".".to_string())
            )));
        }
        
        let recursive = args.recursive.unwrap_or(false);
        let mut matches = Vec::new();
        let pattern = &args.pattern;
        
        fn search_in_file(path: &Path, pattern: &str, matches: &mut Vec<String>) -> std::io::Result<()> {
            let content = fs::read_to_string(path)?;
            for (line_num, line) in content.lines().enumerate() {
                if line.contains(pattern) {
                    let relative = path.strip_prefix(env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
                        .unwrap_or(path)
                        .to_string_lossy()
                        .to_string();
                    matches.push(format!("{}:{}: {}", relative, line_num + 1, line.trim()));
                }
            }
            Ok(())
        }
        
        fn search_recursive(path: &Path, pattern: &str, matches: &mut Vec<String>) {
            if path.is_dir() {
                if let Ok(entries) = fs::read_dir(path) {
                    for entry in entries.flatten() {
                        search_recursive(&entry.path(), pattern, matches);
                    }
                }
            } else if path.is_file() {
                // Only search text files (skip binary files based on extension)
                if let Some(ext) = path.extension() {
                    let ext_lower = ext.to_string_lossy().to_lowercase();
                    let text_extensions = ["rs", "txt", "md", "toml", "yaml", "yml", "json", "html", "css", "js", "py", "sh", "bash", "c", "cpp", "h", "go"];
                    if text_extensions.contains(&ext_lower.as_str()) {
                        let _ = search_in_file(path, pattern, matches);
                    }
                } else {
                    // Files without extension might be text files (like Makefile, etc)
                    let _ = search_in_file(path, pattern, matches);
                }
            }
        }
        
        if recursive {
            search_recursive(&base_path, pattern, &mut matches);
        } else {
            if base_path.is_dir() {
                if let Ok(entries) = fs::read_dir(&base_path) {
                    for entry in entries.flatten() {
                        if entry.path().is_file() {
                            let _ = search_in_file(&entry.path(), pattern, &mut matches);
                        }
                    }
                }
            } else {
                let _ = search_in_file(&base_path, pattern, &mut matches);
            }
        }
        
        if matches.is_empty() {
            Ok(format!("No matches found for pattern: {}", pattern))
        } else {
            // Limit matches to avoid excessive output
            let total_count = matches.len();
            let limited_matches = matches.into_iter().take(50).collect::<Vec<_>>();
            if limited_matches.len() == 50 && total_count > 50 {
                Ok(format!(
                    "Found {} matches (showing first 50):\n{}",
                    total_count,
                    limited_matches.join("\n")
                ))
            } else {
                Ok(format!(
                    "Found {} matches:\n{}",
                    limited_matches.len(),
                    limited_matches.join("\n")
                ))
            }
        }
    }
}

impl Tool for CreateDirectoryTool {
    const NAME: &'static str = "create_directory";
    type Error = AgentError;
    type Args = CreateDirectoryArgs;
    type Output = String;

    async fn definition(&self, _prompt: String) -> ToolDefinition {
        serde_json::from_value(json!({
            "name": Self::NAME,
            "description": "Create a directory inside the workspace. Can create parent directories recursively.",
            "parameters": {
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Relative path inside the workspace for the directory to create."
                    },
                    "recursive": {
                        "type": "boolean",
                        "description": "If true, create parent directories as needed. Defaults to true."
                    }
                },
                "required": ["path"]
            }
        }))
        .expect("valid tool definition")
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let path = safe_path(&self.state.workdir, &args.path)?;

        if path.exists() {
            return Err(AgentError::Message(format!(
                "create_directory failed: {} already exists",
                args.path
            )));
        }

        let recursive = args.recursive.unwrap_or(true);

        if recursive {
            fs::create_dir_all(&path).map_err(|err| {
                AgentError::Message(format!(
                    "create_directory failed for {}: {err}",
                    args.path
                ))
            })?;
        } else {
            // Create only the final directory, not parents
            let parent = path.parent().ok_or_else(|| {
                AgentError::Message(format!(
                    "create_directory failed: invalid path {}",
                    args.path
                ))
            })?;

            if !parent.exists() {
                return Err(AgentError::Message(format!(
                    "create_directory failed: parent directory does not exist for {}. Use recursive=true to create parent directories.",
                    args.path
                )));
            }

            fs::create_dir(&path).map_err(|err| {
                AgentError::Message(format!(
                    "create_directory failed for {}: {err}",
                    args.path
                ))
            })?;
        }

        Ok(format!("Created directory: {}", args.path))
    }
}

impl Tool for MoveFileTool {
    const NAME: &'static str = "move_file";
    type Error = AgentError;
    type Args = MoveFileArgs;
    type Output = String;

    async fn definition(&self, _prompt: String) -> ToolDefinition {
        serde_json::from_value(json!({
            "name": Self::NAME,
            "description": "Move or rename a file/directory within the workspace. Can move files to different directories or rename them in place. Will not overwrite existing destination files.",
            "parameters": {
                "type": "object",
                "properties": {
                    "source": {
                        "type": "string",
                        "description": "Source path (relative to workspace) of the file/directory to move."
                    },
                    "destination": {
                        "type": "string",
                        "description": "Destination path (relative to workspace) where the file/directory should be moved."
                    }
                },
                "required": ["source", "destination"]
            }
        }))
        .expect("valid tool definition")
    }

    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let source = safe_path(&self.state.workdir, &args.source)?;
        let destination = safe_path(&self.state.workdir, &args.destination)?;

        // Check if source exists
        if !source.exists() {
            return Err(AgentError::Message(format!(
                "move_file failed: source {} does not exist",
                args.source
            )));
        }

        // Check if destination already exists
        if destination.exists() {
            return Err(AgentError::Message(format!(
                "move_file failed: destination {} already exists",
                args.destination
            )));
        }

        // Move the file/directory
        fs::rename(&source, &destination).map_err(|err| {
            AgentError::Message(format!(
                "move_file failed to move {} to {}: {err}",
                args.source, args.destination
            ))
        })?;

        Ok(format!(
            "Moved {} to {}",
            args.source, args.destination
        ))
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
        .tool(DeleteFileTool {
            state: Arc::clone(&state),
        })
        .tool(ListFilesTool {
            state: Arc::clone(&state),
        })
        .tool(SearchFilesTool {
            state: Arc::clone(&state),
        })
        .tool(CreateDirectoryTool {
            state: Arc::clone(&state),
        })
        .tool(MoveFileTool {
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
        
        // Handle special commands
        if prompt.is_empty() {
            continue;
        }
        
        if matches!(prompt, ".exit" | "exit" | "quit" | "q") {
            println!("👋 Goodbye!");
            break;
        }
        
        if matches!(prompt, ".help" | "help") {
            println!("📖 Available Commands:");
            println!("  .help    - Show this help message");
            println!("  .clear   - Clear conversation history");
            println!("  .exit    - Exit the agent");
            println!("\n🛠️  Available Tools:");
            println!("  bash         - Run shell commands");
            println!("  read_file    - Read file contents");
            println!("  write_file   - Write or overwrite files");
            println!("  edit_file    - Replace text in files");
            println!("  delete_file      - Delete files");
            println!("  list_files       - List directory contents");
            println!("  search_files     - Search for patterns in files");
            println!("  create_directory - Create directories");
            println!("  move_file        - Move or rename files and directories");
            println!("\n💡 Tips:");
            println!("  - Use read_file with 'limit' for large files");
            println!("  - Use list_files with 'recursive: true' for deep structures");
            println!("  - Use search_files to find patterns across files");
            println!("  - The agent remembers previous conversation context");
            println!("  - Use read_file with 'limit' for large files");
            println!("  - Use list_files with 'recursive: true' for deep structures");
            println!("  - The agent remembers previous conversation context");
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

pub fn safe_path(workdir: &Path, input: &str) -> Result<PathBuf, AgentError> {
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

pub fn truncate_lines(text: &str, max_lines: usize, max_bytes: usize) -> String {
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

pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.replace('\n', "\\n");
    }

    let shortened: String = text.chars().take(max_chars).collect();
    format!("{}...(truncated)", shortened.replace('\n', "\\n"))
}
