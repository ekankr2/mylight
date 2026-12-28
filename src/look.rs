// SPDX-License-Identifier: GPL-2.0-only
//! Colours, effects, saved looks and the settings file.

use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub const BLACK: Rgb = Rgb(0, 0, 0);
    pub const WHITE: Rgb = Rgb(255, 255, 255);

    fn max(self) -> f64 {
        self.0.max(self.1).max(self.2) as f64
    }

    fn map(self, f: impl Fn(f64) -> f64) -> Rgb {
        let g = |v: u8| f(v as f64).round().clamp(0.0, 255.0) as u8;
        Rgb(g(self.0), g(self.1), g(self.2))
    }

    /// Screens show mid values much darker than LEDs do, so mixed colours need their weaker
    /// channels reduced. The strongest channel is kept: pure colours and brightness do not change.
    pub fn from_screen(self) -> Rgb {
        let max = self.max();
        if max == 0.0 { self } else { self.map(|v| max * (v / max).powf(2.2)) }
    }

    /// Fan LEDs wash pastels out towards white. This removes part of the white content, more so for
    /// stronger tints. White itself and colours without any white in them stay the same.
    pub fn for_fans(self) -> Rgb {
        let max = self.max();
        let min = self.0.min(self.1).min(self.2) as f64;
        if max == 0.0 {
            return self;
        }
        let cut = min * (max - min) / max;
        self.map(|v| (v - cut) * max / (max - cut))
    }

    /// `level` is 0 to 255.
    pub fn dimmed(self, level: u8) -> Rgb {
        let dim = |v: u8| (v as u32 * level as u32 / 255) as u8;
        Rgb(dim(self.0), dim(self.1), dim(self.2))
    }

    pub fn hex(self) -> String {
        format!("{:02X}{:02X}{:02X}", self.0, self.1, self.2)
    }

    pub fn is_light(self) -> bool {
        self.0 as u32 * 299 + self.1 as u32 * 587 + self.2 as u32 * 114 > 140_000
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Effect {
    Static,
    Breathe,
    Cycle,
    Rainbow,
    Off,
}

impl Effect {
    pub const ALL: [Effect; 5] = [Effect::Static, Effect::Breathe, Effect::Cycle, Effect::Rainbow, Effect::Off];

    pub fn has_color(self) -> bool {
        matches!(self, Effect::Static | Effect::Breathe)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ZoneState {
    pub effect: Effect,
    pub color: Rgb,
}

impl ZoneState {
    fn text(self) -> String {
        format!("{},{}", self.effect as u8, self.color.hex())
    }

    fn parse(s: &str) -> Option<ZoneState> {
        let (e, c) = s.split_once(',')?;
        let effect = *Effect::ALL.get(e.parse::<usize>().ok()?)?;
        let v = u32::from_str_radix(c, 16).ok()?;
        Some(ZoneState { effect, color: Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8) })
    }
}

pub const ALL_ID: &str = "all";

/// A shared state, plus separate ones for zones the user has changed.
#[derive(Clone, PartialEq, Debug)]
pub struct Look {
    pub linked: bool,
    /// Percent, 5 to 100
    pub brightness: u32,
    /// 1 (slow) to 10 (fast)
    pub speed: u32,
    all: ZoneState,
    zones: BTreeMap<String, ZoneState>,
}

impl Default for Look {
    fn default() -> Look {
        Look {
            linked: true,
            brightness: 100,
            speed: 5,
            all: ZoneState { effect: Effect::Static, color: Rgb::WHITE },
            zones: BTreeMap::new(),
        }
    }
}

impl Look {
    /// A zone that was never set on its own follows the shared state.
    pub fn get(&self, id: &str) -> ZoneState {
        self.zones.get(id).copied().unwrap_or(self.all)
    }

    pub fn set(&mut self, id: &str, z: ZoneState) {
        if id == ALL_ID {
            self.all = z;
        } else {
            self.zones.insert(id.to_string(), z);
        }
    }

    pub fn effective(&self, id: &str) -> ZoneState {
        let mut z = if self.linked { self.all } else { self.get(id) };
        // Boards can only run their rainbow on every header at once.
        if !self.linked && z.effect == Effect::Rainbow {
            z.effect = Effect::Cycle;
        }
        z
    }

    /// 0 to 255
    pub fn level(&self) -> u8 {
        (self.brightness * 255 / 100) as u8
    }

    /// 0 (fastest) to 9 (slowest)
    pub fn slow(&self) -> u16 {
        (10 - self.speed) as u16
    }

    pub fn encode(&self) -> String {
        let mut s = format!("{};{};{};all:{}", self.linked as u8, self.brightness, self.speed, self.all.text());
        for (id, z) in &self.zones {
            s.push_str(&format!(";{}:{}", id, z.text()));
        }
        s
    }

    pub fn decode(text: &str) -> Option<Look> {
        let p: Vec<&str> = text.split(';').collect();
        if p.len() < 4 {
            return None;
        }
        let mut l = Look {
            linked: p[0] == "1",
            brightness: p[1].parse::<u32>().ok()?.clamp(5, 100),
            speed: p[2].parse::<u32>().ok()?.clamp(1, 10),
            ..Look::default()
        };
        if !p[3].contains(':') {
            // Version 1.0: five fixed zones, the first doubling as the shared one
            let ids = ["fan1", "fan2", "fan3", "board", "gpu"];
            if p.len() != 3 + ids.len() {
                return None;
            }
            l.all = ZoneState::parse(p[3])?;
            for (id, s) in ids.iter().zip(&p[3..]) {
                let z = ZoneState::parse(s)?;
                if !l.linked {
                    l.set(id, z);
                }
            }
            return Some(l);
        }
        for part in &p[3..] {
            let (id, z) = part.split_once(':')?;
            l.set(id, ZoneState::parse(z)?);
        }
        Some(l)
    }
}

pub struct Settings {
    /// None until the user picks something
    pub current: Option<Look>,
    /// LEDs per header: 0 = 32, 1 = 64, 2 = 256
    pub count_code: u8,
    pub presets: BTreeMap<String, Look>,
    /// Language code, see lang.rs
    pub language: String,
    file: PathBuf,
}

impl Settings {
    pub fn load(file: PathBuf) -> Settings {
        let mut s = Settings { current: None, count_code: 1, presets: BTreeMap::new(), language: crate::lang::system().into(), file };
        let text = std::fs::read_to_string(&s.file).unwrap_or_default();
        for line in text.trim_start_matches('\u{feff}').lines() {
            match line.split_once('=') {
                Some(("current", v)) => s.current = Look::decode(v),
                Some(("leds", v)) => s.count_code = v.parse().ok().filter(|n| *n <= 2).unwrap_or(1),
                Some(("lang", v)) => s.language = v.into(),
                Some(("preset", v)) => {
                    if let Some((look, name)) = v.split_once('|') {
                        if let Some(l) = Look::decode(look) {
                            s.presets.insert(name.to_string(), l);
                        }
                    }
                }
                _ => {}
            }
        }
        s
    }

    /// Writes a new file first, so a crash cannot leave a half-written one.
    pub fn save(&self) -> std::io::Result<()> {
        let mut t = String::new();
        if let Some(l) = &self.current {
            t.push_str(&format!("current={}\r\n", l.encode()));
        }
        t.push_str(&format!("leds={}\r\nlang={}\r\n", self.count_code, self.language));
        for (name, l) in &self.presets {
            t.push_str(&format!("preset={}|{}\r\n", l.encode(), name));
        }
        let tmp = self.file.with_extension("ini.tmp");
        std::fs::write(&tmp, t)?;
        std::fs::rename(&tmp, &self.file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const C: Rgb = Rgb(0x11, 0x22, 0x33);

    #[test]
    fn color_correction() {
        assert_eq!(Rgb(0xEA, 0, 0x5E).from_screen(), Rgb(234, 0, 31));
        let pink = Rgb(255, 160, 200).from_screen();
        // Values confirmed by eye on real fans and a real card
        assert_eq!(pink, Rgb(255, 91, 149));
        assert_eq!(pink.for_fans(), Rgb(255, 42, 117));
        for c in [Rgb::WHITE, Rgb::BLACK, Rgb(255, 0, 0), Rgb(0, 0, 255), Rgb(234, 0, 31)] {
            assert_eq!(c.for_fans(), c);
        }
        for c in [Rgb::WHITE, Rgb::BLACK, Rgb(255, 0, 0)] {
            assert_eq!(c.from_screen(), c);
        }
    }

    #[test]
    fn look_round_trip() {
        let mut l = Look { linked: false, brightness: 40, speed: 9, ..Look::default() };
        l.set("gpu", ZoneState { effect: Effect::Breathe, color: C });
        assert_eq!(Look::decode(&l.encode()), Some(l.clone()));
        assert_eq!(l.get("fan1").color, Rgb::WHITE);
        l.set("fan2", ZoneState { effect: Effect::Rainbow, color: C });
        assert_eq!(l.effective("fan2").effect, Effect::Cycle);
    }

    #[test]
    fn broken_looks_are_rejected() {
        for s in ["", "1;2", "1;50;5;9,FF;0,0;0,0;0,0;0,0", "1;50;5;all:9,FF", "1;x;5;all:0,FF", "1;50;5;all"] {
            assert_eq!(Look::decode(s), None, "{s}");
        }
    }

    #[test]
    fn reads_version_1_0() {
        let l = Look::decode("1;100;5;0,FFA0C8;0,FFFFFF;0,FFFFFF;0,FFFFFF;0,FFFFFF").unwrap();
        assert!(l.linked && l.effective("gpu").color == Rgb(255, 160, 200));
        let l = Look::decode("0;80;5;0,FF0000;1,00FF00;0,0000FF;4,FFFFFF;2,123456").unwrap();
        assert_eq!(l.get("fan2").effect, Effect::Breathe);
        assert_eq!(l.get("fan3").color, Rgb(0, 0, 255));
        assert_eq!(l.get("board").effect, Effect::Off);
        assert_eq!(l.get("gpu").effect, Effect::Cycle);
    }

    #[test]
    fn settings_round_trip() {
        let f = std::env::temp_dir().join(format!("mylight-test-{}.ini", std::process::id()));
        let _ = std::fs::remove_file(&f);
        let mut s = Settings::load(f.clone());
        assert!(s.current.is_none());
        s.current = Some(Look { speed: 7, ..Look::default() });
        s.count_code = 2;
        s.language = "zh".into();
        s.presets.insert("밤 = 어둡게|1".into(), Look { brightness: 20, ..Look::default() });
        s.save().unwrap();
        s.save().unwrap();
        let t = Settings::load(f.clone());
        std::fs::remove_file(&f).unwrap();
        assert_eq!((t.current, t.count_code, t.presets, t.language), (s.current, s.count_code, s.presets, s.language));
    }
}
