//! Réglages, gardés dans HKEY_CURRENT_USER\Software\MxBattery.

use crate::win::reg;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use windows_sys::Win32::System::Registry::HKEY_LOCAL_MACHINE;

const KEY: &str = r"Software\MxBattery";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_NAME: &str = "MxBattery";

pub const WARN_LEVELS: [u32; 4] = [10, 15, 20, 30];
const WARN_DEFAULT: u32 = 15;

/// Appareil déjà vu, même lors d'un lancement précédent.
#[derive(Clone, PartialEq, Debug)]
pub struct Known {
    pub name: String,
    /// Numéro de son icône. Il ne change pas : Windows s'en sert pour retenir si tu as sorti
    /// l'icône du menu caché.
    pub icon: u32,
    pub hidden: bool,
}

pub struct Settings {
    pub warn_at: u32,
    /// `None` : suit Windows.
    pub lang: Option<String>,
    /// `Some(true)` : clair, `Some(false)` : sombre, `None` : suit Windows.
    pub light: Option<bool>,
    pub known: BTreeMap<String, Known>,
    /// Icône affichée tant qu'aucun appareil n'est trouvé : celle du premier appareil d'avant.
    pub first_icon: u32,
    /// Faux en démonstration : rien n'est écrit.
    persist: bool,
}

impl Settings {
    pub fn load(persist: bool) -> Self {
        let mut s = Settings {
            warn_at: WARN_DEFAULT,
            lang: None,
            light: None,
            known: BTreeMap::new(),
            first_icon: 1,
            persist,
        };
        if !persist {
            return s;
        }
        s.warn_at = reg::number(KEY, "WarnAt").filter(|n| WARN_LEVELS.contains(n)).unwrap_or(WARN_DEFAULT);
        s.lang = reg::text(KEY, "Language");
        s.light = reg::text(KEY, "Theme").and_then(|t| match t.as_str() {
            "light" => Some(true),
            "dark" => Some(false),
            _ => None,
        });
        s.first_icon = reg::number(KEY, "FirstIcon").filter(|&n| n > 0).unwrap_or(1);
        for id in reg::subkeys(&format!(r"{KEY}\Devices")) {
            let key = device_key(&id);
            let icon = reg::number(&key, "Icon").filter(|&n| n > 0 && s.known.values().all(|k| k.icon != n));
            let Some(icon) = icon else { continue };
            let name = reg::text(&key, "Name").unwrap_or_default();
            let hidden = reg::number(&key, "Hidden") == Some(1);
            s.known.insert(id, Known { name, icon, hidden });
        }
        s
    }

    fn save(&self, f: impl FnOnce() -> bool) -> bool {
        !self.persist || f()
    }

    pub fn set_warn_at(&mut self, n: u32) -> bool {
        self.warn_at = n;
        self.save(|| reg::set_number(KEY, "WarnAt", n))
    }

    /// Code de la langue, c'est-à-dire le nom de son fichier dans `Lang`.
    pub fn set_lang(&mut self, lang: Option<String>) -> bool {
        self.lang = lang;
        self.save(|| set_or_remove("Language", self.lang.as_deref()))
    }

    pub fn set_light(&mut self, light: Option<bool>) -> bool {
        self.light = light;
        self.save(|| set_or_remove("Theme", light.map(|l| if l { "light" } else { "dark" })))
    }

    pub fn set_hidden(&mut self, id: &str, hidden: bool) -> bool {
        if let Some(k) = self.known.get_mut(id) {
            k.hidden = hidden;
        }
        self.save(|| reg::set_number(&device_key(id), "Hidden", hidden as u32))
    }

    pub fn set_first_icon(&mut self, n: u32) {
        if self.first_icon != n {
            self.first_icon = n;
            self.save(|| reg::set_number(KEY, "FirstIcon", n));
        }
    }

    /// Retient un appareil et lui attribue une icône s'il est nouveau.
    pub fn remember(&mut self, id: &str, name: &str) {
        let free = (1..).find(|n| self.known.values().all(|k| k.icon != *n)).unwrap_or(1);
        let is_new = !self.known.contains_key(id);
        let k = self.known.entry(id.into()).or_insert(Known { name: String::new(), icon: free, hidden: false });
        if is_new || (k.name != name && !name.is_empty()) {
            k.name = name.into();
            let icon = k.icon;
            let key = device_key(id);
            self.save(|| reg::set_number(&key, "Icon", icon) && reg::set_text(&key, "Name", name));
        }
    }

    pub fn is_hidden(&self, id: &str) -> bool {
        self.known.get(id).is_some_and(|k| k.hidden)
    }
}

fn device_key(id: &str) -> String {
    format!(r"{KEY}\Devices\{id}")
}

fn set_or_remove(name: &str, value: Option<&str>) -> bool {
    match value {
        Some(v) => reg::set_text(KEY, name, v),
        None => reg::remove(KEY, name),
    }
}

/// La barre des tâches de Windows est-elle claire ?
pub fn windows_is_light() -> bool {
    reg::number(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "SystemUsesLightTheme") == Some(1)
}

pub fn windows_build() -> u32 {
    reg::text_in(HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber")
        .and_then(|t| t.parse().ok())
        .unwrap_or(0)
}

/// Dossier de l'historique des niveaux.
pub fn data_dir() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("MxBattery"))
}

/// Lancement avec Windows.
pub mod autostart {
    use super::*;

    fn current_exe() -> String {
        std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
    }

    fn registered() -> Option<String> {
        reg::text(RUN_KEY, RUN_NAME).map(|t| t.trim().trim_matches('"').to_string())
    }

    pub fn is_on() -> bool {
        registered().is_some_and(|p| p.to_lowercase() == current_exe().to_lowercase())
    }

    pub fn set(on: bool) -> bool {
        if on {
            reg::set_text(RUN_KEY, RUN_NAME, &format!("\"{}\"", current_exe()))
        } else {
            reg::remove(RUN_KEY, RUN_NAME)
        }
    }

    /// L'exe a été déplacé : si l'ancien emplacement n'existe plus, pointe vers le nouveau.
    pub fn repair() {
        if registered().is_some_and(|p| !Path::new(&p).exists()) {
            set(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_are_stable_and_unique() {
        let mut s = Settings::load(false);
        s.remember("a", "MX Master 3S");
        s.remember("b", "MX Keys");
        s.remember("a", "");
        s.set_hidden("b", true);
        assert_eq!(s.known["a"], Known { name: "MX Master 3S".into(), icon: 1, hidden: false });
        assert_eq!(s.known["b"], Known { name: "MX Keys".into(), icon: 2, hidden: true });
        s.known.remove("a");
        s.remember("c", "MX Ergo");
        assert_eq!(s.known["c"].icon, 1);
    }

    #[test]
    fn autostart_follows_a_moved_exe() {
        let before = reg::text(RUN_KEY, RUN_NAME);
        assert!(reg::set_text(RUN_KEY, RUN_NAME, r#""C:\ancien\MxBattery.exe""#));
        assert!(!autostart::is_on());
        autostart::repair();
        assert!(autostart::is_on());
        // Un autre exemplaire qui existe toujours n'est pas touché
        assert!(reg::set_text(RUN_KEY, RUN_NAME, r#""C:\windows\explorer.exe""#));
        autostart::repair();
        assert!(!autostart::is_on());
        assert!(autostart::set(false) && !autostart::is_on());
        if let Some(t) = before {
            reg::set_text(RUN_KEY, RUN_NAME, &t);
        }
    }
}
