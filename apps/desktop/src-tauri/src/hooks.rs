//! Agents running outside herdr (any terminal, Cursor, the Codex app) reach Side Star through
//! Claude Code / Codex hooks. The hook is this same binary started as `side-star hook <kind>`:
//! it appends the event to ~/.side-star/events.jsonl and, for permission requests and
//! multiple-choice questions, waits for the answer the person picks in Side Star.

use crate::herdr::{describe_activity, AgentInfo, InboxItem};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::thread::sleep;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const WAIT_LIMIT: Duration = Duration::from_secs(590);
const HOOK_EVENTS: &[&str] = &[
    "SessionStart",
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "PermissionRequest",
    "Notification",
    "Stop",
    "SessionEnd",
];
/// The event log is cut back to its newest part once it grows past this.
const LOG_LIMIT: u64 = 8_000_000;
const LOG_KEEP: u64 = 2_000_000;
const BLOCKING_EVENTS: &[&str] = &["PermissionRequest", "PreToolUse"];

fn dir() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".side-star")
}

fn events_path() -> PathBuf {
    dir().join("events.jsonl")
}

/// Creates the data folder readable only by this user: events carry prompts and commands.
fn prepare_dir() {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    let _ = fs::DirBuilder::new().recursive(true).mode(0o700).create(dir().join("answers"));
    let _ = fs::set_permissions(dir(), fs::Permissions::from_mode(0o700));
}

fn answer_path(id: &str, ext: &str) -> PathBuf {
    dir().join("answers").join(format!("{id}.{ext}"))
}

fn alive_path() -> PathBuf {
    dir().join("alive")
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn pid_alive(pid: u32) -> bool {
    pid > 0 && unsafe { libc::kill(pid as i32, 0) == 0 }
}

/// Side Star touches this file every couple of seconds while it runs.
fn app_running() -> bool {
    fs::metadata(alive_path())
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .map(|age| age < Duration::from_secs(8))
        .unwrap_or(false)
}

pub fn spawn_heartbeat() {
    prepare_dir();
    std::thread::spawn(|| loop {
        let _ = fs::write(alive_path(), std::process::id().to_string());
        sleep(Duration::from_secs(2));
    });
}

// ---------------------------------------------------------------------------
// Hook side (runs inside the agent's process tree)

struct Proc {
    ppid: u32,
    tty: String,
    comm: String,
}

fn process_table() -> HashMap<u32, Proc> {
    let out = Command::new("/bin/ps")
        .args(["-axo", "pid=,ppid=,tty=,comm="])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default();
    out.lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let pid = parts.next()?.parse().ok()?;
            let ppid = parts.next()?.parse().ok()?;
            let tty = parts.next()?.to_string();
            let comm = parts.collect::<Vec<_>>().join(" ");
            Some((pid, Proc { ppid, tty, comm }))
        })
        .collect()
}

fn app_bundle(comm: &str) -> Option<String> {
    comm.find(".app/").map(|i| comm[..i + 4].to_string())
}

fn process_args(pid: u32) -> String {
    Command::new("/bin/ps")
        .args(["-o", "args=", "-p", &pid.to_string()])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

/// Finds the agent process (claude / codex) and the app hosting it by walking up from the hook.
fn describe_origin(kind: &str) -> (u32, String, String, Option<String>) {
    let table = process_table();
    let mut pid = std::process::id();
    let mut agent: Option<u32> = None;
    let mut app = None;
    for _ in 0..24 {
        let Some(p) = table.get(&pid) else { break };
        let name = p.comm.rsplit('/').next().unwrap_or("").to_lowercase();
        if agent.is_none() && (name.contains(kind) || (kind == "codex" && name == "node")) && pid != std::process::id() {
            agent = Some(pid);
        }
        if app.is_none() && pid != std::process::id() {
            app = app_bundle(&p.comm);
        }
        if p.ppid <= 1 {
            break;
        }
        pid = p.ppid;
    }
    let agent = agent.unwrap_or(0);
    let tty = table.get(&agent).map(|p| p.tty.clone()).unwrap_or_default();
    (agent, tty, process_args(agent), app)
}

pub fn run_hook(kind: &str) {
    let mut input = String::new();
    let _ = std::io::stdin().read_to_string(&mut input);
    let Ok(mut event) = serde_json::from_str::<Value>(&input) else { return };
    let name = event["hook_event_name"].as_str().unwrap_or("").to_string();
    let tool = event["tool_name"].as_str().unwrap_or("").to_string();

    let id = format!("{}-{}", now_ms(), std::process::id());
    let (agent_pid, tty, args, app) = describe_origin(kind);
    event["_kind"] = json!(kind);
    event["_id"] = json!(id);
    event["_ts"] = json!(now_ms());
    event["_hook_pid"] = json!(std::process::id());
    event["_agent_pid"] = json!(agent_pid);
    event["_tty"] = json!(tty);
    event["_args"] = json!(args);
    event["_app"] = json!(app);

    prepare_dir();
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).mode(0o600).open(events_path()) {
        let _ = writeln!(file, "{}", event);
    }

    let wants_answer = name == "PermissionRequest" || (name == "PreToolUse" && tool == "AskUserQuestion");
    // OpenBot answers its agents' prompts itself; Side Star only shows that they wait.
    if !wants_answer || is_background(&event) || openbot_agent(&event).is_some() || !app_running() {
        return;
    }
    let started = std::time::Instant::now();
    let mut checked = std::time::Instant::now();
    while started.elapsed() < WAIT_LIMIT {
        let answer = answer_path(&id, "json");
        if let Ok(text) = fs::read_to_string(&answer) {
            let _ = fs::remove_file(&answer);
            print!("{text}");
            return;
        }
        let skip = answer_path(&id, "skip");
        if skip.exists() {
            let _ = fs::remove_file(&skip);
            return;
        }
        if checked.elapsed() > Duration::from_secs(3) {
            checked = std::time::Instant::now();
            if !app_running() {
                return;
            }
        }
        sleep(Duration::from_millis(120));
    }
}

// ---------------------------------------------------------------------------
// Installing the hooks

fn hook_command(exe: &str, kind: &str) -> String {
    format!("'{}' hook {kind}", exe.replace('\'', "'\\''"))
}

fn is_ours(entry: &Value) -> bool {
    entry["hooks"].as_array().is_some_and(|hooks| {
        hooks.iter().any(|h| {
            h["command"]
                .as_str()
                .is_some_and(|c| c.contains(HOOK) || c.contains(LEGACY_HOOK))
        })
    })
}

