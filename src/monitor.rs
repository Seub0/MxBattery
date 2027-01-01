//! Surveille les appareils Logitech : recherche, lecture de la batterie et écoute des
//! changements qu'ils signalent d'eux-mêmes. Tourne dans son propre fil d'exécution.

use crate::hidpp::{self, Answer, Battery, Params, Reading, Report, SELF};
use std::collections::{HashMap, VecDeque};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// Récepteur Bolt, Unifying ou Lightspeed : jusqu'à 6 appareils. Une souris branchée
    /// directement en USB se présente parfois de la même façon.
    Receiver,
    /// Appareil relié sans récepteur, en Bluetooth.
    Direct,
}

pub enum Input {
    Report(u32, Report),
    /// Récepteur débranché ou appareil Bluetooth déconnecté.
    Lost(u32),
    /// Rien reçu dans le délai, ou réveil demandé par `Control`.
    Idle,
}

/// Accès aux canaux HID++. Le vrai est dans `hid.rs`, les tests utilisent `sim.rs`.
pub trait Bus {
    /// Ouvre les canaux apparus depuis la dernière fois et ferme ceux qui ont disparu.
    fn sync(&mut self);
    fn channels(&self) -> Vec<(u32, Kind)>;
    /// Chemin du canal, stable tant que l'appareil reste sur le même port.
    fn path(&self, ch: u32) -> String;
    fn write(&mut self, ch: u32, r: &Report) -> bool;
    fn read(&mut self, timeout: Duration) -> Input;
    fn now(&self) -> Instant;
    /// Heure en secondes depuis 1970.
    fn clock(&self) -> u64;
}

/// Un appareil vu depuis le lancement.
#[derive(Clone, PartialEq, Debug)]
pub struct Device {
    pub id: String,
    pub name: Option<String>,
    /// Dernier état connu. Le niveau peut être plus ancien que le reste, voir `level_at`.
    pub reading: Reading,
    /// Faux si l'appareil ne répond plus (en veille ou éteint).
    pub online: bool,
    pub level_at: u64,
}

#[derive(Clone, Default)]
pub struct Snapshot {
    pub devices: Vec<Device>,
    /// Nombre de recherches complètes terminées. 0 : la première est encore en cours.
    pub scans: u32,
}

/// Ordres donnés au fil de surveillance. Après un ordre, il faut aussi le réveiller.
#[derive(Default)]
pub struct Control {
    pub refresh: AtomicBool,
    pub quit: AtomicBool,
}

enum Fail {
    Timeout,
    Refused,
}

/// Un emplacement de récepteur (ou un appareil direct) déjà identifié.
struct Slot {
    id: String,
    battery: Option<(Battery, u8)>,
}

const PING_WAIT: Duration = Duration::from_millis(2000);
const REPLY_WAIT: Duration = Duration::from_millis(1500);

pub struct Monitor<B: Bus> {
    pub bus: B,
    control: Arc<Control>,
    publish: Box<dyn FnMut(&Snapshot) + Send>,
    state: Snapshot,
    slots: HashMap<(u32, u8), Slot>,
    /// Trames reçues pendant qu'on attendait autre chose.
    backlog: VecDeque<(u32, Report)>,
    /// Appareils qui viennent de donner signe de vie, à lire à l'heure indiquée.
    probes: Vec<(u32, u8, Instant)>,
    /// Pas de nouvelle lecture spontanée avant cette heure.
    quiet_until: HashMap<(u32, u8), Instant>,
    sw: u8,
    pub log: Option<String>,
}

impl<B: Bus> Monitor<B> {
    pub fn new(bus: B, control: Arc<Control>, publish: Box<dyn FnMut(&Snapshot) + Send>) -> Self {
        Monitor {
            bus,
            control,
            publish,
            state: Snapshot::default(),
            slots: HashMap::new(),
            backlog: VecDeque::new(),
            probes: Vec::new(),
            quiet_until: HashMap::new(),
            sw: 0,
            log: None,
        }
    }

