#![allow(non_snake_case)]
// Ported 1:1 from packages/agent/src/agent.ts
// Stateful wrapper around the low-level pi_loop. Owns transcript, emits lifecycle
// events, executes tools, and exposes steering/follow-up queues.

use std::collections::HashSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use futures::future::BoxFuture;

use crate::agent_loop::{run_agent_loop, run_agent_loop_continue, AgentEventSink};
use crate::types::{
    AbortSignal, AgentContext, AgentEvent, AgentLoopConfig, AgentLoopTurnUpdate, AgentMessage,
    AgentState, AgentTool, AfterToolCallContext, AfterToolCallResult, BeforeToolCallContext,
    BeforeToolCallResult, Model, PrepareNextTurnContext, QueueMode, ShouldStopAfterTurnContext,
    ThinkingLevel,
};
use tca_ai::stream::{get_default_stream_fn, has_default_stream_fn, StreamFn};

// ---------------------------------------------------------------------------
// PendingMessageQueue — pi PendingMessageQueue
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct PendingMessageQueue {
    messages: Vec<AgentMessage>,
    mode: QueueMode,
}
impl PendingMessageQueue {
    fn new(mode: QueueMode) -> Self { Self { messages: Vec::new(), mode } }
    fn enqueue(&mut self, msg: AgentMessage) { self.messages.push(msg); }
    fn has_items(&self) -> bool { !self.messages.is_empty() }
    fn drain(&mut self) -> Vec<AgentMessage> {
        if self.mode == QueueMode::All {
            std::mem::take(&mut self.messages)
        } else {
            if self.messages.is_empty() { return Vec::new(); }
            vec![self.messages.remove(0)]
        }
    }
    fn clear(&mut self) { self.messages.clear(); }
}

// ---------------------------------------------------------------------------
// AgentOptions — pi AgentOptions
// ---------------------------------------------------------------------------

pub struct AgentOptions {
    pub initial_state: Option<AgentState>,
    pub convert_to_llm: Option<Arc<dyn Fn(Vec<AgentMessage>) -> BoxFuture<'static, Vec<crate::types::Message>> + Send + Sync>>,
    pub transform_context: Option<Arc<dyn Fn(Vec<AgentMessage>, Option<AbortSignal>) -> BoxFuture<'static, Vec<AgentMessage>> + Send + Sync>>,
    pub stream_fn: Option<StreamFn>,
    pub get_api_key: Option<Arc<dyn Fn(String) -> BoxFuture<'static, Option<String>> + Send + Sync>>,
    pub before_tool_call: Option<Arc<dyn Fn(BeforeToolCallContext, Option<AbortSignal>) -> BoxFuture<'static, Option<BeforeToolCallResult>> + Send + Sync>>,
    pub after_tool_call: Option<Arc<dyn Fn(AfterToolCallContext, Option<AbortSignal>) -> BoxFuture<'static, Option<AfterToolCallResult>> + Send + Sync>>,
    pub should_stop_after_turn: Option<Arc<dyn Fn(ShouldStopAfterTurnContext, Option<AbortSignal>) -> BoxFuture<'static, bool> + Send + Sync>>,
    pub prepare_next_turn: Option<Arc<dyn Fn(PrepareNextTurnContext, Option<AbortSignal>) -> BoxFuture<'static, Option<AgentLoopTurnUpdate>> + Send + Sync>>,
    pub prepare_next_turn_with_context: Option<Arc<dyn Fn(PrepareNextTurnContext, Option<AbortSignal>) -> BoxFuture<'static, Option<AgentLoopTurnUpdate>> + Send + Sync>>,
    pub steering_mode: Option<QueueMode>,
    pub follow_up_mode: Option<QueueMode>,
    pub session_id: Option<String>,
    pub tool_execution: Option<crate::types::ToolExecutionMode>,
}

