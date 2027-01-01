//! Dessin avec GDI+ : icône de la zone de notification et image des notifications.
//! Mêmes formes, mêmes proportions et mêmes couleurs que MxAkku.

use crate::win::wide;
use std::ptr::{null, null_mut};
use windows_sys::core::GUID;
use windows_sys::Win32::Graphics::Gdi::HDC;
use windows_sys::Win32::Graphics::GdiPlus::*;
use windows_sys::Win32::UI::WindowsAndMessaging::HICON;

pub type Color = u32;

pub const fn rgb(r: u8, g: u8, b: u8) -> Color {
    0xFF00_0000 | (r as u32) << 16 | (g as u32) << 8 | b as u32
}

/// À appeler une fois avant tout dessin.
pub fn start() {
    let input = GdiplusStartupInput { GdiplusVersion: 1, ..unsafe { std::mem::zeroed() } };
    let mut token = 0;
    unsafe { GdiplusStartup(&mut token, &input, null_mut()) };
}

pub struct Canvas(*mut GpGraphics);

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe { GdipDeleteGraphics(self.0) };
    }
}

impl Canvas {
    pub fn on_dc(dc: HDC) -> Self {
        let mut g = null_mut();
        unsafe { GdipCreateFromHDC(dc, &mut g) };
        Canvas(g).smooth()
    }

    fn smooth(self) -> Self {
        unsafe {
            GdipSetSmoothingMode(self.0, SmoothingModeAntiAlias);
            GdipSetPixelOffsetMode(self.0, PixelOffsetModeHighQuality);
        }
        self
    }

    pub fn rounded(&self, c: Color, x: f32, y: f32, w: f32, h: f32, radius: f32) {
        let mut brush = null_mut();
        unsafe {
            GdipCreateSolidFill(c, &mut brush);
            Path::rounded(x, y, w, h, radius).fill(self, brush.cast());
            GdipDeleteBrush(brush.cast());
        }
    }

    /// Barre de niveau aux bouts arrondis. La partie remplie n'est jamais plus courte que haute.
    pub fn bar(&self, [x, y, w, h]: [i32; 4], percent: Option<u8>, c: Color, track: Color) {
        let r = h as f32 / 2.0;
        self.rounded(track, x as f32, y as f32, w as f32, h as f32, r);
        if let Some(p) = percent {
            let len = (w as f32 * p.min(100) as f32 / 100.0).round_ties_even().max(h as f32);
            self.rounded(c, x as f32, y as f32, len, h as f32, r);
        }
    }

    pub fn lines(&self, c: Color, width: f32, pts: &[(f32, f32)]) {
        let pts: Vec<PointF> = pts.iter().map(|&(x, y)| PointF { X: x, Y: y }).collect();
        let mut pen = null_mut();
        unsafe {
            // Trait centré sur les coordonnées, sans le décalage d'un demi-pixel des surfaces pleines
            GdipSetPixelOffsetMode(self.0, PixelOffsetModeDefault);
            GdipCreatePen1(c, width, UnitPixel, &mut pen);
            GdipDrawLines(self.0, pen, pts.as_ptr(), pts.len() as i32);
            GdipDeletePen(pen);
            GdipSetPixelOffsetMode(self.0, PixelOffsetModeHighQuality);
        }
    }

    /// Dégradé vertical dans un rectangle arrondi.
    fn body(&self, rect: [f32; 4], radius: f32, from: Color, to: Color) {
        let [x, y, w, h] = rect;
        // Le dégradé déborde un peu de la forme, sinon il recommence au bord
        let area = RectF { X: x - 1.0, Y: y - 1.0, Width: w + 2.0, Height: h + 2.0 };
        let mut brush = null_mut();
        unsafe {
            GdipCreateLineBrushFromRectWithAngle(&area, from, to, 90.0, 0, WrapModeTile, &mut brush);
            Path::rounded(x, y, w, h, radius).fill(self, brush.cast());
            GdipDeleteBrush(brush.cast());
        }
    }
}

struct Path(*mut GpPath);

impl Drop for Path {
    fn drop(&mut self) {
        unsafe { GdipDeletePath(self.0) };
    }
}

impl Path {
    fn new() -> Self {
        let mut p = null_mut();
        unsafe { GdipCreatePath(FillModeAlternate, &mut p) };
        Path(p)
    }

