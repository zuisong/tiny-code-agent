//! Minimal `AgentHarness` — tiny analog of pi's `AgentHarness`.
//!
//! Pi's harness owns lanes, sessions, hooks, telemetry, compaction and queueing.
//! Our harness is deliberately smaller: it owns a single lane ("main"), a
//! `SessionManager` for jsonl persistence, a `CompactionPolicy`, and a
//! `PermissionPolicy`. It exposes a `run` helper used by the REPL and the
//! single-shot CLI mode.

use std::sync::Arc;

use anyhow::Result;
use rig::completion::Message;
use rig::providers::openai;

use rig::client::ProviderClient;

use crate::{
    config::AgentConfig,
    context::compaction::{CompactionPolicy, build_compacted_history, compact_local, should_compact},
    mcp::McpConfig,
    session::SessionManager,
    skills::SkillRegistry,
    agent::{
        builder::{build_agent, build_state_with_config},
        permissions::PermissionPolicy,
    },
};

pub struct AgentHarness {
    pub config: AgentConfig,
    pub session: SessionManager,
    pub policy: Arc<PermissionPolicy>,
    pub compaction: CompactionPolicy,
    pub skills: Arc<SkillRegistry>,
    pub mcp_config: McpConfig,
}

impl AgentHarness {
    pub fn new(
        config: AgentConfig,
        session: SessionManager,
        skills: Arc<SkillRegistry>,
        mcp_config: McpConfig,
    ) -> Self {
        let policy = Arc::new(PermissionPolicy::from_config(&config.permissions));
        let compaction = CompactionPolicy {
            enabled: config.compaction.enabled,
            threshold_tokens: config.compaction.threshold_tokens,
            retain_tail: config.compaction.retain_tail,
        };
        Self {
            config,
            session,
            policy,
            compaction,
            skills,
            mcp_config,
        }
    }

    /// Ensure history respects compaction policy before a turn (mirrors pi's auto-compaction)
    pub fn maybe_compact(&mut self, history: &mut Vec<Message>) -> Option<usize> {
        if !should_compact(&self.compaction, history) {
            return None;
        }
        let result = compact_local(history, &self.compaction)?;
        let tokens_before = result.tokens_before;
        *history = build_compacted_history(&result);
        let _ = self.session.append_compaction(&result.summary, tokens_before);
        Some(tokens_before)
    }

    /// Build a rig `Agent` from the harness config (reuses builder)
    pub async fn build_agent(
        &self,
        workdir: std::path::PathBuf,
    ) -> Result<crate::agent::builder::BuiltAgent<impl rig::completion::CompletionModel>> {
        let state = build_state_with_config(workdir.clone(), &self.config);
        let client = openai::CompletionsClient::from_env()?;
        build_agent(
            client,
            self.config.model.clone(),
            state,
            Arc::clone(&self.skills),
            self.mcp_config.clone(),
        )
        .await
    }
}
