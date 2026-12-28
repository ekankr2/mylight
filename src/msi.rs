// SPDX-License-Identifier: GPL-2.0-only
//! MSI boards with the Mystic Light chip that uses 185-byte settings.
//! Protocol and board list from OpenRGB's MSIMotherboard185Controller.
//!
//! Early OpenRGB versions could break these chips, so only boards on its tested list are used, the
//! settings are read first and written back with nothing but the lighting changed, and the save flag
//! is always 0.

use crate::board::{led_color, Board, BOARD_ID};
use crate::hid::{self, Device, Identity};
use crate::lang::{t, Msg};
use crate::look::{Effect, Look, Rgb};

const REPORT: u8 = 0x52;
const SIZE: usize = 185;
const SAVE_FLAG: usize = 184;

const FAN1: u8 = 1;
const FAN2: u8 = 2;
const FAN3: u8 = 4;
const RGB1: u8 = 8;
const RGB2: u8 = 16;
const PIPE1: u8 = 32;
const PIPE2: u8 = 64;
const ONBOARD: u8 = 128;
const TWO: u8 = FAN1 | FAN2;
const THREE: u8 = TWO | FAN3;

/// Headers and lights, number of extra onboard LEDs, USB product ids
const BOARDS: &[(u8, u8, &[u16])] = &[
    (TWO | RGB1 | PIPE1 | ONBOARD, 6, &[0x7B93, 0x7C36, 0x7C71, 0x7C73, 0x7C90, 0x7D30, 0x7D50, 0x7D52]),
    (TWO | RGB1 | PIPE1 | PIPE2, 0, &[0x7C34, 0x7D03]),
    (TWO | RGB1 | PIPE1, 0, &[0x7C35, 0x7C59, 0x7D70]),
    (TWO | RGB1 | RGB2 | ONBOARD, 6, &[0x7C37, 0x7C76, 0x7C79, 0x7C80, 0x7C02, 0x7C81, 0x7C84, 0x7C91, 0x7C95, 0x7D08, 0x7D15, 0x7D53, 0x7D54]),
    (TWO | RGB1, 0, &[0x7C60, 0x7C94, 0x7D09, 0x7D13, 0x7D17, 0x7D25, 0x7D27, 0x7D28, 0x7D37, 0x7D38, 0x7D42, 0x7D43, 0x7D46, 0x7D51, 0x7D59, 0x7D67, 0x7D90, 0x7D97, 0x7D98, 0x7D99, 0x7E01, 0x7E06]),
    (FAN1 | RGB1, 0, &[0x7C67, 0x7C82, 0x7C83, 0x7C86, 0x7C98, 0x7D14, 0x7D18, 0x7D19, 0x7D20, 0x7D33, 0x7D36, 0x7D40]),
    (TWO | RGB1 | ONBOARD, 6, &[0x7C75, 0x7D93]),
    (TWO, 0, &[0x7C77]),
    (TWO | RGB1 | RGB2, 0, &[0x7C87, 0x7D41, 0x7D75, 0x7D76, 0x7D77, 0x7D78, 0x7D96, 0x7E12, 0x7E16, 0x7E24, 0x7E26, 0x7E27, 0x7E30]),
    (FAN1, 0, &[0x7C92, 0x7D29, 0x7D73, 0x7E03]),
    (TWO | RGB1 | PIPE1 | ONBOARD, 4, &[0x7D06]),
    (TWO | RGB1 | RGB2 | PIPE1 | ONBOARD, 4, &[0x7D07]),
    (THREE | RGB1 | PIPE1 | ONBOARD, 4, &[0x7D31]),
    (THREE | RGB1, 0, &[0x7D32, 0x7D91, 0x7E07, 0x7E25]),
    (THREE | RGB1 | PIPE1 | PIPE2 | ONBOARD, 9, &[0x7D69]),
    (THREE | RGB1 | PIPE1, 0, &[0x7D74, 0x7D89]),
    (THREE | RGB1 | PIPE1 | PIPE2, 0, &[0x7D86]),
    (RGB1, 0, &[0x7D88]),
    (THREE, 0, &[0x7E09]),
    (TWO | RGB1 | RGB2 | PIPE1, 0, &[0x7E10]),
    (TWO | RGB1 | RGB2 | PIPE1 | PIPE2 | ONBOARD, 6, &[0x7E28]),
];

/// Many newer boards share this product id and put their own at the start of the serial number.
const COMMON: (u16, u16) = (0x0DB0, 0x0076);

fn is_chip(i: &Identity) -> bool {
    (i.page, i.usage) == (1, 0) && (i.vid == 0x1462 || (i.vid, i.pid) == COMMON)
}

