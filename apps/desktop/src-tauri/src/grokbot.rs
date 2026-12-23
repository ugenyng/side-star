//! Grok Bot's bots and what each one is doing, read from the Grok Bot app's own local cache.
//!
//! Grok Bot (Electron) persists UI slices under
//! `~/Library/Application Support/Grok Bot/sand-client-persistence/<base32(key)>.blob`,
//! plain JSON without credentials:
//! - `...roster.last-roster`: every bot with name, avatar, `lastActivityAt`, `hasUnread`,
//!   `awaitingUserResponse`.
//! - `...transcript.replicas.<bot id>`: the bot's recent messages. A message you sent
//!   (`role: "user"`) that has no reply after it means the bot is still on it.
//! - `...selection.last-agent`: the chat currently open in the window.
//!
//! NEVER read `sand-secrets.json`, `Cookies` or `box-secrets-push-state.v1.json`.

use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// A question without a reply for longer than this is treated as abandoned, not in progress.
const PENDING_MS: u64 = 15 * 60_000;
/// How long a fresh message counts as being answered whatever the CPU says.
const GRACE_MS: u64 = 20_000;
/// While the app itself is busy, a bot whose chat moved this recently is the one working.
const LIVE_MS: u64 = 45_000;
/// An unread reply older than this is old news, not something that just finished.
const DONE_MS: u64 = 2 * 3_600_000;
/// Only chats touched this recently are opened to look for an unanswered message.
const FRESH: Duration = Duration::from_secs(20 * 60);

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Head {
    pub id: String,
    pub name: String,
    pub color: String,
    /// `data:image/png;base64,...` for bots with an uploaded photo.
    pub photo: Option<String>,
    /// `needs_you`, `working`, `done` (a reply you have not read) or `idle`.
    pub status: String,
    /// When the bot last did something, ms since the epoch.
    pub since: u64,
    /// The start of its latest message.
    pub preview: Option<String>,
    pub selected: bool,
    /// Unread messages.
    pub unread: u64,
    /// For a group chat, the first few members' colours.
    pub members: Vec<String>,
}

fn root() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support/Grok Bot"))
}

fn b32decode(s: &str) -> Option<String> {
    let mut bits: u64 = 0;
    let mut n = 0;
    let mut out = Vec::new();
    for c in s.bytes() {
        let v = match c {
            b'a'..=b'z' => c - b'a',
            b'A'..=b'Z' => c - b'A',
            b'2'..=b'7' => c - b'2' + 26,
            _ => return None,
        } as u64;
        bits = (bits << 5) | v;
        n += 5;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
            bits &= (1 << n) - 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Every slice in the folder by its decoded key.
fn slices(dir: &Path) -> HashMap<String, PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else { return HashMap::new() };
    rd.flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let key = b32decode(name.strip_suffix(".blob")?)?;
            Some((key, e.path()))
        })
        .collect()
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

fn find<'a>(all: &'a HashMap<String, PathBuf>, suffix: &str) -> Option<&'a PathBuf> {
    all.iter().find(|(k, _)| k.ends_with(suffix)).map(|(_, p)| p)
}

fn fresh(path: &Path) -> bool {
    std::fs::metadata(path).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age < FRESH)
}

pub fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(data.len() * 4 / 3 + 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                s.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// When you sent a message the bot has not answered yet, from its transcript entries.
pub fn unanswered(entries: &[Value]) -> Option<u64> {
    let last = entries.iter().rev().find(|e| matches!(e["kind"].as_str(), Some("message" | "send-message")))?;
    let mine = last["kind"] == "message"
        && last["role"] == "user"
        && !last["id"].as_str().unwrap_or("").starts_with("agent-inbound");
    mine.then(|| last["timestampMs"].as_u64()).flatten()
}

/// One bot's status from its roster row, its unanswered message (if any) and whether the app is busy.
pub fn status(row: &Value, asked_at: Option<u64>, app_busy: bool, now: u64) -> &'static str {
    let truthy = |v: &Value| !(v.is_null() || v == &Value::Bool(false));
    let last = row["lastActivityAt"].as_u64().unwrap_or(0);
    // Grok Bot writes its cache only every few minutes, so the reply usually lands on disk
    // long after it was shown. Past a short grace, trust the app's CPU: busy means it is
    // still streaming; quiet means the reply has most likely arrived.
    let asked = asked_at.map(|t| now.saturating_sub(t)).filter(|&age| age < PENDING_MS);
    if truthy(&row["awaitingUserResponse"]) {
        "needs_you"
    } else if asked.is_some_and(|age| age < GRACE_MS) || (app_busy && (asked.is_some() || now.saturating_sub(last) < LIVE_MS)) {
        "working"
    } else if asked.is_some() || (row["hasUnread"] == Value::Bool(true) && now.saturating_sub(last) < DONE_MS) {
        "done"
    } else {
        "idle"
    }
}

