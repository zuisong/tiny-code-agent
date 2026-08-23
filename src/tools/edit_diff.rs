// Ported from packages/agent/src/harness/tools/edit-diff.ts
// Handles BOM, line endings, and multi-edit application with diff generation.

use similar::{ChangeTag, TextDiff};

pub fn strip_bom(s: &str) -> (&str, String) {
    if let Some(stripped) = s.strip_prefix('\u{FEFF}') {
        ("\u{FEFF}", stripped.to_string())
    } else {
        ("", s.to_string())
    }
}

pub fn detect_line_ending(s: &str) -> &'static str {
    if s.contains("\r\n") {
        "\r\n"
    } else if s.contains('\r') {
        "\r"
    } else {
        "\n"
    }
}

pub fn normalize_to_lf(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n")
}

pub fn restore_line_endings(s: String, ending: &str) -> String {
    if ending == "\n" {
        s
    } else {
        s.replace('\n', ending)
    }
}

#[derive(Debug, Clone)]
pub struct Edit {
    pub old_text: String,
    pub new_text: String,
}

pub fn apply_edits_to_normalized_content(
    content: &str,
    edits: &[Edit],
    path: &str,
) -> Result<(String, String), String> {
    // pi validates each oldText is unique and non-overlapping, matched against original
    // We keep original content for matching, then apply sequentially on a mutable copy
    // but each edit is matched against the original, not incrementally — so we need to
    // verify uniqueness first, then apply.
    if edits.is_empty() {
        return Err("edits must contain at least one replacement".into());
    }
    // Check for overlapping oldText
    for (i, a) in edits.iter().enumerate() {
        for (j, b) in edits.iter().enumerate() {
            if i != j && a.old_text == b.old_text {
                return Err(format!("edits[{}].oldText duplicates edits[{}].oldText", i, j));
            }
        }
    }

    let mut new_content = content.to_string();
    let base_content = content.to_string();

    for edit in edits {
        let idx = new_content.find(&edit.old_text).ok_or_else(|| {
            format!(
                "edit could not find oldText in {}: {:?}",
                path,
                &edit.old_text[..edit.old_text.len().min(80)]
            )
        })?;
        // Ensure uniqueness: count occurrences in original
        let count = content.matches(&edit.old_text).count();
        if count != 1 {
            return Err(format!(
                "oldText in {} must be unique (found {} occurrences)",
                path, count
            ));
        }
        // Check for overlapping with other edits' oldText in original
        // (pi checks that edits don't overlap in original; we approximate by ensuring oldTexts don't overlap in content)
        // For simplicity, we apply edits sequentially on new_content, but each edit's oldText was from original,
        // so after first edit, second's oldText might not be found if they overlapped. That's intended to error.
        new_content.replace_range(idx..idx + edit.old_text.len(), &edit.new_text);
    }

    Ok((base_content, new_content))
}

pub struct DiffResult {
    pub diff: String,
    pub first_changed_line: Option<usize>,
}

pub fn generate_diff_string(base: &str, new: &str) -> DiffResult {
    let diff = TextDiff::from_lines(base, new);
    let mut out = String::new();
    let mut first_changed = None;
    for (idx, change) in diff.iter_all_changes().enumerate() {
        match change.tag() {
            ChangeTag::Delete => {
                if first_changed.is_none() {
                    first_changed = Some(idx + 1);
                }
                out.push_str(&format!("-{}", change));
            }
            ChangeTag::Insert => {
                if first_changed.is_none() {
                    first_changed = Some(idx + 1);
                }
                out.push_str(&format!("+{}", change));
            }
            ChangeTag::Equal => {
                out.push_str(&format!(" {}", change));
            }
        }
    }
    DiffResult { diff: out, first_changed_line: first_changed }
}

pub fn generate_unified_patch(path: &str, base: &str, new: &str) -> String {
    let diff = TextDiff::from_lines(base, new);
    diff.unified_diff()
        .header(path, path)
        .context_radius(3)
        .to_string()
}