impl Default for AgentOptions {
    fn default() -> Self {
        Self {
            initial_state: None,
            convert_to_llm: None,
            transform_context: None,
            stream_fn: None,
            get_api_key: None,
            before_tool_call: None,
            after_tool_call: None,
            should_stop_after_turn: None,
            prepare_next_turn: None,
            prepare_next_turn_with_context: None,
            steering_mode: None,
            follow_up_mode: None,
            session_id: None,
            tool_execution: None,
        }
    }
}

fn default_convert_to_llm(messages: Vec<AgentMessage>) -> BoxFuture<'static, Vec<crate::types::Message>> {
    Box::pin(async move {
        messages.into_iter().filter_map(|m| match m {
            AgentMessage::User(u) => Some(crate::types::Message::User(u)),
            AgentMessage::Assistant(a) => Some(crate::types::Message::Assistant(a)),
            AgentMessage::ToolResult(t) => Some(crate::types::Message::ToolResult(t)),
            _ => None,
        }).collect()
    })
}

// ---------------------------------------------------------------------------
// ActiveRun
// ---------------------------------------------------------------------------

struct ActiveRun {
    promise: Arc<tokio::sync::Notify>,
    done: Arc<std::sync::atomic::AtomicBool>,
    abort: AbortSignal,
}

// ---------------------------------------------------------------------------
// Agent — pi Agent
// ---------------------------------------------------------------------------

pub struct Agent {
    state: AgentState,
    listeners: Vec<Arc<dyn Fn(AgentEvent, Option<AbortSignal>) -> BoxFuture<'static, ()> + Send + Sync>>,
    steering_queue: PendingMessageQueue,
    follow_up_queue: PendingMessageQueue,
    convert_to_llm: Arc<dyn Fn(Vec<AgentMessage>) -> BoxFuture<'static, Vec<crate::types::Message>> + Send + Sync>,
    transform_context: Option<Arc<dyn Fn(Vec<AgentMessage>, Option<AbortSignal>) -> BoxFuture<'static, Vec<AgentMessage>> + Send + Sync>>,
    stream_fn: StreamFn,
    get_api_key: Option<Arc<dyn Fn(String) -> BoxFuture<'static, Option<String>> + Send + Sync>>,
    before_tool_call: Option<Arc<dyn Fn(BeforeToolCallContext, Option<AbortSignal>) -> BoxFuture<'static, Option<BeforeToolCallResult>> + Send + Sync>>,
    after_tool_call: Option<Arc<dyn Fn(AfterToolCallContext, Option<AbortSignal>) -> BoxFuture<'static, Option<AfterToolCallResult>> + Send + Sync>>,
    should_stop_after_turn: Option<Arc<dyn Fn(ShouldStopAfterTurnContext, Option<AbortSignal>) -> BoxFuture<'static, bool> + Send + Sync>>,
    prepare_next_turn: Option<Arc<dyn Fn(PrepareNextTurnContext, Option<AbortSignal>) -> BoxFuture<'static, Option<AgentLoopTurnUpdate>> + Send + Sync>>,
    prepare_next_turn_with_context: Option<Arc<dyn Fn(PrepareNextTurnContext, Option<AbortSignal>) -> BoxFuture<'static, Option<AgentLoopTurnUpdate>> + Send + Sync>>,
    session_id: Option<String>,
    tool_execution: crate::types::ToolExecutionMode,
    active_run: Option<ActiveRun>,
}

