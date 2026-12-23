use crate::screen::{self, Menu, MenuKind};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::thread::sleep;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentInfo {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub project: String,
    pub cwd: String,
    pub status: String,
    pub title: Option<String>,
    /// What it is doing right now, in a few words ("Editing App.tsx").
    pub activity: Option<String>,
    /// When the current status began, in ms since the epoch.
    pub since: Option<u64>,
    /// A side job another bot opened, with that bot's name; None for a chat you started.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opened_by: Option<String>,
}

fn one_line(text: &str, max: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= max {
        line
    } else {
        format!("{}…", line.chars().take(max).collect::<String>())
    }
}

fn file_name(path: &str) -> String {
    path.trim_end_matches('/').rsplit('/').next().unwrap_or(path).to_string()
}

/// A tool call as a short human line: "Running npm test", "Editing App.tsx".
pub fn describe_activity(tool: &str, input: &Value) -> String {
    let field = |k: &str| input[k].as_str().filter(|v| !v.is_empty());
    let host = |url: &str| url.split("//").nth(1).unwrap_or(url).split('/').next().unwrap_or(url).to_string();
    match tool {
        "Bash" | "shell" | "exec_command" | "local_shell" => match field("description") {
            Some(d) => one_line(d, 60),
            None => {
                // "cd somewhere && npm test" reads better as "npm test".
                let cmd = field("command").or(field("cmd")).unwrap_or("a command");
                let main = cmd.split("&&").map(str::trim).find(|p| !p.starts_with("cd ")).unwrap_or(cmd);
                format!("Running {}", one_line(main, 52))
            }
        },
        "Edit" | "MultiEdit" | "NotebookEdit" | "apply_patch" => {
            format!("Editing {}", field("file_path").or(field("notebook_path")).map(file_name).unwrap_or_else(|| "files".into()))
        }
        "Write" => format!("Writing {}", field("file_path").map(file_name).unwrap_or_else(|| "a file".into())),
        "Read" => format!("Reading {}", field("file_path").map(file_name).unwrap_or_else(|| "a file".into())),
        "Grep" | "Glob" => format!("Searching for {}", one_line(field("pattern").unwrap_or("files"), 40)),
        "WebSearch" => format!("Searching the web: {}", one_line(field("query").unwrap_or(""), 40)),
        "WebFetch" => format!("Opening {}", field("url").map(host).unwrap_or_else(|| "a page".into())),
        "Task" | "Agent" => format!("Delegating: {}", one_line(field("description").unwrap_or("a subtask"), 44)),
        "TodoWrite" => "Updating the plan".into(),
        "AskUserQuestion" => "Asking you a question".into(),
        t if t.starts_with("mcp__browser__") => "Using the browser".into(),
        t if t.starts_with("mcp__") => {
            let name = t.rsplit("__").next().unwrap_or(t).replace('_', " ");
            format!("Using {}", one_line(&name, 40))
        }
        t => format!("Using {t}"),
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InboxItem {
    pub id: String,
    pub agent_id: String,
    pub agent_name: String,
    pub kind: String,
    pub title: String,
    pub project: String,
    pub question: String,
    pub raw_question: String,
    pub command: Option<String>,
    pub options: Vec<String>,
    pub free_text_option: Option<usize>,
    pub message: Option<String>,
    /// An OpenMausBot form to fill in right in the card: its widget tree and where to send it.
    pub form: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub installed: bool,
    pub server_running: bool,
    pub agents: Vec<AgentInfo>,
    pub inbox: Vec<InboxItem>,
    pub error: Option<String>,
}

fn home() -> String {
    std::env::var("HOME").unwrap_or_default()
}

/// Apps launched from Finder get a minimal PATH, so look in the usual install spots.
fn herdr_bin() -> Option<&'static PathBuf> {
    static BIN: OnceLock<Option<PathBuf>> = OnceLock::new();
    BIN.get_or_init(|| {
        let home = home();
        let candidates = [
            "/opt/homebrew/bin/herdr".to_string(),
            "/usr/local/bin/herdr".to_string(),
            format!("{home}/.local/bin/herdr"),
            format!("{home}/.cargo/bin/herdr"),
            format!("{home}/.herdr/bin/herdr"),
        ];
        candidates
            .into_iter()
            .map(PathBuf::from)
            .find(|p| p.exists())
    })
    .as_ref()
}

fn path_env() -> String {
    let home = home();
    let existing = std::env::var("PATH").unwrap_or_default();
    format!("/opt/homebrew/bin:/usr/local/bin:{home}/.local/bin:{home}/.cargo/bin:{existing}")
}

fn command(args: &[&str]) -> Result<Command, String> {
    let bin = herdr_bin().ok_or("herdr is not installed")?;
    let mut cmd = Command::new(bin);
    cmd.args(args).env("PATH", path_env()).stdin(Stdio::null());
    Ok(cmd)
}

fn error_message(stdout: &[u8], stderr: &[u8]) -> String {
    for raw in [stderr, stdout] {
        if let Ok(v) = serde_json::from_slice::<Value>(raw) {
            if let Some(msg) = v["error"]["message"].as_str() {
                return msg.to_string();
            }
        }
    }
    let text = String::from_utf8_lossy(stderr).trim().to_string();
    if text.is_empty() {
        String::from_utf8_lossy(stdout).trim().to_string()
    } else {
        text
    }
}

fn run_json(args: &[&str]) -> Result<Value, String> {
    let out = command(args)?.output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(error_message(&out.stdout, &out.stderr));
    }
    let value: Value = serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())?;
    Ok(value["result"].clone())
}

