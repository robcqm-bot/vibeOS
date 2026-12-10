//! Portrait touch-phone shell (active automatically when `screen.h > screen.w`, e.g. iPhone 6
//! at 750×1334 @2x = 375×667 logical pt):
//! - Top status bar (clock, active app title, CPU/RAM meters, Quick Settings / Power button)
//! - Always-on touch Home Screen (task-centered organic navigation)
//! - Bottom floating navigation bar (Home, Apps, Keyboard, Close/Power)

use core::fmt::Write;

use vibe_gfx::{
    draw_text_elided, BlitMode, Canvas, Color, GlyphCache, Path, Point, Rect, Size, Surface, TextStyle,
};
use vibe_ui::{Icon, IconCache, Scale};

use crate::look::Look;
use crate::shell::{Buf, ClockFace};
use crate::{AppEntry, Status};

/// Logical heights (scaled by `Look::s`).
pub(crate) const STATUS_BAR_H: i32 = 34;
pub(crate) const NAV_BAR_H: i32 = 48;
pub(crate) const NAV_MARGIN: i32 = 6;
pub(crate) const NAV_RESERVE: i32 = NAV_BAR_H + 2 * NAV_MARGIN;

fn style(look: &Look, size: f32, color: Color) -> TextStyle<'static> {
    let scaled = size * (look.ui.text_scale as f32 / 100.0);
    TextStyle::new(look.ui.fonts.ui, look.pxf(scaled), color)
}

fn baseline(st: &TextStyle<'_>, y: i32, h: i32) -> i32 {
    let lm = st.line_metrics();
    y + ((h as f32 + lm.ascent - lm.descent) / 2.0) as i32
}

fn text_centered(c: &mut Canvas<'_>, g: &mut GlyphCache, st: &TextStyle<'_>, r: Rect, s: &str) {
    let e = vibe_gfx::elide(st, s, r.w as f32);
    let x = r.x + ((r.w as f32 - e.width) / 2.0) as i32;
    draw_text_elided(c, g, st, Point::new(x, baseline(st, r.y, r.h)), s, r.w as f32);
}

fn app_tint(i: usize, dark: bool) -> (Color, Color) {
    const LIGHT: [(u32, u32); 9] = [
        (0xD5EEEA, 0x0C877C),
        (0xDCE8F7, 0x2F6DB5),
        (0x232B2E, 0x4FD1C0),
        (0xEFE3FA, 0x7A42B8),
        (0xF6E8D3, 0xB86E12),
        (0xDDEDDA, 0x2E7D32),
        (0xF5DEE2, 0xB83A55),
        (0xDCEAF4, 0x1E6B9B),
        (0xE4E8EC, 0x475569),
    ];
    const DARK: [(u32, u32); 9] = [
        (0x163E3B, 0x5CE0CF),
        (0x1B314D, 0x7AB8FF),
        (0x192529, 0x5AE6C8),
        (0x2E2246, 0xC49BFF),
        (0x3D2D18, 0xF5B963),
        (0x1D3822, 0x7CE08A),
        (0x421F2A, 0xF58BA4),
        (0x193447, 0x6EC8F5),
        (0x262F34, 0xA8BEC4),
    ];
    let (a, b) = if dark { DARK[i % 9] } else { LIGHT[i % 9] };
    (Color::hex(a), Color::hex(b))
}

// ---------------------------------------------------------------------------------------------
// Hit targets

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PhoneNavBtn {
    Home,
    Apps,
    Keyboard,
    Action, // Close active app, or Power/Settings on Home
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PhoneHit {
    StatusMenu,
    Nav(PhoneNavBtn),
    HomeIntent(PhoneIntent),
    HomeBack,
    HomeContinue,
    HomePage(usize),
    HomeApp(usize),
}

/// A task the user can start from the phone home scene.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PhoneIntent {
    Find,
    Create,
    All,
}

// ---------------------------------------------------------------------------------------------
// PhoneShell state

