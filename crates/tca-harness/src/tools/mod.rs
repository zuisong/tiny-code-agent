use std::sync::Arc;

use tca_agent_core::types::{AgentTool, AgentToolResult, ToolResultContent};
use futures::future::BoxFuture;

pub mod bash;
pub mod file;
pub mod search;
pub mod skill;
pub mod truncate;
pub mod file_mutation;
pub mod path;
pub mod edit_diff;

pub use bash::create_bash_tool;
pub use file::{create_read_tool, create_write_tool, create_edit_tool, create_delete_tool, create_directory_tool, create_move_tool, create_read_alias_tool, create_write_alias_tool, create_edit_alias_tool};
pub use search::{create_list_tool, create_search_tool};
pub use skill::create_load_skill_tool;

use crate::state::HarnessState;
use crate::skills::SkillRegistry;
use crate::permissions::PermissionPolicy;

pub struct ToolRegistry {
    tools: Vec<AgentTool>,
}

impl ToolRegistry {
    pub fn new() -> Self {
        Self { tools: Vec::new() }
    }

    pub fn register(&mut self, tool: AgentTool) {
        self.tools.push(tool);
    }

    pub fn all(&self) -> &[AgentTool] {
        &self.tools
    }
}

impl Default for ToolRegistry {
    fn default() -> Self {
        Self::new()
    }
}

// Real build_toolset - 1:1 with pi's tools, using schemars for parameters
pub fn build_toolset(
    state: Arc<HarnessState>,
    skills: Arc<SkillRegistry>,
    policy: Option<Arc<PermissionPolicy>>,
) -> Vec<AgentTool> {
    let pol = policy.clone();
    vec![
        create_bash_tool(Arc::clone(&state), pol.clone()),
        create_read_tool(Arc::clone(&state)),
        create_read_alias_tool(Arc::clone(&state)),
        create_write_tool(Arc::clone(&state)),
        create_write_alias_tool(Arc::clone(&state)),
        create_edit_tool(Arc::clone(&state)),
        create_edit_alias_tool(Arc::clone(&state)),
        create_delete_tool(Arc::clone(&state)),
        create_directory_tool(Arc::clone(&state)),
        create_move_tool(Arc::clone(&state)),
        create_list_tool(Arc::clone(&state)),
        create_search_tool(Arc::clone(&state)),
        create_load_skill_tool(skills),
    ]
}

// Compatibility stub for old signature
pub fn build_toolset_stub() -> Vec<AgentTool> {
    // fallback for tests that don't have state
    let state = Arc::new(HarnessState::from_workdir(std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."))));
    let skills = Arc::new(SkillRegistry::default());
    build_toolset(state, skills, None)
}

// Legacy overload that matches original builder signature with PathBuf state
pub fn build_toolset_with_state(
    _state: Arc<std::path::PathBuf>,
    _skills: Arc<SkillRegistry>,
    _policy: Arc<PermissionPolicy>,
) -> Vec<AgentTool> {
    build_toolset_stub()
}

// Keep old stub name for harness internal use
pub fn build_toolset_simple() -> Vec<AgentTool> {
    build_toolset_stub()
}
