//! L'application : icônes de la zone de notification, menu, alertes et minuteries.

use crate::gfx::{mouse_picture, tray_icon, Face};
use crate::hid::{Event, LOGITECH_TEXT};
use crate::history::History;
use crate::lang::{self, Lang};
use crate::menu::{self, Item};
use crate::monitor::{Bus, Control, Device, Monitor, Snapshot};
use crate::settings::{self, autostart, Settings, WARN_LEVELS};
use crate::win::{copy_wide, from_wide, short_time, unix_now, wide};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::ptr::{null, null_mut};
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use windows_sys::Win32::Devices::HumanInterfaceDevice::HidD_GetHidGuid;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Power::RegisterSuspendResumeNotification;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const MSG_TRAY: u32 = WM_APP + 1;
const MSG_UPDATE: u32 = WM_APP + 2;

const TIMER_POLL: usize = 1;
const TIMER_RESUME: usize = 2;
const TIMER_DEVICES: usize = 3;
const TIMER_REDRAW: usize = 4;
const TIMER_TRAY_RETRY: usize = 5;

/// Lecture de contrôle : les appareils signalent leurs changements, ceci rattrape le reste.
const POLL: u32 = 5 * 60 * 1000;
/// Pendant une charge, ou tant qu'un appareil affiché ne répond pas.
const POLL_SOON: u32 = 60 * 1000;

const CRITICAL_AT: u8 = 5;

mod cmd {
    pub const REFRESH: u32 = 1;
    pub const AUTOSTART: u32 = 2;
    pub const EXIT: u32 = 3;
    pub const WARN: u32 = 100;
    pub const THEME: u32 = 200;
    pub const LANG: u32 = 300;
    pub const DEVICE: u32 = 400;
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// « TaskbarCreated » : la barre des tâches vient de redémarrer, les icônes sont à remettre.
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

/// Exécute `f` sur l'application, sauf si elle est déjà occupée : Windows peut livrer un message
/// pendant un de nos propres appels. Seuls des messages sans urgence sont dans ce cas.
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f))
}

/// Mémoire des alertes déjà données pour un appareil.
#[derive(Default)]
struct Alerts {
    low: bool,
    critical: bool,
    charge_seen: bool,
}

#[derive(PartialEq, Debug)]
enum Alert {
    Low,
    Critical,
    Full,
}

impl Alerts {
    /// Une alerte par décharge, même si le niveau oscille autour du seuil.
    fn check(&mut self, percent: u8, charging: bool, full: bool, warn_at: u8) -> Option<Alert> {
        let mut alert = None;
        if percent <= CRITICAL_AT && !charging && !self.critical {
            alert = Some(Alert::Critical);
            (self.critical, self.low) = (true, true);
        } else if percent <= warn_at && !charging && !self.low {
            alert = Some(Alert::Low);
            self.low = true;
        }
        self.low &= !(percent > warn_at + 5 || charging);
        self.critical &= !(percent > CRITICAL_AT + 5 || charging);
        if charging {
            self.charge_seen = true;
        } else if full && self.charge_seen {
            alert = Some(Alert::Full);
            self.charge_seen = false;
        } else if !full {
            self.charge_seen = false;
        }
        alert
    }
}

/// Une icône telle qu'elle est affichée en ce moment.
struct Shown {
    face: Face,
    tip: String,
    light: bool,
    size: i32,
    handle: HICON,
}

struct App {
    window: HWND,
    settings: Settings,
    texts: Rc<Lang>,
    shared: Arc<Mutex<Snapshot>>,
    control: Arc<Control>,
    wake: Arc<Event>,
    state: Snapshot,
    icons: BTreeMap<u32, Shown>,
    alerts: HashMap<String, Alerts>,
    balloon: HICON,
    history: History,
    history_saved: u64,
    demo: bool,
    scans_seen: u32,
    poll: u32,
    /// Ce que les lignes du sous-menu « Appareils » désignent, dans l'ordre.
    menu_devices: Vec<String>,
    /// Pareil pour le sous-menu « Langue ».
    menu_langs: Vec<String>,
}

impl App {
    fn lang(&self) -> Rc<Lang> {
        self.texts.clone()
    }

    fn light(&self) -> bool {
        self.settings.light.unwrap_or_else(settings::windows_is_light)
    }

    fn refresh(&self) {
        self.control.refresh.store(true, Ordering::Release);
        self.wake.set();
    }

