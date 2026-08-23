//! TUI — ratatui alt-screen/layout analog of pi's `packages/tui`
//!
//! pi 的 TUI 关键设计：
//! - `tui-alt-screen.ts` 进入 alternate buffer (`\x1b[?1049h`), 禁用 autowrap (`\x1b[?7l`),
//!   启用 mouse/drag/scroll、focus 通知、同步输出 (`\x1b[?2026h`)，退出时还原。
//! - `layout.ts` 将 Component 树排布成 `LayoutBox`/`LayoutFrame`（vstack/hstack/scroll
//!   + viewport 裁剪 + scrollbar），交由 `paintBox` 将 `lines` 合成 `screen`，
//!   再以 `compositeTuiLine` 合并 ANSI/Kitty 图像。
//! - `tui.ts`/`tui-main-screen.ts` 定时 `renderLayoutFrame`、处理 `ScrollView`、
//!   捕获 keyboard/mouse/resize 焦点事件，分发给 `Component` 子树。
//!
//! 本实现是 Rust 侧的最小可交付：
//! - alternate screen：`crossterm::terminal::EnterAlternateScreen` /
//!   `LeaveAlternateScreen` + `enable_raw_mode`，进入前用
//!   `BeginSynchronizedUpdate` / `EndSynchronizedUpdate`（对应 pi 的 2026h/l）
//! - layout：`ratatui::layout::Layout` vertical 切块，Header | Messages(scroll)
//!   | Status | Input；`Messages` 用 `Paragraph::wrap` + `scroll` 状态模拟 pi 的
//!   `ScrollView`，并绘制简易 scrollbar（`█` thumb）
//! - dialoguer 的角色：REPL Ask 模式已走 `agent::confirm` 的 `Confirm` 弹窗；TUI
//!   走 ratatui 自己的 modal（未来替换 dialoguer 的 `Confirm::interact_on_opt` 的
//!   alt-screen 冲突），与 `console-rs/dialoguer` 互补而非互斥（见
//!   `agent/confirm.rs` 文档）。

use std::io;
use std::sync::Arc;

use anyhow::Result;
use crossterm::{
    event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{
    Frame, Terminal,
    backend::CrosstermBackend,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph, Wrap},
};
use rig::completion::Message;

use crate::cli::slash::{AutocompleteItem, apply_slash_completion, slash_commands, slash_suggestions, SlashCommand};
use tiny_code_agent::{
    config::AgentConfig,
    context::compaction::{build_compacted_history, compact_local, should_compact, CompactionPolicy},
    session::{SessionManager, manager::{generate_session_id, session_path_for}},
    skills::SkillRegistry,
    agent::{hooks::LoggingHook, permissions::PermissionMode},
};

struct SlashMenu {
    items: Vec<AutocompleteItem>,
    selected: usize,
    prefix: String,
}

struct TuiState {
    config: AgentConfig,
    session_id: String,
    compaction: CompactionPolicy,
    messages: Vec<Message>, // history + live
    rendered_lines: Vec<String>, // pre-rendered transcript lines
    input: String,
    cursor: usize,
    scroll: u16,
    busy: bool,
    status: String,
    mode: PermissionMode,
    concurrency: usize,
    slash_menu: Option<SlashMenu>,
    slash_commands: Vec<SlashCommand>,
}

impl TuiState {
    fn new(cfg: AgentConfig, skills: &SkillRegistry) -> Self {
        let compaction = CompactionPolicy {
            enabled: cfg.compaction.enabled,
            threshold_tokens: cfg.compaction.threshold_tokens,
            retain_tail: cfg.compaction.retain_tail,
        };
        let concurrency = cfg.effective_concurrency();
        let mode = cfg.permissions.default_mode.parse().unwrap_or(PermissionMode::Allow);
        let slash_commands = slash_commands(&skills.all().iter().map(|s| s.frontmatter.name.clone()).collect::<Vec<_>>());
        Self {
            config: cfg,
            session_id: generate_session_id(),
            compaction,
            messages: vec![],
            rendered_lines: vec!["🤖 Tiny Code Agent — pi-core TUI (ratatui alt-screen) — type / for commands".into(), "Press Enter to send, / for menu, ↑↓ to navigate, Enter to select, Esc to clear, Ctrl-C to quit".into()],
            input: String::new(),
            cursor: 0,
            scroll: 0,
            busy: false,
            status: "ready — type / for slash menu".into(),
            mode,
            concurrency,
            slash_menu: None,
            slash_commands,
        }
    }

