#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod config;
mod keyboard;
mod overlay;
mod startup;
mod tray;

use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONWARNING, MB_OK};

/// NUL-terminated UTF-16 for Win32 calls.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Release builds have no console, so problems must be shown in a dialog.
pub fn alert(message: &str) {
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            wide(message).as_ptr(),
            wide("Keyshift").as_ptr(),
            MB_OK | MB_ICONWARNING,
        );
    }
}

fn main() {
    if let Err(error) = app::run() {
        alert(&error);
        std::process::exit(1);
    }
}
