# Tiny Code Agent Roadmap

## Goal
Build a small, fast, hackable coding agent in Rust on top of `rig`, with a clear path from "single-binary CLI" to "tool/skill/MCP-capable assistant" without turning the project into framework bloat.

## Current State

### Implemented
- OpenAI Chat Completions based agent loop with `rig`
- Interactive REPL with `rustyline` history and line editing
- Single-shot CLI mode
- Built-in tools:
  - `bash`
  - `read_file`
  - `write_file`
  - `edit_file`
  - `delete_file`
  - `list_files`
  - `search_files`
  - `create_directory`
  - `move_file`
- Workspace path safety checks
- Basic dangerous-command blocking
- Output truncation helpers
- Initial module split:
  - `src/tools/`
  - `src/utils/`
  - `src/lib.rs`
- Integration tests and utility tests

### Gaps
- `main.rs` is still too large and owns too much logic
- Tool implementations are duplicated between `main.rs` and `src/tools/`
- `ToolRegistry` currently tracks names/metadata, but does not yet fully own runtime tool wiring
- REPL, config, and agent construction are still tightly coupled
- Documentation and roadmap had drifted away from the actual codebase

## Principles
- Keep the binary small and understandable
- Prefer direct implementation over self-evolving agent loops
- Add abstractions only when they remove real duplication
- Optimize for local development speed first
- Keep OpenAI-compatible provider support practical and explicit

## Phase 1: Finish The Refactor
Priority: highest

Objective: move from "partially modularized" to "cleanly structured binary + library".

### Deliverables
- Move all tool implementations out of `main.rs`
- Make `src/tools/` the single source of truth for built-in tools
- Reduce `src/main.rs` to startup, config loading, and mode dispatch
- Add a dedicated REPL module
- Add a dedicated agent builder/runtime module

### Concrete tasks
- Create `src/cli/`
  - `repl.rs`
  - `commands.rs`
- Create `src/agent/`
  - `builder.rs`
  - `prompt.rs`
  - `hooks.rs`
- Replace ad-hoc tool registration in `main.rs` with a real registry-driven builder
- Move shell/path/text limits into shared config/state
- Remove stale duplication between `lib.rs`, `main.rs`, and `src/tools/*`

### Exit criteria
- `main.rs` is roughly 100-150 lines
- all built-in tools live only in `src/tools/*`
- `cargo check`
- `cargo test`
- `cargo clippy`

## Phase 2: Improve Agent Usability
Priority: high

Objective: make the agent pleasant for day-to-day coding work without changing the core architecture.

### Deliverables
- Better REPL commands
- Better history/session handling
- Better defaults for speed
- Better observability

### Concrete tasks
- Add REPL commands:
  - `.tools`
  - `.model`
  - `.stats`
  - `.system`
  - `.reset`
- Add persistent session transcripts or optional session restore
- Add `/editor` fallback for long Chinese or multiline input
- Make model/max-turns/max-output configurable via env/config
- Add optional streaming output mode
- Improve tool logging so it is readable without being noisy

### Exit criteria
- common workflows do not require reading source code
- long-form prompt entry is reliable
- the user can inspect current runtime settings from inside the REPL

## Phase 3: Harden The Tool Layer
Priority: high

Objective: make built-in tools safer, faster, and easier for the model to use correctly.

### Deliverables
- higher-signal tool APIs
- less unnecessary shell usage
- stronger safety controls

### Concrete tasks
- Add `copy_file`
- Add `file_info`
- Add `read_file` support for line offset/range
- Add `search_files` support for glob filters and result limits
- Add binary-file detection for search/read
- Add confirmation policy for destructive operations
- Improve dangerous shell command detection
- Add clearer tool error messages designed for LLM recovery

### Exit criteria
- common file operations do not require shell fallback
- destructive actions are consistently guarded
- tools return compact, model-friendly outputs

## Phase 4: Config And Profiles
Priority: medium

Objective: let users shape behavior without patching code.

### Deliverables
- local config file
- runtime profiles
- provider/model overrides

### Concrete tasks
- Add `config.toml` support
- Support layered config:
  - defaults
  - user config
  - workspace config
  - env overrides
- Add profiles such as:
  - `fast`
  - `balanced`
  - `careful`
- Add tool enable/disable config
- Add shell policy config

### Exit criteria
- users can tune the agent without editing Rust code
- workspace-specific behavior is reproducible

## Phase 5: Skills
Priority: medium

Objective: package common workflows without overcomplicating the core agent.

### Deliverables
- lightweight skill format
- workflow execution
- prompt templates

### Scope boundary
Skills should stay simple:
- declarative workflow definitions
- tool requirements
- prompt shortcuts

Avoid building a full plugin runtime too early.

### Concrete tasks
- Define skill manifest format
- Add skill loader and registry
- Add `.skills` and `.run` REPL commands
- Ship a first built-in `rust` skill
- Optionally add `git` skill next

### Exit criteria
- one skill can be loaded and used end-to-end
- the rust workflow is materially better than raw prompting

## Phase 6: MCP
Priority: medium

Objective: allow the agent to consume external tools through MCP once the local architecture is stable.

### Concrete tasks
- Add MCP client abstraction
- Support stdio transport first
- Map MCP tools into local registry/runtime
- Add allowlist and namespace handling for external tools
- Expose MCP server configuration in config files

### Exit criteria
- one external MCP server can be connected safely
- built-in and MCP tools can coexist without name collisions

## Non-Goals For Now
- Multi-agent orchestration
- Autonomous self-modification loops
- Cloud sync
- GUI app
- Heavy framework/plugin system

## Recommended Immediate Order
1. Finish Phase 1 refactor and delete duplicate tool code from `main.rs`
2. Add `/editor` and a few practical REPL commands
3. Harden the tool layer around file/search/safety
4. Add config/profile support
5. Add the first real skill (`rust`)
6. Add MCP only after the above is stable

## Definition Of Healthy Progress
- fewer lines in `main.rs`
- fewer duplicate tool definitions
- faster implementation cycles
- fewer agent/tool recovery turns
- better docs that match the actual code
