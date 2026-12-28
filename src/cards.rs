// SPDX-License-Identifier: GPL-2.0-only
//! What each kind of graphics card lighting chip expects. Protocols from OpenRGB; "Zotac" from its
//! merge request 2625 (Zotac4AGPUController) by Peter Berendi.
//!
//! Animations always use the card's built-in effects. Commands that store settings permanently are
//! never sent, but ZOTAC cards store every write by themselves.

use crate::lang::{t, Msg};
use crate::look::{Effect, Rgb, ZoneState};
use crate::nvapi::Bus;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Chip {
    /// RTX 40 and 50, address 0x4A
    Zotac,
    /// RTX 30 and 40, address 0x49
    ZotacV2,
    /// RTX 50, address 0x4B, with this many zones
    Zotac50(u8),
    /// ASUS cards from RTX 30 on, chip made by ENE
    Ene,
    Msi,
    MsiV2,
    /// RTX 30 and 40
    Gigabyte,
    /// RTX 50. One bit per zone the card's own software writes to.
    Gigabyte50(u8),
    /// Palit and Gainward
    Palit,
    Colorful,
    /// Longer packet, fixed colour only
    ColorfulV2,
    Pny,
}

impl Chip {
    pub fn speed_khz(self) -> u32 {
        if self == Chip::Zotac { 2 } else { 0 }
    }

