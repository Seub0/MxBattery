//! Récepteurs et appareils Logitech simulés, pour les tests et l'option `demo`.

use crate::hidpp::{self, Battery, Report, LEN, SELF};
use crate::monitor::{Bus, Input, Kind};
use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq)]
pub enum SimBattery {
    #[allow(dead_code)]
    None,
    Unified { percent: u8, status: u8 },
    #[allow(dead_code)]
    Status { percent: u8, status: u8 },
    Voltage { mv: u16, flags: u8 },
}

impl SimBattery {
    fn kind(self) -> Option<Battery> {
        match self {
            SimBattery::None => None,
            SimBattery::Unified { .. } => Some(Battery::Unified),
            SimBattery::Status { .. } => Some(Battery::Status),
            SimBattery::Voltage { .. } => Some(Battery::Voltage),
        }
    }

    fn bytes(self) -> [u8; 3] {
        match self {
            SimBattery::None => [0; 3],
            SimBattery::Unified { percent, status } => [percent, 4, status],
            SimBattery::Status { percent, status } => [percent, 0, status],
            SimBattery::Voltage { mv, flags } => [(mv >> 8) as u8, mv as u8, flags],
        }
    }
}

#[derive(Clone)]
pub struct SimDevice {
    pub name: String,
    unit: u8,
    battery: SimBattery,
    features: Vec<u16>,
    asleep: bool,
    pub answers_as_zero: bool,
}

impl SimDevice {
    pub fn new(name: &str, unit: u8, battery: SimBattery) -> Self {
        let mut features = vec![0x0000, hidpp::FEATURE_INFO, hidpp::FEATURE_NAME];
        features.extend(battery.kind().map(Battery::feature));
        SimDevice { name: name.into(), unit, battery, features, asleep: false, answers_as_zero: false }
    }

    /// Décale les numéros de fonctionnalités, comme un autre modèle.
    #[cfg(test)]
    pub fn shifted(mut self, n: usize) -> Self {
        for _ in 0..n {
            self.features.insert(1, 0x8000);
        }
        self
    }

    fn index(&self, feature: u16) -> u8 {
        self.features.iter().skip(1).position(|&f| f == feature).map_or(0, |i| i as u8 + 1)
    }

    fn answer(&self, req: &Report) -> Report {
        let mut r = [0u8; LEN];
        r[..4].copy_from_slice(&req[..4]);
        if self.answers_as_zero {
            r[1] = 0;
        }
        let function = req[3] >> 4;
        let Some(&feature) = self.features.get(req[2] as usize) else {
            (r[2], r[3], r[4], r[5]) = (0xFF, req[2], req[3], 6);
            return r;
        };
        match (feature, function) {
            (0x0000, 0) => r[4] = self.index(u16::from_be_bytes([req[4], req[5]])),
            (hidpp::FEATURE_INFO, 0) => {
                r[4] = 1;
                if self.unit != 0 {
                    r[5..9].copy_from_slice(&[0xA0, 0, 0, self.unit]);
                    r[11..13].copy_from_slice(&[0xB0, self.name.len() as u8]);
                }
            }
            (hidpp::FEATURE_NAME, 0) => r[4] = self.name.len() as u8,
            (hidpp::FEATURE_NAME, 1) => {
                let rest = &self.name.as_bytes()[(req[4] as usize).min(self.name.len())..];
                let n = rest.len().min(16);
                r[4..4 + n].copy_from_slice(&rest[..n]);
            }
            (_, f) if self.battery.kind().is_some_and(|k| k.feature() == feature && k.read_function() == f) => {
                r[4..7].copy_from_slice(&self.battery.bytes());
            }
            _ => (r[2], r[3], r[4], r[5]) = (0xFF, req[2], req[3], 7),
        }
        r
    }
}

struct Channel {
    kind: Kind,
    /// Ouvert par le programme (`sync` est passé depuis le branchement).
    open: bool,
    devices: BTreeMap<u8, SimDevice>,
}

/// Le temps est simulé aussi : les tests n'attendent pas vraiment.
pub struct Sim {
    channels: BTreeMap<u32, Channel>,
    queue: VecDeque<(Instant, Input)>,
    now: Instant,
    elapsed: Duration,
    /// Vrai temps au lieu du temps simulé, pour la démonstration.
    pub real_time: bool,
    pub writes: usize,
}

