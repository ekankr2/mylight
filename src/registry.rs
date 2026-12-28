// SPDX-License-Identifier: GPL-2.0-only
use crate::wide;
use std::ptr::null_mut;
use windows_sys::Win32::System::Registry::*;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "MyLight";

pub fn get_string(root: HKEY, key: &str, value: &str) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut size = std::mem::size_of_val(&buf) as u32;
    let r = unsafe {
        RegGetValueW(root, wide(key).as_ptr(), wide(value).as_ptr(), RRF_RT_REG_SZ, null_mut(), buf.as_mut_ptr() as _, &mut size)
    };
    (r == 0).then(|| crate::narrow(&buf))
}

fn run_command() -> String {
    format!("\"{}\" --tray", std::env::current_exe().unwrap_or_default().display())
}

pub fn autostart() -> bool {
    get_string(HKEY_CURRENT_USER, RUN, NAME).is_some_and(|v| v.to_lowercase() == run_command().to_lowercase())
}

pub fn set_autostart(on: bool) -> bool {
    unsafe {
        if on {
            let v = wide(&run_command());
            RegSetKeyValueW(HKEY_CURRENT_USER, wide(RUN).as_ptr(), wide(NAME).as_ptr(), REG_SZ, v.as_ptr() as _, (v.len() * 2) as u32) == 0
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(RUN).as_ptr(), wide(NAME).as_ptr()) == 0
        }
    }
}
