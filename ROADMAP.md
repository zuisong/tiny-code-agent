# Tiny Code Agent 发展路线图

## 愿景
将 tiny-code-agent 打造成一个可扩展、插件化的 AI 编程助手，支持自定义技能和 MCP 协议，成为开发者的得力工具。

---

## 第一阶段：代码重构与模块化（当前优先）

### 现状
- `main.rs` 目前是 940 行的单体文件，所有功能集中在一起
- 已创建空的模块目录结构，但尚未实际使用

### 目标架构
```
src/
├── main.rs              # 精简到 ~100 行，仅保留入口
├── lib.rs               # 库导出
├── cli/                 # 命令行界面
│   ├── mod.rs
│   ├── repl.rs          # REPL 交互逻辑
│   └── args.rs          # 命令行参数解析
├── tools/               # 内置工具
│   ├── mod.rs
│   ├── bash.rs
│   ├── file.rs          # read_file, write_file, edit_file, delete_file
│   ├── search.rs        # list_files, search_files
│   └── registry.rs      # 工具注册中心
├── utils/               # 通用工具
│   ├── mod.rs
│   ├── path.rs          # safe_path, normalize_path
│   └── text.rs          # truncate_lines, truncate_chars
└── config/              # 配置管理
    └── mod.rs
```

### 1.1 核心任务

| 任务 | 优先级 | 工作量 | 状态 |
|------|--------|--------|------|
| 创建 `src/tools/mod.rs` | 🔴 高 | 1天 | ⬜ |
| 迁移 Bash 工具到 `tools/bash.rs` | 🔴 高 | 1天 | ⬜ |
| 迁移文件工具到 `tools/file.rs` | 🔴 高 | 2天 | ⬜ |
| 迁移搜索工具到 `tools/search.rs` | 🔴 高 | 1天 | ⬜ |
| 创建工具注册中心 `tools/registry.rs` | 🔴 高 | 2天 | ⬜ |
| 提取通用函数到 `utils/` | 🟡 中 | 2天 | ⬜ |
| 拆分 REPL 到 `cli/repl.rs` | 🟡 中 | 2天 | ⬜ |
| 精简 `main.rs` 到入口函数 | 🟡 中 | 1天 | ⬜ |

### 1.2 技术决策

- **工具 trait**: 继续使用 rig 的 `Tool` trait，但添加统一注册机制
- **错误处理**: 统一使用 `thiserror` 定义错误类型
- **状态管理**: 使用 `Arc<AgentState>` 共享状态

---

## 第二阶段：Skill 系统 (高优先级)

参考规范: https://agentskills.io/specification.md

### 2.1 Skill 是什么

Skill 是一组预定义的工具组合和工作流，用于完成特定类型的任务。例如：
- **Rust Development Skill**: 包含 cargo check, cargo test, cargo clippy 等工作流
- **Web Development Skill**: 包含 npm install, npm run dev, 浏览器测试等
- **Git Workflow Skill**: 包含 git status, git diff, git commit 等

### 2.2 Skill 配置格式 (skill.toml)

```toml
# skills/rust.toml
name = "rust"
description = "Rust development skill with cargo commands and best practices"
version = "1.0.0"

[tools]
required = ["bash", "read_file", "write_file", "edit_file", "search_files"]
optional = ["delete_file", "list_files"]

[[workflows]]
name = "check"
command = "cargo check"
description = "Check code for compilation errors"

[[workflows]]
name = "test"
command = "cargo test"
description = "Run all tests"

[[workflows]]
name = "clippy"
command = "cargo clippy -- -D warnings"
description = "Run linter with strict warnings"

[[workflows]]
name = "format"
command = "cargo fmt"
description = "Format code"

[[workflows]]
name = "build"
command = "cargo build --release"
description = "Build release binary"

[[prompts]]
name = "review"
template = """
Review the following Rust code for:
1. Idiomatic Rust patterns
2. Error handling
3. Safety considerations

File: {file_path}
```rust
{content}
```
"""

[[prompts]]
name = "explain"
template = """
Explain what this Rust code does:
```rust
{content}
```
"""
```

### 2.3 Skill 模块结构

