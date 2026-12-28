// SPDX-License-Identifier: GPL-2.0-only
//! The visible window, built from standard Windows controls. It is created when opened and destroyed
//! when closed, so it costs no memory while the app sits in the tray.

use crate::app::app;
use crate::lang::{self, t, tf, Msg, LANGUAGES};
use crate::look::{Effect, Rgb, ALL_ID};
use crate::models::Maker;
use crate::{narrow, registry, wide};
use std::cell::{Cell, RefCell};
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::*;
use windows_sys::Win32::UI::Controls::Dialogs::*;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const BACK: Rgb = Rgb(28, 29, 33);
const PANEL: Rgb = Rgb(42, 44, 50);
const EDGE: Rgb = Rgb(70, 73, 82);
const TEXT: Rgb = Rgb(236, 237, 240);
const DIM: Rgb = Rgb(166, 170, 180);
const ACCENT: Rgb = Rgb(120, 190, 255);
const GOOD: Rgb = Rgb(120, 215, 150);
const BAD: Rgb = Rgb(255, 150, 120);

const SWATCHES: [Rgb; 10] = [
    Rgb(255, 255, 255),
    Rgb(217, 217, 238), // silver
    Rgb(255, 140, 40),
    Rgb(255, 0, 0),
    Rgb(234, 0, 94), // Windows "Rose bright"
    Rgb(255, 160, 200),
    Rgb(160, 0, 255),
    Rgb(0, 0, 255),
    Rgb(0, 130, 255),
    Rgb(0, 255, 255),
];

// Missing from windows-sys
const TBM_GETPOS: u32 = WM_USER;
const SS_RIGHT: u32 = 0x2;
const SS_NOPREFIX: u32 = 0x80;
const SS_CENTERIMAGE: u32 = 0x200;

// Control numbers
const PRESET: i32 = 100;
const SAVE: i32 = 101;
const DELETE: i32 = 102;
const LINKED: i32 = 103;
const BRIGHTNESS: i32 = 104;
const SPEED: i32 = 105;
const LEDS: i32 = 106;
const AUTOSTART: i32 = 107;
const DIAGNOSTICS: i32 = 108;
const LANGUAGE: i32 = 109;
const EFFECT: i32 = 200; // + row
const COLOR: i32 = 220; // + row
const SWATCH: i32 = 240; // + index
const NAME: i32 = 260; // + row
const L_PRESET: i32 = 300;
const L_BRIGHTNESS: i32 = 301;
const L_SPEED: i32 = 302;
const L_LEDS: i32 = 303;
const V_BRIGHTNESS: i32 = 304;
const V_SPEED: i32 = 305;
const STATUS: i32 = 306;

struct Ui {
    font: Cell<HFONT>,
    back: HBRUSH,
    selected: Cell<usize>,
    autostart: Cell<bool>,
}

thread_local! {
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
    static ANSWER: RefCell<Option<String>> = const { RefCell::new(None) };
    static CUSTOM_COLORS: Cell<*mut u32> = const { Cell::new(null_mut()) };
}

fn ui<R>(f: impl FnOnce(&Ui) -> R) -> Option<R> {
    UI.with(|u| u.borrow().as_ref().map(f))
}

fn cref(c: Rgb) -> COLORREF {
    c.0 as u32 | (c.1 as u32) << 8 | (c.2 as u32) << 16
}

fn px(v: i32) -> i32 {
    v * unsafe { GetDpiForSystem() } as i32 / 96
}

fn item(id: i32) -> HWND {
    unsafe { GetDlgItem(app().ui.get(), id) }
}

fn set_text(id: i32, s: &str) {
    unsafe {
        SetWindowTextW(item(id), wide(s).as_ptr());
        InvalidateRect(item(id), null(), 1);
    }
}

fn enable(id: i32, on: bool) {
    unsafe {
        EnableWindow(item(id), on as i32);
        InvalidateRect(item(id), null(), 1);
    }
}

pub fn message(text: &str) {
    unsafe { MessageBoxW(app().ui.get(), wide(text).as_ptr(), wide("MyLight").as_ptr(), MB_OK) };
}

fn confirm(text: &str) -> bool {
    unsafe { MessageBoxW(app().ui.get(), wide(text).as_ptr(), wide("MyLight").as_ptr(), MB_YESNO) == IDYES }
}

