// Ported from packages/agent/src/harness/utils/truncate.ts

pub const DEFAULT_MAX_LINES: usize = 2000;
pub const DEFAULT_MAX_BYTES: usize = 50 * 1024;
pub const GREP_MAX_LINE_LENGTH: usize = 500;

#[derive(Debug, Clone)]
pub struct TruncationResult {
    pub content: String,
    pub truncated: bool,
    pub truncated_by: Option<String>, // "lines" | "bytes"
    pub total_lines: usize,
    pub total_bytes: usize,
    pub output_lines: usize,
    pub output_bytes: usize,
    pub last_line_partial: bool,
    pub first_line_exceeds_limit: bool,
}

pub fn format_size(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes}B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1}KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1}MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn utf8_len(s: &str) -> usize {
    s.len() // Rust string len is already UTF-8 bytes
}

fn split_lines(s: &str) -> Vec<&str> {
    if s.is_empty() {
        return vec![];
    }
    let mut lines: Vec<&str> = s.split('\n').collect();
    if s.ends_with('\n') {
        lines.pop();
    }
    lines
}

/// Truncate from head (keep first N) — for read
pub fn truncate_head(content: &str, max_lines: usize, max_bytes: usize) -> TruncationResult {
    let total_bytes = utf8_len(content);
    let lines = split_lines(content);
    let total_lines = lines.len();
    if total_lines <= max_lines && total_bytes <= max_bytes {
        return TruncationResult {
            content: content.to_string(),
            truncated: false,
            truncated_by: None,
            total_lines,
            total_bytes,
            output_lines: total_lines,
            output_bytes: total_bytes,
            last_line_partial: false,
            first_line_exceeds_limit: false,
        };
    }
    let first_line_bytes = lines.first().map(|l| utf8_len(l)).unwrap_or(0);
    if first_line_bytes > max_bytes {
        return TruncationResult {
            content: String::new(),
            truncated: true,
            truncated_by: Some("bytes".into()),
            total_lines,
            total_bytes,
            output_lines: 0,
            output_bytes: 0,
            last_line_partial: false,
            first_line_exceeds_limit: true,
        };
    }
    let mut out_lines = Vec::new();
    let mut out_bytes = 0usize;
    let mut truncated_by = "lines".to_string();
    for (i, line) in lines.iter().enumerate() {
        if i >= max_lines {
            truncated_by = "lines".into();
            break;
        }
        let line_bytes = utf8_len(line) + if i > 0 { 1 } else { 0 };
        if out_bytes + line_bytes > max_bytes {
            truncated_by = "bytes".into();
            break;
        }
        out_lines.push(*line);
        out_bytes += line_bytes;
    }
    let output_lines = out_lines.len();
    let content = out_lines.join("\n");
    let output_bytes = utf8_len(&content);
    TruncationResult {
        content,
        truncated: true,
        truncated_by: Some(truncated_by),
        total_lines,
        total_bytes,
        output_lines,
        output_bytes,
        last_line_partial: false,
        first_line_exceeds_limit: false,
    }
}

/// Truncate from tail (keep last N) — for bash
pub fn truncate_tail(content: &str, max_lines: usize, max_bytes: usize) -> TruncationResult {
    let total_bytes = utf8_len(content);
    let lines = split_lines(content);
    let total_lines = lines.len();
    if total_lines <= max_lines && total_bytes <= max_bytes {
        return TruncationResult {
            content: content.to_string(),
            truncated: false,
            truncated_by: None,
            total_lines,
            total_bytes,
            output_lines: total_lines,
            output_bytes: total_bytes,
            last_line_partial: false,
            first_line_exceeds_limit: false,
        };
    }
    // Collect from tail
    let mut out_lines: Vec<&str> = Vec::new();
    let mut out_bytes = 0usize;
    let mut truncated_by = "lines".to_string();
    for line in lines.iter().rev() {
        if out_lines.len() >= max_lines {
            truncated_by = "lines".into();
            break;
        }
        let line_bytes = utf8_len(line) + if !out_lines.is_empty() { 1 } else { 0 };
        if out_bytes + line_bytes > max_bytes {
            truncated_by = "bytes".into();
            break;
        }
        out_lines.push(line);
        out_bytes += line_bytes;
    }
    out_lines.reverse();
    let output_lines = out_lines.len();
    let content = out_lines.join("\n");
    let output_bytes = utf8_len(&content);
    // Check if last line was partial due to byte limit in middle of line — for bash tail, we treat as not partial
    TruncationResult {
        content,
        truncated: true,
        truncated_by: Some(truncated_by),
        total_lines,
        total_bytes,
        output_lines,
        output_bytes,
        last_line_partial: false,
        first_line_exceeds_limit: false,
    }
}
