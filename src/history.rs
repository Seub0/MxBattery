//! Petit historique des niveaux, et estimation de l'autonomie restante.

use std::collections::HashMap;
use std::time::Duration;

/// Une période pendant laquelle le niveau n'a pas bougé. Heures en secondes depuis 1970.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Span {
    percent: u8,
    charging: bool,
    first: u64,
    last: u64,
}

const DAY: u64 = 86_400;
const KEEP: u64 = 60 * DAY;
const KEEP_SPANS: usize = 400;
/// Une hausse plus faible que ça n'est pas une recharge, seulement l'imprécision de la mesure.
const NOISE: u8 = 4;

#[derive(Default)]
pub struct History {
    devices: HashMap<String, Vec<Span>>,
    /// Vrai si un nouveau niveau n'est pas encore enregistré sur le disque.
    pub changed: bool,
}

impl History {
    /// Ajoute une lecture. `level` : niveau mesuré à l'instant `now`.
    pub fn record(&mut self, id: &str, level: u8, charging: bool, now: u64) {
        let spans = self.devices.entry(id.to_string()).or_default();
        if let Some(s) = spans.last_mut() {
            if now < s.last {
                // L'horloge a reculé : ce qui précède n'est plus comparable
                spans.clear();
            } else if s.charging == charging {
                let noise = !charging && level > s.percent && level - s.percent <= NOISE;
                if level == s.percent || charging || noise {
                    s.last = now;
                    return;
                }
            }
        }
        spans.push(Span { percent: level, charging, first: now, last: now });
        spans.retain(|s| s.last + KEEP >= now);
        if spans.len() > KEEP_SPANS {
            spans.drain(..spans.len() - KEEP_SPANS);
        }
        self.changed = true;
    }

    /// Autonomie restante, ou `None` tant que la baisse observée est trop faible pour le dire.
    ///
    /// Le temps se mesure entre deux changements de niveau, nuits et jours sans usage compris,
    /// en remontant jusqu'à avoir vu 20 % de baisse. Un changement survenu PC éteint est placé
    /// au milieu de l'absence.
    pub fn remaining(&self, id: &str, percent: u8) -> Option<Duration> {
        let spans = self.devices.get(id)?;
        if spans.last()?.charging {
            return None;
        }
        let (mut drop, mut time) = (0u64, 0u64);
        let mut end = spans.len();
        let mut current = true;
        while end > 0 && drop < 20 {
            // Une décharge : niveaux qui ne font que baisser, sans charge
            let mut start = end - 1;
            if !spans[start].charging {
                while start > 0 && !spans[start - 1].charging && spans[start - 1].percent > spans[start].percent {
                    start -= 1;
                }
                let run = &spans[start..end];
                // Le premier niveau ne compte pas : on ne sait pas depuis quand il durait
                if run.len() >= 3 {
                    let edge = |i: usize| (run[i - 1].last + run[i].first) / 2;
                    let steps = run.len() as u64 - 2;
                    let mut d = (run[1].percent - run[run.len() - 1].percent) as u64;
                    let mut t = edge(run.len() - 1) - edge(1);
                    if current {
                        // Niveau actuel qui dure plus longtemps que les précédents : ça ralentit
                        let open = run[run.len() - 1].last - edge(run.len() - 1);
                        t += open.saturating_sub(t / steps);
                    } else if d > 20 - drop {
                        // Une ancienne décharge complète la récente, elle ne la noie pas
                        (t, d) = (t * (20 - drop) / d, 20 - drop);
                    }
                    drop += d;
                    time += t;
                }
                current = false;
            }
            end = start;
        }
        if drop < 3 || time < DAY / 4 {
            return None;
        }
        Some(Duration::from_secs(percent as u64 * time / drop))
    }

    pub fn load(text: &str) -> Self {
        let mut h = History::default();
        for line in text.lines() {
            let f: Vec<&str> = line.split(';').collect();
            if let [id, kind, percent, first, last] = f[..] {
                if let (Ok(percent), Ok(first), Ok(last)) = (percent.parse(), first.parse(), last.parse()) {
                    if percent <= 100 && first <= last {
                        let span = Span { percent, charging: kind == "C", first, last };
                        let spans = h.devices.entry(id.to_string()).or_default();
                        if spans.last().is_none_or(|s| s.last <= first) {
                            spans.push(span);
                        }
                    }
                }
            }
        }
        h
    }

