// SPDX-License-Identifier: GPL-2.0-only
//! ZOTAC cards with the lighting chip at I2C address 0x4A.
//! Protocol from OpenRGB merge request 2625 (Zotac4AGPUController) by Peter Berendi.
//!
//! The card stores every write in its own flash, so identical settings are never sent twice and
//! animations always use the card's built-in effects.

use crate::look::{Effect, Look, Rgb, ZoneState};
use crate::models::GpuModel;
use crate::lang::{t, Msg};
use std::ffi::c_void;
use std::mem::{size_of, transmute, zeroed};
use std::ptr::null_mut;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};

const ADDRESS: u8 = 0x4A;
const REGISTER: u8 = 0x5A;
/// Commands closer together than about 113 ms are dropped by the card.
const GAP: Duration = Duration::from_millis(200);

type Handle = *mut c_void;

#[repr(C)]
struct I2cInfo {
    version: u32,
    display_mask: u32,
    is_ddc: u8,
    address: u8,
    reg: *mut u8,
    reg_size: u32,
    data: *mut u8,
    size: u32,
    speed: u32,
    speed_khz: u32,
    port: u8,
    port_set: u32,
}

type Query = unsafe extern "C" fn(u32) -> *mut c_void;
type NoArgs = unsafe extern "C" fn() -> i32;
type EnumGpus = unsafe extern "C" fn(*mut Handle, *mut i32) -> i32;
type PciIds = unsafe extern "C" fn(Handle, *mut u32, *mut u32, *mut u32, *mut u32) -> i32;
type I2c = unsafe extern "C" fn(Handle, *mut I2cInfo, *mut u32) -> i32;

/// The NVIDIA library, loaded only while it is needed because it takes several megabytes.
struct NvApi {
    module: HMODULE,
    unload: Option<NoArgs>,
    enum_gpus: EnumGpus,
    pci_ids: PciIds,
    read: I2c,
    write: I2c,
}

impl Drop for NvApi {
    fn drop(&mut self) {
        unsafe {
            if let Some(f) = self.unload {
                f();
            }
            FreeLibrary(self.module);
        }
    }
}

impl NvApi {
    fn load() -> Option<NvApi> {
        unsafe {
            let module = LoadLibraryExW(crate::wide("nvapi64.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if module.is_null() {
                return None;
            }
            let api = NvApi::connect(module);
            if api.is_none() {
                FreeLibrary(module);
            }
            api
        }
    }

    unsafe fn connect(module: HMODULE) -> Option<NvApi> {
        let query: Query = transmute(GetProcAddress(module, c"nvapi_QueryInterface".as_ptr() as _)?);
        let get = |id| {
            let p = query(id);
            (!p.is_null()).then_some(p)
        };
        let init: NoArgs = transmute(get(0x0150E828)?);
        let enum_gpus: EnumGpus = transmute(get(0xE5AC921F)?);
        let pci_ids: PciIds = transmute(get(0x2DDFB66E)?);
        let read: I2c = transmute(get(0x4D7B0709)?);
        let write: I2c = transmute(get(0x283AC65A)?);
        let unload: Option<NoArgs> = get(0xD22BDD7E).map(|p| transmute(p));
        (init() == 0).then_some(NvApi { module, unload, enum_gpus, pci_ids, read, write })
    }

    fn find(&self, model: &GpuModel) -> Option<Handle> {
        let mut list = [null_mut(); 64];
        let mut n = 0;
        unsafe {
            if (self.enum_gpus)(list.as_mut_ptr(), &mut n) != 0 {
                return None;
            }
            list.iter().take(n.clamp(0, 64) as usize).copied().find(|&h| {
                let (mut dev, mut sub, mut rev, mut ext) = (0, 0, 0, 0);
                (self.pci_ids)(h, &mut dev, &mut sub, &mut rev, &mut ext) == 0 && dev == model.device && sub == model.subsystem
            })
        }
    }

    fn i2c(&self, f: I2c, gpu: Handle, data: &mut [u8]) -> i32 {
        let mut reg = REGISTER;
        unsafe {
            let mut i: I2cInfo = zeroed();
            i.version = size_of::<I2cInfo>() as u32 | 3 << 16;
            i.address = ADDRESS << 1;
            i.reg = &mut reg;
            i.reg_size = 1;
            i.data = data.as_mut_ptr();
            i.size = data.len() as u32;
            i.speed = 0xFFFF;
            i.speed_khz = 2; // 10 kHz, required by this chip
            i.port = 1;
            i.port_set = 1;
            let mut unknown = 0;
            f(gpu, &mut i, &mut unknown)
        }
    }
}

fn packet(z: ZoneState, level: u8, slow: u16) -> [u8; 10] {
    let dim = |v: u8| (v as u32 * level as u32 / 255) as u8;
    let c = z.color;
    let mut c = Rgb(dim(c.0), dim(c.1), dim(c.2));
    let (mut mode, mut on_time) = (0, 45);
    match z.effect {
        Effect::Static => {}
        Effect::Breathe => (mode, on_time) = (1, 2 + slow as u8 * 10),
        // The card has no rainbow, so it cycles through colours instead.
        Effect::Cycle | Effect::Rainbow => {
            (mode, on_time) = (2, 2 + slow as u8 * 10);
            c = Rgb::BLACK;
        }
        Effect::Off => c = Rgb::BLACK,
    }
    [0, (z.effect != Effect::Off) as u8, mode, c.0, c.1, c.2, on_time, 10, 8, 0]
}

/// In a status reply, bytes 0-9 are the chip version and 10 onward repeat the last command from its
/// on/off byte. Only what the current mode uses is compared; the card may not keep the rest.
fn same_as_status(p: &[u8; 10], status: &[u8; 32]) -> bool {
    let s = &status[9..19];
    if p[1] != s[1] || p[1] == 0 {
        return p[1] == s[1];
    }
    p[2] == s[2] && (p[2] == 2 || p[3..6] == s[3..6]) && (p[2] == 0 || p[6] == s[6])
}

fn is_known_chip(v: &[u8]) -> bool {
    // N702E-1002, N764E-1001 and so on
    v.len() == 10 && v[0] == b'N' && v[4] == b'E' && v[5] == b'-' && v[1..4].iter().chain(&v[6..]).all(u8::is_ascii_digit)
}

pub struct Gpu {
    model: GpuModel,
    last_write: Option<Instant>,
    pub chip: String,
    pub error: String,
}

impl Gpu {
    pub fn new(model: GpuModel) -> Gpu {
        Gpu { model, last_write: None, chip: String::new(), error: String::new() }
    }