pub(crate) struct PhoneShell {
    pub screen: Size,
    pub s: Scale,
    pub status_rect: Rect,
    pub nav_rect: Rect,
    pub home_rect: Rect,
    pub status_cache: Surface<'static>,
    pub nav_cache: Surface<'static>,
    pub home_cache: Surface<'static>,
    pub status_dirty: bool,
    pub nav_dirty: bool,
    pub home_dirty: bool,
    pub pressed: Option<PhoneHit>,
    pub home_intent: Option<PhoneIntent>,
    home_apps: alloc::vec::Vec<usize>,
    home_page: usize,
    pub recent_window: Option<(u32, alloc::string::String)>,
}

impl PhoneShell {
    pub fn new(screen: Size, s: Scale) -> Self {
        let mut p = Self {
            screen,
            s,
            status_rect: Rect::EMPTY,
            nav_rect: Rect::EMPTY,
            home_rect: Rect::EMPTY,
            status_cache: Surface::new(0, 0),
            nav_cache: Surface::new(0, 0),
            home_cache: Surface::new(0, 0),
            status_dirty: true,
            nav_dirty: true,
            home_dirty: true,
            pressed: None,
            home_intent: None,
            home_apps: alloc::vec::Vec::new(),
            home_page: 0,
            recent_window: None,
        };
        p.place(screen, s);
        p
    }

    pub fn place(&mut self, screen: Size, s: Scale) {
        self.screen = screen;
        self.s = s;
        let sh = s.px(STATUS_BAR_H);
        let nh = s.px(NAV_BAR_H);
        let nm = s.px(NAV_MARGIN);
        self.status_rect = Rect::new(0, 0, screen.w, sh);
        self.nav_rect = Rect::new(nm, screen.h - nm - nh, (screen.w - 2 * nm).max(1), nh);
        let top = sh;
        let bot = screen.h - s.px(NAV_RESERVE);
        self.home_rect = Rect::new(0, top, screen.w, (bot - top).max(1));
        self.status_dirty = true;
        self.nav_dirty = true;
        self.home_dirty = true;
    }

    pub fn nav_btn_rect(&self, btn: PhoneNavBtn) -> Rect {
        let pad = self.s.px(4);
        let inner_w = (self.nav_rect.w - 2 * pad).max(4);
        let slot = inner_w / 4;
        let idx = match btn {
            PhoneNavBtn::Home => 0,
            PhoneNavBtn::Apps => 1,
            PhoneNavBtn::Keyboard => 2,
            PhoneNavBtn::Action => 3,
        };
        Rect::new(pad + idx * slot, pad, slot, (self.nav_rect.h - 2 * pad).max(1))
    }

    pub fn home_anchor_rect(&self, index: usize) -> Rect {
        let pad = self.s.px(18);
        let gap = self.s.px(10);
        let half = (self.home_rect.w - 2 * pad - gap) / 2;
        match index {
            0 => Rect::new(pad, self.s.px(176), half, self.s.px(76)),
            1 => Rect::new(pad + half + gap, self.s.px(176), half, self.s.px(76)),
            _ => Rect::new(pad, self.s.px(268), self.home_rect.w - 2 * pad, self.s.px(82)),
        }
    }

    pub fn home_back_rect(&self) -> Rect {
        Rect::new(self.s.px(16), self.s.px(18), self.s.px(104), self.s.px(48))
    }

    pub fn home_page_rect(&self, direction: usize) -> Rect {
        let pad = self.s.px(16);
        let gap = self.s.px(8);
        let width = (self.home_rect.w - 2 * pad - gap) / 2;
        Rect::new(pad + direction as i32 * (width + gap), self.home_rect.h - self.s.px(58), width, self.s.px(44))
    }

    pub fn home_app_rect(&self, index: usize) -> Rect {
        let pad = self.s.px(16);
        Rect::new(pad, self.s.px(112) + index as i32 * self.s.px(82), self.home_rect.w - 2 * pad, self.s.px(70))
    }