/// Marks this app's own entries; the package name is also the name of the binary in the bundle.
const HOOK: &str = concat!("/MacOS/", env!("CARGO_PKG_NAME"), "' hook ");

/// Hooks written while the app was still called OneFork; connecting replaces them.
const LEGACY_HOOK: &str = "/MacOS/onefork' hook ";

fn read_config(path: &Path) -> Result<Value, String> {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(json!({})),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

fn write_config(path: &Path, root: &Value) -> Result<(), String> {
    // Settings are often a symlink into a dotfiles folder: write through it, not over it.
    let path = &fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if path.exists() {
        let backup = path.with_extension("json.bak-side-star");
        if !backup.exists() {
            fs::copy(path, &backup).map_err(|e| format!("{}: {e}", backup.display()))?;
        }
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(root).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp-side-star");
    fs::write(&tmp, text + "\n").map_err(|e| e.to_string())?;
    if let Ok(meta) = fs::metadata(path) {
        let _ = fs::set_permissions(&tmp, meta.permissions());
    }
    fs::rename(&tmp, path).map_err(|e| e.to_string())
}

fn add_hooks(root: &mut Value, kind: &str, exe: &str, events: &[&str]) -> Result<(), String> {
    if !root.is_object() || !(root["hooks"].is_null() || root["hooks"].is_object()) {
        return Err("The agent's settings file has an unexpected format, so it was left alone".into());
    }
    remove_hooks(root);
    if root["hooks"].is_null() {
        root["hooks"] = json!({});
    }
    let command = hook_command(exe, kind);
    for event in events {
        let timeout = if BLOCKING_EVENTS.contains(event) { 600 } else { 10 };
        let mut list = root["hooks"][*event].as_array().cloned().unwrap_or_default();
        list.push(json!({ "hooks": [{ "type": "command", "command": command, "timeout": timeout }] }));
        root["hooks"][*event] = Value::Array(list);
    }
    Ok(())
}

/// Takes only this app's entries out and leaves everyone else's hooks as they were.
fn remove_hooks(root: &mut Value) {
    let Some(hooks) = root.get_mut("hooks").and_then(Value::as_object_mut) else { return };
    let ours: Vec<String> = hooks
        .iter()
        .filter(|(_, list)| list.as_array().is_some_and(|l| l.iter().any(is_ours)))
        .map(|(event, _)| event.clone())
        .collect();
    for event in ours {
        let left: Vec<Value> = hooks[&event].as_array().into_iter().flatten().filter(|e| !is_ours(e)).cloned().collect();
        if left.is_empty() {
            hooks.remove(&event);
        } else {
            hooks.insert(event, Value::Array(left));
        }
    }
    if hooks.is_empty() {
        root.as_object_mut().map(|r| r.remove("hooks"));
    }
}

/// The settings files to hook, with the agent each belongs to. Codex only when it is installed.
fn configs() -> Vec<(PathBuf, &'static str)> {
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    let mut list = vec![(home.join(".claude/settings.json"), "claude")];
    if home.join(".codex").exists() {
        list.push((home.join(".codex/hooks.json"), "codex"));
    }
    list
}

/// The bundled app's own path; a bare dev build never points the agents at a temporary binary.
fn bundled_exe() -> Option<String> {
    let exe = std::env::current_exe().ok()?.to_string_lossy().to_string();
    exe.contains(".app/Contents/MacOS/").then_some(exe)
}

/// Whether Claude Code or Codex already reports to this app (hooks of the old name do not count).
pub fn connected() -> bool {
    configs().iter().any(|(path, _)| {
        read_config(path).is_ok_and(|root| root["hooks"].to_string().contains(HOOK))
    })
}

/// Adds or removes the hooks; the person decides this in Settings.
pub fn set_connected(on: bool) -> Result<(), String> {
    let exe = bundled_exe();
    if on && exe.is_none() {
        return Err("Hooks can be added only by the built app".into());
    }
    for (path, kind) in configs() {
        let before = read_config(&path)?;
        let mut root = before.clone();
        match &exe {
            Some(exe) if on => {
                // Codex has no Notification event.
                let events: Vec<&str> = HOOK_EVENTS.iter().copied().filter(|e| kind == "claude" || *e != "Notification").collect();
                add_hooks(&mut root, kind, exe, &events)?;
            }
            _ => remove_hooks(&mut root),
        }
        if root != before {
            write_config(&path, &root)?;
        }
    }
    Ok(())
}

/// Points existing hooks at this copy after the app was moved. Never adds them on its own.
pub fn refresh_connection() -> Result<(), String> {
    if connected() && bundled_exe().is_some() {
        set_connected(true)?;
    }
    Ok(())
}

/// True once, on the very first launch.
pub fn first_launch() -> bool {
    prepare_dir();
    let marker = dir().join("welcomed");
    !marker.exists() && fs::write(marker, "").is_ok()
}

// ---------------------------------------------------------------------------
// App side: turning events into agents and inbox cards

#[derive(Clone)]
struct Pending {
    id: String,
    hook_pid: u32,
    tool: String,
    input: Value,
    step: usize,
    answers: Map<String, Value>,
}

#[derive(Clone)]
struct Session {
    kind: String,
    sid: String,
    cwd: String,
    title: Option<String>,
    status: String,
    last_message: Option<String>,
    done_seq: u64,
    pending: Option<Pending>,
    agent_pid: u32,
    tty: String,
    app: Option<String>,
    /// The OpenBot agent id, for agents OpenBot runs.
    openbot: Option<String>,
    /// When an OpenBot agent last asked for a permission or an answer; 0 when it is not asking.
    asked_at: u64,
    updated: u64,
    activity: Option<String>,
    since: u64,
    /// The agent's own log of the session: the only place that tells about an interrupted turn.
    transcript: Option<String>,
    /// Codex runs terminal sessions in one shared background server, so `agent_pid` is that server.
    shared: bool,
    /// The terminal process showing a shared session; 0 while unknown or when several could be it.
    term_pid: u32,
    /// A terminal was seen for this shared session, so its closing means something.
    had_term: bool,
}

impl Session {
    /// The process to close when the conversation moves elsewhere: never the shared server.
    fn own_pid(&self) -> u32 {
        if self.shared { self.term_pid } else { self.agent_pid }
    }

    fn in_terminal(&self) -> bool {
        !self.tty.is_empty() && self.tty != "??"
    }
}

#[derive(Default)]
struct State {
    offset: u64,
    sessions: HashMap<String, Session>,
    /// Terminal agents seen by process scan before they fired any hook.
    loose: Vec<(u32, Session)>,
    /// Every terminal agent of the last scan, kept so that each is looked up only once.
    terms: Vec<(u32, Session)>,
    scanned: u64,
    checked: u64,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn is_background(event: &Value) -> bool {
    if openbot_agent(event).is_some() {
        return false;
    }
    let cwd = event["cwd"].as_str().unwrap_or("");
    let args = format!(" {} ", event["_args"].as_str().unwrap_or(""));
    cwd.contains("/.openmausbot/")
        || cwd.contains("/omb-")
        || args.contains(" -p ")
        || args.contains(" --print ")
        || args.contains("stream-json")
        || args.contains(" exec ")
}

/// A Codex server shared by terminal sessions (the Codex app runs its own, without a socket).
fn is_shared_server(args: &str) -> bool {
    args.contains(" app-server ") && (args.contains("--managed-daemon") || args.contains("--listen unix"))
}

const OPENBOT_AGENTS: &str = "/OpenBot/Agents/";
const OPENBOT_APP: &str = "/Applications/OpenBot.app";

/// OpenBot runs each agent's chat in `~/OpenBot/Agents/agent-<id>` over stream-json, which would
/// otherwise read as a background run. One-shot `-p` calls there stay hidden.
fn openbot_agent(event: &Value) -> Option<String> {
    let cwd = event["cwd"].as_str()?;
    let args = format!(" {} ", event["_args"].as_str().unwrap_or(""));
    if args.contains(" -p ") || args.contains(" --print ") || args.contains(" exec ") {
        return None;
    }
    let rest = &cwd[cwd.find(OPENBOT_AGENTS)? + OPENBOT_AGENTS.len()..];
    let id = rest.split('/').next()?;
    id.starts_with("agent-").then(|| id.to_string())
}

/// The person's own words from an OpenBot turn, without the context blocks OpenBot puts first.
fn openbot_prompt(prompt: &str) -> &str {
    let mut rest = prompt.trim_start();
    while let Some(tag) = rest.strip_prefix('<').and_then(|r| r.split(|c: char| c == '>' || c.is_whitespace()).next()) {
        let close = format!("</{tag}>");
        let Some(end) = rest.find(&close) else { break };
        rest = rest[end + close.len()..].trim_start();
    }
    rest
}

/// Rows of `agent_id<TAB>value` from OpenBot's own database, opened read-only.
fn openbot_query(sql: &str) -> HashMap<String, String> {
    let db = PathBuf::from(std::env::var("HOME").unwrap_or_default()).join("Library/Application Support/OpenBot/openbot.db");
    Command::new("/usr/bin/sqlite3")
        .args(["-readonly", "-separator", "\t"])
        .arg(&db)
        .arg(sql)
        .output()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .filter_map(|l| l.split_once('\t'))
                .map(|(id, v)| (id.to_string(), v.trim().to_string()))
                .filter(|(_, v)| !v.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

type Cached = Mutex<Option<(u64, HashMap<String, String>)>>;
static OPENBOT_NAMES: Cached = Mutex::new(None);
static OPENBOT_ASKS: Cached = Mutex::new(None);

fn cached(cache: &Cached, every_ms: u64, sql: &str) -> HashMap<String, String> {
    let mut guard = cache.lock().unwrap();
    let now = now_ms();
    if guard.as_ref().map_or(true, |(at, _)| now.saturating_sub(*at) > every_ms) {
        *guard = Some((now, openbot_query(sql)));
    }
    guard.as_ref().map(|(_, rows)| rows.clone()).unwrap_or_default()
}

/// Agent names, refreshed every 30 s.
fn openbot_name(id: &str) -> Option<String> {
    cached(&OPENBOT_NAMES, 30_000, "select agent_id, json_extract(agent_json, '$.name') from projection_agents").remove(id)
}

/// When OpenBot last put a question or approval card in front of the person, per agent (ms).
fn openbot_asks() -> HashMap<String, String> {
    cached(
        &OPENBOT_ASKS,
        1_500,
        "select p.agent_id, cast((julianday(max(a.created_at)) - 2440587.5) * 86400000 as integer) \
         from projection_thread_activities a join projection_agents p on p.thread_id = a.thread_id \
         where a.activity_type = 'prompt.requested' group by p.agent_id",
    )
}

fn short(text: &str, max: usize) -> String {
    let one_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line.chars().count() <= max {
        one_line
    } else {
        format!("{}…", one_line.chars().take(max).collect::<String>())
    }
}

fn skip_pending(pending: &Pending) {
    let _ = fs::write(answer_path(&pending.id, "skip"), "");
}

fn apply(state: &mut State, event: &Value) {
    if is_background(event) {
        return;
    }
    let Some(sid) = event["session_id"]
        .as_str()
        .or(event["thread_id"].as_str())
        .map(str::to_string)
    else {
        return;
    };
    let name = event["hook_event_name"].as_str().unwrap_or("");
    if name == "SessionEnd" {
        if let Some(s) = state.sessions.remove(&sid) {
            if let Some(p) = &s.pending {
                skip_pending(p);
            }
        }
        return;
    }

    let agent_pid = event["_agent_pid"].as_u64().unwrap_or(0) as u32;
    state.loose.retain(|(pid, _)| *pid != agent_pid);
    let ts = event["_ts"].as_u64().unwrap_or_else(now_ms);
    let session = state.sessions.entry(sid.clone()).or_insert_with(|| Session {
        kind: event["_kind"].as_str().unwrap_or("claude").to_string(),
        sid: sid.clone(),
        cwd: String::new(),
        title: None,
        status: "idle".into(),
        last_message: None,
        done_seq: 0,
        pending: None,
        agent_pid,
        tty: String::new(),
        app: None,
        openbot: openbot_agent(event),
        asked_at: 0,
        updated: ts,
        activity: None,
        since: ts,
        transcript: None,
        shared: false,
        term_pid: 0,
        had_term: false,
    });
    let before = session.status.clone();
    if let Some(cwd) = event["cwd"].as_str().filter(|c| !c.is_empty()) {
        session.cwd = cwd.to_string();
    }
    if let Some(path) = event["transcript_path"].as_str() {
        session.transcript = Some(path.to_string());
    }
    let shared = is_shared_server(event["_args"].as_str().unwrap_or(""));
    if agent_pid != 0 {
        session.agent_pid = agent_pid;
        if shared != session.shared {
            session.shared = shared;
            session.term_pid = 0;
            session.had_term = false;
            session.app = None;
            session.tty = String::new();
        }
        if !shared {
            session.tty = event["_tty"].as_str().unwrap_or("").to_string();
        }
    }
    if session.openbot.is_some() {
        session.app = Some(OPENBOT_APP.into());
    } else if let Some(app) = event["_app"].as_str().filter(|_| !shared) {
        session.app = Some(app.to_string());
    }
    session.updated = ts;

    let tool = event["tool_name"].as_str().unwrap_or("");
    let new_pending = || Pending {
        id: event["_id"].as_str().unwrap_or("").to_string(),
        hook_pid: event["_hook_pid"].as_u64().unwrap_or(0) as u32,
        tool: tool.to_string(),
        input: event["tool_input"].clone(),
        step: 0,
        answers: Map::new(),
    };
    let clear = |session: &mut Session| {
        if let Some(p) = session.pending.take() {
            skip_pending(&p);
        }
    };

    // The asking ends with the next step: the tool runs, the turn ends, or a new message comes.
    if matches!(name, "UserPromptSubmit" | "PostToolUse" | "Stop") || (name == "PreToolUse" && tool != "AskUserQuestion") {
        session.asked_at = 0;
    }
    match name {
        "UserPromptSubmit" => {
            clear(session);
            session.status = "working".into();
            session.activity = None;
            // An OpenBot chat goes on for days: its title follows the latest message.
            if session.openbot.is_some() {
                let said = event["prompt"].as_str().map(|p| short(openbot_prompt(p), 48)).filter(|t| !t.is_empty());
                session.title = said.or(session.title.take());
            } else if session.title.is_none() {
                session.title = event["prompt"].as_str().map(|p| short(p, 48)).filter(|t| !t.is_empty());
            }
        }
        "PreToolUse" if tool == "AskUserQuestion" => {
            clear(session);
            ask(session, new_pending(), ts);
        }
        "PermissionRequest" => {
            clear(session);
            ask(session, new_pending(), ts);
        }
        "PreToolUse" | "PostToolUse" => {
            if session.pending.as_ref().is_some_and(|p| name == "PostToolUse" || p.tool != tool) {
                clear(session);
            }
            if session.pending.is_none() {
                session.status = "working".into();
            }
            if name == "PreToolUse" {
                session.activity = Some(describe_activity(tool, &event["tool_input"]));
            }
        }
        "Stop" => {
            clear(session);
            session.status = "done".into();
            session.activity = None;
            session.done_seq = ts;
            session.last_message = event["last_assistant_message"]
                .as_str()
                .map(str::to_string)
                .filter(|m| !m.trim().is_empty());
        }
        "SessionStart" => {
            if session.status != "working" {
                session.status = "idle".into();
            }
        }
        _ => {}
    }
    if session.status != before {
        session.since = ts;
    }
}

/// A question or permission request. OpenBot shows its own card, and most requests there are
/// approved on their own, so an OpenBot agent only counts as waiting once OpenBot asks the person.
fn ask(session: &mut Session, pending: Pending, ts: u64) {
    if session.openbot.is_some() {
        session.asked_at = ts;
        session.status = "working".into();
    } else {
        session.pending = Some(pending);
        session.status = "needs_you".into();
    }
}

fn read_new_events(state: &mut State) {
    let Ok(mut file) = File::open(events_path()) else { return };
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    if len < state.offset {
        state.offset = 0;
    }
    let first = state.offset == 0;
    if first && len > 4_000_000 {
        state.offset = len - 4_000_000;
    }
    if file.seek(SeekFrom::Start(state.offset)).is_err() {
        return;
    }
    // Bytes, not a String: the offset can land in the middle of a letter.
    let mut buf = Vec::new();
    if file.read_to_end(&mut buf).is_err() {
        return;
    }
    let Some(complete) = buf.iter().rposition(|b| *b == b'\n').map(|i| i + 1) else { return };
    let text = String::from_utf8_lossy(&buf[..complete]);
    let mut lines = text.lines();
    if first && state.offset > 0 {
        lines.next();
    }
    for line in lines {
        if let Ok(event) = serde_json::from_str::<Value>(line) {
            apply(state, &event);
        }
    }
    state.offset += complete as u64;
    if state.offset > LOG_LIMIT && state.offset == len {
        if let Some(kept) = trim_log(&events_path(), LOG_KEEP) {
            state.offset = kept;
        }
    }
}

/// Keeps the newest whole lines of the log, up to `keep` bytes; returns its new length.
fn trim_log(path: &Path, keep: u64) -> Option<u64> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(keep))).ok()?;
    let mut buf = Vec::new();
    file.read_to_end(&mut buf).ok()?;
    let start = buf.iter().position(|b| *b == b'\n').map_or(0, |i| i + 1);
    let tmp = path.with_extension("tmp");
    let _ = fs::remove_file(&tmp);
    let mut out = OpenOptions::new().create(true).write(true).truncate(true).mode(0o600).open(&tmp).ok()?;
    out.write_all(&buf[start..]).ok()?;
    fs::rename(&tmp, path).ok()?;
    Some((buf.len() - start) as u64)
}

/// Interactive claude/codex processes in terminals that have not fired a hook yet.
fn scan_processes(state: &mut State) {
    let out = Command::new("/bin/ps")
        .args(["-axo", "pid=,tty=,args="])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default();
    let known: Vec<u32> = state.sessions.values().map(|s| s.agent_pid).collect();
    let mut terms = Vec::new();
    for line in out.lines() {
        let mut parts = line.split_whitespace();
        let (Some(pid), Some(tty)) = (parts.next().and_then(|p| p.parse::<u32>().ok()), parts.next()) else {
            continue;
        };
        if tty == "??" {
            continue;
        }
        let args: Vec<&str> = parts.collect();
        let Some(exe) = args.first() else { continue };
        let base = exe.rsplit('/').next().unwrap_or("");
        let kind = match base {
            "claude" => "claude",
            "codex" if !args.contains(&"app-server") && !args.contains(&"mcp-server") => "codex",
            _ => continue,
        };
        let joined = format!(" {} ", args.join(" "));
        if joined.contains(" -p ") || joined.contains(" exec ") || known.contains(&pid) {
            continue;
        }
        if let Some((_, existing)) = state.terms.iter().find(|(p, _)| *p == pid) {
            terms.push((pid, existing.clone()));
            continue;
        }
        let cwd = Command::new("/usr/sbin/lsof")
            .args(["-a", "-p", &pid.to_string(), "-d", "cwd", "-Fn"])
            .output()
            .ok()
            .and_then(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .lines()
                    .find_map(|l| l.strip_prefix('n').map(str::to_string))
            })
            .unwrap_or_default();
        if cwd.contains("/.openmausbot/") {
            continue;
        }
        let cwd = working_dir(&args, cwd);
        let table = process_table();
        let mut app = None;
        let mut cur = pid;
        for _ in 0..24 {
            let Some(p) = table.get(&cur) else { break };
            if let Some(b) = app_bundle(&p.comm) {
                app = Some(b);
                break;
            }
            if p.ppid <= 1 {
                break;
            }
            cur = p.ppid;
        }
        terms.push((
            pid,
            Session {
                kind: kind.into(),
                sid: String::new(),
                cwd,
                title: None,
                status: "idle".into(),
                last_message: None,
                done_seq: 0,
                pending: None,
                agent_pid: pid,
                tty: tty.to_string(),
                app,
                openbot: None,
                asked_at: 0,
                updated: now_ms(),
                activity: None,
                since: 0,
                transcript: None,
                shared: false,
                term_pid: 0,
                had_term: false,
            },
        ));
    }
    state.terms = terms;
    link_shared(state);
}

/// Where an agent works: `-C dir` wins over the folder it was started in.
fn working_dir(args: &[&str], cwd: String) -> String {
    let at = args.iter().position(|a| *a == "-C" || *a == "--cd");
    let dir = at.and_then(|i| args.get(i + 1).copied()).or_else(|| args.iter().find_map(|a| a.strip_prefix("--cd=")));
    let Some(dir) = dir else { return cwd };
    fs::canonicalize(Path::new(&cwd).join(dir)).map(|p| p.to_string_lossy().to_string()).unwrap_or(cwd)
}

/// Pairs sessions of the shared Codex server with the terminals in the same folder. The server
/// outlives them, so a session at rest goes away with its last terminal.
fn link_shared(state: &mut State) {
    let terms = &state.terms;
    let mut shown: Vec<u32> = Vec::new();
    state.sessions.retain(|_, s| {
        if !s.shared {
            return true;
        }
        let here: Vec<&(u32, Session)> = terms.iter().filter(|(_, t)| t.kind == s.kind && t.cwd == s.cwd).collect();
        shown.extend(here.iter().map(|(pid, _)| *pid));
        match here.as_slice() {
            [] => {
                s.term_pid = 0;
                s.tty = String::new();
                !s.had_term || matches!(s.status.as_str(), "working" | "needs_you")
            }
            [(pid, first), rest @ ..] => {
                s.had_term = true;
                s.app = first.app.clone();
                // With two terminals in one folder there is no telling which one it is.
                let only = rest.is_empty();
                s.term_pid = if only { *pid } else { 0 };
                s.tty = if only { first.tty.clone() } else { String::new() };
                true
            }
        }
    });
    state.loose = state.terms.iter().filter(|(pid, _)| !shown.contains(pid)).cloned().collect();
}

/// Milliseconds since 1970 of a UTC time like `2026-12-23T14:55:07.684Z`.
fn utc_ms(text: &str) -> Option<u64> {
    let num = |from: usize, to: usize| text.get(from..to)?.parse::<u64>().ok();
    let (year, month, day) = (num(0, 4)?, num(5, 7)?, num(8, 10)?);
    let ms = if text.as_bytes().get(19) == Some(&b'.') { num(20, 23)? } else { 0 };
    // Days since 1970, counting years from March so that a leap day comes last.
    let (y, m) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let days = (y * 365 + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + day).checked_sub(719_469)?;
    Some((((days * 24 + num(11, 13)?) * 60 + num(14, 16)?) * 60 + num(17, 19)?) * 1000 + ms)
}

/// When the person interrupted a turn, from one line of the agent's session log.
fn interruption(line: &str) -> Option<u64> {
    if !line.contains("[Request interrupted by user") && !line.contains("\"turn_aborted\"") {
        return None;
    }
    let entry: Value = serde_json::from_str(line).ok()?;
    let codex = entry["type"] == "event_msg" && entry["payload"]["type"] == "turn_aborted";
    let claude = entry["type"] == "user"
        && entry["isSidechain"] != true
        && entry["message"]["content"][0]["text"].as_str().is_some_and(|t| t.starts_with("[Request interrupted by user"));
    (codex || claude).then(|| utc_ms(entry["timestamp"].as_str()?)).flatten()
}

/// The latest interruption in the end of a session log.
fn last_interruption(path: &Path) -> Option<u64> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(64_000))).ok()?;
    let mut buf = Vec::new();
    file.read_to_end(&mut buf).ok()?;
    String::from_utf8_lossy(&buf).lines().rev().find_map(interruption)
}

