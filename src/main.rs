use std::env;

use anyhow::{Context, Result};
use dotenvy::dotenv;
mod cli;
use rig::{
    agent::{HookAction, PromptHook, ToolCallHookAction},
    completion::{Message, Prompt},
    prelude::*,
    providers::openai,
};
use tiny_code_agent::{
    DEFAULT_MAX_TURNS,
    agent::builder::{build_agent, build_state},
    truncate_chars,
};

#[derive(Clone)]
struct LoggingHook;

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

#[tokio::main]
async fn main() -> Result<()> {
    dotenv().ok();

    let workdir = env::current_dir().context("failed to determine current directory")?;
    let state = build_state(workdir);
    let client = openai::CompletionsClient::from_env();
    let model = env::var("MODEL_NAME").unwrap_or_else(|_| openai::GPT_4O_MINI.to_string());
    let agent = build_agent(client, model, state);

    let cli_args: Vec<String> = env::args().skip(1).collect();
    if !cli_args.is_empty() {
        let mut history = Vec::<Message>::new();
        let response = agent
            .prompt(cli_args.join(" "))
            .with_history(&mut history)
            .with_hook(LoggingHook)
            .max_turns(DEFAULT_MAX_TURNS)
            .extended_details()
            .await?;
        println!("{}", response.output.trim());
        return Ok(());
    }

    cli::repl::run_repl(agent, LoggingHook).await
}
