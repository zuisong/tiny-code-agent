#![allow(non_snake_case)]
// Ported 1:1 from packages/agent/src/agent-loop.ts — DO NOT REDESIGN.
// Keeps pi's function names, branching and comments so a diff stays readable.
// Where pi streams, we drive `StreamFn` (stream.rs) which may be rig-backed.

use std::sync::Arc;

use anyhow::Result;
use futures::future::BoxFuture;

use crate::types::{
    AbortSignal, AgentContext, AgentEvent, AgentLoopConfig, AgentMessage, AgentTool, AgentToolCall,
    AgentToolResult, AfterToolCallContext, AfterToolCallResult, AssistantContent, AssistantMessage,
    AssistantMessageEvent, BeforeToolCallContext, BeforeToolCallResult, LlmContext, Message,
    SimpleStreamOptions, StopReason, ToolResultContent, ToolResultMessage, Usage,
};
use tca_ai::stream::{AssistantMessageEventStream, StreamFn};

// ---------------------------------------------------------------------------
// Event sink — mirrors `AgentEventSink = (event) => Promise<void>|void`
// ---------------------------------------------------------------------------

pub type AgentEventSink = Arc<dyn Fn(AgentEvent) -> BoxFuture<'static, ()> + Send + Sync>;

fn sink_noop() -> AgentEventSink {
    Arc::new(|_| Box::pin(async {}))
}

// ---------------------------------------------------------------------------
// Public loop entry points — pi `agentLoop` / `agentLoopContinue` / `runAgentLoop`
// ---------------------------------------------------------------------------

/// `agentLoop` — start with new prompt messages, returns newMessages.
/// Emits `agent_start`/`turn_start`/`message_*`/`agent_end` via `emit`.
pub async fn agent_loop(
    prompts: Vec<AgentMessage>,
    context: AgentContext,
    config: AgentLoopConfig,
    signal: Option<AbortSignal>,
    stream_fn: StreamFn,
    emit: AgentEventSink,
) -> Result<Vec<AgentMessage>> {
    run_agent_loop(prompts, context, config, emit, signal, stream_fn).await
}

pub async fn agent_loop_continue(
    context: AgentContext,
    config: AgentLoopConfig,
    signal: Option<AbortSignal>,
    stream_fn: StreamFn,
    emit: AgentEventSink,
) -> Result<Vec<AgentMessage>> {
    if context.messages.is_empty() {
        anyhow::bail!("Cannot continue: no messages in context");
    }
    if let Some(AgentMessage::Assistant(_)) = context.messages.last() {
        anyhow::bail!("Cannot continue from message role: assistant");
    }
    run_agent_loop_continue(context, config, emit, signal, stream_fn).await
}

pub async fn run_agent_loop(
    prompts: Vec<AgentMessage>,
    context: AgentContext,
    config: AgentLoopConfig,
    emit: AgentEventSink,
    signal: Option<AbortSignal>,
    stream_fn: StreamFn,
) -> Result<Vec<AgentMessage>> {
    let mut new_messages = prompts.clone();
    let mut current_context = AgentContext {
        system_prompt: context.system_prompt.clone(),
        systemPrompt: context.systemPrompt.clone(),
        messages: [context.messages.clone(), prompts.clone()].concat(),
        tools: context.tools.clone(),
    };

    emit(AgentEvent::AgentStart).await;
    emit(AgentEvent::TurnStart).await;
    for p in &prompts {
        emit(AgentEvent::MessageStart { message: p.clone() }).await;
        emit(AgentEvent::MessageEnd { message: p.clone() }).await;
    }

    run_loop(&mut current_context, &mut new_messages, config, signal, emit, stream_fn).await?;
    Ok(new_messages)
}

pub async fn run_agent_loop_continue(
    mut current_context: AgentContext,
    config: AgentLoopConfig,
    emit: AgentEventSink,
    signal: Option<AbortSignal>,
    stream_fn: StreamFn,
) -> Result<Vec<AgentMessage>> {
    if current_context.messages.is_empty() {
        anyhow::bail!("Cannot continue: no messages in context");
    }
    if let Some(AgentMessage::Assistant(_)) = current_context.messages.last() {
        anyhow::bail!("Cannot continue from message role: assistant");
    }
    let mut new_messages = Vec::new();
    emit(AgentEvent::AgentStart).await;
    emit(AgentEvent::TurnStart).await;
    run_loop(&mut current_context, &mut new_messages, config, signal, emit, stream_fn).await?;
    Ok(new_messages)
}

// ---------------------------------------------------------------------------
// Inner loop — pi `runLoop`
// ---------------------------------------------------------------------------