/// Every bot in the sidebar, the busiest and most recent first.
pub fn heads(app_busy: bool) -> Vec<Head> {
    let Some(root) = root() else { return vec![] };
    let all = slices(&root.join("sand-client-persistence"));
    let Some(roster) = find(&all, ".roster.last-roster").and_then(|p| read_json(p)) else { return vec![] };
    let selected = find(&all, ".selection.last-agent")
        .and_then(|p| read_json(p))
        .and_then(|v| v["value"]["agentId"].as_str().map(String::from));
    let now = now_ms();
    let rows: Vec<&Value> = roster["value"]["rows"].as_array().into_iter().flatten().collect();
    let color = |r: &Value| r["avatarColor"].as_str().unwrap_or("").to_string();
    let mut out: Vec<Head> = rows
        .iter()
        .filter(|r| r["isHiddenFromSidebar"] != Value::Bool(true) && r["isRemovedFromSidebar"] != Value::Bool(true))
        .map(|r| {
            let id = r["id"].as_str().unwrap_or("").to_string();
            let asked_at = find(&all, &format!(".transcript.replicas.{id}"))
                .filter(|p| fresh(p))
                .and_then(|p| read_json(p))
                .and_then(|t| t["value"]["entries"].as_array().and_then(|e| unanswered(e)));
            let photo = r["avatarPhoto"]["key"]
                .as_str()
                .filter(|k| k.chars().all(|c| c.is_ascii_alphanumeric()))
                .and_then(|k| std::fs::read(root.join("roster-avatars").join(k)).ok())
                .map(|d| format!("data:image/png;base64,{}", b64(&d)));
            let preview = r["lastEntry"]["text"].as_str().map(|t| t.chars().take(120).collect::<String>());
            Head {
                status: status(r, asked_at, app_busy, now).to_string(),
                since: r["lastActivityAt"].as_u64().unwrap_or(0).max(asked_at.unwrap_or(0)),
                selected: Some(id.as_str()) == selected.as_deref(),
                name: r["name"].as_str().unwrap_or("Grok Bot").to_string(),
                color: color(r),
                unread: r["unreadCount"].as_u64().unwrap_or(0),
                members: r["memberIds"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|m| rows.iter().find(|x| x["id"] == *m))
                    .map(|x| color(x))
                    .filter(|c| !c.is_empty())
                    .take(3)
                    .collect(),
                photo,
                preview,
                id,
            }
        })
        .collect();
    let rank = |s: &str| ["needs_you", "working", "done", "idle"].iter().position(|x| *x == s).unwrap_or(4);
    out.sort_by(|a, b| rank(&a.status).cmp(&rank(&b.status)).then(b.since.cmp(&a.since)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn decodes_blob_names() {
        assert_eq!(b32decode("onqw4za").as_deref(), Some("sand"));
        assert_eq!(b64(b"hi!?"), "aGkhPw==");
    }

    #[test]
    fn an_unanswered_message_means_working() {
        let asked = [json!({"kind": "send-message", "timestampMs": 1}), json!({"kind": "message", "role": "user", "id": "t2u", "timestampMs": 5})];
        assert_eq!(unanswered(&asked), Some(5));
        let answered = [asked[1].clone(), json!({"kind": "send-message", "timestampMs": 9})];
        assert_eq!(unanswered(&answered), None);
        // A message another bot forwarded is not one you are waiting on.
        let inbound = [json!({"kind": "message", "role": "user", "id": "agent-inbound-x", "timestampMs": 5})];
        assert_eq!(unanswered(&inbound), None);
    }

    #[test]
    fn status_prefers_questions_then_work_then_unread() {
        let now = 100_000_000;
        assert_eq!(status(&json!({"awaitingUserResponse": {"x": 1}}), None, false, now), "needs_you");
        assert_eq!(status(&json!({"hasUnread": true}), Some(now - 1_000), false, now), "working");
        assert_eq!(status(&json!({}), Some(now - 60_000), true, now), "working");
        assert_eq!(status(&json!({}), Some(now - 60_000), false, now), "done");
        let unread = json!({"hasUnread": true, "lastActivityAt": now - 60_000});
        assert_eq!(status(&unread, Some(now - PENDING_MS - 1), false, now), "done");
        assert_eq!(status(&json!({"hasUnread": true, "lastActivityAt": now - DONE_MS - 1}), None, false, now), "idle");
        assert_eq!(status(&json!({"lastActivityAt": now - 5_000}), None, true, now), "working");
        assert_eq!(status(&json!({"lastActivityAt": now - 5_000}), None, false, now), "idle");
    }
}
