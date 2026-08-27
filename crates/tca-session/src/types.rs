use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryType {
    Message,
    ToolCall,
    ToolResult,
    Compaction,
    BranchSummary,
    ModelChange,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionEntry {
    pub id: String,
    pub seq: u64,
    pub timestamp: u64,
    #[serde(rename = "type")]
    pub entry_type: EntryType,
    pub parent_id: Option<String>,
    pub lane: String,
    pub data: serde_json::Value,
}

impl SessionEntry {
    pub fn new_message(lane: &str, id: String, seq: u64, role: &str, content: &str) -> Self {
        Self {
            id,
            seq,
            timestamp: now_ms(),
            entry_type: EntryType::Message,
            parent_id: None,
            lane: lane.to_string(),
            data: serde_json::json!({
                "role": role,
                "content": content,
            }),
        }
    }

    pub fn new_tool_call(
        lane: &str,
        id: String,
        seq: u64,
        tool_name: &str,
        args: &serde_json::Value,
        call_id: &str,
    ) -> Self {
        Self {
            id,
            seq,
            timestamp: now_ms(),
            entry_type: EntryType::ToolCall,
            parent_id: None,
            lane: lane.to_string(),
            data: serde_json::json!({
                "tool": tool_name,
                "args": args,
                "tool_call_id": call_id,
            }),
        }
    }

    pub fn new_tool_result(
        lane: &str,
        id: String,
        seq: u64,
        tool_name: &str,
        result: &str,
        is_error: bool,
    ) -> Self {
        Self {
            id,
            seq,
            timestamp: now_ms(),
            entry_type: EntryType::ToolResult,
            parent_id: None,
            lane: lane.to_string(),
            data: serde_json::json!({
                "tool": tool_name,
                "result": result,
                "is_error": is_error,
            }),
        }
    }

    pub fn new_compaction(
        lane: &str,
        id: String,
        seq: u64,
        summary: &str,
        tokens_before: usize,
    ) -> Self {
        Self {
            id,
            seq,
            timestamp: now_ms(),
            entry_type: EntryType::Compaction,
            parent_id: None,
            lane: lane.to_string(),
            data: serde_json::json!({
                "summary": summary,
                "tokens_before": tokens_before,
            }),
        }
    }
}

pub type Entry = SessionEntry;

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