    fn intent_indices(intent: PhoneIntent, apps: &[AppEntry]) -> alloc::vec::Vec<usize> {
        let names: &[&str] = match intent {
            PhoneIntent::Find => &["Files", "Photos", "Browser"],
            PhoneIntent::Create => &["Editor", "Calculator", "Arcade"],
            PhoneIntent::All => return (0..apps.len()).collect(),
        };
        names.iter().filter_map(|name| apps.iter().position(|a| a.name.eq_ignore_ascii_case(name))).collect()
    }

    pub fn open_intent(&mut self, intent: PhoneIntent, apps: &[AppEntry]) {
        self.home_intent = Some(intent);
        self.home_apps = Self::intent_indices(intent, apps);
        self.home_page = 0;
        self.home_dirty = true;
    }

    pub fn close_intent(&mut self) {
        self.home_intent = None;
        self.home_apps.clear();
        self.home_dirty = true;
    }

    pub fn set_home_page(&mut self, page: usize) {
        self.home_page = page;
        self.home_dirty = true;
    }

    pub fn set_recent_window(&mut self, recent: Option<(u32, alloc::string::String)>) {
        self.recent_window = recent;
        self.home_dirty = true;
    }

    pub fn hit_bars(&self, p: Point) -> Option<PhoneHit> {
        if self.status_rect.contains(p) {
            return Some(PhoneHit::StatusMenu);
        }
        if self.nav_rect.contains(p) {
            let l = Point::new(p.x - self.nav_rect.x, p.y - self.nav_rect.y);
            for btn in [
                PhoneNavBtn::Home,
                PhoneNavBtn::Apps,
                PhoneNavBtn::Keyboard,
                PhoneNavBtn::Action,
            ] {
                if self.nav_btn_rect(btn).contains(l) {
                    return Some(PhoneHit::Nav(btn));
                }
            }
        }
        None
    }

    pub fn hit_home(&self, p: Point) -> Option<PhoneHit> {
        if !self.home_rect.contains(p) {
            return None;
        }
        let l = Point::new(p.x - self.home_rect.x, p.y - self.home_rect.y);
        if self.home_intent.is_some() {
            if self.home_back_rect().contains(l) {
                return Some(PhoneHit::HomeBack);
            }
            let start = if self.home_intent == Some(PhoneIntent::All) { self.home_page * 5 } else { 0 };
            let end = if self.home_intent == Some(PhoneIntent::All) { (start + 5).min(self.home_apps.len()) } else { self.home_apps.len() };
            for (row, &app) in self.home_apps[start..end].iter().enumerate() {
                if self.home_app_rect(row).inset(self.s.px(2), self.s.px(2)).contains(l) {
                    return Some(PhoneHit::HomeApp(app));
                }
            }
            if self.home_intent == Some(PhoneIntent::All) {
                let page_count = self.home_apps.len().div_ceil(5);
                for direction in 0..2 {
                    let target = match direction {
                        0 if self.home_page > 0 => Some(self.home_page - 1),
                        1 if self.home_page + 1 < page_count => Some(self.home_page + 1),
                        _ => None,
                    };
                    if target.is_some() && self.home_page_rect(direction).contains(l) {
                        return target.map(PhoneHit::HomePage);
                    }
                }
            }
        } else {
            for (i, intent) in [PhoneIntent::Find, PhoneIntent::Create].into_iter().enumerate() {
                if self.home_anchor_rect(i).inset(self.s.px(2), self.s.px(2)).contains(l) {
                    return Some(PhoneHit::HomeIntent(intent));
                }
            }
            if self.recent_window.is_some() && self.home_anchor_rect(2).inset(self.s.px(2), self.s.px(2)).contains(l) {
                return Some(PhoneHit::HomeContinue);
            }
        }
        None
    }

    pub fn dirty_all(&mut self) {
        self.status_dirty = true;
        self.nav_dirty = true;
        self.home_dirty = true;
    }
}