/// Shows a popup menu, below control `under` or at the mouse, and returns the chosen index.
pub fn menu(owner: HWND, items: &[String], checked: Option<usize>, under: Option<i32>) -> Option<usize> {
    unsafe {
        let m = CreatePopupMenu();
        for (i, s) in items.iter().enumerate() {
            let flags = if checked == Some(i) { MF_STRING | MF_CHECKED } else { MF_STRING };
            AppendMenuW(m, flags, i + 1, wide(s).as_ptr());
        }
        let mut p = POINT { x: 0, y: 0 };
        if let Some(id) = under {
            let mut r: RECT = zeroed();
            GetWindowRect(item(id), &mut r);
            p = POINT { x: r.left, y: r.bottom };
        } else {
            GetCursorPos(&mut p);
        }
        let r = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, p.x, p.y, 0, owner, null());
        DestroyMenu(m);
        PostMessageW(owner, WM_NULL, 0, 0);
        (r > 0).then(|| r as usize - 1)
    }
}

// ---- state shown in the window ----

fn rows() -> usize {
    app().zones.len().max(1)
}

fn has_rainbow() -> bool {
    app().hw.board.as_ref().is_some_and(|b| b.rainbow)
}

fn row_id(row: usize) -> &'static str {
    let a = app();
    if a.look.borrow().linked { ALL_ID } else { a.zones.get(row).map_or(ALL_ID, |z| &z.id) }
}

fn effect_name(e: Effect) -> &'static str {
    t(match e {
        Effect::Static => Msg::Static,
        Effect::Breathe => Msg::Breathing,
        Effect::Cycle => Msg::Cycle,
        Effect::Rainbow => Msg::Rainbow,
        Effect::Off => Msg::Off,
    })
}

fn offered_effects() -> Vec<Effect> {
    let rainbow = app().look.borrow().linked && has_rainbow();
    Effect::ALL.into_iter().filter(|e| rainbow || *e != Effect::Rainbow).collect()
}

fn shown_effect(row: usize) -> Effect {
    let e = app().look.borrow().effective(row_id(row)).effect;
    if offered_effects().contains(&e) { e } else { Effect::Cycle }
}

fn led_text(code: u8) -> String {
    tf(Msg::UpTo, ["32", "64", "256"][code as usize])
}

// ---- layout ----

/// Position of every control: id, x, y, width, height, visible.
fn layout() -> (Vec<(i32, i32, i32, i32, i32, bool)>, i32) {
    let shown = if app().look.borrow().linked { 1 } else { rows() };
    let mut v = vec![
        (L_PRESET, 20, 18, 62, 24, true),
        (PRESET, 84, 16, 190, 28, true),
        (SAVE, 282, 16, 66, 28, true),
        (DELETE, 354, 16, 66, 28, true),
        (LINKED, 20, 56, 300, 26, true),
    ];
    for i in 0..rows() {
        let (y, on) = (92 + i as i32 * 38, i < shown);
        v.push((NAME + i as i32, 20, y, 112, 24, on));
        v.push((EFFECT + i as i32, 134, y - 2, 150, 28, on));
        v.push((COLOR + i as i32, 296, y - 2, 124, 28, on));
    }
    let y = 92 + shown as i32 * 38;
    v.extend((0..SWATCHES.len() as i32).map(|i| (SWATCH + i, 20 + i * 41, y + 8, 31, 28, true)));
    v.extend([
        (L_BRIGHTNESS, 20, y + 56, 90, 24, true),
        (BRIGHTNESS, 110, y + 54, 250, 28, true),
        (V_BRIGHTNESS, 362, y + 56, 58, 24, true),
        (L_SPEED, 20, y + 94, 90, 24, true),
        (SPEED, 110, y + 92, 250, 28, true),
        (V_SPEED, 362, y + 94, 58, 24, true),
        (L_LEDS, 20, y + 136, 112, 24, true),
        (LEDS, 134, y + 134, 150, 28, true),
        (DIAGNOSTICS, 296, y + 134, 124, 28, true),
        (AUTOSTART, 20, y + 174, 264, 26, true),
        (LANGUAGE, 296, y + 172, 124, 28, true),
        (STATUS, 20, y + 214, 400, 44, true),
    ]);
    (v, y + 268)
}