fn board_id(f: &hid::Found) -> Option<u16> {
    if (f.id.vid, f.id.pid) == COMMON { u16::from_str_radix(f.serial.get(..4)?, 16).ok() } else { Some(f.id.pid) }
}

fn layout(pid: u16) -> Option<(u8, u8)> {
    BOARDS.iter().find(|b| b.2.contains(&pid)).map(|b| (b.0, b.1))
}

/// The first MSI chip that belongs to a tested board
pub fn detect() -> Option<u16> {
    hid::find_all(is_chip).iter().filter_map(board_id).find(|p| layout(*p).is_some())
}

/// Zones offered to the user
pub fn zone_ids(pid: u16) -> Vec<String> {
    let has = layout(pid).map_or(0, |l| l.0);
    let mut v: Vec<String> = [FAN1, FAN2, FAN3].iter().zip(1..).filter(|(f, _)| has & **f != 0).map(|(_, n)| format!("fan{n}")).collect();
    if has & !THREE != 0 {
        v.push(BOARD_ID.into());
    }
    v
}

/// Changes one 10-byte block: effect, colour, speed and brightness, second colour, flags.
fn write_block(d: &mut [u8], at: usize, mode: u8, speed_bright: u8, c: Rgb, colorful: bool) {
    let b = &mut d[at..at + 10];
    b[0] = mode;
    b[1..4].copy_from_slice(&[c.0, c.1, c.2]);
    b[4] = speed_bright;
    b[5..8].copy_from_slice(&[c.0, c.1, c.2]);
    b[8] = if colorful { b[8] & !0x80 } else { b[8] | 0x80 };
    b[9] = 0;
}

const ONBOARD_AT: usize = 74;

fn change(d: &mut [u8], pid: u16, look: &Look) {
    let Some((has, extra)) = layout(pid) else { return };
    let newer = pid >= 0x7D03;
    let block = |zone: &str| {
        let z = look.effective(zone);
        let (mode, animated) = match z.effect {
            Effect::Static | Effect::Off => (1, false),
            Effect::Breathe => (2, true),
            Effect::Cycle => (15, true),
            Effect::Rainbow => (26, true),
        };
        let speed = if animated { [2, 2, 2, 1, 1, 1, 1, 0, 0, 0][look.slow() as usize] } else { 0 };
        let bright = (look.brightness as u8).div_ceil(10);
        (mode, bright << 2 | speed, led_color(z), mode > 5)
    };
    for (flag, at, id) in [(FAN1, 31, "fan1"), (FAN2, 42, "fan2"), (FAN3, 53, "fan3")] {
        if has & flag != 0 {
            let (mode, sb, c, colorful) = block(id);
            write_block(d, at, mode, sb, c, colorful);
            if flag == FAN3 {
                d[at + 9] = 4;
            }
        }
    }
    let (mode, sb, c, colorful) = block(BOARD_ID);
    for (flag, at) in [(RGB1, 1), (RGB2, if newer { 134 } else { 174 }), (PIPE1, 11), (PIPE2, 21), (ONBOARD, ONBOARD_AT)] {
        if has & flag != 0 {
            write_block(d, at, mode, sb, c, colorful);
        }
    }
    if has & ONBOARD != 0 {
        for n in 1..=(extra as usize).min(9) {
            let at = if n == 6 && newer { 64 } else { ONBOARD_AT + n * 10 };
            // The lights only need their own effect when they do not follow the first one.
            let old = d[at..at + 10].to_vec();
            write_block(d, at, mode, sb, c, colorful);
            if mode > 5 {
                for i in [0, 4, 8, 9] {
                    d[at + i] = old[i];
                }
            }
        }
    } else if has & (RGB1 | RGB2 | PIPE1 | PIPE2) != 0 {
        // Without onboard lights, their block still has to agree with the headers.
        d[ONBOARD_AT] = mode;
        d[ONBOARD_AT + 1..ONBOARD_AT + 4].copy_from_slice(&[c.0, c.1, c.2]);
        d[ONBOARD_AT + 5..ONBOARD_AT + 8].copy_from_slice(&[c.0, c.1, c.2]);
        d[ONBOARD_AT + 8] |= 1;
        d[ONBOARD_AT + 9] = 0;
    }
    // Moving effects run in step across the headers.
    if mode > 5 {
        d[ONBOARD_AT + 4] |= 0x80;
        d[ONBOARD_AT + 8] |= 0x30;
    } else {
        d[ONBOARD_AT + 4] &= !0x80;
        d[ONBOARD_AT + 8] &= !0x30;
    }
}

pub struct Msi {
    pid: u16,
    device: Option<Device>,
    chip: String,
    error: String,
}

