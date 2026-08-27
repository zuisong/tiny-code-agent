use tca_ai::types::Message;

#[derive(Debug, Clone)]
pub struct CompactionPolicy {
    pub enabled: bool,
    pub threshold_tokens: usize,
    pub retain_tail: usize,
}

impl Default for CompactionPolicy {
    fn default() -> Self {
        Self {
            enabled: true,
            threshold_tokens: 100_000,
            retain_tail: 5,
        }
    }
}

pub struct CompactionResult {
    pub summary: String,
    pub tokens_before: usize,
    pub retained: Vec<Message>,
}

/// Estimate tokens roughly as 4 chars per token
fn estimate_tokens(messages: &[Message]) -> usize {
    let chars: usize = messages.iter().map(|m| format!("{:?}", m).len()).sum();
    chars / 4
}

pub fn should_compact(policy: &CompactionPolicy, history: &[Message]) -> bool {
    if !policy.enabled {
        return false;
    }
    estimate_tokens(history) > policy.threshold_tokens
}

pub fn compact_local(history: &[Message], policy: &CompactionPolicy) -> Option<CompactionResult> {
    if history.is_empty() {
        return None;
    }
    let tokens_before = estimate_tokens(history);
    let tail = if history.len() > policy.retain_tail {
        history[history.len() - policy.retain_tail..].to_vec()
    } else {
        history.to_vec()
    };
    let summary = format!("[compaction summary: {} messages, {} tokens]", history.len(), tokens_before);
    Some(CompactionResult {
        summary,
        tokens_before,
        retained: tail,
    })
}

pub fn build_compacted_history(result: &CompactionResult) -> Vec<Message> {
    use tca_ai::types::{UserMessage, UserMessageContent, Message};
    let mut out = Vec::new();
    // Insert synthetic compaction message as user message with summary
    out.push(Message::User(UserMessage {
        role: "user".into(),
        content: UserMessageContent::Text(result.summary.clone()),
        timestamp: 0,
    }));
    out.extend(result.retained.clone());
    out
}