fn place_all() {
    let (items, height) = layout();
    unsafe {
        for (id, x, y, w, h, on) in items {
            let c = item(id);
            MoveWindow(c, px(x), px(y), px(w), px(h), 1);
            ShowWindow(c, if on { SW_SHOWNA } else { SW_HIDE });
        }
        let win = app().ui.get();
        let mut r = RECT { left: 0, top: 0, right: px(440), bottom: px(height) };
        AdjustWindowRectEx(&mut r, STYLE, 0, 0);
        SetWindowPos(win, null_mut(), 0, 0, r.right - r.left, r.bottom - r.top, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        InvalidateRect(win, null(), 1);
    }
}

/// Brings every text and position in line with the current state.
fn refresh() {
    let a = app();
    if a.ui.get().is_null() {
        return;
    }
    let supported = !a.zones.is_empty();
    let linked = a.look.borrow().linked;
    for (id, m) in [
        (L_PRESET, Msg::Preset),
        (SAVE, Msg::Save),
        (DELETE, Msg::Delete),
        (LINKED, Msg::SameForAll),
        (L_BRIGHTNESS, Msg::Brightness),
        (L_SPEED, Msg::Speed),
        (L_LEDS, Msg::LedsPerHeader),
        (AUTOSTART, Msg::Autostart),
        (DIAGNOSTICS, Msg::Diagnostics),
    ] {
        set_text(id, t(m));
    }
    let mut animated = false;
    for i in 0..rows() {
        let n = i as i32;
        let e = shown_effect(i);
        let c = a.look.borrow().get(row_id(i)).color;
        set_text(NAME + n, &if linked { t(Msg::Everything).into() } else { a.zones.get(i).map(|z| z.name()).unwrap_or_default() });
        set_text(EFFECT + n, effect_name(e));
        set_text(COLOR + n, &if e.has_color() { format!("#{}", c.hex()) } else { String::new() });
        enable(EFFECT + n, supported);
        enable(COLOR + n, supported && e.has_color());
        animated |= (!linked || i == 0) && !matches!(e, Effect::Static | Effect::Off);
    }
    set_text(PRESET, a.preset.borrow().as_deref().unwrap_or(""));
    set_text(LEDS, &led_text(a.settings.borrow().count_code));
    set_text(LANGUAGE, LANGUAGES[lang::current()].1);
    for id in [PRESET, SAVE, DELETE, LINKED, BRIGHTNESS, AUTOSTART].into_iter().chain(SWATCH..SWATCH + SWATCHES.len() as i32) {
        enable(id, supported);
    }
    enable(SPEED, animated);
    enable(LEDS, a.hw.board.as_ref().is_some_and(|b| b.maker == Maker::Gigabyte));
    let (b, s) = (a.look.borrow().brightness, a.look.borrow().speed);
    unsafe {
        SendMessageW(item(BRIGHTNESS), TBM_SETPOS, 1, b as isize);
        SendMessageW(item(SPEED), TBM_SETPOS, 1, s as isize);
    }
    set_text(V_BRIGHTNESS, &format!("{b}%"));
    set_text(V_SPEED, &s.to_string());
    update_status();
    place_all();
}

pub fn update_status() {
    let a = app();
    if a.ui.get().is_null() {
        return;
    }
    let s = a.status();
    if a.zones.is_empty() {
        set_text(STATUS, t(Msg::NothingFound));
    } else if s.text.is_empty() {
        set_text(STATUS, t(Msg::Looking));
    } else {
        set_text(STATUS, &s.text);
    }
}

fn apply_font() {
    unsafe {
        let height = -(px(96) * 95 / 720); // 9.5 pt
        let font = CreateFontW(height, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(LANGUAGES[lang::current()].2).as_ptr());
        for (id, ..) in layout().0 {
            SendMessageW(item(id), WM_SETFONT, font as usize, 0);
        }
        if let Some(old) = ui(|u| u.font.replace(font)) {
            DeleteObject(old as _);
        }
    }
}

// ---- actions ----

fn set_color(row: usize, c: Rgb) {
    let a = app();
    let id = row_id(row);
    let mut z = a.look.borrow().get(id);
    z.color = c;
    if !z.effect.has_color() {
        z.effect = Effect::Static;
    }
    a.look.borrow_mut().set(id, z);
    refresh();
    a.changed();
}

fn pick_color(row: usize) {
    let current = app().look.borrow().get(row_id(row)).color;
    let picked = unsafe {
        if CUSTOM_COLORS.get().is_null() {
            CUSTOM_COLORS.set(Box::into_raw(Box::new([0xFFFFFFu32; 16])) as _);
        }
        let mut c: CHOOSECOLORW = zeroed();
        c.lStructSize = size_of::<CHOOSECOLORW>() as u32;
        c.hwndOwner = app().ui.get();
        c.rgbResult = cref(current);
        c.lpCustColors = CUSTOM_COLORS.get();
        c.Flags = CC_FULLOPEN | CC_RGBINIT;
        (ChooseColorW(&mut c) != 0).then_some(c.rgbResult)
    };
    if let Some(v) = picked {
        set_color(row, Rgb(v as u8, (v >> 8) as u8, (v >> 16) as u8));
    }
}

fn save_preset() {
    let a = app();
    let start = a.preset.borrow().clone().unwrap_or_else(|| t(Msg::MyLook).into());
    let Some(name) = ask(t(Msg::PresetName), &start) else { return };
    let name = name.replace(['\r', '\n'], "").trim().to_string();
    if name.is_empty() {
        return;
    }
    let exists = a.settings.borrow().presets.contains_key(&name);
    if exists && !confirm(&tf(Msg::ReplaceAsk, &name)) {
        return;
    }
    let look = a.look.borrow().clone();
    a.settings.borrow_mut().presets.insert(name.clone(), look);
    a.preset.replace(Some(name));
    a.save();
    refresh();
}

fn delete_preset() {
    let a = app();
    let Some(name) = a.preset.borrow().clone() else { return };
    if confirm(&tf(Msg::DeleteAsk, &name)) {
        a.settings.borrow_mut().presets.remove(&name);
        a.preset.replace(None);
        a.save();
        refresh();
    }
}

fn choose_preset() {
    let a = app();
    let names: Vec<String> = a.settings.borrow().presets.keys().cloned().collect();
    if names.is_empty() {
        return;
    }
    let shown: Vec<String> = names.iter().map(|n| n.replace('&', "&&")).collect();
    let current = a.preset.borrow().as_ref().and_then(|p| names.iter().position(|n| n == p));
    let Some(i) = menu(a.ui.get(), &shown, current, Some(PRESET)) else { return };
    let look = a.settings.borrow().presets.get(&names[i]).cloned();
    if let Some(l) = look {
        a.look.replace(l);
        a.preset.replace(Some(names[i].clone()));
        ui(|u| u.selected.set(0));
        refresh();
        a.changed();
    }
}

/// Part names and IDs only: no serial numbers, user names or paths.
fn diagnostics() -> String {
    let a = app();
    let s = a.status();
    let level = |v: bool| if v { "[verified]" } else { "[experimental]" };
    let mut r = format!("MyLight {}\r\nBoard: {} ", env!("CARGO_PKG_VERSION"), a.hw.board_name);
    r += a.hw.board.as_ref().map_or("[not supported]", |b| level(b.verified));
    for g in &a.hw.gpu_ids {
        r += &format!("\r\nGPU: {g}");
    }
    r += &a.hw.gpu.as_ref().map_or("\r\nGPU support: none".into(), |g| format!("\r\nGPU support: {} {}", g.name, level(g.verified)));
    r += &format!("\r\nBoard chip: {}\r\nGPU chip: {}\r\nStatus: {}", s.board_chip, s.gpu_chip, s.text.replace('\n', " / "));
    r + &format!("\r\nLook: {} leds={}", a.look.borrow().encode(), a.settings.borrow().count_code)
}

fn copy_diagnostics() {
    let text = diagnostics();
    let w = wide(&text);
    let ok = unsafe {
        OpenClipboard(app().ui.get()) != 0 && {
            EmptyClipboard();
            let m = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2);
            let p = GlobalLock(m) as *mut u16;
            if !p.is_null() {
                p.copy_from_nonoverlapping(w.as_ptr(), w.len());
                GlobalUnlock(m);
            }
            let ok = !p.is_null() && !SetClipboardData(13, m as _).is_null(); // CF_UNICODETEXT
            CloseClipboard();
            ok
        }
    };
    message(&if ok { format!("{}\n\n{text}", t(Msg::Copied)) } else { text });
}

