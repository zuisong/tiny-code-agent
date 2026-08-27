use anyhow::Result;

/// Run TUI — stub that verifies terminal availability then bails gracefully
pub async fn run_tui_pi<M>(
    _model: M,
    _preamble: String,
    _toolset: std::sync::Arc<rig::tool::ToolSet>,
    _skills: tca_harness::skills::SkillRegistry,
    _cfg: serde_json::Value,
    _initial_prompt: String,
) -> Result<()> {
    // Try to enter raw mode; if fails, fallback to eprintln
    if crossterm::terminal::is_raw_mode_enabled().is_ok() {
        // Would normally start ratatui loop; for now just exit
        eprintln!("TUI stub: raw mode check passed");
        return Ok(());
    }
    anyhow::bail!("TUI unavailable")
}

/// Fallback run_tui without type param for simple caller
pub async fn run_tui() -> Result<()> {
    // Use crossterm to check if we can enter raw mode
    crossterm::terminal::enable_raw_mode().map_err(|e| anyhow::anyhow!("TUI unavailable: {}", e))?;
    crossterm::terminal::disable_raw_mode()?;
    Ok(())
}