    pub fn devices(&self) -> &[Device] {
        &self.state.devices
    }

    pub fn run(&mut self) {
        self.scan();
        while !self.quitting() {
            self.step(Duration::from_secs(3600));
        }
    }

    /// Un tour de boucle : un ordre, une lecture en attente ou une trame reçue.
    pub fn step(&mut self, max_wait: Duration) {
        if self.control.refresh.swap(false, Ordering::AcqRel) {
            return self.scan();
        }
        let now = self.bus.now();
        if let Some(i) = self.probes.iter().position(|p| p.2 <= now) {
            let (ch, dev, _) = self.probes.swap_remove(i);
            let found = self.query(ch, dev, None).is_some();
            let pause = Duration::from_secs(if found { 10 } else { 60 });
            self.quiet_until.insert((ch, dev), self.bus.now() + pause);
            if found {
                self.publish();
            }
            return;
        }
        let next = self.probes.iter().map(|p| p.2).min();
        let deadline = next.unwrap_or(now + max_wait).min(now + max_wait);
        if let Some((ch, r)) = self.next(deadline) {
            self.event(ch, &r);
        }
    }

    fn quitting(&self) -> bool {
        self.control.quit.load(Ordering::Acquire)
    }

    fn publish(&mut self) {
        (self.publish)(&self.state);
    }

    fn note(&mut self, arrow: &str, r: &[u8]) {
        if let Some(log) = &mut self.log {
            let _ = write!(log, "{arrow}");
            for b in r {
                let _ = write!(log, " {b:02X}");
            }
            log.push_str("\r\n");
        }
    }

    /// Chaque demande a son propre numéro (1 à 15) : une réponse tardive à une demande
    /// précédente se reconnaît et n'est pas prise pour la bonne.
    fn next_sw(&mut self) -> u8 {
        self.sw = self.sw % 15 + 1;
        self.sw
    }

    fn send(&mut self, ch: u32, r: &Report) -> bool {
        self.note("->", &r[..8]);
        self.bus.write(ch, r)
    }

    /// Prochaine trame HID++ venue du système, ou `None` à l'échéance (ou sur ordre).
    fn receive(&mut self, deadline: Instant) -> Option<(u32, Report)> {
        let left = deadline.saturating_duration_since(self.bus.now());
        if left.is_zero() {
            return None;
        }
        match self.bus.read(left) {
            Input::Report(ch, mut r) => {
                self.note("<-", &r[..10]);
                if r[1] == 0x00 {
                    r[1] = SELF; // certains appareils sans récepteur répondent avec l'index 0
                }
                Some((ch, r))
            }
            Input::Lost(ch) => {
                self.lost(ch);
                None
            }
            Input::Idle => None,
        }
    }

    /// Comme `receive`, en commençant par les trames mises de côté.
    fn next(&mut self, deadline: Instant) -> Option<(u32, Report)> {
        self.backlog.pop_front().or_else(|| self.receive(deadline))
    }

    fn lost(&mut self, ch: u32) {
        let gone: Vec<String> = self.slots.iter().filter(|(k, _)| k.0 == ch).map(|(_, s)| s.id.clone()).collect();
        self.slots.retain(|k, _| k.0 != ch);
        self.probes.retain(|p| p.0 != ch);
        self.backlog.retain(|b| b.0 != ch);
        let mut changed = false;
        for d in &mut self.state.devices {
            // L'appareil peut déjà répondre ailleurs, par exemple passé du récepteur au Bluetooth
            let elsewhere = self.slots.values().any(|s| s.id == d.id);
            if d.online && gone.contains(&d.id) && !elsewhere {
                d.online = false;
                changed = true;
            }
        }
        if changed {
            self.publish();
        }
    }