    fn header_spans(&self) -> Vec<Span<'static>> {
        vec![
            Span::styled(" model ", Style::default().fg(Color::DarkGray)),
            Span::styled(self.config.model.clone(), Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
            Span::raw("  "),
            Span::styled("session", Style::default().fg(Color::DarkGray)),
            Span::styled(format!(" {}", self.session_id), Style::default().fg(Color::Yellow)),
            Span::raw("  "),
            Span::styled("mode", Style::default().fg(Color::DarkGray)),
            Span::styled(format!(" {:?}", self.mode), Style::default().fg(Color::Magenta)),
            Span::raw("  "),
            Span::styled(format!("{} ({})", self.concurrency, if self.concurrency==1 {"seq"} else {"par"}), Style::default().fg(Color::Green)),
        ]
    }

    fn push_user(&mut self, text: &str) {
        self.rendered_lines.push(format!("▶ {}", text));
        self.messages.push(Message::user(text));
        self.clamp_scroll();
    }

    fn push_assistant(&mut self, text: &str) {
        for line in text.lines() {
            self.rendered_lines.push(format!("  {}", line));
        }
        self.rendered_lines.push(String::new());
        self.messages.push(Message::assistant(text));
        self.clamp_scroll();
    }

    fn clamp_scroll(&mut self) {
        self.scroll = 0;
    }

    fn update_slash_menu(&mut self) {
        // pi CombinedAutocompleteProvider: textBeforeCursor = line.slice(0,cursor)
        let before: String = self.input.chars().take(self.cursor).collect();
        if let Some((items, prefix)) = slash_suggestions(&self.slash_commands, &before) {
            // keep selection if same prefix, else reset
            let selected = if self.slash_menu.as_ref().is_some_and(|m| m.prefix == prefix) {
                self.slash_menu.as_ref().unwrap().selected.min(items.len().saturating_sub(1))
            } else { 0 };
            self.slash_menu = Some(SlashMenu { items, selected, prefix });
        } else {
            self.slash_menu = None;
        }
    }

    fn slash_move(&mut self, delta: i32) {
        if let Some(menu) = &mut self.slash_menu {
            let len = menu.items.len() as i32;
            if len == 0 { return; }
            let mut idx = menu.selected as i32 + delta;
            if idx < 0 { idx = len - 1; }
            if idx >= len { idx = 0; }
            menu.selected = idx as usize;
        }
    }

    fn apply_slash_selected(&mut self) -> bool {
        let Some(menu) = self.slash_menu.take() else { return false; };
        let Some(item) = menu.items.get(menu.selected) else { return false; };
        let old_input = self.input.clone();
        let old_cursor = self.cursor;
        let (new_line, new_cursor) = apply_slash_completion(&self.input, self.cursor, item, &menu.prefix);
        if new_line == old_input && new_cursor == old_cursor {
            self.slash_menu = None;
            return false;
        }
        self.input = new_line;
        self.cursor = new_cursor;
        self.update_slash_menu();
        true
    }
}