```
src/skills/
├── mod.rs               # Skill trait 和公共接口
├── registry.rs          # Skill 注册表
├── loader.rs            # skill.toml 加载器
├── builtin/             # 内置技能
│   ├── mod.rs
│   ├── rust.rs          # Rust 开发技能
│   ├── node.rs          # Node.js 开发技能
│   ├── python.rs        # Python 开发技能
│   └── git.rs           # Git 工作流技能
├── workflow.rs          # 工作流执行引擎
└── prompt.rs            # 提示词模板引擎
```

### 2.4 Skill Trait 设计

```rust
// src/skills/mod.rs
pub trait Skill: Send + Sync {
    fn name(&self) -> &str;
    fn description(&self) -> &str;
    fn version(&self) -> &str;
    
    /// 获取该技能需要的工具列表
    fn required_tools(&self) -> Vec<&str>;
    fn optional_tools(&self) -> Vec<&str>;
    
    /// 获取该技能提供的工作流
    fn workflows(&self) -> &[Workflow];
    
    /// 获取该技能提供的提示词模板
    fn prompts(&self) -> &[PromptTemplate];
    
    /// 检测当前项目是否适用此技能
    fn detect(&self, workdir: &Path) -> bool;
}

pub struct Workflow {
    pub name: String,
    pub command: String,
    pub description: String,
    pub env: HashMap<String, String>,
}

pub struct PromptTemplate {
    pub name: String,
    pub template: String,
}
```

### 2.5 REPL 命令扩展

```bash
# Skill 管理
agent> .skills list                    # 列出可用技能
agent> .skills enable rust             # 启用技能
agent> .skills disable rust            # 禁用技能
agent> .skills info rust               # 查看技能详情

# 工作流执行
agent> .run check                      # 执行 cargo check
agent> .run test                       # 执行 cargo test
agent> .run rust:clippy                # 指定技能命名空间

# 提示词模板
agent> /review src/main.rs             # 使用技能提示词
agent> /explain src/utils.rs           # 解释代码
agent> /refactor --skill rust          # 使用 Rust 技能进行重构
```

### 2.6 内置 Skills 规划

| Skill | 描述 | 工作流 |
|-------|------|--------|
| rust | Rust 开发 | check, test, clippy, format, build, doc |
| node | Node.js 开发 | install, dev, build, test, lint, format |
| python | Python 开发 | venv, install, test, lint, format |
| git | Git 工作流 | status, diff, commit, push, pull, log |
| docker | Docker 操作 | build, run, compose-up, logs, exec |

### 2.7 实现任务

| 任务 | 优先级 | 工作量 | 状态 |
|------|--------|--------|------|
| 定义 `Skill` trait 和核心数据结构 | 🔴 高 | 2天 | ⬜ |
| 实现 `skill.toml` 解析器 | 🔴 高 | 2天 | ⬜ |
| 创建 `SkillRegistry` 注册表 | 🔴 高 | 2天 | ⬜ |
| 实现工作流执行引擎 | 🔴 高 | 3天 | ⬜ |
| 实现提示词模板引擎 | 🟡 中 | 2天 | ⬜ |
| 添加 `.skills` REPL 命令 | 🟡 中 | 2天 | ⬜ |
| 创建 `rust` 内置技能 | 🟡 中 | 2天 | ⬜ |
| 创建 `node` 内置技能 | 🟢 低 | 2天 | ⬜ |
| 创建 `python` 内置技能 | 🟢 低 | 2天 | ⬜ |
| 创建 `git` 内置技能 | 🟢 低 | 2天 | ⬜ |
| 实现技能自动检测 | 🟢 低 | 2天 | ⬜ |

---

## 第三阶段：MCP (Model Context Protocol) 支持 (高优先级)

参考规范: https://modelcontextprotocol.io/specification/2025-11-25.md

### 3.1 MCP 简介

Model Context Protocol (MCP) 是 Anthropic 提出的开放协议，用于标准化 AI 模型与外部工具、数据源之间的通信。

关键特性：
- **标准化工具接口**: 统一的工具定义和调用方式
- **传输无关**: 支持 stdio、SSE 等多种传输方式
- **动态发现**: 运行时发现和使用 MCP Server 提供的工具
- **安全隔离**: MCP Server 运行在独立进程中

### 3.2 MCP 架构设计