    fn request(&mut self, ch: u32, dev: u8, feature: u8, function: u8, args: &[u8]) -> Result<Params, Fail> {
        let sw = self.next_sw();
        let req = hidpp::request(dev, feature, function, sw, args);
        if !self.send(ch, &req) {
            return Err(Fail::Timeout);
        }
        let deadline = self.bus.now() + REPLY_WAIT;
        while self.bus.now() < deadline && !self.quitting() && self.bus.channels().iter().any(|c| c.0 == ch) {
            let Some((from, r)) = self.receive(deadline) else { continue };
            match hidpp::answer_to(&req, &r).filter(|_| from == ch) {
                Some(Answer::Ok) => return Ok(hidpp::params(&r)),
                Some(Answer::Error) => return Err(Fail::Refused),
                None if self.backlog.len() < 256 => self.backlog.push_back((from, r)),
                None => {}
            }
        }
        self.note("   (no reply)", &[]);
        Err(Fail::Timeout)
    }

    /// Numéro attribué par l'appareil à une fonctionnalité, 0 s'il ne l'a pas.
    fn feature_index(&mut self, ch: u32, dev: u8, feature: u16) -> Result<u8, Fail> {
        let args = feature.to_be_bytes();
        match self.request(ch, dev, hidpp::ROOT, 0, &args).or_else(|e| match e {
            Fail::Timeout => self.request(ch, dev, hidpp::ROOT, 0, &args),
            refused => Err(refused),
        }) {
            Ok(p) => Ok(p[0]),
            Err(Fail::Refused) => Ok(0),
            Err(timeout) => Err(timeout),
        }
    }

    fn read_id(&mut self, ch: u32, dev: u8) -> Result<Option<String>, Fail> {
        match self.feature_index(ch, dev, hidpp::FEATURE_INFO)? {
            0 => Ok(None),
            i => match self.request(ch, dev, i, 0, &[]) {
                Ok(p) => Ok(hidpp::device_id(&p)),
                Err(Fail::Refused) => Ok(None),
                Err(timeout) => Err(timeout),
            },
        }
    }

    fn read_name(&mut self, ch: u32, dev: u8) -> Result<Option<String>, Fail> {
        let index = self.feature_index(ch, dev, hidpp::FEATURE_NAME)?;
        if index == 0 {
            return Ok(None);
        }
        let len = self.request(ch, dev, index, 0, &[])?[0] as usize;
        let mut name = Vec::new();
        while name.len() < len {
            let part = self.request(ch, dev, index, 1, &[name.len() as u8])?;
            let end = part.iter().position(|&b| b == 0).unwrap_or(16).min(len - name.len());
            name.extend_from_slice(&part[..end]);
            if end < 16 {
                break;
            }
        }
        let name = String::from_utf8_lossy(&name).trim().to_string();
        Ok((!name.is_empty()).then_some(name))
    }

    fn find_battery(&mut self, ch: u32, dev: u8, unified: Option<u8>) -> Result<Option<(Battery, u8)>, Fail> {
        for kind in Battery::ALL {
            let index = match unified {
                Some(i) if kind == Battery::Unified => i,
                _ => self.feature_index(ch, dev, kind.feature())?,
            };
            if index != 0 {
                return Ok(Some((kind, index)));
            }
        }
        Ok(None)
    }

    /// Identifie un appareil et lit sa batterie. `unified` : numéro de la fonctionnalité 0x1004,
    /// si on le connaît déjà. Renvoie son identifiant s'il a répondu et s'il a une batterie.
    fn query(&mut self, ch: u32, dev: u8, unified: Option<u8>) -> Option<String> {
        // L'identité est relue à chaque fois : un autre appareil a pu prendre la même place
        let strong = self.read_id(ch, dev).ok()?;
        let known = strong.as_ref().and_then(|id| {
            let slot = self.slots.get(&(ch, dev)).filter(|s| s.id == *id)?;
            let name = self.state.devices.iter().find(|d| d.id == *id).and_then(|d| d.name.clone());
            Some((slot.battery, name))
        });
        let (battery, mut name) = match known {
            Some(k) => k,
            None => (self.find_battery(ch, dev, unified).ok()?, None),
        };
        if battery.is_some() && name.is_none() {
            name = self.read_name(ch, dev).unwrap_or(None);
        }
        let id = strong.unwrap_or_else(|| weak_id(&self.bus.path(ch), dev, name.as_deref()));
        self.slots.insert((ch, dev), Slot { id: id.clone(), battery });
        let (kind, index) = battery?;
        // Une réponse manquante n'est pas remplacée par une supposition
        let p = self.request(ch, dev, index, kind.read_function(), &[]).ok()?;
        self.update(&id, name, kind.decode(&p));
        Some(id)
    }

