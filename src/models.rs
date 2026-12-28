// SPDX-License-Identifier: GPL-2.0-only
//! Works out which supported parts are in this PC. Nothing here talks to lighting hardware.

use crate::board_table::GROUPS;
use crate::lang::{t, tf, Msg};
use crate::registry;
use std::mem::{size_of, zeroed};
use std::ptr::null;
use windows_sys::Win32::Graphics::Gdi::{EnumDisplayDevicesW, DISPLAY_DEVICEW};
use windows_sys::Win32::System::Registry::HKEY_LOCAL_MACHINE;

#[derive(Clone)]
pub struct Zone {
    pub id: String,
    pub slots: Vec<u8>,
}

impl Zone {
    pub fn name(&self) -> String {
        match self.id.as_str() {
            "board" => t(Msg::Motherboard).into(),
            "gpu" => t(Msg::GraphicsCard).into(),
            fan => tf(Msg::FanHeader, fan.trim_start_matches("fan")),
        }
    }
}

#[derive(Clone)]
pub struct BoardModel {
    pub name: String,
    pub rainbow: bool,
    pub verified: bool,
    pub zones: Vec<Zone>,
}

const VERIFIED_BOARDS: &[&str] = &["B850M AORUS ELITE WIFI6E ICE"];

impl BoardModel {
    pub fn find(product: &str) -> Option<BoardModel> {
        let name = product.trim();
        let g = GROUPS.iter().find(|g| g.boards.contains(&name))?;
        let mut zones: Vec<Zone> = g
            .headers
            .iter()
            .map(|n| Zone { id: format!("fan{n}"), slots: vec![4 + n] })
            .collect();
        if !g.lights.is_empty() {
            zones.push(Zone { id: "board".into(), slots: g.lights.to_vec() });
        }
        Some(BoardModel { name: name.into(), rainbow: g.rainbow, verified: VERIFIED_BOARDS.contains(&name), zones })
    }
}

#[derive(Clone)]
pub struct GpuModel {
    pub name: &'static str,
    /// As NVAPI reports them: id << 16 | vendor
    pub device: u32,
    pub subsystem: u32,
    pub verified: bool,
}

const fn zotac(name: &'static str, dev: u32, sub: u32, verified: bool) -> GpuModel {
    GpuModel { name, device: dev << 16 | 0x10DE, subsystem: sub << 16 | 0x19DA, verified }
}

// From OpenRGB merge request 2625
pub const GPUS: &[GpuModel] = &[
    zotac("ZOTAC RTX 4060 Ti Twin Edge 8G", 0x2803, 0x2717, false),
    zotac("ZOTAC RTX 4070 Twin Edge", 0x2786, 0x2714, false),
    zotac("ZOTAC RTX 4070 Super Trinity / Twin Edge", 0x2783, 0x5710, false),
    zotac("ZOTAC RTX 4070 Ti Super Trinity", 0x2705, 0x4710, false),
    zotac("ZOTAC RTX 4080 Super Trinity", 0x2702, 0x4702, false),
    zotac("ZOTAC RTX 5070 SOLID", 0x2F04, 0x1764, true),
];

impl GpuModel {
    /// `id` looks like PCI\VEN_10DE&DEV_2F04&SUBSYS_176419DA&REV_A1
    pub fn find(id: &str) -> Option<GpuModel> {
        let id = id.to_ascii_uppercase();
        GPUS.iter()
            .find(|g| id.contains(&format!("VEN_10DE&DEV_{:04X}&SUBSYS_{:08X}", g.device >> 16, g.subsystem)))
            .cloned()
    }
}

#[derive(Default)]
pub struct Hardware {
    pub board_name: String,
    pub gpu_ids: Vec<String>,
    pub board: Option<BoardModel>,
    pub gpu: Option<GpuModel>,
}

impl Hardware {
    pub fn zones(&self) -> Vec<Zone> {
        let mut z = self.board.as_ref().map(|b| b.zones.clone()).unwrap_or_default();
        if self.gpu.is_some() {
            z.push(Zone { id: "gpu".into(), slots: Vec::new() });
        }
        z
    }

    pub fn detect() -> Hardware {
        let bios = |v| registry::get_string(HKEY_LOCAL_MACHINE, r"HARDWARE\DESCRIPTION\System\BIOS", v).unwrap_or_default();
        let (maker, product) = (bios("BaseBoardManufacturer"), bios("BaseBoardProduct"));
        let mut h = Hardware { board_name: format!("{maker} {product}").trim().into(), ..Hardware::default() };
        if maker.to_ascii_lowercase().starts_with("gigabyte") {
            h.board = BoardModel::find(&product);
        }
        for i in 0.. {
            let mut d: DISPLAY_DEVICEW = unsafe { zeroed() };
            d.cb = size_of::<DISPLAY_DEVICEW>() as u32;
            if unsafe { EnumDisplayDevicesW(null(), i, &mut d, 0) } == 0 {
                break;
            }
            let id = crate::narrow(&d.DeviceID);
            let line = format!("{} {id}", crate::narrow(&d.DeviceString));
            if id.starts_with("PCI") && !h.gpu_ids.contains(&line) {
                h.gpu = h.gpu.or_else(|| GpuModel::find(&id));
                h.gpu_ids.push(line);
            }
        }
        h
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn boards() {
        let m = BoardModel::find("B850M AORUS ELITE WIFI6E ICE").unwrap();
        assert!(m.verified && m.rainbow);
        let z: Vec<(&str, &[u8])> = m.zones.iter().map(|z| (z.id.as_str(), &z.slots[..])).collect();
        assert_eq!(z, [("fan1", &[5u8][..]), ("fan2", &[6]), ("fan3", &[7]), ("board", &[2, 4])]);
        for n in ["B850M AORUS", "", "ROG STRIX B850-F"] {
            assert!(BoardModel::find(n).is_none());
        }
    }

    #[test]
    fn table_is_sane() {
        let mut names = HashSet::new();
        for b in GROUPS.iter().flat_map(|g| g.boards) {
            assert!(names.insert(*b), "{b} is listed twice");
            let m = BoardModel::find(b).unwrap();
            let slots: Vec<u8> = m.zones.iter().flat_map(|z| z.slots.clone()).collect();
            assert!(!slots.is_empty() && slots.iter().all(|s| *s <= 10));
            assert_eq!(slots.iter().collect::<HashSet<_>>().len(), slots.len(), "{b} uses a slot twice");
        }
        assert_eq!(names.len(), 157);
    }

    #[test]
    fn cards() {
        let g = GpuModel::find(r"PCI\VEN_10DE&DEV_2F04&SUBSYS_176419DA&REV_A1").unwrap();
        assert!(g.verified && g.device == 0x2F0410DE && g.subsystem == 0x176419DA);
        assert!(GpuModel::find(r"PCI\VEN_10DE&DEV_2F04&SUBSYS_176519DA&REV_A1").is_none());
        assert!(GpuModel::find(r"PCI\VEN_1002&DEV_13C0&SUBSYS_D0001458&REV_CB").is_none());
    }
}