impl Sim {
    pub fn new() -> Self {
        Sim {
            channels: BTreeMap::new(),
            queue: VecDeque::new(),
            now: Instant::now(),
            elapsed: Duration::ZERO,
            real_time: false,
            writes: 0,
        }
    }

    pub fn plug(&mut self, kind: Kind) -> u32 {
        let id = self.channels.len() as u32 + 1;
        self.channels.insert(id, Channel { kind, open: false, devices: BTreeMap::new() });
        id
    }

    pub fn pair(&mut self, ch: u32, dev: u8, device: SimDevice) {
        self.channels.get_mut(&ch).unwrap().devices.insert(dev, device);
    }

    pub fn sleep(&mut self, ch: u32, dev: u8, asleep: bool) {
        self.channels.get_mut(&ch).unwrap().devices.get_mut(&dev).unwrap().asleep = asleep;
    }

    /// Change l'état de la batterie et le signale, comme un vrai appareil.
    pub fn battery(&mut self, ch: u32, dev: u8, battery: SimBattery) {
        let d = self.channels.get_mut(&ch).unwrap().devices.get_mut(&dev).unwrap();
        d.battery = battery;
        let index = d.index(battery.kind().unwrap().feature());
        self.inject(ch, hidpp::request(dev, index, 0, 0, &battery.bytes()));
    }

    pub fn inject(&mut self, ch: u32, r: Report) {
        let now = self.now();
        self.queue.push_back((now, Input::Report(ch, r)));
    }

    fn advance(&mut self, d: Duration) {
        if self.real_time {
            std::thread::sleep(d);
        } else {
            self.elapsed += d;
        }
    }
}

#[cfg(test)]
impl Sim {
    pub fn unpair(&mut self, ch: u32, dev: u8) {
        self.channels.get_mut(&ch).unwrap().devices.remove(&dev);
    }

    pub fn unplug(&mut self, ch: u32) {
        self.channels.remove(&ch);
        let now = self.now();
        self.queue.push_back((now, Input::Lost(ch)));
    }

    pub fn index_of(&self, ch: u32, dev: u8, feature: u16) -> u8 {
        self.channels[&ch].devices[&dev].index(feature)
    }
}

impl Bus for Sim {
    fn sync(&mut self) {
        self.channels.values_mut().for_each(|c| c.open = true);
    }

    fn channels(&self) -> Vec<(u32, Kind)> {
        self.channels.iter().filter(|(_, c)| c.open).map(|(&id, c)| (id, c.kind)).collect()
    }

    fn path(&self, ch: u32) -> String {
        format!("sim{ch}")
    }

    fn write(&mut self, ch: u32, r: &Report) -> bool {
        self.writes += 1;
        let Some(c) = self.channels.get(&ch) else { return false };
        // Une place vide ou un appareil endormi ne répond pas, comme sous Windows
        if let Some(d) = c.devices.get(&r[1]).filter(|d| !d.asleep) {
            let answer = d.answer(r);
            let delay = Duration::from_millis(if r[1] == SELF { 8 } else { 10 });
            let at = self.now() + delay;
            self.queue.push_back((at, Input::Report(ch, answer)));
        }
        true
    }

    fn read(&mut self, timeout: Duration) -> Input {
        let deadline = self.now() + timeout;
        match self.queue.front() {
            Some(&(at, _)) if at <= deadline => {
                self.advance(at.saturating_duration_since(self.now()));
                self.queue.pop_front().unwrap().1
            }
            _ => {
                // En démonstration, petits pas pour rester attentif aux ordres
                let step = if self.real_time { timeout.min(Duration::from_millis(50)) } else { timeout };
                self.advance(step);
                Input::Idle
            }
        }
    }

    fn now(&self) -> Instant {
        if self.real_time { Instant::now() } else { self.now + self.elapsed }
    }

    fn clock(&self) -> u64 {
        if self.real_time {
            return std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        }
        1_800_000_000 + self.elapsed.as_secs()
    }
}
