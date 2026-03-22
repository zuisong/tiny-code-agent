use std::{env, path::Path, path::PathBuf, sync::Arc};

use rig::{prelude::*, providers::openai};

use crate::{
    AgentState, DEFAULT_OUTPUT_LIMIT,
    skills::SkillRegistry,
    tools::{
        BashTool, CreateDirectoryTool, DeleteFileTool, EditFileTool, ListFilesTool, LoadSkillTool,
        MoveFileTool, ReadFileTool, SearchFilesTool, WriteFileTool,
    },
};

pub fn build_state(workdir: PathBuf) -> Arc<AgentState> {
    let (shell_path, shell_name) = resolve_shell();

    Arc::new(AgentState {
        workdir,
        shell_path,
        shell_name,
        max_output_bytes: DEFAULT_OUTPUT_LIMIT,
    })
}

pub fn build_agent(
    client: openai::CompletionsClient,
    model: String,
    state: Arc<AgentState>,
    skills: Arc<SkillRegistry>,
) -> rig::agent::Agent<impl rig::completion::CompletionModel> {
    let preamble = system_prompt(&state.workdir, &state.shell_name, &skills);

    client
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
        .tool(LoadSkillTool::new(skills))
        .tool(MoveFileTool::new(state))
        .build()
}

fn system_prompt(workdir: &Path, shell_name: &str, skills: &SkillRegistry) -> String {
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
- Use delete_file carefully as it cannot be undone.
- Use load_skill when specialized workflow knowledge is relevant.

Skills available:
{}",
        skills.descriptions_for_system_prompt(),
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
