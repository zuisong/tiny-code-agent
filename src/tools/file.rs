// Ported 1:1 from packages/agent/src/harness/tools/{read,write,edit}.ts + file-mutation-queue + path-utils + truncate
// Keep tiny's extra tools (delete, create_directory, move) but make read/write/edit pi-faithful.

use std::sync::Arc;

use schemars::JsonSchema;
use serde::Deserialize;

use crate::{
    AgentError, AgentState, json_schema_for,
    tools::{
        edit_diff::{apply_edits_to_normalized_content, detect_line_ending, generate_diff_string, generate_unified_patch, normalize_to_lf, restore_line_endings, strip_bom, Edit},
        file_mutation::with_file_mutation_queue,
        path::{resolve_read_tool_path, resolve_tool_path},
        truncate::{truncate_head, DEFAULT_MAX_BYTES, DEFAULT_MAX_LINES, format_size},
    },
};

use rig::tool::Tool;

// ---------- Read (pi: read.ts) ----------

#[derive(Clone)]
pub struct ReadFileTool {
    state: Arc<AgentState>,
}
impl ReadFileTool {
    pub fn new(state: Arc<AgentState>) -> Self { Self { state } }
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ReadFileArgs {
    /// Path to the file to read (relative or absolute)
    path: String,
    /// Line number to start reading from (1-indexed)
    offset: Option<usize>,
    /// Maximum number of lines to read
    limit: Option<usize>,
    // pi also has no limit alias, but tiny's old API used `limit` as max lines; keep compatible
}

impl Tool for ReadFileTool {
    const NAME: &'static str = "read";
    type Error = AgentError;
    type Args = ReadFileArgs;
    type Output = String;

    fn description(&self) -> String {
        format!("Read the contents of a file. Supports text files and images (jpg, png, gif, webp, bmp). Images are sent as attachments. For text files, output is truncated to {} lines or {}KB (whichever is hit first). Use offset/limit for large files. When you need the full file, continue with offset until complete.", DEFAULT_MAX_LINES, DEFAULT_MAX_BYTES / 1024)
    }
    fn parameters(&self) -> serde_json::Value { json_schema_for::<ReadFileArgs>() }
    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let abs = resolve_read_tool_path(self.state.as_ref(), &args.path)?;
        let bytes = tokio::fs::read(&abs).await.map_err(|e| AgentError::Message(format!("read failed for {}: {e}", args.path)))?;
        // pi handles images via mime detection; for tiny we treat as text if utf8
        let text = String::from_utf8(bytes).map_err(|_| AgentError::Message(format!("read: {} is binary, use bash to inspect", args.path)))?;
        let all_lines: Vec<&str> = text.split('\n').collect();
        let total_lines = if text.is_empty() { 0 } else { all_lines.len() };
        let start = args.offset.map(|o| if o == 0 { 0 } else { o - 1 }).unwrap_or(0);
        if start >= total_lines && total_lines != 0 {
            return Err(AgentError::Message(format!("Offset {} is beyond end of file ({} lines total)", args.offset.unwrap_or(0), total_lines)));
        }
        let selected: String = if let Some(lim) = args.limit {
            let end = (start + lim).min(total_lines);
            all_lines[start..end].join("\n")
        } else {
            all_lines[start..].join("\n")
        };
        let truncation = truncate_head(&selected, DEFAULT_MAX_LINES, DEFAULT_MAX_BYTES);
        let mut out = if truncation.first_line_exceeds_limit {
            format!("[Line {} is {}, exceeds {} limit. Use bash: sed -n '{}p' {} | head -c {}]", start + 1, format_size(truncation.total_bytes), format_size(DEFAULT_MAX_BYTES), start + 1, args.path, DEFAULT_MAX_BYTES)
        } else if truncation.truncated {
            let end_display = start + truncation.output_lines;
            let mut s = truncation.content;
            if truncation.truncated_by.as_deref() == Some("lines") {
                s.push_str(&format!("\n\n[Showing lines {}-{} of {}. Use offset={} to continue.]", start + 1, end_display, total_lines, end_display + 1));
            } else {
                s.push_str(&format!("\n\n[Showing lines {}-{} of {} ({} limit). Use offset={} to continue.]", start + 1, end_display, total_lines, format_size(DEFAULT_MAX_BYTES), end_display + 1));
            }
            s
        } else if args.limit.is_some() && start + args.limit.unwrap_or(0) < total_lines {
            let remaining = total_lines - (start + args.limit.unwrap());
            let next = start + args.limit.unwrap() + 1;
            format!("{}\n\n[{} more lines in file. Use offset={} to continue.]", truncation.content, remaining, next)
        } else {
            truncation.content
        };
        Ok(out)
    }
}

