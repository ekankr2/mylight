// SPDX-License-Identifier: GPL-2.0-only
//! The part that always runs: tray icon, timers and shared state. The visible window lives in
//! window.rs and only exists while it is open.

use crate::lang::{self, t, Msg};
use crate::look::{Look, Settings};
use crate::models::{Hardware, Zone};
use crate::worker::Worker;
use crate::{wide, window};
use std::cell::{Cell, RefCell};
use std::mem::{size_of, zeroed};
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicPtr, Ordering::Relaxed};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const DEMO: bool = cfg!(feature = "demo");
const CLASS: &str = if DEMO { "MyLight.Demo" } else { "MyLight.Main" };
const MUTEX: &str = if DEMO { "MyLight.DemoSingle" } else { "MyLight.Single" };

const WM_STATUS: u32 = WM_APP + 1;
const WM_SHOW: u32 = WM_APP + 2;
const WM_TRAY: u32 = WM_APP + 3;

const TIMER_SEND: usize = 1;
const TIMER_RESUME: usize = 2;
const TIMER_TRAY: usize = 3;

pub struct App {
    pub hw: Hardware,
    pub zones: Vec<Zone>,
    pub look: RefCell<Look>,
    pub settings: RefCell<Settings>,
    /// Name of the preset last picked
    pub preset: RefCell<Option<String>>,
    pub main: HWND,
    pub ui: Cell<HWND>,
    pub icon: HICON,
    worker: RefCell<Option<Worker>>,
    unsent: Cell<bool>,
    taskbar_created: u32,
}

static APP: AtomicPtr<App> = AtomicPtr::new(null_mut());

/// Only used on the main thread. The value is created once and never freed.
pub fn app() -> &'static App {
    unsafe { &*APP.load(Relaxed) }
}

impl App {
    /// Call after every change. Waiting for the user to settle keeps the number of writes to the
    /// graphics card low.
    pub fn changed(&self) {
        self.unsent.set(true);
        unsafe { SetTimer(self.main, TIMER_SEND, 400, None) };
    }

    pub fn commit(&self, reset: bool) {
        self.unsent.set(false);
        unsafe { KillTimer(self.main, TIMER_SEND) };
        self.settings.borrow_mut().current = Some(self.look.borrow().clone());
        self.save();
        self.send(reset);
    }

    pub fn save(&self) {
        let r = self.settings.borrow().save();
        if let Err(e) = r {
            window::message(&lang::tf(Msg::SaveFailed, &e.to_string()));
        }
    }

    /// Sends the saved look, or only checks the connection if there is none yet.
    pub fn send(&self, reset: bool) {
        let s = self.settings.borrow();
        if let Some(w) = &*self.worker.borrow() {
            w.send(s.current.clone(), s.count_code, reset);
        }
    }

    pub fn status(&self) -> crate::worker::Status {
        self.worker.borrow().as_ref().map(|w| w.status()).unwrap_or_default()
    }

    pub fn exit(&self) {
        unsafe { DestroyWindow(self.main) };
    }

    fn tray(&self, action: u32) -> bool {
        unsafe {
            let mut n: NOTIFYICONDATAW = zeroed();
            n.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            n.hWnd = self.main;
            n.uID = 1;
            n.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
            n.uCallbackMessage = WM_TRAY;
            n.hIcon = self.icon;
            let tip = wide("MyLight");
            n.szTip[..tip.len()].copy_from_slice(&tip);
            Shell_NotifyIconW(action, &n) != 0
        }
    }

    fn tray_menu(&self) {
        let items = [t(Msg::Open).to_string(), t(Msg::Exit).to_string()];
        unsafe { SetForegroundWindow(self.main) };
        match window::menu(self.main, &items, None, None) {
            Some(0) => window::show(),
            Some(_) => self.exit(),
            None => {}
        }
    }
}

unsafe extern "system" fn main_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if APP.load(Relaxed).is_null() {
        return DefWindowProcW(h, m, wp, lp);
    }
    let a = app();
    match m {
        WM_STATUS => window::update_status(),
        WM_SHOW => window::show(),
        WM_TRAY => match lp as u32 {
            WM_LBUTTONUP => window::show(),
            WM_RBUTTONUP => a.tray_menu(),
            _ => {}
        },
        WM_TIMER => {
            if wp != TIMER_TRAY || a.tray(NIM_ADD) {
                KillTimer(h, wp);
            }
            match wp {
                TIMER_SEND => a.commit(false),
                TIMER_RESUME if a.settings.borrow().current.is_some() => a.send(true),
                _ => {}
            }
        }
        WM_POWERBROADCAST => {
            if wp as u32 == PBT_APMRESUMEAUTOMATIC {
                SetTimer(h, TIMER_RESUME, 3000, None);
            }
            return 1;
        }
        WM_ENDSESSION if wp != 0 && a.unsent.get() => a.commit(false),
        WM_DESTROY => {
            if a.unsent.get() {
                a.commit(false);
            }
            window::close();
            a.tray(NIM_DELETE);
            PostQuitMessage(0);
        }
        _ if m == a.taskbar_created => {
            a.tray(NIM_ADD); // Explorer restarted
        }
        _ => return DefWindowProcW(h, m, wp, lp),
    }
    0
}

