// SPDX-License-Identifier: GPL-2.0-only
//! What all motherboard lighting chips have in common.

use crate::asrock::Asrock;
use crate::asus::Asus;
use crate::gigabyte::Gigabyte;
use crate::look::{Look, Rgb, ZoneState};
use crate::models::{BoardModel, Maker};
use crate::msi::Msi;

/// Zone standing for every fan header at once, on boards where they are not listed one by one
pub const FANS_ID: &str = "fans";
pub const BOARD_ID: &str = "board";

pub trait Board: Send {
    /// Finds the chip and checks that it is the expected one. No lighting changes.
    fn open(&mut self) -> bool;
    fn apply(&mut self, look: &Look, count_code: u8) -> bool;
    /// Forget what the chip was told, for example after sleep.
    fn reset(&mut self);
    fn chip(&self) -> &str;
    fn error(&self) -> &str;
}

pub fn driver(model: BoardModel) -> Box<dyn Board> {
    match model.maker {
        Maker::Gigabyte => Box::new(Gigabyte::new(model)),
        Maker::Asus => Box::new(Asus::default()),
        Maker::Asrock => Box::new(Asrock::default()),
        Maker::Msi(pid) => Box::new(Msi::new(pid)),
    }
}

/// The colour to send to LEDs on or connected to the board.
pub fn led_color(z: ZoneState) -> Rgb {
    if z.effect.has_color() { z.color.from_screen().for_fans() } else { Rgb::BLACK }
}