    fn rounded(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Self {
        let p = Path::new();
        let d = (radius * 2.0).min(w.min(h));
        unsafe {
            GdipAddPathArc(p.0, x, y, d, d, 180.0, 90.0);
            GdipAddPathArc(p.0, x + w - d, y, d, d, 270.0, 90.0);
            GdipAddPathArc(p.0, x + w - d, y + h - d, d, d, 0.0, 90.0);
            GdipAddPathArc(p.0, x, y + h - d, d, d, 90.0, 90.0);
            GdipClosePathFigure(p.0);
        }
        p
    }

    /// Texte en Segoe UI gras, sous forme de contour.
    fn text(s: &str) -> Self {
        let p = Path::new();
        let (mut family, mut format) = (null_mut(), null_mut());
        unsafe {
            if GdipCreateFontFamilyFromName(wide("Segoe UI").as_ptr(), null_mut(), &mut family) != Ok {
                GdipGetGenericFontFamilySansSerif(&mut family);
            }
            GdipStringFormatGetGenericTypographic(&mut format);
            let area: RectF = std::mem::zeroed();
            GdipAddPathString(p.0, wide(s).as_ptr(), -1, family, FontStyleBold, 100.0, &area, format);
            GdipDeleteFontFamily(family);
        }
        p
    }

    fn bounds(&self) -> RectF {
        unsafe {
            let mut r = std::mem::zeroed();
            GdipGetPathWorldBounds(self.0, &mut r, null(), null());
            r
        }
    }

    fn fill(&self, g: &Canvas, brush: *mut GpBrush) {
        unsafe { GdipFillPath(g.0, brush, self.0) };
    }
}

pub struct Bitmap(*mut GpBitmap);

impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe { GdipDisposeImage(self.0.cast()) };
    }
}

impl Bitmap {
    pub fn new(w: i32, h: i32) -> Self {
        const ARGB32: i32 = 0x0026_200A;
        let mut b = null_mut();
        unsafe { GdipCreateBitmapFromScan0(w, h, 0, ARGB32, null(), &mut b) };
        Bitmap(b)
    }

    fn canvas(&self) -> Canvas {
        let mut g = null_mut();
        unsafe { GdipGetImageGraphicsContext(self.0.cast(), &mut g) };
        Canvas(g).smooth()
    }

    /// Icône Windows, à détruire avec `DestroyIcon`.
    pub fn icon(&self) -> HICON {
        let mut h = null_mut();
        unsafe { GdipCreateHICONFromBitmap(self.0, &mut h) };
        h
    }

    pub fn save_png(&self, path: &std::path::Path) -> bool {
        const PNG: GUID = GUID::from_u128(0x557cf406_1a04_11d3_9a73_0000f81ef32e);
        let path = wide(&path.to_string_lossy());
        unsafe { GdipSaveImageToFile(self.0.cast(), path.as_ptr(), &PNG, null()) == Ok }
    }

    #[cfg(test)]
    pub fn pixel(&self, x: i32, y: i32) -> Color {
        let mut c = 0;
        unsafe { GdipBitmapGetPixel(self.0, x, y, &mut c) };
        c
    }
}

/// Ce que montre une icône de la zone de notification.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Face {
    pub percent: Option<u8>,
    pub charging: bool,
    /// Dernier niveau connu d'un appareil endormi, dessiné en gris.
    pub stale: bool,
}

impl Face {
    /// Couleur de la barre : plus vive sur fond sombre, plus foncée sur fond clair.
    pub fn bar_color(&self, light: bool) -> Color {
        let pick = |on_light, on_dark| if light { on_light } else { on_dark };
        match self.percent {
            Some(_) if self.stale => pick(rgb(122, 122, 122), rgb(154, 154, 154)),
            None => pick(rgb(122, 122, 122), rgb(154, 154, 154)),
            Some(_) if self.charging => pick(rgb(10, 120, 212), rgb(76, 180, 255)),
            Some(60..) => pick(rgb(31, 157, 63), rgb(91, 209, 91)),
            Some(40..) => pick(rgb(217, 154, 0), rgb(255, 200, 46)),
            Some(20..) => pick(rgb(224, 108, 0), rgb(255, 146, 46)),
            Some(_) => pick(rgb(217, 44, 44), rgb(255, 80, 80)),
        }
    }
}