pub(crate) struct PhoneRenderState<'a> {
    pub apps: &'a [AppEntry],
    pub active_title: Option<&'a str>,
    pub has_open_window: bool,
    pub window_count: usize,
    pub osk_open: bool,
    pub menu_open: bool,
    pub clock: ClockFace,
    pub status: Status,
}

pub(crate) fn render_phone_status(
    p: &mut PhoneShell,
    st: &PhoneRenderState<'_>,
    look: &Look,
    g: &mut GlyphCache,
    icons: &mut IconCache,
) {
    let size = p.status_rect.size();
    if p.status_cache.size() != size {
        p.status_cache = Surface::new(size.w, size.h);
    }
    p.status_dirty = false;
    let colors = look.ui.colors;
    let (px, pxf) = (|v: i32| look.px(v), |v: f32| look.pxf(v));
    let mut c = p.status_cache.canvas();
    c.clear(Color::TRANSPARENT);

    let bg = if look.dark {
        Color::rgba(10, 18, 22, 210)
    } else {
        Color::rgba(244, 249, 249, 215)
    };
    c.fill_rect(Rect::new(0, 0, size.w, size.h), bg);
    c.fill_rect(Rect::new(0, size.h - look.line, size.w, look.line), look.panel_border);

    // Left: Clock
    let (time_s, _) = st.clock.lines();
    let clock_r = Rect::new(px(12), 0, px(86), size.h);
    let ts = style(look, 14.0, colors.text);
    draw_text_elided(
        &mut c,
        g,
        &ts,
        Point::new(clock_r.x, baseline(&ts, 0, size.h)),
        time_s.as_str(),
        clock_r.w as f32,
    );

    // Center: active app title or vibeOS pill
    let title = st.active_title.unwrap_or("vibeOS");
    let center_r = Rect::new(px(98), 0, (size.w - px(208)).max(px(40)), size.h);
    text_centered(&mut c, g, &style(look, 13.0, colors.text_dim), center_r, title);

    // Right: compact CPU & RAM bars + menu icon
    let right_x = size.w - px(106);
    if st.menu_open || p.pressed == Some(PhoneHit::StatusMenu) {
        let pill = Rect::new(right_x - px(4), px(4), px(102), size.h - px(8));
        c.fill_rounded_rect(pill, pxf(9.0), colors.accent_soft);
    }
    let mem = (st.status.mem_used.min(st.status.mem_total).saturating_mul(100))
        .checked_div(st.status.mem_total)
        .unwrap_or(0) as i32;
    for (k, v) in [st.status.cpu.min(100) as i32, mem].iter().enumerate() {
        let gx = right_x + px(4) + k as i32 * px(26);
        let icon = if k == 0 { Icon::Cpu } else { Icon::Memory };
        icons.draw_centered(&mut c, icon, Rect::new(gx, 0, px(14), size.h), px(13), colors.text_dim);
        let tw = px(4);
        let track = Rect::new(gx + px(16), px(8), tw, size.h - px(16));
        c.fill_rounded_rect(track, tw as f32 * 0.5, look.btn_press);
        let h = (track.h * *v / 100).clamp(if *v > 0 { px(2) } else { 0 }, track.h);
        let col = if *v >= 90 {
            colors.danger
        } else if *v >= 70 {
            colors.warning
        } else {
            colors.accent
        };
        c.fill_rounded_rect(Rect::new(track.x, track.bottom() - h, track.w, h), tw as f32 * 0.5, col);
    }
    let menu_r = Rect::new(size.w - px(38), 0, px(30), size.h);
    icons.draw_centered(
        &mut c,
        Icon::Power,
        menu_r,
        px(16),
        if st.menu_open { colors.accent } else { colors.text },
    );
}