async fn run_loop(
    initial_context: &mut AgentContext,
    new_messages: &mut Vec<AgentMessage>,
    mut config: AgentLoopConfig,
    signal: Option<AbortSignal>,
    emit: AgentEventSink,
    stream_fn: StreamFn,
) -> Result<()> {
    let mut current_context = initial_context.clone();
    let mut first_turn = new_messages.is_empty() || {
        // if called via run_agent_loop, first turn already emitted
        // check if we already emitted turn_start
        false
    };
    // Track whether outer agent_start/turn_start already emitted (caller did)
    // For run_agent_loop we already emitted, so first_turn = false
    let caller_emitted_first_turn = !new_messages.is_empty() && {
        // heuristic: if new_messages contains prompts, caller emitted turn_start
        true
    };
    first_turn = !caller_emitted_first_turn;

    let mut pending_messages: Vec<AgentMessage> = if let Some(f) = &config.get_steering_messages {
        f().await
    } else if let Some(f) = &config.getSteeringMessages {
        f().await
    } else {
        Vec::new()
    };

    // Outer loop: continues when queued follow-up messages arrive after agent would stop
    loop {
        let mut has_more_tool_calls = true;
        // Inner loop: process tool calls and steering messages
        while has_more_tool_calls || !pending_messages.is_empty() {
            if !first_turn {
                emit(AgentEvent::TurnStart).await;
            } else {
                first_turn = false;
            }

            if !pending_messages.is_empty() {
                for msg in pending_messages.drain(..) {
                    emit(AgentEvent::MessageStart { message: msg.clone() }).await;
                    emit(AgentEvent::MessageEnd { message: msg.clone() }).await;
                    current_context.messages.push(msg.clone());
                    new_messages.push(msg);
                }
            }

            let message = stream_assistant_response(&mut current_context, &config, signal.clone(), Arc::clone(&emit), Arc::clone(&stream_fn)).await?;
            new_messages.push(AgentMessage::Assistant(message.clone()));

            if matches!(message.stop_reason, StopReason::Error | StopReason::Aborted) {
                emit(AgentEvent::TurnEnd { message: AgentMessage::Assistant(message), toolResults: vec![], tool_results: vec![] }).await;
                emit(AgentEvent::AgentEnd { messages: new_messages.clone() }).await;
                *initial_context = current_context;
                return Ok(());
            }

            let tool_calls: Vec<AgentToolCall> = message.content.iter().filter_map(|c| match c {
                AssistantContent::ToolCall(tc) => Some(tc.clone()),
                _ => None,
            }).collect();

            let mut tool_results: Vec<ToolResultMessage> = Vec::new();
            has_more_tool_calls = false;
            if !tool_calls.is_empty() {
                let batch = if message.stop_reason == StopReason::Length {
                    fail_tool_calls_from_truncated_message(&tool_calls, Arc::clone(&emit)).await
                } else {
                    execute_tool_calls(&current_context, &message, &config, signal.clone(), Arc::clone(&emit)).await
                };
                has_more_tool_calls = !batch.terminate;
                for r in &batch.messages {
                    current_context.messages.push(AgentMessage::ToolResult(r.clone()));
                    new_messages.push(AgentMessage::ToolResult(r.clone()));
                    tool_results.push(r.clone());
                }
            }

            emit(AgentEvent::TurnEnd { message: AgentMessage::Assistant(message.clone()), toolResults: tool_results.clone(), tool_results: tool_results.clone() }).await;

            // prepareNextTurn — may replace context/model/thinkingLevel
            let next_ctx = ShouldStopCtx { message: message.clone(), tool_results: tool_results.clone(), context: current_context.clone(), new_messages: new_messages.clone() };
            let snapshot = if let Some(f) = &config.prepare_next_turn {
                f(crate::types::PrepareNextTurnContext {
                    message: message.clone(),
                    tool_results: tool_results.clone(),
                    toolResults: tool_results.clone(),
                    context: current_context.clone(),
                    new_messages: new_messages.clone(),
                    newMessages: new_messages.clone(),
                }, signal.clone()).await
            } else if let Some(f) = &config.prepareNextTurn {
                f(crate::types::PrepareNextTurnContext {
                    message: message.clone(),
                    tool_results: tool_results.clone(),
                    toolResults: tool_results.clone(),
                    context: current_context.clone(),
                    new_messages: new_messages.clone(),
                    newMessages: new_messages.clone(),
                }, signal.clone()).await
            } else {
                None
            };
            if let Some(update) = snapshot {
                if let Some(ctx) = update.context { current_context = ctx; }
                if let Some(model) = update.model { config.model = model; }
                if let Some(level) = update.thinking_level.or(update.thinkingLevel) {
                    config.reasoning = if level == crate::types::ThinkingLevel::Off { None } else { Some(level) };
                }
            }

            let should_stop = if let Some(f) = &config.should_stop_after_turn {
                f(crate::types::ShouldStopAfterTurnContext {
                    message: message.clone(),
                    tool_results: tool_results.clone(),
                    toolResults: tool_results.clone(),
                    context: current_context.clone(),
                    new_messages: new_messages.clone(),
                    newMessages: new_messages.clone(),
                }, signal.clone()).await
            } else if let Some(f) = &config.shouldStopAfterTurn {
                f(crate::types::ShouldStopAfterTurnContext {
                    message: message.clone(),
                    tool_results: tool_results.clone(),
                    toolResults: tool_results.clone(),
                    context: current_context.clone(),
                    new_messages: new_messages.clone(),
                    newMessages: new_messages.clone(),
                }, signal.clone()).await
            } else {
                false
            };
            if should_stop {
                emit(AgentEvent::AgentEnd { messages: new_messages.clone() }).await;
                *initial_context = current_context;
                return Ok(());
            }

            pending_messages = if let Some(f) = &config.get_steering_messages {
                f().await
            } else if let Some(f) = &config.getSteeringMessages {
                f().await
            } else {
                Vec::new()
            };
        }

        let follow_up = if let Some(f) = &config.get_follow_up_messages {
            f().await
        } else if let Some(f) = &config.getFollowUpMessages {
            f().await
        } else {
            Vec::new()
        };
        if !follow_up.is_empty() {
            pending_messages = follow_up;
            continue;
        }
        break;
    }

    emit(AgentEvent::AgentEnd { messages: new_messages.clone() }).await;
    *initial_context = current_context;
    Ok(())
}

