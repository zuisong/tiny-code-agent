use futures::future::BoxFuture;

use crate::stream::AssistantMessageEventStream;
use crate::types::{LlmContext, Model, SimpleStreamOptions};

/// Provider trait — mirrors `packages/ai/src/provider.ts`
pub trait Provider: Send + Sync {
    fn stream(
        &self,
        model: Model,
        ctx: LlmContext,
        opts: SimpleStreamOptions,
    ) -> BoxFuture<'static, AssistantMessageEventStream>;
}

/// OpenAI provider adapter — uses rig client via `rig_stream_fn`
pub struct OpenAiProvider;

impl Provider for OpenAiProvider {
    fn stream(
        &self,
        model: Model,
        ctx: LlmContext,
        opts: SimpleStreamOptions,
    ) -> BoxFuture<'static, AssistantMessageEventStream> {
        // Directly delegate to stream fallback: if model.base_url empty, fallback is handled in model::resolve_base_url
        // For now, return an error stream indicating not configured — real rig client is wired in `crates/tca` binary
        let _ = (model, ctx, opts);
        Box::pin(async move {
            use crate::types::{AssistantMessage, StopReason, Usage};
            let msg = AssistantMessage {
                role: "assistant".into(),
                content: vec![],
                api: "openai".into(),
                provider: "openai".into(),
                model: "unknown".into(),
                response_model: None,
                response_id: None,
                usage: Usage::default(),
                stop_reason: StopReason::Error,
                stopReason: StopReason::Error,
                error_message: Some("OpenAiProvider not wired: use rig_stream_fn with a rig::completion::CompletionModel".into()),
                raw_stop_reason: None,
                timestamp: 0,
            };
            AssistantMessageEventStream::from_message(msg)
        })
    }
}
