use std::io::{self, IsTerminal, Write};
use std::sync::Arc;

use anyhow::Result;
use dialoguer::Completion;
use futures::future::BoxFuture;
use rig::client::{CompletionClient, ProviderClient};
use tokio::sync::Mutex;
use tracing::{debug, error, info, warn};

use tca_harness::skills::SkillRegistry;

use crate::slash::{classify_slash, skill_choice_labels, ReplSlash};

// ---- slash 命令补全 ----

struct SlashCompletion;

const SLASH_COMMANDS: &[&str] = &[
    "/help", "/skills", "/plan", "/skill", "/clear", "/exit", "/quit",
];

const SLASH_DESCRIPTIONS: &[(&str, &str)] = &[
    ("/help", "显示帮助信息"),
    ("/skills", "选择并加载一个 skill"),
    ("/plan", "选择 skill 并进入计划模式"),
    ("/skill", "选择 skill（同 /skills）"),
    ("/clear", "清空对话历史"),
    ("/exit", "退出 REPL"),
    ("/quit", "退出 REPL（同 /exit）"),
];

impl Completion for SlashCompletion {
    fn get(&self, input: &str) -> Option<String> {
        if !input.starts_with('/') {
            return None;
        }
        let matches: Vec<&str> = SLASH_COMMANDS
            .iter()
            .filter(|cmd| cmd.starts_with(input))
            .copied()
            .collect();
        match matches.len() {
            1 => Some(matches[0].to_string()),
            0 => None,
            _ => {
                // 找公共前缀
                let first = matches[0];
                let common_len = matches[1..]
                    .iter()
                    .fold(first.len(), |len, m| {
                        first[..len].bytes().zip(m.bytes()).take_while(|(a, b)| a == b).count()
                    });
                if common_len > input.len() {
                    Some(first[..common_len].to_string())
                } else {
                    None
                }
            }
        }
    }
}

pub type PromptHandler = Arc<dyn Fn(String) -> BoxFuture<'static, String> + Send + Sync>;

/// 非 TUI REPL：行输入 + `dialoguer` FuzzySelect skill 选择器。
pub async fn run_repl_pi(
    preamble: String,
    toolset: Vec<tca_agent_core::types::AgentTool>,
    skills: SkillRegistry,
    cfg_model: String,
    initial_prompt: String,
) -> Result<()> {
    let handler = build_agent_handler(preamble.clone(), toolset.clone(), cfg_model.clone()).await;
    let mut messages: Vec<String> = Vec::new();
    let tty = io::stdout().is_terminal();

    if !initial_prompt.is_empty() {
        process_prompt(&initial_prompt, &handler, &mut messages).await;
    }

    loop {
        let Some(line) = read_line(tty) else { break };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with('/') {
            // /skill_name 快捷方式：精确匹配直接提交，前缀匹配弹 picker
            if trimmed.len() > 1 {
                let prefix = &trimmed[1..];
                // 精确匹配
                if let Some(idx) = skills.all().iter().position(|s| s.name == prefix) {
                    let name = &skills.all()[idx].name;
                    process_prompt(&format!("skill:{name}"), &handler, &mut messages).await;
                    continue;
                }
                // 前缀匹配 → 弹 skill picker（筛选后的列表）
                let matches: Vec<usize> = skills.all().iter()
                    .enumerate()
                    .filter(|(_, s)| s.name.starts_with(prefix))
                    .map(|(i, _)| i)
                    .collect();
                if matches.len() == 1 {
                    let name = &skills.all()[matches[0]].name;
                    process_prompt(&format!("skill:{name}"), &handler, &mut messages).await;
                    continue;
                } else if !matches.is_empty() {
                    // 多个前缀匹配 → 弹 FuzzySelect 筛选
                    if let Some(si) = select_skill_index_filtered(&skills, &matches, tty) {
                        let name = &skills.all()[si].name;
                        process_prompt(&format!("skill:{name}"), &handler, &mut messages).await;
                        continue;
                    }
                    continue;
                }
            }
            match classify_slash(trimmed) {
                ReplSlash::Help => {
                    println!("Commands: /help, /skills, /plan, /clear, /exit");
                }
                ReplSlash::Clear => {
                    messages.clear();
                    println!("History cleared.");
                }
                ReplSlash::Exit => break,
                ReplSlash::PickSkill => {
                    if let Some(idx) = select_skill_index(&skills, tty) {
                        let name = &skills.all()[idx].name;
                        process_prompt(&format!("skill:{name}"), &handler, &mut messages).await;
                    }
                }
                ReplSlash::Unknown(c) => {
                    // 不完整或未知的 slash → 弹出选择器
                    if let Some(idx) = select_slash_index(&c, tty) {
                        let cmd = SLASH_COMMANDS[idx];
                        match classify_slash(cmd) {
                            ReplSlash::Help => println!("Commands: /help, /skills, /plan, /clear, /exit"),
                            ReplSlash::Clear => { messages.clear(); println!("History cleared."); }
                            ReplSlash::Exit => break,
                            ReplSlash::PickSkill => {
                                if let Some(si) = select_skill_index(&skills, tty) {
                                    let name = &skills.all()[si].name;
                                    process_prompt(&format!("skill:{name}"), &handler, &mut messages).await;
                                }
                            }
                            _ => {}
                        }
                    } else {
                        println!("Unknown slash: {c}");
                    }
                }
            }
        } else {
            process_prompt(trimmed, &handler, &mut messages).await;
        }
    }
    Ok(())
}

