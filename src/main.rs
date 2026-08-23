use std::env;
use std::sync::Arc;

use anyhow::{Context, Result};
use dotenvy::dotenv;
mod cli;
use rig::{
    client::ProviderClient,
    completion::Message,
    prelude::*,
    providers::openai,
};
use tiny_code_agent::{
    agent::{
        builder::{build_agent, build_state_with_config},
        hooks::LoggingHook,
    },
    config::AgentConfig,
    mcp::McpConfig,
    skills::SkillRegistry,
};

#[tokio::main]
async fn main() -> Result<()> {
    dotenv().ok();

    let workdir = env::current_dir().context("failed to determine current directory")?;
    let cfg = AgentConfig::load_layered(&workdir).unwrap_or_default();
    let state = build_state_with_config(workdir.clone(), &cfg);

    // pi-like: provider abstraction — openai-compatible, base_url from layered config takes precedence via env
    if let Some(base_url) = cfg.providers.openai.base_url.clone() {
        unsafe { env::set_var("OPENAI_BASE_URL", base_url) };
    }
    let client = openai::CompletionsClient::from_env()?;
    let model = if cfg.model != "gpt-4o-mini" {
        cfg.model.clone()
    } else {
        env::var("MODEL_NAME").unwrap_or_else(|_| openai::GPT_4O_MINI.to_string())
    };

    // pi-like: multi-layer skill discovery (project + global)
    let mut registry = SkillRegistry::new();
    for p in cfg.skills_search_paths(&workdir) {
        if p.exists() {
            if let Ok(loaded) = SkillRegistry::load_dir(&p) {
                for s in loaded.all() {
                    registry.register(s.clone());
                }
            }
        }
    }
    let skills = Arc::new(registry);
    let mcp = McpConfig::load_optional("mcp.toml").context("failed to load MCP config")?;
    let built = build_agent(client, model, state, Arc::clone(&skills), mcp.clone())
        .await
        .context("failed to build agent")?;
    let agent = built.agent;
    let _mcp_servers = built.mcp_servers;

    let cli_args: Vec<String> = env::args().skip(1).collect();
    if !cli_args.is_empty() {
        let history = Vec::<Message>::new();
        let response = agent
            .runner(cli_args.join(" "))
            .history(history)
            .add_hook(LoggingHook)
            .max_turns(cfg.max_turns)
            .run()
            .await?;
        println!("{}", response.output.trim());
        return Ok(());
    }

    cli::repl::run_repl_enhanced(agent, (*skills).clone(), mcp, cfg, LoggingHook).await
}