```
┌─────────────────────────────────────────────────────────────┐
│                   tiny-code-agent                           │
│  ┌──────────────┐  ┌──────────────┐  ┌──────────────────┐  │
│  │   MCP Client │  │   Skill      │  │   Built-in       │  │
│  │   (External) │  │   System     │  │   Tools          │  │
│  └──────┬───────┘  └──────┬───────┘  └────────┬─────────┘  │
│         │                 │                    │            │
│         └─────────────────┴────────────────────┘            │
│                           │                                  │
│                    ┌──────▼──────┐                          │
│                    │ Tool Router │                          │
│                    └──────┬──────┘                          │
│                           │                                  │
│         ┌─────────────────┼─────────────────┐               │
│         │                 │                 │                │
│  ┌──────▼──────┐  ┌──────▼──────┐  ┌──────▼──────┐        │
│  │ MCP Server  │  │   Skill     │  │  Native     │        │
│  │ (External)  │  │   Workflow  │  │  Tool       │        │
│  │             │  │             │  │             │        │
│  │ - File      │  │             │  │             │        │
│  │   System    │  │             │  │             │        │
│  │ - Git       │  │             │  │             │        │
│  │ - Database  │  │             │  │             │        │
│  │ - Web API   │  │             │  │             │        │
│  └─────────────┘  └─────────────┘  └─────────────┘        │
└─────────────────────────────────────────────────────────────┘
```

### 3.3 MCP 协议核心概念

| 概念 | 说明 |
|------|------|
| **Server** | 提供工具、资源和提示词的外部进程 |
| **Client** | 连接到 Server 并使用其功能的程序 |
| **Tool** | Server 暴露的可调用功能 |
| **Resource** | Server 提供的可读数据（如文件内容）|
| **Prompt** | Server 提供的预定义提示词模板 |
| **Transport** | 通信方式：stdio 或 SSE |

### 3.4 MCP 配置格式

```toml
# ~/.tiny-code-agent/mcp.toml
[mcp]
enabled = true

[mcp.servers.filesystem]
type = "stdio"
command = "npx"
args = ["-y", "@modelcontextprotocol/server-filesystem", "/home/user/projects"]
enabled = true

[mcp.servers.git]
type = "stdio"
command = "uvx"
args = ["mcp-server-git", "--repository", "/home/user/projects/myrepo"]
enabled = true

[mcp.servers.sqlite]
type = "stdio"
command = "uvx"
args = ["mcp-server-sqlite", "--db-path", "/home/user/data.db"]
enabled = false

[mcp.servers.fetch]
type = "stdio"
command = "uvx"
args = ["mcp-server-fetch"]
enabled = true

# SSE 传输 (远程服务器)
[mcp.servers.remote-api]
type = "sse"
url = "https://api.example.com/mcp"
headers = { Authorization = "Bearer ${API_TOKEN}" }
enabled = false
```

### 3.5 MCP 模块结构

```
src/mcp/
├── mod.rs               # MCP 公共接口和导出
├── client.rs            # MCP 客户端实现
├── transport.rs         # 传输层抽象 (stdio, sse)
├── protocol.rs          # MCP JSON-RPC 协议定义
├── types.rs             # MCP 类型定义 (Tool, Resource, etc.)
├── tool_proxy.rs        # MCP Tool → rig Tool 转换
├── registry.rs          # MCP Server 注册表
├── server/              # Server 管理
│   ├── mod.rs
│   ├── process.rs       # 子进程管理 (stdio)
│   └── sse.rs           # SSE 连接管理
└── error.rs             # MCP 专用错误类型
```

### 3.6 MCP Client 设计