fn click(id: i32) {
    let a = app();
    let win = a.ui.get();
    match id {
        PRESET => choose_preset(),
        SAVE => save_preset(),
        DELETE => delete_preset(),
        LINKED => {
            let v = !a.look.borrow().linked;
            a.look.borrow_mut().linked = v;
            ui(|u| u.selected.set(0));
            refresh();
            a.changed();
        }
        LEDS => {
            let current = a.settings.borrow().count_code;
            let items: Vec<String> = (0..3).map(led_text).collect();
            if let Some(i) = menu(win, &items, Some(current as usize), Some(LEDS)) {
                a.settings.borrow_mut().count_code = i as u8;
                refresh();
                a.commit(true);
            }
        }
        AUTOSTART => {
            let on = !registry::autostart();
            if !registry::set_autostart(on) {
                message(t(Msg::AutostartFailed));
            }
            ui(|u| u.autostart.set(registry::autostart()));
            refresh();
        }
        DIAGNOSTICS => copy_diagnostics(),
        LANGUAGE => {
            let items: Vec<String> = LANGUAGES.iter().map(|l| l.1.into()).collect();
            if let Some(i) = menu(win, &items, Some(lang::current()), Some(LANGUAGE)) {
                lang::set(i);
                a.settings.borrow_mut().language = LANGUAGES[i].0.into();
                a.save();
                apply_font();
                refresh();
                a.send(false); // rewrites the status line in the new language
            }
        }
        _ if (EFFECT..EFFECT + rows() as i32).contains(&id) => {
            let row = (id - EFFECT) as usize;
            let effects = offered_effects();
            let items: Vec<String> = effects.iter().map(|e| effect_name(*e).into()).collect();
            let current = effects.iter().position(|e| *e == shown_effect(row));
            if let Some(i) = menu(win, &items, current, Some(id)) {
                let zone = row_id(row); // reads the look, so it must come before borrow_mut
                let mut z = a.look.borrow().get(zone);
                z.effect = effects[i];
                a.look.borrow_mut().set(zone, z);
                ui(|u| u.selected.set(row));
                refresh();
                a.changed();
            }
        }
        _ if (COLOR..COLOR + rows() as i32).contains(&id) => {
            let row = (id - COLOR) as usize;
            ui(|u| u.selected.set(row));
            refresh();
            pick_color(row);
        }
        _ if (SWATCH..SWATCH + SWATCHES.len() as i32).contains(&id) => {
            set_color(ui(|u| u.selected.get()).unwrap_or(0), SWATCHES[(id - SWATCH) as usize]);
        }
        _ => {}
    }
}

