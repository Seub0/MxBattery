//! Textes de l'interface : `Lang\*.ini`, à côté de l'exe. Le français et l'anglais sont aussi
//! dans l'exe : un fichier absent, incomplet ou mal traduit ne laisse jamais un texte vide.

use crate::win::{from_wide, reg};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows_sys::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};

/// Langues fournies : code et textes.
const BUILT_IN: [(&str, &str); 2] =
    [("fr", include_str!("../Lang/fr.ini")), ("en", include_str!("../Lang/en.ini"))];
const FALLBACK: &str = "en";

/// Empreinte des fichiers tels que MxBattery les a écrits.
const KEY: &str = r"Software\MxBattery\Lang";

pub struct Lang(HashMap<String, String>);

/// Un accès par texte : une faute dans une clé se voit à la compilation ou dans les tests.
macro_rules! texts {
    ($($name:ident: $key:literal;)*) => {
        impl Lang {
            $(pub fn $name(&self) -> &str { self.text($key) })*
            #[cfg(test)]
            const SIMPLE: &[&str] = &[$($key),*];
        }
    };
}

texts! {
    reading: "status.reading";
    no_device: "status.no_device";
    unnamed: "status.unnamed";
    asleep: "status.asleep";
    unreachable: "status.unreachable";
    charging: "status.charging";
    full: "status.full";
    refresh: "menu.refresh";
    devices: "menu.devices";
    theme: "menu.theme";
    light: "menu.light";
    dark: "menu.dark";
    language: "menu.language";
    automatic: "menu.automatic";
    autostart: "menu.autostart";
    exit: "menu.exit";
    low_title: "alerts.low_title";
    critical_title: "alerts.critical_title";
    not_saved_title: "alerts.not_saved_title";
    not_saved_text: "alerts.not_saved_text";
}

impl Lang {
    /// Charge une langue, ou celle de Windows si `code` est absent ou n'existe plus.
    pub fn load(code: Option<&str>) -> Lang {
        let codes: Vec<String> = available().into_iter().map(|l| l.0).collect();
        let code = code.filter(|c| codes.iter().any(|x| x == c)).map_or_else(|| choose(&codes, &windows_locale()), str::to_string);
        Lang::build(&code, read(&folder().join(format!("{code}.ini"))).as_deref())
    }

    /// Anglais d'abord, puis la langue fournie, puis ce que contient le fichier.
    fn build(code: &str, file: Option<&str>) -> Lang {
        let mut all: HashMap<String, String> = parse(built_in(FALLBACK).unwrap_or_default()).collect();
        all.extend(parse(built_in(code).unwrap_or_default()));
        for (key, value) in parse(file.unwrap_or_default()) {
            // Une valeur {0} oubliée par le traducteur cacherait une information : texte d'origine
            if all.get(&key).is_some_and(|known| holes(known) == holes(&value)) {
                all.insert(key, value);
            }
        }
        Lang(all)
    }

    fn text(&self, key: &str) -> &str {
        self.0.get(key).map_or("?", String::as_str)
    }

    /// Texte avec des valeurs à la place de {0} et {1}. Un nom d'appareil qui contiendrait
    /// « {1} » n'est pas modifié.
    fn with(&self, key: &str, values: &[&str]) -> String {
        let mut out = String::new();
        let mut rest = self.text(key);
        while let Some(i) = rest.find('{') {
            out += &rest[..i];
            rest = &rest[i..];
            match (0..values.len()).find(|n| rest.starts_with(&format!("{{{n}}}"))) {
                Some(n) => {
                    out += values[n];
                    rest = &rest[3..];
                }
                None => {
                    out.push('{');
                    rest = &rest[1..];
                }
            }
        }
        out + rest
    }

    /// « 55 % », « ≈ 55 % » si le niveau est estimé, « ? » s'il est inconnu.
    pub fn percent(&self, percent: Option<u8>, estimated: bool) -> String {
        let key = if estimated { "status.level_estimated" } else { "status.level" };
        percent.map_or("?".into(), |p| self.with(key, &[&p.to_string()]))
    }

    /// « MX Master 3S : 55 % »
    pub fn labelled(&self, name: &str, level: &str) -> String {
        self.with("status.labelled", &[name, level])
    }

    pub fn read_at(&self, time: &str) -> String {
        self.with("status.read_at", &[time])
    }

    /// « En charge · lu à 14:05 »
    pub fn then_read_at(&self, state: &str, time: &str) -> String {
        self.with("status.then_read_at", &[state, time])
    }

    pub fn asleep_since(&self, time: &str) -> String {
        self.with("status.asleep_since", &[time])
    }

    /// « Encore environ 12 jours »
    pub fn remaining(&self, left: Duration) -> String {
        let hours = (left.as_secs() + 1800) / 3600;
        match hours {
            0..=1 => self.text("status.one_hour").into(),
            2..48 => self.with("status.hours", &[&hours.to_string()]),
            _ => self.with("status.days", &[&((hours + 12) / 24).to_string()]),
        }
    }