```rust
// src/mcp/client.rs
use rmcp::model::*;
use rmcp::transport::Transport;
use rmcp::service::Service;

pub struct McpClient {
    server_name: String,
    service: Service<Transport>,
    tools: Vec<Tool>,
}

impl McpClient {
    /// 通过 stdio 连接到 MCP Server
    pub async fn connect_stdio(
        name: &str,
        command: &str,
        args: &[String],
        env: Option<HashMap<String, String>>,
    ) -> Result<Self, McpError>;
    
    /// 通过 SSE 连接到 MCP Server
    pub async fn connect_sse(
        name: &str,
        url: &str,
        headers: HashMap<String, String>,
    ) -> Result<Self, McpError>;
    
    /// 发现 Server 提供的工具
    pub async fn discover_tools(&mut self) -> Result<Vec<Tool>, McpError>;
    
    /// 调用工具
    pub async fn call_tool(
        &mut self,
        tool_name: &str,
        arguments: JsonObject,
    ) -> Result<CallToolResult, McpError>;
    
    /// 获取资源
    pub async fn read_resource(&mut self, uri: &str) -> Result<ResourceContent, McpError>;
    
    /// 关闭连接
    pub async fn disconnect(&mut self) -> Result<(), McpError>;
}

/// 将 MCP Tool 转换为 rig Tool
pub fn mcp_tool_to_rig_tool(mcp_tool: &Tool, client: Arc<Mutex<McpClient>>) -> RigTool {
    // 实现转换逻辑
}
```

### 3.7 依赖添加

```toml
# Cargo.toml
[dependencies]
# MCP 支持 (选择其中一个方案)
rmcp = { version = "0.1", features = ["client"] }  # 方案1: 使用 rmcp crate
# mcp-sdk = "0.2"  # 方案2: 使用 mcp-sdk (如果有)

# 如 rmcp 不可用，需要自行实现:
tokio = { version = "1.48", features = ["full", "process"] }
serde_jsonrpc = "0.2"
reqwest = { version = "0.12", features = ["json", "stream"] }
eventsource-stream = "0.2"  # SSE 支持
```

### 3.8 实现任务

| 任务 | 优先级 | 工作量 | 状态 |
|------|--------|--------|------|
| 调研 `rmcp` crate 或替代方案 | 🔴 高 | 2天 | ⬜ |
| 定义 MCP 核心类型和 trait | 🔴 高 | 2天 | ⬜ |
| 实现 JSON-RPC 协议层 | 🔴 高 | 3天 | ⬜ |
| 实现 stdio 传输层 | 🔴 高 | 2天 | ⬜ |
| 实现 SSE 传输层 | 🟡 中 | 2天 | ⬜ |
| 实现 MCP Client | 🔴 高 | 3天 | ⬜ |
| 实现 Tool 发现和缓存 | 🔴 高 | 2天 | ⬜ |
| 实现 MCP Tool → rig Tool 代理 | 🔴 高 | 3天 | ⬜ |
| 创建 MCP Server 注册表 | 🟡 中 | 2天 | ⬜ |
| 添加 MCP 配置加载 | 🟡 中 | 2天 | ⬜ |
| 实现 Server 健康检查 | 🟡 中 | 1天 | ⬜ |
| 实现动态加载/卸载 | 🟢 低 | 2天 | ⬜ |

### 3.9 MCP Server 推荐列表

| Server | 用途 | 安装方式 |
|--------|------|----------|
| @modelcontextprotocol/server-filesystem | 文件系统访问 | `npx -y @modelcontextprotocol/server-filesystem` |
| mcp-server-git | Git 操作 | `uvx mcp-server-git` |
| mcp-server-sqlite | SQLite 数据库 | `uvx mcp-server-sqlite` |
| mcp-server-fetch | HTTP 请求 | `uvx mcp-server-fetch` |
| mcp-server-brave-search | 搜索 | `uvx mcp-server-brave-search` |

---

## 第四阶段：配置系统升级 (中优先级)

### 4.1 配置文件结构

```
~/.tiny-code-agent/
├── config.toml          # 主配置
├── skills/              # 自定义技能
│   ├── my-skill.toml
│   └── company/
│       └── internal.toml
├── mcp-servers/         # MCP 服务器配置
│   ├── local.toml
│   └── remote.toml
├── prompts/             # 自定义提示词
│   └── code-review.toml
└── history/             # 会话历史
    └── sessions/
        └── 2024-01-15-abc123.json
```

### 4.2 主配置格式

