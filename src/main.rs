// SPDX-License-Identifier: GPL-2.0-only
#![windows_subsystem = "windows"]

mod app;
mod asrock;
mod asus;
mod board;
mod board_table;
mod cards;
mod gigabyte;
mod gpu;
mod gpu_table;
mod hid;
mod lang;
mod look;
mod models;
mod msi;
mod nvapi;
mod registry;
mod window;
mod worker;

/// Null-terminated UTF-16 for Windows calls.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// UTF-16 up to the first null.
pub fn narrow(s: &[u16]) -> String {
    let end = s.iter().position(|c| *c == 0).unwrap_or(s.len());
    String::from_utf16_lossy(&s[..end])
}

pub fn last_error() -> u32 {
    unsafe { windows_sys::Win32::Foundation::GetLastError() }
}

fn main() {
    app::run();
}
