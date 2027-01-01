//! Menu du clic droit, clair ou sombre, avec l'état de chaque appareil en tête.
//! C'est un vrai menu Windows (clavier, lecteur d'écran), dont on dessine seulement les lignes.

use crate::gfx::{rgb, track_color, Canvas, Color, Face};
use crate::win::wide;
use std::cell::RefCell;
use std::ptr::null;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODS_SELECTED};
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub enum Item {
    /// Un appareil : nom, niveau, barre et précisions. Non cliquable.
    Header { name: String, percent: String, face: Face, sub: String },
    Action { id: u32, text: String, checked: bool, enabled: bool },
    Sub { text: String, items: Vec<Item> },
    Line,
}

impl Item {
    pub fn action(id: u32, text: impl Into<String>) -> Item {
        Item::Action { id, text: text.into(), checked: false, enabled: true }
    }

    pub fn choice(id: u32, text: impl Into<String>, checked: bool) -> Item {
        Item::Action { id, text: text.into(), checked, enabled: true }
    }
}

enum Row {
    Header { name: String, percent: String, face: Face, sub: String },
    Text { text: String, checked: bool, enabled: bool, arrow: bool },
    Line,
}

struct Look {
    rows: Vec<Row>,
    light: bool,
    dpi: u32,
    font: HFONT,
    bold: HFONT,
    /// Hauteur d'une ligne de texte.
    line: i32,
}

thread_local! {
    static OPEN: RefCell<Option<Look>> = const { RefCell::new(None) };
}

pub fn is_open() -> bool {
    OPEN.with(|o| o.try_borrow().map_or(true, |o| o.is_some()))
}

/// Ouvre le menu sous la souris et renvoie l'action choisie, 0 si aucune.
pub fn show(owner: HWND, items: Vec<Item>, light: bool) -> u32 {
    unsafe {
        let mut at = POINT { x: 0, y: 0 };
        GetCursorPos(&mut at);
        let (mut dpi, mut dpi_y) = (96, 96);
        GetDpiForMonitor(MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST), MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);

        let mut look = Look::new(light, dpi);
        let menu = look.build(items);
        let brush = CreateSolidBrush(bgr(look.back()));
        let info = MENUINFO {
            cbSize: size_of::<MENUINFO>() as u32,
            fMask: MIM_BACKGROUND | MIM_APPLYTOSUBMENUS,
            hbrBack: brush,
            ..std::mem::zeroed()
        };
        SetMenuInfo(menu, &info);
        frame_theme(light);

        OPEN.set(Some(look));
        // Sans fenêtre au premier plan, le menu resterait ouvert après un clic ailleurs
        SetForegroundWindow(owner);
        let flags = TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN;
        let chosen = TrackPopupMenuEx(menu, flags, at.x, at.y, owner, null());
        PostMessageW(owner, WM_NULL, 0, 0);
        OPEN.set(None);

        DestroyMenu(menu);
        DeleteObject(brush);
        chosen as u32
    }
}

impl Look {
    fn new(light: bool, dpi: u32) -> Self {
        unsafe {
            let mut m: NONCLIENTMETRICSW = std::mem::zeroed();
            m.cbSize = size_of_val(&m) as u32;
            SystemParametersInfoForDpi(SPI_GETNONCLIENTMETRICS, m.cbSize, (&raw mut m).cast(), 0, dpi);
            let font = CreateFontIndirectW(&m.lfMenuFont);
            m.lfMenuFont.lfWeight = FW_BOLD as i32;
            let bold = CreateFontIndirectW(&m.lfMenuFont);
            let mut look = Look { rows: Vec::new(), light, dpi, font, bold, line: 0 };
            look.line = look.text_size("Ég", bold).cy;
            look
        }
    }

    fn px(&self, n: i32) -> i32 {
        (n * self.dpi as i32 + 48) / 96
    }

    fn back(&self) -> Color {
        if self.light { rgb(249, 249, 249) } else { rgb(44, 44, 44) }
    }

    fn hover(&self) -> Color {
        if self.light { rgb(236, 236, 236) } else { rgb(61, 61, 61) }
    }

    fn separator(&self) -> Color {
        if self.light { rgb(220, 220, 220) } else { rgb(69, 69, 69) }
    }

