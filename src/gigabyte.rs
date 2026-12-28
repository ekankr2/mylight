// SPDX-License-Identifier: GPL-2.0-only
//! Gigabyte boards with the IT5711 lighting chip. Effects run on the chip, so nothing is sent while idle.
//! Packet formats are based on OpenRGB's GigabyteRGBFusion2USBController.

use crate::board::Board;
use crate::hid;
use crate::look::{Effect, Look, Rgb, ALL_ID};
use crate::models::BoardModel;
use crate::lang::{t, Msg};
use std::time::Duration;

pub type Packet = [u8; 64];
const REPORT_ID: u8 = 0xCC;

const STATIC: u8 = 1;
const PULSE: u8 = 2;
const CYCLE: u8 = 4;
const WAVE: u8 = 9;

fn command(a: u8, b: u8, c: u8) -> Packet {
    let mut p = [0; 64];
    p[..4].copy_from_slice(&[REPORT_ID, a, b, c]);
    p
}

/// `slot` None means every slot. `slow` is 0 (fastest) to 9 (slowest).
fn effect(slot: Option<u8>, kind: u8, c: Rgb, level: u8, slow: u16) -> Packet {
    let (header, mask) = match slot {
        None => (0x20, 0x07FF),
        Some(s) if s < 8 => (0x20 + s, 1u32 << s),
        Some(s) => (0x90 + s - 8, 1 << s),
    };
    let mut p = command(header, 0, 0);
    p[2..6].copy_from_slice(&mask.to_le_bytes());
    p[11] = kind;
    // The chip misbehaves above 100 when pulsing.
    p[12] = if kind == PULSE { (level as u32 * 100 / 255) as u8 } else { level };
    p[14..17].copy_from_slice(&[c.2, c.1, c.0]);
    let mut times = |v: &[u16]| {
        for (i, x) in v.iter().enumerate() {
            p[22 + i * 2..24 + i * 2].copy_from_slice(&x.to_le_bytes());
        }
    };
    match kind {
        PULSE => {
            let t = if slow <= 6 { 400 + slow * 100 } else { 1000 + (slow - 6) * 200 };
            times(&[t, t, 200]);
        }
        CYCLE => {
            let t = slow * 100 + 300 + if slow > 8 { 1300 } else { 0 };
            times(&[t, t - 200]);
            p[30] = 7;
        }
        WAVE => times(&[1200, 100, 360, 1200]),
        _ => {}
    }
    p
}

fn apply(slots: u32) -> Packet {
    let mut p = command(0x28, 0, 0);
    p[2..6].copy_from_slice(&slots.to_le_bytes());
    p
}

fn prepare(support_flags: u8, count_code: u8) -> Vec<Packet> {
    let mut v = Vec::new();
    if support_flags & 0x02 != 0 {
        v.push(command(0x48, 0, 0)); // Windows lamp array off
    }
    v.extend((0x20..=0x27).chain(0x90..=0x92).map(|r| command(r, 0, 0)));
    v.push(command(0x28, 0xFF, 0x07));
    v.push(command(0x31, 0, 0)); // audio beat off
    let both = count_code << 4 | count_code;
    v.push(command(0x34, both, both)); // LED count per header
    v.push(command(0x32, 0, 0)); // let the chip drive the ARGB headers
    v
}

fn wants_wave(model: &BoardModel, look: &Look) -> bool {
    look.linked && look.get(ALL_ID).effect == Effect::Rainbow && model.rainbow
}

fn plan(model: &BoardModel, look: &Look, wave_active: bool) -> Vec<Packet> {
    let mut v = Vec::new();
    if wants_wave(model, look) {
        v.push(effect(None, STATIC, Rgb::BLACK, 255, 0));
        v.push(apply(0x07FF));
        v.push(effect(Some(2), WAVE, Rgb::BLACK, look.level(), 0));
        v.push(apply(1 << 2));
        return v;
    }
    if wave_active {
        v.push(effect(Some(2), STATIC, Rgb::BLACK, 255, 0));
        v.push(apply(1 << 2));
    }
    let mut mask = 0;
    for zone in &model.zones {
        let z = look.effective(&zone.id);
        let kind = match z.effect {
            Effect::Breathe => PULSE,
            Effect::Cycle | Effect::Rainbow => CYCLE,
            Effect::Static | Effect::Off => STATIC,
        };
        let c = if z.effect == Effect::Off { Rgb::BLACK } else { z.color.from_screen().for_fans() };
        for &s in &zone.slots {
            v.push(effect(Some(s), kind, c, look.level(), look.slow()));
            mask |= 1 << s;
        }
    }
    v.push(apply(mask));
    v
}

pub struct Gigabyte {
    model: BoardModel,
    device: Option<hid::Device>,
    support_flags: u8,
    prepared: bool,
    wave_active: bool,
    chip: String,
    error: String,
}

impl Gigabyte {
    pub fn new(model: BoardModel) -> Gigabyte {
        Gigabyte { model, device: None, support_flags: 0, prepared: false, wave_active: false, chip: String::new(), error: String::new() }
    }

    fn send(&self, packets: &[Packet]) -> bool {
        self.device.as_ref().is_some_and(|d| packets.iter().all(|p| d.set_feature(p)))
    }