pub fn track_color(light: bool) -> Color {
    if light { rgb(189, 189, 189) } else { rgb(85, 85, 85) }
}

/// Icône de la zone de notification : un grand nombre, et une fine barre de niveau dessous.
pub fn tray_icon(size: i32, face: Face, light: bool) -> Bitmap {
    let bmp = Bitmap::new(size, size);
    let g = bmp.canvas();
    let (s, k) = (size as f32, size as f32 / 16.0);
    let bolt = face.charging && face.percent.is_some() && !face.stale;
    let ink = match (face.stale, light) {
        (true, true) => rgb(110, 110, 110),
        (true, false) => rgb(160, 160, 160),
        (false, true) => rgb(20, 20, 20),
        (false, false) => rgb(255, 255, 255),
    };

    // Barre : un nombre entier de pixels, un peu plus haute en charge pour loger l'éclair
    let bar_h = ((if bolt { 4.0 } else { 3.0 }) * k).round_ties_even() as i32;
    let bar_y = size - bar_h;
    g.bar([0, bar_y, size, bar_h], face.percent, face.bar_color(light), track_color(light));

    // Nombre : remplit la place libre, rétréci de 22 % au plus pour rester haut
    let gap = ((if bolt { 1.6 } else { 1.3 }) * k).round_ties_even().max(1.0);
    let area_h = bar_y as f32 - gap;
    let path = Path::text(&face.percent.map_or("?".into(), |p| p.to_string()));
    let r = path.bounds();
    if r.Width > 0.0 && r.Height > 0.0 {
        let sx = (area_h / r.Height).min(s / r.Width);
        let sy = (area_h / r.Height).min(sx / 0.78);
        let dx = (s - r.Width * sx) / 2.0 - r.X * sx;
        let dy = (area_h - r.Height * sy) / 2.0 - r.Y * sy;
        unsafe {
            let (mut m, mut brush) = (null_mut(), null_mut());
            GdipCreateMatrix2(sx, 0.0, 0.0, sy, dx, dy, &mut m);
            GdipTransformPath(path.0, m);
            GdipDeleteMatrix(m);
            GdipCreateSolidFill(ink, &mut brush);
            path.fill(&g, brush.cast());
            GdipDeleteBrush(brush.cast());
        }
    }

    // Éclair centré sur la barre. Le vide autour est réellement transparent, il convient donc à
    // toutes les couleurs de barre des tâches.
    if bolt {
        let h = 4.8 * k;
        let (w, cx, cy) = (h * 0.66, s / 2.0, s - 2.4 * k);
        let pts = [
            (0.15, -0.5), (-0.5, 0.08), (-0.02, 0.08), (-0.15, 0.5), (0.5, -0.08), (0.02, -0.08),
        ]
        .map(|(x, y)| PointF { X: cx + w * x, Y: cy + h * y });
        unsafe {
            let (mut pen, mut brush) = (null_mut(), null_mut());
            GdipSetCompositingMode(g.0, CompositingModeSourceCopy);
            GdipCreatePen1(0x00FF_FFFF, 1.5 * k, UnitWorld, &mut pen);
            GdipSetPenLineJoin(pen, LineJoinRound);
            GdipDrawPolygon(g.0, pen, pts.as_ptr(), 6);
            GdipDeletePen(pen);
            GdipSetCompositingMode(g.0, CompositingModeSourceOver);
            GdipCreateSolidFill(ink, &mut brush);
            GdipFillPolygon(g.0, brush.cast(), pts.as_ptr(), 6, FillModeAlternate);
            GdipDeleteBrush(brush.cast());
        }
    }
    bmp
}