impl Agent {
    pub fn new(options: AgentOptions) -> Self {
        let init = options.initial_state.unwrap_or_default();
        let mut state = AgentState {
            system_prompt: init.system_prompt.clone(),
            systemPrompt: init.systemPrompt.clone(),
            model: init.model.clone(),
            thinking_level: init.thinking_level,
            thinkingLevel: init.thinkingLevel,
            tools: init.tools.clone(),
            messages: init.messages.clone(),
            is_streaming: false,
            isStreaming: false,
            streaming_message: None,
            streamingMessage: None,
            pending_tool_calls: HashSet::new(),
            pendingToolCalls: HashSet::new(),
            error_message: None,
            errorMessage: None,
        };
        // ensure dual fields stay in sync
        state.systemPrompt = state.system_prompt.clone();
        state.thinkingLevel = state.thinking_level;
        state.isStreaming = state.is_streaming;
        state.pendingToolCalls = state.pending_tool_calls.clone();

        let convert_to_llm = options.convert_to_llm.unwrap_or_else(|| Arc::new(|msgs| default_convert_to_llm(msgs)));
        let stream_fn = options.stream_fn.unwrap_or_else(|| {
            if has_default_stream_fn() { get_default_stream_fn() } else { panic!("No streamFn provided and no default configured. Call set_default_stream_fn or pass stream_fn.") }
        });

        Self {
            state,
            listeners: Vec::new(),
            steering_queue: PendingMessageQueue::new(options.steering_mode.unwrap_or(QueueMode::OneAtATime)),
            follow_up_queue: PendingMessageQueue::new(options.follow_up_mode.unwrap_or(QueueMode::OneAtATime)),
            convert_to_llm,
            transform_context: options.transform_context,
            stream_fn,
            get_api_key: options.get_api_key,
            before_tool_call: options.before_tool_call,
            after_tool_call: options.after_tool_call,
            should_stop_after_turn: options.should_stop_after_turn,
            prepare_next_turn: options.prepare_next_turn,
            prepare_next_turn_with_context: options.prepare_next_turn_with_context,
            session_id: options.session_id,
            tool_execution: options.tool_execution.unwrap_or(crate::types::ToolExecutionMode::Parallel),
            active_run: None,
        }
    }

    pub fn subscribe<F>(&mut self, listener: F) -> impl FnOnce() + '_
    where
        F: Fn(AgentEvent, Option<AbortSignal>) -> BoxFuture<'static, ()> + Send + Sync + 'static,
    {
        let arc: Arc<dyn Fn(AgentEvent, Option<AbortSignal>) -> BoxFuture<'static, ()> + Send + Sync> = Arc::new(listener);
        self.listeners.push(Arc::clone(&arc));
        move || {
            // Removal is best-effort; listeners are retained by active runs via cloning.
            // Full removal requires tracking IDs — for now, listeners remain until Agent drop.
        }
    }

    pub fn state(&self) -> &AgentState { &self.state }
    pub fn state_mut(&mut self) -> &mut AgentState { &mut self.state }

    pub fn steering_mode(&self) -> QueueMode { self.steering_queue.mode }
    pub fn set_steering_mode(&mut self, mode: QueueMode) { self.steering_queue.mode = mode; }
    pub fn follow_up_mode(&self) -> QueueMode { self.follow_up_queue.mode }
    pub fn set_follow_up_mode(&mut self, mode: QueueMode) { self.follow_up_queue.mode = mode; }

    pub fn steer(&mut self, msg: AgentMessage) { self.steering_queue.enqueue(msg); }
    pub fn follow_up(&mut self, msg: AgentMessage) { self.follow_up_queue.enqueue(msg); }
    pub fn clear_steering_queue(&mut self) { self.steering_queue.clear(); }
    pub fn clear_follow_up_queue(&mut self) { self.follow_up_queue.clear(); }
    pub fn clear_all_queues(&mut self) { self.clear_steering_queue(); self.clear_follow_up_queue(); }
    pub fn has_queued_messages(&self) -> bool { self.steering_queue.has_items() || self.follow_up_queue.has_items() }
    pub fn signal(&self) -> Option<AbortSignal> { self.active_run.as_ref().map(|r| r.abort.clone()) }
    pub fn abort(&self) { if let Some(r) = &self.active_run { r.abort.abort(); } }

    pub async fn wait_for_idle(&self) {
        if let Some(r) = &self.active_run {
            while !r.done.load(std::sync::atomic::Ordering::SeqCst) {
                r.promise.notified().await;
            }
        }
    }