    pub fn saves_every_write(self) -> bool {
        matches!(self, Chip::Zotac | Chip::ZotacV2 | Chip::Zotac50(_))
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Op {
    Write(Option<u8>, Vec<u8>),
    /// Milliseconds
    Wait(u64),
}

fn reg(r: u8, v: u8) -> Op {
    Op::Write(Some(r), vec![v])
}

fn raw(d: &[u8]) -> Op {
    Op::Write(None, d.to_vec())
}

/// Result of a successful check that the expected chip is really there.
#[derive(Default)]
pub struct Id {
    pub name: String,
    /// LEDs (Ene) or number of the shared zone (ZotacV2)
    pub count: u8,
    /// Zotac: the chip's own report
    pub status: Vec<u8>,
}

/// ASUS chip versions with the register layout used here
const ENE_VERSIONS: &[&str] = &["0107", "1110", "1111", "1107", "0008", "1113", "1114"];

/// Version and number of the zone that stands for the whole card
const ZOTAC_V2_VERSIONS: &[(&str, u8)] = &[
    ("N653E-1013", 2),
    ("N653A-1013", 1),
    ("N612E-1011", 2),
    ("N612A-1012", 2),
    ("N617E-1011", 3),
    ("N618E-1013", 5),
    ("N618A-1015", 5),
    ("N696E-1040", 1),
    ("N675E-1019", 2),
    ("N675E-1062", 2),
    ("N675A-1019", 6),
    ("N675A-1062", 6),
];

fn text(b: &[u8]) -> String {
    b.iter().take_while(|c| c.is_ascii_graphic()).map(|c| *c as char).collect()
}

/// Reads from the chip to make sure it is the right one. No lighting changes.
pub fn identify(chip: Chip, bus: &Bus) -> Result<Id, String> {
    let silent = |r: i32| format!("{} ({r})", t(Msg::ChipSilent));
    let unknown = |b: &[u8]| format!("{}: {b:02X?}", t(Msg::ChipUnknown));
    let ask = |question: &[u8], len: usize| {
        let r = bus.write(None, question);
        if r != 0 {
            return Err(silent(r));
        }
        let mut b = vec![0; len];
        match bus.read(None, &mut b) {
            0 => Ok(b),
            r => Err(silent(r)),
        }
    };
    let byte = |r: u8| bus.read_byte(r).ok_or_else(|| silent(r as i32));
    let named = |name: &str| Ok(Id { name: name.into(), ..Id::default() });
    match chip {
        Chip::Zotac => {
            let mut b = vec![0; 32];
            let r = bus.read(Some(0x5A), &mut b);
            if r != 0 {
                return Err(silent(r));
            }
            if !is_zotac_name(&b[..10]) {
                return Err(unknown(&b[..10]));
            }
            Ok(Id { name: text(&b[..10]), count: 0, status: b })
        }
        Chip::ZotacV2 => {
            let b = ask(&[0xA0, 0xF1, 0, 0, 0, 0, 0, 0], 32)?;
            let name = text(&b);
            let zone = ZOTAC_V2_VERSIONS.iter().find(|v| v.0 == name).ok_or_else(|| unknown(&b[..10]))?.1;
            Ok(Id { name, count: zone, ..Id::default() })
        }
        Chip::Zotac50(_) => {
            byte(0x10)?;
            let mut b = vec![0; 32];
            let r = bus.read(Some(0xF0), &mut b);
            if r != 0 {
                return Err(silent(r));
            }
            if b[0] != b'N' {
                return Err(unknown(&b[..10]));
            }
            named(&text(&b))
        }
        Chip::Ene => {
            // These chips answer registers A0 to AF with 0 to 15.
            for i in 0..16 {
                let v = byte(0xA0 + i)?;
                if v != i {
                    return Err(unknown(&[0xA0 + i, v]));
                }
            }
            let get = |address: u16| {
                let r = bus.write(Some(0), &address.to_be_bytes());
                if r != 0 {
                    return Err(silent(r));
                }
                byte(0x81)
            };
            let b = (0..15).map(|i| get(0x1000 + i)).collect::<Result<Vec<u8>, _>>()?;
            let name = text(&b);
            let known = name.strip_prefix("AUMA0-E6K5-").is_some_and(|v| ENE_VERSIONS.contains(&v));
            let count = get(0x1C03)?;
            if !known || !(1..=32).contains(&count) {
                return Err(format!("{}: {name} {count}", t(Msg::ChipUnknown)));
            }
            Ok(Id { name, count, ..Id::default() })
        }
        Chip::Msi | Chip::MsiV2 => {
            byte(0x22)?;
            named("MSI")
        }
        Chip::Gigabyte => {
            let b = ask(&[0xAB, 0, 0, 0, 0, 0, 0, 0], 4)?;
            // All AB means the bytes were only echoed back.
            if b[0] != 0xAB || b[1..] == [0xAB; 3] {
                return Err(unknown(&b));
            }
            named(&format!("{b:02X?}"))
        }
        Chip::Gigabyte50(_) => {
            let mut q = [0; 64];
            q[..2].copy_from_slice(&[0x10, 1]);
            let b = ask(&q, 4)?;
            if b[0] != 1 || !matches!(b[1], 1 | 2) || b[2] != 1 {
                return Err(unknown(&b));
            }
            named(&format!("{b:02X?}"))
        }
        Chip::Palit => {
            let b = [byte(0)?, byte(0xE0)?];
            if b[0] != 0 || b[1] >= 5 {
                return Err(unknown(&b));
            }
            named("Palit")
        }
        Chip::Colorful | Chip::ColorfulV2 => {
            let b = ask(&[0xAA, 0xEF, 0x81, 0x02, 0x1C, 0x02], 64)?;
            if b[..3] != [0xAA, 0xEF, 0x81] {
                return Err(unknown(&b[..8]));
            }
            named(&format!("{:02X?}", &b[4..6]))
        }
        // Offers nothing to check. The card itself was already matched by its exact PCI ids.
        Chip::Pny => named("PNY"),
    }
}

fn is_zotac_name(v: &[u8]) -> bool {
    // N702E-1002, N764E-1001 and so on
    v.len() == 10 && v[0] == b'N' && v[4] == b'E' && v[5] == b'-' && v[1..4].iter().chain(&v[6..]).all(u8::is_ascii_digit)
}

/// Bytes 0-9 of the report are the chip version and 10 onward repeat the last command from its
/// on/off byte. Only what the current mode uses is compared; the card may not keep the rest.
pub fn zotac_shows(ops: &[Op], status: &[u8]) -> bool {
    let [Op::Write(_, p)] = ops else { return false };
    let s = &status[9..19];
    if p[1] != s[1] || p[1] == 0 {
        return p[1] == s[1];
    }
    p[2] == s[2] && (p[2] == 2 || p[3..6] == s[3..6]) && (p[2] == 0 || p[6] == s[6])
}

/// Everything needed to show `z`. `level` is 0 to 255, `slow` 0 (fastest) to 9 (slowest).
/// No card here gets a rainbow; they cycle through colours instead.
pub fn plan(chip: Chip, id: &Id, z: ZoneState, level: u8, slow: u16) -> Vec<Op> {
    let slow = slow.min(9) as u8;
    let e = if z.effect == Effect::Rainbow { Effect::Cycle } else { z.effect };
    let full = if e.has_color() { z.color } else { Rgb::BLACK };
    let c = full.dimmed(level);
    let percent = (level as u32 * 100 / 255) as u8;
    match chip {
        Chip::Zotac => {
            let (mode, on_time) = match e {
                Effect::Breathe => (1, 2 + slow * 10),
                Effect::Cycle => (2, 2 + slow * 10),
                _ => (0, 45),
            };
            vec![Op::Write(Some(0x5A), vec![0, (e != Effect::Off) as u8, mode, c.0, c.1, c.2, on_time, 10, 8, 0])]
        }
        Chip::ZotacV2 => {
            let mut power = vec![0; 21];
            power[..2].copy_from_slice(&[0xA0, (e != Effect::Off) as u8]);
            let mut v = vec![Op::Write(None, power)];
            if e != Effect::Off {
                let mode = pick(e, 0, 1, 2);
                // Once for the idle card, once for the busy one
                for load in 0..2 {
                    let mut p = vec![0xA0, 1, 0, 0, 0, load, id.count, mode, full.0, full.1, full.2, 5 + (9 - slow) * 5, percent, 0, 0, 1];
                    p.resize(21, 0);
                    v.push(Op::Write(None, p));
                }
            }
            v
        }
        Chip::Zotac50(zones) => {
            let mut v = Vec::new();
            for zone in 0..zones {
                let mode = pick(e, 1, 2, 3);
                let p = [0, zone, mode, full.0, full.1, full.2, 0, 0, 0, percent, 5 + (9 - slow) * 5, 0, 0, 0, 0, 0];
                for (r, b) in (0x20..).zip(p) {
                    v.extend([reg(r, b), Op::Wait(3)]);
                }
                v.extend([reg(0x17, 1), Op::Wait(10)]);
            }
            v
        }
        Chip::Ene => {
            let at = |a: u16| Op::Write(Some(0), a.to_be_bytes().to_vec());
            let set = |a: u16, b: u8| [at(a), reg(1, b)];
            let mode = if e == Effect::Off { 0 } else { pick(e, 1, 2, 4) };
            let mut v = Vec::new();
            v.extend([set(0x8021, mode), set(0x8022, slow * 4 / 9), set(0x8023, 0), set(0x80A0, 1), set(0x8020, 0), set(0x80A0, 1)].into_iter().flatten());
            if e.has_color() {
                for led in 0..id.count as u16 {
                    v.extend([at(0x8160 + led * 3), Op::Write(Some(3), vec![3, c.0, c.2, c.1])]);
                }
                v.extend(set(0x80A0, 1));
            }
            v
        }
        Chip::Msi => {
            if e == Effect::Off {
                return vec![reg(0x22, 1)];
            }
            let mut v = vec![reg(0x36, msi_level(percent))];
            if e != Effect::Static {
                v.push(reg(0x38, msi_speed(slow)));
            }
            v.push(reg(0x22, pick(e, 0x13, 4, 7)));
            if e.has_color() {
                v.extend([reg(0x26, 0), reg(0x30, full.0), reg(0x31, full.1), reg(0x32, full.2)]);
            }
            v
        }
        Chip::MsiV2 => {
            let mut w = vec![reg(0x2E, 0), reg(0x22, 0x1C)];
            match e {
                Effect::Static => w.extend([reg(0x30, full.0), reg(0x31, full.1), reg(0x32, full.2)]),
                Effect::Breathe => {
                    let color = vec![full.2, full.1, full.0];
                    w.extend([Op::Write(Some(0x27), color.clone()), Op::Write(Some(0x28), color)]);
                }
                Effect::Cycle => w.push(reg(0x46, 0)),
                _ => {}
            }
            if e != Effect::Off {
                w.push(reg(0x36, msi_level(percent)));
                if e != Effect::Static {
                    w.push(reg(0x38, msi_speed(slow)));
                }
            }
            w.push(reg(0x22, if e == Effect::Off { 1 } else { pick(e, 0x13, 4, 7) }));
            w.into_iter().flat_map(|op| [op, Op::Wait(20)]).collect()
        }
        Chip::Gigabyte => {
            let mode = pick(e, 1, 2, 3);
            let mut v = Vec::new();
            for zone in 0..5 {
                let bright = if e == Effect::Cycle { (level as u32 * 0x63 / 255) as u8 } else { 0x63 };
                v.push(raw(&[0x88, mode, (9 - slow) * 5 / 9, bright, 0, zone + 1, 0, 0]));
                if e != Effect::Cycle {
                    v.push(raw(&match zone {
                        0 | 1 => [0xB0, mode, c.0, c.1, c.2, c.0, c.1, c.2],
                        2 => [0xB1, mode, c.0, c.1, c.2, 0, 0, 0],
                        _ => [0x40, c.0, c.1, c.2, zone + 1, 0, 0, 0],
                    }));
                }
            }
            v
        }
        Chip::Gigabyte50(zones) => (0..8)
            .filter(|zone| zones & 1 << zone != 0)
            .map(|zone| {
                let bright = if e == Effect::Cycle { 1 + (level as u32 * 9 / 255) as u8 } else { 10 };
                let mut p = vec![0x12, 1, pick(e, 1, 2, 5), 1 + (9 - slow) * 5 / 9, bright, c.0, c.1, c.2, 0, zone];
                p.resize(64, 0);
                Op::Write(None, p)
            })
            .collect(),
        Chip::Palit => match e {
            Effect::Static => vec![reg(0xE0, 0), reg(0x60, 1), reg(0x6C, c.0), reg(0x6E, c.2), reg(0x6D, c.1), reg(0x6F, 255)],
            Effect::Breathe => {
                let [low, high] = (0x0A + slow as u16 * 540).to_le_bytes();
                let mut v = vec![reg(0x62, low), reg(0x64, low), reg(0x63, high), reg(0x65, high)];
                v.extend([reg(0x6C, c.0), reg(0x6D, c.1), reg(0x6E, c.2), reg(0x70, 0), reg(0x71, 0), reg(0x72, 0)]);
                v.extend([reg(0xE0, 0), reg(0x60, 0x22), reg(0xE2, 2)]);
                v
            }
            Effect::Off => vec![reg(0xE0, 0), reg(0x60, 0)],
            _ => vec![reg(0xE0, 1), reg(0x60, 1), reg(0xE2, slow * 11), reg(0xE1, 0)],
        },
        Chip::Colorful => {
            let mut p = vec![0xAA, 0xEF, 0x12, 0x03];
            match e {
                Effect::Static => p.extend([1, level, full.0, full.1, full.2]),
                Effect::Breathe => {
                    p.extend([2, c.0, c.1, c.2, 0, 0xFF, 0x78, 0, 0x78, 0]);
                    p.extend(if slow < 5 { [1, 1, 1, 1] } else { [2, 3, 2, 3] });
                }
                Effect::Off => p.push(0),
                _ => p.extend([3, 0, 0, 0x68, 1, level, 1, 3 + slow * 4 / 9, 0]),
            }
            vec![checksummed(p)]
        }
        Chip::ColorfulV2 => {
            // The moving effects are unknown for these two cards, so the chosen colour stays on.
            let c = if e == Effect::Cycle { Rgb::WHITE.dimmed(level) } else { c };
            let mut p = vec![0xAA, 0xEF, 0x01, 0x04, 0x88, 0x26];
            p.extend([c.0, c.1, c.2].repeat(38));
            vec![checksummed(p)]
        }
        Chip::Pny => {
            let set = |d: [u8; 7]| Op::Write(Some(2), d.to_vec());
            match e {
                Effect::Static => (0..3).map(|led| set([6, 0xFF, led, 0, c.0, c.1, c.2])).collect(),
                Effect::Breathe => vec![set([2, 0xFF, 2 + slow * 2, 1, c.0, c.1, c.2])],
                Effect::Off => vec![set([0; 7])],
                _ => vec![set([3, level, 8 + slow * 16, 0, 0xAA, 0, 0])],
            }
        }
    }
}

/// `Off` counts as static: its colour is black.
fn pick(e: Effect, fixed: u8, breathe: u8, cycle: u8) -> u8 {
    match e {
        Effect::Breathe => breathe,
        Effect::Cycle | Effect::Rainbow => cycle,
        Effect::Static | Effect::Off => fixed,
    }
}

/// Steps of 20 percent, never fully dark
fn msi_level(percent: u8) -> u8 {
    ((percent + 10) / 20 * 20).max(20)
}

fn msi_speed(slow: u8) -> u8 {
    [1, 1, 1, 2, 2, 2, 2, 4, 4, 4][slow as usize]
}

fn checksummed(mut p: Vec<u8>) -> Op {
    let sum = p.iter().map(|b| *b as u16).sum::<u16>();
    p.extend(sum.to_le_bytes());
    Op::Write(None, p)
}

#[cfg(test)]
mod tests {
    use super::*;

    const C: Rgb = Rgb(0x11, 0x22, 0x33);
    const ALL: [Chip; 12] = [
        Chip::Zotac, Chip::ZotacV2, Chip::Zotac50(2), Chip::Ene, Chip::Msi, Chip::MsiV2,
        Chip::Gigabyte, Chip::Gigabyte50(0b11110), Chip::Palit, Chip::Colorful, Chip::ColorfulV2, Chip::Pny,
    ];

    fn id(count: u8) -> Id {
        Id { count, ..Id::default() }
    }

    fn at(chip: Chip, count: u8, effect: Effect, color: Rgb, slow: u16) -> Vec<Op> {
        plan(chip, &id(count), ZoneState { effect, color }, 255, slow)
    }

    fn data(op: &Op) -> &[u8] {
        match op {
            Op::Write(_, d) => d,
            Op::Wait(_) => panic!(),
        }
    }

    // The same expected bytes as the C# version, which was confirmed on a real card.
    #[test]
    fn zotac_packets() {
        let p = |e, c, slow| data(&at(Chip::Zotac, 0, e, c, slow)[0]).to_vec();
        assert_eq!(p(Effect::Static, C, 5), [0, 1, 0, 0x11, 0x22, 0x33, 0x2D, 0x0A, 8, 0]);
        assert_eq!(p(Effect::Breathe, C, 5), [0, 1, 1, 0x11, 0x22, 0x33, 0x34, 0x0A, 8, 0]);
        assert_eq!(p(Effect::Cycle, C, 0), [0, 1, 2, 0, 0, 0, 2, 0x0A, 8, 0]);
        assert_eq!(p(Effect::Off, C, 5), [0, 0, 0, 0, 0, 0, 0x2D, 0x0A, 8, 0]);
    }

    #[test]
    fn identical_zotac_writes_are_skipped() {
        let mut blue = [0u8; 32]; // as read from the real card
        blue[..18].copy_from_slice(b"N764E-1001\x01\0\0\0\xFF\0\0\x08");
        let p = |e, c| at(Chip::Zotac, 0, e, c, 5);
        assert!(is_zotac_name(&blue[..10]));
        assert!(zotac_shows(&p(Effect::Static, Rgb(0, 0, 255)), &blue));
        assert!(!zotac_shows(&p(Effect::Static, Rgb(255, 0, 0)), &blue));
        assert!(!zotac_shows(&p(Effect::Breathe, Rgb(0, 0, 255)), &blue));
        assert!(!zotac_shows(&p(Effect::Off, C), &blue));
        blue[10] = 0;
        assert!(zotac_shows(&p(Effect::Off, C), &blue));
        assert!(!is_zotac_name(&[0xFF; 10]) && !is_zotac_name(b"N76XE-1001"));
    }

    #[test]
    fn static_packets() {
        let p = |chip, count| at(chip, count, Effect::Static, C, 5);
        let v = p(Chip::ZotacV2, 6);
        assert_eq!((v.len(), data(&v[0]).len()), (3, 21));
        assert_eq!(data(&v[2]), [0xA0, 1, 0, 0, 0, 1, 6, 0, 0x11, 0x22, 0x33, 25, 100, 0, 0, 1, 0, 0, 0, 0, 0]);
        let v = p(Chip::Ene, 2);
        assert_eq!(v[..2], [Op::Write(Some(0), vec![0x80, 0x21]), reg(1, 1)]);
        assert_eq!(v[14..16], [Op::Write(Some(0), vec![0x81, 0x63]), Op::Write(Some(3), vec![3, 0x11, 0x33, 0x22])]);
        let v = p(Chip::Gigabyte, 0);
        assert_eq!(v[2], raw(&[0x88, 1, 2, 0x63, 0, 2, 0, 0]));
        assert_eq!(v[9], raw(&[0x40, 0x11, 0x22, 0x33, 5, 0, 0, 0]));
        let v = p(Chip::Gigabyte50(0b11110), 0);
        assert_eq!(v.iter().map(|o| data(o)[9]).collect::<Vec<_>>(), [1, 2, 3, 4]);
        assert_eq!((data(&v[0]).len(), &data(&v[0])[..8]), (64, &[0x12, 1, 1, 3, 10, 0x11, 0x22, 0x33][..]));
        assert_eq!(p(Chip::Colorful, 0), [raw(&[0xAA, 0xEF, 0x12, 3, 1, 255, 0x11, 0x22, 0x33, 0x14, 3])]);
        assert_eq!(data(&p(Chip::ColorfulV2, 0)[0]).len(), 122);
        assert_eq!(p(Chip::Msi, 0)[0], reg(0x36, 100));
    }

    #[test]
    fn msi_sequences() {
        let v = |e| at(Chip::MsiV2, 0, e, C, 5).into_iter().filter(|o| *o != Op::Wait(20)).collect::<Vec<_>>();
        assert_eq!(v(Effect::Cycle), [reg(0x2E, 0), reg(0x22, 0x1C), reg(0x46, 0), reg(0x36, 100), reg(0x38, 2), reg(0x22, 7)]);
        assert_eq!(v(Effect::Off), [reg(0x2E, 0), reg(0x22, 0x1C), reg(0x22, 1)]);
        assert_eq!(v(Effect::Breathe)[2], Op::Write(Some(0x27), vec![0x33, 0x22, 0x11]));
        assert_eq!(at(Chip::Msi, 0, Effect::Cycle, C, 0), [reg(0x36, 100), reg(0x38, 1), reg(0x22, 7)]);
    }

    #[test]
    fn colorful_lengths_match_openrgb() {
        let n = |e| data(&at(Chip::Colorful, 0, e, C, 5)[0]).len();
        assert_eq!([n(Effect::Off), n(Effect::Static), n(Effect::Breathe), n(Effect::Cycle)], [7, 11, 20, 15]);
    }

    #[test]
    fn nothing_is_ever_stored_permanently() {
        for chip in ALL {
            for e in Effect::ALL {
                for slow in 0..10 {
                    for op in at(chip, 3, e, C, slow) {
                        let Op::Write(r, d) = op else { continue };
                        match chip {
                            Chip::Msi | Chip::MsiV2 => assert_ne!(r, Some(0x3F)),
                            Chip::Gigabyte => assert_ne!(d[0], 0xAA),
                            Chip::Gigabyte50(_) => assert_ne!(d[0], 0x13),
                            Chip::Ene => assert!(r != Some(1) || d != [0xAA]),
                            _ => {}
                        }
                    }
                }
            }
        }
    }
}
