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
const LINKED: i32 = 100;
const OTHER_COLOR: i32 = 101;
const BRIGHTNESS: i32 = 102;
const SPEED: i32 = 103;
const PRESET: i32 = 104;
const SAVE: i32 = 105;
const DELETE: i32 = 106;
const AUTOSTART: i32 = 107;
const OPTIONS: i32 = 108;
const EFFECT: i32 = 200; // + position in Effect::ALL
const SWATCH: i32 = 220; // + index
const ZONE: i32 = 240; // + row
const L_BRIGHTNESS: i32 = 300;
const L_SPEED: i32 = 301;
const L_PRESET: i32 = 302;
const V_BRIGHTNESS: i32 = 303;
const V_SPEED: i32 = 304;
const STATUS: i32 = 305;

const WIDTH: i32 = 460;
/// Height of the coloured area at the top, and of the strip in it that hints at movement
const TOP: i32 = 128;
const STRIP: i32 = 26;

struct Ui {
    font: Cell<HFONT>,
    big: Cell<HFONT>,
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
/// An empty item is a separator.
pub fn menu(owner: HWND, items: &[String], checked: &[usize], under: Option<i32>) -> Option<usize> {
    unsafe {
        let m = CreatePopupMenu();
        for (i, s) in items.iter().enumerate() {
            let flags = match s.as_str() {
                "" => MF_SEPARATOR,
                _ if checked.contains(&i) => MF_STRING | MF_CHECKED,
                _ => MF_STRING,
            };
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

fn selected() -> usize {
    ui(|u| u.selected.get()).unwrap_or(0)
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

fn offered(e: Effect) -> bool {
    e != Effect::Rainbow || app().look.borrow().linked && has_rainbow()
}

fn shown_effect(row: usize) -> Effect {
    let e = app().look.borrow().effective(row_id(row)).effect;
    if offered(e) { e } else { Effect::Cycle }
}

fn is_animated(e: Effect) -> bool {
    !matches!(e, Effect::Static | Effect::Off)
}

// ---- layout ----

/// Position of every control: id, x, y, width, height, visible.
fn layout() -> (Vec<(i32, i32, i32, i32, i32, bool)>, i32) {
    let shown = if app().look.borrow().linked { 1 } else { rows() as i32 };
    let mut v = Vec::new();
    for i in 0..rows() as i32 {
        let (left, right) = (WIDTH * i / shown, WIDTH * (i + 1) / shown);
        v.push((ZONE + i, left, 0, right - left, TOP, i < shown));
    }
    v.extend((0..SWATCHES.len() as i32).map(|i| (SWATCH + i, 20 + i * 42, 150, 42, 52, true)));
    let effects = Effect::ALL.into_iter().filter(|e| offered(*e)).count() as i32;
    let mut place = 0;
    for (i, e) in Effect::ALL.into_iter().enumerate() {
        let on = offered(e);
        v.push((EFFECT + i as i32, 20 + 420 * place / effects, 212, 420 / effects, 36, on));
        place += on as i32;
    }
    v.extend([
        (LINKED, 20, 264, 270, 30, rows() > 1),
        (OTHER_COLOR, 330, 264, 110, 30, true),
        (L_BRIGHTNESS, 20, 314, 80, 28, true),
        (BRIGHTNESS, 100, 314, 280, 28, true),
        (V_BRIGHTNESS, 382, 314, 58, 28, true),
        (L_SPEED, 20, 350, 80, 28, true),
        (SPEED, 100, 350, 280, 28, true),
        (V_SPEED, 382, 350, 58, 28, true),
        (L_PRESET, 20, 400, 80, 32, true),
        (PRESET, 100, 400, 180, 32, true),
        (SAVE, 288, 400, 72, 32, true),
        (DELETE, 368, 400, 72, 32, true),
        (AUTOSTART, 20, 446, 270, 32, true),
        (OPTIONS, 330, 446, 110, 32, true),
        (STATUS, 20, 494, 420, 48, true),
    ]);
    (v, 550)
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
        let mut r = RECT { left: 0, top: 0, right: px(WIDTH), bottom: px(height) };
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
        (LINKED, Msg::SameForAll),
        (OTHER_COLOR, Msg::OtherColor),
        (L_BRIGHTNESS, Msg::Brightness),
        (L_SPEED, Msg::Speed),
        (L_PRESET, Msg::Preset),
        (SAVE, Msg::Save),
        (DELETE, Msg::Delete),
        (AUTOSTART, Msg::Autostart),
        (OPTIONS, Msg::Options),
    ] {
        set_text(id, t(m));
    }
    for i in 0..rows() {
        let name = if !supported {
            t(Msg::NothingFound).into()
        } else if linked {
            t(Msg::Everything).into()
        } else {
            a.zones[i].name()
        };
        set_text(ZONE + i as i32, &name);
        enable(ZONE + i as i32, supported);
    }
    for (i, e) in Effect::ALL.into_iter().enumerate() {
        set_text(EFFECT + i as i32, effect_name(e));
        enable(EFFECT + i as i32, supported);
    }
    set_text(PRESET, a.preset.borrow().as_deref().unwrap_or(""));
    for id in [OTHER_COLOR, LINKED, BRIGHTNESS, SAVE, AUTOSTART].into_iter().chain(SWATCH..SWATCH + SWATCHES.len() as i32) {
        enable(id, supported);
    }
    enable(PRESET, supported && !a.settings.borrow().presets.is_empty());
    enable(DELETE, supported && a.preset.borrow().is_some());
    enable(SPEED, supported && (0..rows()).any(|i| is_animated(shown_effect(i))));
    let (b, s) = (a.look.borrow().brightness, a.look.borrow().speed);
    unsafe {
        SendMessageW(item(BRIGHTNESS), TBM_SETPOS, 1, b as isize);
        SendMessageW(item(SPEED), TBM_SETPOS, 1, s as isize);
    }
    set_text(V_BRIGHTNESS, &format!("{b}%"));
    set_text(V_SPEED, &s.to_string());
    update_status();
    place_all();
    tint_caption();
}

/// The title bar continues the coloured area. Windows 10 ignores this and keeps its dark one.
fn tint_caption() {
    let a = app();
    let (mut back, mut text) = (PANEL, TEXT);
    let z = a.look.borrow().get(ALL_ID);
    if !a.zones.is_empty() && a.look.borrow().linked && z.effect.has_color() {
        back = z.color;
        text = if back.is_light() { Rgb::BLACK } else { Rgb::WHITE };
    }
    for (attribute, c) in [(35, cref(back)), (36, cref(text))] {
        unsafe { DwmSetWindowAttribute(a.ui.get(), attribute, &c as *const u32 as _, 4) };
    }
}

pub fn update_status() {
    let a = app();
    if a.ui.get().is_null() {
        return;
    }
    let s = a.status();
    if a.zones.is_empty() {
        set_text(STATUS, t(Msg::NothingSent));
    } else if s.text.is_empty() {
        set_text(STATUS, t(Msg::Looking));
    } else {
        set_text(STATUS, &s.text);
    }
}

fn apply_font() {
    unsafe {
        let make = |tenths: i32, weight| {
            let height = -(px(96) * tenths / 720);
            CreateFontW(height, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, wide(LANGUAGES[lang::current()].2).as_ptr())
        };
        let (font, big) = (make(105, 400), make(200, 700));
        for (id, ..) in layout().0 {
            SendMessageW(item(id), WM_SETFONT, font as usize, 0);
        }
        if let Some(old) = ui(|u| [u.font.replace(font), u.big.replace(big)]) {
            old.iter().for_each(|f| {
                DeleteObject(*f as _);
            });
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
    let Some(i) = menu(a.ui.get(), &shown, current.as_slice(), Some(PRESET)) else { return };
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

/// Everything that is set once and then left alone.
fn options() {
    let a = app();
    let mut items: Vec<String> = LANGUAGES.iter().map(|l| l.1.into()).collect();
    let mut checked = vec![lang::current()];
    if a.hw.board.as_ref().is_some_and(|b| b.maker == Maker::Gigabyte) {
        items.push(String::new());
        checked.push(items.len() + a.settings.borrow().count_code as usize);
        items.extend(["32", "64", "256"].map(|n| tf(Msg::LedsPerHeader, n)));
    }
    items.extend([String::new(), t(Msg::Diagnostics).into()]);
    let last = items.len() - 1;
    match menu(a.ui.get(), &items, &checked, Some(OPTIONS)) {
        Some(i) if i < LANGUAGES.len() => {
            lang::set(i);
            a.settings.borrow_mut().language = LANGUAGES[i].0.into();
            a.save();
            apply_font();
            refresh();
            a.send(false); // rewrites the status line in the new language
        }
        Some(i) if i == last => copy_diagnostics(),
        Some(i) => {
            a.settings.borrow_mut().count_code = (i - LANGUAGES.len() - 1) as u8;
            a.commit(true);
        }
        None => {}
    }
}

fn click(id: i32) {
    let a = app();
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
        AUTOSTART => {
            let on = !registry::autostart();
            if !registry::set_autostart(on) {
                message(t(Msg::AutostartFailed));
            }
            ui(|u| u.autostart.set(registry::autostart()));
            refresh();
        }
        OTHER_COLOR => pick_color(selected()),
        OPTIONS => options(),
        _ if (EFFECT..EFFECT + Effect::ALL.len() as i32).contains(&id) => {
            let zone = row_id(selected()); // reads the look, so it must come before borrow_mut
            let mut z = a.look.borrow().get(zone);
            z.effect = Effect::ALL[(id - EFFECT) as usize];
            a.look.borrow_mut().set(zone, z);
            refresh();
            a.changed();
        }
        _ if (ZONE..ZONE + rows() as i32).contains(&id) => {
            ui(|u| u.selected.set((id - ZONE) as usize));
            refresh();
        }
        _ if (SWATCH..SWATCH + SWATCHES.len() as i32).contains(&id) => {
            set_color(selected(), SWATCHES[(id - SWATCH) as usize]);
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

    if (ZONE..ZONE + 20).contains(&id) {
        return draw_zone(dc, r, (id - ZONE) as usize, &s, disabled, focused);
    }
    if (SWATCH..SWATCH + SWATCHES.len() as i32).contains(&id) {
        return draw_swatch(dc, r, SWATCHES[(id - SWATCH) as usize], disabled, focused);
    }
    if (EFFECT..EFFECT + Effect::ALL.len() as i32).contains(&id) {
        return draw_effect(dc, r, Effect::ALL[(id - EFFECT) as usize], &s, disabled, focused);
    }
    if id == LINKED || id == AUTOSTART {
        fill(dc, &r, BACK);
        let on = if id == LINKED { app().look.borrow().linked } else { ui(|u| u.autostart.get()).unwrap_or(false) };
        let (n, top) = (px(16), (r.bottom - px(16)) / 2);
        let b = RECT { left: 0, top, right: n, bottom: top + n };
        fill(dc, &b, if on && !disabled { TEXT } else { PANEL });
        frame(dc, &b, if focused { ACCENT } else { DIM });
        if on {
            let p = |x: i32, y: i32| POINT { x: px(x), y: top + px(y) };
            shape(dc, &[p(3, 8), p(7, 12), p(13, 5), p(12, 4), p(7, 9), p(4, 7)], BACK);
        }
        text_in(dc, &s, RECT { left: n + px(7), ..r }, fg, DT_LEFT);
        return;
    }
    fill(dc, &r, PANEL);
    frame(dc, &r, edge);
    if id == PRESET || id == OPTIONS {
        let (x, y) = (r.right - px(16), r.bottom / 2);
        let w = px(4);
        shape(dc, &[POINT { x: x - w, y: y - w / 2 }, POINT { x: x + w, y: y - w / 2 }, POINT { x, y: y + w / 2 }], fg);
        text_in(dc, &s, RECT { left: px(11), right: r.right - px(26), ..r }, fg, DT_LEFT);
    } else {
        text_in(dc, &s, r, fg, DT_CENTER);
    }
}

/// A triangle standing on the lower edge of `r`, pointing up at what is selected.
unsafe fn pointer(dc: HDC, r: &RECT, c: Rgb) {
    let (x, w) = ((r.left + r.right) / 2, px(8));
    shape(dc, &[POINT { x: x - w, y: r.bottom }, POINT { x: x + w, y: r.bottom }, POINT { x, y: r.bottom - w }], c);
}

fn hue(part: f64) -> Rgb {
    let f = |shift: f64| (((part * 6.0 + shift) % 6.0 - 3.0).abs() - 1.0).clamp(0.0, 1.0) * 255.0;
    Rgb(f(0.0) as u8, f(4.0) as u8, f(2.0) as u8)
}

/// Part of the coloured area at the top: what one zone, or all of them, is showing.
unsafe fn draw_zone(dc: HDC, r: RECT, row: usize, name: &str, disabled: bool, focused: bool) {
    let linked = app().look.borrow().linked;
    let z = app().look.borrow().get(row_id(row));
    let effect = shown_effect(row);
    let lit = !disabled && effect.has_color();
    let back = if lit { z.color } else { PANEL };
    let fg = match () {
        _ if !lit => TEXT,
        _ if back.is_light() => Rgb::BLACK,
        _ => Rgb::WHITE,
    };
    fill(dc, &r, back);
    if !disabled && is_animated(effect) {
        let n = 60;
        for i in 0..n {
            let part = i as f64 / n as f64;
            let c = if effect == Effect::Breathe { z.color.dimmed((255.0 * (0.5 + 0.5 * (part * 12.566).cos())) as u8) } else { hue(part) };
            fill(dc, &RECT { left: r.right * i / n, right: r.right * (i + 1) / n, top: r.bottom - px(STRIP), bottom: r.bottom }, c);
        }
    }
    let old = SelectObject(dc, ui(|u| if linked { u.big.get() } else { u.font.get() }).unwrap_or(null_mut()) as _);
    let left = px(if linked { 20 } else { 12 });
    let mut area = RECT { left, top: px(if linked { 18 } else { 14 }), right: r.right - px(6), bottom: r.bottom };
    SetBkMode(dc, TRANSPARENT as _);
    SetTextColor(dc, cref(fg));
    let w: Vec<u16> = name.encode_utf16().collect();
    let height = DrawTextW(dc, w.as_ptr(), w.len() as i32, &mut area, DT_LEFT | DT_WORDBREAK | DT_NOPREFIX);
    SelectObject(dc, ui(|u| u.font.get()).unwrap_or(null_mut()) as _);
    if !disabled {
        let top = area.top + height + px(3);
        let mut line = effect_name(effect).to_string();
        if linked && lit {
            line += &format!("  #{}", z.color.hex());
        }
        text_in(dc, &line, RECT { left, top, right: r.right, bottom: top + px(22) }, fg, DT_LEFT);
    }
    SelectObject(dc, old);
    if !linked && row == selected() {
        pointer(dc, &r, BACK);
    }
    if focused {
        frame(dc, &r, fg);
        frame(dc, &RECT { left: 1, top: 1, right: r.right - 1, bottom: r.bottom - 1 }, fg);
    }
}

unsafe fn draw_swatch(dc: HDC, r: RECT, c: Rgb, disabled: bool, focused: bool) {
    let z = app().look.borrow().get(row_id(selected()));
    let square = RECT { bottom: r.bottom - px(12), ..r };
    fill(dc, &r, BACK);
    fill(dc, &square, if disabled { PANEL } else { c });
    if focused {
        for i in 0..px(3) {
            frame(dc, &RECT { left: i, top: i, right: square.right - i, bottom: square.bottom - i }, if c.is_light() { Rgb::BLACK } else { Rgb::WHITE });
        }
    }
    if !disabled && z.effect.has_color() && z.color == c {
        pointer(dc, &r, TEXT);
    }
}

unsafe fn draw_effect(dc: HDC, r: RECT, e: Effect, name: &str, disabled: bool, focused: bool) {
    let on = !disabled && shown_effect(selected()) == e;
    fill(dc, &r, BACK);
    text_in(dc, name, r, if on { TEXT } else if disabled { EDGE } else { DIM }, DT_CENTER);
    fill(dc, &RECT { top: r.bottom - px(if on { 3 } else { 1 }), ..r }, if on { TEXT } else { EDGE });
    if focused {
        frame(dc, &r, ACCENT);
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
            let track = RECT { top: y - px(1), bottom: y + px(1), ..d.rc };
            fill(d.hdc, &track, EDGE);
            if on {
                let mut thumb: RECT = zeroed();
                SendMessageW(d.hdr.hwndFrom, TBM_GETTHUMBRECT, 0, &mut thumb as *mut RECT as _);
                fill(d.hdc, &RECT { right: thumb.left, ..track }, TEXT);
            }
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
                STATUS if !a.zones.is_empty() && !a.status().text.is_empty() && !a.status().ok => BAD,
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
                DeleteObject(u.big.get() as _);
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
        UI.set(Some(Ui { font: Cell::new(null_mut()), big: Cell::new(null_mut()), back, selected: Cell::new(0), autostart: Cell::new(registry::autostart()) }));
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
                L_BRIGHTNESS.. => {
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
