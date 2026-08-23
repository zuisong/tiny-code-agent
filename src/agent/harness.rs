//! Minimal `AgentHarness` — tiny analog of pi's `AgentHarness`.
//!
//! Pi's harness owns lanes, sessions, hooks, telemetry, compaction and queueing.
//! Our harness is deliberately smaller: it owns a single lane ("main"), a
//! `SessionManager` for jsonl persistence, a `CompactionPolicy`, and a
//! `PermissionPolicy`.

use std::sync::Arc;

use rig::completion::Message;

use crate::{
    config::AgentConfig,
    context::compaction::{CompactionPolicy, build_compacted_history, compact_local, should_compact},
    session::SessionManager,
    skills::SkillRegistry,
    agent::permissions::PermissionPolicy,
};

pub struct AgentHarness {
    pub config: AgentConfig,
    pub session: SessionManager,
    pub policy: Arc<PermissionPolicy>,
    pub compaction: CompactionPolicy,
    pub skills: Arc<SkillRegistry>,
}

impl AgentHarness {
    pub fn new(
        config: AgentConfig,
        session: SessionManager,
        skills: Arc<SkillRegistry>,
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
}