    pub fn warn_at(&self, level: &str) -> String {
        self.with("menu.warn_at", &[level])
    }

    pub fn low_text(&self, name: &str, level: &str) -> String {
        self.with("alerts.low_text", &[name, level])
    }

    pub fn critical_text(&self, name: &str, level: &str) -> String {
        self.with("alerts.critical_text", &[name, level])
    }

    pub fn full_text(&self, name: &str) -> String {
        self.with("alerts.full_text", &[name])
    }
}

/// Langues disponibles, code et nom affiché : celles fournies, puis celles ajoutées dans `Lang`.
pub fn available() -> Vec<(String, String)> {
    let mut added: Vec<String> = std::fs::read_dir(folder())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("ini")))
        .filter_map(|p| Some(p.file_stem()?.to_str()?.to_lowercase()))
        .filter(|c| built_in(c).is_none())
        .collect();
    added.sort();
    added.truncate(50);
    let codes = BUILT_IN.iter().map(|b| b.0.to_string()).chain(added);
    codes
        .map(|code| {
            let file = read(&folder().join(format!("{code}.ini")));
            let name = file.as_deref().and_then(name_in).or_else(|| built_in(&code).and_then(name_in));
            (code.clone(), name.unwrap_or(code))
        })
        .collect()
}

/// Dépose `Lang\fr.ini` et `Lang\en.ini` à côté de l'exe. Un fichier modifié par l'utilisateur
/// n'est jamais touché ; sinon il suit les nouvelles versions de MxBattery.
pub fn deposit() {
    let _ = std::fs::create_dir_all(folder());
    for (code, text) in BUILT_IN {
        let path = folder().join(format!("{code}.ini"));
        let here = std::fs::read(&path).ok().map(|b| fingerprint(&b));
        let new = fingerprint(text.as_bytes());
        let untouched = here.is_none() || here == reg::text(KEY, code);
        if here.as_ref() != Some(&new) && !(untouched && std::fs::write(&path, text).is_ok()) {
            continue;
        }
        if reg::text(KEY, code).as_ref() != Some(&new) {
            reg::set_text(KEY, code, &new);
        }
    }
}

fn folder() -> PathBuf {
    std::env::current_exe().unwrap_or_default().with_file_name("Lang")
}

fn built_in(code: &str) -> Option<&'static str> {
    BUILT_IN.iter().find(|b| b.0 == code).map(|b| b.1)
}

/// Le Bloc-notes peut enregistrer en UTF-8 ou dans l'ancien codage de Windows.
fn read(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    Some(String::from_utf8(bytes).unwrap_or_else(|e| e.as_bytes().iter().map(|&b| b as char).collect()))
}

fn fingerprint(bytes: &[u8]) -> String {
    let hash = bytes.iter().fold(0xcbf29ce484222325u64, |h, &b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    format!("{hash:016x}")
}

/// Langue d'affichage de Windows, par exemple « fr-fr ».
fn windows_locale() -> String {
    let mut buf = [0u16; 85];
    unsafe { LCIDToLocaleName(GetUserDefaultUILanguage() as u32, buf.as_mut_ptr(), buf.len() as i32, 0) };
    from_wide(&buf).to_lowercase()
}

/// « pt-br » prend pt-br.ini, sinon pt.ini, sinon l'anglais.
fn choose(codes: &[String], locale: &str) -> String {
    let short = locale.split('-').next().unwrap_or_default();
    [locale, short].into_iter().find(|l| codes.iter().any(|c| c == l)).unwrap_or(FALLBACK).into()
}

/// Lignes « clé = texte » d'un fichier, la clé précédée de sa section.
fn parse(text: &str) -> impl Iterator<Item = (String, String)> + '_ {
    let mut section = String::new();
    text.trim_start_matches('\u{feff}').lines().filter_map(move |line| {
        let line = line.trim();
        if line.starts_with(';') {
            return None;
        }
        if let Some(s) = line.strip_prefix('[') {
            section = s.trim_end_matches(']').trim().to_lowercase();
            return None;
        }
        let (key, value) = line.split_once('=')?;
        let value = value.trim();
        (!value.is_empty()).then(|| (format!("{section}.{}", key.trim().to_lowercase()), no_break(value)))
    })
}

/// « 55 % », « nom : » ou « éteint ? » ne sont jamais coupés en fin de ligne.
fn no_break(text: &str) -> String {
    [" %", " :", " ;", " ?", " !"]
        .iter()
        .fold(text.replace("≈ ", "≈\u{a0}"), |t, s| t.replace(s, &s.replace(' ', "\u{a0}")))
}