fn slide(id: i32) {
    let a = app();
    let v = unsafe { SendMessageW(item(id), TBM_GETPOS, 0, 0) } as u32;
    {
        let mut l = a.look.borrow_mut();
        let field = if id == SPEED { &mut l.speed } else { &mut l.brightness };
        if *field == v {
            return;
        }
        *field = v;
    }
    if id == SPEED {
        set_text(V_SPEED, &v.to_string());
    } else {
        set_text(V_BRIGHTNESS, &format!("{v}%"));
    }
    a.changed();
}

// ---- drawing ----

unsafe fn fill(dc: HDC, r: &RECT, c: Rgb) {
    let b = CreateSolidBrush(cref(c));
    FillRect(dc, r, b);
    DeleteObject(b as _);
}

unsafe fn frame(dc: HDC, r: &RECT, c: Rgb) {
    let b = CreateSolidBrush(cref(c));
    FrameRect(dc, r, b);
    DeleteObject(b as _);
}

unsafe fn shape(dc: HDC, points: &[POINT], c: Rgb) {
    let (b, p) = (CreateSolidBrush(cref(c)), CreatePen(PS_SOLID, 1, cref(c)));
    let (ob, op) = (SelectObject(dc, b as _), SelectObject(dc, p as _));
    Polygon(dc, points.as_ptr(), points.len() as i32);
    SelectObject(dc, ob);
    SelectObject(dc, op);
    DeleteObject(b as _);
    DeleteObject(p as _);
}

