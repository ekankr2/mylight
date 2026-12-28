// SPDX-License-Identifier: GPL-2.0-only
//! The few HID calls needed to reach the board's lighting chip.

use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use windows_sys::core::GUID;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;
use windows_sys::Win32::Devices::HumanInterfaceDevice::*;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;

pub struct Device(HANDLE);

// A file handle may be used from any thread.
unsafe impl Send for Device {}

impl Drop for Device {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

impl Device {
    fn create(path: &[u16], access: u32) -> Option<Device> {
        let h = unsafe {
            CreateFileW(path.as_ptr(), access, FILE_SHARE_READ | FILE_SHARE_WRITE, null(), OPEN_EXISTING, 0, null_mut())
        };
        (h != INVALID_HANDLE_VALUE).then_some(Device(h))
    }

    pub fn open(path: &[u16]) -> Option<Device> {
        Device::create(path, GENERIC_READ | GENERIC_WRITE)
    }

    pub fn set_feature(&self, b: &[u8; 64]) -> bool {
        unsafe { HidD_SetFeature(self.0, b.as_ptr() as _, 64) != 0 }
    }

    pub fn get_feature(&self, b: &mut [u8; 64]) -> bool {
        unsafe { HidD_GetFeature(self.0, b.as_mut_ptr() as _, 64) != 0 }
    }

    fn matches(&self, vid: u16, pid: u16, page: u16, usage: u16) -> bool {
        unsafe {
            let mut a: HIDD_ATTRIBUTES = zeroed();
            a.Size = size_of::<HIDD_ATTRIBUTES>() as u32;
            if HidD_GetAttributes(self.0, &mut a) == 0 || a.VendorID != vid || a.ProductID != pid {
                return false;
            }
            let mut data = zeroed();
            if HidD_GetPreparsedData(self.0, &mut data) == 0 {
                return false;
            }
            let mut caps: HIDP_CAPS = zeroed();
            let r = HidP_GetCaps(data, &mut caps);
            HidD_FreePreparsedData(data);
            r == HIDP_STATUS_SUCCESS && caps.UsagePage == page && caps.Usage == usage
        }
    }
}

/// Paths (null-terminated) of every present device with this identity.
pub fn find_all(vid: u16, pid: u16, page: u16, usage: u16) -> Vec<Vec<u16>> {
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
            if Device::create(&path, 0).is_some_and(|dev| dev.matches(vid, pid, page, usage)) {
                found.push(path);
            }
        }
        SetupDiDestroyDeviceInfoList(set);
    }
    found
}