/// Valeurs attendues par un texte : quels {0} et {1} il contient.
fn holes(text: &str) -> [bool; 3] {
    [0, 1, 2].map(|n| text.contains(&format!("{{{n}}}")))
}

fn name_in(text: &str) -> Option<String> {
    parse(text).find(|l| l.0 == "general.name").map(|l| l.1.chars().take(40).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(s: String) -> String {
        s.replace('\u{a0}', " ")
    }

    #[test]
    fn both_files_have_the_same_texts() {
        let (fr, en): (HashMap<_, _>, HashMap<_, _>) =
            (parse(BUILT_IN[0].1).collect(), parse(BUILT_IN[1].1).collect());
        for (key, value) in &fr {
            let other = en.get(key).unwrap_or_else(|| panic!("{key} manque en anglais"));
            assert_eq!(holes(value), holes(other), "{key}");
        }
        assert_eq!(fr.len(), en.len());
    }

    #[test]
    fn every_text_exists_and_is_used() {
        let en: HashMap<_, _> = parse(BUILT_IN[1].1).collect();
        let code = include_str!("lang.rs");
        for key in Lang::SIMPLE {
            assert_eq!(en.get(*key).map(|v| holes(v)), Some([false; 3]), "{key}");
        }
        for key in en.keys() {
            assert!(code.contains(&format!("\"{key}\"")), "{key} ne sert à rien");
        }
        // et inversement, toute clé du code existe
        let code = code.split("#[cfg(test)]\nmod tests").next().unwrap();
        for word in code.split('"').filter(|w| ["status.", "menu.", "alerts."].iter().any(|s| w.starts_with(s))) {
            assert!(en.contains_key(word), "{word} manque");
        }
    }

    #[test]
    fn french_and_english() {
        let (fr, en) = (Lang::build("fr", None), Lang::build("en", None));
        let t = |l: &Lang, h: u64| plain(l.remaining(Duration::from_secs(h * 3600)));
        assert_eq!([0, 30, 48, 290].map(|h| t(&fr, h)), [
            "Encore environ 1 heure", "Encore environ 30 heures", "Encore environ 2 jours", "Encore environ 12 jours",
        ]);
        assert_eq!(t(&en, 290), "About 12 days left");
        assert_eq!(fr.percent(Some(55), false), "55\u{a0}%");
        assert_eq!((en.percent(Some(55), true), en.percent(None, true)), ("≈\u{a0}55%".into(), "?".into()));
        assert_eq!(plain(fr.labelled("Souris {1}", "5 %")), "Souris {1} : 5 %");
        assert_eq!(plain(fr.low_text("MX", "15 %")), "MX : 15 % restants. À recharger bientôt.");
    }

    #[test]
    fn language_added_by_a_user() {
        let es = "[general]\r\nname = Español\r\n[menu]\r\nexit=Salir\r\nwarn_at = Avisar\r\n[status]\r\ndays = Quedan {0} días\r\ninconnu = x";
        let l = Lang::build("es", Some(es));
        assert_eq!(name_in(es).as_deref(), Some("Español"));
        assert_eq!((l.exit(), l.theme()), ("Salir", "Theme"));
        assert_eq!(l.warn_at("15%"), "Warn at 15%", "valeur oubliée : texte d'origine");
        assert_eq!(l.remaining(Duration::from_secs(290 * 3600)), "Quedan 12 días");
    }

    #[test]
    fn language_of_windows() {
        let codes = ["fr", "en", "de", "pt-br"].map(String::from);
        let c = |l: &str| choose(&codes, l);
        assert_eq!([c("fr-ca"), c("en-gb"), c("de-de"), c("pt-br"), c("pt-pt"), c("")], ["fr", "en", "de", "pt-br", "en", "en"]);
        assert!(windows_locale().len() >= 2);
    }

    /// Dépose, suit une nouvelle version, respecte une modification.
    #[test]
    fn files_next_to_the_exe() {
        let path = folder().join("fr.ini");
        deposit();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), BUILT_IN[0].1);
        // Fichier d'une version précédente, non modifié
        std::fs::write(&path, "ancien").unwrap();
        reg::set_text(KEY, "fr", &fingerprint(b"ancien"));
        deposit();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), BUILT_IN[0].1);
        // Fichier modifié
        std::fs::write(&path, b"[menu]\nexit = Fermer \xE9\n").unwrap();
        deposit();
        assert_eq!(Lang::load(Some("fr")).exit(), "Fermer é");
        // Langue ajoutée, puis retirée alors qu'elle était choisie
        std::fs::write(folder().join("ES.INI"), "[general]\nname = Español\n").unwrap();
        assert!(available().contains(&("es".into(), "Español".into())));
        std::fs::remove_file(folder().join("ES.INI")).unwrap();
        assert!(!Lang::load(Some("es")).exit().is_empty());
        std::fs::remove_file(path).unwrap();
    }
}