pub(crate) fn render_phone_nav(
    p: &mut PhoneShell,
    st: &PhoneRenderState<'_>,
    look: &Look,
    g: &mut GlyphCache,
    icons: &mut IconCache,
) {
    let size = p.nav_rect.size();
    if p.nav_cache.size() != size {
        p.nav_cache = Surface::new(size.w, size.h);
    }
    p.nav_dirty = false;
    let colors = look.ui.colors;
    let (px, pxf) = (|v: i32| look.px(v), |v: f32| look.pxf(v));
    let btn_rects = [
        p.nav_btn_rect(PhoneNavBtn::Home),
        p.nav_btn_rect(PhoneNavBtn::Apps),
        p.nav_btn_rect(PhoneNavBtn::Keyboard),
        p.nav_btn_rect(PhoneNavBtn::Action),
    ];
    let pressed_hit = p.pressed;
    let mut c = p.nav_cache.canvas();
    c.clear(Color::TRANSPARENT);

    let full = Rect::new(0, 0, size.w, size.h);
    let rad = pxf(18.0);
    c.fill_rounded_rect(full, rad, look.panel_bg);
    c.stroke_rounded_rect(full, rad, look.line as f32, look.panel_border);

    let btns = [
        (PhoneNavBtn::Home, Icon::Home, "Home", !st.has_open_window),
        (PhoneNavBtn::Apps, Icon::Grid, "Apps", false),
        (PhoneNavBtn::Keyboard, Icon::Edit, "Keys", st.osk_open),
        (
            PhoneNavBtn::Action,
            if st.has_open_window { Icon::Close } else { Icon::Power },
            if st.has_open_window { "Close" } else { "Power" },
            st.menu_open && !st.has_open_window,
        ),
    ];

    for ((btn, icon, label, active), r) in btns.into_iter().zip(btn_rects) {
        let pressed = pressed_hit == Some(PhoneHit::Nav(btn));
        if pressed {
            c.fill_rounded_rect(r, pxf(13.0), look.btn_press);
        } else if active {
            c.fill_rounded_rect(r, pxf(13.0), colors.accent_soft);
        }
        let fg = if active {
            colors.accent
        } else if btn == PhoneNavBtn::Action && st.has_open_window {
            colors.danger
        } else {
            colors.text
        };
        let icon_r = Rect::new(r.x, r.y + px(2), r.w, px(22));
        icons.draw_centered(&mut c, icon, icon_r, px(18), fg);

        // Small badge count on Apps button when windows are open
        if btn == PhoneNavBtn::Apps && st.window_count > 0 {
            let mut b: Buf<8> = Buf::new();
            let _ = write!(b, "{}", st.window_count);
            let badge = Rect::new(r.x + r.w / 2 + px(8), r.y + px(2), px(15), px(13));
            c.fill_rounded_rect(badge, pxf(6.5), colors.accent);
            text_centered(&mut c, g, &style(look, 9.5, colors.on_accent), badge, b.as_str());
        }

        let lbl_r = Rect::new(r.x, r.y + px(24), r.w, px(14));
        text_centered(&mut c, g, &style(look, 10.0, if active { colors.accent } else { colors.text_dim }), lbl_r, label);
    }
}

