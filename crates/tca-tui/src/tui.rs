use std::env;
use std::io::IsTerminal;
use std::sync::Arc;

use anyhow::Result;
use crossterm::{
    event::{self, Event, KeyCode, KeyEventKind},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use futures::future::BoxFuture;
use ratatui::{
    Terminal,
    backend::CrosstermBackend,
    layout::{Constraint, Direction, Layout},
    style::{Color, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph, Wrap},
};
use rig::client::{CompletionClient, ProviderClient};
use tokio::sync::Mutex;

use pi_tui::components::editor::{Editor, EditorOptions, EditorTheme};
use tca_harness::skills::SkillRegistry;

use crate::queue::PromptQueue;

pub type PromptHandler = Arc<dyn Fn(String) -> BoxFuture<'static, String> + Send + Sync>;

/// Pi-like TUI: uses pi_tui::Editor for input (cloned from pi-oxidized) and delegates prompts to agent-core
pub async fn run_tui_pi(
    preamble: String,
    toolset: Vec<tca_agent_core::types::AgentTool>,
    skills: SkillRegistry,
    cfg_model: String,
    initial_prompt: String,
) -> Result<()> {
    if !std::io::stdout().is_terminal() {
        eprintln!(
            "TUI: preamble len {}, tools {}, skills {}, prompt '{}'",
            preamble.len(),
            toolset.len(),
            skills.all().len(),
            initial_prompt
        );
        eprintln!("TUI stub: not a TTY, would launch ratatui alt-screen (pi-tui, cfg model {})", cfg_model);
        return Ok(());
    }

    enable_raw_mode()?;
    let mut stdout = std::io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    // pi-tui Editor for unicode-correct input (handles CJK, graphemes, paste)
    let mut editor = Editor::new(&EditorTheme::default(), &EditorOptions::default());
    let queue_shared: Arc<std::sync::Mutex<PromptQueue>> = Arc::new(std::sync::Mutex::new(PromptQueue::new()));
    // Wire Editor submit (Enter) → queue; Enter is consumed by Editor as "tui.input.submit" and
    // calls on_submit, not returned as Ignored — previous run_loop checked Ignored+Enter and never fired.
    {
        let q = Arc::clone(&queue_shared);
        editor.on_submit = Some(Box::new(move |text: String| {
            let trimmed = text.trim().to_string();
            if !trimmed.is_empty() {
                if let Ok(mut qq) = q.lock() {
                    qq.push(trimmed);
                }
            }
        }));
    }
    if !initial_prompt.is_empty() {
        // Keep initial prompt visible; actual text is enqueued via on_submit, here we enqueue directly
        for ch in initial_prompt.chars() {
            // no-op, editor text is set via paste below if needed
        }
    }
    let mut messages: Vec<String> = vec![
        format!("🤖 Tiny Code Agent — pi-tui (tools: {}, preamble: {})", toolset.len(), preamble.len()),
        "Press Enter to send, Ctrl-C to quit, /help for commands".into(),
    ];
    if !initial_prompt.is_empty() {
        messages.push(format!("> {}", initial_prompt));
        if let Ok(mut qq) = queue_shared.lock() {
            qq.push(initial_prompt.clone());
        }
    }

    let handler = build_agent_handler(preamble.clone(), toolset.clone(), cfg_model.clone()).await;

    let res = run_loop_pi_shared(&mut terminal, &mut editor, Arc::clone(&queue_shared), &mut messages, &handler).await;

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;
    res
}

async fn run_loop_pi<B: ratatui::backend::Backend>(
    terminal: &mut Terminal<B>,
    editor: &mut Editor,
    queue: &mut PromptQueue,
    messages: &mut Vec<String>,
    handler: &PromptHandler,
) -> Result<()>
{
    use pi_tui::component::{Component, EventResult, UiEvent};

    loop {
        terminal
            .draw(|f| draw_ui_pi(f, editor, messages))
            .map_err(|e| anyhow::anyhow!("draw failed: {e:?}"))?;

        if event::poll(std::time::Duration::from_millis(100))? {
            if let Event::Key(key) = event::read()? {
                if key.kind != KeyEventKind::Press {
                    continue;
                }
                if key.code == KeyCode::Char('c') && key.modifiers.contains(crossterm::event::KeyModifiers::CONTROL) {
                    break;
                }
                let ui_event = UiEvent::Key(key);
                let result = editor.handle_event(&ui_event);

                // If editor consumed the event, continue (it handles Char, Backspace, etc. internally)
                // If editor returned Ignored, it means the key was not handled (e.g., Enter)
                match result {
                    EventResult::Ignored => {
                        if key.code == KeyCode::Enter {
                            let text = editor_text(editor);
                            let trimmed = text.trim().to_string();
                            if !trimmed.is_empty() {
                                queue.push(trimmed.clone());
                                if let Some(popped) = queue.pop() {
                                    messages.push(format!("> {}", popped));
                                    if popped == "/help" {
                                        messages.push("Commands: /help, /skills, /clear, /tools".into());
                                    } else if popped == "/clear" {
                                        messages.clear();
                                    } else if popped == "/tools" {
                                        messages.push("Tools: (via agent-core)".into());
                                    } else if popped.starts_with('/') {
                                        messages.push(format!("Unknown slash: {}", popped));
                                    } else {
                                        messages.push("🤖 思考中...".to_string());
                                        let _ = terminal.draw(|f| draw_ui_pi(f, editor, messages));
                                        let reply = handler(popped.clone()).await;
                                        messages.pop();
                                        messages.push(format!("🤖 {}", reply));
                                    }
                                    if messages.len() > 200 {
                                        messages.drain(0..messages.len() - 200);
                                    }
                                }
                            }
                            // Clear editor after submit
                            clear_editor(editor);
                        } else if key.code == KeyCode::Esc {
                            clear_editor(editor);
                        }
                    }
                    _ => {
                        // Editor handled the key (typing, navigation), just continue to next draw
                    }
                }
            }
        }
    }
    Ok(())
}

async fn run_loop_pi_shared<B: ratatui::backend::Backend>(
    terminal: &mut Terminal<B>,
    editor: &mut Editor,
    queue: Arc<std::sync::Mutex<PromptQueue>>,
    messages: &mut Vec<String>,
    handler: &PromptHandler,
) -> Result<()> {
    use pi_tui::component::{Component, UiEvent};

    loop {
        terminal
            .draw(|f| draw_ui_pi(f, editor, messages))
            .map_err(|e| anyhow::anyhow!("draw failed: {e:?}"))?;

        // Poll input with timeout so we can also drain the on_submit queue when no key is pressed
        let has_event = event::poll(std::time::Duration::from_millis(100))?;
        if has_event {
            if let Event::Key(key) = event::read()? {
                if key.kind != KeyEventKind::Press {
                    // still drain queue below
                } else if key.code == KeyCode::Char('c') && key.modifiers.contains(crossterm::event::KeyModifiers::CONTROL) {
                    break;
                } else if key.code == KeyCode::Esc {
                    clear_editor(editor);
                } else {
                    let ui_event = UiEvent::Key(key);
                    // Editor handles Enter as "tui.input.submit" → on_submit → queue.push, returns Render
                    let _ = editor.handle_event(&ui_event);
                }
            }
        }

        // Drain on_submit queue (Enter → submit_value → on_submit)
        let pending = {
            if let Ok(mut qq) = queue.lock() {
                qq.pop()
            } else {
                None
            }
        };
        if let Some(popped) = pending {
            messages.push(format!("> {}", popped));
            if popped == "/help" {
                messages.push("Commands: /help, /skills, /clear, /tools".into());
            } else if popped == "/clear" {
                messages.clear();
            } else if popped == "/tools" {
                messages.push("Tools: (via agent-core)".into());
            } else if popped.starts_with('/') {
                messages.push(format!("Unknown slash: {}", popped));
            } else {
                messages.push("🤖 思考中...".to_string());
                let _ = terminal.draw(|f| draw_ui_pi(f, editor, messages));
                let reply = handler(popped.clone()).await;
                messages.pop();
                messages.push(format!("🤖 {}", reply));
            }
            if messages.len() > 200 {
                messages.drain(0..messages.len() - 200);
            }
        }
    }
    Ok(())
}

fn editor_text(editor: &Editor) -> String {
    editor.get_text()
}

fn clear_editor(editor: &mut Editor) {
    editor.set_text("");
}

fn draw_ui_pi(f: &mut ratatui::Frame, editor: &Editor, messages: &[String]) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(5), Constraint::Length(3)])
        .split(f.area());

    let header = Paragraph::new(Line::from(vec![
        Span::styled(" Tiny Code Agent — pi-tui ", Style::default().fg(Color::Cyan)),
        Span::raw("— pi-oxidized clone, agent-core delegated"),
    ]))
    .block(Block::default().borders(Borders::ALL));
    f.render_widget(header, chunks[0]);

    let text: Vec<Line> = messages.iter().map(|m| Line::from(m.as_str())).collect();
    let messages_widget = Paragraph::new(text)
        .block(Block::default().borders(Borders::ALL).title("Messages (pi-tui)"))
        .wrap(Wrap { trim: false });
    f.render_widget(messages_widget, chunks[1]);

    let input_text = editor.get_text();
    let input_line = Line::from(vec![Span::raw("> "), Span::raw(input_text)]);
    let input_widget = Paragraph::new(input_line)
        .block(Block::default().borders(Borders::ALL).title("Input (Enter to send, pi_tui)"))
        .style(Style::default().fg(Color::Yellow));
    f.render_widget(input_widget, chunks[2]);

    // Set cursor position based on editor's cursor (approximate)
    let (cursor_line, cursor_col) = editor.get_cursor();
    // For simplicity, place cursor at end of input line (pi_tui Editor handles grapheme correctly)
    let input_area = chunks[2];
    let cursor_x = input_area.x + 2 + cursor_col as u16;
    let cursor_y = input_area.y + 1 + cursor_line as u16;
    let cx = cursor_x.min(input_area.x + input_area.width - 1);
    let cy = cursor_y.min(input_area.y + input_area.height - 1);
    f.set_cursor_position((cx, cy));
}

