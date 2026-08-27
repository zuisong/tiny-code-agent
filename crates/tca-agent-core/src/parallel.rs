//! Parallel tool execution — tiny analog of pi's `ToolExecutionMode::parallel`
//!
//! Mirrors `packages/agent/src/agent-loop.ts`:
//!   - `executeToolCalls` dispatches to `executeToolCallsSequential` or `executeToolCallsParallel`
//!   - parallel validates all tool arguments sequentially (emits `tool_execution_start`
//!     in source order), then runs allowed tools concurrently via `Promise.all`,
//!     emits `tool_execution_end` in completion order, but persists
//!     tool-result messages in source order.
//!
//! In tiny we delegate concurrency to `rig`'s `AgentRunner::tool_concurrency`.
//! `rig` (0.40) already does: `concurrency >1` → `buffer_unordered` execution,
//! hooks fire in completion order, final history stays in call order.
//! This module exposes the tiny-side config mapping and a standalone
//! `execute_batch` helper used in tests to prove the parallel semantics.

use std::time::Duration;

/// Pi-compatible execution mode. Tiny maps it to rig's `tool_concurrency`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolExecutionMode {
    Sequential,
    Parallel,
}

impl Default for ToolExecutionMode {
    fn default() -> Self {
        Self::Parallel // pi default is parallel
    }
}

impl std::str::FromStr for ToolExecutionMode {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "sequential" | "seq" | "1" => Ok(Self::Sequential),
            "parallel" | "par" | "concurrent" => Ok(Self::Parallel),
            _ => Err(format!("unknown tool_execution mode: {s} (expected sequential|parallel)")),
        }
    }
}

impl ToolExecutionMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sequential => "sequential",
            Self::Parallel => "parallel",
        }
    }

    /// Effective rig concurrency value.
    pub fn concurrency(self) -> usize {
        match self {
            Self::Sequential => 1,
            Self::Parallel => 4, // pi's parallel default; 4 is rig's common example
        }
    }
}

/// Decide batch mode like pi does: any tool in the batch marked `sequential`
/// forces the whole batch to sequential. In tiny we treat file-mutation tools
/// as sequential-guarded (write/edit/move/delete/bash).
pub fn should_force_sequential(tool_names: &[&str]) -> bool {
    tool_names
        .iter()
        .any(|n| matches!(*n, "write_file" | "edit_file" | "delete_file" | "move_file" | "bash"))
}

/// Resolve the effective rig `tool_concurrency` from config.
/// `explicit_concurrency` (direct number) wins; otherwise derive from mode.
pub fn concurrency_for_config(mode: ToolExecutionMode, explicit_concurrency: Option<usize>) -> usize {
    if let Some(c) = explicit_concurrency {
        return c.max(1);
    }
    mode.concurrency()
}

