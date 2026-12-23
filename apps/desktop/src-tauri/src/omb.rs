//! OpenMausBot conversations, read from its own files: bots.json lists bots and their threads,
//! events/<thread>.ndjson says whether a turn is running, messages.db holds open questions.
//! Answers go back through OpenMausBot's own local server once Side Star is paired with it
//! (a pairing code from "Pair a device"), the same way its phone app talks to it.

use crate::herdr::{describe_activity, AgentInfo, InboxItem};
use serde_json::Value;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

const RECENT: Duration = Duration::from_secs(24 * 3600);
const STALLED: Duration = Duration::from_secs(30 * 60);
const TAIL: u64 = 512 * 1024;

fn root() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".openmausbot")
}

#[derive(Clone)]
struct Turn {
    status: &'static str,
    turn_id: String,
    started_at: String,
    completed_at: String,
    last_text: Option<String>,
    activity: Option<String>,
}

/// The state of the latest turn, from the end of the thread's event log.
fn latest_turn(path: &PathBuf) -> Option<Turn> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let start = len.saturating_sub(TAIL);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = Vec::new();
    file.read_to_end(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf);
    let mut lines = text.lines();
    if start > 0 {
        lines.next();
    }
    // A long turn can push its own start out of the tail; then it is still running.
    let mut turn: Option<Turn> = Some(Turn {
        status: "working",
        turn_id: String::new(),
        started_at: String::new(),
        completed_at: String::new(),
        last_text: None,
        activity: None,
    });
    for line in lines {
        // Cheap filter before parsing: most lines are deltas and token counts.
        if !(line.contains("\"turn.") || line.contains("assistant_text") || line.contains("\"item.started\"")) {
            continue;
        }
        let Ok(e) = serde_json::from_str::<Value>(line) else { continue };
        let turn_id = e["turnId"].as_str().unwrap_or("").to_string();
        match e["type"].as_str().unwrap_or("") {
            "turn.started" => {
                turn = Some(Turn {
                    status: "working",
                    turn_id,
                    started_at: e["createdAt"].as_str().unwrap_or("").to_string(),
                    completed_at: String::new(),
                    last_text: None,
                    activity: None,
                })
            }
            "turn.completed" => {
                let at = e["createdAt"].as_str().unwrap_or("").to_string();
                if let Some(t) = turn.as_mut().filter(|t| t.turn_id == turn_id) {
                    t.status = "done";
                    t.completed_at = at;
                    t.activity = None;
                } else {
                    turn = Some(Turn {
                        status: "done",
                        turn_id,
                        started_at: String::new(),
                        completed_at: at,
                        last_text: None,
                        activity: None,
                    });
                }
            }
            "item.started" => {
                if let Some(t) = turn.as_mut() {
                    t.activity = match e["itemType"].as_str() {
                        Some("tool") => {
                            let tool = e["title"].as_str().unwrap_or("tool");
                            let input = e["input"]
                                .as_str()
                                .and_then(|i| serde_json::from_str::<Value>(i).ok())
                                .unwrap_or(Value::Null);
                            Some(describe_activity(tool, &input))
                        }
                        Some("reasoning") => Some("Thinking".into()),
                        _ => t.activity.take(),
                    };
                }
            }
            "item.completed" if e["itemType"] == "assistant_text" => {
                if let (Some(t), Some(text)) = (turn.as_mut(), e["text"].as_str()) {
                    if !text.trim().is_empty() {
                        t.last_text = Some(text.to_string());
                    }
                }
            }
            _ => {}
        }
    }
    turn
}

#[derive(Clone)]
struct Question {
    /// Stable per question, so a new one opens a new card.
    key: String,
    title: String,
    text: String,
    options: Vec<String>,
    /// Asked at the end of a turn (a form in the chat): still open after the turn is over.
    after_turn: bool,
    /// A live question from a running turn is answered by its request id.
    request_id: Option<String>,
    /// A permission request (allow / deny) rather than a question.
    tool: bool,
    /// The form itself, for filling in inside the card.
    form: Option<Value>,
}