    fn update(&mut self, id: &str, name: Option<String>, reading: Reading) {
        let now = self.bus.clock();
        // Sans niveau ni charge, l'appareil ne dit rien d'utile : on garde l'ancien niveau, en gris
        let online = reading.percent.is_some() || reading.charging;
        let devices = &mut self.state.devices;
        let d = match devices.iter().position(|d| d.id == id) {
            Some(i) => &mut devices[i],
            None => {
                devices.push(Device { id: id.into(), name: None, reading, online, level_at: now });
                devices.last_mut().unwrap()
            }
        };
        if name.is_some() {
            d.name = name;
        }
        let old = d.reading;
        d.online = online;
        d.reading = reading;
        if reading.percent.is_some() {
            d.level_at = now;
        } else {
            (d.reading.percent, d.reading.estimated) = (old.percent, old.estimated);
        }
    }

    /// Trame que personne n'attendait : changement de batterie signalé par l'appareil, ou simple
    /// signe de vie d'un appareil qu'on croyait endormi.
    fn event(&mut self, ch: u32, r: &Report) {
        let key = (ch, r[1]);
        match self.slots.get(&key) {
            Some(Slot { battery: None, .. }) => return,
            Some(Slot { id, battery: Some((kind, index)) }) => {
                let (id, kind, index) = (id.clone(), *kind, *index);
                // Fonction 0 et logiciel 0 : un événement, pas la réponse à un autre programme
                if r[2] == index && r[3] == 0 {
                    self.update(&id, None, kind.decode(&r[4..]));
                    return self.publish();
                }
                if self.state.devices.iter().any(|d| d.id == id && d.online) {
                    return;
                }
            }
            // Le récepteur lui-même parle à un autre logiciel
            None if r[1] == SELF => return,
            None => {}
        }
        let now = self.bus.now();
        let quiet = self.quiet_until.get(&key).is_some_and(|&t| now < t);
        if !quiet && !self.probes.iter().any(|p| (p.0, p.1) == key) {
            self.probes.push((ch, r[1], now + Duration::from_millis(300)));
        }
    }

    /// Recherche complète. Toutes les places de tous les récepteurs sont interrogées d'un coup :
    /// sous Windows une place vide ne répond jamais, on n'attend donc qu'une seule fois.
    pub fn scan(&mut self) {
        self.bus.sync();
        let channels = self.bus.channels();
        self.slots.retain(|k, _| channels.iter().any(|c| c.0 == k.0));
        self.probes.clear();
        self.quiet_until.clear();

        let mut waiting: Vec<(u32, Report)> = Vec::new();
        for (ch, kind) in channels {
            let devs: &[u8] = match kind {
                Kind::Receiver => &[1, 2, 3, 4, 5, 6, SELF],
                Kind::Direct => &[SELF],
            };
            for &dev in devs {
                let sw = self.next_sw();
                let ping = hidpp::request(dev, hidpp::ROOT, 0, sw, &Battery::Unified.feature().to_be_bytes());
                if self.send(ch, &ping) {
                    waiting.push((ch, ping));
                }
            }
        }

        let deadline = self.bus.now() + PING_WAIT;
        let mut alive: Vec<String> = Vec::new();
        while !waiting.is_empty() && !self.quitting() {
            let Some((ch, r)) = self.next(deadline) else {
                if self.bus.now() >= deadline && self.backlog.is_empty() {
                    break;
                }
                let open = self.bus.channels();
                waiting.retain(|w| open.iter().any(|c| c.0 == w.0));
                continue;
            };
            let answer = waiting.iter().enumerate().find_map(|(i, w)| {
                hidpp::answer_to(&w.1, &r).filter(|_| w.0 == ch).map(|a| (i, a))
            });
            let Some((i, answer)) = answer else {
                self.event(ch, &r);
                continue;
            };
            waiting.swap_remove(i);
            if r[1] == SELF {
                waiting.retain(|w| w.0 != ch); // appareil branché en direct : pas d'autre place à attendre
            }
            let unified = (answer == Answer::Ok).then_some(r[4]);
            if let Some(id) = self.query(ch, r[1], unified) {
                alive.push(id);
                self.publish(); // affiché tout de suite, sans attendre les places vides
            }
        }
        if self.quitting() {
            return;
        }
        for d in &mut self.state.devices {
            d.online &= alive.contains(&d.id);
        }
        self.state.scans += 1;
        self.publish();
    }
}

