# Tiny Code Agent

A powerful AI coding agent built with Rust that helps you automate programming tasks, inspect code, run tests, and manage files directly from your terminal.

![Rust](https://img.shields.io/badge/Rust-1.70+-orange)
![License](https://img.shields.io/badge/License-MIT-blue)

## ✨ Features

### Core Tools
- **bash** - Execute shell commands with safety checks
- **read_file** - Read file contents with optional line limiting
- **write_file** - Write or overwrite files, automatically creating parent directories
- **edit_file** - Precisely replace text in files (first occurrence or all)
- **delete_file** - Safely delete files
- **list_files** - List directory contents, optionally recursively
- **search_files** - Search for text patterns across files

### Safety & Security
- ✅ Path traversal protection (can't escape workspace)
- ✅ Dangerous command blocking (e.g., `rm -rf /`, `sudo`)
- ✅ Output truncation (prevents excessive token usage)
- ✅ File existence validation before operations

### Modes
- **REPL Mode** - Interactive chat with the agent
- **CLI Mode** - Single command execution

## 🚀 Quick Start

### Prerequisites

1. **Rust** (1.70 or later)
   ```bash
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
   ```

2. **OpenAI API Key**
   - Get your API key from [OpenAI Platform](https://platform.openai.com/api-keys)
   - Requires GPT-4 or GPT-4o for best results

### Installation

```bash
# Clone the repository
git clone https://github.com/zuisong/tiny-code-agent.git
cd tiny-code-agent

# Copy environment template
cp .env.example .env

# Edit .env and add your OPENAI_API_KEY
nano .env  # or use your preferred editor
```

### Configuration (.env)

```bash
# Required
OPENAI_API_KEY=sk-your-api-key-here

# Optional - Use custom OpenAI-compatible API
OPENAI_BASE_URL=https://api.openai.com/v1

# Optional - Model selection (default: gpt-4o)
MODEL_NAME=gpt-4o

# Optional - Max output tokens (default: 16000)
MAX_OUTPUT_TOKENS=16000
```

### Running the Agent

```bash
# Build and run in REPL mode (interactive)
./run_agent.sh

# Or build manually
cargo build --release
./target/release/tiny-code-agent

# Run a single command
./run_agent.sh "List all Rust files in the project"
./run_agent.sh "Run tests and show me the results"
```

## 📖 Usage Examples

### Interactive Mode (REPL)

```bash
$ ./run_agent.sh
🚀 Starting Tiny Code Agent...
   Workspace: /path/to/project
   Model: gpt-4o

Type your prompt or use .exit to quit
--------------------------------------------------

You> List all files in the src directory

Agent> I'll list the files in the src directory.

[tool call] list_files {"path":"src"}

[tool result] main.rs

The src directory contains:
- main.rs

You> Read the main.rs file

Agent> [tool call] read_file {"path":"src/main.rs","limit":50}

[tool result shows first 50 lines...]

You> .exit
```

### Command Line Mode

```bash
# Read and analyze a file
./run_agent.sh "Read src/main.rs and suggest improvements"

# Run tests
./run_agent.sh "Run cargo test and show me which tests failed"

# Create a new file
./run_agent.sh "Create a new test file for the user module"

# Refactor code
./run_agent.sh "Refactor the main.rs file to use better error handling"

# Search for patterns
./run_agent.sh "Search for all TODO comments in the codebase"
```

## 🛡️ Safety Features

### Path Traversal Protection
The agent prevents accessing files outside the workspace:
```bash
# These will be blocked:
read_file "../../etc/passwd"
read_file "/etc/passwd"
read_file "../secrets.txt"
```

### Dangerous Command Blocking
Potentially destructive commands are blocked:
```bash
# These commands will be rejected:
rm -rf /
sudo rm -rf
shutdown -h now
mkfs /dev/sda1
```

### Output Truncation
Large outputs are automatically truncated to prevent excessive token usage:
- Bash output: limited to ~16KB
- File reads: limited to 400 lines (configurable)

## 🔧 Development

### Build

```bash
# Debug build
cargo build

# Release build (optimized)
cargo build --release
```

### Test

```bash
# Run all tests
cargo test

# Run tests with output
cargo test -- --nocapture

# Run specific test
cargo test test_read_file_with_offset_and_limit
```

### Lint

```bash
# Check for warnings
cargo clippy

# Format code
cargo fmt
```

## 📁 Project Structure

```
tiny-code-agent/
├── src/
│   └── main.rs              # Main agent implementation
├── tests/
│   ├── integration_tests.rs # Integration tests
│   └── test_file_operations.rs # File operation tests
├── .env.example             # Environment template
├── .env                     # Your configuration (not in git)
├── Cargo.toml               # Rust dependencies
├── run_agent.sh             # Launch script
├── README.md                # This file
└── AGENT_INSTRUCTIONS.md    # Agent evolution instructions
```

## 🔬 Tool Reference

### bash
Run shell commands with safety checks.

**Parameters:**
- `command` (string, required): Shell command to execute

**Example:**
```json
{"command": "cargo test -- --nocapture"}
```

### read_file
Read file contents from the workspace.

**Parameters:**
- `path` (string, required): Relative path to file
- `limit` (integer, optional): Maximum number of lines (default: 400)

**Example:**
```json
{"path": "src/main.rs", "limit": 100}
```

### write_file
Write or overwrite a file, creating parent directories as needed.

**Parameters:**
- `path` (string, required): Relative path to file
- `content` (string, required): Complete file contents

**Example:**
```json
{"path": "src/utils.rs", "content": "pub fn helper() {...}"}
```

### edit_file
Replace the first exact occurrence of text in a file.

**Parameters:**
- `path` (string, required): Relative path to file
- `old_text` (string, required): Exact text to replace
- `new_text` (string, required): Replacement text

**Example:**
```json
{"path": "src/main.rs", "old_text": "let x = 1;", "new_text": "let x = 42;"}
```

### delete_file
Delete a file from the workspace (use with caution).

**Parameters:**
- `path` (string, required): Relative path to file

**Example:**
```json
{"path": "src/old_file.rs"}
```

### list_files
List files and directories in the workspace.

**Parameters:**
- `path` (string, optional): Relative path (default: current directory)
- `recursive` (boolean, optional): List recursively (default: false)

**Example:**
```json
{"path": "src", "recursive": true}
```

### search_files
Search for a text pattern in files within the workspace.

**Parameters:**
- `pattern` (string, required): The text pattern to search for
- `path` (string, optional): Relative path to search (default: current directory)
- `recursive` (boolean, optional): Search recursively (default: false)

**Example:**
```json
{"pattern": "TODO", "path": "src", "recursive": true}
```

## 🔍 Troubleshooting

### "OPENAI_API_KEY not set"
Make sure you've created a `.env` file with your API key:
```bash
cp .env.example .env
# Edit .env and add: OPENAI_API_KEY=sk-...
```

### "blocked dangerous command"
Some commands are blocked for safety. Use `bash` for non-destructive tasks like:
- `cargo check`, `cargo test`, `cargo build`
- `ls`, `cat`, `grep`
- File operations through the dedicated tools

### Agent stops responding or times out
1. Check your internet connection
2. Verify your API key is valid
3. Check OpenAI API status
4. Try reducing the complexity of your request

### Out of memory errors
Large files can cause issues. Use `read_file` with a `limit` parameter:
```bash
# Read first 100 lines instead of entire file
read_file {"path": "large_file.log", "limit": 100}
```

## 🤝 Contributing

Contributions are welcome! Here's how to help:

1. Fork the repository
2. Create a feature branch: `git checkout -b my-feature`
3. Make your changes and test: `cargo test`
4. Commit: `git commit -am "Add my feature"`
5. Push: `git push origin my-feature`
6. Open a Pull Request

## 📝 License

This project is licensed under the MIT License - see the LICENSE file for details.

## 🙏 Acknowledgments

- Built with [Rust](https://www.rust-lang.org/)
- Uses [rig](https://github.com/zuisong/rig) for AI agent framework
- Powered by [OpenAI](https://openai.com/)

## 📚 Additional Resources

- [OpenAI API Documentation](https://platform.openai.com/docs)
- [Rust Book](https://doc.rust-lang.org/book/)
- [rig Documentation](https://github.com/zuisong/rig)

---

**Made with ❤️ by the open source community**