/// Three-colour ring, drawn here so no image file is needed.
fn make_icon() -> HICON {
    const N: usize = 32;
    const COLORS: [[f64; 3]; 3] = [[255.0, 70.0, 90.0], [70.0, 210.0, 120.0], [70.0, 140.0, 255.0]];
    let mut px = [0u32; N * N];
    for (i, p) in px.iter_mut().enumerate() {
        let (mut sum, mut hits) = ([0.0; 3], 0.0);
        for s in 0..16 {
            let x = (i % N) as f64 + (s % 4) as f64 / 4.0 + 0.125 - 16.0;
            let y = (i / N) as f64 + (s / 4) as f64 / 4.0 + 0.125 - 16.0;
            let angle = (y.atan2(x).to_degrees() + 450.0) % 360.0;
            if (8.0..14.0).contains(&x.hypot(y)) && angle % 120.0 < 106.0 {
                let c = COLORS[(angle / 120.0) as usize % 3];
                (0..3).for_each(|k| sum[k] += c[k]);
                hits += 1.0;
            }
        }
        if hits > 0.0 {
            let c = sum.map(|v| (v / hits) as u32);
            *p = ((hits * 255.0 / 16.0) as u32) << 24 | c[0] << 16 | c[1] << 8 | c[2];
        }
    }
    unsafe {
        let color = CreateBitmap(N as i32, N as i32, 1, 32, px.as_ptr() as _);
        let mask = CreateBitmap(N as i32, N as i32, 1, 1, [0u8; N * N / 8].as_ptr() as _);
        let icon = CreateIconIndirect(&ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color });
        DeleteObject(color as _);
        DeleteObject(mask as _);
        icon
    }
}

fn settings_path() -> PathBuf {
    if DEMO {
        if let Some(p) = std::env::var_os("MYLIGHT_INI") {
            return p.into();
        }
    }
    std::env::current_exe().unwrap_or_default().with_file_name("MyLight.ini")
}

pub fn run() {
    unsafe {
        let class = wide(CLASS);
        CreateMutexW(null(), 0, wide(MUTEX).as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let other = FindWindowW(class.as_ptr(), null());
            let mut pid = 0;
            GetWindowThreadProcessId(other, &mut pid);
            AllowSetForegroundWindow(pid);
            PostMessageW(other, WM_SHOW, 0, 0);
            return;
        }
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);

        let settings = Settings::load(settings_path());
        lang::set_code(&settings.language);
        let hw = Hardware::detect();
        let instance = GetModuleHandleW(null());
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(main_proc);
        wc.hInstance = instance;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        // An ordinary window that is never shown: message-only ones miss power and taskbar broadcasts.
        let main = CreateWindowExW(0, class.as_ptr(), wide("MyLight").as_ptr(), 0, 0, 0, 0, 0, null_mut(), null_mut(), instance, null());

        let target = main as isize;
        let worker = Worker::start(&hw, move || {
            PostMessageW(target as HWND, WM_STATUS, 0, 0);
        });
        let a = Box::new(App {
            zones: hw.zones(),
            hw,
            look: RefCell::new(settings.current.clone().unwrap_or_default()),
            settings: RefCell::new(settings),
            preset: RefCell::new(None),
            main,
            ui: Cell::new(null_mut()),
            icon: make_icon(),
            worker: RefCell::new(Some(worker)),
            unsent: Cell::new(false),
            taskbar_created: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
        });
        APP.store(Box::into_raw(a), Relaxed);
        let a = app();
        if !a.tray(NIM_ADD) {
            SetTimer(main, TIMER_TRAY, 2000, None); // the taskbar may not be ready at logon
        }
        // Nothing is changed on first launch; saved lighting is restored on later ones.
        a.send(true);
        if !std::env::args().any(|x| x == "--tray") {
            window::show();
        }

        let mut m: MSG = zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            let ui = a.ui.get();
            if ui.is_null() || IsDialogMessageW(ui, &m) == 0 {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
        if let Some(w) = a.worker.take() {
            w.stop();
        }
    }
}