/// Souris dont le corps se remplit comme une batterie, pour les notifications.
pub fn mouse_picture(size: i32, percent: u8) -> Bitmap {
    let bmp = Bitmap::new(size, size);
    let g = bmp.canvas();
    let k = size as f32 / 64.0;
    let at = |x: f32, y: f32, w: f32, h: f32| [x * k, y * k, w * k, h * k];
    g.body(at(11.0, 1.0, 42.0, 62.0), 21.0 * k, rgb(247, 249, 251), rgb(185, 193, 203));
    g.body(at(15.0, 5.0, 34.0, 54.0), 17.0 * k, rgb(58, 64, 73), rgb(28, 32, 38));

    // Niveau, coupé net à l'intérieur de la forme. 30 % : plus haut seuil d'alerte.
    let (from, to) = if percent <= 30 {
        (rgb(255, 122, 107), rgb(226, 52, 43))
    } else {
        (rgb(139, 227, 106), rgb(47, 174, 74))
    };
    let top = 8.0 * k + 48.0 * k * (1.0 - percent.min(100) as f32 / 100.0);
    unsafe { GdipSetClipRect(g.0, 0.0, top, size as f32, size as f32 - top, CombineModeReplace) };
    g.body(at(18.0, 8.0, 28.0, 48.0), 14.0 * k, from, to);
    unsafe { GdipResetClip(g.0) };

    // Molette
    g.rounded(rgb(28, 32, 38), 27.0 * k, 12.0 * k, 10.0 * k, 19.0 * k, 5.0 * k);
    g.rounded(rgb(255, 255, 255), 29.5 * k, 14.5 * k, 5.0 * k, 14.0 * k, 2.5 * k);
    bmp
}

/// Planche de tous les états en 16, 24 et 32 pixels, agrandis 4 fois, sur fond sombre et clair.
pub fn preview_sheet() -> Bitmap {
    let levels = [Some(100), Some(75), Some(50), Some(25), Some(5), Some(60), None];
    let sizes = [16, 24, 32];
    const ZOOM: i32 = 4;
    const CELL: i32 = 32 * ZOOM + 12;
    let sheet = Bitmap::new(levels.len() as i32 * CELL, 2 * sizes.len() as i32 * CELL);
    let g = sheet.canvas();
    unsafe {
        GdipSetSmoothingMode(g.0, SmoothingModeNone);
        GdipSetInterpolationMode(g.0, InterpolationModeNearestNeighbor);
        GdipSetPixelOffsetMode(g.0, PixelOffsetModeHalf);
    }
    for (l, light) in [false, true].into_iter().enumerate() {
        for (i, &size) in sizes.iter().enumerate() {
            for (j, &percent) in levels.iter().enumerate() {
                let (x, y) = (j as i32 * CELL, (l * sizes.len() + i) as i32 * CELL);
                let back = if light { rgb(238, 238, 238) } else { rgb(32, 32, 32) };
                let icon = tray_icon(size, Face { percent, charging: j == 5, stale: false }, light);
                unsafe {
                    let mut brush = null_mut();
                    GdipCreateSolidFill(back, &mut brush);
                    GdipFillRectangleI(g.0, brush.cast(), x, y, CELL, CELL);
                    GdipDeleteBrush(brush.cast());
                    GdipDrawImageRectI(g.0, icon.0.cast(), x + 6, y + 6, size * ZOOM, size * ZOOM);
                }
            }
        }
    }
    drop(g);
    sheet
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bar_follows_the_level() {
        start();
        for size in [16, 20, 24, 32, 48] {
            for (percent, x, filled) in [(50, 0.3, true), (50, 0.7, false), (5, 0.5, false), (100, 0.9, true)] {
                let face = Face { percent: Some(percent), ..Default::default() };
                let c = tray_icon(size, face, false).pixel((size as f32 * x) as i32, size - 2);
                let expected = if filled { face.bar_color(false) } else { track_color(false) };
                assert_eq!(c, expected, "{size} px, {percent} %");
            }
        }
    }

    #[test]
    fn icon_colors() {
        let c = |percent, charging, stale| Face { percent, charging, stale }.bar_color(false);
        assert_eq!(c(Some(60), false, false), rgb(91, 209, 91));
        assert_eq!(c(Some(59), false, false), rgb(255, 200, 46));
        assert_eq!(c(Some(39), false, false), rgb(255, 146, 46));
        assert_eq!(c(Some(19), false, false), rgb(255, 80, 80));
        assert_eq!(c(Some(19), true, false), rgb(76, 180, 255));
        assert_eq!(c(Some(19), true, true), c(None, false, false));
    }

    #[test]
    fn icons_have_a_number_and_transparency() {
        start();
        for face in [Face::default(), Face { percent: Some(88), ..Default::default() }] {
            let b = tray_icon(32, face, true);
            let all: Vec<Color> = (0..32).flat_map(|y| (0..32).map(move |x| (x, y))).map(|(x, y)| b.pixel(x, y)).collect();
            assert!(all.contains(&rgb(20, 20, 20)) && all.iter().any(|c| c >> 24 == 0));
        }
    }
}