    fn query(d: &hid::Device, cmd: u8) -> Option<Packet> {
        if !d.set_feature(&command(cmd, 0, 0)) {
            return None;
        }
        let mut b = [0; 64];
        b[0] = REPORT_ID;
        d.get_feature(&mut b).then_some(b)
    }
}

impl Board for Gigabyte {
    fn open(&mut self) -> bool {
        if self.device.is_some() {
            return true;
        }
        self.reset();
        let found = hid::find_all(|i| (i.vid, i.pid, i.page, i.usage) == (0x048D, 0x5711, 0xFF89, 0xCC));
        self.error = if found.is_empty() {
            t(Msg::ChipMissing)
        } else {
            t(Msg::ChipSilent)
        }
        .into();
        for f in &found {
            let Some(d) = hid::Device::open(&f.path) else {
                self.error = format!("{} ({})", t(Msg::ChipLocked), crate::last_error());
                continue;
            };
            // Some boards carry a second chip (number 1) with a different layout. Only the first is known.
            let Some(info) = Gigabyte::query(&d, 0x60).filter(|i| i[2] == 0) else { continue };
            self.support_flags = info[11];
            self.chip = info[12..40].iter().take_while(|b| **b != 0).map(|b| *b as char).collect::<String>().trim().into();
            self.device = Some(d);
            self.error.clear();
            return true;
        }
        false
    }

    fn reset(&mut self) {
        self.prepared = false;
        self.wave_active = false;
    }

    fn chip(&self) -> &str {
        &self.chip
    }

    fn error(&self) -> &str {
        &self.error
    }

    fn apply(&mut self, look: &Look, count_code: u8) -> bool {
        if !self.open() {
            return false;
        }
        let mut ok = true;
        if !self.prepared {
            ok = self.send(&prepare(self.support_flags, count_code));
            std::thread::sleep(Duration::from_millis(50));
            self.prepared = ok;
        }
        ok = ok && self.send(&plan(&self.model, look, self.wave_active));
        self.wave_active = wants_wave(&self.model, look);
        if !ok {
            self.error = format!("{} ({})", t(Msg::CommandFailed), crate::last_error());
            self.device = None;
            self.reset();
        }
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::ZoneState;

    const C: Rgb = Rgb(0x11, 0x22, 0x33);

    fn bytes(p: Packet, head: &str) {
        let mut want = [0u8; 64];
        for (i, h) in head.split(' ').enumerate() {
            want[i] = u8::from_str_radix(h, 16).unwrap();
        }
        assert_eq!(p, want, "{head}");
    }

    // The same expected bytes as the C# version, which was confirmed on real hardware.
    #[test]
    fn packets() {
        bytes(effect(Some(5), STATIC, C, 255, 0), "CC 25 20 00 00 00 00 00 00 00 00 01 FF 00 33 22 11 00");
        bytes(effect(Some(7), PULSE, C, 255, 5), "CC 27 80 00 00 00 00 00 00 00 00 02 64 00 33 22 11 00 00 00 00 00 84 03 84 03 C8 00");
        bytes(effect(Some(6), CYCLE, Rgb::BLACK, 128, 5), "CC 26 40 00 00 00 00 00 00 00 00 04 80 00 00 00 00 00 00 00 00 00 20 03 58 02 00 00 00 00 07");
        bytes(effect(Some(2), WAVE, Rgb::BLACK, 255, 0), "CC 22 04 00 00 00 00 00 00 00 00 09 FF 00 00 00 00 00 00 00 00 00 B0 04 64 00 68 01 B0 04");
        bytes(effect(None, STATIC, Rgb::BLACK, 255, 0), "CC 20 FF 07 00 00 00 00 00 00 00 01 FF");
        bytes(effect(Some(9), STATIC, C, 255, 0), "CC 91 00 02 00 00 00 00 00 00 00 01 FF 00 33 22 11");
        bytes(apply(0xF4), "CC 28 F4");
        bytes(prepare(0, 1)[13], "CC 34 11 11");
    }

    #[test]
    fn sequences() {
        let m = BoardModel::find("B850M AORUS ELITE WIFI6E ICE").unwrap();
        let prep: Vec<u8> = prepare(3, 1).iter().map(|p| p[1]).collect();
        assert_eq!(prep, [0x48, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x90, 0x91, 0x92, 0x28, 0x31, 0x34, 0x32]);

        let mut l = Look::default();
        let p = plan(&m, &l, false);
        assert_eq!(p.iter().map(|p| p[1]).collect::<Vec<_>>(), [0x25, 0x26, 0x27, 0x22, 0x24, 0x28]);
        bytes(p[5], "CC 28 F4");

        l.set(ALL_ID, ZoneState { effect: Effect::Rainbow, color: C });
        assert_eq!(plan(&m, &l, false).iter().map(|p| p[1]).collect::<Vec<_>>(), [0x20, 0x28, 0x22, 0x28]);
        // Leaving the wave first clears the slot that drove it.
        l.set(ALL_ID, ZoneState { effect: Effect::Off, color: C });
        let p = plan(&m, &l, true);
        assert_eq!((p.len(), p[0][1], p[0][11]), (8, 0x22, STATIC));
        assert!(p[2][14..17].iter().all(|b| *b == 0));
    }
}
