//! Text processing utilities

/// Truncate text to a maximum number of lines
///
/// First truncates to `max_lines`, then ensures the result doesn't exceed `max_bytes`.
pub fn truncate_lines(text: &str, max_lines: usize, max_bytes: usize) -> String {
    let lines: Vec<&str> = text.lines().take(max_lines).collect();
    let truncated = lines.join("\n");

    if truncated.len() > max_bytes {
        truncate_bytes(&truncated, max_bytes)
    } else {
        truncated
    }
}

/// Truncate text to a maximum number of bytes
///
/// Preserves character boundaries (won't split a multi-byte character in the middle).
pub fn truncate_bytes(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_string();
    }

    // Find the last complete character boundary within max_bytes
    let mut end = max_bytes;
    while !text.is_char_boundary(end) {
        end -= 1;
    }

    format!("{}... [truncated]", &text[..end])
}

/// Truncate text to a maximum number of characters (Unicode code points)
pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }

    let result: String = text.chars().take(max_chars).collect();
    format!("{}... [truncated]", result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_truncate_lines() {
        let text = "line1\nline2\nline3\nline4\nline5";
        let result = truncate_lines(text, 3, 1000);
        assert_eq!(result, "line1\nline2\nline3");
    }

    #[test]
    fn test_truncate_lines_with_bytes_limit() {
        let long_line = "a".repeat(1000);
        let text = format!("{}\n{}", long_line, long_line);
        let result = truncate_lines(&text, 10, 100);
        // Should truncate to 100 bytes (first line)
        // "a" * 100 + "... [truncated]" = 100 + 15 = 115 bytes
        assert!(result.len() <= 115);
        assert!(result.contains("... [truncated]"));
    }

    #[test]
    fn test_truncate_bytes() {
        let text = "Hello, World!";
        let result = truncate_bytes(text, 5);
        assert_eq!(result, "Hello... [truncated]");
    }

    #[test]
    fn test_truncate_bytes_unicode() {
        // Test with multi-byte UTF-8 characters
        let text = "你好世界";
        let result = truncate_bytes(text, 5);
        // "你" is 3 bytes in UTF-8, so truncating to 5 bytes will only fit "你"
        // Since we preserve character boundaries, we should truncate to 3 bytes
        assert!(result.starts_with("你"));
        assert!(result.contains("... [truncated]"));
        assert!(result.len() <= 3 + " ... [truncated]".len());
    }

    #[test]
    fn test_truncate_chars() {
        let text = "Hello, World!";
        let result = truncate_chars(text, 5);
        assert_eq!(result, "Hello... [truncated]");
    }

    #[test]
    fn test_truncate_chars_unicode() {
        let text = "你好世界";
        let result = truncate_chars(text, 2);
        assert_eq!(result, "你好... [truncated]");
    }
}