/// No hook fires when the person stops an agent mid-turn, so working sessions are checked here.
fn notice_interruptions(state: &mut State) {
    for s in state.sessions.values_mut().filter(|s| s.status == "working") {
        let Some(at) = s.transcript.as_ref().and_then(|p| last_interruption(Path::new(p))) else { continue };
        if at > s.updated {
            s.status = "idle".into();
            s.activity = None;
            s.since = at;
        }
    }
}

fn refresh(state: &mut State) {
    read_new_events(state);
    let now = now_ms();
    // An OpenBot agent that asked is waiting for the person once OpenBot shows them a card for it.
    if state.sessions.values().any(|s| s.asked_at > 0) {
        let asks = openbot_asks();
        for s in state.sessions.values_mut().filter(|s| s.asked_at > 0) {
            let shown = s.openbot.as_ref().and_then(|a| asks.get(a)).and_then(|t| t.parse::<u64>().ok());
            if shown.is_some_and(|t| t + 2_000 >= s.asked_at) && s.status != "needs_you" {
                s.status = "needs_you".into();
                s.since = now;
            }
        }
    }
    state.sessions.retain(|_, s| {
        if s.agent_pid != 0 && !pid_alive(s.agent_pid) {
            return false;
        }
        now.saturating_sub(s.updated) < 12 * 3600 * 1000
    });
    for s in state.sessions.values_mut() {
        if s.pending.as_ref().is_some_and(|p| !pid_alive(p.hook_pid)) {
            s.pending = None;
            if s.status == "needs_you" {
                s.status = "idle".into();
            }
        }
    }
    if now.saturating_sub(state.scanned) > 4000 {
        state.scanned = now;
        scan_processes(state);
    }
    if now.saturating_sub(state.checked) > 1500 {
        state.checked = now;
        notice_interruptions(state);
    }
}