```toml
# ~/.tiny-code-agent/config.toml

[agent]
name = "My Agent"
max_turns = 1000
output_limit = 16000
read_limit = 400
default_model = "gpt-4o"
workdir = "."  # 默认工作目录

[models.openai]
api_key = "${OPENAI_API_KEY}"
base_url = "https://api.openai.com/v1"
default_model = "gpt-4o"

[models.anthropic]
api_key = "${ANTHROPIC_API_KEY}"
base_url = "https://api.anthropic.com/v1"
default_model = "claude-3-5-sonnet-20241022"

[models.ollama]
base_url = "http://localhost:11434"
default_model = "llama3.2"

[skills]
enabled = ["rust", "git"]  # 显式启用的技能
auto_detect = true         # 根据项目文件自动启用
builtin_path = "/usr/share/tiny-code-agent/skills"
custom_path = "~/.tiny-code-agent/skills"

[mcp]
enabled = true
config_path = "~/.tiny-code-agent/mcp.toml"
auto_connect = ["filesystem", "git"]
connection_timeout = 30

[history]
enabled = true
max_sessions = 100
save_path = "~/.tiny-code-agent/history"
auto_save = true

[ui]
theme = "auto"           # auto, dark, light
show_tool_calls = true
show_token_usage = true
confirm_destructive = true
pager = "auto"           # auto, always, never
```

### 4.3 实现任务

| 任务 | 优先级 | 工作量 | 状态 |
|------|--------|--------|------|
| 创建配置模块结构 | 🟡 中 | 1天 | ⬜ |
| 实现配置加载和解析 | 🟡 中 | 2天 | ⬜ |
| 支持环境变量插值 `${VAR}` | 🟡 中 | 1天 | ⬜ |
| 实现配置验证 | 🟡 中 | 2天 | ⬜ |
| 支持多模型配置 | 🟡 中 | 2天 | ⬜ |
| 实现配置热重载 | 🟢 低 | 2天 | ⬜ |
| 迁移现有 `.env` 配置 | 🟡 中 | 1天 | ⬜ |

---

## 第五阶段：高级功能 (中优先级)

### 5.1 上下文管理

```rust
// src/context/mod.rs
pub struct SessionContext {
    id: String,
    workdir: PathBuf,
    messages: Vec<Message>,
    tool_calls: Vec<ToolCallHistory>,
    files_accessed: Vec<PathBuf>,
    skills_enabled: Vec<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl SessionContext {
    pub async fn save(&self) -> Result<()>;
    pub async fn load(id: &str) -> Result<Self>;
    pub fn summarize(&self) -> String;
    pub fn token_count(&self) -> usize;
}
```

### 5.2 智能提示词系统

| 命令 | 功能 | 示例 |
|------|------|------|
| `/review <file>` | 代码审查 | `/review src/main.rs` |
| `/explain <file>` | 解释代码 | `/explain src/utils.rs:10-50` |
| `/refactor <file>` | 重构建议 | `/refactor src/old_module.rs` |
| `/test <file>` | 生成测试 | `/test src/calc.rs` |
| `/doc <file>` | 生成文档 | `/doc src/lib.rs` |
| `/commit` | 生成提交信息 | `/commit` |
| `/ask <question>` | 基于代码库问答 | `/ask how does authentication work?` |

### 5.3 实现任务

| 任务 | 优先级 | 工作量 | 状态 |
|------|--------|--------|------|
| 实现会话上下文结构 | 🟡 中 | 2天 | ⬜ |
| 实现上下文持久化 | 🟡 中 | 2天 | ⬜ |
| 添加会话恢复功能 | 🟡 中 | 2天 | ⬜ |
| 实现智能提示词解析器 | 🟡 中 | 2天 | ⬜ |
| 实现代码索引 (AST parsing) | 🟢 低 | 3天 | ⬜ |
| 添加语义搜索 | 🟢 低 | 3天 | ⬜ |

---

## 第六阶段：生态集成 (低优先级)

### 6.1 IDE 集成

- VS Code 扩展
- IntelliJ / RustRover 插件
- Neovim 插件
- Emacs 插件

### 6.2 CI/CD 集成

- GitHub Actions
- GitLab CI
- Jenkins 插件

### 6.3 LSP 协议支持

实现 Language Server Protocol，让 agent 可以作为语言服务器运行。

### 6.4 实现任务

