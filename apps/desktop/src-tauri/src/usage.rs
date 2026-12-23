//! Plan limits for the usage block: Claude from its usage API, Codex and Grok from their own logs.

use serde::Serialize;
use serde_json::Value;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Serialize, Clone)]
pub struct Window {
    /// Window length in minutes: 300 is the 5-hour limit, 10080 the weekly one.
    pub minutes: u32,
    /// Percent of the window used, 0–100.
    pub used: f64,
    /// When it resets: an ISO date or Unix seconds, as each source reports it.
    pub resets: Value,
}

#[derive(Serialize, Clone)]
pub struct Limits {
    pub source: &'static str,
    pub windows: Vec<Window>,
}

/// Claude's API is asked at most this often; the block polls more often than that.
const CLAUDE_EVERY: Duration = Duration::from_secs(120);
static CLAUDE: Mutex<Option<(Instant, Option<Limits>)>> = Mutex::new(None);

pub fn limits() -> Vec<Limits> {
    let mut out = Vec::new();
    if let Some(c) = claude_cached() {
        out.push(c);
    }
    if let Some(c) = codex() {
        out.push(c);
    }
    if let Some(c) = grok() {
        out.push(c);
    }
    out
}

fn claude_cached() -> Option<Limits> {
    let mut slot = CLAUDE.lock().unwrap();
    if let Some((at, value)) = slot.as_ref() {
        if at.elapsed() < CLAUDE_EVERY {
            return value.clone();
        }
    }
    let fresh = claude();
    // A failed request keeps the last good numbers instead of blanking the block.
    let value = fresh.or_else(|| slot.as_ref().and_then(|(_, v)| v.clone()));
    *slot = Some((Instant::now(), value.clone()));
    value
}

/// The sign-in Claude Code keeps in the login keychain; the token goes to curl on stdin, never argv.
fn claude() -> Option<Limits> {
    let out = Command::new("/usr/bin/security")
        .args(["find-generic-password", "-s", "Claude Code-credentials", "-w"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let creds: Value = serde_json::from_slice(&out.stdout).ok()?;
    let token = creds["claudeAiOauth"]["accessToken"].as_str()?.to_string();

    let mut curl = Command::new("/usr/bin/curl")
        .args(["-s", "-m", "10", "-H", "@-", "https://api.anthropic.com/api/oauth/usage"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    {
        let mut stdin = curl.stdin.take()?;
        writeln!(stdin, "Authorization: Bearer {token}").ok()?;
        writeln!(stdin, "anthropic-beta: oauth-2025-04-20").ok()?;
    }
    let body = curl.wait_with_output().ok()?;
    let data: Value = serde_json::from_slice(&body.stdout).ok()?;
    let window = |key: &str, minutes: u32| {
        let w = &data[key];
        Some(Window { minutes, used: w["utilization"].as_f64()?, resets: w["resets_at"].clone() })
    };
    let windows: Vec<Window> = [window("five_hour", 300), window("seven_day", 10080)].into_iter().flatten().collect();
    (!windows.is_empty()).then_some(Limits { source: "claude", windows })
}

/// Codex writes its limits into every session log; the newest log has the latest numbers.
fn codex() -> Option<Limits> {
    let root = dirs_home()?.join(".codex/sessions");
    let file = newest_log(&root)?;
    let text = std::fs::read_to_string(file).ok()?;
    let limits = text.lines().rev().filter(|l| l.contains("\"rate_limits\"")).find_map(|l| {
        let v: Value = serde_json::from_str(l).ok()?;
        let r = v["payload"]["rate_limits"].clone();
        (r["primary"].is_object() || r["secondary"].is_object()).then_some(r)
    })?;
    let windows = ["primary", "secondary"]
        .iter()
        .filter_map(|k| {
            let w = &limits[*k];
            Some(Window {
                minutes: w["window_minutes"].as_u64()? as u32,
                used: w["used_percent"].as_f64()?,
                resets: w["resets_at"].clone(),
            })
        })
        .collect::<Vec<_>>();
    (!windows.is_empty()).then_some(Limits { source: "codex", windows })
}

/// Grok logs its weekly credit use each time it fetches billing; only the log's tail is read.
fn grok() -> Option<Limits> {
    use std::io::{Read, Seek, SeekFrom};
    const TAIL: u64 = 1 << 20;
    let mut file = std::fs::File::open(dirs_home()?.join(".grok/logs/unified.jsonl")).ok()?;
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(TAIL))).ok()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let config = text.lines().rev().filter(|l| l.contains("creditUsagePercent")).find_map(|l| {
        let v: Value = serde_json::from_str(l).ok()?;
        let c = v["ctx"]["config"].clone();
        c["creditUsagePercent"].is_number().then_some(c)
    })?;
    let period = &config["currentPeriod"];
    let minutes = match period["type"].as_str() {
        Some("USAGE_PERIOD_TYPE_DAILY") => 1440,
        Some("USAGE_PERIOD_TYPE_MONTHLY") => 43200,
        _ => 10080,
    };
    let window = Window { minutes, used: config["creditUsagePercent"].as_f64()?, resets: period["end"].clone() };
    Some(Limits { source: "grok", windows: vec![window] })
}

fn dirs_home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

/// sessions/YYYY/MM/DD/rollout-*.jsonl: look through the latest few days for the newest file.
fn newest_log(root: &Path) -> Option<PathBuf> {
    let sorted = |dir: &Path| -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(dir).map(|r| r.flatten().map(|e| e.path()).collect()).unwrap_or_default();
        v.sort();
        v.reverse();
        v
    };
    let mut days = Vec::new();
    'outer: for year in sorted(root) {
        for month in sorted(&year) {
            for day in sorted(&month) {
                days.push(day);
                if days.len() >= 3 {
                    break 'outer;
                }
            }
        }
    }
    days.iter()
        .flat_map(|d| sorted(d))
        .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
        .max_by_key(|p| p.metadata().and_then(|m| m.modified()).ok())
}

#[cfg(test)]
mod tests {
    /// Reads this Mac's real limits: `cargo test usage -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn reads_live_limits() {
        for l in super::limits() {
            println!("{} {}", l.source, serde_json::to_string(&l.windows).unwrap());
        }
    }
}