fn basename(path: &str) -> String {
    path.trim_end_matches('/')
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("~")
        .to_string()
}

fn app_label(s: &Session) -> String {
    match s.app.as_deref().map(|b| basename(b).trim_end_matches(".app").to_string()) {
        Some(name) if name == "ChatGPT" || name == "Codex" => "Codex app".into(),
        Some(name) => name,
        None if s.in_terminal() || s.shared => "Terminal".into(),
        None if s.kind == "codex" => "Codex app".into(),
        None => "Claude".into(),
    }
}

fn agent_of(s: &Session, id: String) -> AgentInfo {
    let name = match &s.openbot {
        Some(agent) => openbot_name(agent).unwrap_or_else(|| "OpenBot agent".into()),
        None => basename(&s.cwd),
    };
    AgentInfo {
        id,
        name,
        kind: s.kind.clone(),
        project: app_label(s),
        cwd: s.cwd.clone(),
        status: s.status.clone(),
        title: s.title.clone(),
        activity: s.activity.clone().filter(|_| s.status == "working"),
        since: (s.since > 0).then_some(s.since),
        opened_by: None,
    }
}

fn describe_tool(tool: &str, input: &Value) -> (String, Option<String>) {
    let field = |k: &str| input[k].as_str().map(str::to_string);
    match tool {
        "Bash" | "shell" | "exec_command" | "local_shell" => {
            ("Allow this command?".into(), field("command").or_else(|| input["cmd"].as_str().map(str::to_string)))
        }
        "Edit" | "MultiEdit" | "Write" | "NotebookEdit" | "apply_patch" => (
            format!("Allow {} this file?", if tool == "Write" { "writing" } else { "editing" }),
            field("file_path").or_else(|| field("notebook_path")).or_else(|| field("input").map(|p| short(&p, 400))),
        ),
        "WebFetch" => ("Allow fetching this page?".into(), field("url")),
        "WebSearch" => ("Allow this web search?".into(), field("query")),
        _ => {
            let shown = if input.is_null() { None } else { Some(short(&input.to_string(), 400)) };
            (format!("Allow {tool}?"), shown)
        }
    }
}

