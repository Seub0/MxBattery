//! Démonstration sans matériel : deux appareils dont la batterie évolue en accéléré.

use crate::hidpp::Report;
use crate::history::History;
use crate::monitor::{Bus, Input, Kind};
use crate::sim::{Sim, SimBattery, SimDevice};
use crate::win::unix_now;
use std::time::{Duration, Instant};

pub struct Demo {
    sim: Sim,
    ch: u32,
    next: Instant,
    frame: usize,
}

const MOUSE: [(u8, u8); 9] = [(55, 0), (40, 0), (25, 0), (15, 0), (5, 0), (20, 1), (70, 1), (100, 3), (100, 0)];

impl Demo {
    pub fn new() -> Self {
        let mut sim = Sim::new();
        sim.real_time = true;
        let ch = sim.plug(Kind::Receiver);
        sim.pair(ch, 1, SimDevice::new("MX Master 3S", 1, SimBattery::Unified { percent: 55, status: 0 }));
        sim.pair(ch, 2, SimDevice::new("G502 LIGHTSPEED", 2, SimBattery::Voltage { mv: 3905, flags: 0 }));
        sim.pair(ch, 3, SimDevice::new("MX Keys", 3, SimBattery::Unified { percent: 80, status: 1 }));
        Demo { sim, ch, next: Instant::now() + Duration::from_secs(40), frame: 0 }
    }
}

/// Dix jours de décharge, pour montrer l'autonomie.
pub fn history() -> History {
    let mut h = History::default();
    let now = unix_now();
    for i in 0..=10u64 {
        h.record("b00c00000000a0000001", 66 - i as u8, false, now - (11 - i) * 80_000);
    }
    h
}

impl Bus for Demo {
    fn sync(&mut self) {
        self.sim.sync();
    }
    fn channels(&self) -> Vec<(u32, Kind)> {
        self.sim.channels()
    }
    fn path(&self, ch: u32) -> String {
        self.sim.path(ch)
    }
    fn write(&mut self, ch: u32, r: &Report) -> bool {
        self.sim.write(ch, r)
    }
    fn read(&mut self, timeout: Duration) -> Input {
        if Instant::now() >= self.next {
            self.next = Instant::now() + Duration::from_secs(6);
            self.frame = (self.frame + 1) % MOUSE.len();
            let (percent, status) = MOUSE[self.frame];
            self.sim.battery(self.ch, 1, SimBattery::Unified { percent, status });
            self.sim.sleep(self.ch, 2, self.frame >= 4);
        }
        self.sim.read(timeout)
    }
    fn now(&self) -> Instant {
        self.sim.now()
    }
    fn clock(&self) -> u64 {
        self.sim.clock()
    }
}
