//! The menu of the icon beside the clock.

use crate::look;
use crate::motion::{Clock, Spring, SOFT};
use crate::pic::{Image, Pic, Rect};
use crate::shot::Screen;
use crate::text::{self, How, BOLD, PLAIN};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const MOVE: usize = 1;
/// The mouse is no longer over the window.
const LEFT: u32 = 0x02A3;
/// A number for each thing to do, its name and its key. 0 is a line between groups.
const ITEMS: [(usize, &str, &str); 15] = [(1, "Snip", "PrtScn"), (2, "Full screen", "Ctrl + PrtScn"), (3, "Snip in 3 seconds", ""), (4, "Snip in 10 seconds", ""), (0, "", ""),
    (5, "Draw on the copied picture", ""), (7, "Open the folder", ""), (0, "", ""),
    (FOLDER, "Save to a folder", ""), (PREVIEW, "Show a preview", ""), (SOUND, "Sound", ""), (START, "Start with Windows", ""), (0, "", ""), (8, "Settings", ""), (9, "Quit", "")];
pub const FOLDER: usize = 6;
pub const PREVIEW: usize = 10;
pub const SOUND: usize = 11;
pub const START: usize = 12;
/// The things that are switches, in the order `show` and `set` take them.
const SWITCHES: [usize; 4] = [FOLDER, PREVIEW, SOUND, START];
pub type Switches = [bool; 4];

pub struct Menu { pub window: HWND, open: bool, leaving: bool, at: Rect, scale: f32, over: Option<usize>, clock: Clock, seen: Spring, light: Spring, place: Spring, knobs: [Spring; 4] }

