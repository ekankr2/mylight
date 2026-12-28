// SPDX-License-Identifier: GPL-2.0-only
//! ASUS boards with the Aura USB chip. The chip lists its own headers.
//! Protocol based on OpenRGB's AsusAuraMainboardController. Nothing is stored permanently.

use crate::board::{led_color, Board, BOARD_ID, FANS_ID};
use crate::hid::{self, Device, Identity};
use crate::lang::{t, Msg};
use crate::look::{Effect, Look};
use std::time::Duration;

const TIMEOUT: u32 = 500;
/// Colours are addressed by a 16-bit mask.
const MAX_LEDS: usize = 16;

pub fn is_chip(i: &Identity) -> bool {
    i.vid == 0x0B05
        && match i.pid {
            0x18F3 | 0x1939 | 0x1AA6 | 0x1BED => true,
            0x19AF => (i.page, i.usage) == (0xFF72, 0xA1),
            _ => false,
        }
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Channel {
    number: u8,
    /// Position and amount of its colours in the shared list
    start: usize,
    leds: usize,
    fans: bool,
}

/// `reported` holds channel numbers and types, on chips new enough to describe them.
fn channels(version: &str, config: &[u8], reported: &[(u8, u8)]) -> Vec<Channel> {
    let headers = config[0x02] as usize;
    let onboard = config[0x1B] as usize;
    let fixed = reported.iter().find(|c| c.1 & 0xF0 == 0x10).map(|c| c.0);
    let argb: Vec<u8> = (0..headers)
        .filter_map(|h| reported.iter().rev().find(|c| c.1 & 0xF0 == 0x20 && (c.1 & 0x0F) as usize == h).map(|c| c.0))
        .collect();
    let trusted = !reported.is_empty() && (onboard == 0 || fixed.is_some()) && argb.len() == headers;
    let from_zero = version.starts_with("AULA3-AR32");

    let mut v = Vec::new();
    if onboard > 0 {
        let number = match fixed {
            Some(n) if trusted => n,
            _ if from_zero => headers as u8,
            _ => 0,
        };
        v.push(Channel { number, start: 0, leds: onboard, fans: false });
    }
    let first = if onboard > 0 && !from_zero { 1 } else { 0 };
    for h in 0..headers {
        let number = if trusted { argb[h] } else { (first + h) as u8 };
        v.push(Channel { number, start: onboard + h, leds: 1, fans: true });
    }
    v
}

fn packet(head: &[u8]) -> [u8; 65] {
    let mut p = [0; 65];
    p[0] = 0xEC;
    p[1..=head.len()].copy_from_slice(head);
    p
}

fn plan(channels: &[Channel], look: &Look) -> Vec<[u8; 65]> {
    let mut v = Vec::new();
    for c in channels {
        let z = look.effective(if c.fans { FANS_ID } else { BOARD_ID });
        let mode = match z.effect {
            Effect::Off => 0,
            Effect::Static => 1,
            Effect::Breathe => 2,
            Effect::Cycle => 4,
            Effect::Rainbow => 5,
        };
        v.push(packet(&[0x35, c.number, 0, 0, mode]));
        let color = led_color(z).dimmed(look.level());
        let mut p = packet(&[0x36]);
        let mut mask = 0u16;
        for led in c.start..(c.start + c.leds).min(MAX_LEDS) {
            mask |= 1 << led;
            p[5 + led * 3..8 + led * 3].copy_from_slice(&[color.0, color.1, color.2]);
        }
        p[2..4].copy_from_slice(&mask.to_be_bytes());
        if mask != 0 {
            v.push(p);
        }
    }
    v
}

#[derive(Default)]
pub struct Asus {
    device: Option<Device>,
    channels: Vec<Channel>,
    prepared: bool,
    chip: String,
    error: String,
}

fn ask(d: &Device, question: u8, answer: u8) -> Option<Vec<u8>> {
    d.drain();
    if !d.write(&packet(&[question])) {
        return None;
    }
    d.read(TIMEOUT).filter(|r| r.len() >= 64 && r[0] == 0xEC && r[1] == answer)
}

fn describe(d: &Device) -> Vec<(u8, u8)> {
    let mut v = Vec::new();
    for n in 0..16 {
        d.drain();
        if !d.write(&packet(&[0x31, n])) || !d.write(&packet(&[0xB1])) {
            break;
        }
        match d.read(TIMEOUT) {
            Some(r) if r.len() > 3 && r[1] == 0x31 && r[2] == n && r[3] != 0 => v.push((n, r[3])),
            _ => break,
        }
    }
    v
}

impl Board for Asus {
    fn open(&mut self) -> bool {
        if self.device.is_some() {
            return true;
        }
        self.reset();
        let found = hid::find_all(is_chip);
        self.error = t(if found.is_empty() { Msg::ChipMissing } else { Msg::ChipSilent }).into();
        for f in &found {
            let Some(d) = Device::open(&f.path) else {
                self.error = format!("{} ({})", t(Msg::ChipLocked), crate::last_error());
                continue;
            };
            let Some(v) = ask(&d, 0x82, 0x02) else { continue };
            let version: String = v[2..18].iter().take_while(|b| b.is_ascii_graphic()).map(|b| *b as char).collect();
            let Some(config) = ask(&d, 0xB0, 0x30) else { continue };
            self.channels = channels(&version, &config[4..], &describe(&d));
            self.chip = format!("{version} {:04X} {:?}", f.id.pid, self.channels.iter().map(|c| (c.number, c.leds)).collect::<Vec<_>>());
            if self.channels.is_empty() {
                self.error = format!("{}: {version}", t(Msg::ChipUnknown));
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
        let mut ok = true;
        if !self.prepared {
            ok = d.write(&packet(&[0x52, 0x53, 0, 1])); // first-generation protocol
            d.read(100);
            std::thread::sleep(Duration::from_millis(50));
        }
        ok = ok && plan(&self.channels, look).iter().all(|p| d.write(p));
        self.prepared = ok;
        if !ok {
            self.error = format!("{} ({})", t(Msg::CommandFailed), crate::last_error());
            self.device = None;
        }
        ok
    }

    fn reset(&mut self) {
        self.prepared = false;
    }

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

    fn config(headers: u8, onboard: u8) -> [u8; 60] {
        let mut c = [0; 60];
        (c[0x02], c[0x1B]) = (headers, onboard);
        c
    }

    fn numbers(v: &[Channel]) -> Vec<(u8, bool)> {
        v.iter().map(|c| (c.number, c.fans)).collect()
    }

    #[test]
    fn channel_numbers() {
        assert_eq!(numbers(&channels("AULA3-AR42-0207", &config(2, 4), &[])), [(0, false), (1, true), (2, true)]);
        assert_eq!(numbers(&channels("AULA3-AR42-0207", &config(2, 0), &[])), [(0, true), (1, true)]);
        assert_eq!(numbers(&channels("AULA3-AR32-0207", &config(3, 4), &[])), [(3, false), (0, true), (1, true), (2, true)]);
        // The example from OpenRGB: channels 0-2 are fixed, 3-5 are the fan headers.
        let r = [(0, 0x10), (1, 0x11), (2, 0x12), (3, 0x20), (4, 0x21), (5, 0x22)];
        assert_eq!(numbers(&channels("AULA3-AR32-0304", &config(3, 4), &r)), [(0, false), (3, true), (4, true), (5, true)]);
        // An incomplete description is not used.
        assert_eq!(numbers(&channels("AULA3-AR42-0207", &config(2, 4), &r[..4])), [(0, false), (1, true), (2, true)]);
    }

    #[test]
    fn packets() {
        let c = channels("AULA3-AR42-0207", &config(2, 3), &[]);
        let mut l = Look::default();
        l.set(ALL_ID, ZoneState { effect: Effect::Static, color: Rgb(255, 0, 0) });
        let p = plan(&c, &l);
        assert_eq!(p.len(), 6);
        assert_eq!(p[0][..6], [0xEC, 0x35, 0, 0, 0, 1]);
        assert_eq!(p[1][..15], [0xEC, 0x36, 0, 0b111, 0, 255, 0, 0, 255, 0, 0, 255, 0, 0, 0]);
        assert_eq!((p[3][3], p[3][14], p[5][3], p[5][17]), (0b1000, 255, 0b10000, 255));
        // Boards with more LEDs than the mask can address must not overflow the packet.
        assert_eq!(plan(&channels("X", &config(1, 40), &[]), &l).len(), 3);
    }
}