fn items_of(s: &Session, agent: &AgentInfo) -> Option<InboxItem> {
    let base = InboxItem {
        id: String::new(),
        agent_id: agent.id.clone(),
        agent_name: agent.name.clone(),
        kind: "question".into(),
        title: s.title.clone().unwrap_or_else(|| agent.name.clone()),
        project: agent.project.clone(),
        question: String::new(),
        raw_question: String::new(),
        command: None,
        options: vec![],
        free_text_option: None,
        message: None,
        form: None,
    };
    if let Some(p) = &s.pending {
        if p.tool == "AskUserQuestion" {
            let q = p.input["questions"].get(p.step)?;
            let options: Vec<String> = q["options"]
                .as_array()
                .map(|o| o.iter().filter_map(|x| x["label"].as_str().map(str::to_string)).collect())
                .unwrap_or_default();
            return Some(InboxItem {
                id: format!("{}:{}:{}", agent.id, p.id, p.step),
                question: q["question"].as_str().unwrap_or("").to_string(),
                raw_question: format!("{}:{}", p.id, p.step),
                options,
                ..base
            });
        }
        let (question, command) = describe_tool(&p.tool, &p.input);
        return Some(InboxItem {
            id: format!("{}:{}", agent.id, p.id),
            kind: "permission".into(),
            question,
            raw_question: p.id.clone(),
            command,
            options: vec!["Yes".into(), "No".into()],
            ..base
        });
    }
    if s.status == "done" {
        return Some(InboxItem {
            id: format!("{}:done:{}", agent.id, s.done_seq),
            kind: "done".into(),
            question: "Finished".into(),
            message: s.last_message.clone(),
            ..base
        });
    }
    None
}