unsafe fn text_in(dc: HDC, s: &str, mut r: RECT, c: Rgb, flags: u32) {
    if s.is_empty() {
        return; // an empty Vec has no valid address, which DrawTextW reads anyway
    }
    SetBkMode(dc, TRANSPARENT as _);
    SetTextColor(dc, cref(c));
    let w: Vec<u16> = s.encode_utf16().collect();
    DrawTextW(dc, w.as_ptr(), w.len() as i32, &mut r, flags | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
}

unsafe fn draw_button(d: &DRAWITEMSTRUCT) {
    let id = d.CtlID as i32;
    let (dc, r) = (d.hDC, d.rcItem);
    let disabled = d.itemState & ODS_DISABLED != 0;
    let focused = d.itemState & ODS_FOCUS != 0 && d.itemState & ODS_NOFOCUSRECT == 0;
    let edge = if focused { ACCENT } else { EDGE };
    let fg = if disabled { EDGE } else { TEXT };
    let mut buf = [0u16; 256];
    GetWindowTextW(d.hwndItem, buf.as_mut_ptr(), 256);
    let s = narrow(&buf);

    if id == LINKED || id == AUTOSTART {
        fill(dc, &r, BACK);
        let on = if id == LINKED { app().look.borrow().linked } else { ui(|u| u.autostart.get()).unwrap_or(false) };
        let (n, top) = (px(16), (r.bottom - px(16)) / 2);
        let b = RECT { left: 0, top, right: n, bottom: top + n };
        fill(dc, &b, if on && !disabled { Rgb(0, 103, 192) } else { PANEL });
        frame(dc, &b, if focused { ACCENT } else { DIM });
        if on {
            let p = |x: i32, y: i32| POINT { x: px(x), y: top + px(y) };
            shape(dc, &[p(3, 8), p(7, 12), p(13, 5), p(12, 4), p(7, 9), p(4, 7)], TEXT);
        }
        text_in(dc, &s, RECT { left: n + px(7), ..r }, fg, DT_LEFT);
        return;
    }
    let row_color = (COLOR..COLOR + 20).contains(&id).then(|| app().look.borrow().get(row_id((id - COLOR) as usize)).color);
    let swatch = (id - SWATCH) as usize;
    let back = match row_color {
        Some(c) if !disabled => c,
        _ if id >= SWATCH && swatch < SWATCHES.len() && !disabled => SWATCHES[swatch],
        _ => PANEL,
    };
    fill(dc, &r, back);
    frame(dc, &r, edge);
    if focused {
        frame(dc, &RECT { left: 1, top: 1, right: r.right - 1, bottom: r.bottom - 1 }, ACCENT);
    }
    if id >= SWATCH && swatch < SWATCHES.len() {
        return; // its text is only for screen readers
    }
    let dropdown = matches!(id, PRESET | LEDS | LANGUAGE) || (EFFECT..EFFECT + 20).contains(&id);
    if dropdown {
        let (x, y) = (r.right - px(15), r.bottom / 2);
        let w = px(4);
        shape(dc, &[POINT { x: x - w, y: y - w / 2 }, POINT { x: x + w, y: y - w / 2 }, POINT { x, y: y + w / 2 }], fg);
        text_in(dc, &s, RECT { left: px(9), right: r.right - px(24), ..r }, fg, DT_LEFT);
    } else {
        let c = match row_color {
            Some(c) if c.is_light() => Rgb::BLACK,
            Some(_) => Rgb::WHITE,
            None => fg,
        };
        text_in(dc, &s, r, c, DT_CENTER);
    }
}

unsafe fn draw_slider(d: &NMCUSTOMDRAW) -> LRESULT {
    if d.dwDrawStage == CDDS_PREPAINT {
        return CDRF_NOTIFYITEMDRAW as LRESULT;
    }
    if d.dwDrawStage != CDDS_ITEMPREPAINT {
        return CDRF_DODEFAULT as LRESULT;
    }
    let on = IsWindowEnabled(d.hdr.hwndFrom) != 0;
    match d.dwItemSpec as u32 {
        TBCD_CHANNEL => {
            let y = (d.rc.top + d.rc.bottom) / 2;
            fill(d.hdc, &RECT { top: y - px(1), bottom: y + px(1), ..d.rc }, if on { DIM } else { EDGE });
        }
        TBCD_THUMB => {
            let c = if !on { EDGE } else if GetFocus() == d.hdr.hwndFrom { ACCENT } else { TEXT };
            fill(d.hdc, &d.rc, c);
        }
        _ => {}
    }
    CDRF_SKIPDEFAULT as LRESULT
}

// ---- windows ----

const STYLE: u32 = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;

unsafe extern "system" fn ui_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match m {
        WM_COMMAND => {
            let (id, code) = ((wp & 0xFFFF) as i32, (wp >> 16) as u32);
            if id == IDOK && lp == 0 {
                PostMessageW(GetFocus(), BM_CLICK, 0, 0); // Enter presses the focused button
            } else if lp != 0 && (code == BN_CLICKED || code == BN_DOUBLECLICKED) {
                click(id);
            }
            0
        }
        WM_HSCROLL => {
            slide(GetDlgCtrlID(lp as HWND));
            0
        }
        WM_DRAWITEM => {
            draw_button(&*(lp as *const DRAWITEMSTRUCT));
            1
        }
        WM_NOTIFY => {
            let n = &*(lp as *const NMHDR);
            if n.code == NM_CUSTOMDRAW { draw_slider(&*(lp as *const NMCUSTOMDRAW)) } else { 0 }
        }
        WM_CTLCOLORSTATIC => {
            let id = GetDlgCtrlID(lp as HWND);
            let a = app();
            let c = match id {
                STATUS if a.zones.is_empty() => BAD,
                STATUS => match a.status() {
                    s if s.text.is_empty() => DIM,
                    s if s.ok => GOOD,
                    _ => BAD,
                },
                _ if (NAME..NAME + 20).contains(&id) => {
                    let selected = ui(|u| u.selected.get()) == Some((id - NAME) as usize);
                    if selected && !a.look.borrow().linked { ACCENT } else { TEXT }
                }
                V_BRIGHTNESS | V_SPEED => TEXT,
                _ => DIM,
            };
            SetTextColor(wp as HDC, cref(c));
            SetBkColor(wp as HDC, cref(BACK));
            ui(|u| u.back as LRESULT).unwrap_or(0)
        }
        WM_DESTROY => {
            app().ui.set(null_mut());
            if let Some(u) = UI.with(|u| u.borrow_mut().take()) {
                DeleteObject(u.font.get() as _);
                // The class keeps using the background brush, so it stays.
            }
            0
        }
        _ => DefWindowProcW(h, m, wp, lp),
    }
}

