mod apps;
mod display;
mod grokbot;
mod herdr;
pub mod hooks;
mod omb;
mod screen;
mod usage;

use serde::Deserialize;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::Duration;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
#[cfg(not(target_os = "macos"))]
use tauri::{PhysicalPosition, PhysicalSize};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

#[derive(Debug, Clone, Copy, Deserialize)]
struct HitRect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[derive(Default)]
struct OverlayState {
    hit_regions: Arc<Mutex<Vec<HitRect>>>,
    #[cfg(target_os = "macos")]
    display: Arc<display::Display>,
    last_front_app: Arc<Mutex<Option<String>>>,
}

/// OpenMausBot bots' photos and colours, for the faces of their main chats.
#[tauri::command]
async fn omb_looks() -> Vec<omb::Look> {
    tauri::async_runtime::spawn_blocking(omb::looks).await.unwrap_or_default()
}

#[tauri::command]
fn grok_bot_heads() -> Vec<grokbot::Head> {
    grokbot::heads(apps::busy("grok-bot"))
}

#[tauri::command]
async fn herdr_poll() -> herdr::Snapshot {
    tauri::async_runtime::spawn_blocking(|| {
        let mut snapshot = herdr::poll();
        let skip: Vec<(String, String)> = snapshot.agents.iter().map(|a| (a.kind.clone(), a.cwd.clone())).collect();
        let (agents, inbox) = hooks::snapshot(&skip);
        snapshot.agents.extend(agents);
        snapshot.inbox.extend(inbox);
        let (agents, inbox) = omb::snapshot();
        snapshot.agents.extend(agents);
        snapshot.inbox.extend(inbox);
        let mut apps = apps::snapshot();
        // Grok Bot's own status is its busiest bot's, not the app's CPU.
        if let Some(app) = apps.iter_mut().find(|a| a.id == "app:grok-bot") {
            if let Some(top) = grokbot::heads(app.status == "working").into_iter().next() {
                if top.status != "idle" {
                    app.status = top.status;
                    app.since = Some(top.since);
                    app.title = Some(top.name);
                }
            }
        }
        snapshot.agents.extend(apps);
        snapshot
    })
    .await
    .unwrap_or_else(|e| herdr::Snapshot {
        installed: true,
        server_running: false,
        agents: vec![],
        inbox: vec![],
        error: Some(e.to_string()),
    })
}

fn is_hook_agent(id: &str) -> bool {
    id.starts_with("hook:") || id.starts_with("pid:")
}

/// A message for an agent running in some other terminal: carry the conversation into herdr.
fn move_to_herdr(agent_id: &str, route: hooks::TextRoute, text: &str) -> Result<(), String> {
    let hooks::TextRoute::MoveToHerdr { kind, cwd, resume, kill } = route else { return Ok(()) };
    let args: Vec<String> = match (kind.as_str(), resume) {
        ("codex", Some(sid)) => vec!["resume".into(), sid],
        ("codex", None) => vec!["resume".into(), "--last".into()],
        (_, Some(sid)) => vec!["--resume".into(), sid],
        (_, None) => vec!["--continue".into()],
    };
    // Check first: the running session is only closed once there is somewhere to resume it.
    herdr::ready()?;
    hooks::stop_process(kill);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    herdr::start_agent(&kind, &cwd, &args, text)?;
    hooks::forget(agent_id);
    Ok(())
}