    fn ink(&self, enabled: bool) -> Color {
        match (enabled, self.light) {
            (true, true) => rgb(20, 20, 20),
            (true, false) => rgb(255, 255, 255),
            (false, true) => rgb(130, 130, 130),
            (false, false) => rgb(150, 150, 150),
        }
    }

    fn dim(&self) -> Color {
        if self.light { rgb(90, 90, 90) } else { rgb(190, 190, 190) }
    }

    /// Construit le menu Windows. Chaque ligne porte le numéro de sa description dans `rows`.
    unsafe fn build(&mut self, items: Vec<Item>) -> HMENU {
        let menu = CreatePopupMenu();
        for (i, item) in items.into_iter().enumerate() {
            let mut info: MENUITEMINFOW = std::mem::zeroed();
            info.cbSize = size_of_val(&info) as u32;
            info.fMask = MIIM_FTYPE | MIIM_ID | MIIM_DATA | MIIM_STATE | MIIM_STRING | MIIM_SUBMENU;
            info.fType = MFT_OWNERDRAW;
            let mut spoken = String::new(); // jamais dessiné, lu par les lecteurs d'écran
            let row = match item {
                Item::Header { name, percent, face, sub } => {
                    info.fState = MFS_DISABLED;
                    spoken = format!("{name} {percent}, {sub}");
                    Row::Header { name, percent, face, sub }
                }
                Item::Action { id, text, checked, enabled } => {
                    info.wID = id;
                    info.fState = if checked { MFS_CHECKED } else { 0 } | if enabled { 0 } else { MFS_DISABLED };
                    spoken.clone_from(&text);
                    Row::Text { text, checked, enabled, arrow: false }
                }
                Item::Sub { text, items } => {
                    info.hSubMenu = self.build(items);
                    spoken.clone_from(&text);
                    Row::Text { text, checked: false, enabled: true, arrow: true }
                }
                Item::Line => {
                    info.fType |= MFT_SEPARATOR;
                    Row::Line
                }
            };
            let mut text = wide(&spoken);
            info.dwTypeData = text.as_mut_ptr();
            info.dwItemData = self.rows.len();
            self.rows.push(row);
            InsertMenuItemW(menu, i as u32, 1, &info);
        }
        menu
    }

    unsafe fn text_size(&self, text: &str, font: HFONT) -> SIZE {
        let dc = GetDC(std::ptr::null_mut());
        let old = SelectObject(dc, font);
        let mut size = SIZE { cx: 0, cy: 0 };
        let w = wide(text);
        GetTextExtentPoint32W(dc, w.as_ptr(), w.len() as i32 - 1, &mut size);
        SelectObject(dc, old);
        ReleaseDC(std::ptr::null_mut(), dc);
        size
    }

    unsafe fn measure(&self, row: &Row) -> (i32, i32) {
        match row {
            Row::Header { name, percent, sub, .. } => {
                let first = self.text_size(name, self.bold).cx + self.px(24) + self.text_size(percent, self.bold).cx;
                let second = self.text_size(sub, self.font).cx;
                (first.max(second) + self.px(24), 2 * self.line + self.px(28))
            }
            Row::Text { text, .. } => (self.text_size(text, self.font).cx + self.px(36 + 28), self.line + self.px(12)),
            Row::Line => (0, self.px(7)),
        }
    }

    unsafe fn text(&self, dc: HDC, text: &str, font: HFONT, color: Color, mut r: RECT) {
        let old = SelectObject(dc, font);
        SetTextColor(dc, bgr(color));
        SetBkMode(dc, TRANSPARENT as i32);
        let flags = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS;
        DrawTextW(dc, wide(text).as_ptr(), -1, &mut r, flags);
        SelectObject(dc, old);
    }