pub(crate) fn render_phone_home(
    p: &mut PhoneShell,
    st: &PhoneRenderState<'_>,
    look: &Look,
    g: &mut GlyphCache,
    icons: &mut IconCache,
) {
    let size = p.home_rect.size();
    if p.home_cache.size() != size {
        p.home_cache = Surface::new(size.w, size.h);
    }
    p.home_dirty = false;
    let colors = look.ui.colors;
    let (px, pxf) = (|v: i32| look.px(v), |v: f32| look.pxf(v));
    let pressed_hit = p.pressed;
    let back = p.home_back_rect();
    let app_start = if p.home_intent == Some(PhoneIntent::All) { p.home_page * 5 } else { 0 };
    let app_end = if p.home_intent == Some(PhoneIntent::All) { (app_start + 5).min(p.home_apps.len()) } else { p.home_apps.len() };
    let visible_apps = &p.home_apps[app_start..app_end];
    let app_items: alloc::vec::Vec<Rect> = visible_apps.iter().enumerate().map(|(row, _)| p.home_app_rect(row)).collect();
    let page_buttons = [p.home_page_rect(0), p.home_page_rect(1)];
    let page_count = p.home_apps.len().div_ceil(5);
    let home_page = p.home_page;
    let anchors = [p.home_anchor_rect(0), p.home_anchor_rect(1), p.home_anchor_rect(2)];
    let mut c = p.home_cache.canvas();
    c.clear(Color::TRANSPARENT);

    if let Some(intent) = p.home_intent {
        let label = match intent {
            PhoneIntent::Find => "Inicio  /  Encontrar",
            PhoneIntent::Create => "Inicio  /  Crear",
            PhoneIntent::All => "Inicio  /  Aplicaciones",
        };
        if pressed_hit == Some(PhoneHit::HomeBack) {
            c.fill_rounded_rect(back, pxf(22.0), look.btn_press);
        }
        text_centered(&mut c, g, &style(look, 14.0, colors.accent), back, "‹  Inicio");
        let heading = Rect::new(px(16), px(72), size.w - px(32), px(34));
        text_centered(&mut c, g, &style(look, 22.0, colors.text), heading, label);
        for (row, &app_index) in visible_apps.iter().enumerate() {
            let Some(app) = st.apps.get(app_index) else { continue };
            let item = app_items[row];
            if pressed_hit == Some(PhoneHit::HomeApp(app_index)) {
                c.fill_rounded_rect(item.inset(px(2), px(2)), pxf(22.0), look.btn_press);
            }
            let node = Rect::new(item.x + px(8), item.y + (item.h - px(44)) / 2, px(44), px(44));
            let (bg, fg) = app_tint(app_index, look.dark);
            c.fill_rounded_rect(node, pxf(22.0), bg);
            icons.draw_centered(&mut c, app.icon, node, px(22), fg);
            let text = Rect::new(node.right() + px(12), item.y, item.right() - node.right() - px(18), item.h);
            text_centered(&mut c, g, &style(look, 17.0, colors.text), text, &app.name);
            let line_y = item.bottom() - px(1);
            c.stroke_rect(Rect::new(item.x + px(64), line_y, item.w - px(76), px(1)), 1, colors.border);
        }
        if intent == PhoneIntent::All {
            for (direction, &button) in page_buttons.iter().enumerate() {
                let available = if direction == 0 { home_page > 0 } else { home_page + 1 < page_count };
                let label = match direction { 0 => "‹  Anterior", _ => "Siguiente  ›" };
                let color = if available { colors.accent } else { colors.text_disabled };
                c.fill_rounded_rect(button, pxf(20.0), if pressed_hit == Some(PhoneHit::HomePage(if direction == 0 { home_page.saturating_sub(1) } else { home_page + 1 })) { look.btn_press } else { colors.control });
                text_centered(&mut c, g, &style(look, 12.0, color), button, label);
            }
            let mut page_label: Buf<24> = Buf::new();
            let _ = write!(page_label, "{} / {}", home_page + 1, page_count.max(1));
            let page_status = Rect::new(px(128), size.h - px(70), size.w - px(256), px(24));
            text_centered(&mut c, g, &style(look, 10.0, colors.text_dim), page_status, page_label.as_str());
        } else {
            let route = Rect::new(px(20), size.h - px(52), size.w - px(40), px(28));
            text_centered(&mut c, g, &style(look, 11.0, colors.text_dim), route, "Elige una herramienta para continuar");
        }
        return;
    }

    // The home scene is one quiet field: recent work is the focus, intent anchors are fixed.
    let heading = Rect::new(px(18), px(24), size.w - px(36), px(42));
    text_centered(&mut c, g, &style(look, 23.0, colors.text), heading, "¿Qué quieres hacer?");
    let focus = Rect::new(px(22), px(82), size.w - px(44), px(62));
    let mut focus_label: Buf<96> = Buf::new();
    if let Some((_, title)) = &p.recent_window {
        let _ = write!(focus_label, "Retomar  ·  {}", title);
    } else {
        let _ = write!(focus_label, "Tu espacio está listo");
    }
    text_centered(&mut c, g, &style(look, 15.0, colors.accent), focus, focus_label.as_str());

    // Three stable touch anchors are connected by a light, static contour.
    let [find, create, resume] = anchors;
    let center_x = size.w as f32 * 0.5;
    let mut fibers = Path::new();
    fibers.move_to(center_x, pxf(150.0));
    fibers.cubic_to(center_x - pxf(14.0), pxf(162.0), find.x as f32 + find.w as f32 * 0.5, find.y as f32 - pxf(12.0), find.x as f32 + find.w as f32 * 0.5, find.y as f32);
    fibers.move_to(center_x, pxf(150.0));
    fibers.cubic_to(center_x + pxf(14.0), pxf(162.0), create.x as f32 + create.w as f32 * 0.5, create.y as f32 - pxf(12.0), create.x as f32 + create.w as f32 * 0.5, create.y as f32);
    fibers.move_to(center_x, pxf(150.0));
    fibers.cubic_to(center_x, pxf(205.0), center_x, resume.y as f32 - pxf(18.0), center_x, resume.y as f32);
    c.stroke_path(&fibers, pxf(1.4), if look.dark { Color::rgba(92, 224, 207, 78) } else { Color::rgba(12, 135, 124, 70) });

    for (rect, label, detail, hit) in [
        (find, "Encontrar", "archivos · fotos · web", PhoneHit::HomeIntent(PhoneIntent::Find)),
        (create, "Crear", "texto · cálculo · juego", PhoneHit::HomeIntent(PhoneIntent::Create)),
    ] {
        let pressed = pressed_hit == Some(hit);
        let fill = if pressed { look.btn_press } else if look.dark { Color::rgba(255, 255, 255, 12) } else { Color::rgba(12, 135, 124, 12) };
        c.fill_rounded_rect(rect, pxf(28.0), fill);
        c.stroke_rounded_rect(rect, pxf(28.0), pxf(1.0), if look.dark { Color::rgba(92, 224, 207, 92) } else { Color::rgba(12, 135, 124, 82) });
        let title = Rect::new(rect.x + px(10), rect.y + px(8), rect.w - px(20), px(30));
        let hint = Rect::new(rect.x + px(8), rect.y + px(40), rect.w - px(16), px(24));
        text_centered(&mut c, g, &style(look, 17.0, colors.text), title, label);
        text_centered(&mut c, g, &style(look, 10.5, colors.text_dim), hint, detail);
    }
    let resume_fill = if pressed_hit == Some(PhoneHit::HomeContinue) { look.btn_press } else if look.dark { Color::rgba(92, 224, 207, 20) } else { Color::rgba(12, 135, 124, 18) };
    c.fill_rounded_rect(resume, pxf(30.0), resume_fill);
    let resume_color = if p.recent_window.is_some() { colors.accent } else { colors.border };
    c.stroke_rounded_rect(resume, pxf(30.0), pxf(1.2), resume_color);
    let resume_title = Rect::new(resume.x + px(18), resume.y + px(8), resume.w - px(36), px(32));
    let resume_hint = Rect::new(resume.x + px(18), resume.y + px(42), resume.w - px(36), px(24));
    let resume_text = if p.recent_window.is_some() { colors.text } else { colors.text_dim };
    text_centered(&mut c, g, &style(look, 17.0, resume_text), resume_title, "Continuar");
    let hint = p.recent_window.as_ref().map_or("Sin tarea reciente", |(_, name)| name.as_str());
    text_centered(&mut c, g, &style(look, 11.0, colors.text_dim), resume_hint, hint);
}

pub(crate) fn blit_surface(c: &mut Canvas<'_>, src: &Surface<'static>, at: Point) {
    if src.width() > 0 && src.height() > 0 {
        c.blit(&src.view(), src.bounds(), at, BlitMode::Over);
    }
}