    pub fn reset(&mut self) {
        if self.active_run.is_some() { panic!("Agent is already processing. Wait for completion before resetting."); }
        self.state.messages.clear();
        self.state.is_streaming = false;
        self.state.isStreaming = false;
        self.state.streaming_message = None;
        self.state.streamingMessage = None;
        self.state.pending_tool_calls.clear();
        self.state.pendingToolCalls.clear();
        self.state.error_message = None;
        self.state.errorMessage = None;
        self.clear_all_queues();
    }

    pub async fn prompt(&mut self, input: impl Into<PromptInput>) -> anyhow::Result<()> {
        if self.active_run.is_some() { anyhow::bail!("Agent is already processing a prompt. Use steer() or followUp() to queue messages, or wait for completion."); }
        let msgs = normalize_prompt_input(input.into());
        self.run_prompt_messages(msgs, false).await
    }

    pub async fn continue_turn(&mut self) -> anyhow::Result<()> {
        if self.active_run.is_some() { anyhow::bail!("Agent is already processing. Wait for completion before continuing."); }
        let last = self.state.messages.last().cloned();
        match last {
            None => anyhow::bail!("No messages to continue from"),
            Some(m) if m.role() == "assistant" => {
                let steering = self.steering_queue.drain();
                if !steering.is_empty() {
                    self.run_prompt_messages(steering, true).await?;
                    return Ok(());
                }
                let follow = self.follow_up_queue.drain();
                if !follow.is_empty() {
                    self.run_prompt_messages(follow, false).await?;
                    return Ok(());
                }
                anyhow::bail!("Cannot continue from message role: assistant")
            }
            _ => self.run_continuation().await,
        }
    }

    async fn run_prompt_messages(&mut self, messages: Vec<AgentMessage>, skip_initial_steering: bool) -> anyhow::Result<()> {
        let ctx = self.create_context_snapshot();
        let config = self.create_loop_config(skip_initial_steering);
        let stream_fn = Arc::clone(&self.stream_fn);
        self.run_with_lifecycle(|signal| {
            let messages = messages.clone();
            let ctx = ctx.clone();
            let config = config_clone(&config);
            let stream_fn = Arc::clone(&stream_fn);
            Box::pin(async move {
                // We need to call run_agent_loop inside lifecycle — but we need &mut self for process_events.
                // Instead, we drive the loop here and require caller to provide event sink.
                // To keep pi parity, we create a temporary Agent that shares state via Arc<Mutex> — simplified:
                // For now, run loop directly and let caller handle events via `process_events` closure.
                // This will be wired by `run_with_lifecycle` caller.
                let _ = (messages, ctx, config, stream_fn, signal);
                Ok(())
            })
        }).await?;
        // Actual loop is driven by `run_with_lifecycle` — we delegate to a helper that captures &mut self.
        // To avoid double-borrow, we inline the loop here instead of via closure.
        // Create a fresh lifecycle and run loop with event forwarding to `self.process_events`.
        self.run_loop_with_messages(messages, skip_initial_steering).await
    }

    async fn run_loop_with_messages(&mut self, messages: Vec<AgentMessage>, skip_initial_steering: bool) -> anyhow::Result<()> {
        let ctx = self.create_context_snapshot();
        let config = self.create_loop_config(skip_initial_steering);
        let stream_fn = Arc::clone(&self.stream_fn);
        // We need to run_with_lifecycle but also need &mut self inside the loop for event processing.
        // So we manually manage ActiveRun here.
        let abort = AbortSignal::new();
        let notify = Arc::new(tokio::sync::Notify::new());
        let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.active_run = Some(ActiveRun { promise: Arc::clone(&notify), done: Arc::clone(&done), abort: abort.clone() });
        self.state.is_streaming = true;
        self.state.isStreaming = true;
        self.state.error_message = None;
        self.state.errorMessage = None;

        let result = {
            let ctx = ctx;
            let config = config;
            let listeners = self.listeners.clone();
            let abort_clone = abort.clone();
            #[derive(Clone, Copy)]
            struct SendPtr(usize);
            unsafe impl Send for SendPtr {}
            unsafe impl Sync for SendPtr {}
            let self_ptr = SendPtr(self as *mut Self as usize);
            let emitter: AgentEventSink = Arc::new(move |event: AgentEvent| {
                let ptr = self_ptr;
                let listeners = listeners.clone();
                let abort_clone = abort_clone.clone();
                Box::pin(async move {
                    unsafe { (*(ptr.0 as *mut Agent)).process_events(event, listeners, Some(abort_clone)).await; }
                }) as BoxFuture<'static, ()>
            });
            run_agent_loop(messages, ctx, config, emitter, Some(abort.clone()), stream_fn).await
        };

        self.finish_run();
        match result {
            Ok(_) => Ok(()),
            Err(e) => {
                // handleRunFailure parity: emit synthetic error turn
                let aborted = abort.is_aborted();
                self.handle_run_failure(e, aborted).await;
                Ok(())
            }
        }
    }