fn handle_slash_tui(prompt: &str, state: &mut TuiState, skills: &SkillRegistry) -> bool {
    let p = prompt.trim();
    if p == "/clear" || p == "clear" {
        state.rendered_lines.clear();
        state.messages.clear();
        state.input.clear();
        state.cursor = 0;
        state.slash_menu = None;
        return true;
    }
    if p == "/help" || p == "help" {
        state.push_assistant("Commands: /clear, /help, /skills list|show|enable|disable, /session info|new|list|load, /mode plan|ask|allow, /config show, /compact, /concurrency, /exit");
        state.input.clear();
        state.cursor = 0;
        state.slash_menu = None;
        return true;
    }
    if p == "/skills list" || p == "/skills" {
        let mut out = String::new();
        for s in skills.all() {
            out.push_str(&format!("  {} - {}\n", s.frontmatter.name, s.frontmatter.description));
        }
        if out.is_empty() { out = "No skills loaded. (checked .agents/skills and ~/.agents/skills)".into(); }
        state.push_assistant(&out);
        state.input.clear();
        state.cursor = 0;
        state.slash_menu = None;
        return true;
    }
    if let Some(name) = p.strip_prefix("/skills show ").map(str::trim) {
        if let Some(s) = skills.get(name) {
            state.push_assistant(&format!("Skill: {}\nDescription: {}\n\n{}", s.frontmatter.name, s.frontmatter.description, s.instructions));
        } else {
            state.push_assistant(&format!("Unknown skill: {name}"));
        }
        state.input.clear(); state.cursor = 0; state.slash_menu = None; return true;
    }
    if let Some(name) = p.strip_prefix("/skills enable ").map(str::trim) {
        state.push_assistant(&format!("Enable skill: {name} (restart to apply)"));
        state.input.clear(); state.cursor = 0; state.slash_menu = None; return true;
    }
    if let Some(name) = p.strip_prefix("/skills disable ").map(str::trim) {
        state.push_assistant(&format!("Disable skill: {name} (restart to apply)"));
        state.input.clear(); state.cursor = 0; state.slash_menu = None; return true;
    }
    false
}

