#![allow(non_snake_case)]
// Ported 1:1 from packages/agent/src/stream-fn.ts + pi-ai utils/event-stream.ts
// Hosts install a default StreamFn so Agent and low-level loops can omit streamFn.

use std::sync::{Arc, OnceLock};

use futures::future::BoxFuture;
use rig::completion::{CompletionModel, CompletionRequest};
use rig::OneOrMany;

use crate::types::{
    AgentToolCall, AssistantContent, AssistantMessage, AssistantMessageEvent, LlmContext, Message,
    SimpleStreamOptions, StopReason, ToolResultContent, Usage, UsageCost, UserContentBlock,
    UserMessageContent, Model,
};

// ---------------------------------------------------------------------------
// Concrete EventStream — pi-ai EventStream<AssistantMessageEvent, AssistantMessage>
// ---------------------------------------------------------------------------

pub struct AssistantMessageEventStream {
    rx: tokio::sync::mpsc::UnboundedReceiver<AssistantMessageEvent>,
    final_rx: Option<tokio::sync::oneshot::Receiver<AssistantMessage>>,
}

pub struct EventStreamWriter {
    tx: tokio::sync::mpsc::UnboundedSender<AssistantMessageEvent>,
    final_tx: Option<tokio::sync::oneshot::Sender<AssistantMessage>>,
}

impl AssistantMessageEventStream {
    fn new_pair() -> (Self, EventStreamWriter) {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let (ftx, frx) = tokio::sync::oneshot::channel();
        (
            Self { rx, final_rx: Some(frx) },
            EventStreamWriter { tx, final_tx: Some(ftx) },
        )
    }

    pub fn from_message(msg: AssistantMessage) -> Self {
        let (mut stream, writer) = Self::new_pair();
        let is_error = matches!(msg.stop_reason, StopReason::Error | StopReason::Aborted);
        if is_error {
            writer.push(AssistantMessageEvent::Error { message: msg.clone() });
        } else {
            writer.push(AssistantMessageEvent::Start { partial: msg.clone() });
            writer.push(AssistantMessageEvent::Done {
                reason: format!("{:?}", msg.stop_reason).to_lowercase(),
                message: msg.clone(),
            });
        }
        writer.end(msg);
        stream
    }

    pub async fn next_event(&mut self) -> Option<AssistantMessageEvent> {
        self.rx.recv().await
    }

    pub async fn result(&mut self) -> AssistantMessage {
        if let Some(rx) = self.final_rx.take() {
            rx.await.unwrap_or_else(|_| error_message("stream cancelled"))
        } else {
            error_message("result already consumed")
        }
    }
}

impl EventStreamWriter {
    pub fn push(&self, ev: AssistantMessageEvent) {
        let _ = self.tx.send(ev);
    }
    pub fn end(mut self, msg: AssistantMessage) {
        if let Some(tx) = self.final_tx.take() {
            let _ = tx.send(msg);
        }
    }
}

fn error_message(text: &str) -> AssistantMessage {
    AssistantMessage {
        role: "assistant".into(),
        content: vec![],
        api: "unknown".into(),
        provider: "unknown".into(),
        model: "unknown".into(),
        response_model: None,
        response_id: None,
        usage: Usage::default(),
        stop_reason: StopReason::Error,
        stopReason: StopReason::Error,
        error_message: Some(text.into()),
        raw_stop_reason: None,
        timestamp: now_ms(),
    }
}

// ---------------------------------------------------------------------------
// StreamFn registry — mirrors stream-fn.ts
// ---------------------------------------------------------------------------

pub type StreamFn = Arc<dyn Fn(Model, LlmContext, SimpleStreamOptions) -> BoxFuture<'static, AssistantMessageEventStream> + Send + Sync>;

static DEFAULT_STREAM_FN: OnceLock<StreamFn> = OnceLock::new();

pub fn set_default_stream_fn(f: Option<StreamFn>) {
    if let Some(func) = f {
        let _ = DEFAULT_STREAM_FN.set(func);
    }
}

pub fn get_default_stream_fn() -> StreamFn {
    DEFAULT_STREAM_FN
        .get()
        .cloned()
        .expect("No default stream function configured. Pass streamFn explicitly or call set_default_stream_fn().")
}

pub fn has_default_stream_fn() -> bool {
    DEFAULT_STREAM_FN.get().is_some()
}

// ---------------------------------------------------------------------------
// rig adapter — turns a rig CompletionModel into a StreamFn (non-streaming)
// ---------------------------------------------------------------------------