pub async fn run_tui() -> Result<()> {
    if !std::io::stdout().is_terminal() {
        eprintln!("TUI: not a TTY, would launch pi-tui alt-screen");
        return Ok(());
    }
    // Simple pi-tui demo without agent
    enable_raw_mode()?;
    let mut stdout = std::io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    let mut editor = Editor::new(&EditorTheme::default(), &EditorOptions::default());
    let mut queue = PromptQueue::new();
    let mut messages = vec!["pi-tui demo — no agent".into()];
    let handler: PromptHandler = Arc::new(|prompt: String| {
        Box::pin(async move { format!("echo: {prompt} (no agent)") }) as BoxFuture<'static, String>
    });
    let res = run_loop_pi(&mut terminal, &mut editor, &mut queue, &mut messages, &handler).await;
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;
    res
}

async fn build_agent_handler(
    preamble: String,
    toolset: Vec<tca_agent_core::types::AgentTool>,
    cfg_model: String,
) -> PromptHandler {
    let has_key = std::env::var("OPENAI_API_KEY")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false)
        || std::env::var("OPENAI_KEY")
            .map(|v| !v.trim().is_empty())
            .unwrap_or(false);

    if !has_key {
        return Arc::new(move |prompt: String| {
            Box::pin(async move {
                if prompt.contains("你好") || prompt.to_lowercase().contains("hello") {
                    format!("你好！我是 Tiny Code Agent (pi-tui) 👋\n收到：{prompt}\n⚠️ 未检测到 OPENAI_API_KEY，当前为本地回显。")
                } else {
                    format!("🤖 收到：{prompt}\n⚠️ 未检测到 OPENAI_API_KEY，当前为本地回显。")
                }
            }) as BoxFuture<'static, String>
        });
    }

    let model_id = {
        let m = cfg_model.trim();
        if m.is_empty() || m == "hy3" {
            std::env::var("MODEL_NAME").ok().filter(|v| !v.trim().is_empty()).unwrap_or_else(|| "gpt-4o-mini".to_string())
        } else {
            m.to_string()
        }
    };

    let model_id_for_handler = model_id.clone();
    match create_agent(preamble, toolset, model_id).await {
        Ok(agent) => {
            let agent = Arc::new(Mutex::new(agent));
            Arc::new(move |prompt: String| {
                let agent = Arc::clone(&agent);
                let model_id = model_id_for_handler.clone();
                Box::pin(async move {
                    let mut g = agent.lock().await;
                    match g.prompt(prompt).await {
                        Ok(()) => {
                            let state = g.state();
                            let mut last_text: Option<String> = None;
                            for msg in state.messages.iter().rev() {
                                if let tca_agent_core::types::AgentMessage::Assistant(a) = msg {
                                    let t = a.content.iter().filter_map(|c| match c {
                                        tca_agent_core::types::AssistantContent::Text { text, .. } => Some(text.clone()),
                                        _ => None,
                                    }).collect::<Vec<_>>().join("\n");
                                    if !t.trim().is_empty() {
                                        last_text = Some(t);
                                        break;
                                    }
                                }
                            }
                            last_text.unwrap_or_else(|| "（无回复内容）".to_string())
                        }
                        Err(e) => format!("Agent 错误: {e}\n[model={model_id}]"),
                    }
                }) as BoxFuture<'static, String>
            })
        }
        Err(e) => {
            let msg = format!("创建 Agent 失败: {e}");
            Arc::new(move |_prompt: String| {
                let msg = msg.clone();
                Box::pin(async move { msg }) as BoxFuture<'static, String>
            })
        }
    }
}