fn run_text(args: &[&str]) -> Result<String, String> {
    let out = command(args)?.output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(error_message(&out.stdout, &out.stderr));
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

fn server_running() -> bool {
    run_text(&["status", "server"])
        .map(|s| s.contains("status: running"))
        .unwrap_or(false)
}

/// Whether an agent can be started here; the error says what is missing.
pub fn ready() -> Result<(), String> {
    if herdr_bin().is_none() {
        return Err("Install herdr to reply to agents in other terminals".into());
    }
    if !ensure_server() {
        return Err("herdr did not start".into());
    }
    Ok(())
}

fn ensure_server() -> bool {
    if server_running() {
        return true;
    }
    static LAST_START: Mutex<Option<Instant>> = Mutex::new(None);
    let mut last = LAST_START.lock().unwrap();
    if last.map(|t| t.elapsed() < Duration::from_secs(10)).unwrap_or(false) {
        return false;
    }
    *last = Some(Instant::now());
    if let Ok(mut cmd) = command(&["server"]) {
        let _ = cmd.stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    }
    sleep(Duration::from_millis(600));
    server_running()
}

fn basename(path: &str) -> String {
    path.trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(path)
        .to_string()
}

fn clean_title(raw: Option<&str>, project: &str) -> Option<String> {
    let raw = raw?.trim();
    let title = raw
        .split(" | ")
        .map(str::trim)
        .find(|part| {
            !part.is_empty()
                && !part.starts_with('[')
                && *part != project
                && !matches!(
                    part.to_lowercase().as_str(),
                    "action required" | "working" | "ready" | "reply ready" | "claude code" | "codex"
                )
        })?
        .trim_start_matches(|c: char| !c.is_alphanumeric())
        .to_string();
    if title.is_empty() || title.eq_ignore_ascii_case("claude code") {
        None
    } else {
        Some(title)
    }
}

fn read_screen(pane: &str) -> Result<String, String> {
    run_text(&["agent", "read", pane, "--source", "visible"])
}

fn current_menu(pane: &str) -> Result<Option<Menu>, String> {
    Ok(screen::parse_menu(&read_screen(pane)?))
}

fn menu_item(agent: &AgentInfo, menu: &Menu) -> InboxItem {
    let permission = menu.kind == MenuKind::Permission;
    let question = if permission && menu.command.is_some() {
        "Allow this command?".to_string()
    } else {
        menu.question.clone()
    };
    InboxItem {
        id: format!("{}:{}:{}", agent.id, menu.question, menu.options.join("|")),
        agent_id: agent.id.clone(),
        agent_name: agent.name.clone(),
        kind: if permission { "permission" } else { "question" }.into(),
        title: agent.title.clone().unwrap_or_else(|| agent.project.clone()),
        project: agent.project.clone(),
        question,
        raw_question: menu.question.clone(),
        command: menu.command.clone(),
        options: menu.options.clone(),
        free_text_option: menu.free_text_option(),
        message: None,
        form: None,
    }
}

fn done_item(agent: &AgentInfo, seq: u64, screen_text: &str) -> InboxItem {
    InboxItem {
        id: format!("{}:done:{seq}", agent.id),
        agent_id: agent.id.clone(),
        agent_name: agent.name.clone(),
        kind: "done".into(),
        title: agent.title.clone().unwrap_or_else(|| agent.project.clone()),
        project: agent.project.clone(),
        question: "Finished".into(),
        raw_question: String::new(),
        command: None,
        options: vec![],
        free_text_option: None,
        message: screen::last_message(screen_text),
        form: None,
    }
}

pub fn poll() -> Snapshot {
    if herdr_bin().is_none() {
        return Snapshot {
            installed: false,
            server_running: false,
            agents: vec![],
            inbox: vec![],
            error: None,
        };
    }
    if !ensure_server() {
        return Snapshot {
            installed: true,
            server_running: false,
            agents: vec![],
            inbox: vec![],
            error: Some("herdr server is not running".into()),
        };
    }

    let list = match run_json(&["agent", "list"]) {
        Ok(v) => v,
        Err(error) => {
            return Snapshot {
                installed: true,
                server_running: true,
                agents: vec![],
                inbox: vec![],
                error: Some(error),
            }
        }
    };

    let mut agents = Vec::new();
    let mut inbox = Vec::new();
    let listed = list["agents"].as_array().cloned().unwrap_or_default();
    // An agent that was closed instead of answered takes its held prompt with it.
    HELD.lock().unwrap().retain(|pane, _| listed.iter().any(|a| a["pane_id"].as_str() == Some(pane.as_str())));
    for raw in listed {
        let Some(pane) = raw["pane_id"].as_str() else { continue };
        let kind = raw["agent"].as_str().unwrap_or("agent").to_string();
        let cwd = raw["foreground_cwd"]
            .as_str()
            .or(raw["cwd"].as_str())
            .unwrap_or("");
        let project = basename(cwd);
        let name = raw["name"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| format!("{kind} · {project}"));
        let turns = raw["completion_seq"].as_u64().unwrap_or(0);
        let awaited = AWAITED.lock().unwrap().get(pane).copied();
        let herdr_status = shown_status(raw["agent_status"].as_str().unwrap_or("unknown"), turns, awaited);
        let mut agent = AgentInfo {
            id: pane.to_string(),
            name,
            kind,
            title: clean_title(raw["terminal_title_stripped"].as_str(), &project),
            project,
            cwd: cwd.to_string(),
            status: herdr_status.to_string(),
            activity: None,
            since: None,
            opened_by: None,
        };

        if herdr_status != "working" {
            let screen_text = read_screen(pane).unwrap_or_default();
            if let Some(menu) = screen::parse_menu(&screen_text) {
                agent.status = "needs_you".into();
                inbox.push(menu_item(&agent, &menu));
            } else if herdr_status == "blocked" {
                agent.status = "needs_you".into();
                inbox.push(InboxItem {
                    question: "Waiting for you in the terminal".into(),
                    ..menu_item(
                        &agent,
                        &Menu {
                            kind: MenuKind::Question,
                            question: String::new(),
                            command: None,
                            options: vec![],
                            cursor: 0,
                        },
                    )
                });
            } else if raw["interactive_ready"] == true && send_held(pane) {
                agent.status = "working".into();
            } else if herdr_status == "done" {
                inbox.push(done_item(&agent, turns, &screen_text));
            }
        }
        agents.push(agent);
    }

    Snapshot {
        installed: true,
        server_running: true,
        agents,
        inbox,
        error: None,
    }
}

/// Panes you wrote to from here, with how many turns herdr had counted before.
/// herdr calls a finished agent "idle" when its pane is the current one, even if no window shows it,
/// and the reply you wait for would never come up.
static AWAITED: Mutex<BTreeMap<String, u64>> = Mutex::new(BTreeMap::new());

fn await_reply(pane: &str) {
    let turns = run_json(&["agent", "get", pane]).ok().and_then(|v| v["agent"]["completion_seq"].as_u64());
    AWAITED.lock().unwrap().insert(pane.to_string(), turns.unwrap_or(0));
}

/// The status to show: "idle" becomes "done" once a turn you asked for from here has ended.
fn shown_status(status: &str, turns: u64, awaited: Option<u64>) -> &str {
    if status == "idle" && awaited.is_some_and(|before| turns > before) {
        "done"
    } else {
        status
    }
}

/// First prompts held back by a question at startup ("Trust this folder?", "Update available"):
/// they go out by themselves once you have answered it.
static HELD: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

/// Sends the prompt held for a pane whose agent is now ready. True when it went out.
fn send_held(pane: &str) -> bool {
    let Some(text) = HELD.lock().unwrap().remove(pane) else { return false };
    let sent = prompt(pane, &text).is_ok();
    if !sent {
        HELD.lock().unwrap().insert(pane.to_string(), text);
    }
    sent
}

fn send_keys(pane: &str, keys: &[&str]) -> Result<(), String> {
    if keys.is_empty() {
        return Ok(());
    }
    let mut args = vec!["agent", "send-keys", pane];
    args.extend_from_slice(keys);
    run_json(&args).map(|_| ())
}

fn wait_for_menu_gone(pane: &str, timeout: Duration) -> bool {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if matches!(current_menu(pane), Ok(None)) {
            return true;
        }
        sleep(Duration::from_millis(200));
    }
    false
}