| 任务 | 优先级 | 工作量 | 状态 |
|------|--------|--------|------|
| 设计 LSP 适配层 | 🟢 低 | 3天 | ⬜ |
| 实现 VS Code 扩展原型 | 🟢 低 | 5天 | ⬜ |
| 创建 GitHub Action | 🟢 低 | 2天 | ⬜ |

---

## 技术架构演进

### 当前架构 (Phase 0)
```
src/
├── main.rs          # 940行，所有功能
└── (空目录结构)
```

### 第一阶段后架构
```
src/
├── main.rs              # ~100行，入口点
├── lib.rs               # 库导出
├── cli/
│   ├── mod.rs
│   ├── repl.rs
│   └── args.rs
├── tools/
│   ├── mod.rs
│   ├── bash.rs
│   ├── file.rs
│   ├── search.rs
│   └── registry.rs
├── utils/
│   ├── mod.rs
│   ├── path.rs
│   └── text.rs
└── config/
    └── mod.rs
```

### 第二阶段后架构
```
src/
├── main.rs
├── lib.rs
├── cli/
├── tools/
├── utils/
├── config/
└── skills/              # 新增
    ├── mod.rs
    ├── registry.rs
    ├── loader.rs
    ├── workflow.rs
    ├── prompt.rs
    └── builtin/
        ├── mod.rs
        ├── rust.rs
        ├── node.rs
        ├── python.rs
        └── git.rs
```

### 第三阶段后架构
```
src/
├── main.rs
├── lib.rs
├── cli/
├── tools/
├── utils/
├── config/
├── skills/
└── mcp/                 # 新增
    ├── mod.rs
    ├── client.rs
    ├── transport.rs
    ├── protocol.rs
    ├── types.rs
    ├── tool_proxy.rs
    ├── registry.rs
    ├── error.rs
    └── server/
        ├── mod.rs
        ├── process.rs
        └── sse.rs
```

---

## 实施时间线

```
月份:    1         2         3         4         5
        ├─────────┼─────────┼─────────┼─────────┼─────────┤
阶段 1: [代码重构          ]
阶段 2:         [Skill 系统           ]
阶段 3:                      [MCP 支持              ]
阶段 4:              [配置系统     ]
阶段 5:                            [高级功能       ]
阶段 6:                                        [生态集成]
```

### 推荐的开发顺序

1. **Week 1-2**: 代码重构（Phase 1）
2. **Week 3-5**: Skill 系统核心（Phase 2）
3. **Week 4-7**: MCP 支持（Phase 3，与 Skill 并行）
4. **Week 6-7**: 配置系统（Phase 4）
5. **Week 8-9**: 高级功能（Phase 5）
6. **Week 10+**: 生态集成（Phase 6）

---

## 关键设计决策

| 决策 | 选择 | 理由 |
|------|------|------|
| **Skill vs MCP** | 两者并存 | Skill 是内部工作流，MCP 是外部工具。Skill 可以调用 MCP 工具 |
| **配置格式** | TOML | 符合 Rust 生态，比 YAML 更严格 |
| **MCP 实现** | rmcp crate / 自建 | 先调研 rmcp，如不满足则自建 |
| **传输协议** | 先 stdio，后 SSE | stdio 更简单，SSE 用于远程 |
| **工具发现** | MCP 启动时，Skill 按需 | MCP 工具变化少，Skill 可以动态启用 |
| **向后兼容** | 保持 `.env` 支持 | 用户平滑迁移到新的配置文件 |

---

## 参考资源

- **Agent Skills Spec**: https://agentskills.io/specification.md
- **MCP Spec**: https://modelcontextprotocol.io/specification/2025-11-25.md
- **MCP SDK**: https://github.com/modelcontextprotocol
- **rig framework**: https://github.com/0xPlaygrounds/rig

---

## 里程碑

| 里程碑 | 功能 | 时间 |
|--------|------|------|
| v0.2.0 | 代码重构完成，模块化架构 | Week 2 |
| v0.3.0 | Skill 系统，内置 4+ 技能 | Week 5 |
| v0.4.0 | MCP 支持，stdio 传输 | Week 7 |
| v0.5.0 | 新配置系统，多模型支持 | Week 7 |
| v0.6.0 | 会话持久化，智能提示词 | Week 9 |
| v1.0.0 | 稳定版，生态集成 | Week 10+ |

---

**最后更新**: 2025年
