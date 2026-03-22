use rig::agent::{HookAction, PromptHook, ToolCallHookAction};

use crate::truncate_chars;

#[derive(Clone)]
pub struct LoggingHook;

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