    /// Nom affiché. Deux appareils du même modèle sont numérotés, toujours dans le même ordre.
    fn name(&self, id: &str) -> String {
        let Some(me) = self.settings.known.get(id) else { return self.texts.unnamed().into() };
        let before = self.settings.known.values().filter(|k| k.name == me.name && k.icon < me.icon).count();
        let name = if me.name.is_empty() { self.texts.unnamed() } else { &me.name };
        if before == 0 { name.into() } else { format!("{name} ({})", before + 1) }
    }

    fn visible(&self) -> Vec<&Device> {
        let mut v: Vec<&Device> = self.state.devices.iter().filter(|d| !self.settings.is_hidden(&d.id)).collect();
        v.sort_by_key(|d| self.settings.known.get(&d.id).map_or(0, |k| k.icon));
        v
    }

    /// Précisions sous le nom : autonomie, charge, heure de la dernière lecture.
    /// `joined` : sur une seule ligne (menu) ou une ligne par information (bulle).
    fn details(&self, d: &Device, joined: bool) -> String {
        let (l, time) = (self.lang(), short_time(d.level_at));
        let known = d.reading.percent.is_some();
        match d.reading {
            _ if !d.online && known => l.asleep_since(&time),
            _ if !d.online => l.asleep().into(),
            r if r.charging && known => l.then_read_at(l.charging(), &time),
            r if r.charging => l.charging().into(),
            r if r.full => l.then_read_at(l.full(), &time),
            r => match r.percent.and_then(|p| self.history.remaining(&d.id, p)).map(|t| l.remaining(t)) {
                Some(left) if joined => l.then_read_at(&left, &time),
                Some(left) => format!("{left}\n{}", l.read_at(&time)),
                None => l.read_at(&time),
            },
        }
    }

    fn face(d: &Device) -> Face {
        Face { percent: d.reading.percent, charging: d.reading.charging && d.online, stale: !d.online }
    }

    /// Nouvel état reçu du fil de surveillance.
    fn update(&mut self) {
        self.state = self.shared.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let now = unix_now();
        for d in &self.state.devices {
            self.settings.remember(&d.id, d.name.as_deref().unwrap_or_default());
            if let (true, Some(p)) = (d.online, d.reading.percent) {
                self.history.record(&d.id, p, d.reading.charging || d.reading.full, d.level_at);
            }
        }
        if self.history.changed || now > self.history_saved + 3600 {
            self.save_history();
        }
        self.draw();
        self.alert();

        let visible = self.visible();
        let soon = visible.is_empty() || visible.iter().any(|d| !d.online || d.reading.charging);
        let poll = if soon { POLL_SOON } else { POLL };
        // Le délai repart après une recherche, pas après chaque signal d'un autre appareil
        if self.state.scans != self.scans_seen || poll < self.poll {
            self.scans_seen = self.state.scans;
            self.poll = poll;
            unsafe { SetTimer(self.window, TIMER_POLL, poll, None) };
        }
    }

    fn save_history(&mut self) {
        self.history_saved = unix_now();
        self.history.changed = false;
        if self.demo {
            return;
        }
        // Fichier à côté puis renommage : une coupure ne laisse pas un historique à moitié écrit
        if let Some(dir) = settings::data_dir() {
            let (new, file) = (dir.join("history.new"), dir.join("history.csv"));
            let _ = std::fs::create_dir_all(&dir);
            if std::fs::write(&new, self.history.save()).is_ok() {
                let _ = std::fs::rename(new, file);
            }
        }
    }

    /// Met les icônes en accord avec l'état. Ce qui n'a pas changé n'est pas touché.
    fn draw(&mut self) {
        let l = self.lang();
        let mut wanted: BTreeMap<u32, (Face, String)> = BTreeMap::new();
        for d in self.visible() {
            let Some(k) = self.settings.known.get(&d.id) else { continue };
            let level = l.percent(d.reading.percent, d.reading.estimated);
            let tip = format!("{}\n{}", l.labelled(&self.name(&d.id), &level), self.details(d, false));
            wanted.insert(k.icon, (Self::face(d), tip));
        }
        match wanted.keys().next() {
            Some(&first) => self.settings.set_first_icon(first),
            None => {
                let tip = if self.state.scans == 0 {
                    format!("MxBattery\n{}", l.reading())
                } else {
                    format!("{}\n{}", l.no_device(), l.asleep())
                };
                wanted.insert(self.settings.first_icon, (Face::default(), tip));
            }
        }
        let (light, size) = (self.light(), tray_icon_size());
        for (uid, (face, tip)) in &wanted {
            self.set_icon(*uid, *face, tip, light, size);
        }
        let old: Vec<u32> = self.icons.keys().filter(|u| !wanted.contains_key(u)).copied().collect();
        for uid in old {
            self.remove_icon(uid);
        }
    }

