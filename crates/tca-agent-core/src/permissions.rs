use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PermissionMode {
    /// Read-only + plan edits (pi's plan mode analog)
    Plan,
    /// Ask before destructive tools
    Ask,
    /// Allow all configured tools (default for tiny)
    Allow,
}

impl Default for PermissionMode {
    fn default() -> Self {
        Self::Allow
    }
}

impl std::str::FromStr for PermissionMode {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "plan" => Ok(Self::Plan),
            "ask" => Ok(Self::Ask),
            "allow" | "normal" | "auto" => Ok(Self::Allow),
            _ => Err(format!("unknown permission mode: {s}")),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct PermissionPolicy {
    pub mode: PermissionMode,
    pub allow_tools: Vec<String>,
    pub deny_tools: Vec<String>,
    pub allow_commands: Vec<String>,
    pub deny_commands: Vec<String>,
}

impl PermissionPolicy {
    // from_config moved to tca-harness / crates/tca; kept minimal here to avoid circular dep
    pub fn from_lists(
        mode: PermissionMode,
        allow_tools: Vec<String>,
        deny_tools: Vec<String>,
    ) -> Self {
        Self {
            mode,
            allow_tools,
            deny_tools,
            allow_commands: vec![],
            deny_commands: vec![],
        }
    }

    pub fn is_tool_allowed(&self, tool_name: &str) -> bool {
        if self.deny_tools.iter().any(|p| matches_glob(tool_name, p)) {
            return false;
        }
        if self.allow_tools.is_empty() {
            return true;
        }
        self.allow_tools.iter().any(|p| matches_glob(tool_name, p))
    }

    pub fn check_tool(&self, tool_name: &str) -> ToolPermission {
        if !self.is_tool_allowed(tool_name) {
            return ToolPermission::Denied(format!("tool `{tool_name}` is denied by policy"));
        }
        match self.mode {
            PermissionMode::Plan if is_mutating_tool(tool_name) => ToolPermission::Ask(format!(
                "plan mode: tool `{tool_name}` requires approval (read-only by default)"
            )),
            PermissionMode::Ask if is_mutating_tool(tool_name) => {
                ToolPermission::Ask(format!("tool `{tool_name}` requires approval"))
            }
            _ => ToolPermission::Allowed,
        }
    }

    pub fn check_command(&self, command: &str) -> ToolPermission {
        let lower = command.to_lowercase();
        for pat in &self.deny_commands {
            if lower.contains(&pat.to_lowercase()) {
                return ToolPermission::Denied(format!(
                    "command denied by policy (matched `{pat}`)"
                ));
            }
        }
        if !self.allow_commands.is_empty()
            && !self
                .allow_commands
                .iter()
                .any(|p| lower.contains(&p.to_lowercase()))
        {
            return ToolPermission::Denied("command not in allowlist".to_string());
        }
        ToolPermission::Allowed
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolPermission {
    Allowed,
    Ask(String),
    Denied(String),
}

fn is_mutating_tool(name: &str) -> bool {
    matches!(
        name,
        "write_file" | "edit_file" | "delete_file" | "create_directory" | "move_file" | "bash"
    )
}

fn matches_glob(name: &str, pattern: &str) -> bool {
    if pattern.contains('*') {
        // simple wildcard: prefix/suffix/infix *
        let parts: Vec<&str> = pattern.split('*').collect();
        if parts.len() == 2 {
            let (prefix, suffix) = (parts[0], parts[1]);
            return name.starts_with(prefix) && name.ends_with(suffix);
        }
        // fallback: contains
        pattern.replace('*', "").is_empty() || name.contains(&pattern.replace('*', ""))
    } else {
        name == pattern
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlist_blocks() {
        let pol = PermissionPolicy {
            allow_tools: vec!["read_file".into(), "list_files".into()],
            ..Default::default()
        };
        assert_eq!(pol.check_tool("read_file"), ToolPermission::Allowed);
        assert!(matches!(pol.check_tool("bash"), ToolPermission::Denied(_)));
    }

    #[test]
    fn plan_mode_asks_for_mutation() {
        let pol = PermissionPolicy {
            mode: PermissionMode::Plan,
            ..Default::default()
        };
        assert_eq!(pol.check_tool("read_file"), ToolPermission::Allowed);
        assert!(matches!(pol.check_tool("write_file"), ToolPermission::Ask(_)));
        assert!(matches!(pol.check_tool("bash"), ToolPermission::Ask(_)));
    }

    #[test]
    fn deny_commands() {
        let pol = PermissionPolicy {
            deny_commands: vec!["rm -rf".into()],
            ..Default::default()
        };
        assert!(matches!(pol.check_command("rm -rf /tmp/x"), ToolPermission::Denied(_)));
        assert_eq!(pol.check_command("cargo test"), ToolPermission::Allowed);
    }
}
