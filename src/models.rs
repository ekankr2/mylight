// SPDX-License-Identifier: GPL-2.0-only
//! Works out which supported parts are in this PC. Nothing here sends anything to lighting hardware.

use crate::board::{BOARD_ID, FANS_ID};
use crate::board_table::GROUPS;
use crate::cards::Chip;
use crate::gpu_table::CARDS;
use crate::lang::{t, tf, Msg};
use crate::{asrock, asus, hid, msi, registry};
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
            BOARD_ID => t(Msg::Motherboard).into(),
            FANS_ID => t(Msg::FanHeaders).into(),
            "gpu" => t(Msg::GraphicsCard).into(),
            fan => tf(Msg::FanHeader, fan.trim_start_matches("fan")),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Maker {
    Gigabyte,
    Asus,
    Asrock,
    /// With the board's own product id
    Msi(u16),
}

#[derive(Clone)]
pub struct BoardModel {
    pub name: String,
    pub maker: Maker,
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
        Some(BoardModel { name: name.into(), maker: Maker::Gigabyte, rainbow: g.rainbow, verified: VERIFIED_BOARDS.contains(&name), zones })
    }

    /// Other makers' chips describe themselves or are listed by USB id, so the board's name is not needed.
    fn detect(maker: &str, product: &str) -> Option<BoardModel> {
        let maker = maker.to_ascii_lowercase();
        let has = |f: fn(&hid::Identity) -> bool| !hid::find_all(f).is_empty();
        let shared = || vec![FANS_ID.to_string(), BOARD_ID.to_string()];
        let (maker, ids) = if maker.starts_with("gigabyte") {
            return BoardModel::find(product);
        } else if maker.starts_with("asustek") && has(asus::is_chip) {
            (Maker::Asus, shared())
        } else if maker.starts_with("asrock") && has(asrock::is_chip) {
            (Maker::Asrock, shared())
        } else if maker.starts_with("micro-star") {
            let pid = msi::detect()?;
            (Maker::Msi(pid), msi::zone_ids(pid))
        } else {
            return None;
        };
        let zones = ids.into_iter().map(|id| Zone { id, slots: Vec::new() }).collect();
        Some(BoardModel { name: product.trim().into(), maker, rainbow: true, verified: false, zones })
    }
}

#[derive(Clone)]
pub struct GpuModel {
    pub name: &'static str,
    /// As NVAPI reports them: id << 16 | vendor
    pub device: u32,
    pub subsystem: u32,
    pub verified: bool,
    /// Possible lighting chips and their addresses, best guess first
    pub chips: Vec<(Chip, u8)>,
}

const VERIFIED_CARDS: &[(u16, u16, u16)] = &[(0x2F04, 0x19DA, 0x1764)];

impl GpuModel {
    /// `id` looks like PCI\VEN_10DE&DEV_2F04&SUBSYS_176419DA&REV_A1
    pub fn find(id: &str) -> Option<GpuModel> {
        let id = id.to_ascii_uppercase();
        let hits: Vec<_> = CARDS
            .iter()
            .flat_map(|(chip, cards)| cards.iter().map(move |c| (*chip, c)))
            .filter(|(_, c)| id.contains(&format!("VEN_10DE&DEV_{:04X}&SUBSYS_{:04X}{:04X}", c.0, c.2, c.1)))
            .collect();
        let &(dev, vendor, sub, _, name) = hits.first()?.1;
        Some(GpuModel {
            name,
            device: (dev as u32) << 16 | 0x10DE,
            subsystem: (sub as u32) << 16 | vendor as u32,
            verified: VERIFIED_CARDS.contains(&(dev, vendor, sub)),
            chips: hits.iter().map(|(chip, c)| (*chip, c.3)).collect(),
        })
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
        if cfg!(feature = "demo") {
            let mut h = Hardware { board_name: "Demo".into(), ..Hardware::default() };
            if std::env::var_os("MYLIGHT_EMPTY").is_none() {
                h.board = BoardModel::find(VERIFIED_BOARDS[0]);
                h.gpu = GpuModel::find(r"PCI\VEN_10DE&DEV_2F04&SUBSYS_176419DA");
            }
            return h;
        }
        let bios = |v| registry::get_string(HKEY_LOCAL_MACHINE, r"HARDWARE\DESCRIPTION\System\BIOS", v).unwrap_or_default();
        let (maker, product) = (bios("BaseBoardManufacturer"), bios("BaseBoardProduct"));
        let mut h = Hardware { board_name: format!("{maker} {product}").trim().into(), ..Hardware::default() };
        h.board = BoardModel::detect(&maker, &product);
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
        assert_eq!(g.chips, [(Chip::Zotac, 0x4A)]);
    }

    #[test]
    fn card_table_is_sane() {
        let mut seen = HashSet::new();
        let mut verified = 0;
        for (chip, cards) in CARDS {
            for (dev, vendor, sub, address, name) in *cards {
                assert!((0x08..0x78).contains(address) && *sub != 0 && *vendor != 0x10DE, "{name}");
                assert!(seen.insert((*dev, *vendor, *sub, *address, format!("{chip:?}"))), "{name} is listed twice");
                let g = GpuModel::find(&format!(r"PCI\VEN_10DE&DEV_{dev:04X}&SUBSYS_{sub:04X}{vendor:04X}&REV_A1")).unwrap();
                assert!(g.chips.contains(&(*chip, *address)));
                verified += g.verified as u32;
            }
        }
        assert_eq!((seen.len(), verified), (508, 1));
    }
}