struct ShouldStopCtx {
    message: AssistantMessage,
    tool_results: Vec<ToolResultMessage>,
    context: AgentContext,
    new_messages: Vec<AgentMessage>,
}

// ---------------------------------------------------------------------------
// streamAssistantResponse — pi streamAssistantResponse
// ---------------------------------------------------------------------------

async fn stream_assistant_response(
    context: &mut AgentContext,
    config: &AgentLoopConfig,
    signal: Option<AbortSignal>,
    emit: AgentEventSink,
    stream_fn: StreamFn,
) -> Result<AssistantMessage> {
    let mut messages = context.messages.clone();
    if let Some(f) = &config.transform_context {
        messages = f(messages, signal.clone()).await;
    } else if let Some(f) = &config.transformContext {
        messages = f(messages, signal.clone()).await;
    }

    let llm_messages: Vec<Message> = (config.convert_to_llm)(messages.clone()).await;
    if let Some(f) = &config.transformContext { let _ = f; }
    // Also support convertToLlm alias
    let llm_messages2: Vec<Message> = (config.convertToLlm)(messages).await;
    // Use the primary (convert_to_llm) — if caller set only convertToLlm, it is same Arc as convert_to_llm in Default.
    // We already called convert_to_llm above; keep that result. The second call is redundant but ensures alias works.
    let llm_messages = llm_messages;

    let llm_context = LlmContext {
        system_prompt: Some(context.system_prompt.clone()),
        messages: llm_messages,
        tools: Some(context.tools.iter().map(|t| crate::types::LlmTool {
            name: t.name.clone(),
            description: t.description.clone(),
            parameters: t.parameters.clone(),
        }).collect()),
    };

    let api_key = if let Some(f) = &config.get_api_key {
        f(config.model.provider.clone()).await
    } else if let Some(f) = &config.getApiKey {
        f(config.model.provider.clone()).await
    } else {
        config.api_key.clone().or(config.apiKey.clone())
    };

    let mut opts = SimpleStreamOptions::default();
    opts.api_key = api_key.clone();
    opts.apiKey = api_key;
    opts.reasoning = config.reasoning;
    opts.max_tokens = config.max_tokens;
    opts.maxTokens = config.maxTokens;
    opts.temperature = config.temperature;

    let mut stream = stream_fn((*config).model.clone(), llm_context, opts).await;

    let mut partial: Option<AssistantMessage> = None;
    let mut added_partial = false;

    while let Some(event) = stream.next_event().await {
        let event_clone = event.clone();
        match event {
            AssistantMessageEvent::Start { partial: p } => {
                partial = Some(p.clone());
                context.messages.push(AgentMessage::Assistant(p.clone()));
                added_partial = true;
                emit(AgentEvent::MessageStart { message: AgentMessage::Assistant(p) }).await;
            }
            AssistantMessageEvent::TextStart { contentIndex: _, partial: p }
            | AssistantMessageEvent::TextDelta { contentIndex: _, delta: _, partial: p }
            | AssistantMessageEvent::TextEnd { contentIndex: _, content: _, partial: p }
            | AssistantMessageEvent::ThinkingStart { contentIndex: _, partial: p }
            | AssistantMessageEvent::ThinkingDelta { contentIndex: _, delta: _, partial: p }
            | AssistantMessageEvent::ThinkingEnd { contentIndex: _, content: _, partial: p }
            | AssistantMessageEvent::ToolcallStart { contentIndex: _, partial: p }
            | AssistantMessageEvent::ToolcallDelta { contentIndex: _, delta: _, partial: p }
            | AssistantMessageEvent::ToolcallEnd { contentIndex: _, toolCall: _, partial: p } => {
                if let Some(_) = &partial {
                    partial = Some(p.clone());
                    if let Some(last) = context.messages.last_mut() {
                        *last = AgentMessage::Assistant(p.clone());
                    }
                    emit(AgentEvent::MessageUpdate { message: AgentMessage::Assistant(p.clone()), assistantMessageEvent: event_clone.clone(), assistant_message_event: event_clone }).await;
                }
            }
            AssistantMessageEvent::Done { reason: _, message } => {
                let final_msg = message.clone();
                if added_partial {
                    if let Some(last) = context.messages.last_mut() { *last = AgentMessage::Assistant(final_msg.clone()); }
                } else {
                    context.messages.push(AgentMessage::Assistant(final_msg.clone()));
                }
                if !added_partial {
                    emit(AgentEvent::MessageStart { message: AgentMessage::Assistant(final_msg.clone()) }).await;
                }
                emit(AgentEvent::MessageEnd { message: AgentMessage::Assistant(final_msg.clone()) }).await;
                return Ok(final_msg);
            }
            AssistantMessageEvent::Error { message } => {
                let final_msg = message.clone();
                if added_partial {
                    if let Some(last) = context.messages.last_mut() { *last = AgentMessage::Assistant(final_msg.clone()); }
                } else {
                    context.messages.push(AgentMessage::Assistant(final_msg.clone()));
                }
                if !added_partial {
                    emit(AgentEvent::MessageStart { message: AgentMessage::Assistant(final_msg.clone()) }).await;
                }
                emit(AgentEvent::MessageEnd { message: AgentMessage::Assistant(final_msg.clone()) }).await;
                return Ok(final_msg);
            }
        }
    }

    let final_msg = stream.result().await;
    if added_partial {
        if let Some(last) = context.messages.last_mut() { *last = AgentMessage::Assistant(final_msg.clone()); }
    } else {
        context.messages.push(AgentMessage::Assistant(final_msg.clone()));
        emit(AgentEvent::MessageStart { message: AgentMessage::Assistant(final_msg.clone()) }).await;
    }
    emit(AgentEvent::MessageEnd { message: AgentMessage::Assistant(final_msg.clone()) }).await;
    Ok(final_msg)
}

