use std::env;
use std::sync::Arc;

use anyhow::{Context, Result};
use dotenvy::dotenv;
mod cli;
use rig::{
    client::{CompletionClient, ProviderClient},
    completion::Message,
    providers::openai,
};
use tiny_code_agent::{
    agent::{
        builder::{build_state_with_config, build_toolset, system_prompt},
        permissions::PermissionPolicy,
    },
    config::AgentConfig,
    skills::SkillRegistry,
};

#[tokio::main]
async fn main() -> Result<()> {
    dotenv().ok();

    let workdir = env::current_dir().context("failed to determine current directory")?;
    let cfg = AgentConfig::load_layered(&workdir).unwrap_or_default();
    let state = build_state_with_config(workdir.clone(), &cfg);

    if let Some(base_url) = cfg.providers.openai.base_url.clone() {
        unsafe { env::set_var("OPENAI_BASE_URL", base_url) };
    }
    let client = openai::CompletionsClient::from_env()?;
    let model_name = if cfg.model != "gpt-4o-mini" {
        cfg.model.clone()
    } else {
        env::var("MODEL_NAME").unwrap_or_else(|_| openai::GPT_4O_MINI.to_string())
    };
    let completion_model = client.completion_model(model_name.clone());

    // pi parity: only project .agents/skills + global ~/.agents/skills (user request) — 1:1 with packages/coding-agent/src/core/skills.ts loadSkills({includeDefaults:true})
    let registry = SkillRegistry::load_pi(&workdir);
    let skills = Arc::new(registry);
    let policy = Arc::new(PermissionPolicy::from_config(&cfg.permissions));
    let preamble = system_prompt(&state.workdir, &state.shell_name, &skills);
    let toolset = Arc::new(build_toolset(Arc::clone(&state), Arc::clone(&skills), Some(Arc::clone(&policy))));

    let cli_args: Vec<String> = env::args().skip(1).collect();
    // --tui flag launches alt-screen layout (pi packages/tui) — rig only for API, loop is pi_loop
    if cli_args.first().is_some_and(|a| a == "--tui" || a == "tui") {
        let tui_args = cli_args.into_iter().skip(1).collect::<Vec<_>>().join(" ");
        return crate::cli::tui::run_tui_pi(
            completion_model,
            preamble,
            toolset,
            (*skills).clone(),
            cfg,
            tui_args,
        )
        .await;
    }
    if !cli_args.is_empty() {
        let prompt = cli_args.join(" ");
        if prompt.trim_start().starts_with('/') {
            if let Some(out) = crate::cli::slash::dispatch_slash_cli(&prompt, &skills) {
                println!("{}", out);
                return Ok(());
            }
        }
        let history = Vec::<Message>::new();
        let out = tiny_code_agent::agent::pi_loop::run_pi_loop(
            completion_model,
            &preamble,
            history,
            &prompt,
            toolset,
            cfg.max_turns,
            cfg.effective_concurrency(),
            policy,
        )
        .await?;
        println!("{}", out.text.trim());
        return Ok(());
    }

    cli::repl::run_repl_pi(
        completion_model,
        preamble,
        toolset,
        (*skills).clone(),
        cfg,
    )
    .await
}