pub fn rig_stream_fn<M>(model: M) -> StreamFn
where
    M: CompletionModel + Send + Sync + 'static,
    M::Response: Send + Sync,
{
    let model = Arc::new(model);
    Arc::new(move |pi_model: Model, ctx: LlmContext, opts: SimpleStreamOptions| {
        let model = Arc::clone(&model);
        Box::pin(async move {
            let preamble = ctx.system_prompt.clone();
            let chat_history = transcode_messages_for_rig(&ctx.messages);
            let tool_defs = ctx
                .tools
                .as_ref()
                .map(|tools| {
                    tools
                        .iter()
                        .map(|t| rig::completion::ToolDefinition {
                            name: t.name.clone(),
                            description: t.description.clone(),
                            parameters: t.parameters.clone(),
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();

            let max_tokens = opts.max_tokens.or(opts.maxTokens).or(Some(2048));
            let temperature = opts.temperature;

            let request = CompletionRequest {
                model: None,
                preamble,
                chat_history: OneOrMany::many(chat_history).unwrap_or_else(|_| {
                    OneOrMany::one(rig::completion::Message::User {
                        content: OneOrMany::one(rig::completion::message::UserContent::Text(
                            rig::completion::message::Text::new(""),
                        )),
                    })
                }),
                documents: vec![],
                tools: tool_defs,
                temperature,
                max_tokens,
                tool_choice: None,
                additional_params: None,
                output_schema: None,
            };

            let resp = match model.completion(request).await {
                Ok(r) => r,
                Err(e) => {
                    let msg = AssistantMessage {
                        role: "assistant".into(),
                        content: vec![],
                        api: pi_model.api.clone(),
                        provider: pi_model.provider.clone(),
                        model: pi_model.id.clone(),
                        response_model: None,
                        response_id: None,
                        usage: Usage::default(),
                        stop_reason: StopReason::Error,
                        stopReason: StopReason::Error,
                        error_message: Some(format!("completion: {e}")),
                        raw_stop_reason: None,
                        timestamp: now_ms(),
                    };
                    return AssistantMessageEventStream::from_message(msg);
                }
            };

            let choice: Vec<rig::completion::message::AssistantContent> = resp.choice.into_iter().collect();
            let mut pi_contents = Vec::new();
            for c in choice {
                match c {
                    rig::completion::message::AssistantContent::Text(t) => {
                        pi_contents.push(AssistantContent::Text { text: t.text.clone(), textSignature: None });
                    }
                    rig::completion::message::AssistantContent::ToolCall(tc) => {
                        pi_contents.push(AssistantContent::ToolCall(AgentToolCall {
                            content_type: "toolCall".into(),
                            id: tc.id.clone(),
                            name: tc.function.name.clone(),
                            arguments: tc.function.arguments.clone(),
                            thought_signature: None,
                            thoughtSignature: None,
                            namespace: None,
                        }));
                    }
                    _ => {}
                }
            }

            let stop_reason = if pi_contents.iter().any(|c| matches!(c, AssistantContent::ToolCall(_))) {
                StopReason::ToolUse
            } else {
                StopReason::Stop
            };

            let msg = AssistantMessage {
                role: "assistant".into(),
                content: pi_contents,
                api: pi_model.api.clone(),
                provider: pi_model.provider.clone(),
                model: pi_model.id.clone(),
                response_model: resp.message_id.clone(),
                response_id: resp.message_id.clone(),
                usage: Usage {
                    input: resp.usage.input_tokens as u64,
                    output: resp.usage.output_tokens as u64,
                    cache_read: 0,
                    cache_write: 0,
                    cache_write_1h: None,
                    reasoning: None,
                    total_tokens: resp.usage.total_tokens as u64,
                    cost: UsageCost::default(),
                },
                stop_reason: stop_reason.clone(),
                stopReason: stop_reason,
                error_message: None,
                raw_stop_reason: None,
                timestamp: now_ms(),
            };

            AssistantMessageEventStream::from_message(msg)
        })
    })
}

fn transcode_messages_for_rig(msgs: &[Message]) -> Vec<rig::completion::Message> {
    let mut out = Vec::new();
    for m in msgs {
        match m {
            Message::User(u) => {
                let text = match &u.content {
                    UserMessageContent::Text(s) => s.clone(),
                    UserMessageContent::Blocks(blocks) => blocks
                        .iter()
                        .map(|b| match b {
                            UserContentBlock::Text { text } => text.clone(),
                            UserContentBlock::Image { .. } => "[image]".into(),
                        })
                        .collect::<Vec<_>>()
                        .join("\n"),
                };
                out.push(rig::completion::Message::User {
                    content: OneOrMany::one(rig::completion::message::UserContent::Text(
                        rig::completion::message::Text::new(text),
                    )),
                });
            }
            Message::Assistant(a) => {
                let mut contents = Vec::new();
                for c in &a.content {
                    match c {
                        AssistantContent::Text { text, .. } => {
                            contents.push(rig::completion::message::AssistantContent::Text(
                                rig::completion::message::Text::new(text.clone()),
                            ));
                        }
                        AssistantContent::ToolCall(tc) => {
                            contents.push(rig::completion::message::AssistantContent::ToolCall(
                                rig::completion::message::ToolCall::new(
                                    tc.id.clone(),
                                    rig::completion::message::ToolFunction {
                                        name: tc.name.clone(),
                                        arguments: tc.arguments.clone(),
                                    },
                                ),
                            ));
                        }
                        _ => {}
                    }
                }
                if !contents.is_empty() {
                    out.push(rig::completion::Message::Assistant {
                        id: None,
                        content: OneOrMany::many(contents).unwrap_or_else(|_| {
                            OneOrMany::one(rig::completion::message::AssistantContent::Text(
                                rig::completion::message::Text::new(""),
                            ))
                        }),
                    });
                }
            }
            Message::ToolResult(tr) => {
                let text = tr
                    .content
                    .iter()
                    .map(|c| match c {
                        ToolResultContent::Text { text } => text.clone(),
                        ToolResultContent::Image { .. } => "[image]".into(),
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                out.push(rig::completion::Message::User {
                    content: OneOrMany::one(rig::completion::message::UserContent::ToolResult(
                        rig::completion::message::ToolResult {
                            id: tr.tool_call_id.clone(),
                            call_id: None,
                            content: OneOrMany::one(rig::completion::message::ToolResultContent::Text(
                                rig::completion::message::Text::new(text),
                            )),
                        },
                    )),
                });
            }
        }
    }
    out
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
