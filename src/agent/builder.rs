use std::{env, path::Path, path::PathBuf, sync::Arc};

use rig::tool::ToolSet;

use crate::{
    AgentState,
    config::AgentConfig,
    skills::SkillRegistry,
    tools::{
        BashTool, CreateDirectoryTool, DeleteFileTool, EditFileAliasTool, EditFileTool, ListFilesTool,
        LoadSkillTool, MoveFileTool, ReadFileAliasTool, ReadFileTool, SearchFilesTool, WriteFileAliasTool,
        WriteFileTool,
    },
};

pub fn build_state(workdir: PathBuf) -> Arc<AgentState> {
    let cfg = AgentConfig::load_layered(&workdir).unwrap_or_default();
    build_state_with_config(workdir, &cfg)
}

pub fn build_state_with_config(workdir: PathBuf, cfg: &AgentConfig) -> Arc<AgentState> {
    let (shell_path, shell_name) = resolve_shell();
    Arc::new(AgentState {
        workdir,
        shell_path,
        shell_name,
        max_output_bytes: cfg.max_output_bytes,
    })
}

// pi-style: rig only for API — build ToolSet directly for pi_loop (no rig::agent::Agent, no MCP)
pub fn build_toolset(
    state: Arc<AgentState>,
    skills: Arc<SkillRegistry>,
    policy: Option<Arc<crate::agent::permissions::PermissionPolicy>>,
) -> ToolSet {
    let bash = if let Some(p) = policy {
        BashTool::with_policy(Arc::clone(&state), p)
    } else {
        BashTool::new(Arc::clone(&state))
    };
    let mut set = ToolSet::default();
    set.add_tool(bash);
    // pi names: read/write/edit + tiny legacy aliases read_file/write_file/edit_file for compat
    set.add_tool(ReadFileTool::new(Arc::clone(&state)));
    set.add_tool(ReadFileAliasTool::new(Arc::clone(&state)));
    set.add_tool(WriteFileTool::new(Arc::clone(&state)));
    set.add_tool(WriteFileAliasTool::new(Arc::clone(&state)));
    set.add_tool(EditFileTool::new(Arc::clone(&state)));
    set.add_tool(EditFileAliasTool::new(Arc::clone(&state)));
    set.add_tool(DeleteFileTool::new(Arc::clone(&state)));
    set.add_tool(ListFilesTool::new(Arc::clone(&state)));
    set.add_tool(SearchFilesTool::new(Arc::clone(&state)));
    set.add_tool(CreateDirectoryTool::new(Arc::clone(&state)));
    set.add_tool(LoadSkillTool::new(skills));
    set.add_tool(MoveFileTool::new(state));
    set
}

pub fn system_prompt(workdir: &Path, shell_name: &str, skills: &SkillRegistry) -> String {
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