// ---------------------------------------------------------------------------
// Tool execution — pi executeToolCalls / Sequential / Parallel
// ---------------------------------------------------------------------------

struct ExecutedToolCallBatch {
    messages: Vec<ToolResultMessage>,
    terminate: bool,
}

async fn fail_tool_calls_from_truncated_message(
    tool_calls: &[AgentToolCall],
    emit: AgentEventSink,
) -> ExecutedToolCallBatch {
    let mut messages = Vec::new();
    for tc in tool_calls {
        emit(AgentEvent::ToolExecutionStart { toolCallId: tc.id.clone(), tool_call_id: tc.id.clone(), toolName: tc.name.clone(), tool_name: tc.name.clone(), args: tc.arguments.clone() }).await;
        let result = create_error_tool_result(format!("Tool call \"{}\" was not executed: the response hit the output token limit, so its arguments may be truncated. Re-issue the tool call with complete arguments.", tc.name));
        let finalized = FinalizedOutcome { tool_call: tc.clone(), result, is_error: true };
        emit_tool_execution_end(&finalized, Arc::clone(&emit)).await;
        let msg = create_tool_result_message(&finalized);
        emit_tool_result_message(&msg, Arc::clone(&emit)).await;
        messages.push(msg);
    }
    ExecutedToolCallBatch { messages, terminate: false }
}

async fn execute_tool_calls(
    ctx: &AgentContext,
    assistant_message: &AssistantMessage,
    config: &AgentLoopConfig,
    signal: Option<AbortSignal>,
    emit: AgentEventSink,
) -> ExecutedToolCallBatch {
    let tool_calls: Vec<AgentToolCall> = assistant_message.content.iter().filter_map(|c| match c {
        AssistantContent::ToolCall(tc) => Some(tc.clone()),
        _ => None,
    }).collect();
    let has_sequential = tool_calls.iter().any(|tc| ctx.tools.iter().find(|t| t.name == tc.name).and_then(|t| t.execution_mode.or(t.executionMode)) == Some(crate::types::ToolExecutionMode::Sequential));
    let mode = config.tool_execution.or(config.toolExecution).unwrap_or(crate::types::ToolExecutionMode::Parallel);
    if mode == crate::types::ToolExecutionMode::Sequential || has_sequential {
        execute_tool_calls_sequential(ctx, assistant_message, &tool_calls, config, signal, emit).await
    } else {
        execute_tool_calls_parallel(ctx, assistant_message, &tool_calls, config, signal, emit).await
    }
}

#[derive(Clone)]
struct PreparedCall {
    tool_call: AgentToolCall,
    tool: AgentTool,
    args: serde_json::Value,
}
enum Preparation {
    Prepared(PreparedCall),
    Immediate { result: AgentToolResult, is_error: bool },
}
#[derive(Clone)]
struct ExecutedOutcome {
    result: AgentToolResult,
    is_error: bool,
}
#[derive(Clone)]
struct FinalizedOutcome {
    tool_call: AgentToolCall,
    result: AgentToolResult,
    is_error: bool,
}

fn should_terminate_batch(calls: &[FinalizedOutcome]) -> bool {
    !calls.is_empty() && calls.iter().all(|c| c.result.terminate == Some(true))
}

fn prepare_tool_call_arguments(tool: &AgentTool, tc: &AgentToolCall) -> AgentToolCall {
    if let Some(f) = tool.prepare_arguments.as_ref().or(tool.prepareArguments.as_ref()) {
        let prepared = f(tc.arguments.clone());
        if prepared != tc.arguments {
            let mut out = tc.clone();
            out.arguments = prepared;
            return out;
        }
    }
    tc.clone()
}