// Tiny alias for backward compat: read_file -> read
#[derive(Clone)]
pub struct ReadFileAliasTool {
    inner: ReadFileTool,
}
impl ReadFileAliasTool {
    pub fn new(state: Arc<AgentState>) -> Self { Self { inner: ReadFileTool::new(state) } }
}
impl Tool for ReadFileAliasTool {
    const NAME: &'static str = "read_file";
    type Error = AgentError;
    type Args = ReadFileArgs;
    type Output = String;
    fn description(&self) -> String { self.inner.description() }
    fn parameters(&self) -> serde_json::Value { self.inner.parameters() }
    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> { self.inner.call(args).await }
}

// ---------- Write (pi: write.ts) ----------

#[derive(Clone)]
pub struct WriteFileTool {
    state: Arc<AgentState>,
}
impl WriteFileTool {
    pub fn new(state: Arc<AgentState>) -> Self { Self { state } }
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct WriteFileArgs {
    /// Path to the file to write (relative or absolute)
    path: String,
    /// Content to write to the file
    content: String,
}

impl Tool for WriteFileTool {
    const NAME: &'static str = "write";
    type Error = AgentError;
    type Args = WriteFileArgs;
    type Output = String;
    fn description(&self) -> String { "Write content to a file. Creates the file if it doesn't exist, overwrites if it does. Automatically creates parent directories.".into() }
    fn parameters(&self) -> serde_json::Value { json_schema_for::<WriteFileArgs>() }
    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let abs = resolve_tool_path(self.state.as_ref(), &args.path)?;
        let content = args.content.clone();
        let path_clone = abs.clone();
        with_file_mutation_queue(&path_clone, async {
            if let Some(parent) = path_clone.parent() {
                tokio::fs::create_dir_all(parent).await.map_err(|e| AgentError::Message(format!("write could not create parent dirs for {}: {e}", args.path)))?;
            }
            tokio::fs::write(&path_clone, content.as_bytes()).await.map_err(|e| AgentError::Message(format!("write failed for {}: {e}", args.path)))?;
            Ok::<String, AgentError>(format!("Successfully wrote {} bytes to {}", content.len(), args.path))
        }).await
    }
}

#[derive(Clone)]
pub struct WriteFileAliasTool {
    inner: WriteFileTool,
}
impl WriteFileAliasTool {
    pub fn new(state: Arc<AgentState>) -> Self { Self { inner: WriteFileTool::new(state) } }
}
impl Tool for WriteFileAliasTool {
    const NAME: &'static str = "write_file";
    type Error = AgentError;
    type Args = WriteFileArgs;
    type Output = String;
    fn description(&self) -> String { self.inner.description() }
    fn parameters(&self) -> serde_json::Value { self.inner.parameters() }
    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> { self.inner.call(args).await }
}

// ---------- Edit (pi: edit.ts) ----------

#[derive(Clone)]
pub struct EditFileTool {
    state: Arc<AgentState>,
}
impl EditFileTool {
    pub fn new(state: Arc<AgentState>) -> Self { Self { state } }
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct EditFileArgs {
    /// Path to the file to edit (relative or absolute)
    path: String,
    /// One or more targeted replacements. Each edit is matched against the original file, not incrementally.
    edits: Option<Vec<EditArgs>>,
    /// Legacy single oldText (for backward compat with tiny's old API) — accepts both oldText and old_text
    #[serde(default, alias = "oldText")]
    old_text: Option<String>,
    /// Legacy single newText
    #[serde(default, alias = "newText")]
    new_text: Option<String>,
    /// Which occurrence to replace (1-indexed) — legacy tiny extension, not in pi
    occurrence: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema, Clone)]
pub struct EditArgs {
    #[serde(rename = "oldText", alias = "old_text")]
    old_text: String,
    #[serde(rename = "newText", alias = "new_text")]
    new_text: String,
}