fn read_line(tty: bool) -> Option<String> {
    if tty {
        dialoguer::Input::<String>::new()
            .with_prompt(">")
            .completion_with(&SlashCompletion)
            .interact_text()
            .ok()
    } else {
        let mut s = String::new();
        match io::stdin().read_line(&mut s) {
            Ok(0) => None,
            Ok(_) => Some(s),
            Err(_) => None,
        }
    }
}

fn select_skill_index(skills: &SkillRegistry, tty: bool) -> Option<usize> {
    if skills.all().is_empty() {
        println!("No skills loaded");
        return None;
    }
    let labels = skill_choice_labels(skills);
    if tty {
        dialoguer::FuzzySelect::new()
            .with_prompt("Select skill")
            .items(&labels)
            .interact_opt()
            .ok()
            .flatten()
    } else {
        for (i, l) in labels.iter().enumerate() {
            println!("{}. {}", i + 1, l);
        }
        print!("skill #: ");
        let _ = io::stdout().flush();
        let mut s = String::new();
        if io::stdin().read_line(&mut s).is_ok() {
            s.trim()
                .parse::<usize>()
                .ok()
                .filter(|&n| n >= 1 && n <= labels.len())
                .map(|n| n - 1)
        } else {
            None
        }
    }
}

/// skill 选择器（筛选版）。只展示 indices 指定的 skill。
fn select_skill_index_filtered(skills: &SkillRegistry, indices: &[usize], tty: bool) -> Option<usize> {
    if indices.is_empty() {
        return None;
    }
    let labels: Vec<String> = indices.iter()
        .map(|&i| {
            let s = &skills.all()[i];
            format!("{} — {}", s.name, s.description)
        })
        .collect();
    if tty {
        dialoguer::FuzzySelect::new()
            .with_prompt("Select skill")
            .items(&labels)
            .interact_opt()
            .ok()
            .flatten()
            .map(|i| indices[i])
    } else {
        for (i, l) in labels.iter().enumerate() {
            println!("{}. {}", i + 1, l);
        }
        print!("skill #: ");
        let _ = io::stdout().flush();
        let mut s = String::new();
        if io::stdin().read_line(&mut s).is_ok() {
            s.trim().parse::<usize>().ok()
                .filter(|&n| n >= 1 && n <= labels.len())
                .map(|i| indices[i - 1])
        } else {
            None
        }
    }
}