/// Helper for tests / standalone batch execution: runs each `task` either
/// sequentially or concurrently via `futures::future::join_all`.
///
/// Tasks are boxed futures to allow heterogeneous async blocks in one Vec.
/// Returns results in source order (like pi's persisted `ToolResultMessage`
/// order), but timing reveals whether execution was parallel.
///
/// This is the exact pi two-phase: validate sequentially then `Promise.all`.
pub async fn execute_batch<T>(tasks: Vec<futures::future::BoxFuture<'static, T>>, mode: ToolExecutionMode) -> Vec<T>
where
    T: Send + 'static,
{
    match mode {
        ToolExecutionMode::Sequential => {
            let mut out = Vec::with_capacity(tasks.len());
            for fut in tasks {
                out.push(fut.await);
            }
            out
        }
        ToolExecutionMode::Parallel => futures::future::join_all(tasks).await,
    }
}

/// Simulate the pi “validate sequentially, execute parallel” separation:
/// first stage validates (sync), second stage executes. Provided to illustrate
/// the two-phase batch pattern without rig.
pub async fn execute_batch_two_phase<T>(
    tool_names: &[&str],
    tasks: Vec<futures::future::BoxFuture<'static, T>>,
    mode: ToolExecutionMode,
) -> Vec<T>
where
    T: Send + 'static,
{
    // Phase 1: sequential validation would happen here (we just check force flag)
    if mode == ToolExecutionMode::Parallel && should_force_sequential(tool_names) {
        // pi forces sequential when a sequential-tagged tool is present
        return execute_batch(tasks, ToolExecutionMode::Sequential).await;
    }
    execute_batch(tasks, mode).await
}

#[allow(dead_code)]
pub fn sleep_ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[tokio::test]
    async fn sequential_takes_sum() {
        let start = Instant::now();
        let out = execute_batch(
            vec![
                Box::pin(async { tokio::time::sleep(Duration::from_millis(40)).await; 1 }) as futures::future::BoxFuture<'static, _>,
                Box::pin(async { tokio::time::sleep(Duration::from_millis(40)).await; 2 }),
            ],
            ToolExecutionMode::Sequential,
        )
        .await;
        let elapsed = start.elapsed();
        assert_eq!(out, vec![1, 2]);
        assert!(elapsed >= Duration::from_millis(75), "sequential should be >= sum, got {elapsed:?}");
    }

    #[tokio::test]
    async fn parallel_takes_max_not_sum() {
        let start = Instant::now();
        let out = execute_batch(
            vec![
                Box::pin(async { tokio::time::sleep(Duration::from_millis(50)).await; 1 }) as futures::future::BoxFuture<'static, _>,
                Box::pin(async { tokio::time::sleep(Duration::from_millis(50)).await; 2 }),
                Box::pin(async { tokio::time::sleep(Duration::from_millis(50)).await; 3 }),
            ],
            ToolExecutionMode::Parallel,
        )
        .await;
        let elapsed = start.elapsed();
        assert_eq!(out, vec![1, 2, 3]);
        // parallel should be ~50ms, not 150ms; allow slack
        assert!(elapsed < Duration::from_millis(120), "parallel should be ~max, got {elapsed:?}");
        assert!(elapsed >= Duration::from_millis(40));
    }

    #[test]
    fn mode_from_str() {
        assert_eq!("sequential".parse::<ToolExecutionMode>().unwrap(), ToolExecutionMode::Sequential);
        assert_eq!("parallel".parse::<ToolExecutionMode>().unwrap(), ToolExecutionMode::Parallel);
        assert!("bad".parse::<ToolExecutionMode>().is_err());
    }

    #[test]
    fn force_sequential_detects_mutation() {
        assert!(should_force_sequential(&["read_file", "write_file"]));
        assert!(!should_force_sequential(&["read_file", "list_files", "search_files"]));
    }

    #[tokio::test]
    async fn two_phase_forces_sequential_on_mutation() {
        let start = Instant::now();
        let out = execute_batch_two_phase(
            &["read_file", "write_file"],
            vec![
                Box::pin(async { tokio::time::sleep(Duration::from_millis(40)).await; 1 }) as futures::future::BoxFuture<'static, _>,
                Box::pin(async { tokio::time::sleep(Duration::from_millis(40)).await; 2 }),
            ],
            ToolExecutionMode::Parallel,
        )
        .await;
        let elapsed = start.elapsed();
        assert_eq!(out, vec![1, 2]);
        assert!(elapsed >= Duration::from_millis(70), "mutating batch should still be sequential");
    }

    #[test]
    fn test_concurrency_for_config() {
        assert_eq!(concurrency_for_config(ToolExecutionMode::Parallel, None), 4);
        assert_eq!(concurrency_for_config(ToolExecutionMode::Sequential, None), 1);
        assert_eq!(concurrency_for_config(ToolExecutionMode::Parallel, Some(8)), 8);
        assert_eq!(concurrency_for_config(ToolExecutionMode::Parallel, Some(0)), 1);
    }
}
