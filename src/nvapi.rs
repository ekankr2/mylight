// SPDX-License-Identifier: GPL-2.0-only
//! The few NVIDIA driver calls needed to reach the lighting chip on a graphics card.

use crate::models::GpuModel;
use std::ffi::c_void;
use std::mem::{size_of, transmute, zeroed};
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};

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
pub struct NvApi {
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
    pub fn load() -> Option<NvApi> {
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

    pub fn find(&self, model: &GpuModel) -> Option<Card<'_>> {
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
        .map(|gpu| Card { api: self, gpu })
    }
}

pub struct Card<'a> {
    api: &'a NvApi,
    gpu: Handle,
}

impl Card<'_> {
    pub fn chip(&self, address: u8, speed_khz: u32) -> Bus<'_> {
        Bus { card: self, address, speed_khz }
    }
}

/// One chip on the card's internal bus.
pub struct Bus<'a> {
    card: &'a Card<'a>,
    address: u8,
    /// NVIDIA's own scale: 0 is the default speed, 2 is 10 kHz
    speed_khz: u32,
}

impl Bus<'_> {
    fn transfer(&self, f: I2c, reg: Option<u8>, data: &mut [u8]) -> i32 {
        let mut r = reg.unwrap_or(0);
        unsafe {
            let mut i: I2cInfo = zeroed();
            i.version = size_of::<I2cInfo>() as u32 | 3 << 16;
            i.address = self.address << 1;
            if reg.is_some() {
                i.reg = &mut r;
                i.reg_size = 1;
            }
            i.data = data.as_mut_ptr();
            i.size = data.len() as u32;
            i.speed = 0xFFFF;
            i.speed_khz = self.speed_khz;
            i.port = 1;
            i.port_set = 1;
            let mut unknown = 0;
            f(self.card.gpu, &mut i, &mut unknown)
        }
    }

    /// Returns 0 on success, like the driver itself.
    pub fn read(&self, reg: Option<u8>, data: &mut [u8]) -> i32 {
        self.transfer(self.card.api.read, reg, data)
    }

    pub fn write(&self, reg: Option<u8>, data: &[u8]) -> i32 {
        self.transfer(self.card.api.write, reg, &mut data.to_vec())
    }

    pub fn read_byte(&self, reg: u8) -> Option<u8> {
        let mut b = [0];
        (self.read(Some(reg), &mut b) == 0).then_some(b[0])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn struct_matches_the_driver() {
        assert_eq!(size_of::<I2cInfo>(), 64);
    }
}