/// slash 命令选择器。TTY 下弹 FuzzySelect；非 TTY 下降级为编号列表。
fn select_slash_index(filter: &str, tty: bool) -> Option<usize> {
    let labels: Vec<String> = SLASH_DESCRIPTIONS
        .iter()
        .filter(|(cmd, _)| cmd.starts_with(filter))
        .map(|(cmd, desc)| format!("{cmd} — {desc}"))
        .collect();
    if labels.is_empty() {
        return None;
    }
    if tty {
        dialoguer::FuzzySelect::new()
            .with_prompt("Select command")
            .items(&labels)
            .interact_opt()
            .ok()
            .flatten()
            .map(|i| {
                // 返回在原始 SLASH_COMMANDS 中的索引
                let selected_cmd = labels[i].split(" — ").next().unwrap_or("");
                SLASH_COMMANDS.iter().position(|c| *c == selected_cmd).unwrap_or(0)
            })
    } else {
        for (i, l) in labels.iter().enumerate() {
            println!("{}. {}", i + 1, l);
        }
        print!("command #: ");
        let _ = io::stdout().flush();
        let mut s = String::new();
        if io::stdin().read_line(&mut s).is_ok() {
            s.trim().parse::<usize>().ok()
                .filter(|&n| n >= 1 && n <= labels.len())
                .map(|i| i - 1)
                .map(|i| {
                    let selected_cmd = labels[i].split(" — ").next().unwrap_or("");
                    SLASH_COMMANDS.iter().position(|c| *c == selected_cmd).unwrap_or(0)
                })
        } else {
            None
        }
    }
}

async fn process_prompt(prompt: &str, handler: &PromptHandler, messages: &mut Vec<String>) {
    messages.push(format!("> {prompt}"));
    println!("🤖 思考中...");
    let reply = handler(prompt.to_string()).await;
    messages.push(format!("🤖 {reply}"));
    println!("🤖 {reply}");
}

// ---- agent handler（行为保持不变） ----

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
                    format!("你好！我是 Tiny Code Agent 👋\n收到：{prompt}\n⚠️ 未检测到 OPENAI_API_KEY，当前为本地回显。")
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

    info!(model_id = %model_id, "resolved model");
    let model_id_for_handler = model_id.clone();
    match create_agent(preamble, toolset, model_id).await {
        Ok(agent) => {
            info!("agent created");
            let agent = Arc::new(Mutex::new(agent));
            Arc::new(move |prompt: String| {
                let agent = Arc::clone(&agent);
                let model_id = model_id_for_handler.clone();
                Box::pin(async move {
                    debug!(prompt = %prompt, "handler invoked");
                    let mut g = agent.lock().await;
                    match g.prompt(prompt).await {
                        Ok(()) => {
                            let state = g.state();
                            let count = state.messages.len();
                            debug!(message_count = count, "prompt ok");
                            let mut last_text: Option<String> = None;
                            for msg in state.messages.iter().rev() {
                                if let tca_agent_core::types::AgentMessage::Assistant(a) = msg {
                                    if let Some(e) = &a.error_message {
                                        error!(error = %e, "assistant error");
                                        return format!("Agent 错误: {e}\n[model={model_id}]");
                                    }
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
                            match &last_text {
                                Some(t) => debug!(reply_len = t.len(), "reply found"),
                                None => warn!(message_count = count, "no assistant text"),
                            }
                            last_text.unwrap_or_else(|| "（无回复内容）".to_string())
                        }
                        Err(e) => {
                            error!(error = %e, model_id = %model_id, "prompt failed");
                            format!("Agent 错误: {e}\n[model={model_id}]")
                        }
                    }
                }) as BoxFuture<'static, String>
            })
        }
        Err(e) => {
            error!(error = %e, "create_agent failed");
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