/// The current settings, only if they look exactly as expected
fn settings(d: &Device) -> Result<Vec<u8>, usize> {
    let mut b = d.read_feature(REPORT, 200).ok_or(0usize)?;
    // Windows may count one byte more.
    if !(SIZE..=SIZE + 1).contains(&b.len()) || b[0] != REPORT {
        return Err(b.len());
    }
    b.truncate(SIZE);
    b[SAVE_FLAG] = 0;
    Ok(b)
}

impl Msi {
    pub fn new(pid: u16) -> Msi {
        Msi { pid, device: None, chip: String::new(), error: String::new() }
    }
}

impl Board for Msi {
    fn open(&mut self) -> bool {
        if self.device.is_some() {
            return true;
        }
        let found: Vec<_> = hid::find_all(is_chip).into_iter().filter(|f| board_id(f) == Some(self.pid)).collect();
        self.error = t(if found.is_empty() { Msg::ChipMissing } else { Msg::ChipSilent }).into();
        for f in &found {
            let Some(d) = Device::open(&f.path) else {
                self.error = format!("{} ({})", t(Msg::ChipLocked), crate::last_error());
                continue;
            };
            match settings(&d) {
                Ok(_) => {
                    self.chip = format!("Mystic Light {:04X}", self.pid);
                    self.device = Some(d);
                    self.error.clear();
                    return true;
                }
                Err(0) => {}
                Err(n) => self.error = format!("{}: {:04X}, {n}", t(Msg::ChipUnknown), self.pid),
            }
        }
        false
    }

    fn apply(&mut self, look: &Look, _: u8) -> bool {
        if !self.open() {
            return false;
        }
        let Some(d) = &self.device else { return false };
        // MSI's own software also sends two reports: the settings as they were, then the new ones.
        let ok = settings(d).is_ok_and(|old| {
            let mut new = old.clone();
            change(&mut new, self.pid, look);
            d.set_feature(&old) && d.set_feature(&new)
        });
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
    use crate::look::{ZoneState, ALL_ID};
    use std::collections::HashSet;

    fn changed(pid: u16, e: Effect) -> (Vec<u8>, HashSet<usize>) {
        let mut l = Look::default();
        l.set(ALL_ID, ZoneState { effect: e, color: Rgb(255, 0, 0) });
        // A filler that no written value can match by accident
        let old = vec![0x5A; SIZE];
        let mut new = old.clone();
        change(&mut new, pid, &l);
        let at = (0..SIZE).filter(|i| new[*i] != old[*i]).collect();
        (new, at)
    }

    #[test]
    fn table_is_sane() {
        let ids: Vec<u16> = BOARDS.iter().flat_map(|b| b.2).copied().collect();
        assert_eq!((ids.len(), ids.iter().collect::<HashSet<_>>().len()), (95, 95));
        assert!(ids.iter().all(|p| !zone_ids(*p).is_empty()));
        assert_eq!(zone_ids(0x7D75), ["fan1", "fan2", "board"]);
        assert_eq!(zone_ids(0x7E09), ["fan1", "fan2", "fan3"]);
        assert!(layout(0x7C56).is_none() && layout(0x0076).is_none());
    }

    #[test]
    fn only_the_boards_own_blocks_change() {
        // MAG B650 TOMAHAWK WIFI: two fan headers and two RGB headers, no onboard lights
        let (d, at) = changed(0x7D75, Effect::Static);
        assert_eq!(d[31..41], [1, 255, 0, 0, 40, 255, 0, 0, 0xDA, 0]);
        assert_eq!(d[134], 1);
        for i in at {
            assert!([1..11, 31..41, 42..52, 74..84, 134..144].iter().any(|r| r.contains(&i)), "{i}");
        }
        // MAG B550 TOMAHAWK: older layout, so the second RGB header is elsewhere
        let (d, _) = changed(0x7C91, Effect::Static);
        assert_eq!((d[174], d[134]), (1, 1));
        // The report number, LED counts and save flag are never touched.
        for b in BOARDS {
            for e in Effect::ALL {
                let (_, at) = changed(b.2[0], e);
                assert!([0, 41, 52, 63, SAVE_FLAG].iter().all(|i| !at.contains(i)));
            }
        }
    }

    #[test]
    fn moving_effects_run_in_step() {
        let (d, _) = changed(0x7C91, Effect::Rainbow);
        assert_eq!((d[31], d[31 + 8] & 0x80), (26, 0));
        assert_eq!((d[ONBOARD_AT + 4] & 0x80, d[ONBOARD_AT + 8] & 0x30), (0x80, 0x30));
        let (d, _) = changed(0x7C91, Effect::Static);
        assert_eq!((d[ONBOARD_AT + 4] & 0x80, d[ONBOARD_AT + 8] & 0x30), (0, 0));
    }
}