async fn prepare_tool_call(
    ctx: &AgentContext,
    assistant_message: &AssistantMessage,
    tool_call: &AgentToolCall,
    config: &AgentLoopConfig,
    signal: Option<AbortSignal>,
) -> Preparation {
    let tool = match ctx.tools.iter().find(|t| t.name == tool_call.name) {
        Some(t) => t.clone(),
        None => return Preparation::Immediate { result: create_error_tool_result(format!("Tool {} not found", tool_call.name)), is_error: true },
    };
    let prepared_tc = prepare_tool_call_arguments(&tool, tool_call);
    // Validate — for now just pass through; real validation would use JSON schema
    let validated_args = prepared_tc.arguments.clone();

    if let Some(f) = config.before_tool_call.as_ref().or(config.beforeToolCall.as_ref()) {
        // Build BeforeToolCallContext with dual naming
        let bctx = BeforeToolCallContext {
            assistant_message: assistant_message.clone(),
            assistantMessage: assistant_message.clone(),
            tool_call: tool_call.clone(),
            toolCall: tool_call.clone(),
            args: validated_args.clone(),
            context: ctx.clone(),
        };
        match f(bctx, signal.clone()).await {
            Some(res) if res.block == Some(true) => {
                let mut r = create_error_tool_result(res.reason.unwrap_or_else(|| "Tool execution was blocked".into()));
                if res.terminate == Some(true) { r.terminate = Some(true); }
                return Preparation::Immediate { result: r, is_error: true };
            }
            _ => {}
        }
        if signal.as_ref().map(|s| s.is_aborted()).unwrap_or(false) {
            return Preparation::Immediate { result: create_error_tool_result("Operation aborted".to_string()), is_error: true };
        }
    }
    if signal.as_ref().map(|s| s.is_aborted()).unwrap_or(false) {
        return Preparation::Immediate { result: create_error_tool_result("Operation aborted".to_string()), is_error: true };
    }
    Preparation::Prepared(PreparedCall { tool_call: tool_call.clone(), tool, args: validated_args })
}

async fn execute_prepared_tool_call(
    prepared: &PreparedCall,
    signal: Option<AbortSignal>,
    emit: AgentEventSink,
) -> ExecutedOutcome {
    let mut pending_updates: Vec<BoxFuture<'static, ()>> = Vec::new();
    // onUpdate callback
    let emit_clone = Arc::clone(&emit);
    let tc = prepared.tool_call.clone();
    let on_update: crate::types::AgentToolUpdateCallback = Arc::new(move |partial| {
        let emit = Arc::clone(&emit_clone);
        let tc = tc.clone();
        // We cannot easily collect futures here synchronously; spawn
        tokio::spawn(async move {
            emit(AgentEvent::ToolExecutionUpdate { toolCallId: tc.id.clone(), tool_call_id: tc.id.clone(), toolName: tc.name.clone(), tool_name: tc.name.clone(), args: tc.arguments.clone(), partialResult: partial.clone(), partial_result: partial }).await;
        });
    });

    let res = (prepared.tool.execute)(prepared.tool_call.id.clone(), prepared.args.clone(), signal.clone(), Some(on_update)).await;
    // drain pending (already spawned)
    match res {
        Ok(r) => ExecutedOutcome { result: r, is_error: false },
        Err(e) => ExecutedOutcome { result: create_error_tool_result(e.to_string()), is_error: true },
    }
}

async fn finalize_executed_tool_call(
    ctx: &AgentContext,
    assistant_message: &AssistantMessage,
    prepared: &PreparedCall,
    executed: ExecutedOutcome,
    config: &AgentLoopConfig,
    signal: Option<AbortSignal>,
) -> FinalizedOutcome {
    let mut result = executed.result;
    let mut is_error = executed.is_error;
    if let Some(f) = config.after_tool_call.as_ref().or(config.afterToolCall.as_ref()) {
        let actx = AfterToolCallContext {
            assistant_message: assistant_message.clone(),
            assistantMessage: assistant_message.clone(),
            tool_call: prepared.tool_call.clone(),
            toolCall: prepared.tool_call.clone(),
            args: prepared.args.clone(),
            result: result.clone(),
            is_error,
            isError: is_error,
            context: ctx.clone(),
        };
        match f(actx, signal).await {
            Some(over) => {
                if let Some(c) = over.content { result.content = c; }
                if let Some(d) = over.details { result.details = d; }
                if let Some(u) = over.usage { result.usage = Some(u); }
                if let Some(t) = over.terminate { result.terminate = Some(t); }
                if let Some(e) = over.is_error.or(over.isError) { is_error = e; }
            }
            None => {}
        }
    }
    FinalizedOutcome { tool_call: prepared.tool_call.clone(), result, is_error }
}

async fn execute_tool_calls_sequential(
    ctx: &AgentContext,
    assistant_message: &AssistantMessage,
    tool_calls: &[AgentToolCall],
    config: &AgentLoopConfig,
    signal: Option<AbortSignal>,
    emit: AgentEventSink,
) -> ExecutedToolCallBatch {
    let mut finalized: Vec<FinalizedOutcome> = Vec::new();
    let mut messages = Vec::new();
    for tc in tool_calls {
        emit(AgentEvent::ToolExecutionStart { toolCallId: tc.id.clone(), tool_call_id: tc.id.clone(), toolName: tc.name.clone(), tool_name: tc.name.clone(), args: tc.arguments.clone() }).await;
        let prep = prepare_tool_call(ctx, assistant_message, tc, config, signal.clone()).await;
        let fin = match prep {
            Preparation::Immediate { result, is_error } => FinalizedOutcome { tool_call: tc.clone(), result, is_error },
            Preparation::Prepared(p) => {
                let exec = execute_prepared_tool_call(&p, signal.clone(), Arc::clone(&emit)).await;
                finalize_executed_tool_call(ctx, assistant_message, &p, exec, config, signal.clone()).await
            }
        };
        emit_tool_execution_end(&fin, Arc::clone(&emit)).await;
        let msg = create_tool_result_message(&fin);
        emit_tool_result_message(&msg, Arc::clone(&emit)).await;
        finalized.push(fin);
        messages.push(msg);
        if signal.as_ref().map(|s| s.is_aborted()).unwrap_or(false) { break; }
    }
    let term = should_terminate_batch(&finalized);
    ExecutedToolCallBatch { messages, terminate: term }
}

