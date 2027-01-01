//! Protocole Logitech HID++ 2.0 : format des trames et décodage de la batterie.
//! Aucun appel système ici, tout est testable sans matériel.

/// Trame longue HID++ : identifiant 0x11, appareil, fonctionnalité, fonction + logiciel, 16 octets.
pub const LEN: usize = 20;
pub type Report = [u8; LEN];
pub type Params = [u8; 16];

pub const REPORT_LONG: u8 = 0x11;
/// Index de l'appareil lui-même quand il n'y a pas de récepteur (Bluetooth ou câble).
pub const SELF: u8 = 0xFF;

pub const ROOT: u8 = 0x00;
pub const FEATURE_INFO: u16 = 0x0003;
pub const FEATURE_NAME: u16 = 0x0005;

pub fn request(dev: u8, feature: u8, function: u8, sw: u8, args: &[u8]) -> Report {
    let mut r = [0u8; LEN];
    r[0] = REPORT_LONG;
    r[1] = dev;
    r[2] = feature;
    r[3] = function << 4 | sw;
    let n = args.len().min(16);
    r[4..4 + n].copy_from_slice(&args[..n]);
    r
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Answer {
    Ok,
    /// L'appareil a répondu par une erreur : il est là, mais refuse la demande.
    Error,
}

/// Dit si `r` répond à la demande `req`.
pub fn answer_to(req: &Report, r: &Report) -> Option<Answer> {
    if r[1] != req[1] {
        None
    } else if r[2] == req[2] && r[3] == req[3] {
        Some(Answer::Ok)
    } else if r[2] == 0xFF && r[3] == req[2] && r[4] == req[3] {
        Some(Answer::Error)
    } else {
        None
    }
}

pub fn params(r: &Report) -> Params {
    let mut p = [0u8; 16];
    p.copy_from_slice(&r[4..]);
    p
}

/// Ce que l'appareil dit de sa batterie.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Reading {
    /// `None` : niveau inconnu.
    pub percent: Option<u8>,
    pub charging: bool,
    pub full: bool,
    /// Pourcentage déduit de la tension, donc approximatif.
    pub estimated: bool,
}

/// Les trois façons dont un appareil Logitech annonce sa batterie.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Battery {
    /// 0x1004, modèles récents (MX Master 3 / 3S, MX Keys...).
    Unified,
    /// 0x1000, modèles plus anciens (MX Master, MX Anywhere 2...).
    Status,
    /// 0x1001, souris de jeu Logitech G : seulement une tension en millivolts.
    Voltage,
}

impl Battery {
    pub const ALL: [Battery; 3] = [Battery::Unified, Battery::Status, Battery::Voltage];

    pub fn feature(self) -> u16 {
        match self {
            Battery::Unified => 0x1004,
            Battery::Status => 0x1000,
            Battery::Voltage => 0x1001,
        }
    }

    /// Numéro de la fonction qui lit l'état.
    pub fn read_function(self) -> u8 {
        match self {
            Battery::Unified => 1,
            Battery::Status | Battery::Voltage => 0,
        }
    }

    /// Décode une réponse, ou un événement : les deux ont le même contenu.
    pub fn decode(self, p: &[u8]) -> Reading {
        match self {
            Battery::Unified => {
                // Certains appareils n'annoncent qu'un palier, pas de pourcentage
                let percent = match (p[0], p[1]) {
                    (n @ 1.., _) => Some(n.min(100)),
                    (_, l) if l & 8 != 0 => Some(100),
                    (_, l) if l & 4 != 0 => Some(60),
                    (_, l) if l & 2 != 0 => Some(20),
                    (_, l) if l & 1 != 0 => Some(5),
                    _ => None,
                };
                Reading { percent, charging: matches!(p[2], 1 | 2), full: p[2] == 3, estimated: false }
            }
            Battery::Status => {
                // 1 = charge, 2 = fin de charge, 3 = pleine, 4 = charge lente.
                // Pendant la charge, ces appareils envoient 0 : niveau inconnu, pas batterie vide.
                let full = p[2] == 3;
                let percent = match p[0] {
                    _ if full => Some(100),
                    0 => None,
                    n => Some(n.min(100)),
                };
                Reading { percent, charging: matches!(p[2], 1 | 2 | 4), full, estimated: false }
            }
            Battery::Voltage => {
                let mv = u16::from_be_bytes([p[0], p[1]]);
                let plugged = p[2] & 0x80 != 0;
                let full = plugged && p[2] & 7 == 1;
                let percent = match mv {
                    _ if full => Some(100),
                    0 => None,
                    mv => Some(percent_from_voltage(mv)),
                };
                Reading { percent, charging: plugged && p[2] & 7 == 0, full, estimated: !full }
            }
        }
    }
}