async fn create_agent(
    preamble: String,
    toolset: Vec<tca_agent_core::types::AgentTool>,
    model_id: String,
) -> anyhow::Result<tca_agent_core::Agent> {
    let client = rig::providers::openai::Client::from_env()
        .map_err(|e| anyhow::anyhow!("OpenAI Client::from_env 失败: {e}"))?;
    let model = client.completion_model(&model_id);
    let stream_fn = tca_ai::stream::rig_stream_fn(model);
    tca_ai::stream::set_default_stream_fn(Some(stream_fn.clone()));

    let base_url = std::env::var("OPENAI_BASE_URL")
        .or_else(|_| std::env::var("OPENAI_API_BASE"))
        .ok()
        .unwrap_or_else(|| "https://api.openai.com/v1".to_string());

    let model_struct = tca_ai::types::Model {
        id: model_id.clone(),
        name: model_id.clone(),
        api: "openai".into(),
        provider: "openai".into(),
        base_url,
        reasoning: false,
        context_window: 128000,
        max_tokens: 16384,
    };

    let mut opts = tca_agent_core::AgentOptions::default();
    opts.initial_state = Some(tca_agent_core::types::AgentState {
        system_prompt: preamble.clone(),
        systemPrompt: preamble.clone(),
        model: model_struct,
        tools: toolset,
        messages: Vec::new(),
        ..Default::default()
    });
    opts.stream_fn = Some(stream_fn);
    Ok(tca_agent_core::Agent::new(opts))
}