/// Identifiant de secours pour un appareil qui ne donne pas le sien : lié à sa place et à son nom.
fn weak_id(path: &str, dev: u8, name: Option<&str>) -> String {
    let text = format!("{path}#{dev}#{}", name.unwrap_or_default());
    let hash = text.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    format!("x{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::{Sim, SimBattery, SimDevice};
    use std::sync::Mutex;

    type Seen = Arc<Mutex<Vec<Snapshot>>>;

    fn start(sim: Sim) -> (Monitor<Sim>, Arc<Control>, Seen) {
        let control = Arc::new(Control::default());
        let seen = Seen::default();
        let sink = seen.clone();
        let m = Monitor::new(sim, control.clone(), Box::new(move |s| sink.lock().unwrap().push(s.clone())));
        (m, control, seen)
    }

    fn mouse(unit: u8, percent: u8) -> SimDevice {
        SimDevice::new("MX Master 3S", unit, SimBattery::Unified { percent, status: 0 })
    }

    fn summary(m: &Monitor<Sim>) -> Vec<(String, Option<u8>, bool, bool)> {
        m.devices()
            .iter()
            .map(|d| (d.name.clone().unwrap_or_default(), d.reading.percent, d.reading.charging, d.online))
            .collect()
    }

    /// Fait avancer la surveillance de `secs` secondes simulées.
    fn wait(m: &mut Monitor<Sim>, secs: u64) {
        let end = m.bus.now() + Duration::from_secs(secs);
        while m.bus.now() < end {
            let left = end - m.bus.now();
            m.step(left);
        }
    }

    #[test]
    fn finds_all_devices_on_receivers_and_bluetooth() {
        let mut sim = Sim::new();
        let bolt = sim.plug(Kind::Receiver);
        sim.pair(bolt, 1, mouse(1, 55));
        sim.pair(bolt, 3, SimDevice::new("MX Keys for Business keyboard", 2, SimBattery::Unified { percent: 80, status: 1 }));
        let lightspeed = sim.plug(Kind::Receiver);
        sim.pair(lightspeed, 1, SimDevice::new("G502 LIGHTSPEED", 3, SimBattery::Voltage { mv: 3820, flags: 0 }));
        let bt = sim.plug(Kind::Direct);
        sim.pair(bt, SELF, SimDevice::new("MX Anywhere 2", 4, SimBattery::Status { percent: 50, status: 0 }));
        let (mut m, _, seen) = start(sim);
        let t0 = m.bus.now();
        m.scan();
        let mut s = summary(&m);
        s.sort();
        assert_eq!(s, [
            ("G502 LIGHTSPEED".into(), Some(50), false, true),
            ("MX Anywhere 2".into(), Some(50), false, true),
            ("MX Keys for Business keyboard".into(), Some(80), true, true), // nom en plusieurs morceaux
            ("MX Master 3S".into(), Some(55), false, true),
        ]);
        // Deux récepteurs, une seule attente ; premier résultat bien avant la fin
        assert!(m.bus.now() - t0 < Duration::from_millis(2500));
        let seen = seen.lock().unwrap();
        assert_eq!((seen[0].devices.len(), seen[0].scans), (1, 0));
        assert_eq!(seen.last().unwrap().scans, 1);
    }

    #[test]
    fn battery_events_are_instant() {
        let mut sim = Sim::new();
        let bolt = sim.plug(Kind::Receiver);
        sim.pair(bolt, 1, mouse(1, 55));
        let (mut m, _, seen) = start(sim);
        m.scan();
        let (writes, count) = (m.bus.writes, seen.lock().unwrap().len());
        m.bus.battery(bolt, 1, SimBattery::Unified { percent: 55, status: 1 }); // câble branché
        m.step(Duration::from_secs(1));
        assert_eq!(summary(&m), [("MX Master 3S".into(), Some(55), true, true)]);
        assert_eq!(m.bus.writes, writes, "aucune demande envoyée");
        assert_eq!(seen.lock().unwrap().len(), count + 1);
    }

    #[test]
    fn replies_to_other_programs_are_ignored() {
        let mut sim = Sim::new();
        let bolt = sim.plug(Kind::Receiver);
        sim.pair(bolt, 1, mouse(1, 55));
        let (mut m, _, _) = start(sim);
        m.scan();
        let index = m.bus.index_of(bolt, 1, 0x1004);
        let mut r = hidpp::request(1, index, 0, 9, &[15, 3, 0]); // capacités lues par Logi Options+
        m.bus.inject(bolt, r);
        m.step(Duration::from_secs(1));
        assert_eq!(m.devices()[0].reading.percent, Some(55));
        r[3] = 0; // le même contenu en événement serait pris en compte
        m.bus.inject(bolt, r);
        m.step(Duration::from_secs(1));
        assert_eq!(m.devices()[0].reading.percent, Some(15));
    }

    #[test]
    fn sleeping_device_keeps_its_level_and_wakes_at_once() {
        let mut sim = Sim::new();
        let bolt = sim.plug(Kind::Receiver);
        sim.pair(bolt, 2, mouse(1, 42));
        let (mut m, control, _) = start(sim);
        m.scan();
        m.bus.sleep(bolt, 2, true);
        control.refresh.store(true, Ordering::Release);
        m.step(Duration::from_secs(1));
        assert_eq!(summary(&m), [("MX Master 3S".into(), Some(42), false, false)]);
        m.bus.sleep(bolt, 2, false);
        m.bus.inject(bolt, hidpp::request(2, 0x0B, 0, 0, &[1])); // n'importe quel signe de vie
        wait(&mut m, 2);
        assert!(m.devices()[0].online);
    }

    #[test]
    fn replaced_device_is_not_confused_with_the_old_one() {
        let mut sim = Sim::new();
        let bolt = sim.plug(Kind::Receiver);
        sim.pair(bolt, 1, mouse(1, 42));
        let (mut m, _, _) = start(sim);
        m.scan();
        // Même place, autre appareil, autres numéros de fonctionnalités
        m.bus.pair(bolt, 1, SimDevice::new("MX Ergo", 9, SimBattery::Status { percent: 90, status: 0 }).shifted(4));
        m.scan();
        assert_eq!(summary(&m), [
            ("MX Master 3S".into(), Some(42), false, false),
            ("MX Ergo".into(), Some(90), false, true),
        ]);
    }

    #[test]
    fn same_device_through_another_link_keeps_its_identity() {
        let mut sim = Sim::new();
        let bolt = sim.plug(Kind::Receiver);
        sim.pair(bolt, 1, mouse(7, 42));
        let (mut m, _, _) = start(sim);
        m.scan();
        m.bus.unpair(bolt, 1);
        let bt = m.bus.plug(Kind::Direct);
        m.bus.pair(bt, SELF, mouse(7, 41));
        m.scan();
        assert_eq!(summary(&m), [("MX Master 3S".into(), Some(41), false, true)]);
    }

    #[test]
    fn old_model_keeps_its_level_while_charging() {
        let mut sim = Sim::new();
        let bolt = sim.plug(Kind::Receiver);
        sim.pair(bolt, 1, SimDevice::new("MX Master", 1, SimBattery::Status { percent: 30, status: 0 }));
        let (mut m, _, _) = start(sim);
        m.scan();
        let at = m.devices()[0].level_at;
        wait(&mut m, 60);
        m.bus.battery(bolt, 1, SimBattery::Status { percent: 0, status: 4 });
        m.step(Duration::from_secs(1));
        assert_eq!(summary(&m), [("MX Master".into(), Some(30), true, true)]);
        assert_eq!(m.devices()[0].level_at, at);
    }

    #[test]
    fn unplugged_receiver_is_noticed_at_once() {
        let mut sim = Sim::new();
        let bolt = sim.plug(Kind::Receiver);
        sim.pair(bolt, 1, mouse(1, 42));
        let (mut m, _, _) = start(sim);
        m.scan();
        m.bus.unplug(bolt);
        m.step(Duration::from_secs(1));
        assert_eq!(summary(&m), [("MX Master 3S".into(), Some(42), false, false)]);
        m.scan();
        assert!(!m.devices()[0].online);
    }

    #[test]
    fn wired_mouse_answering_with_index_zero() {
        let mut sim = Sim::new();
        let usb = sim.plug(Kind::Receiver);
        let mut dev = SimDevice::new("G PRO", 5, SimBattery::Voltage { mv: 4000, flags: 0x80 });
        dev.answers_as_zero = true;
        sim.pair(usb, SELF, dev);
        let (mut m, _, _) = start(sim);
        m.scan();
        assert_eq!(summary(&m), [("G PRO".into(), Some(80), true, true)]);
    }

    #[test]
    fn device_without_id_or_battery() {
        let mut sim = Sim::new();
        let bolt = sim.plug(Kind::Receiver);
        let mut anonymous = mouse(0, 70);
        anonymous.name = String::new();
        sim.pair(bolt, 1, anonymous);
        sim.pair(bolt, 2, SimDevice::new("Filaire", 6, SimBattery::None));
        let (mut m, _, _) = start(sim);
        m.scan();
        m.scan();
        assert_eq!(m.devices().len(), 1);
        assert!(m.devices()[0].id.starts_with('x') && m.devices()[0].name.is_none());
        // Un appareil sans batterie qui bavarde ne déclenche pas de lectures en boucle
        let writes = m.bus.writes;
        for _ in 0..20 {
            m.bus.inject(bolt, hidpp::request(2, 3, 0, 0, &[]));
            m.step(Duration::from_secs(1));
        }
        wait(&mut m, 5);
        assert_eq!(m.bus.writes, writes);
    }

    #[test]
    fn silent_chatter_is_throttled() {
        let mut sim = Sim::new();
        let bolt = sim.plug(Kind::Receiver);
        sim.pair(bolt, 1, mouse(1, 42));
        m_scan_asleep(&mut sim, bolt);
        let (mut m, _, _) = start(sim);
        m.scan();
        let writes = m.bus.writes;
        for _ in 0..30 {
            m.bus.inject(bolt, hidpp::request(1, 3, 0, 0, &[]));
            wait(&mut m, 1);
        }
        assert!(m.bus.writes - writes <= 2, "{} demandes", m.bus.writes - writes);
    }

    fn m_scan_asleep(sim: &mut Sim, ch: u32) {
        sim.sleep(ch, 1, true);
    }

    #[test]
    fn quits_quickly() {
        let mut sim = Sim::new();
        sim.plug(Kind::Receiver);
        let (mut m, control, _) = start(sim);
        control.quit.store(true, Ordering::Release);
        let t0 = m.bus.now();
        m.run();
        assert!(m.bus.now() - t0 < Duration::from_millis(100));
    }
}
