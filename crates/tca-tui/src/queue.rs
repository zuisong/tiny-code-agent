/// Simplified PromptQueue per plan contingency — replaces xai-prompt-queue when it couples to xai-grok-agent.
/// Grok's original queue is heavy; this retains push/pop semantics for tui.rs queue.pop() flow.

#[derive(Debug, Default)]
pub struct PromptQueue {
    queue: Vec<String>,
}

impl PromptQueue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, prompt: String) {
        self.queue.push(prompt);
    }

    pub fn pop(&mut self) -> Option<String> {
        if self.queue.is_empty() {
            None
        } else {
            Some(self.queue.remove(0))
        }
    }

    pub fn len(&self) -> usize {
        self.queue.len()
    }

    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }
}
