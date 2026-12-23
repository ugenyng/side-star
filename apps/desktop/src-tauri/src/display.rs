//! Keeps the overlay covering the right display. Everything is in Cocoa points, the same unit
//! as CSS pixels, so a Retina laptop next to a 1x monitor lines up without scale maths.

use objc2::encode::{Encode, Encoding};
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::WebviewWindow;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub origin: Point,
    pub size: Size,
}

unsafe impl Encode for Point {
    const ENCODING: Encoding = Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]);
}
unsafe impl Encode for Size {
    const ENCODING: Encoding = Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]);
}
unsafe impl Encode for Rect {
    const ENCODING: Encoding = Encoding::Struct("CGRect", &[Point::ENCODING, Size::ENCODING]);
}

impl Rect {
    fn contains(&self, p: Point) -> bool {
        p.x >= self.origin.x
            && p.x < self.origin.x + self.size.width
            && p.y >= self.origin.y
            && p.y < self.origin.y + self.size.height
    }

    /// A point in global Cocoa space as top-left based coordinates inside this rect.
    pub fn local(&self, p: Point) -> (f64, f64) {
        (p.x - self.origin.x, self.origin.y + self.size.height - p.y)
    }
}

/// Where the mouse is, in global points. Safe to call from any thread.
pub fn mouse() -> Point {
    unsafe { msg_send![class!(NSEvent), mouseLocation] }
}

pub struct Screen {
    pub frame: Rect,
    pub name: String,
}

/// Every connected display; the first one carries the menu bar. Main thread only.
pub fn screens() -> Vec<Screen> {
    unsafe {
        let list: *mut AnyObject = msg_send![class!(NSScreen), screens];
        let Some(list) = list.as_ref() else { return vec![] };
        let count: usize = msg_send![list, count];
        (0..count)
            .map(|i| {
                let screen: *mut AnyObject = msg_send![list, objectAtIndex: i];
                let screen = &*screen;
                let frame: Rect = msg_send![screen, frame];
                let name: *mut AnyObject = msg_send![screen, localizedName];
                let name = name
                    .as_ref()
                    .map(|n| {
                        let c: *const std::ffi::c_char = msg_send![n, UTF8String];
                        std::ffi::CStr::from_ptr(c).to_string_lossy().into_owned()
                    })
                    .unwrap_or_else(|| format!("Display {}", i + 1));
                Screen { frame, name }
            })
            .collect()
    }
}

fn window_frame(window: &WebviewWindow) -> Option<Rect> {
    let ns = window.ns_window().ok()? as *mut AnyObject;
    Some(unsafe { msg_send![&*ns, frame] })
}

fn set_window_frame(window: &WebviewWindow, frame: Rect) {
    if let Ok(ns) = window.ns_window() {
        unsafe {
            let _: () = msg_send![&*(ns as *mut AnyObject), setFrame: frame, display: true];
        }
    }
}

/// Shared between the watcher, the click-through loop and the UI's settings.
#[derive(Default)]
pub struct Display {
    /// The window's frame as last placed; read off the main thread by click-through.
    pub frame: Mutex<Rect>,
    /// "mouse" follows the pointer, "main" is the menu-bar display, anything else names one display.
    pub screen: Mutex<String>,
    /// A card, Talk or Settings is open: do not pull it from under the person.
    pub pinned: AtomicBool,
}

/// How long the mouse has to stay on another display before the tab moves there.
const DWELL: Duration = Duration::from_millis(900);
const TICK: Duration = Duration::from_millis(300);

/// Picks the display the overlay belongs on right now.
fn target(display: &Display, screens: &[Screen]) -> Option<Rect> {
    let main = screens.first()?.frame;
    let choice = display.screen.lock().unwrap().clone();
    let found = match choice.as_str() {
        "main" => None,
        "mouse" | "" => {
            let m = mouse();
            screens.iter().find(|s| s.frame.contains(m))
        }
        // A display that has been unplugged falls back to the main one until it is back.
        name => screens.iter().find(|s| s.name == name),
    };
    Some(found.map(|s| s.frame).unwrap_or(main))
}

/// Moves the overlay onto the display it should be on, at once.
pub fn place_now(window: &WebviewWindow, display: &Display) {
    let Some(goal) = target(display, &screens()) else { return };
    if window_frame(window) != Some(goal) {
        set_window_frame(window, goal);
    }
    *display.frame.lock().unwrap() = goal;
}

/// Watches for displays being plugged, unplugged or rearranged, and for the mouse moving
/// to another display, and keeps the overlay where it belongs.
pub fn spawn_watcher(window: WebviewWindow, display: Arc<Display>) {
    let away_since: Arc<Mutex<Option<Instant>>> = Arc::default();
    std::thread::spawn(move || loop {
        std::thread::sleep(TICK);
        let (w, d, away) = (window.clone(), display.clone(), away_since.clone());
        let _ = window.run_on_main_thread(move || {
            let screens = screens();
            let Some(goal) = target(&d, &screens) else { return };
            let Some(current) = window_frame(&w) else { return };
            if current == goal {
                *away.lock().unwrap() = None;
                *d.frame.lock().unwrap() = current;
                return;
            }
            // The display it was on is gone or changed size: fix it straight away.
            let lost = !screens.iter().any(|s| s.frame == current);
            let mut since = away.lock().unwrap();
            let settled = since.get_or_insert_with(Instant::now).elapsed() >= DWELL;
            if lost || (settled && !d.pinned.load(Ordering::Relaxed)) {
                set_window_frame(&w, goal);
                *d.frame.lock().unwrap() = goal;
                *since = None;
            }
        });
    });
}