pub fn close() {
    let w = app().ui.get();
    if !w.is_null() {
        unsafe { DestroyWindow(w) };
    }
}

fn register(name: &str, f: WNDPROC) -> HBRUSH {
    thread_local!(static BRUSH: Cell<HBRUSH> = const { Cell::new(null_mut()) });
    unsafe {
        if BRUSH.get().is_null() {
            BRUSH.set(CreateSolidBrush(cref(BACK)));
        }
        let name = wide(name);
        let mut c: WNDCLASSW = zeroed();
        c.lpfnWndProc = f;
        c.hInstance = GetModuleHandleW(null());
        c.hIcon = app().icon;
        c.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        c.hbrBackground = BRUSH.get();
        c.lpszClassName = name.as_ptr();
        RegisterClassW(&c); // fails harmlessly when already registered
        BRUSH.get()
    }
}

unsafe fn child(parent: HWND, class: &str, id: i32, style: u32) -> HWND {
    CreateWindowExW(0, wide(class).as_ptr(), null(), WS_CHILD | style, 0, 0, 10, 10, parent, id as isize as _, GetModuleHandleW(null()), null())
}

pub fn show() {
    let a = app();
    unsafe {
        if !a.ui.get().is_null() {
            ShowWindow(a.ui.get(), SW_RESTORE);
            SetForegroundWindow(a.ui.get());
            return;
        }
        InitCommonControlsEx(&INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_BAR_CLASSES });
        let back = register("MyLight.Window", Some(ui_proc));
        let title = wide("MyLight");
        let win = CreateWindowExW(
            WS_EX_CONTROLPARENT, wide("MyLight.Window").as_ptr(), title.as_ptr(), STYLE,
            CW_USEDEFAULT, CW_USEDEFAULT, 100, 100, null_mut(), null_mut(), GetModuleHandleW(null()), null(),
        );
        if win.is_null() {
            return;
        }
        a.ui.set(win);
        UI.set(Some(Ui { font: Cell::new(null_mut()), back, selected: Cell::new(0), autostart: Cell::new(registry::autostart()) }));
        let dark = 1i32;
        DwmSetWindowAttribute(win, 20, &dark as *const i32 as _, 4); // dark title bar

        for (id, ..) in layout().0 {
            match id {
                BRIGHTNESS | SPEED => {
                    let c = child(win, "msctls_trackbar32", id, WS_TABSTOP | TBS_NOTICKS | TBS_FIXEDLENGTH);
                    let (min, max, step) = if id == SPEED { (1, 10, 1) } else { (5, 100, 5) };
                    SendMessageW(c, TBM_SETTHUMBLENGTH, px(18) as usize, 0);
                    SendMessageW(c, TBM_SETRANGEMIN, 0, min);
                    SendMessageW(c, TBM_SETRANGEMAX, 0, max);
                    SendMessageW(c, TBM_SETLINESIZE, 0, step);
                    SendMessageW(c, TBM_SETPAGESIZE, 0, step * 2);
                }
                NAME.. => {
                    let align = if id == V_BRIGHTNESS || id == V_SPEED { SS_RIGHT } else { 0 };
                    let center = if id == STATUS { 0 } else { SS_CENTERIMAGE };
                    child(win, "STATIC", id, align | center | SS_NOPREFIX);
                }
                _ => {
                    child(win, "BUTTON", id, WS_TABSTOP | BS_OWNERDRAW as u32);
                }
            }
        }
        for (i, c) in SWATCHES.iter().enumerate() {
            set_text(SWATCH + i as i32, &format!("#{}", c.hex()));
        }
        apply_font();
        refresh();

        // Centre on the main screen
        let (mut r, mut area): (RECT, RECT) = (zeroed(), zeroed());
        GetWindowRect(win, &mut r);
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut area as *mut RECT as _, 0);
        let x = (area.left + area.right - (r.right - r.left)) / 2;
        let y = (area.top + area.bottom - (r.bottom - r.top)) / 2;
        SetWindowPos(win, null_mut(), x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER);
        ShowWindow(win, SW_SHOW);
        SetForegroundWindow(win);
    }
}

