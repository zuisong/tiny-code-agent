# pi Core Features → tiny-code-agent Mapping

本项目以 `tiny-code-agent` 为起点，按 `earendil-works/pi` 的核心架构补齐关键能力。
下表给出 pi 的包/模块与本仓库实现的对应关系。

## 架构对照

| pi 包/模块 | pi 职责 | tiny 实现 | 说明 |
|---|---|---|---|
| `packages/agent/src/harness/agent-harness.ts` | `AgentHarness` 统一编排 lane/session/queue/hooks/compaction | `src/agent/harness.rs` | 单 lane 的最小 harness，暴露 `maybe_compact` 与 `build_agent`，保留 lane/session 抽象 |
| `packages/agent/src/harness/session/` | `Session`, `Entry`, `Record`, JSONL/SQLite 持久化 | `src/session/` | `SessionEntry`/`EntryType` + `SessionStore` trait (`MemoryStore`/`JsonlStore`) + `SessionManager` + `SessionRegistry` |
| `packages/agent/src/harness/session/context.ts` | 构建 provider context | `context/compaction.rs` `estimate_tokens` | 简化版 token 估算与上下文重建 |
| `packages/agent/src/harness/compaction/` | 阈值/溢出自动总结、分支总结 | `src/context/compaction.rs` | `CompactionPolicy`, `should_compact`, `compact_local`, `build_compacted_history` |
| `packages/agent/src/harness/tools/*` | 工具定义与上下文 | `src/tools/` | `bash`, `read/write/edit/delete/list/search/create_directory/move` + `ToolRegistry` |
| `packages/agent/src/harness/skills.ts` | skill 发现与注入 | `src/skills/` + `config::skills_search_paths` | 多目录发现（project + `~/.tiny-code-agent/skills`），与 pi 相同的 frontmatter 校验 |
| `packages/agent/src/types.ts` (AgentTool, hooks) | `beforeToolCall`/`afterToolCall`, `shouldStopAfterTurn` | `src/agent/hooks.rs` + `hooks_ext.rs` + `permissions.rs` | `LoggingHook` / `PolicyHook` 实现 `AgentHook` 的 `on_tool_call`/`on_tool_result` |
| `packages/ai` provider 抽象 | 多 provider / model catalog | `src/config::ProviderConfig` + `main.rs` provider 分发 | 目前聚焦 OpenAI 兼容（`OPENAI_BASE_URL`），结构上预留多 provider |
| `packages/coding-agent/src/config.ts` (SettingsManager) | layered config: defaults < global < project < env | `src/config/mod.rs` | `AgentConfig::load_layered` 合并四层（defaults / global `~/.tiny-code-agent/config.toml` / workspace `.tiny-code-agent.toml` / env） |
| `packages/coding-agent/src/main.ts` + modes | 交互式 TUI/CLI + session 恢复 | `src/cli/repl.rs` `run_repl_enhanced` | 增强 REPL：`session info/new/list/load`, `compact`, `mode`, `config show`, auto-compaction, 持久化历史 |
| `packages/protocol` + `packages/server` | RPC / extension | `src/mcp/` | 复用现有 MCP stdio / streamable_http 接入，对应 pi 的 `rmcp` 扩展机制 |
| `packages/telemetry` | 信号与可观测性 | `hooks` 中的 `eprintln` + session jsonl | 轻量替代：工具调用与 session 落盘即 telemetry |

## 已实现的 pi 核心语义

1. **会话持久化** — 每次 `user`/`assistant`/`compaction` 都落 `~/.tiny-code-agent/sessions/<id>.jsonl`，支持 `.session load` 恢复为 `Vec<Message>`（对标 pi `Session.toMessages()`）。
2. **自动精简** — `estimate_tokens` 超阈值时触发本地总结，替换历史为 `[compaction summary] + retainedTail`，并持久化 `CompactionEntry`。
3. **权限策略** — `PermissionMode::{Plan,Ask,Allow}` + `allow/deny_tools` + `deny_commands`，在 `PolicyHook::on_tool_call` 以 `ToolCallAction::Skip` 阻断，对标 pi `beforeToolCall`。
4. **配置分层** — 4 层合并与 `skills_search_paths`，对标 pi `SettingsManager`。
5. **Hook 体系** — `LoggingHook` / `PolicyHook` 分别对标 pi 的 telemetry hooks 与 tool policy hooks；新增 `src/agent/harness.rs` 作为编排入口。
6. **Skill 多源加载** — 遍历所有 `skills_dirs`，对标 pi `skills` 全局/项目双发现。

## 下一步可增量对齐的方向（暂未实现，非阻塞）

- 多 lane 分支与 `navigation`（pi `BranchSummaryEntry` / `git`-like 浏览）
- 真实 LLM 总结（当前为本地启发式；可改为 `Models.streamSimple` 调用）
- 并行工具执行（pi `ToolExecutionMode::parallel`）
- TUI（pi `packages/tui` 的 alt-screen/layout；当前为强化 REPL）
- 扩展生命周期（pi `extensions` hook 注册；当前为 `McpConfig` + skill enable/disable）