    async fn run_continuation(&mut self) -> anyhow::Result<()> {
        let ctx = self.create_context_snapshot();
        let config = self.create_loop_config(false);
        let stream_fn = Arc::clone(&self.stream_fn);
        let abort = AbortSignal::new();
        let notify = Arc::new(tokio::sync::Notify::new());
        let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.active_run = Some(ActiveRun { promise: Arc::clone(&notify), done: Arc::clone(&done), abort: abort.clone() });
        self.state.is_streaming = true;
        self.state.isStreaming = true;
        let result = {
            let listeners = self.listeners.clone();
            let abort_clone = abort.clone();
            #[derive(Clone, Copy)]
            struct SendPtr2(usize);
            unsafe impl Send for SendPtr2 {}
            unsafe impl Sync for SendPtr2 {}
            let self_ptr = SendPtr2(self as *mut Self as usize);
            let emitter: AgentEventSink = Arc::new(move |event: AgentEvent| {
                let ptr = self_ptr;
                let listeners = listeners.clone();
                let abort_clone = abort_clone.clone();
                Box::pin(async move { unsafe { (*(ptr.0 as *mut Agent)).process_events(event, listeners, Some(abort_clone)).await; } }) as BoxFuture<'static, ()>
            });
            run_agent_loop_continue(ctx, config, emitter, Some(abort.clone()), stream_fn).await
        };
        self.finish_run();
        match result {
            Ok(_) => Ok(()),
            Err(e) => { let aborted = abort.is_aborted(); self.handle_run_failure(e, aborted).await; Ok(()) }
        }
    }

    fn create_context_snapshot(&self) -> AgentContext {
        AgentContext { system_prompt: self.state.system_prompt.clone(), systemPrompt: self.state.systemPrompt.clone(), messages: self.state.messages.clone(), tools: self.state.tools.clone() }
    }