fn prompt(pane: &str, text: &str) -> Result<(), String> {
    await_reply(pane);
    let start = Instant::now();
    loop {
        match run_json(&["agent", "prompt", pane, text]) {
            Ok(_) => return Ok(()),
            Err(e) if e.contains("blocked") && start.elapsed() < Duration::from_secs(3) => {
                sleep(Duration::from_millis(250));
            }
            Err(e) => return Err(e),
        }
    }
}

fn live_menu(pane: &str, raw_question: &str) -> Result<Menu, String> {
    let menu = current_menu(pane)?.ok_or("The agent is no longer asking this")?;
    if menu.question != raw_question {
        return Err("The agent moved on to a different question".into());
    }
    Ok(menu)
}

pub fn answer_option(pane: &str, raw_question: &str, option: usize) -> Result<(), String> {
    let menu = live_menu(pane, raw_question)?;
    if option >= menu.options.len() {
        return Err("That option no longer exists".into());
    }
    let mut keys = menu.keys_to_select(option);
    keys.push("enter");
    await_reply(pane);
    send_keys(pane, &keys)
}

pub fn answer_text(pane: &str, raw_question: Option<&str>, text: &str) -> Result<(), String> {
    let menu = match raw_question.filter(|q| !q.is_empty()) {
        Some(q) => Some(live_menu(pane, q)?),
        None => current_menu(pane)?,
    };
    let Some(menu) = menu else {
        return prompt(pane, text);
    };

    match menu.free_text_option() {
        Some(idx) if menu.options[idx].to_lowercase().starts_with("type something") => {
            await_reply(pane);
            send_keys(pane, &menu.keys_to_select(idx))?;
            sleep(Duration::from_millis(150));
            run_json(&["pane", "send-text", pane, text])?;
            sleep(Duration::from_millis(100));
            send_keys(pane, &["enter"])
        }
        Some(idx) => {
            let mut keys = menu.keys_to_select(idx);
            keys.push("enter");
            send_keys(pane, &keys)?;
            wait_for_menu_gone(pane, Duration::from_secs(3));
            prompt(pane, text)
        }
        None => {
            send_keys(pane, &["esc"])?;
            wait_for_menu_gone(pane, Duration::from_secs(3));
            prompt(pane, text)
        }
    }
}

