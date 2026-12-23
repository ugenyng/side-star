//! Other desktop apps shown as balls in the dock (Grok Bot, Muse).
//!
//! There is no API to ask them whether they are busy, so this guesses from CPU:
//! once a second it sums `%cpu` over every process inside the app bundle, and a
//! [`Hysteresis`] turns that noisy number into a steady working / idle state.

use crate::herdr::AgentInfo;
use std::collections::VecDeque;
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub struct ExternalApp {
    pub key: &'static str,
    pub name: &'static str,
    /// Every process whose executable lives under this path belongs to the app.
    pub bundle: &'static str,
    /// Summed CPU % that, averaged over [`ENTER_SECS`], means it is generating.
    pub enter: f32,
    /// Summed CPU % that, sustained for [`EXIT_SECS`], means it went quiet.
    pub exit: f32,
}

/// Thresholds come from a 60 s sample: Grok Bot ran 40–120 % while answering;
/// Muse sat at 0–2 % idle and 6–9 % (spikes to 22 %) while chatting.
pub const APPS: &[ExternalApp] = &[
    ExternalApp { key: "grok-bot", name: "Grok Bot", bundle: "/Applications/Grok Bot.app/", enter: 30.0, exit: 15.0 },
    ExternalApp { key: "muse", name: "Muse", bundle: "/Applications/Muse.app/", enter: 5.0, exit: 3.0 },
];

const ENTER_SECS: usize = 3;
/// Muse goes quiet for a few seconds between bursts while it writes, so leave working slowly.
const EXIT_SECS: usize = 8;

/// Working once the last `ENTER_SECS` samples average above `enter`;
/// idle again only after `EXIT_SECS` samples in a row below `exit`.
pub struct Hysteresis {
    enter: f32,
    exit: f32,
    recent: VecDeque<f32>,
    quiet: usize,
    pub working: bool,
}

impl Hysteresis {
    pub fn new(enter: f32, exit: f32) -> Self {
        Self { enter, exit, recent: VecDeque::new(), quiet: 0, working: false }
    }

    /// Feeds one sample; returns true when the state flipped.
    pub fn push(&mut self, cpu: f32) -> bool {
        self.recent.push_back(cpu);
        if self.recent.len() > ENTER_SECS {
            self.recent.pop_front();
        }
        self.quiet = if cpu < self.exit { self.quiet + 1 } else { 0 };
        let before = self.working;
        if !self.working {
            let avg = self.recent.iter().sum::<f32>() / self.recent.len() as f32;
            self.working = self.recent.len() == ENTER_SECS && avg > self.enter;
        } else if self.quiet >= EXIT_SECS {
            self.working = false;
        }
        before != self.working
    }

    fn reset(&mut self) {
        self.recent.clear();
        self.quiet = 0;
        self.working = false;
    }
}

struct Live {
    running: bool,
    detector: Hysteresis,
    since: u64,
}

static STATE: OnceLock<Mutex<Vec<Live>>> = OnceLock::new();

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Summed CPU % per app in [`APPS`], or None when no process of it runs.
fn sample() -> Vec<Option<f32>> {
    let out = Command::new("ps").args(["-axo", "%cpu=,comm="]).output();
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    let mut sums: Vec<Option<f32>> = vec![None; APPS.len()];
    for line in text.lines() {
        let line = line.trim_start();
        let Some((cpu, comm)) = line.split_once(' ') else { continue };
        let Ok(cpu) = cpu.parse::<f32>() else { continue };
        if let Some(i) = APPS.iter().position(|a| comm.trim_start().starts_with(a.bundle)) {
            *sums[i].get_or_insert(0.0) += cpu;
        }
    }
    sums
}

/// Starts the once-a-second sampler.
pub fn spawn_sampler() {
    let state = STATE.get_or_init(|| {
        Mutex::new(APPS.iter().map(|a| Live { running: false, detector: Hysteresis::new(a.enter, a.exit), since: now_ms() }).collect())
    });
    std::thread::spawn(move || loop {
        let sums = sample();
        if let Ok(mut live) = state.lock() {
            for (l, cpu) in live.iter_mut().zip(sums) {
                match cpu {
                    Some(cpu) => {
                        if !l.running {
                            l.running = true;
                            l.since = now_ms();
                        }
                        if l.detector.push(cpu) {
                            l.since = now_ms();
                        }
                    }
                    None => {
                        l.running = false;
                        l.detector.reset();
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_secs(1));
    });
}

/// The running apps as dock agents, with ids like `app:muse`.
pub fn snapshot() -> Vec<AgentInfo> {
    let Some(state) = STATE.get() else { return vec![] };
    let Ok(live) = state.lock() else { return vec![] };
    APPS.iter()
        .zip(live.iter())
        .filter(|(_, l)| l.running)
        .map(|(a, l)| AgentInfo {
            id: format!("app:{}", a.key),
            name: a.name.to_string(),
            kind: a.key.to_string(),
            project: "App".to_string(),
            cwd: String::new(),
            status: if l.detector.working { "working" } else { "idle" }.to_string(),
            title: Some("Click to open".to_string()),
            activity: None,
            since: Some(l.since),
            opened_by: None,
        })
        .collect()
}

/// Whether the app with this key is busy right now by CPU.
pub fn busy(key: &str) -> bool {
    let Some(state) = STATE.get() else { return false };
    let Ok(live) = state.lock() else { return false };
    APPS.iter().zip(live.iter()).any(|(a, l)| a.key == key && l.running && l.detector.working)
}

pub fn is_app(id: &str) -> bool {
    id.starts_with("app:")
}

/// Brings the app forward (`open -a`), launching it if needed.
pub fn open(id: &str) -> Result<(), String> {
    let key = id.trim_start_matches("app:");
    let app = APPS.iter().find(|a| a.key == key).ok_or_else(|| format!("unknown app {id}"))?;
    Command::new("open").args(["-a", app.name]).spawn().map(|_| ()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::{Hysteresis, EXIT_SECS};

    #[test]
    fn needs_a_sustained_average_to_start() {
        let mut h = Hysteresis::new(30.0, 15.0);
        assert!(!h.push(60.0)); // one spike is not enough
        assert!(!h.push(2.0));
        assert!(!h.push(2.0));
        assert!(!h.working);
        assert!(!h.push(40.0));
        assert!(!h.push(40.0));
        assert!(h.push(40.0));
        assert!(h.working);
    }

    #[test]
    fn stays_working_through_short_dips() {
        let mut h = Hysteresis::new(30.0, 15.0);
        for _ in 0..3 {
            h.push(60.0);
        }
        for _ in 1..EXIT_SECS {
            h.push(5.0);
        }
        h.push(20.0); // between thresholds resets the quiet count
        for _ in 1..EXIT_SECS {
            h.push(5.0);
        }
        assert!(h.working);
        assert!(h.push(5.0));
        assert!(!h.working);
    }
}
