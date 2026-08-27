use futures::future::BoxFuture;
use tca_agent_core::types::{AfterToolCallContext, AfterToolCallResult, BeforeToolCallContext, BeforeToolCallResult};

pub trait AgentHook: Send + Sync {
    fn on_tool_call(
        &self,
        ctx: BeforeToolCallContext,
    ) -> BoxFuture<'_, Option<BeforeToolCallResult>>;

    fn on_tool_result(
        &self,
        ctx: AfterToolCallContext,
    ) -> BoxFuture<'_, Option<AfterToolCallResult>>;
}

pub struct LoggingHook;

impl AgentHook for LoggingHook {
    fn on_tool_call(
        &self,
        ctx: BeforeToolCallContext,
    ) -> BoxFuture<'_, Option<BeforeToolCallResult>> {
        Box::pin(async move {
            eprintln!("[hook] tool_call: {}", ctx.tool_call.name);
            None
        })
    }

    fn on_tool_result(
        &self,
        ctx: AfterToolCallContext,
    ) -> BoxFuture<'_, Option<AfterToolCallResult>> {
        Box::pin(async move {
            eprintln!("[hook] tool_result: {}", ctx.tool_call.name);
            None
        })
    }
}
