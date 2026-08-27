//! Interactive confirmation for Ask/Plan modes — dialoguer-based.
//!
//! pi 的 `plan`/`ask` 模式需要在工具执行前向用户求证。
//! - 在 REPL（raw 终端）下用 `dialoguer::Confirm` 是最贴近 `pi` 权限交互的轻量方案，
//!   比手写 `read_line` 更稳：支持主题、默认值、Ctrl-C 处理，且 `console` 穿透了
//!   `crossterm` 的 raw-mode 细节。
//! - 在 TUI（ratatui alt-screen）下则不能直接用 dialoguer（会破坏 alt-screen 缓冲），
//!   此时应走 TUI 自己的 modal 弹窗；本模块仅服务 REPL/CLI 路径。

use console::Term;
use dialoguer::{Confirm, theme::ColorfulTheme};

/// Ask for confirmation via dialoguer if stdin/stdout is a tty, else auto-deny.
///
/// Returns `true` if the user confirmed, `false` otherwise (deny).
pub fn confirm_blocking(prompt: &str) -> bool {
    if !is_interactive() {
        eprintln!("policy? {prompt} — non-interactive, auto-deny");
        return false;
    }
    match Confirm::with_theme(&ColorfulTheme::default())
        .with_prompt(prompt)
        .default(false)
        .interact_on_opt(&Term::stderr())
    {
        Ok(Some(true)) => true,
        Ok(Some(false)) => false,
        Ok(None) => {
            // Esc / Ctrl-C
            eprintln!("policy? dismissed → deny");
            false
        }
        Err(e) => {
            eprintln!("policy? dialoguer error: {e} → deny");
            false
        }
    }
}

/// Whether we are in an interactive terminal.
pub fn is_interactive() -> bool {
    // `console::Term` checks `is_term` internally; fall back to `atty` via term check.
    Term::stdout().is_term() && Term::stderr().is_term()
}
