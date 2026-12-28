// SPDX-License-Identifier: GPL-2.0-only
//! Finds the lighting chip on the graphics card and sends it only what has changed.

use crate::cards::{self, Chip, Op};
use crate::lang::{t, Msg};
use crate::look::Look;
use crate::models::GpuModel;
use crate::nvapi::{Bus, NvApi};
use std::time::{Duration, Instant};

/// ZOTAC 0x4A chips drop commands closer together than about 113 ms, and all ZOTAC cards store each one.
const ZOTAC_GAP: Duration = Duration::from_millis(200);

pub struct Gpu {
    model: GpuModel,
    last_write: Option<Instant>,
    sent: Vec<Op>,
    pub chip: String,
    pub error: String,
}

impl Gpu {
    pub fn new(model: GpuModel) -> Gpu {
        Gpu { model, last_write: None, sent: Vec::new(), chip: String::new(), error: String::new() }
    }

    fn fail(&mut self, text: &str) -> bool {
        self.error = text.into();
        false
    }

    /// Forget what the card was told, for example after sleep. Cards that keep every write in flash
    /// still have it, and are spared the extra one.
    pub fn reset(&mut self) {
        if !self.model.chips.iter().any(|(c, _)| c.saves_every_write()) {
            self.sent.clear();
        }
    }

    /// Checks the connection and, when a look is given, applies it if the card is not already showing it.
    pub fn update(&mut self, look: Option<&Look>) -> bool {
        let Some(api) = NvApi::load() else {
            return self.fail(t(Msg::DriverMissing));
        };
        let Some(card) = api.find(&self.model) else {
            return self.fail(t(Msg::CardMissing));
        };
        // A few cards are listed with two possible chips. The first that answers correctly is used.
        let mut found = None;
        for &(chip, address) in &self.model.chips {
            let bus = card.chip(address, chip.speed_khz());
            match cards::identify(chip, &bus) {
                Ok(id) => {
                    found = Some((chip, bus, id));
                    break;
                }
                Err(e) => self.error = e,
            }
        }
        let Some((chip, bus, id)) = found else { return false };
        self.chip = id.name.clone();
        self.error.clear();
        let Some(look) = look else { return true };

        let mut z = look.effective("gpu");
        z.color = z.color.from_screen();
        let ops = cards::plan(chip, &id, z, look.level(), look.slow());
        if ops == self.sent || chip == Chip::Zotac && cards::zotac_shows(&ops, &id.status) {
            return true;
        }
        if chip.saves_every_write() {
            if let Some(wait) = self.last_write.and_then(|t| ZOTAC_GAP.checked_sub(t.elapsed())) {
                std::thread::sleep(wait);
            }
        }
        let r = run(&bus, &ops);
        self.last_write = Some(Instant::now());
        if r != 0 {
            self.sent.clear();
            return self.fail(&format!("{} ({r})", t(Msg::CommandFailed)));
        }
        // ZOTAC 0x4A chips report what they are showing, which is more reliable than remembering it.
        if chip != Chip::Zotac {
            self.sent = ops;
        }
        true
    }
}

fn run(bus: &Bus, ops: &[Op]) -> i32 {
    for op in ops {
        let r = match op {
            Op::Write(reg, data) => bus.write(*reg, data),
            Op::Wait(ms) => {
                std::thread::sleep(Duration::from_millis(*ms));
                0
            }
        };
        if r != 0 {
            return r;
        }
    }
    0
}
