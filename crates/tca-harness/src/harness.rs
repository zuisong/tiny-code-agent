use std::sync::Arc;

use tca_session::SessionManager;
use crate::compaction::CompactionPolicy;
use crate::permissions::PermissionPolicy;
use crate::skills::SkillRegistry;

/// Minimal AgentHarness — single lane, mirrors pi's harness API
pub struct AgentHarness {
    pub session: SessionManager,
    pub policy: Arc<PermissionPolicy>,
    pub compaction: CompactionPolicy,
    pub skills: Arc<SkillRegistry>,
}

impl AgentHarness {
    pub fn new(
        session: SessionManager,
        skills: Arc<SkillRegistry>,
    ) -> Self {
        Self {
            session,
            policy: Arc::new(PermissionPolicy::default()),
            compaction: CompactionPolicy::default(),
            skills,
        }
    }

    pub fn new_with_memory(skills: Arc<SkillRegistry>) -> Self {
        use tca_session::{MemoryStore, SessionManager};
        use std::sync::Arc;
        let store: Arc<dyn tca_session::SessionStore> = Arc::new(MemoryStore::new());
        let session = SessionManager::new("main", store);
        Self::new(session, skills)
    }

    /// Check if history should be compacted; if so, compact and persist entry.
    /// For stub, just estimate tokens and return None.
    pub fn maybe_compact(&mut self, history: &mut Vec<tca_ai::types::Message>) -> Option<usize> {
        if crate::compaction::should_compact(&self.compaction, history) {
            let result = crate::compaction::compact_local(history, &self.compaction)?;
            let tokens_before = result.tokens_before;
            *history = crate::compaction::build_compacted_history(&result);
            let _ = self.session.append_compaction(&result.summary, tokens_before);
            Some(tokens_before)
        } else {
            None
        }
    }

    pub fn build_agent(&self, _preamble: &str) -> tca_agent_core::Agent {
        let opts = tca_agent_core::AgentOptions::default();
        tca_agent_core::Agent::new(opts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn harness_new() {
        let skills = Arc::new(SkillRegistry::default());
        let _h = AgentHarness::new_with_memory(skills);
    }
}