impl Menu {
    pub fn new() -> Result<Menu> { unsafe {
        let window = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED, w!("GustMenu"), w!("Gust"), WS_POPUP, 0, 0, 0, 0, None, None, None, None)?;
        let still = || Spring::new(0.0, SOFT);
        Ok(Menu { window, open: false, leaving: false, at: Rect::default(), scale: 1.0, over: None, clock: Clock::default(), seen: still(), light: still(), place: still(), knobs: [still(); 4] })
    } }
    fn d(&self, n: f32) -> i32 { (n * self.scale).round() as i32 }
    /// Where an item is, seen from the corner of the menu.
    fn row(&self, i: usize) -> Rect {
        let y: f32 = 8.0 + ITEMS[..i].iter().map(|t| if t.0 == 0 { 13.0 } else { 36.0 }).sum::<f32>();
        Rect::new(self.d(8.0), self.d(y), self.at.w - 2 * self.d(8.0), self.d(if ITEMS[i].0 == 0 { 13.0 } else { 36.0 }))
    }

    pub fn show(&mut self, screen: Screen, p: (i32, i32), on: Switches) {
        self.scale = screen.scale;
        self.at.w = self.d(272.0);
        self.at.h = self.row(ITEMS.len() - 1).bottom() + self.d(8.0);
        let (w, h, gap, edge) = (self.at.w, self.at.h, self.d(10.0), self.d(8.0));
        // Above the pointer if there is room, and never over the edge of the screen.
        let y = if p.1 - gap - h >= screen.work.y { p.1 - gap - h } else { p.1 + gap };
        self.at.x = (p.0 - w / 2).min(screen.work.right() - w - edge).max(screen.work.x + edge);
        self.at.y = y.min(screen.work.bottom() - h - edge).max(screen.work.y + edge);
        for (k, on) in self.knobs.iter_mut().zip(on) { k.jump(on as i32 as f32) }
        self.over = None;
        self.light.jump(0.0);
        self.seen = Spring::from(0.0, 1.0, SOFT);
        self.leaving = false;
        self.open = true;
        self.clock.stop();
        self.frame();
        unsafe {
            let _ = SetWindowPos(self.window, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            // With the focus it hears the keys, and it knows when a click goes elsewhere.
            if crate::shot::pretended().is_none() { let _ = SetForegroundWindow(self.window); }
        }
        self.wake();
    }
    pub fn hide(&mut self) {
        if !self.open { return }
        self.open = false;
        unsafe { let _ = KillTimer(self.window, MOVE); let _ = ShowWindow(self.window, SW_HIDE); }
    }
    fn leave(&mut self) { if self.open && !self.leaving { self.leaving = true; self.seen.goal = 0.0; self.wake() } }
    fn wake(&mut self) { unsafe { SetTimer(self.window, MOVE, 10, None); } }
    pub fn set(&mut self, on: Switches) { for (k, on) in self.knobs.iter_mut().zip(on) { k.goal = on as i32 as f32 } self.wake() }

    fn go(&mut self, to: Option<usize>) {
        if to == self.over { return }
        if let Some(i) = to { if self.light.at < 0.05 { self.place.jump(self.row(i).y as f32) } else { self.place.goal = self.row(i).y as f32 } }
        self.over = to;
        self.light.goal = if to.is_some() { 1.0 } else { 0.0 };
        self.wake();
    }
    fn step(&mut self, by: usize) {
        let n = ITEMS.len();
        let mut i = self.over.unwrap_or(if by == 1 { n - 1 } else { 0 });
        loop { i = (i + by) % n; if ITEMS[i].0 != 0 { break } }
        self.go(Some(i))
    }

    fn draw(&self) -> Option<Pic> {
        let mut b = Pic::new(self.at.w, self.at.h)?;
        let (s, ink) = (self.scale, look::ink());
        b.fill(b.whole(), look::paper());
        let first = self.row(0);
        b.round(Rect { y: self.place.at.round() as i32, ..first }, 12.0 * s, ink, (self.light.at.clamp(0.0, 1.0) * 34.0) as u32);
        for (i, (id, name, key)) in ITEMS.iter().enumerate() {
            let r = self.row(i);
            if *id == 0 { b.veil(Rect::new(r.x + self.d(12.0), r.y + r.h / 2, r.w - 2 * self.d(12.0), self.d(1.0).max(1)), ink, 34); continue }
            let inner = Rect { x: r.x + self.d(12.0), w: r.w - 2 * self.d(12.0), ..r };
            text::write(&mut b, name, inner, 14.0 * s, if *id == 1 { BOLD } else { PLAIN }, ink, How::Left);
            if !key.is_empty() {
                let w = text::width(key, 12.0 * s, PLAIN).ceil() as i32 + 1;
                text::write(&mut b, key, Rect { x: inner.right() - w, w, ..r }, 12.0 * s, PLAIN, look::quiet(), How::Left);
            }
            if let Some(n) = SWITCHES.iter().position(|s| s == id) {
                let on = self.knobs[n].at.clamp(0.0, 1.0);
                let (w, h) = (self.d(34.0), self.d(20.0));
                let k = Rect::new(inner.right() - w, r.y + (r.h - h) / 2, w, h);
                b.round(k, h as f32, ink, 50 + (on * 205.0) as u32);
                let n = self.d(14.0);
                let m = (h - n) / 2;
                b.round(Rect::new(k.x + m + (on * (w - n - 2 * m) as f32).round() as i32, k.y + m, n, n), n as f32, look::paper(), 255);
            }
        }
        b.edge(b.whole(), 20.0 * s, s.max(1.0), ink, 38);
        b.cut_round(20.0 * s);
        Some(b)
    }
    fn frame(&self) { unsafe {
        let Some(p) = self.draw() else { return };
        p.flush();
        let seen = self.seen.at.clamp(0.0, 1.0);
        let at = POINT { x: self.at.x, y: self.at.y + ((1.0 - seen) * 10.0 * self.scale) as i32 };
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: (seen * 255.0) as u8, AlphaFormat: AC_SRC_ALPHA as u8 };
        let _ = UpdateLayeredWindow(self.window, None, Some(&at), Some(&SIZE { cx: p.w, cy: p.h }), p.dc, Some(&POINT::default()), COLORREF(0), Some(&blend), ULW_ALPHA);
    } }

    /// The number of the chosen thing, or 0.
    fn choose(&mut self, i: Option<usize>) -> usize {
        let Some(i) = i.filter(|_| !self.leaving) else { return 0 };
        let id = ITEMS[i].0;
        // A switch stays in view, everything else goes away at once and is not in the way of a snip.
        if id != 0 && !SWITCHES.contains(&id) { self.hide() }
        id
    }
    pub fn event(&mut self, msg: u32, w: WPARAM, l: LPARAM) -> (usize, Option<LRESULT>) {
        if !self.open { return (0, None) }
        let p = (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32);
        let under = |m: &Menu| (0..ITEMS.len()).find(|i| ITEMS[*i].0 != 0 && m.row(*i).has(p));
        let mut done = 0;
        match msg {
            WM_TIMER => {
                let dt = self.clock.tick();
                let on = self.seen.step(dt) | self.light.step(dt) | self.place.step(dt) | self.knobs.iter_mut().fold(false, |on, k| on | k.step(dt));
                if self.leaving && self.seen.at < 0.02 { self.hide(); return (0, Some(LRESULT(0))) }
                if on { self.frame() } else { self.clock.stop(); unsafe { let _ = KillTimer(self.window, MOVE); } }
            }
            WM_ACTIVATE if w.0 & 0xFFFF == 0 => self.leave(),
            WM_MOUSEMOVE => {
                let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.window, dwHoverTime: 0 };
                if crate::shot::pretended().is_none() { unsafe { let _ = TrackMouseEvent(&mut t); } }
                let to = under(self);
                self.go(to)
            }
            LEFT => self.go(None),
            WM_LBUTTONUP | WM_RBUTTONUP => { let i = under(self); done = self.choose(i) }
            WM_KEYDOWN => match VIRTUAL_KEY(w.0 as u16) {
                VK_ESCAPE => self.leave(),
                VK_DOWN | VK_TAB => self.step(1),
                VK_UP => self.step(ITEMS.len() - 1),
                VK_RETURN | VK_SPACE => done = self.choose(self.over),
                _ => {}
            },
            WM_SETCURSOR => { unsafe { SetCursor(LoadCursorW(None, IDC_ARROW).unwrap_or_default()); } return (0, Some(LRESULT(1))) }
            _ => return (0, None),
        }
        (done, Some(LRESULT(0)))
    }
    pub fn seen(&self) -> Option<Image> { if !self.open { return None } self.draw().map(|p| { p.flush(); Image { w: p.w, h: p.h, px: p.px().to_vec(), clear: true } }) }
}
