// SPDX-License-Identifier: GPL-2.0-only
//! ASRock boards with the Polychrome USB chip. The chip lists its own headers.
//! Protocol based on OpenRGB's ASRockPolychromeUSBController. The board's configuration is only read.

use crate::board::{led_color, Board, BOARD_ID, FANS_ID};
use crate::hid::{self, Device, Identity};
use crate::lang::{t, Msg};
use crate::look::{Effect, Look};

const TIMEOUT: u32 = 500;
const NOT_PRESENT: u8 = 0x1E;

pub fn is_chip(i: &Identity) -> bool {
    (i.vid, i.pid) == (0x26CE, 0x01A2)
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Zone {
    number: u8,
    /// Red comes before green
    red_first: bool,
}

impl Zone {
    /// Zones 2 and 3 are fan headers. 7 is a third one, or the audio lights on older boards.
    fn is_fans(self) -> bool {
        matches!(self.number, 2 | 3 | 7)
    }
}

fn zones(counts: &[u8], swapped: u8, present: u8) -> Vec<Zone> {
    (0..8)
        .filter(|n| counts[*n as usize] != NOT_PRESENT && present >> n & 1 != 0)
        .map(|number| Zone { number, red_first: swapped >> number & 1 != 0 })
        .collect()
}

fn packet(head: &[u8]) -> [u8; 65] {
    let mut p = [0; 65];
    p[1..=head.len()].copy_from_slice(head);
    p
}

fn plan(zones: &[Zone], look: &Look) -> Vec<[u8; 65]> {
    let slow = 75 + look.slow() as u8 * 20;
    zones
        .iter()
        .map(|zone| {
            let z = look.effective(if zone.is_fans() { FANS_ID } else { BOARD_ID });
            let mode = match z.effect {
                Effect::Off => 0,
                Effect::Static => 1,
                Effect::Breathe => 2,
                Effect::Cycle => 4,
                Effect::Rainbow => 0x0E,
            };
            let c = led_color(z).dimmed(look.level());
            let (a, b) = if zone.red_first { (c.0, c.1) } else { (c.1, c.0) };
            packet(&[0x10, 0, zone.number, mode, a, b, c.2, slow, 0xFF])
        })
        .collect()
}

#[derive(Default)]
pub struct Asrock {
    device: Option<Device>,
    zones: Vec<Zone>,
    chip: String,
    error: String,
}

fn ask(d: &Device, table: u8) -> Option<Vec<u8>> {
    d.drain();
    if !d.write(&packet(&[0x14, 0, table])) {
        return None;
    }
    d.read(TIMEOUT).filter(|r| r.len() >= 12).map(|r| r[4..12].to_vec())
}

impl Board for Asrock {
    fn open(&mut self) -> bool {
        if self.device.is_some() {
            return true;
        }
        let found = hid::find_all(is_chip);
        self.error = t(if found.is_empty() { Msg::ChipMissing } else { Msg::ChipSilent }).into();
        for f in &found {
            let Some(d) = Device::open(&f.path) else {
                self.error = format!("{} ({})", t(Msg::ChipLocked), crate::last_error());
                continue;
            };
            let (Some(counts), Some(swapped), Some(present)) = (ask(&d, 2), ask(&d, 3), ask(&d, 1)) else { continue };
            self.zones = zones(&counts, swapped[0], present[0]);
            self.chip = format!("Polychrome {counts:02X?} {:02X} {:02X}", swapped[0], present[0]);
            if self.zones.is_empty() {
                self.error = t(Msg::ChipUnknown).into();
                continue;
            }
            self.device = Some(d);
            self.error.clear();
            return true;
        }
        false
    }

    fn apply(&mut self, look: &Look, _: u8) -> bool {
        if !self.open() {
            return false;
        }
        let Some(d) = &self.device else { return false };
        // Every command is answered, and the chip expects the answer to be collected.
        let ok = plan(&self.zones, look).iter().all(|p| d.write(p) && d.read(TIMEOUT).is_some());
        if !ok {
            self.error = format!("{} ({})", t(Msg::CommandFailed), crate::last_error());
            self.device = None;
        }
        ok
    }

    fn reset(&mut self) {}

    fn chip(&self) -> &str {
        &self.chip
    }

    fn error(&self) -> &str {
        &self.error
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::{Rgb, ZoneState, ALL_ID};

    #[test]
    fn packets() {
        // RGB header 1, ARGB 1 and 2; zone 4 is listed as present but has no LEDs.
        let z = zones(&[1, NOT_PRESENT, 80, 80, NOT_PRESENT, 1, 1, 1], 0b100, 0b0001_1101);
        assert_eq!(z.iter().map(|z| (z.number, z.red_first, z.is_fans())).collect::<Vec<_>>(), [(0, false, false), (2, true, true), (3, false, true)]);
        let mut l = Look::default();
        l.set(ALL_ID, ZoneState { effect: Effect::Static, color: Rgb(255, 0, 0) });
        let p = plan(&z, &l);
        assert_eq!(p[0][..10], [0, 0x10, 0, 0, 1, 0, 255, 0, 175, 255]);
        assert_eq!(p[1][..10], [0, 0x10, 0, 2, 1, 255, 0, 0, 175, 255]);
        assert!(p.iter().all(|p| p[10..].iter().all(|b| *b == 0)));
    }
}