#[tauri::command]
async fn herdr_answer_option(agent_id: String, raw_question: String, option: usize) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        if omb::is_omb(&agent_id) {
            omb::answer_option(&agent_id, option)
        } else if is_hook_agent(&agent_id) {
            hooks::answer_option(&agent_id, &raw_question, option)
        } else {
            herdr::answer_option(&agent_id, &raw_question, option)
        }
    })
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn herdr_answer_text(agent_id: String, raw_question: Option<String>, text: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        if omb::is_omb(&agent_id) {
            omb::answer_text(&agent_id, &text)
        } else if is_hook_agent(&agent_id) {
            let route = hooks::answer_text(&agent_id, raw_question.as_deref(), &text)?;
            move_to_herdr(&agent_id, route, &text)
        } else {
            herdr::answer_text(&agent_id, raw_question.as_deref(), &text)
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn stop_agent(agent_id: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        if omb::is_omb(&agent_id) {
            omb::interrupt(&agent_id)
        } else if is_hook_agent(&agent_id) || apps::is_app(&agent_id) {
            Err("Stop this one in its own app".into())
        } else {
            herdr::interrupt(&agent_id)
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn omb_paired() -> bool {
    omb::paired()
}

#[tauri::command]
async fn omb_pair(code: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || omb::pair(&code)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn omb_unpair() {
    omb::unpair()
}

#[tauri::command]
async fn omb_press(form: serde_json::Value, reference: String, values: serde_json::Value, other: serde_json::Value) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || omb::press(&form, &reference, values, other))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn herdr_new_agent(kind: String, cwd: String, text: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || herdr::new_agent(&kind, &cwd, &text))
        .await
        .map_err(|e| e.to_string())?
}

/// Screenshots only need to live until the agent has read them.
fn drop_old_shots(dir: &std::path::Path) {
    let day = Duration::from_secs(24 * 3600);
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let old = entry.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age > day);
        if old {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Lets the person drag over the screen; returns the saved PNG path, or None if they cancelled.
#[tauri::command]
async fn capture_region(app: AppHandle) -> Result<Option<String>, String> {
    let window = app.get_webview_window("main");
    if let Some(w) = &window {
        let _ = w.hide();
    }
    let dir = std::env::temp_dir().join("side-star");
    let _ = std::fs::create_dir_all(&dir);
    drop_old_shots(&dir);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let path = dir.join(format!("shot-{stamp}.png"));
    let target = path.clone();
    let status = tauri::async_runtime::spawn_blocking(move || {
        Command::new("screencapture").args(["-i", "-x"]).arg(&target).status()
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    if let Some(w) = &window {
        let _ = w.show();
        take_key(w);
    }
    if status.success() && path.exists() {
        Ok(Some(path.to_string_lossy().to_string()))
    } else {
        Ok(None)
    }
}

#[tauri::command]
fn focus_window(app: AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        take_key(&window);
    }
}

#[tauri::command]
fn open_agent(agent_id: Option<String>) -> Result<(), String> {
    if let Some(id) = agent_id {
        if omb::is_omb(&id) {
            return omb::open();
        }
        if apps::is_app(&id) {
            return apps::open(&id);
        }
        if is_hook_agent(&id) {
            return hooks::open(&id);
        }
        let _ = herdr::focus(&id);
    }
    open_herdr_terminal();
    Ok(())
}

#[tauri::command]
fn set_hit_regions(state: tauri::State<OverlayState>, rects: Vec<HitRect>) {
    *state.hit_regions.lock().unwrap() = rects;
}

/// The UI says whether a panel is open and which display the tab should live on.
#[tauri::command]
fn set_overlay(state: tauri::State<OverlayState>, pinned: bool, screen: String) {
    #[cfg(target_os = "macos")]
    {
        use std::sync::atomic::Ordering;
        state.display.pinned.store(pinned, Ordering::Relaxed);
        *state.display.screen.lock().unwrap() = screen;
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (state, pinned, screen);
}

/// A soft macOS system sound for a finished agent.
#[tauri::command]
fn play_sound(name: String) {
    let file = match name.as_str() {
        "glass" => "Glass",
        "pop" => "Pop",
        "hero" => "Hero",
        "purr" => "Purr",
        _ => return,
    };
    let _ = Command::new("/usr/bin/afplay")
        .args(["-v", "0.6", &format!("/System/Library/Sounds/{file}.aiff")])
        .spawn();
}

/// A macOS notification banner, for when the person is looking at something else.
#[tauri::command]
fn notify(app: AppHandle, title: String, body: String) {
    use tauri_plugin_notification::NotificationExt;
    let _ = app.notification().builder().title(title).body(body).show();
}

/// Names of the connected displays, menu-bar display first.
#[tauri::command]
async fn list_displays(app: AppHandle) -> Vec<String> {
    #[cfg(target_os = "macos")]
    {
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = app.run_on_main_thread(move || {
            let _ = tx.send(display::screens().into_iter().map(|s| s.name).collect::<Vec<_>>());
        });
        rx.recv_timeout(Duration::from_secs(2)).unwrap_or_default()
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = app;
        vec![]
    }
}

#[tauri::command]
fn return_focus(state: tauri::State<OverlayState>) {
    if let Some(bundle) = state.last_front_app.lock().unwrap().clone() {
        let _ = Command::new("open").args(["-b", &bundle]).spawn();
    }
}

fn open_herdr_terminal() {
    let _ = Command::new("osascript")
        .args([
            "-e",
            "tell application \"Terminal\" to do script \"herdr\"",
            "-e",
            "tell application \"Terminal\" to activate",
        ])
        .spawn();
}

fn front_app_bundle() -> Option<String> {
    let front = Command::new("lsappinfo").arg("front").output().ok()?;
    let asn = String::from_utf8_lossy(&front.stdout).trim().to_string();
    if asn.is_empty() {
        return None;
    }
    let info = Command::new("lsappinfo")
        .args(["info", "-only", "bundleid", &asn])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&info.stdout);
    let bundle = text.split('"').nth(3)?.to_string();
    if bundle.is_empty() || bundle == "[ NULL ]" {
        None
    } else {
        Some(bundle)
    }
}

/// Turns the overlay into a non-activating panel (like Spotlight): it takes clicks and
/// typing without pulling the person's current app out of focus.
#[cfg(target_os = "macos")]
fn make_panel(window: &WebviewWindow) {
    use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel};
    use objc2::{msg_send, sel};

    extern "C-unwind" fn yes(_: &AnyObject, _: Sel) -> Bool {
        Bool::YES
    }
    extern "C-unwind" fn no(_: &AnyObject, _: Sel) -> Bool {
        Bool::NO
    }

    let Ok(ns) = window.ns_window() else { return };
    let ns = ns as *mut AnyObject;
    unsafe {
        let class = AnyClass::get(c"SideStarPanel").or_else(|| {
            let mut b = ClassBuilder::new(c"SideStarPanel", AnyClass::get(c"NSPanel")?)?;
            b.add_method(sel!(canBecomeKeyWindow), yes as extern "C-unwind" fn(_, _) -> _);
            b.add_method(sel!(canBecomeMainWindow), no as extern "C-unwind" fn(_, _) -> _);
            Some(b.register())
        });
        let Some(class) = class else { return };
        objc2::ffi::object_setClass(ns, class);
        let obj = &*ns;
        let mask: usize = msg_send![obj, styleMask];
        let _: () = msg_send![obj, setStyleMask: mask | (1 << 7)]; // NonactivatingPanel
        let _: () = msg_send![obj, setFloatingPanel: Bool::YES];
        let _: () = msg_send![obj, setHidesOnDeactivate: Bool::NO];
        let _: () = msg_send![obj, setBecomesKeyOnlyIfNeeded: Bool::NO];
        let behavior: usize = msg_send![obj, collectionBehavior];
        // CanJoinAllSpaces | FullScreenAuxiliary
        let _: () = msg_send![obj, setCollectionBehavior: behavior | 1 | (1 << 8)];
    }
}

/// Gives the panel keyboard focus without activating the app.
fn take_key(window: &WebviewWindow) {
    #[cfg(target_os = "macos")]
    {
        let w = window.clone();
        let _ = window.run_on_main_thread(move || {
            if let Ok(ns) = w.ns_window() {
                unsafe {
                    let obj = &*(ns as *mut objc2::runtime::AnyObject);
                    let nil = std::ptr::null::<objc2::runtime::AnyObject>();
                    let _: () = objc2::msg_send![obj, makeKeyAndOrderFront: nil];
                }
            }
        });
    }
    #[cfg(not(target_os = "macos"))]
    let _ = window.set_focus();
}

/// Monitor under the mouse, else the main (menu-bar) display.
#[cfg(not(target_os = "macos"))]
fn target_monitor(window: &WebviewWindow) -> Option<tauri::Monitor> {
    let under_cursor = window
        .cursor_position()
        .ok()
        .and_then(|c| window.monitor_from_point(c.x, c.y).ok().flatten());
    under_cursor.or_else(|| window.primary_monitor().ok().flatten())
}

fn cover_monitor(window: &WebviewWindow) -> tauri::Result<()> {
    #[cfg(not(target_os = "macos"))]
    if let Some(monitor) = target_monitor(window) {
        let size = monitor.size();
        let pos = monitor.position();
        let same = window.outer_position().ok().map(|p| (p.x, p.y)) == Some((pos.x, pos.y))
            && window.outer_size().ok().map(|s| (s.width, s.height)) == Some((size.width, size.height));
        if !same {
            window.set_position(PhysicalPosition::new(pos.x, pos.y))?;
            window.set_size(PhysicalSize::new(size.width, size.height))?;
        }
    }
    window.set_always_on_top(true)?;
    window.set_visible_on_all_workspaces(true)?;
    window.show()?;
    Ok(())
}

/// Brings the overlay to the screen the person is looking at and focuses it.
fn reveal(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        #[cfg(target_os = "macos")]
        {
            let display = app.state::<OverlayState>().display.clone();
            let w = window.clone();
            let _ = window.run_on_main_thread(move || display::place_now(&w, &display));
        }
        let _ = cover_monitor(&window);
        take_key(&window);
    }
}

/// The window covers the whole screen; clicks only land on it over the dock and card.
fn spawn_click_through(window: WebviewWindow, state: &OverlayState) {
    let regions = state.hit_regions.clone();
    #[cfg(target_os = "macos")]
    let display = state.display.clone();
    std::thread::spawn(move || {
        let mut ignoring: Option<bool> = None;
        let mut last: Option<(f64, f64)> = None;
        let mut still = 0u32;
        loop {
            sleep(Duration::from_millis(30));
            // In points, like the CSS rects, whatever the display's pixel density.
            #[cfg(target_os = "macos")]
            let (x, y) = display.frame.lock().unwrap().local(display::mouse());
            #[cfg(not(target_os = "macos"))]
            let (x, y) = {
                let (Ok(cursor), Ok(origin), Ok(scale)) = (
                    window.cursor_position(),
                    window.outer_position(),
                    window.scale_factor(),
                ) else {
                    continue;
                };
                ((cursor.x - origin.x as f64) / scale, (cursor.y - origin.y as f64) / scale)
            };
            // Regions change while the mouse rests (a card opens under it), so recheck now and then.
            if last == Some((x, y)) && ignoring.is_some() {
                still += 1;
                if still % 6 != 0 {
                    continue;
                }
            } else {
                still = 0;
            }
            last = Some((x, y));
            let inside = regions.lock().unwrap().iter().any(|r| {
                x >= r.x && x <= r.x + r.width && y >= r.y && y <= r.y + r.height
            });
            let ignore = !inside;
            if ignoring != Some(ignore) {
                if window.set_ignore_cursor_events(ignore).is_ok() {
                    ignoring = Some(ignore);
                    // WebKit skips hover in an inactive overlay, so tell the UI directly.
                    let _ = window.emit("pointer-inside", inside);
                }
            }
        }
    });
}

fn spawn_front_app_tracker(app: AppHandle, last: Arc<Mutex<Option<String>>>) {
    let own = app.config().identifier.clone();
    std::thread::spawn(move || loop {
        if let Some(bundle) = front_app_bundle() {
            if bundle != own {
                *last.lock().unwrap() = Some(bundle);
            }
        }
        sleep(Duration::from_millis(800));
    });
}

#[cfg(target_os = "macos")]
#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn CGEventSourceFlagsState(state: i32) -> u64;
    fn CGEventSourceSecondsSinceLastEventType(state: i32, event_type: u32) -> f64;
}

/// Watches for Option pressed and released twice on its own.
#[cfg(target_os = "macos")]
fn spawn_option_watcher(app: AppHandle) {
    const COMBINED: i32 = 0;
    const KEY_DOWN: u32 = 10;
    const OPTION: u64 = 0x0008_0000;
    const OTHERS: u64 = 0x0002_0000 | 0x0004_0000 | 0x0010_0000 | 0x0080_0000; // shift ctrl cmd fn
    const MAX_TAP: Duration = Duration::from_millis(350);
    const MAX_GAP: Duration = Duration::from_millis(450);

    std::thread::spawn(move || {
        let mut down_at: Option<std::time::Instant> = None;
        let mut last_tap: Option<std::time::Instant> = None;
        loop {
            sleep(Duration::from_millis(12));
            let flags = unsafe { CGEventSourceFlagsState(COMBINED) };
            let option = flags & OPTION != 0;
            match (option, down_at) {
                (true, None) => {
                    down_at = Some(std::time::Instant::now());
                }
                (true, Some(_)) if flags & OTHERS != 0 => {
                    down_at = Some(std::time::Instant::now() + Duration::from_secs(3600));
                    last_tap = None;
                }
                (false, Some(start)) => {
                    down_at = None;
                    let now = std::time::Instant::now();
                    let held = now.saturating_duration_since(start);
                    let since_key = unsafe { CGEventSourceSecondsSinceLastEventType(COMBINED, KEY_DOWN) };
                    let clean = start <= now && held <= MAX_TAP && since_key > held.as_secs_f64();
                    if !clean {
                        last_tap = None;
                        continue;
                    }
                    if last_tap.map(|t| now.duration_since(t) <= MAX_GAP).unwrap_or(false) {
                        last_tap = None;
                        reveal(&app);
                        let _ = app.emit("talk", ());
                    } else {
                        last_tap = Some(now);
                    }
                }
                _ => {}
            }
        }
    });
}

fn show_inbox(app: &AppHandle) {
    reveal(app);
    let _ = app.emit("show-inbox", ());
}

/// The full Settings window: a normal macOS window, opened once and brought forward after that.
fn show_settings(app: &tauri::AppHandle) -> tauri::Result<()> {
    if let Some(w) = app.get_webview_window("settings") {
        let _ = w.unminimize();
        w.show()?;
        return w.set_focus();
    }
    let builder = tauri::WebviewWindowBuilder::new(app, "settings", tauri::WebviewUrl::default())
        .title("Side Star Settings")
        .inner_size(860.0, 620.0)
        .min_inner_size(680.0, 480.0)
        .center()
        .focused(true);
    #[cfg(target_os = "macos")]
    let builder = builder.title_bar_style(tauri::TitleBarStyle::Overlay).hidden_title(true);
    let w = builder.build()?;
    w.set_focus()
}

/// Claude and Codex plan limits for the usage block.
#[tauri::command]
async fn usage_limits() -> Vec<usage::Limits> {
    tauri::async_runtime::spawn_blocking(usage::limits).await.unwrap_or_default()
}

#[tauri::command]
fn hooks_connected() -> bool {
    hooks::connected()
}

#[tauri::command]
fn set_hooks(on: bool) -> Result<(), String> {
    hooks::set_connected(on)
}

#[tauri::command]
async fn open_settings(app: tauri::AppHandle) -> Result<(), String> {
    show_settings(&app).map_err(|e| e.to_string())
}

fn build_tray(app: &tauri::App) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Show Inbox", true, None::<&str>)?;
    let talk = MenuItem::with_id(app, "talk", "Talk  (double-tap ⌥)", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "Settings…", true, None::<&str>)?;
    let herdr = MenuItem::with_id(app, "herdr", "Open agents terminal (herdr)", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Side Star", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&show, &talk, &settings, &herdr, &sep, &quit])?;

    let mut tray = TrayIconBuilder::with_id("main")
        .menu(&menu)
        .tooltip("Side Star")
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_inbox(app),
            "herdr" => open_herdr_terminal(),
            "talk" => {
                reveal(app);
                let _ = app.emit("talk", ());
            }
            "settings" => {
                let _ = show_settings(app);
            }
            "quit" => app.exit(0),
            _ => {}
        });
    tray = tray.icon(tauri::include_image!("icons/tray.png")).icon_as_template(true);
    tray.build(app)?;
    Ok(())
}