/// Unanswered permission / question cards, newest per thread.
fn open_questions() -> HashMap<String, Question> {
    let since = SystemTime::now()
        .checked_sub(RECENT)
        .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let sql = format!(
        "select thread_id, json from messages where kind='options' and at > {since} order by at"
    );
    let out = Command::new("/usr/bin/sqlite3")
        .arg("-readonly")
        .arg("-json")
        .arg(root().join("messages.db"))
        .arg(sql)
        .output();
    let Ok(out) = out else { return HashMap::new() };
    let rows: Vec<Value> = serde_json::from_slice(&out.stdout).unwrap_or_default();
    let mut open = HashMap::new();
    for row in rows {
        let thread = row["thread_id"].as_str().unwrap_or("").to_string();
        let msg: Value = serde_json::from_str(row["json"].as_str().unwrap_or("")).unwrap_or_default();
        let card = &msg["card"];
        let kind = card["requestType"].as_str().unwrap_or("");
        let waiting = (kind == "permission" || kind == "question")
            && card["answered"].is_null()
            && card["dismissed"] != Value::Bool(true);
        if !waiting {
            open.remove(&thread);
            continue;
        }
        let options = card["options"]
            .as_array()
            .map(|o| o.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
            .unwrap_or_default();
        let text = if kind == "permission" {
            card["tool"].as_str().map(|t| format!("Allow {t}?")).unwrap_or_else(|| "Allow this?".into())
        } else {
            card["subtitle"].as_str().unwrap_or("").to_string()
        };
        open.insert(
            thread,
            Question {
                key: msg["id"].as_str().unwrap_or("").to_string(),
                title: card["title"].as_str().unwrap_or("Waiting for you").to_string(),
                text,
                options,
                after_turn: false,
                request_id: card["requestId"].as_str().map(str::to_string),
                tool: card["tool"].is_string(),
                form: None,
            },
        );
    }
    for (thread, q) in open_forms(since) {
        open.insert(thread, q);
    }
    open
}

fn sqlite_json(sql: &str) -> Vec<Value> {
    Command::new("/usr/bin/sqlite3")
        .arg("-readonly")
        .arg("-json")
        .arg(root().join("messages.db"))
        .arg(sql)
        .output()
        .ok()
        .and_then(|out| serde_json::from_slice(&out.stdout).ok())
        .unwrap_or_default()
}

/// Forms a bot showed in the chat (checkboxes, pickers, a confirm button) that the person has
/// not answered yet: nothing from them in that thread since the form appeared.
fn open_forms(since: u128) -> HashMap<String, Question> {
    let rows = sqlite_json(&format!(
        "select w.thread_id, w.json from messages w \
         where w.kind='widget' and w.at > {since} \
         and w.at = (select max(at) from messages x where x.thread_id = w.thread_id and x.kind = 'widget') \
         and not exists (select 1 from messages u where u.thread_id = w.thread_id and u.role = 'user' and u.at > w.at)"
    ));
    let mut open = HashMap::new();
    for row in rows {
        let thread = row["thread_id"].as_str().unwrap_or("").to_string();
        let msg: Value = serde_json::from_str(row["json"].as_str().unwrap_or("")).unwrap_or_default();
        let widget = &msg["widget"];
        if !widget["settled"].is_null() {
            continue; // answered already
        }
        let root = &widget["root"];
        let mut options = Vec::new();
        let mut asks = !root["confirm"].is_null();
        collect_choices(root, &mut options, &mut asks);
        if !asks {
            continue; // a status card or a chart, nothing to answer
        }
        let title = root["title"].as_str().unwrap_or("Waiting for you").to_string();
        let text = root["caption"].as_str().unwrap_or("").to_string();
        open.insert(
            thread,
            Question {
                key: msg["id"].as_str().unwrap_or("").to_string(),
                title: title.clone(),
                text: if text.is_empty() { title } else { text },
                options,
                after_turn: true,
                request_id: None,
                tool: false,
                form: Some(serde_json::json!({
                    "messageId": msg["id"],
                    "rev": widget["rev"].as_u64().unwrap_or(0),
                    "root": root,
                })),
            },
        );
    }
    open
}

/// The things the person can pick in a form, as short lines.
fn collect_choices(node: &Value, out: &mut Vec<String>, asks: &mut bool) {
    let label = node["label"].as_str().unwrap_or("");
    match node["type"].as_str().unwrap_or("") {
        "Checkbox" => {
            *asks = true;
            out.push(format!("☐ {label}"));
        }
        "Select" | "RadioGroup" => {
            *asks = true;
            let opts: Vec<&str> = node["options"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|o| o["label"].as_str())
                .collect();
            if label.is_empty() {
                out.extend(opts.iter().map(|o| format!("○ {o}")));
            } else {
                out.push(format!("{label}: {}", opts.join(" / ")));
            }
        }
        "DatePicker" | "TimePicker" | "DayPicker" | "Input" | "Textarea" => {
            *asks = true;
            if !label.is_empty() {
                out.push(format!("✎ {label}"));
            }
        }
        "Button" => {
            *asks = true;
            if !label.is_empty() {
                out.push(format!("▸ {label}"));
            }
        }
        "ListView" if node["name"].is_string() => *asks = true,
        _ => {}
    }
    for child in node["children"].as_array().into_iter().flatten() {
        collect_choices(child, out, asks);
    }
}

/// Thread titles come from the first message, which may start with markup like <pasted-text>.
fn clean_title(raw: &str) -> Option<String> {
    let mut out = String::new();
    let mut in_tag = false;
    for c in raw.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    let out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    (!out.is_empty()).then(|| out.chars().take(60).collect())
}

fn modified_ms(path: &PathBuf) -> Option<u64> {
    let t = fs::metadata(path).ok()?.modified().ok()?;
    Some(t.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_millis() as u64)
}

/// "2026-10-21T15:03:39.733Z" as ms since the epoch (UTC only, which is all OpenMausBot writes).
fn iso_ms(text: &str) -> Option<u64> {
    let b = text.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[10] != b'T' {
        return None;
    }
    let num = |r: std::ops::Range<usize>| text.get(r)?.parse::<i64>().ok();
    let (y, m, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (hh, mm, ss) = (num(11..13)?, num(14..16)?, num(17..19)?);
    let ms = if b.get(19) == Some(&b'.') { num(20..23).unwrap_or(0) } else { 0 };
    // Days from the civil date (Howard Hinnant's algorithm).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    let total = ((days * 24 + hh) * 60 + mm) * 60 + ss;
    u64::try_from(total * 1000 + ms).ok()
}

fn modified_ago(path: &PathBuf) -> Option<Duration> {
    fs::metadata(path).ok()?.modified().ok()?.elapsed().ok()
}

/// A file's identity for caching: it changed if its mtime or length did.
type Stamp = (Option<SystemTime>, u64);

fn stamp(path: &PathBuf) -> Stamp {
    fs::metadata(path).map(|m| (m.modified().ok(), m.len())).unwrap_or((None, 0))
}

/// Polling runs every second; most of the time nothing on disk has moved.
#[derive(Default)]
struct Cache {
    bots: Option<(Stamp, Vec<Value>)>,
    turns: HashMap<PathBuf, (Stamp, Option<Turn>)>,
    questions: Option<((Stamp, Stamp), HashMap<String, Question>)>,
}

static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

fn cached_bots(cache: &mut Cache) -> Vec<Value> {
    let path = root().join("bots.json");
    let now = stamp(&path);
    if let Some((s, bots)) = &cache.bots {
        if *s == now {
            return bots.clone();
        }
    }
    let bots: Vec<Value> = fs::read_to_string(&path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    cache.bots = Some((now, bots.clone()));
    bots
}

fn cached_turn(cache: &mut Cache, log: &PathBuf) -> Option<Turn> {
    let now = stamp(log);
    if let Some((s, turn)) = cache.turns.get(log) {
        if *s == now {
            return turn.clone();
        }
    }
    let turn = latest_turn(log);
    cache.turns.insert(log.clone(), (now, turn.clone()));
    turn
}

fn cached_questions(cache: &mut Cache) -> HashMap<String, Question> {
    let db = root().join("messages.db");
    let now = (stamp(&db), stamp(&root().join("messages.db-wal")));
    if let Some((s, q)) = &cache.questions {
        if *s == now {
            return q.clone();
        }
    }
    let q = open_questions();
    cache.questions = Some((now, q.clone()));
    q
}

pub fn snapshot() -> (Vec<AgentInfo>, Vec<InboxItem>) {
    let mut agents = Vec::new();
    let mut inbox = Vec::new();
    let mut guard = CACHE.lock().unwrap();
    let cache = guard.get_or_insert_with(Cache::default);
    let bots = cached_bots(cache);
    let mut questions: Option<HashMap<String, Question>> = None;

    for bot in &bots {
        let name = bot["name"].as_str().unwrap_or("Bot").to_string();
        let bot_id = bot["id"].as_str().unwrap_or("").to_string();
        for task in bot["tasks"].as_array().into_iter().flatten() {
            let Some(thread) = task["threadId"].as_str() else { continue };
            let log = root().join("events").join(format!("{thread}.ndjson"));
            if !modified_ago(&log).is_some_and(|age| age < RECENT) {
                continue;
            }
            let Some(turn) = cached_turn(cache, &log) else { continue };
            let mut status = turn.status;
            if status == "working" && modified_ago(&log).is_some_and(|age| age > STALLED) {
                status = "idle";
            }
            let questions = questions.get_or_insert_with(|| cached_questions(cache));
            let question = questions
                .remove(thread)
                .filter(|q| status == "working" || (q.after_turn && status == "done"));
            if question.is_some() {
                status = "needs_you";
            }

            let kind = if task["lastInstanceId"].as_str() == Some("codex") { "codex" } else { "claude" };
            let title = task["title"].as_str().and_then(clean_title);
            let agent = AgentInfo {
                id: format!("omb:{thread}"),
                name: name.clone(),
                kind: kind.into(),
                project: "OpenMausBot".into(),
                cwd: task["cwd"].as_str().unwrap_or("").to_string(),
                status: status.into(),
                title: title.clone(),
                activity: turn.activity.clone().filter(|_| status == "working"),
                since: match status {
                    "working" | "needs_you" => iso_ms(&turn.started_at),
                    "done" => iso_ms(&turn.completed_at),
                    _ => None,
                }
                .or_else(|| modified_ms(&log)),
                opened_by: task["openedBy"]["name"].as_str().map(str::to_string),
            };
            let base = InboxItem {
                id: String::new(),
                agent_id: agent.id.clone(),
                agent_name: name.clone(),
                kind: "question".into(),
                title: title.clone().unwrap_or_else(|| name.clone()),
                project: "OpenMausBot".into(),
                question: String::new(),
                raw_question: String::new(),
                command: None,
                options: vec![],
                free_text_option: None,
                message: None,
                form: None,
            };
            if let Some(q) = question {
                if q.after_turn {
                    // A form: its title is the question, the caption and choices sit under it.
                    let mut lines = Vec::new();
                    if q.text != q.title && !q.text.is_empty() {
                        lines.push(q.text.clone());
                    }
                    if q.form.is_none() {
                        lines.extend(q.options.iter().cloned());
                    }
                    inbox.push(InboxItem {
                        id: format!("{}:form:{}", agent.id, q.key),
                        question: q.title,
                        message: (!lines.is_empty()).then(|| lines.join("\n")),
                        form: q.form.map(|mut f| {
                            f["botId"] = bot_id.clone().into();
                            f["threadId"] = thread.into();
                            f
                        }),
                        ..base
                    });
                } else {
                    let choices = (!q.options.is_empty())
                        .then(|| q.options.iter().map(|o| format!("• {o}")).collect::<Vec<_>>().join("\n"));
                    inbox.push(InboxItem {
                        id: format!("{}:ask:{}", agent.id, turn.turn_id),
                        question: if q.text.is_empty() { q.title } else { q.text },
                        message: choices,
                        ..base
                    });
                }
            } else if status == "done" {
                inbox.push(InboxItem {
                    id: format!("{}:done:{}{}", agent.id, turn.turn_id, turn.started_at),
                    kind: "done".into(),
                    question: "Finished".into(),
                    message: turn.last_text,
                    ..base
                });
            }
            agents.push(agent);
        }
    }
    (agents, inbox)
}

// ---- Talking back to OpenMausBot ----------------------------------------------------------

pub const NOT_PAIRED: &str = "omb:not-paired";

/// The paired session, kept next to Side Star's own settings and readable only by this user.
fn session_path() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default())
        .join("Library/Application Support/Side Star/openmausbot-session")
}

fn session() -> Option<String> {
    let token = fs::read_to_string(session_path()).ok()?.trim().to_string();
    token.starts_with("omb_sess_").then_some(token)
}

pub fn paired() -> bool {
    session().is_some()
}

pub fn unpair() {
    let _ = fs::remove_file(session_path());
}

static PORT: Mutex<Option<u16>> = Mutex::new(None);

/// Ports the running OpenMausBot server listens on, from its lease file.
fn candidate_ports() -> Vec<u16> {
    let mut ports = vec![8799];
    let pid = fs::read_to_string(root().join("openmausbot-server.lease"))
        .ok()
        .and_then(|l| serde_json::from_str::<Value>(&l).ok())
        .and_then(|l| l["pid"].as_u64());
    if let Some(pid) = pid {
        if let Ok(out) = Command::new("/usr/sbin/lsof")
            .args(["-a", "-nP", "-iTCP", "-sTCP:LISTEN", "-Fn", "-p", &pid.to_string()])
            .output()
        {
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                if let Some(port) = line.strip_prefix("n127.0.0.1:").and_then(|p| p.parse().ok()) {
                    if !ports.contains(&port) {
                        ports.push(port);
                    }
                }
            }
        }
    }
    ports
}