    fn fail(&mut self, text: &str) -> bool {
        self.error = text.into();
        false
    }

    /// Checks the connection and, when a look is given, applies it if the card is not already showing it.
    pub fn update(&mut self, look: Option<&Look>) -> bool {
        let Some(api) = NvApi::load() else {
            return self.fail(t(Msg::DriverMissing));
        };
        let Some(gpu) = api.find(&self.model) else {
            return self.fail(t(Msg::CardMissing));
        };
        let mut status = [0u8; 32];
        let r = api.i2c(api.read, gpu, &mut status);
        if r != 0 {
            return self.fail(&format!("{} ({r})", t(Msg::ChipSilent)));
        }
        if !is_known_chip(&status[..10]) {
            return self.fail(&format!("{}: {:02X?}", t(Msg::ChipUnknown), &status[..10]));
        }
        self.chip = status[..10].iter().map(|b| *b as char).collect();
        self.error.clear();
        let Some(look) = look else { return true };

        let mut z = look.effective("gpu");
        z.color = z.color.from_screen();
        let mut p = packet(z, look.level(), look.slow());
        if same_as_status(&p, &status) {
            return true;
        }
        if let Some(wait) = self.last_write.and_then(|t| GAP.checked_sub(t.elapsed())) {
            std::thread::sleep(wait);
        }
        let r = api.i2c(api.write, gpu, &mut p);
        self.last_write = Some(Instant::now());
        r == 0 || self.fail(&format!("{} ({r})", t(Msg::CommandFailed)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const C: Rgb = Rgb(0x11, 0x22, 0x33);

    fn p(effect: Effect, color: Rgb, slow: u16) -> [u8; 10] {
        packet(ZoneState { effect, color }, 255, slow)
    }

    // The same expected bytes as the C# version, which was confirmed on a real card.
    #[test]
    fn packets() {
        assert_eq!(p(Effect::Static, C, 5), [0, 1, 0, 0x11, 0x22, 0x33, 0x2D, 0x0A, 8, 0]);
        assert_eq!(p(Effect::Breathe, C, 5), [0, 1, 1, 0x11, 0x22, 0x33, 0x34, 0x0A, 8, 0]);
        assert_eq!(p(Effect::Cycle, C, 0), [0, 1, 2, 0, 0, 0, 2, 0x0A, 8, 0]);
        assert_eq!(p(Effect::Off, C, 5), [0, 0, 0, 0, 0, 0, 0x2D, 0x0A, 8, 0]);
        assert_eq!(size_of::<I2cInfo>(), 64);
    }

    #[test]
    fn identical_writes_are_skipped() {
        let mut blue = [0u8; 32]; // as read from the real card
        blue[..18].copy_from_slice(b"N764E-1001\x01\0\0\0\xFF\0\0\x08");
        assert!(is_known_chip(&blue[..10]));
        assert!(same_as_status(&p(Effect::Static, Rgb(0, 0, 255), 5), &blue));
        assert!(!same_as_status(&p(Effect::Static, Rgb(255, 0, 0), 5), &blue));
        assert!(!same_as_status(&p(Effect::Breathe, Rgb(0, 0, 255), 5), &blue));
        assert!(!same_as_status(&p(Effect::Off, C, 5), &blue));
        blue[10] = 0;
        assert!(same_as_status(&p(Effect::Off, C, 5), &blue));
        assert!(!is_known_chip(&[0xFF; 10]) && !is_known_chip(b"N76XE-1001"));
    }
}