/// Hook-reported agents, minus the ones herdr already shows (`skip` = herdr's kind+cwd pairs).
pub fn snapshot(skip: &[(String, String)]) -> (Vec<AgentInfo>, Vec<InboxItem>) {
    let mut guard = STATE.lock().unwrap();
    let state = guard.get_or_insert_with(State::default);
    refresh(state);
    let hidden = |s: &Session| skip.iter().any(|(k, c)| *k == s.kind && *c == s.cwd);

    let mut sessions: Vec<&Session> = state.sessions.values().filter(|s| !hidden(s)).collect();
    sessions.sort_by(|a, b| b.updated.cmp(&a.updated));
    let mut agents = Vec::new();
    let mut inbox = Vec::new();
    for s in sessions {
        let agent = agent_of(s, format!("hook:{}", s.sid));
        if let Some(item) = items_of(s, &agent) {
            inbox.push(item);
        }
        agents.push(agent);
    }
    for (pid, s) in state.loose.iter().filter(|(_, s)| !hidden(s)) {
        agents.push(agent_of(s, format!("pid:{pid}")));
    }
    (agents, inbox)
}

fn with_session<T>(agent_id: &str, f: impl FnOnce(&mut Session) -> Result<T, String>) -> Result<T, String> {
    let mut guard = STATE.lock().unwrap();
    let state = guard.get_or_insert_with(State::default);
    if let Some(sid) = agent_id.strip_prefix("hook:") {
        let s = state.sessions.get_mut(sid).ok_or("This agent is gone")?;
        return f(s);
    }
    if let Some(pid) = agent_id.strip_prefix("pid:").and_then(|p| p.parse::<u32>().ok()) {
        let (_, s) = state.loose.iter_mut().find(|(p, _)| *p == pid).ok_or("This agent is gone")?;
        return f(s);
    }
    Err("Unknown agent".into())
}

fn send_answer(pending: &Pending, output: Value) -> Result<(), String> {
    if !pid_alive(pending.hook_pid) {
        return Err("The agent is no longer waiting for this".into());
    }
    let tmp = answer_path(&pending.id, "tmp");
    fs::write(&tmp, output.to_string()).map_err(|e| e.to_string())?;
    fs::rename(&tmp, answer_path(&pending.id, "json")).map_err(|e| e.to_string())
}

fn permission_output(allow: bool, message: Option<&str>) -> Value {
    let decision = if allow {
        json!({ "behavior": "allow" })
    } else {
        // Says whose words these are: Claude does not act on a bare reason it cannot place.
        let message = match message {
            Some(text) => format!("The user denied this action and replied: {text}"),
            None => "The user denied this action.".into(),
        };
        json!({ "behavior": "deny", "message": message })
    };
    json!({ "hookSpecificOutput": { "hookEventName": "PermissionRequest", "decision": decision } })
}

