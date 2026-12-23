// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("hook") {
        side_star_lib::hooks::run_hook(args.get(2).map(String::as_str).unwrap_or("claude"));
        return;
    }
    side_star_lib::run();
}