    fn icon_data(&self, uid: u32) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.window,
            uID: uid,
            ..Default::default()
        }
    }

    fn set_icon(&mut self, uid: u32, face: Face, tip: &str, light: bool, size: i32) {
        let old = self.icons.get(&uid);
        if old.is_some_and(|s| s.face == face && s.tip == tip && s.light == light && s.size == size) {
            return;
        }
        let same_picture = old.filter(|s| s.face == face && s.light == light && s.size == size);
        let handle = same_picture.map_or_else(|| tray_icon(size, face, light).icon(), |s| s.handle);
        let mut data = self.icon_data(uid);
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        data.uCallbackMessage = MSG_TRAY;
        data.hIcon = handle;
        copy_wide(&mut data.szTip, tip);
        let done = unsafe {
            (old.is_some() && Shell_NotifyIconW(NIM_MODIFY, &data) != 0) || Shell_NotifyIconW(NIM_ADD, &data) != 0
        };
        if !done {
            // Barre des tâches pas encore prête, par exemple juste après l'ouverture de session
            unsafe {
                if same_picture.is_none() {
                    DestroyIcon(handle);
                }
                SetTimer(self.window, TIMER_TRAY_RETRY, 2000, None);
            }
            return;
        }
        let shown = Shown { face, tip: tip.into(), light, size, handle };
        if let Some(s) = self.icons.insert(uid, shown).filter(|s| s.handle != handle) {
            unsafe { DestroyIcon(s.handle) };
        }
    }

    fn remove_icon(&mut self, uid: u32) {
        if let Some(s) = self.icons.remove(&uid) {
            unsafe {
                Shell_NotifyIconW(NIM_DELETE, &self.icon_data(uid));
                DestroyIcon(s.handle);
            }
        }
    }

    fn alert(&mut self) {
        let l = self.lang();
        let mut list = Vec::new();
        for d in self.visible() {
            if let (true, Some(p), Some(k)) = (d.online, d.reading.percent, self.settings.known.get(&d.id)) {
                list.push((d.id.clone(), k.icon, p, d.reading, self.name(&d.id)));
            }
        }
        let warn_at = self.settings.warn_at as u8;
        for (id, uid, p, r, name) in list {
            let level = l.percent(Some(p), r.estimated);
            let (title, text, flags) = match self.alerts.entry(id).or_default().check(p, r.charging, r.full, warn_at) {
                None => continue,
                Some(Alert::Low) => (l.low_title(), l.low_text(&name, &level), NIIF_WARNING),
                Some(Alert::Critical) => (l.critical_title(), l.critical_text(&name, &level), NIIF_ERROR),
                Some(Alert::Full) => (l.full(), l.full_text(&name), NIIF_INFO),
            };
            self.notify(uid, title, &text, Some(p), flags);
        }
    }

    /// Notification Windows avec le niveau en image ; à défaut, avec le symbole habituel `plain`.
    fn notify(&mut self, uid: u32, title: &str, text: &str, percent: Option<u8>, plain: u32) {
        let mut data = self.icon_data(uid);
        data.uFlags = NIF_INFO;
        copy_wide(&mut data.szInfoTitle, title);
        copy_wide(&mut data.szInfo, text);
        unsafe {
            if let Some(p) = percent {
                let icon = mouse_picture(GetSystemMetrics(SM_CXICON), p).icon();
                data.dwInfoFlags = NIIF_USER | NIIF_LARGE_ICON;
                data.hBalloonIcon = icon;
                let done = Shell_NotifyIconW(NIM_MODIFY, &data) != 0;
                if !self.balloon.is_null() {
                    DestroyIcon(self.balloon);
                }
                self.balloon = icon;
                if done {
                    return;
                }
                data.hBalloonIcon = null_mut();
            }
            data.dwInfoFlags = plain;
            Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }

    fn menu(&mut self) -> Vec<Item> {
        let l = self.lang();
        let mut items = Vec::new();
        for d in self.visible() {
            items.push(Item::Header {
                name: self.name(&d.id),
                percent: l.percent(d.reading.percent, d.reading.estimated),
                face: Self::face(d),
                sub: self.details(d, true),
            });
        }
        if items.is_empty() {
            let (name, sub) = if self.state.scans == 0 { ("MxBattery", l.reading()) } else { (l.no_device(), l.asleep()) };
            items.push(Item::Header { name: name.into(), percent: "?".into(), face: Face::default(), sub: sub.into() });
        }
        items.push(Item::Line);
        items.push(Item::action(cmd::REFRESH, l.refresh()));

        // Appareils vus depuis le lancement, et ceux masqués auparavant
        let mut rows: Vec<(u32, String, String, bool)> = Vec::new();
        for (id, k) in &self.settings.known {
            let seen = self.state.devices.iter().find(|d| d.id == *id);
            if seen.is_none() && !k.hidden {
                continue;
            }
            let state = match seen {
                Some(d) if d.online => l.percent(d.reading.percent, d.reading.estimated),
                _ => l.unreachable().into(),
            };
            rows.push((k.icon, id.clone(), format!("{} ({state})", self.name(id)), !k.hidden));
        }
        rows.sort();
        self.menu_devices = rows.iter().map(|r| r.1.clone()).collect();
        let shown = rows.iter().filter(|r| r.3).count();
        let mut devices: Vec<Item> = Vec::new();
        for (i, (_, _, text, checked)) in rows.into_iter().enumerate() {
            // Le dernier appareil affiché ne peut pas être masqué, il ne resterait plus d'icône
            let enabled = !(checked && shown == 1);
            devices.push(Item::Action { id: cmd::DEVICE + i as u32, text, checked, enabled });
        }
        if devices.is_empty() {
            devices.push(Item::Action { id: 0, text: l.no_device().into(), checked: false, enabled: false });
        }
        items.push(Item::Sub { text: l.devices().into(), items: devices });

        let warn = self.settings.warn_at;
        items.push(Item::Sub {
            text: l.warn_at(&l.percent(Some(warn as u8), false)),
            items: WARN_LEVELS.map(|n| Item::choice(cmd::WARN + n, l.percent(Some(n as u8), false), n == warn)).into(),
        });
        let light = self.settings.light;
        items.push(Item::Sub {
            text: l.theme().into(),
            items: vec![
                Item::choice(cmd::THEME, l.automatic(), light.is_none()),
                Item::Line,
                Item::choice(cmd::THEME + 1, l.light(), light == Some(true)),
                Item::choice(cmd::THEME + 2, l.dark(), light == Some(false)),
            ],
        });
        let chosen = self.settings.lang.clone();
        let mut langs = vec![Item::choice(cmd::LANG, l.automatic(), chosen.is_none()), Item::Line];
        self.menu_langs.clear();
        for (code, name) in lang::available() {
            self.menu_langs.push(code.clone());
            langs.push(Item::choice(cmd::LANG + self.menu_langs.len() as u32, name, chosen == Some(code)));
        }
        items.push(Item::Sub { text: l.language().into(), items: langs });
        items.push(Item::choice(cmd::AUTOSTART, l.autostart(), autostart::is_on()));
        items.push(Item::Line);
        items.push(Item::action(cmd::EXIT, l.exit()));
        items
    }

    fn command(&mut self, id: u32, uid: u32) {
        let mut saved = true;
        match id {
            cmd::REFRESH => self.refresh(),
            cmd::AUTOSTART => saved = autostart::set(!autostart::is_on()),
            cmd::EXIT => {
                unsafe { PostMessageW(self.window, WM_CLOSE, 0, 0) };
                return;
            }
            cmd::WARN..cmd::THEME => {
                saved = self.settings.set_warn_at(id - cmd::WARN);
                self.alerts.values_mut().for_each(|a| a.low = false);
                self.alert();
            }
            cmd::THEME..cmd::LANG => saved = self.settings.set_light([None, Some(true), Some(false)][(id - cmd::THEME) as usize]),
            cmd::LANG..cmd::DEVICE => {
                let i = (id - cmd::LANG) as usize;
                saved = self.settings.set_lang(i.checked_sub(1).and_then(|i| self.menu_langs.get(i).cloned()));
                // Relit aussi le fichier : pratique pour essayer une traduction
                self.texts = Rc::new(Lang::load(self.settings.lang.as_deref()));
            }
            cmd::DEVICE.. => {
                if let Some(device) = self.menu_devices.get((id - cmd::DEVICE) as usize).cloned() {
                    let hidden = !self.settings.is_hidden(&device);
                    saved = self.settings.set_hidden(&device, hidden);
                    self.alerts.remove(&device);
                    self.refresh();
                }
            }
            _ => return,
        }
        self.draw();
        if !saved {
            let l = self.lang();
            let uid = if self.icons.contains_key(&uid) { uid } else { self.settings.first_icon };
            self.notify(uid, l.not_saved_title(), l.not_saved_text(), None, NIIF_WARNING);
        }
    }

    fn close(&mut self) {
        self.control.quit.store(true, Ordering::Release);
        self.wake.set();
        self.save_history();
        for uid in self.icons.keys().copied().collect::<Vec<_>>() {
            self.remove_icon(uid);
        }
        if !self.balloon.is_null() {
            unsafe { DestroyIcon(self.balloon) };
        }
    }
}