/// Opens a new herdr workspace in `cwd`, starts the agent there and hands it the first prompt.
pub fn new_agent(kind: &str, cwd: &str, text: &str) -> Result<String, String> {
    start_agent(kind, cwd, &[], text)
}

/// Like `new_agent`, with extra arguments for the agent itself (e.g. resuming a conversation).
pub fn start_agent(kind: &str, cwd: &str, agent_args: &[&str], text: &str) -> Result<String, String> {
    let cwd = if cwd.is_empty() { home() } else { cwd.to_string() };
    let label = basename(&cwd);
    let created = run_json(&["workspace", "create", "--cwd", &cwd, "--label", &label, "--no-focus"])?;
    let pane = created["root_pane"]["pane_id"]
        .as_str()
        .ok_or("herdr did not return a pane")?
        .to_string();

    let taken = run_json(&["agent", "list"])
        .ok()
        .and_then(|v| v["agents"].as_array().cloned())
        .unwrap_or_default();
    let name = (1..)
        .map(|n| format!("{kind}-{n}"))
        .find(|n| !taken.iter().any(|a| a["name"].as_str() == Some(n.as_str())))
        .unwrap();

    sleep(Duration::from_millis(400));
    let mut args = vec!["agent", "start", &name, "--kind", kind, "--pane", &pane, "--timeout", "60000"];
    if !agent_args.is_empty() {
        args.push("--");
        args.extend_from_slice(agent_args);
    }
    match run_json(&args) {
        // It asks something first. The question comes up as a card, the prompt follows the answer.
        Err(e) if e.contains("blocked during startup") => {
            if !text.trim().is_empty() {
                HELD.lock().unwrap().insert(pane, text.to_string());
            }
        }
        Err(e) => return Err(e),
        Ok(_) if text.trim().is_empty() => {}
        Ok(_) => prompt(&pane, text)?,
    }
    Ok(name)
}

