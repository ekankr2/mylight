// SPDX-License-Identifier: GPL-2.0-only
//! The few HID calls needed to reach the board's lighting chip.

use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use windows_sys::core::GUID;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;
use windows_sys::Win32::Devices::HumanInterfaceDevice::*;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows_sys::Win32::System::IO::*;

// Missing from windows-sys
const IOCTL_HID_GET_FEATURE: u32 = 0x000B_0192;

const WRITE_TIMEOUT: u32 = 1000;

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

pub struct Device {
    file: Handle,
    /// Report lengths, including the leading report number
    input: usize,
    output: usize,
    feature: usize,
}

// A file handle may be used from any thread.
unsafe impl Send for Device {}

/// What a HID device says about itself.
#[derive(Clone, Copy)]
pub struct Identity {
    pub vid: u16,
    pub pid: u16,
    pub page: u16,
    pub usage: u16,
}

pub struct Found {
    pub path: Vec<u16>,
    pub id: Identity,
    pub serial: String,
}

impl Device {
    fn create(path: &[u16], access: u32, flags: u32) -> Option<Handle> {
        let h = unsafe {
            CreateFileW(path.as_ptr(), access, FILE_SHARE_READ | FILE_SHARE_WRITE, null(), OPEN_EXISTING, flags, null_mut())
        };
        (h != INVALID_HANDLE_VALUE).then_some(Handle(h))
    }

    pub fn open(path: &[u16]) -> Option<Device> {
        let file = Device::create(path, GENERIC_READ | GENERIC_WRITE, FILE_FLAG_OVERLAPPED)?;
        let caps = capabilities(&file)?;
        Some(Device {
            file,
            input: caps.InputReportByteLength as usize,
            output: caps.OutputReportByteLength as usize,
            feature: caps.FeatureReportByteLength as usize,
        })
    }

    pub fn set_feature(&self, b: &[u8]) -> bool {
        let b = padded(b, self.feature);
        unsafe { HidD_SetFeature(self.file.0, b.as_ptr() as _, b.len() as u32) != 0 }
    }

    pub fn get_feature(&self, b: &mut [u8; 64]) -> bool {
        unsafe { HidD_GetFeature(self.file.0, b.as_mut_ptr() as _, 64) != 0 }
    }

    /// Like `get_feature`, but returns exactly what the device sent.
    pub fn read_feature(&self, report: u8, max: usize) -> Option<Vec<u8>> {
        let mut b = vec![0; max];
        b[0] = report;
        let p = b.as_mut_ptr();
        let n = self.wait(WRITE_TIMEOUT, |o| unsafe {
            DeviceIoControl(self.file.0, IOCTL_HID_GET_FEATURE, p as _, max as u32, p as _, max as u32, null_mut(), o)
        })?;
        b.truncate(n);
        Some(b)
    }

    pub fn write(&self, b: &[u8]) -> bool {
        let b = padded(b, self.output);
        self.wait(WRITE_TIMEOUT, |o| unsafe { WriteFile(self.file.0, b.as_ptr(), b.len() as u32, null_mut(), o) }).is_some()
    }

    /// The next message from the device. A leading report number of 0 is not part of it.
    pub fn read(&self, timeout: u32) -> Option<Vec<u8>> {
        let mut b = vec![0u8; self.input];
        let p = b.as_mut_ptr();
        let n = self.wait(timeout, |o| unsafe { ReadFile(self.file.0, p, b.len() as u32, null_mut(), o) })?;
        b.truncate(n);
        if b.first() == Some(&0) {
            b.remove(0);
        }
        (!b.is_empty()).then_some(b)
    }

    /// Drops messages left over from earlier questions.
    pub fn drain(&self) {
        for _ in 0..64 {
            if self.read(10).is_none() {
                break;
            }
        }
    }