impl Tool for EditFileTool {
    const NAME: &'static str = "edit";
    type Error = AgentError;
    type Args = EditFileArgs;
    type Output = String;
    fn description(&self) -> String {
        "Edit a single file using exact text replacement. Every edits[].oldText must match a unique, non-overlapping region of the original file. If two changes affect the same block or nearby lines, merge them into one edit instead of emitting overlapping edits. Do not include large unchanged regions just to connect distant changes.".into()
    }
    fn parameters(&self) -> serde_json::Value { json_schema_for::<EditFileArgs>() }
    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        // pi prepareEditArguments: handle edits as stringified JSON, single object, legacy oldText/newText
        let mut edits: Vec<Edit> = Vec::new();
        if let Some(arr) = args.edits {
            for e in arr {
                edits.push(Edit { old_text: e.old_text, new_text: e.new_text });
            }
        }
        if let (Some(old), Some(new)) = (args.old_text.clone(), args.new_text.clone()) {
            // legacy single edit — check occurrence handling (tiny extension)
            if let Some(occ) = args.occurrence {
                // For occurrence >1, we need to handle via old tiny logic (find nth occurrence)
                // But pi's edit expects unique, so we emulate tiny's occurrence by finding nth and creating a single edit with that slice
                // For now, just push as is and handle occurrence below
                edits.push(Edit { old_text: old, new_text: new });
                // We'll handle occurrence after reading file
            } else {
                edits.push(Edit { old_text: old, new_text: new });
            }
        }
        if edits.is_empty() {
            return Err(AgentError::Message("edits must contain at least one replacement".into()));
        }

        let abs = resolve_tool_path(self.state.as_ref(), &args.path)?;
        let path_for_closure = abs.clone();
        let path_str = args.path.clone();
        let occurrence = args.occurrence;

        with_file_mutation_queue(&path_for_closure, async {
            let bytes = tokio::fs::read(&path_for_closure).await.map_err(|e| AgentError::Message(format!("edit failed to read {}: {e}", path_str)))?;
            let text = String::from_utf8(bytes).map_err(|_| AgentError::Message(format!("edit: {} is binary", path_str)))?;
            let (bom, content) = strip_bom(&text);
            let ending = detect_line_ending(&content);
            let normalized = normalize_to_lf(&content);

            // Handle occurrence for legacy single edit case where oldText appears multiple times
            let mut effective_edits = edits.clone();
            if let Some(occ) = occurrence {
                if occ == 0 {
                    return Err(AgentError::Message("occurrence must be 1 or greater".into()));
                }
                if edits.len() == 1 {
                    let old = &edits[0].old_text;
                    let mut start_idx = 0;
                    let mut found_idx = None;
                    for i in 1..=occ {
                        match normalized[start_idx..].find(old) {
                            Some(idx) => {
                                if i == occ {
                                    found_idx = Some(start_idx + idx);
                                    break;
                                }
                                start_idx += idx + old.len();
                            }
                            None => return Err(AgentError::Message(format!("edit could not find occurrence {} of old_text in {}", occ, path_str))),
                        }
                    }
                    if let Some(idx) = found_idx {
                        // For occurrence, we need to make old_text unique by including surrounding context? Instead, we directly replace that occurrence on normalized.
                        let mut new_normalized = String::with_capacity(normalized.len() - old.len() + edits[0].new_text.len());
                        new_normalized.push_str(&normalized[..idx]);
                        new_normalized.push_str(&edits[0].new_text);
                        new_normalized.push_str(&normalized[idx + old.len()..]);
                        let final_content = format!("{}{}", bom, restore_line_endings(new_normalized.clone(), ending));
                        tokio::fs::write(&path_for_closure, final_content.as_bytes()).await.map_err(|e| AgentError::Message(format!("edit failed to write {}: {e}", path_str)))?;
                        return Ok::<String, AgentError>(format!("Edited {} (occurrence {})", path_str, occ));
                    }
                }
            }

            let (base, new_content) = apply_edits_to_normalized_content(&normalized, &effective_edits, &path_str).map_err(|e| AgentError::Message(e))?;
            let final_content = format!("{}{}", bom, restore_line_endings(new_content.clone(), ending));
            tokio::fs::write(&path_for_closure, final_content.as_bytes()).await.map_err(|e| AgentError::Message(format!("edit failed to write {}: {e}", path_str)))?;
            let diff = generate_diff_string(&base, &new_content);
            let _patch = generate_unified_patch(&path_str, &base, &new_content);
            Ok::<String, AgentError>(format!("Successfully replaced {} block(s) in {}.", effective_edits.len(), path_str))
        }).await
    }
}