/// Taille exacte des icônes de la barre des tâches, qui peut avoir sa propre mise à l'échelle.
fn tray_icon_size() -> i32 {
    unsafe {
        let bar = FindWindowW(wide("Shell_TrayWnd").as_ptr(), null());
        let dpi = if bar.is_null() { 0 } else { GetDpiForWindow(bar) };
        if dpi >= 96 {
            (16.0 * dpi as f32 / 96.0).round_ties_even() as i32
        } else {
            GetSystemMetrics(SM_CXSMICON)
        }
    }
}

fn open_menu(window: HWND, uid: u32) {
    // L'application n'est pas bloquée pendant que le menu est ouvert : les icônes restent à jour
    let Some((items, light)) = with_app(|a| (a.menu(), a.light())) else { return };
    let id = menu::show(window, items, light);
    if id != 0 {
        with_app(|a| a.command(id, uid));
    }
}

unsafe extern "system" fn window_proc(window: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let later = |timer, ms| {
        SetTimer(window, timer, ms, None);
    };
    match msg {
        MSG_TRAY => match lparam as u32 {
            WM_RBUTTONUP if menu::is_open() => {
                // Clic droit sur une autre icône : le premier menu se ferme d'abord
                EndMenu();
                PostMessageW(window, msg, wparam, lparam);
            }
            WM_RBUTTONUP => open_menu(window, wparam as u32),
            WM_LBUTTONDBLCLK => {
                with_app(|a| a.refresh());
            }
            _ => {}
        },
        MSG_UPDATE => {
            with_app(App::update);
        }
        WM_TIMER => {
            if wparam != TIMER_POLL {
                KillTimer(window, wparam);
            }
            match wparam {
                TIMER_POLL | TIMER_RESUME | TIMER_DEVICES => with_app(|a| a.refresh()),
                TIMER_REDRAW | TIMER_TRAY_RETRY => with_app(App::draw),
                _ => None,
            };
        }
        // Thème, langue, mise à l'échelle ou écran : redessine une fois que tout est en place
        WM_SETTINGCHANGE | WM_DISPLAYCHANGE | WM_DPICHANGED | WM_THEMECHANGED => later(TIMER_REDRAW, 200),
        // Sortie de veille : le récepteur met quelques secondes à revenir
        WM_POWERBROADCAST => {
            if matches!(wparam as u32, PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND) {
                later(TIMER_RESUME, 5000);
            }
            return 1;
        }
        WM_DEVICECHANGE => {
            if matches!(wparam as u32, DBT_DEVICEARRIVAL | DBT_DEVICEREMOVECOMPLETE) && is_logitech(lparam) {
                later(TIMER_DEVICES, 1500);
            }
            return 1;
        }
        WM_MEASUREITEM => {
            menu::on_measure(lparam);
            return 1;
        }
        WM_DRAWITEM => {
            menu::on_draw(lparam);
            return 1;
        }
        WM_ENDSESSION if wparam != 0 => {
            with_app(App::save_history);
        }
        // Les icônes se retirent tant que la fenêtre qui les porte existe encore
        WM_DESTROY => {
            with_app(App::close);
            PostQuitMessage(0);
        }
        _ if msg != 0 && msg == TASKBAR_CREATED.load(Ordering::Relaxed) => {
            with_app(|a| {
                for s in std::mem::take(&mut a.icons).into_values() {
                    DestroyIcon(s.handle);
                }
            });
            later(TIMER_REDRAW, 200);
        }
        _ => return DefWindowProcW(window, msg, wparam, lparam),
    }
    0
}