/// Esc: Claude and Codex both stop the current turn and keep the session.
pub fn interrupt(pane: &str) -> Result<(), String> {
    send_keys(pane, &["esc"])
}

pub fn focus(pane: &str) -> Result<(), String> {
    // You are looking at it now.
    AWAITED.lock().unwrap().remove(pane);
    run_json(&["agent", "focus", pane]).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::shown_status;

    #[test]
    fn a_reply_you_asked_for_is_shown() {
        assert_eq!(shown_status("idle", 3, Some(2)), "done");
        // Not finished yet, still at work, or nobody asked from here.
        assert_eq!(shown_status("idle", 2, Some(2)), "idle");
        assert_eq!(shown_status("working", 3, Some(2)), "working");
        assert_eq!(shown_status("idle", 3, None), "idle");
    }
}

#[cfg(test)]
mod live {
    #[test]
    #[ignore = "needs a running herdr server with agents"]
    fn print_live_snapshot() {
        println!("{}", serde_json::to_string_pretty(&super::poll()).unwrap());
    }

    #[test]
    #[ignore = "answers the first live inbox item with option 1"]
    fn answer_first_live_item() {
        let snap = super::poll();
        let item = snap.inbox.iter().find(|i| i.kind != "done" && !i.options.is_empty()).expect("no inbox item");
        println!("answering {} -> {:?}", item.agent_id, item.options.first());
        super::answer_option(&item.agent_id, &item.raw_question, 0).unwrap();
    }
}