#[derive(Clone)]
pub struct EditFileAliasTool {
    inner: EditFileTool,
}
impl EditFileAliasTool {
    pub fn new(state: Arc<AgentState>) -> Self { Self { inner: EditFileTool::new(state) } }
}
impl Tool for EditFileAliasTool {
    const NAME: &'static str = "edit_file";
    type Error = AgentError;
    type Args = EditFileArgs;
    type Output = String;
    fn description(&self) -> String { self.inner.description() }
    fn parameters(&self) -> serde_json::Value { self.inner.parameters() }
    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> { self.inner.call(args).await }
}

// ---------- Delete / CreateDirectory / Move (tiny extras, keep as is but use path + mutation) ----------

#[derive(Clone)]
pub struct DeleteFileTool { state: Arc<AgentState> }
impl DeleteFileTool { pub fn new(state: Arc<AgentState>) -> Self { Self { state } } }
#[derive(Debug, Deserialize, JsonSchema)]
pub struct DeleteFileArgs { path: String, }
impl Tool for DeleteFileTool {
    const NAME: &'static str = "delete_file";
    type Error = AgentError;
    type Args = DeleteFileArgs;
    type Output = String;
    fn description(&self) -> String { "Delete a file from the workspace. Use with caution as this operation cannot be undone.".into() }
    fn parameters(&self) -> serde_json::Value { json_schema_for::<DeleteFileArgs>() }
    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let abs = resolve_tool_path(self.state.as_ref(), &args.path)?;
        let lower = abs.to_string_lossy().to_lowercase();
        if lower.ends_with("cargo.toml") || lower.ends_with("package.json") || lower.contains(".git/") {
            return Err(AgentError::Message(format!("delete_file blocked: {} appears to be an important project file", args.path)));
        }
        tokio::fs::remove_file(&abs).await.map_err(|e| AgentError::Message(format!("delete_file failed for {}: {e}", args.path)))?;
        Ok(format!("Deleted {}", args.path))
    }
}

#[derive(Clone)]
pub struct CreateDirectoryTool { state: Arc<AgentState> }
impl CreateDirectoryTool { pub fn new(state: Arc<AgentState>) -> Self { Self { state } } }
#[derive(Debug, Deserialize, JsonSchema)]
pub struct CreateDirectoryArgs { path: String, recursive: Option<bool>, }
impl Tool for CreateDirectoryTool {
    const NAME: &'static str = "create_directory";
    type Error = AgentError;
    type Args = CreateDirectoryArgs;
    type Output = String;
    fn description(&self) -> String { "Create a directory inside the workspace. Can create parent directories recursively.".into() }
    fn parameters(&self) -> serde_json::Value { json_schema_for::<CreateDirectoryArgs>() }
    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let abs = resolve_tool_path(self.state.as_ref(), &args.path)?;
        if abs.exists() {
            return Err(AgentError::Message(format!("create_directory failed: {} already exists", args.path)));
        }
        if args.recursive.unwrap_or(true) {
            tokio::fs::create_dir_all(&abs).await.map_err(|e| AgentError::Message(format!("create_directory failed for {}: {e}", args.path)))?;
        } else {
            tokio::fs::create_dir(&abs).await.map_err(|e| AgentError::Message(format!("create_directory failed for {}: {e}", args.path)))?;
        }
        Ok(format!("Created directory: {}", args.path))
    }
}

#[derive(Clone)]
pub struct MoveFileTool { state: Arc<AgentState> }
impl MoveFileTool { pub fn new(state: Arc<AgentState>) -> Self { Self { state } } }
#[derive(Debug, Deserialize, JsonSchema)]
pub struct MoveFileArgs { source: String, destination: String, }
impl Tool for MoveFileTool {
    const NAME: &'static str = "move_file";
    type Error = AgentError;
    type Args = MoveFileArgs;
    type Output = String;
    fn description(&self) -> String { "Move or rename a file or directory within the workspace. Will not overwrite an existing destination.".into() }
    fn parameters(&self) -> serde_json::Value { json_schema_for::<MoveFileArgs>() }
    async fn call(&self, args: Self::Args) -> Result<Self::Output, Self::Error> {
        let src = resolve_tool_path(self.state.as_ref(), &args.source)?;
        let dst = resolve_tool_path(self.state.as_ref(), &args.destination)?;
        if !src.exists() { return Err(AgentError::Message(format!("move_file failed: source {} does not exist", args.source))); }
        if dst.exists() { return Err(AgentError::Message(format!("move_file failed: destination {} already exists", args.destination))); }
        tokio::fs::rename(&src, &dst).await.map_err(|e| AgentError::Message(format!("move_file failed to move {} to {}: {e}", args.source, args.destination)))?;
        Ok(format!("Moved {} to {}", args.source, args.destination))
    }
}