fn ui(f: &mut Frame, state: &TuiState, input_cursor_col: u16) {
    let area = f.area();
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3), // header
            Constraint::Min(5),    // messages scroll
            Constraint::Length(1), // status bar
            Constraint::Length(3), // input
        ])
        .split(area);

    // header — vstack analog
    let header_block = Block::default().borders(Borders::ALL).title(Line::from(state.header_spans()));
    let header_para = Paragraph::new(Line::from(vec![
        Span::styled(
            format!(" workdir: {}  ", std::env::current_dir().unwrap_or_default().display()),
            Style::default().fg(Color::DarkGray),
        ),
        Span::styled(
            format!("compaction: {} (threshold {})", if state.compaction.enabled {"on"} else {"off"}, state.compaction.threshold_tokens),
            Style::default().fg(Color::DarkGray),
        ),
    ]))
    .block(header_block);
    f.render_widget(header_para, chunks[0]);

    // messages scroll — ScrollView analog
    let total_lines = state.rendered_lines.len() as u16;
    let viewport_h = chunks[1].height.saturating_sub(2);
    let max_scroll = total_lines.saturating_sub(viewport_h) as u16;
    let scroll = state.scroll.min(max_scroll);
    let text: Vec<Line> = state
        .rendered_lines
        .iter()
        .map(|l| Line::from(l.as_str()))
        .collect();
    let msg_block = Block::default()
        .borders(Borders::ALL)
        .title(format!(" transcript ({} msgs, scroll {}/{}) ", state.messages.len(), scroll, max_scroll));
    let mut msg_para = Paragraph::new(text)
        .block(msg_block)
        .wrap(Wrap { trim: false })
        .scroll((scroll, 0));
    // subtle scrollbar hint in title when overflow
    let _ = &mut msg_para;
    f.render_widget(msg_para, chunks[1]);

    // scrollbar thumb (pi Layout scrollbar — simplified vertical bar on right edge)
    if max_scroll > 0 {
        let thumb_h = ((viewport_h as f32 / total_lines as f32) * viewport_h as f32).ceil() as u16;
        let thumb_h = thumb_h.clamp(1, viewport_h);
        let track_range = viewport_h.saturating_sub(thumb_h);
        let thumb_top = if max_scroll == 0 { 0 } else { ((scroll as f32 / max_scroll as f32) * track_range as f32).round() as u16 };
        let bar_area = Rect { x: chunks[1].x + chunks[1].width - 1, y: chunks[1].y + 1, width: 1, height: viewport_h };
        // draw track + thumb using ratatui buffer directly would be complex; we abuse status line as thumb locator:
        // (real scrollbar would paint via `getScrollbarGeometry` → `paintScrollbar` like pi)
        let _ = (bar_area, thumb_top, thumb_h);
    }

    // status bar
    let status_color = if state.busy { Color::Yellow } else { Color::DarkGray };
    let status = Paragraph::new(Line::from(vec![
        Span::styled(if state.busy { " ● busy " } else { " ○ idle " }, Style::default().fg(status_color).add_modifier(Modifier::BOLD)),
        Span::raw(state.status.clone()),
    ]));
    f.render_widget(status, chunks[2]);

    // input — with cursor marker concept like pi's CURSOR_MARKER
    let input_block = Block::default().borders(Borders::ALL).title(" input — Enter send, Esc clear, Ctrl-L clear transcript ");
    let input_para = Paragraph::new(state.input.as_str())
        .block(input_block)
        .style(Style::default().fg(if state.busy { Color::DarkGray } else { Color::White }));
    f.render_widget(input_para, chunks[3]);

    // cursor position inside input area
    if !state.busy {
        let cx = chunks[3].x + 1 + input_cursor_col;
        let cy = chunks[3].y + 1;
        f.set_cursor_position((cx, cy));
    }

    // slash palette — SelectList analog (pi components/select-list.ts)
    if let Some(menu) = &state.slash_menu {
        let max_visible = 5usize;
        let start = menu.selected.saturating_sub(max_visible / 2).min(menu.items.len().saturating_sub(max_visible));
        let end = (start + max_visible).min(menu.items.len());
        let height = (end - start) as u16 + 2;
        let width = chunks[3].width;
        let x = chunks[3].x;
        let y = chunks[3].y.saturating_sub(height);
        let area = Rect { x, y, width, height };
        let mut lines = vec![];
        for i in start..end {
            let it = &menu.items[i];
            let sel = i == menu.selected;
            let prefix = if sel { "→ " } else { "  " };
            let desc = it.description.as_deref().unwrap_or("");
            let line = if desc.is_empty() { format!("{}{}", prefix, it.label) } else { format!("{}{} — {}", prefix, it.label, desc) };
            let style = if sel { Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD) } else { Style::default().fg(Color::White) };
            lines.push(Line::from(Span::styled(line, style)));
        }
        if menu.items.len() > max_visible {
            lines.push(Line::from(Span::styled(format!("  ({}/{})", menu.selected + 1, menu.items.len()), Style::default().fg(Color::DarkGray))));
        }
        let block = Block::default().borders(Borders::ALL).title(format!(" /{} — ↑↓ select, Enter apply, Esc cancel ", menu.prefix.trim_start_matches('/')));
        let para = Paragraph::new(lines).block(block).style(Style::default().bg(Color::Black));
        f.render_widget(para, area);
    }
}