    fn create_loop_config(&self, skip_initial_steering: bool) -> AgentLoopConfig {
        let mut skip = skip_initial_steering;
        let convert = Arc::clone(&self.convert_to_llm);
        let transform = self.transform_context.clone();
        let get_api_key = self.get_api_key.clone();
        let before = self.before_tool_call.clone();
        let after = self.after_tool_call.clone();
        let should_stop = self.should_stop_after_turn.clone();
        let prepare = self.prepare_next_turn.clone();
        let prepare_ctx = self.prepare_next_turn_with_context.clone();
        let steering_queue = Arc::new(std::sync::Mutex::new(self.steering_queue.clone()));
        let follow_queue = Arc::new(std::sync::Mutex::new(self.follow_up_queue.clone()));

        let mut cfg = AgentLoopConfig::default();
        cfg.model = self.state.model.clone();
        cfg.reasoning = if self.state.thinking_level == ThinkingLevel::Off { None } else { Some(self.state.thinking_level) };
        cfg.tool_execution = Some(self.tool_execution);
        cfg.toolExecution = Some(self.tool_execution);
        cfg.convert_to_llm = convert;
        cfg.convertToLlm = Arc::clone(&cfg.convert_to_llm);
        if let Some(t) = transform { cfg.transform_context = Some(t.clone()); cfg.transformContext = Some(t); }
        if let Some(g) = get_api_key { cfg.get_api_key = Some(g.clone()); cfg.getApiKey = Some(g); }
        if let Some(b) = before { cfg.before_tool_call = Some(b.clone()); cfg.beforeToolCall = Some(b); }
        if let Some(a) = after { cfg.after_tool_call = Some(a.clone()); cfg.afterToolCall = Some(a); }
        if let Some(s) = should_stop {
            let s_clone = Arc::clone(&s);
            let wrapped = Arc::new(move |ctx: ShouldStopAfterTurnContext, sig: Option<AbortSignal>| {
                let s_clone = Arc::clone(&s_clone);
                Box::pin(async move { s_clone(ctx.clone(), sig).await }) as BoxFuture<'static, bool>
            });
            cfg.should_stop_after_turn = Some(wrapped.clone());
            cfg.shouldStopAfterTurn = Some(wrapped);
        }
        if prepare.is_some() || prepare_ctx.is_some() {
            let p = prepare.clone();
            let pc = prepare_ctx.clone();
            let wrapped = Arc::new(move |ctx: PrepareNextTurnContext, sig: Option<AbortSignal>| {
                let p = p.clone(); let pc = pc.clone();
                Box::pin(async move {
                    if let Some(f) = pc { if let Some(v) = f(ctx.clone(), sig.clone()).await { return Some(v); } }
                    if let Some(f) = p { if let Some(v) = f(ctx.clone(), sig.clone()).await { return Some(v); } }
                    None
                }) as BoxFuture<'static, Option<AgentLoopTurnUpdate>>
            });
            cfg.prepare_next_turn = Some(wrapped.clone());
            cfg.prepareNextTurn = Some(wrapped);
        }
        {
            let sq = Arc::clone(&steering_queue);
            let wrapped = Arc::new(move || {
                let sq = Arc::clone(&sq);
                Box::pin(async move {
                    if skip { skip = false; return Vec::new(); }
                    sq.lock().unwrap().drain()
                }) as BoxFuture<'static, Vec<AgentMessage>>
            });
            cfg.get_steering_messages = Some(wrapped.clone());
            cfg.getSteeringMessages = Some(wrapped);
        }
        {
            let fq = Arc::clone(&follow_queue);
            let wrapped = Arc::new(move || {
                let fq = Arc::clone(&fq);
                Box::pin(async move { fq.lock().unwrap().drain() }) as BoxFuture<'static, Vec<AgentMessage>>
            });
            cfg.get_follow_up_messages = Some(wrapped.clone());
            cfg.getFollowUpMessages = Some(wrapped);
        }
        cfg
    }

    async fn run_with_lifecycle<F>(&mut self, executor: F) -> anyhow::Result<()>
    where
        F: FnOnce(Option<AbortSignal>) -> BoxFuture<'static, anyhow::Result<()>>,
    {
        let abort = AbortSignal::new();
        let notify = Arc::new(tokio::sync::Notify::new());
        let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.active_run = Some(ActiveRun { promise: Arc::clone(&notify), done: Arc::clone(&done), abort: abort.clone() });
        self.state.is_streaming = true;
        self.state.isStreaming = true;
        self.state.error_message = None;
        self.state.errorMessage = None;
        let res = executor(Some(abort.clone())).await;
        self.finish_run();
        match res {
            Ok(()) => Ok(()),
            Err(e) => { let aborted = abort.is_aborted(); self.handle_run_failure(e, aborted).await; Ok(()) }
        }
    }