// ---- small window asking for a name ----

const EDIT: i32 = 10;

unsafe extern "system" fn ask_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match m {
        WM_COMMAND => {
            let id = (wp & 0xFFFF) as i32;
            if id == IDOK {
                let mut b = [0u16; 64];
                GetWindowTextW(GetDlgItem(h, EDIT), b.as_mut_ptr(), 64);
                ANSWER.set(Some(narrow(&b)));
            }
            if id == IDOK || id == IDCANCEL {
                PostMessageW(h, WM_CLOSE, 0, 0);
            }
            0
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
            SetTextColor(wp as HDC, cref(TEXT));
            SetBkColor(wp as HDC, cref(BACK));
            ui(|u| u.back as LRESULT).unwrap_or(0)
        }
        WM_CLOSE => {
            // The owner must be usable again before this window goes, or another app comes to the front.
            EnableWindow(app().ui.get(), 1);
            DestroyWindow(h);
            0
        }
        _ => DefWindowProcW(h, m, wp, lp),
    }
}

fn ask(title: &str, value: &str) -> Option<String> {
    let owner = app().ui.get();
    ANSWER.set(None);
    unsafe {
        register("MyLight.Ask", Some(ask_proc));
        let style = WS_POPUP | WS_CAPTION | WS_SYSMENU;
        let (mut r, mut o) = (RECT { left: 0, top: 0, right: px(300), bottom: px(94) }, zeroed::<RECT>());
        AdjustWindowRectEx(&mut r, style, 0, 0);
        GetWindowRect(owner, &mut o);
        let win = CreateWindowExW(
            WS_EX_CONTROLPARENT, wide("MyLight.Ask").as_ptr(), wide(title).as_ptr(), style,
            o.left + px(60), o.top + px(80), r.right - r.left, r.bottom - r.top, owner, null_mut(), GetModuleHandleW(null()), null(),
        );
        if win.is_null() {
            return None;
        }
        let dark = 1i32;
        DwmSetWindowAttribute(win, 20, &dark as *const i32 as _, 4);
        let edit = child(win, "EDIT", EDIT, WS_TABSTOP | WS_BORDER | WS_VISIBLE | ES_AUTOHSCROLL as u32);
        let ok = child(win, "BUTTON", IDOK, WS_TABSTOP | WS_VISIBLE | BS_DEFPUSHBUTTON as u32);
        let no = child(win, "BUTTON", IDCANCEL, WS_TABSTOP | WS_VISIBLE);
        for (c, x, y, w, h, s) in [
            (edit, 14, 14, 272, 24, value),
            (ok, 118, 52, 80, 28, t(Msg::Save)),
            (no, 206, 52, 80, 28, t(Msg::Cancel)),
        ] {
            SendMessageW(c, WM_SETFONT, ui(|u| u.font.get()).unwrap_or(null_mut()) as usize, 0);
            SetWindowTextW(c, wide(s).as_ptr());
            MoveWindow(c, px(x), px(y), px(w), px(h), 1);
        }
        SendMessageW(edit, EM_SETLIMITTEXT, 40, 0);
        SendMessageW(edit, EM_SETSEL, 0, -1);
        EnableWindow(owner, 0);
        ShowWindow(win, SW_SHOW);
        SetFocus(edit);
        let mut m: MSG = zeroed();
        while IsWindow(win) != 0 {
            if GetMessageW(&mut m, null_mut(), 0, 0) <= 0 {
                PostQuitMessage(0); // hand the request to the main loop
                return None;
            }
            if IsDialogMessageW(win, &m) == 0 {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }
    ANSWER.take()
}
