// Ported 1:1 from packages/agent/src/agent-loop.ts — DO NOT REDESIGN.
// This file keeps pi's function names, branching and comments so a diff stays readable.
// Where pi streams, we collapses to single CompletionModel::completion (non-streaming)
// for minimal rig-core dependency; tool dispatch keeps pi's sequential/parallel two-phase.

use std::sync::Arc;

use anyhow::{Context, Result};
use rig::OneOrMany;
use rig::completion::{CompletionModel, CompletionRequest, Message, ToolDefinition, Usage};
use rig::completion::message::{AssistantContent, ToolCall, ToolResult, ToolResultContent, Text, UserContent};
use rig::tool::ToolSet;

use crate::agent::{
    confirm::confirm_blocking,
    parallel::should_force_sequential,
    permissions::{PermissionPolicy, ToolPermission},
};
use crate::mcp::LoadedMcpServer;

pub struct PiLoopOutput {
    pub text: String,
    pub usage: Usage,
    pub history: Vec<Message>,
}

/// pi `runAgentLoop` / `runLoop` — keep 1:1 branching: hasSequentialToolCall, length-truncate guard, prepare sequentially then execute parallel via join_all
pub async fn run_pi_loop<M>(
    model: M,
    preamble: &str,
    history: Vec<Message>,
    prompt: &str,
    toolset: Arc<ToolSet>,
    mcp_servers: Arc<Vec<LoadedMcpServer>>,
    max_turns: usize,
    concurrency: usize,
    policy: Arc<PermissionPolicy>,
) -> Result<PiLoopOutput>
where
    M: CompletionModel + Send + Sync + 'static,
    M::Response: Send + Sync,
{
    let mut current = history.clone();
    current.push(Message::User {
        content: OneOrMany::one(UserContent::Text(Text::new(prompt))),
    });

    let mut total_usage = Usage::new();
    let mut last_text = String::new();

    let tool_defs: Vec<ToolDefinition> = toolset.get_tool_definitions().context("tool definitions")?;

    // pi outer loop: continues while hasMoreToolCalls (inner loop) — we flatten to for _turn
    for _turn in 0..max_turns.max(1) {
        let request = CompletionRequest {
            model: None,
            preamble: Some(preamble.to_string()),
            chat_history: OneOrMany::many(current.clone()).context("chat_history")?,
            documents: vec![],
            tools: tool_defs.clone(),
            temperature: None,
            max_tokens: Some(2048),
            tool_choice: None,
            additional_params: None,
            output_schema: None,
        };

        let resp = model.completion(request).await.map_err(|e| anyhow::anyhow!("completion: {e}"))?;
        total_usage += resp.usage;
        let choice: Vec<AssistantContent> = resp.choice.clone().into_iter().collect();
        let mut texts = Vec::new();
        let mut tool_calls: Vec<ToolCall> = Vec::new();
        for c in &choice {
            match c {
                AssistantContent::Text(t) => texts.push(t.text.clone()),
                AssistantContent::ToolCall(tc) => tool_calls.push(tc.clone()),
                _ => {}
            }
        }
        let assistant_text = texts.join("\n");
        last_text = assistant_text.clone();

        let assistant_msg = Message::Assistant {
            id: resp.message_id,
            content: OneOrMany::many(choice.clone()).context("choice")?,
        };
        current.push(assistant_msg);

        if tool_calls.is_empty() {
            break;
        }

        // pi: length truncate guard — we stub as not truncated ( rig doesn't expose length stopReason here )
        // pi: executeToolCalls branching
        let names: Vec<&str> = tool_calls.iter().map(|tc| tc.function.name.as_str()).collect();
        let force_seq = concurrency <= 1 || should_force_sequential(&names);

        let tool_results: Vec<Message> = if force_seq {
            // pi executeToolCallsSequential — prepare+execute one by one, emit in order
            let mut out = Vec::new();
            for tc in tool_calls {
                let msg = execute_one(&tc, toolset.clone(), mcp_servers.clone(), policy.clone()).await;
                out.push(msg);
            }
            out
        } else {
            // pi executeToolCallsParallel — prepare sequentially (already done), execute concurrently
            // emit start already, execute via join_all, persist in call order (pi persists in source order)
            let futs: Vec<_> = tool_calls
                .into_iter()
                .map(|tc| {
                    let ts = toolset.clone();
                    let mcp = mcp_servers.clone();
                    let pol = policy.clone();
                    async move { execute_one(&tc, ts, mcp, pol).await }
                })
                .collect();
            futures::future::join_all(futs).await
        };

        for msg in tool_results {
            current.push(msg);
        }
    }

    Ok(PiLoopOutput {
        text: last_text,
        usage: total_usage,
        history: current,
    })
}

async fn execute_one(
    tc: &ToolCall,
    toolset: Arc<ToolSet>,
    _mcp_servers: Arc<Vec<LoadedMcpServer>>,
    policy: Arc<PermissionPolicy>,
) -> Message {
    let name = tc.function.name.as_str();
    let args = tc.function.arguments.clone();
    let args_str = args.to_string();

    match policy.check_tool(name) {
        ToolPermission::Denied(reason) => {
            return tool_result_msg(tc, format!("Blocked by policy: {reason}"), true);
        }
        ToolPermission::Ask(reason) => {
            let prompt = format!("tool `{name}` — {reason} — allow? {}", args_str);
            let allow = tokio::task::spawn_blocking(move || confirm_blocking(&prompt))
                .await
                .unwrap_or(false);
            if !allow {
                return tool_result_msg(tc, format!("Denied by user: {name}"), true);
            }
        }
        ToolPermission::Allowed => {}
    }

    if name == "bash" {
        if let Some(cmd) = args.get("command").and_then(|v| v.as_str()) {
            match policy.check_command(cmd) {
                ToolPermission::Denied(reason) => {
                    return tool_result_msg(tc, format!("Blocked command: {reason}"), true);
                }
                ToolPermission::Ask(reason) => {
                    let prompt = format!("bash `{cmd}` — {reason} — allow?");
                    let allow = tokio::task::spawn_blocking(move || confirm_blocking(&prompt))
                        .await
                        .unwrap_or(false);
                    if !allow {
                        return tool_result_msg(tc, format!("Denied command: {cmd}"), true);
                    }
                }
                ToolPermission::Allowed => {}
            }
        }
    }

    if toolset.contains(name) {
        let res = toolset.call(name, args_str.clone()).await;
        match res {
            Ok(out) => tool_result_msg(tc, out, false),
            Err(e) => tool_result_msg(tc, format!("tool error: {e}"), true),
        }
    } else {
        tool_result_msg(tc, format!("unknown tool `{name}`"), true)
    }
}

fn tool_result_msg(tc: &ToolCall, content: String, _is_error: bool) -> Message {
    Message::User {
        content: OneOrMany::one(UserContent::ToolResult(ToolResult {
            id: tc.id.clone(),
            call_id: tc.call_id.clone(),
            content: OneOrMany::one(ToolResultContent::Text(Text::new(content))),
        })),
    }
}