/// Records one answer to an AskUserQuestion; sends them all once the last question is answered.
fn answer_question(s: &mut Session, label: String) -> Result<(), String> {
    let p = s.pending.as_mut().ok_or("Nothing to answer")?;
    let questions = p.input["questions"].as_array().cloned().unwrap_or_default();
    let q = questions.get(p.step).ok_or("Nothing to answer")?;
    p.answers.insert(q["question"].as_str().unwrap_or("").to_string(), json!(label));
    p.step += 1;
    if p.step < questions.len() {
        return Ok(());
    }
    let mut input = p.input.clone();
    input["answers"] = Value::Object(p.answers.clone());
    let output = json!({ "hookSpecificOutput": {
        "hookEventName": "PreToolUse",
        "permissionDecision": "allow",
        "updatedInput": input
    }});
    // The answers are all in either way: a hook that is gone must not leave the card stuck.
    let sent = send_answer(p, output);
    s.pending = None;
    sent?;
    s.status = "working".into();
    s.since = now_ms();
    Ok(())
}

fn check_raw(p: &Pending, raw_question: &str) -> Result<(), String> {
    let current = if p.tool == "AskUserQuestion" { format!("{}:{}", p.id, p.step) } else { p.id.clone() };
    if !raw_question.is_empty() && raw_question != current {
        return Err("The agent moved on to a different question".into());
    }
    Ok(())
}

pub fn answer_option(agent_id: &str, raw_question: &str, option: usize) -> Result<(), String> {
    with_session(agent_id, |s| {
        let p = s.pending.clone().ok_or("The agent is no longer asking this")?;
        check_raw(&p, raw_question)?;
        if p.tool == "AskUserQuestion" {
            let label = p.input["questions"][p.step]["options"][option]["label"]
                .as_str()
                .ok_or("That option no longer exists")?
                .to_string();
            return answer_question(s, label);
        }
        send_answer(&p, permission_output(option == 0, None))?;
        s.pending = None;
        s.status = if option == 0 { "working" } else { "idle" }.into();
        s.since = now_ms();
        Ok(())
    })
}

pub enum TextRoute {
    Done,
    /// Not waiting on a question: the conversation has to move into herdr to get the message.
    MoveToHerdr { kind: String, cwd: String, resume: Option<String>, kill: u32 },
}

pub fn answer_text(agent_id: &str, raw_question: Option<&str>, text: &str) -> Result<TextRoute, String> {
    with_session(agent_id, |s| {
        if let Some(p) = s.pending.clone() {
            check_raw(&p, raw_question.unwrap_or(""))?;
            if p.tool == "AskUserQuestion" {
                answer_question(s, text.to_string())?;
            } else {
                send_answer(&p, permission_output(false, Some(text)))?;
                s.pending = None;
                s.status = "working".into();
                s.since = now_ms();
            }
            return Ok(TextRoute::Done);
        }
        if !s.in_terminal() {
            return Err(format!("Reply to this one in {}", app_label(s)));
        }
        Ok(TextRoute::MoveToHerdr {
            kind: s.kind.clone(),
            cwd: s.cwd.clone(),
            resume: Some(s.sid.clone()).filter(|x| !x.is_empty()),
            kill: s.own_pid(),
        })
    })
}

pub fn forget(agent_id: &str) {
    let mut guard = STATE.lock().unwrap();
    if let Some(state) = guard.as_mut() {
        if let Some(sid) = agent_id.strip_prefix("hook:") {
            state.sessions.remove(sid);
        }
        if let Some(pid) = agent_id.strip_prefix("pid:").and_then(|p| p.parse::<u32>().ok()) {
            state.loose.retain(|(p, _)| *p != pid);
        }
    }
}

/// Brings forward the app the agent lives in (Terminal, Cursor, the Codex app…).
pub fn open(agent_id: &str) -> Result<(), String> {
    let app = with_session(agent_id, |s| Ok(s.app.clone()))?;
    match app {
        Some(bundle) => Command::new("open").arg(bundle).spawn().map(|_| ()).map_err(|e| e.to_string()),
        None => Err("Don't know which app this agent is in".into()),
    }
}

pub fn stop_process(pid: u32) {
    if pid_alive(pid) {
        unsafe {
            libc::kill(pid as i32, libc::SIGTERM);
        }
        for _ in 0..20 {
            if !pid_alive(pid) {
                break;
            }
            sleep(Duration::from_millis(100));
        }
    }
}

#[cfg(test)]
mod live {
    #[test]
    #[ignore = "reads ~/.side-star/events.jsonl"]
    fn print_hook_snapshot() {
        let (agents, inbox) = super::snapshot(&[]);
        println!("{agents:#?}\n{inbox:#?}");
    }
}

#[cfg(test)]
mod config {
    use super::*;

    const EXE: &str = "/Applications/Side Star.app/Contents/MacOS/side-star";

    #[test]
    fn adding_and_removing_keeps_other_hooks() {
        let before = json!({ "model": "x", "hooks": { "Stop": [{ "hooks": [{ "type": "command", "command": "say done" }] }] } });
        let mut root = before.clone();
        add_hooks(&mut root, "claude", EXE, HOOK_EVENTS).unwrap();
        assert_eq!(root["hooks"]["Stop"].as_array().unwrap().len(), 2);
        assert_eq!(root["hooks"]["PreToolUse"][0]["hooks"][0]["command"], format!("'{EXE}' hook claude"));
        let once = root.clone();
        add_hooks(&mut root, "claude", EXE, HOOK_EVENTS).unwrap();
        assert_eq!(root, once, "connecting twice must not duplicate hooks");
        remove_hooks(&mut root);
        assert_eq!(root, before);
    }

    #[test]
    fn replaces_hooks_of_the_old_name() {
        let old = json!({ "hooks": [{ "type": "command", "command": "'/Applications/OneFork.app/Contents/MacOS/onefork' hook claude" }] });
        let mut root = json!({ "hooks": { "Stop": [old] } });
        add_hooks(&mut root, "claude", EXE, &["Stop"]).unwrap();
        assert_eq!(root["hooks"]["Stop"].as_array().unwrap().len(), 1);
        assert!(!root.to_string().contains("onefork"));
    }

    #[test]
    fn leaves_unexpected_settings_alone() {
        let mut root = json!({ "hooks": [] });
        assert!(add_hooks(&mut root, "claude", EXE, HOOK_EVENTS).is_err());
        assert_eq!(root, json!({ "hooks": [] }));
    }