/// The key that opens and closes the Inbox from anywhere; None when switched off.
static INBOX_KEY: std::sync::Mutex<Option<Shortcut>> = std::sync::Mutex::new(None);

fn inbox_shortcut(name: &str) -> Option<Shortcut> {
    match name {
        "ctrl-alt-space" => Some(Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::Space)),
        "ctrl-alt-i" => Some(Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyI)),
        "alt-backquote" => Some(Shortcut::new(Some(Modifiers::ALT), Code::Backquote)),
        _ => None,
    }
}

#[tauri::command]
fn set_inbox_key(app: AppHandle, key: String) -> Result<(), String> {
    let next = inbox_shortcut(&key);
    let mut current = INBOX_KEY.lock().unwrap();
    if *current == next {
        return Ok(());
    }
    if let Some(old) = current.take() {
        let _ = app.global_shortcut().unregister(old);
    }
    if let Some(new) = next {
        app.global_shortcut()
            .register(new)
            .map_err(|_| "That key is taken by another app".to_string())?;
    }
    *current = next;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let toggle = inbox_shortcut("ctrl-alt-space").unwrap();

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(move |app, shortcut, event| {
                    let current = *INBOX_KEY.lock().unwrap();
                    if current.as_ref() == Some(shortcut) && event.state() == ShortcutState::Pressed {
                        show_inbox(app);
                    }
                })
                .build(),
        )
        .manage(OverlayState::default())
        .invoke_handler(tauri::generate_handler![
            herdr_poll,
            herdr_answer_option,
            herdr_answer_text,
            stop_agent,
            set_inbox_key,
            herdr_new_agent,
            omb_paired,
            omb_pair,
            omb_unpair,
            omb_press,
            capture_region,
            focus_window,
            open_agent,
            set_hit_regions,
            set_overlay,
            list_displays,
            play_sound,
            notify,
            return_focus,
            grok_bot_heads,
            omb_looks,
            open_settings,
            usage_limits,
            hooks_connected,
            set_hooks
        ])
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            hooks::spawn_heartbeat();
            apps::spawn_sampler();
            if let Err(e) = hooks::refresh_connection() {
                eprintln!("side-star: could not update the agent hooks: {e}");
            }
            build_tray(app)?;
            // Another app may hold the key: carry on, the UI asks again and says so.
            match app.global_shortcut().register(toggle) {
                Ok(()) => *INBOX_KEY.lock().unwrap() = Some(toggle),
                Err(e) => eprintln!("side-star: the Inbox key is taken: {e}"),
            }
            if hooks::first_launch() && !hooks::connected() {
                let _ = show_settings(app.handle());
            }

            let state = app.state::<OverlayState>();
            if let Some(window) = app.get_webview_window("main") {
                #[cfg(target_os = "macos")]
                make_panel(&window);
                cover_monitor(&window)?;
                #[cfg(target_os = "macos")]
                {
                    let (w, d) = (window.clone(), state.display.clone());
                    let _ = window.run_on_main_thread(move || display::place_now(&w, &d));
                    display::spawn_watcher(window.clone(), state.display.clone());
                }
                spawn_click_through(window, &state);
            }
            spawn_front_app_tracker(app.handle().clone(), state.last_front_app.clone());
            #[cfg(target_os = "macos")]
            spawn_option_watcher(app.handle().clone());
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