    unsafe fn draw(&self, row: &Row, dc: HDC, r: RECT, selected: bool) {
        let fill = |r: RECT, c: Color| {
            let b = CreateSolidBrush(bgr(c));
            FillRect(dc, &r, b);
            DeleteObject(b);
        };
        fill(r, self.back());
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        match row {
            Row::Header { name, percent, face, sub } => {
                let pad = self.px(12);
                let (left, right) = (r.left + pad, r.right - pad);
                let mut y = r.top + self.px(7);
                let level_w = self.text_size(percent, self.bold).cx;
                let ink = if face.stale { self.dim() } else { self.ink(true) };
                let name_r = RECT { left, top: y, right: right - level_w - self.px(8), bottom: y + self.line };
                self.text(dc, name, self.bold, self.ink(true), name_r);
                let level_r = RECT { left: right - level_w, top: y, right: right + 1, bottom: y + self.line };
                self.text(dc, percent, self.bold, ink, level_r);
                y += self.line + self.px(5);
                let g = Canvas::on_dc(dc);
                g.bar([left, y, right - left, self.px(4)], face.percent, face.bar_color(self.light), track_color(self.light));
                drop(g);
                y += self.px(9);
                self.text(dc, sub, self.font, self.dim(), RECT { left, top: y, right, bottom: y + self.line });
            }
            Row::Text { text, checked, enabled, arrow } => {
                let g = Canvas::on_dc(dc);
                if selected && *enabled {
                    let m = self.px(4);
                    g.rounded(self.hover(), (r.left + m) as f32, (r.top + 1) as f32, (w - 2 * m) as f32, (h - 2) as f32, m as f32);
                }
                let ink = self.ink(*enabled);
                let (s, pen) = (self.px(4) as f32, 1.2 * self.px(10) as f32 / 10.0);
                let cy = r.top as f32 + h as f32 / 2.0;
                if *checked {
                    let cx = (r.left + self.px(20)) as f32;
                    g.lines(ink, pen, &[(cx - s, cy), (cx - s * 0.25, cy + s * 0.75), (cx + s * 1.25, cy - s * 0.8)]);
                }
                if *arrow {
                    let cx = (r.right - self.px(16)) as f32;
                    g.lines(ink, pen, &[(cx - s / 2.0, cy - s), (cx + s / 2.0, cy), (cx - s / 2.0, cy + s)]);
                }
                drop(g);
                let text_r = RECT { left: r.left + self.px(36), right: r.right - self.px(if *arrow { 26 } else { 8 }), ..r };
                self.text(dc, text, self.font, ink, text_r);
            }
            Row::Line => {
                let y = r.top + h / 2;
                fill(RECT { top: y, bottom: y + self.px(1).max(1), ..r }, self.separator());
            }
        }
    }
}

impl Drop for Look {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.font);
            DeleteObject(self.bold);
        }
    }
}

/// Réponse à WM_MEASUREITEM.
pub unsafe fn on_measure(lparam: LPARAM) {
    let m = &mut *(lparam as *mut MEASUREITEMSTRUCT);
    OPEN.with_borrow(|look| {
        if let Some((look, row)) = look.as_ref().and_then(|l| Some((l, l.rows.get(m.itemData)?))) {
            let (w, h) = look.measure(row);
            (m.itemWidth, m.itemHeight) = (w as u32, h as u32);
        }
    });
}

/// Réponse à WM_DRAWITEM.
pub unsafe fn on_draw(lparam: LPARAM) {
    let d = &*(lparam as *const DRAWITEMSTRUCT);
    OPEN.with_borrow(|look| {
        if let Some((look, row)) = look.as_ref().and_then(|l| Some((l, l.rows.get(d.itemData)?))) {
            look.draw(row, d.hDC, d.rcItem, d.itemState & ODS_SELECTED != 0);
            // Windows ajouterait sinon sa propre flèche de sous-menu par-dessus
            let r = d.rcItem;
            ExcludeClipRect(d.hDC, r.left, r.top, r.right, r.bottom);
        }
    });
}

fn bgr(c: Color) -> COLORREF {
    (c & 0xFF) << 16 | (c & 0xFF00) | (c >> 16 & 0xFF)
}

/// Cadre du menu clair ou sombre. Windows n'a pas de fonction publique pour cela : on utilise
/// celle que prennent l'Explorateur et beaucoup d'applications, présente depuis Windows 10 1903.
/// Si elle manque, seul le fin cadre autour du menu garde la couleur par défaut.
fn frame_theme(light: bool) {
    if crate::settings::windows_build() < 18362 {
        return;
    }
    unsafe {
        let lib = LoadLibraryW(wide("uxtheme.dll").as_ptr());
        if lib.is_null() {
            return;
        }
        if let Some(f) = GetProcAddress(lib, 135 as *const u8) {
            let set_preferred_app_mode: extern "system" fn(i32) -> i32 = std::mem::transmute(f);
            set_preferred_app_mode(if light { 3 } else { 2 });
        }
        if let Some(f) = GetProcAddress(lib, 136 as *const u8) {
            let flush_menu_themes: extern "system" fn() = std::mem::transmute(f);
            flush_menu_themes();
        }
    }
}