    /// Runs one overlapped call and returns the number of bytes moved. When time runs out the call is
    /// cancelled and waited for, because Windows may use the buffer until then.
    fn wait(&self, timeout: u32, start: impl FnOnce(*mut OVERLAPPED) -> i32) -> Option<usize> {
        unsafe {
            let event = CreateEventW(null(), 1, 0, null());
            if event.is_null() {
                return None;
            }
            let event = Handle(event);
            let mut o: OVERLAPPED = zeroed();
            o.hEvent = event.0;
            if start(&mut o) == 0 {
                if GetLastError() != ERROR_IO_PENDING {
                    return None;
                }
                if WaitForSingleObject(event.0, timeout) != WAIT_OBJECT_0 {
                    CancelIoEx(self.file.0, &o);
                }
            }
            let mut n = 0;
            (GetOverlappedResult(self.file.0, &o, &mut n, 1) != 0).then_some(n as usize)
        }
    }
}

/// Windows only accepts full-length reports.
fn padded(b: &[u8], len: usize) -> Vec<u8> {
    let mut v = b.to_vec();
    v.resize(len.max(b.len()), 0);
    v
}

fn capabilities(f: &Handle) -> Option<HIDP_CAPS> {
    unsafe {
        let mut data = zeroed();
        if HidD_GetPreparsedData(f.0, &mut data) == 0 {
            return None;
        }
        let mut caps: HIDP_CAPS = zeroed();
        let r = HidP_GetCaps(data, &mut caps);
        HidD_FreePreparsedData(data);
        (r == HIDP_STATUS_SUCCESS).then_some(caps)
    }
}

fn identity(f: &Handle) -> Option<Identity> {
    unsafe {
        let mut a: HIDD_ATTRIBUTES = zeroed();
        a.Size = size_of::<HIDD_ATTRIBUTES>() as u32;
        if HidD_GetAttributes(f.0, &mut a) == 0 {
            return None;
        }
        let caps = capabilities(f)?;
        Some(Identity { vid: a.VendorID, pid: a.ProductID, page: caps.UsagePage, usage: caps.Usage })
    }
}

fn serial(f: &Handle) -> String {
    let mut b = [0u16; 127];
    let ok = unsafe { HidD_GetSerialNumberString(f.0, b.as_mut_ptr() as _, std::mem::size_of_val(&b) as u32) != 0 };
    if ok { crate::narrow(&b) } else { String::new() }
}

/// Every present device that `wanted` accepts.
pub fn find_all(wanted: impl Fn(&Identity) -> bool) -> Vec<Found> {
    let mut found = Vec::new();
    unsafe {
        let mut guid: GUID = zeroed();
        HidD_GetHidGuid(&mut guid);
        let set = SetupDiGetClassDevsW(&guid, null(), null_mut(), DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
        if set as isize == -1 {
            return found;
        }
        let mut d: SP_DEVICE_INTERFACE_DATA = zeroed();
        d.cbSize = size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
        let mut i = 0;
        while SetupDiEnumDeviceInterfaces(set, null(), &guid, i, &mut d) != 0 {
            i += 1;
            let mut need = 0;
            SetupDiGetDeviceInterfaceDetailW(set, &d, null_mut(), 0, &mut need, null_mut());
            if need < 8 {
                continue;
            }
            let mut buf = vec![0u32; (need as usize).div_ceil(4) + 1]; // zeroed tail keeps the path terminated
            buf[0] = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(set, &d, buf.as_mut_ptr() as _, need, null_mut(), null_mut()) == 0 {
                continue;
            }
            let chars = std::slice::from_raw_parts(buf[1..].as_ptr() as *const u16, (buf.len() - 1) * 2);
            let path: Vec<u16> = chars.iter().copied().take_while(|c| *c != 0).chain([0]).collect();
            // No access rights requested: other devices are only identified, never opened for use.
            let Some(f) = Device::create(&path, 0, 0) else { continue };
            if let Some(id) = identity(&f).filter(&wanted) {
                found.push(Found { path, id, serial: serial(&f) });
            }
        }
        SetupDiDestroyDeviceInfoList(set);
    }
    found
}
