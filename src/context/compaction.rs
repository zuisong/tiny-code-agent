use rig::completion::Message;

use crate::utils::truncate_chars;

/// Policy mirrors pi's `CompactionSettings`.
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
            threshold_tokens: 120_000,
            retain_tail: 10,
        }
    }
}

#[derive(Debug, Clone)]
pub struct CompactionResult {
    pub summary: String,
    pub tokens_before: usize,
    pub retained_tail: Vec<Message>,
}

/// Estimate token count crudely (chars/4) — matches pi's fast estimator fallback.
pub fn estimate_tokens(messages: &[Message]) -> usize {
    let chars: usize = messages
        .iter()
        .map(|m| format!("{m:?}").len())
        .sum();
    chars / 4
}

pub fn should_compact(policy: &CompactionPolicy, messages: &[Message]) -> bool {
    if !policy.enabled {
        return false;
    }
    estimate_tokens(messages) > policy.threshold_tokens
}

/// Create a compaction summary without an LLM call (deterministic fallback).
/// Pi uses an LLM to summarize; we provide a local heuristic and leave LLM
/// summarization to the agent loop via `summarize_with_model` hook.
pub fn compact_local(messages: &[Message], policy: &CompactionPolicy) -> Option<CompactionResult> {
    if messages.len() <= policy.retain_tail {
        return None;
    }
    let split = messages.len() - policy.retain_tail;
    let (head, tail) = messages.split_at(split);
    let tokens_before = estimate_tokens(messages);

    let mut summary = String::from("# Conversation summary (auto-compacted)\n\n");
    for msg in head {
        let line = truncate_chars(&format!("{msg:?}"), 400);
        summary.push_str("- ");
        summary.push_str(&line);
        summary.push('\n');
    }
    summary.push_str("\n---\nRetained recent messages preserved verbatim.\n");

    Some(CompactionResult {
        summary,
        tokens_before,
        retained_tail: tail.to_vec(),
    })
}

/// Build the post-compaction context: summary as a user message + retained tail
pub fn build_compacted_history(result: &CompactionResult) -> Vec<Message> {
    let mut out = Vec::with_capacity(result.retained_tail.len() + 1);
    out.push(Message::user(format!(
        "[compaction summary - {} tokens before]\n{}",
        result.tokens_before, result.summary
    )));
    out.extend(result.retained_tail.clone());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_when_needed() {
        let policy = CompactionPolicy {
            enabled: true,
            threshold_tokens: 10,
            retain_tail: 2,
        };
        let msgs: Vec<Message> = (0..10).map(|i| Message::user(format!("hello {i}"))).collect();
        assert!(should_compact(&policy, &msgs));
        let res = compact_local(&msgs, &policy).unwrap();
        assert_eq!(res.retained_tail.len(), 2);
        assert!(res.summary.contains("auto-compacted"));
        let rebuilt = build_compacted_history(&res);
        assert_eq!(rebuilt.len(), 3); // 1 summary + 2 tail
    }

    #[test]
    fn no_compact_when_disabled() {
        let policy = CompactionPolicy {
            enabled: false,
            threshold_tokens: 1,
            retain_tail: 2,
        };
        let msgs = vec![Message::user("hi")];
        assert!(!should_compact(&policy, &msgs));
    }
}