    pub fn save(&self) -> String {
        let mut ids: Vec<_> = self.devices.keys().collect();
        ids.sort();
        let mut out = String::new();
        for id in ids {
            for s in &self.devices[id] {
                let kind = if s.charging { 'C' } else { 'D' };
                out += &format!("{id};{kind};{};{};{}\n", s.percent, s.first, s.last);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: u64 = 1_800_000_000;
    const HOUR: u64 = 3600;

    fn days(h: &History, percent: u8) -> Option<f64> {
        h.remaining("a", percent).map(|d| d.as_secs_f64() / DAY as f64)
    }

    /// Décharge régulière lue toutes les 5 minutes ; renvoie l'heure de fin.
    fn discharge(h: &mut History, mut t: u64, from: u8, to: u8, per_percent: u64, step: u8) -> u64 {
        let end = t + (from - to) as u64 * per_percent;
        let start = t;
        while t <= end {
            let exact = from as u64 - (t - start) / per_percent;
            h.record("a", (exact.div_ceil(step as u64) * step as u64) as u8, false, t);
            t += 300;
        }
        end
    }

    #[test]
    fn steady_discharge() {
        let mut h = History::default();
        assert_eq!(days(&h, 90), None);
        discharge(&mut h, T0, 90, 80, 17 * HOUR, 1);
        let d = days(&h, 80).unwrap();
        assert!((d - 80.0 * 17.0 / 24.0).abs() < 2.0, "{d}");
    }

    #[test]
    fn coarse_levels() {
        let mut h = History::default();
        discharge(&mut h, T0, 100, 80, 17 * HOUR, 5); // l'appareil ne compte que de 5 en 5
        let d = days(&h, 80).unwrap();
        assert!((d - 80.0 * 17.0 / 24.0).abs() < 4.0, "{d}");
    }

    #[test]
    fn says_nothing_too_early() {
        let mut h = History::default();
        discharge(&mut h, T0, 90, 88, 17 * HOUR, 1);
        assert_eq!(days(&h, 88), None);
        let mut h = History::default();
        discharge(&mut h, T0, 90, 80, 60, 1); // chute brutale en quelques minutes
        assert_eq!(days(&h, 80), None);
    }

    #[test]
    fn charging_separates_discharges() {
        let mut h = History::default();
        let t = discharge(&mut h, T0, 60, 40, 10 * HOUR, 1);
        h.record("a", 40, true, t + 300);
        assert_eq!(days(&h, 40), None, "pas d'autonomie pendant la charge");
        h.record("a", 100, true, t + 2 * HOUR);
        h.record("a", 100, false, t + 3 * HOUR);
        // Juste débranchée : on s'appuie sur la décharge précédente
        let d = days(&h, 100).unwrap();
        assert!((d - 100.0 * 10.0 / 24.0).abs() < 3.0, "{d}");
    }

    #[test]
    fn charged_while_the_pc_was_off() {
        let mut h = History::default();
        let t = discharge(&mut h, T0, 60, 40, 10 * HOUR, 1);
        discharge(&mut h, t + 20 * HOUR, 95, 75, 20 * HOUR, 1);
        let d = days(&h, 75).unwrap();
        assert!((d - 75.0 * 20.0 / 24.0).abs() < 6.0, "{d}"); // surtout la décharge récente
    }

    #[test]
    fn idle_mouse_lasts_longer() {
        let mut h = History::default();
        let t = discharge(&mut h, T0, 90, 80, 10 * HOUR, 1);
        let before = days(&h, 80).unwrap();
        h.record("a", 80, false, t + 10 * DAY);
        assert!(days(&h, 80).unwrap() > before * 1.5);
    }

    #[test]
    fn noise_is_not_a_charge() {
        let mut h = History::default();
        let mut t = T0;
        for p in (60..=90u8).rev() {
            for wobble in [0, 2, 0, 1] {
                h.record("a", p + wobble, false, t);
                t += 3 * HOUR;
            }
        }
        let d = days(&h, 60).unwrap();
        assert!((d - 60.0 * 12.0 / 24.0).abs() < 3.0, "{d}");
        assert!(h.devices["a"].len() <= 31);
    }

    #[test]
    fn file_round_trip_and_damage() {
        let mut h = History::default();
        discharge(&mut h, T0, 90, 80, HOUR, 1);
        h.record("b", 50, true, T0);
        let text = h.save();
        assert_eq!(History::load(&text).save(), text);
        assert_eq!(History::load(&format!("n'importe quoi\na;D;300;1;2\na;D;50;9;2\n{text};;;")).save(), text);
    }

    #[test]
    fn stays_small() {
        let mut h = History::default();
        for i in 0..5000u64 {
            h.record("a", if i % 2 == 0 { 90 } else { 50 }, false, T0 + i * HOUR);
        }
        assert!(h.devices["a"].len() <= KEEP_SPANS);
        h.record("a", 40, false, T0); // horloge remise en arrière
        assert_eq!(h.devices["a"].len(), 1);
    }
}