async fn execute_tool_calls_parallel(
    ctx: &AgentContext,
    assistant_message: &AssistantMessage,
    tool_calls: &[AgentToolCall],
    config: &AgentLoopConfig,
    signal: Option<AbortSignal>,
    emit: AgentEventSink,
) -> ExecutedToolCallBatch {
    // Phase 1: prepare sequentially, emit start, collect prepared or immediate
    #[derive(Clone)]
    enum Entry { Immediate(FinalizedOutcome), Deferred(PreparedCall) }
    let mut entries: Vec<(AgentToolCall, Entry)> = Vec::new();
    for tc in tool_calls {
        emit(AgentEvent::ToolExecutionStart { toolCallId: tc.id.clone(), tool_call_id: tc.id.clone(), toolName: tc.name.clone(), tool_name: tc.name.clone(), args: tc.arguments.clone() }).await;
        let prep = prepare_tool_call(ctx, assistant_message, tc, config, signal.clone()).await;
        match prep {
            Preparation::Immediate { result, is_error } => {
                let fin = FinalizedOutcome { tool_call: tc.clone(), result, is_error };
                emit_tool_execution_end(&fin, Arc::clone(&emit)).await;
                entries.push((tc.clone(), Entry::Immediate(fin)));
            }
            Preparation::Prepared(p) => entries.push((tc.clone(), Entry::Deferred(p))),
        }
        if signal.as_ref().map(|s| s.is_aborted()).unwrap_or(false) { break; }
    }

    // Phase 2: execute deferred concurrently — use join_all (no Send bound)
    let entries_for_futs = entries.clone();
    let mut futs: Vec<BoxFuture<'static, FinalizedOutcome>> = Vec::new();
    for (_, entry) in &entries_for_futs {
        if let Entry::Deferred(p) = entry {
            let p = p.clone();
            let ctx = ctx.clone();
            let msg = assistant_message.clone();
            let cfg = config_clone(config);
            let sig = signal.clone();
            let emit = Arc::clone(&emit);
            futs.push(Box::pin(async move {
                let exec = execute_prepared_tool_call(&p, sig.clone(), Arc::clone(&emit)).await;
                let fin = finalize_executed_tool_call(&ctx, &msg, &p, exec, &cfg, sig).await;
                emit_tool_execution_end(&fin, Arc::clone(&emit)).await;
                fin
            }) as BoxFuture<'static, FinalizedOutcome>);
        }
    }
    let deferred_results: Vec<FinalizedOutcome> = futures::future::join_all(futs).await;

    // Reassemble in source order, emitting toolResult messages in order
    let mut deferred_iter = deferred_results.into_iter();
    let mut finalized_ordered = Vec::new();
    let mut messages = Vec::new();
    for (_, entry) in entries {
        let fin = match entry {
            Entry::Immediate(f) => f,
            Entry::Deferred(_) => deferred_iter.next().expect("deferred result missing"),
        };
        let msg = create_tool_result_message(&fin);
        emit_tool_result_message(&msg, Arc::clone(&emit)).await;
        finalized_ordered.push(fin);
        messages.push(msg);
    }

    let term = should_terminate_batch(&finalized_ordered);
    ExecutedToolCallBatch { messages, terminate: term }
}

fn config_clone(cfg: &AgentLoopConfig) -> AgentLoopConfig {
    AgentLoopConfig {
        model: cfg.model.clone(),
        api_key: cfg.api_key.clone(),
        apiKey: cfg.apiKey.clone(),
        reasoning: cfg.reasoning,
        max_tokens: cfg.max_tokens,
        maxTokens: cfg.maxTokens,
        temperature: cfg.temperature,
        tool_choice: cfg.tool_choice.clone(),
        toolChoice: cfg.toolChoice.clone(),
        tool_execution: cfg.tool_execution,
        toolExecution: cfg.toolExecution,
        convert_to_llm: Arc::clone(&cfg.convert_to_llm),
        convertToLlm: Arc::clone(&cfg.convertToLlm),
        transform_context: cfg.transform_context.clone(),
        transformContext: cfg.transformContext.clone(),
        get_api_key: cfg.get_api_key.clone(),
        getApiKey: cfg.getApiKey.clone(),
        should_stop_after_turn: cfg.should_stop_after_turn.clone(),
        shouldStopAfterTurn: cfg.shouldStopAfterTurn.clone(),
        prepare_next_turn: cfg.prepare_next_turn.clone(),
        prepareNextTurn: cfg.prepareNextTurn.clone(),
        get_steering_messages: cfg.get_steering_messages.clone(),
        getSteeringMessages: cfg.getSteeringMessages.clone(),
        get_follow_up_messages: cfg.get_follow_up_messages.clone(),
        getFollowUpMessages: cfg.getFollowUpMessages.clone(),
        before_tool_call: cfg.before_tool_call.clone(),
        beforeToolCall: cfg.beforeToolCall.clone(),
        after_tool_call: cfg.after_tool_call.clone(),
        afterToolCall: cfg.afterToolCall.clone(),
    }
}

fn create_error_tool_result(msg: String) -> AgentToolResult {
    AgentToolResult {
        content: vec![ToolResultContent::Text { text: msg }],
        details: serde_json::Value::Object(Default::default()),
        usage: None,
        added_tool_names: None,
        addedToolNames: None,
        terminate: None,
        is_error: None,
        isError: None,
    }
}

async fn emit_tool_execution_end(fin: &FinalizedOutcome, emit: AgentEventSink) {
    emit(AgentEvent::ToolExecutionEnd { toolCallId: fin.tool_call.id.clone(), tool_call_id: fin.tool_call.id.clone(), toolName: fin.tool_call.name.clone(), tool_name: fin.tool_call.name.clone(), result: fin.result.clone(), isError: fin.is_error, is_error: fin.is_error }).await;
}

fn create_tool_result_message(fin: &FinalizedOutcome) -> ToolResultMessage {
    ToolResultMessage {
        role: "toolResult".into(),
        tool_call_id: fin.tool_call.id.clone(),
        toolCallId: fin.tool_call.id.clone(),
        tool_name: fin.tool_call.name.clone(),
        toolName: fin.tool_call.name.clone(),
        content: fin.result.content.clone(),
        details: Some(fin.result.details.clone()),
        usage: fin.result.usage.clone(),
        added_tool_names: fin.result.added_tool_names.clone(),
        addedToolNames: fin.result.addedToolNames.clone(),
        is_error: fin.is_error,
        isError: fin.is_error,
        timestamp: now_ms(),
    }
}

async fn emit_tool_result_message(msg: &ToolResultMessage, emit: AgentEventSink) {
    emit(AgentEvent::MessageStart { message: AgentMessage::ToolResult(msg.clone()) }).await;
    emit(AgentEvent::MessageEnd { message: AgentMessage::ToolResult(msg.clone()) }).await;
}

fn now_ms() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64 }