/// Courbe de décharge typique d'une cellule lithium-polymère 3,7 V, interpolée entre les points.
/// C'est une estimation : la tension dépend aussi de l'âge de la batterie et de la température.
fn percent_from_voltage(mv: u16) -> u8 {
    const CURVE: [(u16, u8); 13] = [
        (4180, 100), (4080, 90), (4000, 80), (3930, 70), (3870, 60), (3820, 50), (3790, 40),
        (3760, 30), (3720, 20), (3680, 10), (3620, 5), (3560, 2), (3500, 0),
    ];
    if mv >= CURVE[0].0 {
        return 100;
    }
    for w in CURVE.windows(2) {
        let ((hi, p_hi), (lo, p_lo)) = (w[0], w[1]);
        if mv >= lo {
            let (span, above) = ((hi - lo) as u32, (mv - lo) as u32);
            return p_lo + (((p_hi - p_lo) as u32 * above + span / 2) / span) as u8;
        }
    }
    0
}

/// Identifiant propre à l'appareil (modèle + numéro d'unité), le même sur tous ses récepteurs et
/// en Bluetooth. `None` si l'appareil ne le donne pas.
pub fn device_id(p: &Params) -> Option<String> {
    let (unit, model) = (&p[1..5], &p[7..13]);
    if unit.iter().all(|&b| b == 0) || unit.iter().all(|&b| b == 0xFF) {
        return None;
    }
    Some(model.iter().chain(unit).map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unified() {
        let d = |p: &[u8]| Battery::Unified.decode(p);
        assert_eq!(d(&[55, 4, 0]), Reading { percent: Some(55), ..Default::default() });
        assert_eq!(d(&[55, 4, 1]), Reading { percent: Some(55), charging: true, ..Default::default() });
        assert_eq!(d(&[55, 4, 2]).charging, true); // charge lente
        assert_eq!(d(&[100, 8, 3]), Reading { percent: Some(100), full: true, ..Default::default() });
        // Paliers seulement
        assert_eq!([8, 4, 2, 1, 0].map(|l| d(&[0, l, 0]).percent), [Some(100), Some(60), Some(20), Some(5), None]);
    }

    #[test]
    fn status() {
        let d = |p: &[u8]| Battery::Status.decode(p);
        assert_eq!(d(&[50, 20, 0]), Reading { percent: Some(50), ..Default::default() });
        for charging in [1, 2, 4] {
            assert_eq!(d(&[0, 0, charging]), Reading { percent: None, charging: true, ..Default::default() });
        }
        assert_eq!(d(&[0, 0, 3]), Reading { percent: Some(100), full: true, ..Default::default() });
        assert_eq!(d(&[50, 0, 6]).charging, false); // erreur de température
    }

    #[test]
    fn voltage() {
        let d = |mv: u16, flags| Battery::Voltage.decode(&[(mv >> 8) as u8, mv as u8, flags]);
        assert_eq!(d(3820, 0), Reading { percent: Some(50), estimated: true, ..Default::default() });
        assert_eq!(d(3845, 0).percent, Some(55));
        assert_eq!((d(4300, 0).percent, d(3000, 0).percent, d(0, 0).percent), (Some(100), Some(0), None));
        assert!(d(3900, 0x80).charging && !d(3900, 0x82).charging && !d(3900, 0).charging);
        assert_eq!(d(4100, 0x81), Reading { percent: Some(100), full: true, ..Default::default() });
        // Jamais plus de pourcentage avec moins de tension
        let all: Vec<u8> = (3400..4300).map(percent_from_voltage).collect();
        assert!(all.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn answers() {
        let req = request(2, 5, 1, 7, &[9]);
        assert_eq!(&req[..5], &[0x11, 2, 5, 0x17, 9]);
        let mut r = req;
        assert_eq!(answer_to(&req, &r), Some(Answer::Ok));
        r[3] = 0x18; // réponse à un autre logiciel
        assert_eq!(answer_to(&req, &r), None);
        r[2..5].copy_from_slice(&[0xFF, 5, 0x17]);
        assert_eq!(answer_to(&req, &r), Some(Answer::Error));
        r[1] = 3; // autre appareil
        assert_eq!(answer_to(&req, &r), None);
    }

    #[test]
    fn ids() {
        let mut p = [0u8; 16];
        assert_eq!(device_id(&p), None);
        p[1..5].copy_from_slice(&[1, 2, 3, 4]);
        p[7..13].copy_from_slice(&[0xB0, 0x34, 0, 0, 0, 0]);
        assert_eq!(device_id(&p).as_deref(), Some("b0340000000001020304"));
    }
}