/// Le périphérique branché ou débranché est-il un Logitech ?
unsafe fn is_logitech(lparam: LPARAM) -> bool {
    let Some(h) = (lparam as *const DEV_BROADCAST_HDR).as_ref() else { return false };
    if h.dbch_devicetype != DBT_DEVTYP_DEVICEINTERFACE {
        return false;
    }
    let start = std::mem::offset_of!(DEV_BROADCAST_DEVICEINTERFACE_W, dbcc_name);
    let len = (h.dbch_size as usize).saturating_sub(start) / 2;
    let name = std::slice::from_raw_parts((lparam as *const u8).add(start) as *const u16, len);
    from_wide(name).to_ascii_lowercase().contains(LOGITECH_TEXT)
}

/// Lance l'application et ne revient qu'à la fermeture. `bus` est créé dans le fil de surveillance.
pub fn run<B: Bus>(demo: bool, wake: Arc<Event>, bus: impl FnOnce() -> B + Send + 'static) {
    crate::gfx::start();
    unsafe {
        TASKBAR_CREATED.store(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()), Ordering::Relaxed);
        let (instance, class) = (GetModuleHandleW(null()), wide("MxBatteryWindow"));
        let wc = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
        // Fenêtre ordinaire jamais affichée : une fenêtre « message » ne reçoit pas les annonces
        // générales de Windows (thème, veille, redémarrage de la barre des tâches)
        let window = CreateWindowExW(
            0, class.as_ptr(), wide("MxBattery").as_ptr(), WS_OVERLAPPED, 0, 0, 0, 0,
            null_mut(), null_mut(), instance, null(),
        );

        if !demo {
            autostart::repair();
            lang::deposit();
        }
        let settings = Settings::load(!demo);
        let history = settings::data_dir().filter(|_| !demo).and_then(|d| std::fs::read_to_string(d.join("history.csv")).ok());
        let (shared, control) = (Arc::new(Mutex::new(Snapshot::default())), Arc::new(Control::default()));
        let mut app = App {
            window,
            texts: Rc::new(Lang::load(settings.lang.as_deref())),
            settings,
            shared: shared.clone(),
            control: control.clone(),
            wake,
            state: Snapshot::default(),
            icons: BTreeMap::new(),
            alerts: HashMap::new(),
            balloon: null_mut(),
            history: history.map(|t| History::load(&t)).unwrap_or_default(),
            history_saved: unix_now(),
            demo,
            scans_seen: 0,
            poll: u32::MAX,
            menu_devices: Vec::new(),
            menu_langs: Vec::new(),
        };
        #[cfg(feature = "demo")]
        if demo {
            app.history = crate::demo::history();
        }
        app.draw();
        APP.set(Some(app));

        let mut filter: DEV_BROADCAST_DEVICEINTERFACE_W = std::mem::zeroed();
        filter.dbcc_size = size_of_val(&filter) as u32;
        filter.dbcc_devicetype = DBT_DEVTYP_DEVICEINTERFACE;
        HidD_GetHidGuid(&mut filter.dbcc_classguid);
        RegisterDeviceNotificationW(window, (&raw const filter).cast(), DEVICE_NOTIFY_WINDOW_HANDLE);
        // Veille moderne : l'annonce générale ne suffit pas toujours
        RegisterSuspendResumeNotification(window, DEVICE_NOTIFY_WINDOW_HANDLE);

        let target = window as usize;
        std::thread::spawn(move || {
            let publish = move |s: &Snapshot| {
                *shared.lock().unwrap_or_else(|e| e.into_inner()) = s.clone();
                PostMessageW(target as HWND, MSG_UPDATE, 0, 0);
            };
            Monitor::new(bus(), control, Box::new(publish)).run();
        });

        let mut msg = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&msg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_warning_per_discharge() {
        let mut a = Alerts::default();
        let mut go = |p, charging, full| a.check(p, charging, full, 15);
        assert_eq!(go(16, false, false), None);
        assert_eq!(go(15, false, false), Some(Alert::Low));
        assert_eq!(go(17, false, false), None);
        assert_eq!(go(14, false, false), None, "oscillation autour du seuil");
        assert_eq!(go(5, false, false), Some(Alert::Critical));
        assert_eq!(go(4, false, false), None);
        assert_eq!(go(5, true, false), None, "pas d'alerte en charge");
        assert_eq!(go(12, false, false), Some(Alert::Low), "débranchée trop tôt");
        assert_eq!(go(80, true, false), None);
        assert_eq!(go(100, false, true), Some(Alert::Full));
        assert_eq!(go(100, false, true), None);
        assert_eq!(go(100, false, false), None);
        assert_eq!(go(3, false, false), Some(Alert::Critical), "directement critique");
        assert_eq!(go(3, false, false), None);
    }

    #[test]
    fn full_without_a_charge_says_nothing() {
        assert_eq!(Alerts::default().check(100, false, true, 15), None);
    }
}