// ---------------------------------------------------------------------------
// Legacy pi_loop wrapper — keeps rig-based run_pi_loop working via new loop
// ---------------------------------------------------------------------------

use rig::tool::ToolSet;
use rig::completion::message::{ToolCall, ToolResult, ToolResultContent as RigToolResultContent, Text as RigText, UserContent as RigUserContent};
use rig::OneOrMany as RigOneOrMany;
use crate::permissions::{PermissionPolicy, ToolPermission};
use crate::confirm::confirm_blocking;

pub struct PiLoopOutput {
    pub text: String,
    pub usage: crate::types::Usage,
    pub history: Vec<crate::types::Message>,
}

/// Legacy `run_pi_loop` — builds AgentContext/AgentLoopConfig from rig ToolSet and delegates to `run_agent_loop`.
pub async fn run_pi_loop<M>(
    model: M,
    preamble: &str,
    history: Vec<rig::completion::Message>,
    prompt: &str,
    toolset: Arc<ToolSet>,
    max_turns: usize,
    concurrency: usize,
    policy: Arc<PermissionPolicy>,
) -> Result<PiLoopOutput>
where
    M: rig::completion::CompletionModel + Send + Sync + 'static,
    M::Response: Send + Sync,
{
    // Transcode rig history -> pi Message
    let mut pi_history: Vec<AgentMessage> = Vec::new();
    for m in history {
        match m {
            rig::completion::Message::User { content } => {
                let text = content.into_iter().map(|c| match c {
                    RigUserContent::Text(t) => t.text,
                    RigUserContent::ToolResult(tr) => tr.content.into_iter().map(|cc| match cc { RigToolResultContent::Text(t) => t.text, _ => String::new() }).collect::<Vec<_>>().join("\n"),
                    _ => String::new(),
                }).collect::<Vec<_>>().join("\n");
                pi_history.push(AgentMessage::User(crate::types::UserMessage { role: "user".into(), content: crate::types::UserMessageContent::Text(text), timestamp: now_ms() }));
            }
            rig::completion::Message::Assistant { content, .. } => {
                let mut pi_c = Vec::new();
                for c in content.into_iter() {
                    match c {
                        rig::completion::message::AssistantContent::Text(t) => pi_c.push(AssistantContent::Text { text: t.text, textSignature: None }),
                        rig::completion::message::AssistantContent::ToolCall(tc) => pi_c.push(AssistantContent::ToolCall(AgentToolCall { content_type: "toolCall".into(), id: tc.id.clone(), name: tc.function.name.clone(), arguments: tc.function.arguments.clone(), thought_signature: None, thoughtSignature: None, namespace: None })),
                        _ => {}
                    }
                }
                pi_history.push(AgentMessage::Assistant(AssistantMessage {
                    role: "assistant".into(), content: pi_c, api: "openai-completions".into(), provider: "openai".into(), model: "unknown".into(),
                    response_model: None, response_id: None, usage: Usage::default(), stop_reason: StopReason::Stop, stopReason: StopReason::Stop, error_message: None, raw_stop_reason: None, timestamp: now_ms(),
                }));
            }
            _ => {}
        }
    }

    let prompt_msg = AgentMessage::User(crate::types::UserMessage { role: "user".into(), content: crate::types::UserMessageContent::Text(prompt.to_string()), timestamp: now_ms() });

    // Build AgentTools from ToolSet — each tool delegates to ToolSet::call with permission checks
    let mut agent_tools: Vec<AgentTool> = Vec::new();
    for def in toolset.get_tool_definitions().unwrap_or_default() {
        let name = def.name.clone();
        let desc = def.description.clone();
        let params = def.parameters.clone();
        let ts = Arc::clone(&toolset);
        let pol = Arc::clone(&policy);
        let n = name.clone();
        let tool = AgentTool {
            name: name.clone(),
            label: name.clone(),
            description: desc,
            parameters: params,
            execution_mode: None,
            executionMode: None,
            prepare_arguments: None,
            prepareArguments: None,
            execute: Arc::new(move |id: String, args: serde_json::Value, _signal: Option<AbortSignal>, _on_update: Option<crate::types::AgentToolUpdateCallback>| {
                let ts = Arc::clone(&ts);
                let pol = Arc::clone(&pol);
                let n = n.clone();
                Box::pin(async move {
                    // permission check (mirrors old execute_one)
                    match pol.check_tool(&n) {
                        ToolPermission::Denied(reason) => return Ok(create_error_tool_result(format!("Blocked by policy: {reason}"))),
                        ToolPermission::Ask(reason) => {
                            let prompt = format!("tool `{n}` — {reason} — allow? {}", args);
                            let allow = tokio::task::spawn_blocking(move || confirm_blocking(&prompt)).await.unwrap_or(false);
                            if !allow { return Ok(create_error_tool_result(format!("Denied by user: {n}"))); }
                        }
                        ToolPermission::Allowed => {}
                    }
                    if n == "bash" {
                        if let Some(cmd) = args.get("command").and_then(|v| v.as_str()) {
                            match pol.check_command(cmd) {
                                ToolPermission::Denied(reason) => return Ok(create_error_tool_result(format!("Blocked command: {reason}"))),
                                ToolPermission::Ask(reason) => {
                                    let prompt = format!("bash `{cmd}` — {reason} — allow?");
                                    let allow = tokio::task::spawn_blocking(move || confirm_blocking(&prompt)).await.unwrap_or(false);
                                    if !allow { return Ok(create_error_tool_result(format!("Denied command: {cmd}"))); }
                                }
                                ToolPermission::Allowed => {}
                            }
                        }
                    }
                    let args_str = args.to_string();
                    if ts.contains(&n) {
                        match ts.call(&n, args_str).await {
                            Ok(out) => Ok(AgentToolResult { content: vec![ToolResultContent::Text { text: out }], details: serde_json::Value::String(id), usage: None, added_tool_names: None, addedToolNames: None, terminate: None, is_error: None, isError: None }),
                            Err(e) => Ok(create_error_tool_result(format!("tool error: {e}"))),
                        }
                    } else {
                        Ok(create_error_tool_result(format!("unknown tool `{n}`")))
                    }
                }) as BoxFuture<'static, anyhow::Result<AgentToolResult>>
            }),
        };
        agent_tools.push(tool);
    }

    let ctx = AgentContext { system_prompt: preamble.to_string(), systemPrompt: preamble.to_string(), messages: pi_history, tools: agent_tools };
    let mut cfg = AgentLoopConfig::default();
    cfg.model = crate::types::Model { id: "unknown".into(), name: "unknown".into(), api: "openai-completions".into(), provider: "openai".into(), base_url: String::new(), reasoning: false, context_window: 0, max_tokens: 0 };
    cfg.tool_execution = Some(if concurrency <= 1 { crate::types::ToolExecutionMode::Sequential } else { crate::types::ToolExecutionMode::Parallel });
    cfg.toolExecution = cfg.tool_execution;
    // shouldStopAfterTurn — stop after max_turns
    let max = max_turns.max(1);
    let counter = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let c2 = Arc::clone(&counter);
    cfg.should_stop_after_turn = Some(Arc::new(move |_ctx: crate::types::ShouldStopAfterTurnContext, _sig: Option<AbortSignal>| {
        let c2 = Arc::clone(&c2);
        Box::pin(async move { c2.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1 >= max }) as BoxFuture<'static, bool>
    }));
    cfg.shouldStopAfterTurn = cfg.should_stop_after_turn.clone();

    let stream_fn = tca_ai::stream::rig_stream_fn(model);
    let mut new_messages = Vec::new();
    new_messages.push(prompt_msg.clone());
    // We call run_agent_loop directly to get full event flow, but we need to capture final history.
    // For legacy output we just collect messages via a no-op sink and then build history.
    let sink: AgentEventSink = Arc::new(|_| Box::pin(async {}));
    let mut loop_ctx = ctx.clone();
    let mut loop_new = vec![prompt_msg];
    run_loop(&mut loop_ctx, &mut loop_new, cfg, None, sink, stream_fn).await?;

    // Build pi history + usage from loop result
    let mut full_history: Vec<crate::types::Message> = Vec::new();
    for m in &loop_ctx.messages {
        match m {
            AgentMessage::User(u) => full_history.push(crate::types::Message::User(u.clone())),
            AgentMessage::Assistant(a) => full_history.push(crate::types::Message::Assistant(a.clone())),
            AgentMessage::ToolResult(t) => full_history.push(crate::types::Message::ToolResult(t.clone())),
            _ => {}
        }
    }
    let last_text = loop_new.iter().rev().find_map(|m| match m {
        AgentMessage::Assistant(a) => Some(a.content.iter().filter_map(|c| match c { AssistantContent::Text { text, .. } => Some(text.clone()), _ => None }).collect::<Vec<_>>().join("\n")),
        _ => None,
    }).unwrap_or_default();

    Ok(PiLoopOutput { text: last_text, usage: Usage::default(), history: full_history })
}