/// One request to OpenMausBot through curl. The token and body go in on stdin, never on the
/// command line where other processes could see them.
fn call(port: u16, method: &str, path: &str, token: Option<&str>, body: Option<&Value>) -> Result<(u16, Value), String> {
    let quote = |v: &str| format!("\"{}\"", v.replace('\\', "\\\\").replace('"', "\\\""));
    let mut config = format!(
        "url = {}\nrequest = {}\nsilent\nshow-error\nmax-time = 15\nwrite-out = \"\\n%{{http_code}}\"\n",
        quote(&format!("http://127.0.0.1:{port}{path}")),
        quote(method)
    );
    if let Some(t) = token {
        config += &format!("header = {}\n", quote(&format!("authorization: Bearer {t}")));
    }
    if let Some(b) = body {
        config += "header = \"content-type: application/json\"\n";
        config += &format!("data-binary = {}\n", quote(&b.to_string()));
    }
    use std::io::Write;
    let mut child = Command::new("/usr/bin/curl")
        .args(["-K", "-"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    child.stdin.take().unwrap().write_all(config.as_bytes()).map_err(|e| e.to_string())?;
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&out.stdout);
    let (body, code) = text.rsplit_once('\n').unwrap_or(("", &text));
    let code: u16 = code.trim().parse().unwrap_or(0);
    if code == 0 {
        return Err("OpenMausBot is not running".into());
    }
    Ok((code, serde_json::from_str(body).unwrap_or(Value::Null)))
}

/// The port of OpenMausBot's main server: the one that knows about sessions.
fn port() -> Result<u16, String> {
    if let Some(p) = *PORT.lock().unwrap() {
        return Ok(p);
    }
    for p in candidate_ports() {
        if let Ok((200, v)) = call(p, "GET", "/api/auth/session", None, None) {
            if v["environmentId"].is_string() {
                *PORT.lock().unwrap() = Some(p);
                return Ok(p);
            }
        }
    }
    Err("OpenMausBot is not running".into())
}

fn request(method: &str, path: &str, body: Value) -> Result<Value, String> {
    let token = session().ok_or(NOT_PAIRED)?;
    let port = port()?;
    let (code, reply) = call(port, method, path, Some(&token), Some(&body)).inspect_err(|_| {
        *PORT.lock().unwrap() = None;
    })?;
    match code {
        200..=299 => Ok(reply),
        401 => {
            unpair();
            Err(NOT_PAIRED.into())
        }
        _ => Err(reply["error"].as_str().map(str::to_string).unwrap_or_else(|| format!("OpenMausBot said {code}"))),
    }
}

/// Trades a pairing code from OpenMausBot ("Pair a device") for a session of our own.
pub fn pair(code: &str) -> Result<(), String> {
    let port = port()?;
    let body = serde_json::json!({ "code": code.trim(), "label": "Side Star" });
    let (code, reply) = call(port, "POST", "/api/auth/pair", None, Some(&body))?;
    let token = reply["token"].as_str().filter(|_| code == 200).ok_or_else(|| {
        reply["error"].as_str().unwrap_or("That code did not work").to_string()
    })?;
    let path = session_path();
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    fs::write(&path, token).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

fn thread_of(agent_id: &str) -> &str {
    agent_id.strip_prefix("omb:").unwrap_or(agent_id)
}

fn bot_of(thread: &str) -> Result<String, String> {
    let bots: Value = fs::read_to_string(root().join("bots.json"))
        .ok()
        .and_then(|b| serde_json::from_str(&b).ok())
        .unwrap_or_default();
    let list = bots.as_array().cloned().or_else(|| bots["bots"].as_array().cloned()).unwrap_or_default();
    list.iter()
        .find(|b| b["tasks"].as_array().into_iter().flatten().any(|t| t["threadId"] == thread))
        .and_then(|b| b["id"].as_str().map(str::to_string))
        .ok_or_else(|| "That conversation is gone from OpenMausBot".into())
}

fn send_text(thread: &str, text: &str) -> Result<(), String> {
    let bot = bot_of(thread)?;
    request("POST", &format!("/api/bots/{bot}/messages"), serde_json::json!({ "text": text, "threadId": thread }))
        .map(|_| ())
}

/// Picks one option of a live question or permission request, or of a question card.
pub fn answer_option(agent_id: &str, option: usize) -> Result<(), String> {
    let thread = thread_of(agent_id);
    let q = open_questions().remove(thread).ok_or("This was already answered")?;
    let answer = q.options.get(option).cloned().ok_or("That option is gone")?;
    match &q.request_id {
        Some(id) => {
            let mut body = serde_json::json!({ "requestId": id });
            if q.tool {
                body["behavior"] = if answer == "Deny" { "deny" } else { "allow" }.into();
            } else {
                body["behavior"] = "answer".into();
                body["message"] = answer.into();
            }
            request("POST", &format!("/api/threads/{thread}/respond"), body).map(|_| ())
        }
        None => send_text(thread, &answer),
    }
}

/// A written reply: answers an open question, or else goes to the chat as a new message.
pub fn answer_text(agent_id: &str, text: &str) -> Result<(), String> {
    let thread = thread_of(agent_id);
    if let Some(Question { request_id: Some(id), tool: false, .. }) = open_questions().remove(thread) {
        let body = serde_json::json!({ "requestId": id, "behavior": "answer", "message": text });
        return request("POST", &format!("/api/threads/{thread}/respond"), body).map(|_| ());
    }
    send_text(thread, text)
}

/// Presses a button of a form (its confirm, or one of its own), with what was filled in.
pub fn press(form: &Value, reference: &str, values: Value, other: Value) -> Result<(), String> {
    let thread = form["threadId"].as_str().ok_or("Not an OpenMausBot form")?;
    let bot = form["botId"].as_str().ok_or("Not an OpenMausBot form")?;
    let mut action = serde_json::json!({
        "messageId": form["messageId"],
        "ref": reference,
        "rev": form["rev"],
        "values": values,
    });
    if other.as_object().is_some_and(|o| !o.is_empty()) {
        action["other"] = other;
    }
    let send_id = format!("side-star-{}", SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    request(
        "POST",
        &format!("/api/bots/{bot}/messages"),
        serde_json::json!({ "threadId": thread, "sendId": send_id, "widgetAction": action }),
    )
    .map(|_| ())
}

/// Stops what the bot is doing in this conversation, like its own Stop button.
pub fn interrupt(agent_id: &str) -> Result<(), String> {
    let thread = thread_of(agent_id);
    let bot = bot_of(thread)?;
    request("POST", &format!("/api/bots/{bot}/interrupt"), serde_json::json!({ "threadId": thread })).map(|_| ())
}

pub fn is_omb(agent_id: &str) -> bool {
    agent_id.starts_with("omb:")
}

pub fn open() -> Result<(), String> {
    Command::new("open")
        .args(["-a", "OpenMausBot"])
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod live {
    #[test]
    #[ignore = "reads ~/.openmausbot"]
    fn print_openmausbot_snapshot() {
        let (agents, inbox) = super::snapshot();
        for a in agents {
            println!("{} | {} | {:?} | {:?} | {:?} | side={:?}", a.name, a.status, a.title, a.activity, a.since, a.opened_by);
        }
        for i in inbox {
            println!("{} | {} | {}", i.kind, i.question, i.message.unwrap_or_default().chars().take(80).collect::<String>());
        }
    }
}

/// How a bot looks in OpenMausBot: its photo, or its colour.
#[derive(serde::Serialize, Clone, PartialEq)]
pub struct Look {
    pub name: String,
    pub color: String,
    /// `data:image/png;base64,...`, a small copy of the uploaded photo.
    pub photo: Option<String>,
}

/// A 64px copy of an attachment, made once with `sips` and kept in the caches folder.
fn thumbnail(file: &str) -> Option<String> {
    if file.is_empty() || file.contains('/') || file.contains("..") {
        return None;
    }
    let source = root().join("attachments").join(file);
    let dir = PathBuf::from(std::env::var("HOME").unwrap_or_default()).join("Library/Caches/Side Star/omb-avatars");
    let thumb = dir.join(file);
    let fresh = match (modified_ms(&thumb), modified_ms(&source)) {
        (Some(t), Some(s)) => t >= s,
        _ => false,
    };
    if !fresh {
        fs::create_dir_all(&dir).ok()?;
        let ok = Command::new("/usr/bin/sips")
            .args(["-s", "format", "png", "-Z", "64"])
            .arg(&source)
            .arg("--out")
            .arg(&thumb)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if !ok {
            return None;
        }
    }
    fs::read(&thumb).ok().map(|d| format!("data:image/png;base64,{}", crate::grokbot::b64(&d)))
}

pub fn looks() -> Vec<Look> {
    let bots: Vec<Value> = fs::read_to_string(root().join("bots.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    bots.iter()
        .filter_map(|b| {
            let name = b["name"].as_str()?.to_string();
            let photo = b["avatarUrl"]
                .as_str()
                .and_then(|u| u.rsplit('/').next())
                .and_then(thumbnail);
            Some(Look {
                name,
                color: b["color"].as_str().unwrap_or("green").to_string(),
                photo,
            })
        })
        .collect()
}
