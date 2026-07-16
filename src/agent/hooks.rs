use rig::agent::{AgentHook, Flow, HookContext, StepEvent};

use crate::truncate_chars;

#[derive(Clone)]
pub struct LoggingHook;

impl<M> AgentHook<M> for LoggingHook
where
    M: rig::completion::CompletionModel,
{
    async fn on_event(&self, _ctx: &HookContext, event: StepEvent<'_, M>) -> Flow {
        match event {
            StepEvent::ToolCall {
                tool_name, args, ..
            } => {
                eprintln!("tool> {tool_name} {args}");
                Flow::Continue
            }
            StepEvent::ToolResult {
                tool_name, result, ..
            } => {
                eprintln!("tool< {tool_name} {}", truncate_chars(result, 240));
                Flow::Continue
            }
            _ => Flow::Continue,
        }
    }
}