    #[test]
    fn trims_the_log_to_whole_lines() {
        let path = std::env::temp_dir().join(format!("side-star-test-{}.jsonl", std::process::id()));
        let text: String = (0..100).map(|i| format!("{{\"n\":{i},\"t\":\"żółć\"}}\n")).collect();
        fs::write(&path, &text).unwrap();
        let kept = trim_log(&path, 200).unwrap();
        let left = fs::read_to_string(&path).unwrap();
        fs::remove_file(&path).unwrap();
        assert_eq!(kept as usize, left.len());
        assert!(left.len() <= 200 && text.ends_with(&left) && left.starts_with('{'));
    }
}

#[cfg(test)]
mod openbot {
    use super::*;

    #[test]
    fn finds_openbot_agents() {
        let chat = json!({"cwd": "/Users/x/OpenBot/Agents/agent-12ab", "_args": "claude --input-format stream-json --output-format stream-json"});
        assert_eq!(openbot_agent(&chat).as_deref(), Some("agent-12ab"));
        assert!(!is_background(&chat));
        let one_shot = json!({"cwd": "/Users/x/OpenBot/Agents/agent-12ab", "_args": "claude -p hi --output-format stream-json"});
        assert_eq!(openbot_agent(&one_shot), None);
        assert!(is_background(&one_shot));
        let elsewhere = json!({"cwd": "/", "_args": "claude --input-format stream-json"});
        assert_eq!(openbot_agent(&elsewhere), None);
        assert!(is_background(&elsewhere));
    }

    #[test]
    fn strips_openbot_context() {
        let prompt = "<openbot_saved_memories>\nfacts <b>x</b>\n</openbot_saved_memories><openbot_section_teammates>\nnone\n</openbot_section_teammates>\nHello, are you there?";
        assert_eq!(openbot_prompt(prompt), "Hello, are you there?");
        assert_eq!(openbot_prompt("Just text"), "Just text");
        assert_eq!(openbot_prompt("<unclosed> text"), "<unclosed> text");

    }
}

#[cfg(test)]
mod sessions {
    use super::*;

    const SERVER: &str = "/x/codex app-server --listen unix:// --managed-daemon";

    fn event(sid: &str, name: &str, args: &str) -> Value {
        json!({ "_kind": "codex", "_agent_pid": 1, "_args": args, "_tty": "??", "_app": "/Applications/Other.app", "_ts": 1000,
                "session_id": sid, "cwd": "/work", "hook_event_name": name, "prompt": "hi" })
    }

    fn terminal(pid: u32, cwd: &str) -> (u32, Session) {
        let mut state = State::default();
        apply(&mut state, &event("t", "SessionStart", "codex"));
        let mut s = state.sessions.remove("t").unwrap();
        s.cwd = cwd.into();
        s.tty = format!("ttys{pid}");
        s.app = Some("/Applications/Term.app".into());
        (pid, s)
    }

    #[test]
    fn shared_codex_session_follows_its_terminal() {
        let mut state = State::default();
        apply(&mut state, &event("a", "Stop", SERVER));
        state.terms = vec![terminal(7, "/work"), terminal(8, "/other")];
        link_shared(&mut state);
        let s = &state.sessions["a"];
        assert!(s.in_terminal() && s.app.as_deref() == Some("/Applications/Term.app"));
        assert_eq!(s.own_pid(), 7, "only the terminal may be closed, never the shared server");
        assert_eq!(state.loose.iter().map(|(p, _)| *p).collect::<Vec<_>>(), [8]);
        state.terms.clear();
        link_shared(&mut state);
        assert!(state.sessions.is_empty(), "a finished session goes with its terminal");
    }

    #[test]
    fn shared_codex_session_is_not_guessed_between_two_terminals() {
        let mut state = State::default();
        apply(&mut state, &event("a", "Stop", SERVER));
        state.terms = vec![terminal(7, "/work"), terminal(8, "/work")];
        link_shared(&mut state);
        let s = &state.sessions["a"];
        assert!(!s.in_terminal());
        assert_eq!(s.own_pid(), 0);
    }

    #[test]
    fn shared_codex_turn_keeps_running_without_its_terminal() {
        let mut state = State::default();
        apply(&mut state, &event("a", "UserPromptSubmit", SERVER));
        link_shared(&mut state);
        assert_eq!(state.sessions.len(), 1);
        state.terms = vec![terminal(7, "/work")];
        link_shared(&mut state);
        state.terms.clear();
        link_shared(&mut state);
        assert_eq!(state.sessions["a"].status, "working");
    }

    #[test]
    fn reads_the_working_folder_from_arguments() {
        assert_eq!(working_dir(&["codex", "-C", "/"], "/work".into()), "/");
        assert_eq!(working_dir(&["codex", "--cd=/"], "/work".into()), "/");
        assert_eq!(working_dir(&["codex"], "/work".into()), "/work");
    }

    #[test]
    fn reads_utc_times() {
        assert_eq!(utc_ms("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(utc_ms("2024-02-29T12:00:00.500Z"), Some(1_709_208_000_500));
        assert_eq!(utc_ms("2026-12-23T14:55:07.684Z"), Some(1_798_037_707_684));
        assert_eq!(utc_ms("soon"), None);
    }

    #[test]
    fn notices_an_interrupted_turn() {
        let claude = r#"{"type":"user","isSidechain":false,"message":{"role":"user","content":[{"type":"text","text":"[Request interrupted by user]"}]},"timestamp":"2026-12-23T14:55:07.684Z"}"#;
        let codex = r#"{"timestamp":"2026-12-23T14:55:07.648Z","type":"event_msg","payload":{"type":"turn_aborted","reason":"interrupted"}}"#;
        let quoted = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"[Request interrupted by user]"}]},"timestamp":"2026-12-23T14:55:07.684Z"}"#;
        assert_eq!(interruption(claude), Some(1_798_037_707_684));
        assert_eq!(interruption(codex), Some(1_798_037_707_648));
        assert_eq!(interruption(quoted), None);

        let path = std::env::temp_dir().join(format!("side-star-turn-{}.jsonl", std::process::id()));
        fs::write(&path, format!("{codex}\n{{}}\n")).unwrap();
        let mut state = State::default();
        let mut start = event("a", "UserPromptSubmit", "codex");
        start["transcript_path"] = json!(path);
        start["_ts"] = json!(1_798_037_700_000_u64);
        apply(&mut state, &start);
        notice_interruptions(&mut state);
        assert_eq!(state.sessions["a"].status, "idle");
        // A message sent after the interruption counts again.
        start["_ts"] = json!(1_798_037_709_000_u64);
        apply(&mut state, &start);
        notice_interruptions(&mut state);
        assert_eq!(state.sessions["a"].status, "working");
        fs::remove_file(&path).unwrap();
    }
}