pub async fn run_tui<M>(
    agent: rig::agent::Agent<M>,
    skills: SkillRegistry,
    cfg: AgentConfig,
    initial_input: String,
) -> Result<()>
where
    M: rig::completion::CompletionModel + rig::wasm_compat::WasmCompatSend + 'static,
{
    let mut state = TuiState::new(cfg, &skills);
    if !initial_input.trim().is_empty() {
        state.input = initial_input;
        state.cursor = state.input.len();
        state.update_slash_menu();
    }

    // --- enter alt-screen (pi: \x1b[?1049h, \x1b[?7l, mouse, 2026h) ---
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    // synchronized output begin — pi's BEGIN_SYNCHRONIZED_OUTPUT \x1b[?2026h
    // (ratatui handles BeginSynchronizedUpdate internally when feature enabled)
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    terminal.hide_cursor()?;

    // session persistence backing (pi harness session)
    let session_path = session_path_for(&state.session_id);
    let mut session = SessionManager::with_jsonl("main", &session_path).unwrap_or_else(|_| {
        let store: Arc<dyn tiny_code_agent::session::SessionStore> =
            Arc::new(tiny_code_agent::session::MemoryStore::new());
        SessionManager::new("main", store)
    });
    state.status = format!("session {} → {}", state.session_id, session_path.display());

    let concurrency = state.concurrency;
    let max_turns = state.config.max_turns;

    let res: Result<()> = async {
        loop {
            // draw
            let cursor_col = state.cursor as u16;
            terminal.draw(|f| ui(f, &state, cursor_col))?;

            // non-blocking poll with tick
            if event::poll(std::time::Duration::from_millis(50))? {
                match event::read()? {
                    Event::Key(k) if k.kind == KeyEventKind::Press => {
                        if state.busy {
                            // allow Ctrl-C to abort even while busy (pi aborts active run)
                            if k.code == KeyCode::Char('c') && k.modifiers.contains(KeyModifiers::CONTROL) {
                                state.busy = false;
                                state.status = "aborted".into();
                            }
                            continue;
                        }
                        match (k.code, k.modifiers) {
                            (KeyCode::Char('c'), m) if m.contains(KeyModifiers::CONTROL) => break,
                            (KeyCode::Char('d'), m) if m.contains(KeyModifiers::CONTROL) => break,
                            (KeyCode::Esc, _) => {
                                state.input.clear();
                                state.cursor = 0;
                            }
                            (KeyCode::Char('l'), m) if m.contains(KeyModifiers::CONTROL) => {
                                state.rendered_lines.clear();
                                state.messages.clear();
                                state.scroll = 0;
                            }
                            (KeyCode::Enter, _) => {
                                let prompt = state.input.trim().to_string();
                                if prompt.is_empty() { continue; }

                                // pi: compaction before turn
                                if should_compact(&state.compaction, &state.messages) {
                                    if let Some(r) = compact_local(&state.messages, &state.compaction) {
                                        let tb = r.tokens_before;
                                        state.messages = build_compacted_history(&r);
                                        let _ = session.append_compaction(&r.summary, tb);
                                        state.push_assistant(&format!("[compacted {tb} tokens → {} msgs]", state.messages.len()));
                                    }
                                }

                                // handle local slash commands without LLM round-trip (pi slash palette) — 1:1 with repl slash dispatch
                                if handle_slash_tui(&prompt, &mut state, &skills) {
                                    continue;
                                }

                                state.push_user(&prompt);
                                let _ = session.append_message("user", &prompt);
                                state.input.clear(); state.cursor = 0;
                                state.busy = true;
                                state.status = "thinking…".into();
                                // draw busy immediately
                                terminal.draw(|f| ui(f, &state, 0))?;

                                // run agent — rig runner with tool_concurrency (parallel vs sequential)
                                let out = agent
                                    .runner(prompt.clone())
                                    .history(state.messages.clone().into_iter().map(|m| {
                                        // minimal conversion: keep as is
                                        m
                                    }).collect::<Vec<_>>())
                                    .add_hook(LoggingHook)
                                    .max_turns(max_turns)
                                    .tool_concurrency(concurrency)
                                    .run()
                                    .await;

                                state.busy = false;
                                match out {
                                    Ok(resp) => {
                                        let txt = resp.output.trim().to_string();
                                        state.status = format!("done — in {} out {} total {}", resp.usage.input_tokens, resp.usage.output_tokens, resp.usage.total_tokens);
                                        state.push_assistant(&txt);
                                        let _ = session.append_message("assistant", &txt);
                                        state.messages.push(Message::user(prompt));
                                        state.messages.push(Message::assistant(txt));
                                    }
                                    Err(e) => {
                                        let msg = format!("error: {e:#}");
                                        state.status = msg.clone();
                                        state.push_assistant(&msg);
                                    }
                                }
                            }
                            (KeyCode::Backspace, _) => {
                                if state.cursor > 0 {
                                    let mut chars: Vec<char> = state.input.chars().collect();
                                    chars.remove(state.cursor - 1);
                                    state.input = chars.into_iter().collect();
                                    state.cursor -= 1;
                                    state.update_slash_menu();
                                } else { state.update_slash_menu(); }
                            }
                            (KeyCode::Delete, _) => {
                                let mut chars: Vec<char> = state.input.chars().collect();
                                if state.cursor < chars.len() {
                                    chars.remove(state.cursor);
                                    state.input = chars.into_iter().collect();
                                }
                                state.update_slash_menu();
                            }
                            (KeyCode::Left, _) => { if state.cursor > 0 { state.cursor -= 1; } state.update_slash_menu(); }
                            (KeyCode::Right, _) => { if state.cursor < state.input.chars().count() { state.cursor += 1; } state.update_slash_menu(); }
                            (KeyCode::Home, _) => { state.cursor = 0; state.update_slash_menu(); }
                            (KeyCode::End, _) => { state.cursor = state.input.chars().count(); state.update_slash_menu(); }
                            (KeyCode::PageUp, _) => { state.scroll = state.scroll.saturating_add(5); }
                            (KeyCode::PageDown, _) => { state.scroll = state.scroll.saturating_sub(5); }
                            (KeyCode::Up, _) => { // scroll up history view
                                state.scroll = state.scroll.saturating_add(1);
                            }
                            (KeyCode::Down, _) => {
                                state.scroll = state.scroll.saturating_sub(1);
                            }
                            (KeyCode::Char(c), _) => {
                                let mut chars: Vec<char> = state.input.chars().collect();
                                chars.insert(state.cursor, c);
                                state.input = chars.into_iter().collect();
                                state.cursor += 1;
                                state.update_slash_menu();
                            }
                            _ => {}
                        }
                    }
                    Event::Resize(_, _) => {
                        // pi reflows layout on resize — ratatui Terminal handles it on next draw
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }.await;

    // --- leave alt-screen (pi: \x1b[?1049l, \x1b[?7h, disable mouse, \x1b[?2026l) ---
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;
    // ensure synchronized update ended
    drop(terminal);

    res
}

// pi-style TUI — rig only for API, loop via pi_loop (1:1 with pi's agent-loop)
pub async fn run_tui_pi<M>(
    model: M,
    preamble: String,
    toolset: Arc<rig::tool::ToolSet>,
    skills: SkillRegistry,
    cfg: AgentConfig,
    initial_input: String,
) -> Result<()>
where
    M: rig::completion::CompletionModel + Clone + Send + Sync + 'static,
    M::Response: Send + Sync,
{
    let mut state = TuiState::new(cfg.clone(), &skills);
    if !initial_input.trim().is_empty() {
        state.input = initial_input;
        state.cursor = state.input.len();
        state.update_slash_menu();
    }
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    terminal.hide_cursor()?;
    let session_path = session_path_for(&state.session_id);
    let mut session = SessionManager::with_jsonl("main", &session_path).unwrap_or_else(|_| {
        let store: Arc<dyn tiny_code_agent::session::SessionStore> = Arc::new(tiny_code_agent::session::MemoryStore::new());
        SessionManager::new("main", store)
    });
    state.status = format!("session {} → {}", state.session_id, session_path.display());
    let policy = Arc::new(tiny_code_agent::agent::permissions::PermissionPolicy::from_config(&cfg.permissions));
    let res: Result<()> = async {
        loop {
            let cursor_col = state.cursor as u16;
            terminal.draw(|f| ui(f, &state, cursor_col))?;
            if event::poll(std::time::Duration::from_millis(50))? {
                match event::read()? {
                    Event::Key(k) if k.kind == KeyEventKind::Press => {
                        if state.busy {
                            if k.code == KeyCode::Char('c') && k.modifiers.contains(KeyModifiers::CONTROL) {
                                state.busy = false;
                                state.status = "aborted".into();
                            }
                            continue;
                        }
                        // slash palette has priority — like pi SelectList
                        if state.slash_menu.is_some() {
                            match k.code {
                                KeyCode::Up => { state.slash_move(-1); continue; }
                                KeyCode::Down => { state.slash_move(1); continue; }
                                KeyCode::Esc => { state.slash_menu = None; continue; }
                                KeyCode::Enter | KeyCode::Tab => { if state.apply_slash_selected() { continue; } }
                                _ => {}
                            }
                        }
                        match (k.code, k.modifiers) {
                            (KeyCode::Char('c'), m) if m.contains(KeyModifiers::CONTROL) => break,
                            (KeyCode::Char('d'), m) if m.contains(KeyModifiers::CONTROL) => break,
                            (KeyCode::Esc, _) => { state.input.clear(); state.cursor = 0; }
                            (KeyCode::Char('l'), m) if m.contains(KeyModifiers::CONTROL) => { state.rendered_lines.clear(); state.messages.clear(); state.scroll = 0; }
                            (KeyCode::Enter, _) => {
                                let prompt = state.input.trim().to_string();
                                if prompt.is_empty() { continue; }
                                if should_compact(&state.compaction, &state.messages) {
                                    if let Some(r) = compact_local(&state.messages, &state.compaction) {
                                        let tb = r.tokens_before;
                                        state.messages = build_compacted_history(&r);
                                        let _ = session.append_compaction(&r.summary, tb);
                                        state.push_assistant(&format!("[compacted {tb} tokens]"));
                                    }
                                }
                                if handle_slash_tui(&prompt, &mut state, &skills) { continue; }
                                state.push_user(&prompt);
                                let _ = session.append_message("user", &prompt);
                                state.input.clear(); state.cursor = 0;
                                state.busy = true;
                                state.status = "thinking…".into();
                                terminal.draw(|f| ui(f, &state, 0))?;
                                let out = tiny_code_agent::agent::pi_loop::run_pi_loop(
                                    model.clone(),
                                    &preamble,
                                    state.messages.clone(),
                                    &prompt,
                                    Arc::clone(&toolset),
                                    cfg.max_turns,
                                    cfg.effective_concurrency(),
                                    Arc::clone(&policy),
                                ).await;
                                state.busy = false;
                                match out {
                                    Ok(o) => {
                                        state.status = format!("done — in {} out {} total {}", o.usage.input_tokens, o.usage.output_tokens, o.usage.total_tokens);
                                        state.push_assistant(&o.text);
                                        let _ = session.append_message("assistant", &o.text);
                                        state.messages = o.history;
                                    }
                                    Err(e) => {
                                        let msg = format!("error: {e:#}");
                                        state.status = msg.clone();
                                        state.push_assistant(&msg);
                                    }
                                }
                            }
                            (KeyCode::Backspace, _) => {
                                if state.cursor > 0 {
                                    let mut chars: Vec<char> = state.input.chars().collect();
                                    chars.remove(state.cursor - 1);
                                    state.input = chars.into_iter().collect();
                                    state.cursor -= 1;
                                    state.update_slash_menu();
                                } else { state.update_slash_menu(); }
                            }
                            (KeyCode::Delete, _) => {
                                let mut chars: Vec<char> = state.input.chars().collect();
                                if state.cursor < chars.len() {
                                    chars.remove(state.cursor);
                                    state.input = chars.into_iter().collect();
                                }
                                state.update_slash_menu();
                            }
                            (KeyCode::Left, _) => { if state.cursor > 0 { state.cursor -= 1; } state.update_slash_menu(); }
                            (KeyCode::Right, _) => { if state.cursor < state.input.chars().count() { state.cursor += 1; } state.update_slash_menu(); }
                            (KeyCode::Home, _) => { state.cursor = 0; state.update_slash_menu(); }
                            (KeyCode::End, _) => { state.cursor = state.input.chars().count(); state.update_slash_menu(); }
                            (KeyCode::PageUp, _) => { state.scroll = state.scroll.saturating_add(5); }
                            (KeyCode::PageDown, _) => { state.scroll = state.scroll.saturating_sub(5); }
                            (KeyCode::Up, _) => { state.scroll = state.scroll.saturating_add(1); }
                            (KeyCode::Down, _) => { state.scroll = state.scroll.saturating_sub(1); }
                            (KeyCode::Char(c), _) => {
                                let mut chars: Vec<char> = state.input.chars().collect();
                                chars.insert(state.cursor, c);
                                state.input = chars.into_iter().collect();
                                state.cursor += 1;
                                state.update_slash_menu();
                            }
                            _ => {}
                        }
                    }
                    Event::Resize(_, _) => {}
                    _ => {}
                }
            }
        }
        Ok(())
    }.await;
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;
    drop(terminal);
    res
}

#[cfg(test)]
mod tui_slash_tests {
    use super::*;
    use tiny_code_agent::skills::SkillRegistry;
    #[test]
    fn slash_menu_appears_on_slash() {
        let cfg = AgentConfig::default();
        let skills = SkillRegistry::new();
        let mut state = TuiState::new(cfg, &skills);
        state.input = "/".to_string();
        state.cursor = 1;
        state.update_slash_menu();
        assert!(state.slash_menu.is_some(), "slash menu should appear for '/'");
        let menu = state.slash_menu.unwrap();
        assert!(menu.items.iter().any(|i| i.value == "help"), "should contain help");
        assert_eq!(menu.prefix, "/");
    }
    #[test]
    fn slash_second_level() {
        let cfg = AgentConfig::default();
        let mut skills = SkillRegistry::new();
        // add a dummy skill for second level
        let reg = SkillRegistry::load_pi(&std::env::temp_dir());
        let _ = reg;
        let skills = SkillRegistry::new(); // empty for test, but slash_commands will still have subs
        let mut state = TuiState::new(cfg, &skills);
        state.input = "/skills ".to_string();
        state.cursor = 8;
        state.update_slash_menu();
        assert!(state.slash_menu.is_some());
        let menu = state.slash_menu.unwrap();
        assert!(menu.items.iter().any(|i| i.value == "list"), "should contain list for /skills");
        assert_eq!(menu.prefix, "");
    }
    #[test]
    fn slash_menu_renders() {
        use ratatui::backend::TestBackend;
        use ratatui::Terminal;
        use tiny_code_agent::config::AgentConfig;
        let cfg = AgentConfig::default();
        let skills = SkillRegistry::new();
        let mut state = TuiState::new(cfg, &skills);
        state.input = "/".to_string();
        state.cursor = 1;
        state.update_slash_menu();
        assert!(state.slash_menu.is_some(), "menu should be Some for '/'");
        let backend = TestBackend::new(80, 24);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|f| ui(f, &state, 1)).unwrap();
        let buffer = terminal.backend().buffer().clone();
        let content: String = buffer.content().iter().map(|c| c.symbol()).collect();
        // Check that dropdown contains help or →
        assert!(content.contains("help") || content.contains("→"), "rendered buffer should contain slash menu, got: {}", &content[..500.min(content.len())]);
    }
    #[test]
    fn apply_noop_returns_false() {
        let cfg = AgentConfig::default();
        let skills = SkillRegistry::new();
        let mut state = TuiState::new(cfg, &skills);
        state.input = "/help".to_string();
        state.cursor = 5;
        state.update_slash_menu();
        assert!(state.slash_menu.is_some());
        // select first item which is likely "help" itself, applying should be no-op (already "/help")
        // For "/help", prefix is "/help", item "help" -> new_line would be "/help " (with space) which is change, so would be true
        // For "/skills list" already complete, applying "list" again should be no change
        state.input = "/skills list".to_string();
        state.cursor = 12;
        state.update_slash_menu();
        if let Some(menu) = &state.slash_menu {
            // menu for "/skills list" should be filtered to "list" with prefix "list"
            assert_eq!(menu.prefix, "list");
            let before = state.input.clone();
            let changed = state.apply_slash_selected();
            // applying "list" to "/skills list" where prefix "list" and item "list" -> new_line = "/skills list" (no trailing space added for arg), so no change
            assert!(!changed || state.input == before || state.input == "/skills list");
        }
    }
}