    async fn handle_run_failure(&mut self, error: anyhow::Error, aborted: bool) {
        let msg = AgentMessage::Assistant(crate::types::AssistantMessage {
            role: "assistant".into(),
            content: vec![],
            api: self.state.model.api.clone(),
            provider: self.state.model.provider.clone(),
            model: self.state.model.id.clone(),
            response_model: None,
            response_id: None,
            usage: crate::types::Usage::default(),
            stop_reason: if aborted { crate::types::StopReason::Aborted } else { crate::types::StopReason::Error },
            stopReason: if aborted { crate::types::StopReason::Aborted } else { crate::types::StopReason::Error },
            error_message: Some(error.to_string()),
            raw_stop_reason: None,
            timestamp: now_ms(),
        });
        let listeners = self.listeners.clone();
        let signal = self.active_run.as_ref().map(|r| r.abort.clone());
        self.process_events(AgentEvent::MessageStart { message: msg.clone() }, listeners.clone(), signal.clone()).await;
        self.process_events(AgentEvent::MessageEnd { message: msg.clone() }, listeners.clone(), signal.clone()).await;
        let tool_results = Vec::new();
        self.process_events(AgentEvent::TurnEnd { message: msg.clone(), toolResults: tool_results.clone(), tool_results }, listeners.clone(), signal.clone()).await;
        self.process_events(AgentEvent::AgentEnd { messages: vec![msg] }, listeners, signal).await;
    }

    fn finish_run(&mut self) {
        self.state.is_streaming = false;
        self.state.isStreaming = false;
        self.state.streaming_message = None;
        self.state.streamingMessage = None;
        self.state.pending_tool_calls.clear();
        self.state.pendingToolCalls.clear();
        if let Some(r) = self.active_run.take() {
            r.done.store(true, std::sync::atomic::Ordering::SeqCst);
            r.promise.notify_waiters();
        }
    }

    async fn process_events(&mut self, event: AgentEvent, listeners: Vec<Arc<dyn Fn(AgentEvent, Option<AbortSignal>) -> BoxFuture<'static, ()> + Send + Sync>>, signal: Option<AbortSignal>) {
        match &event {
            AgentEvent::MessageStart { message } => { self.state.streaming_message = Some(message.clone()); self.state.streamingMessage = Some(message.clone()); }
            AgentEvent::MessageUpdate { message, .. } => { self.state.streaming_message = Some(message.clone()); self.state.streamingMessage = Some(message.clone()); }
            AgentEvent::MessageEnd { message } => { self.state.streaming_message = None; self.state.streamingMessage = None; self.state.messages.push(message.clone()); }
            AgentEvent::ToolExecutionStart { toolCallId, .. } => { self.state.pending_tool_calls.insert(toolCallId.clone()); self.state.pendingToolCalls.insert(toolCallId.clone()); }
            AgentEvent::ToolExecutionEnd { toolCallId, .. } => { self.state.pending_tool_calls.remove(toolCallId); self.state.pendingToolCalls.remove(toolCallId); }
            AgentEvent::TurnEnd { message, .. } => {
                if let AgentMessage::Assistant(a) = message { if let Some(e) = &a.error_message { self.state.error_message = Some(e.clone()); self.state.errorMessage = Some(e.clone()); } }
            }
            AgentEvent::AgentEnd { .. } => { self.state.streaming_message = None; self.state.streamingMessage = None; }
            _ => {}
        }
        for l in listeners {
            l(event.clone(), signal.clone()).await;
        }
    }
}

// Helpers

pub enum PromptInput {
    Text(String),
    Message(AgentMessage),
    Messages(Vec<AgentMessage>),
}
impl From<String> for PromptInput { fn from(s: String) -> Self { Self::Text(s) } }
impl From<&str> for PromptInput { fn from(s: &str) -> Self { Self::Text(s.to_string()) } }
impl From<AgentMessage> for PromptInput { fn from(m: AgentMessage) -> Self { Self::Message(m) } }
impl From<Vec<AgentMessage>> for PromptInput { fn from(v: Vec<AgentMessage>) -> Self { Self::Messages(v) } }

fn normalize_prompt_input(input: PromptInput) -> Vec<AgentMessage> {
    match input {
        PromptInput::Messages(v) => v,
        PromptInput::Message(m) => vec![m],
        PromptInput::Text(s) => vec![AgentMessage::User(crate::types::UserMessage {
            role: "user".into(),
            content: crate::types::UserMessageContent::Text(s),
            timestamp: now_ms(),
        })],
    }
}

fn now_ms() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64 }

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
