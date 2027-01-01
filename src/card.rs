//! The small picture in the corner after a snip. A click opens it for drawing on, the cross or a drag to the
//! right or down sends it away. It never takes the focus and is left out of
//! the next snip.

use crate::pic::{Image, Pic, Rect};
use crate::look;
use crate::motion::{Clock, Spring, SOFT};
use crate::signs::{self, Sign};
use crate::shot::Screen;
use crate::text::{self, How, BOLD, PLAIN};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const MOVE: usize = 3;
const REST: usize = 4;
/// The mouse is no longer over the window.
const LEFT: u32 = 0x02A3;

/// The button is down on the card: where that was, where the card was then, and two earlier places of the pointer with their
/// times, which give its speed.
struct Held { from: (i32, i32), start: (f32, f32), moved: bool, cross: bool, early: (i64, (i32, i32)), late: (i64, (i32, i32)) }

pub struct Card { pub window: HWND, pub image: Option<Image>, pic: Option<Pic>, at: Rect, begun: i64, leaving: bool, scale: f32,
    /// How far it was dragged, and whether it is on its way out from there.
    x: Spring, y: Spring, gone: bool, held: Option<Held>, warm: Spring, clock: Clock }

impl Card {
    pub fn new() -> Result<Card> { unsafe {
        let window = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED, w!("GustCard"), w!("Gust"), WS_POPUP, 0, 0, 0, 0, None, None, None, None)?;
        let _ = SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE);
        Ok(Card { window, image: None, pic: None, at: Rect::default(), begun: 0, leaving: false, scale: 1.0, x: Spring::new(0.0, SOFT), y: Spring::new(0.0, SOFT), gone: false, held: None, warm: Spring::new(0.0, SOFT), clock: Clock::default() })
    } }

    pub fn show(&mut self, screen: Screen, image: Option<Image>, title: &str, line: &str) {
        let s = screen.scale;
        let d = |n: f32| (n * s).round() as i32;
        let (w, h) = (d(if image.is_some() { 336.0 } else { 300.0 }), d(if image.is_some() { 96.0 } else { 76.0 }));
        let Some(mut p) = Pic::new(w, h) else { return };
        p.fill(p.whole(), look::paper());
        let mut left = d(20.0);
        if let Some(i) = &image {
            let (bw, bh) = (d(112.0), d(72.0));
            let k = (bw as f32 / i.w as f32).min(bh as f32 / i.h as f32).min(s);
            let (iw, ih) = (((i.w as f32 * k) as i32).max(2), ((i.h as f32 * k) as i32).max(2));
            p.round(Rect::new(d(12.0), d(12.0), bw, bh), 12.0 * s, look::table(), 255);
            p.shrink(i, Rect::new(d(12.0) + (bw - iw) / 2, d(12.0) + (bh - ih) / 2, iw, ih), if k < s { 8.0 * s } else { 2.0 * s });
            left = d(140.0);
        }
        let middle = h / 2;
        text::write(&mut p, title, Rect::new(left, middle - d(23.0), w - left - d(42.0), d(24.0)), 16.0 * s, BOLD, look::ink(), How::Left);
        text::write(&mut p, line, Rect::new(left, middle + d(1.0), w - left - d(16.0), d(22.0)), 13.0 * s, PLAIN, look::quiet(), How::Left);
        p.edge(p.whole(), 24.0 * s, s.max(1.0), look::ink(), 38);
        p.cut_round(24.0 * s);
        self.at = Rect::new(screen.work.right() - w - d(16.0), screen.work.bottom() - h - d(16.0), w, h);
        self.pic = Some(p);
        self.image = image;
        self.scale = s;
        self.leaving = false;
        self.gone = false;
        self.let_go();
        for s in [&mut self.x, &mut self.y, &mut self.warm] { s.jump(0.0) }
        self.clock.stop();
        self.draw_cross();
        self.begun = crate::keys::now();
        self.place();
        unsafe {
            let _ = SetWindowPos(self.window, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            SetTimer(self.window, MOVE, 10, None);
            SetTimer(self.window, REST, 5000, None);
        }
    }

    /// Comes up from below within a fifth of a second and sinks again. True once it has arrived.
    fn place(&mut self) -> bool { unsafe {
        let Some(p) = &self.pic else { return true };
        let mut f = 1; let _ = windows::Win32::System::Performance::QueryPerformanceFrequency(&mut f);
        let t = ((crate::keys::now() - self.begun) as f32 / f as f32 / 0.2).min(1.0);
        let up = if self.leaving { 1.0 - t * t } else { 1.0 - (1.0 - t).powi(3) };
        let far = (self.x.at / self.at.w as f32).max(self.y.at / self.at.h as f32).clamp(0.0, 1.0);
        let seen = up * (1.0 - far * far * if self.held.is_some() { 0.7 } else { 1.0 });
        let at = POINT { x: self.at.x + self.x.at.round() as i32, y: self.at.y + self.y.at.round() as i32 + ((1.0 - up) * 20.0 * self.scale) as i32 };
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: (seen * 255.0) as u8, AlphaFormat: AC_SRC_ALPHA as u8 };
        let _ = UpdateLayeredWindow(self.window, None, Some(&at), Some(&SIZE { cx: p.w, cy: p.h }), p.dc, Some(&POINT::default()), COLORREF(0), Some(&blend), ULW_ALPHA);
        t >= 1.0
    } }

    fn let_go(&mut self) { if self.held.take().is_some() && crate::shot::pretended().is_none() { unsafe { let _ = ReleaseCapture(); } } }
    pub fn hide(&mut self) {
        if self.pic.is_none() { return }
        self.let_go();
        unsafe { let _ = KillTimer(self.window, MOVE); let _ = KillTimer(self.window, REST); let _ = ShowWindow(self.window, SW_HIDE); }
        self.pic = None;
        self.image = None;
    }
    fn leave(&mut self) {
        if self.leaving { return }
        self.leaving = true;
        self.begun = crate::keys::now();
        unsafe { let _ = KillTimer(self.window, REST); SetTimer(self.window, MOVE, 10, None); }
    }

    fn cross(&self) -> Rect { let n = (28.0 * self.scale).round() as i32; let e = (10.0 * self.scale).round() as i32; Rect::new(self.at.w - e - n, e, n, n) }
    /// The cross lies on plain ground inside the round corner, so it can be drawn again at any time.
    fn draw_cross(&mut self) {
        let (r, s, warm) = (self.cross(), self.scale, self.warm.at.clamp(0.0, 1.0));
        let Some(p) = &mut self.pic else { return };
        p.fill(r, look::paper());
        p.round(r, r.h as f32, look::ink(), (warm * 40.0) as u32);
        signs::draw(p, Sign::Close, r, 18.0 * s, look::ink(), 150 + (warm * 105.0) as u32);
        p.flush();
    }
    fn wake(&mut self) { unsafe { SetTimer(self.window, MOVE, 10, None); } }
    fn tick(&mut self) {
        let dt = self.clock.tick();
        let warm = self.warm.step(dt);
        if warm { self.draw_cross() }
        let moving = self.x.step(dt) | self.y.step(dt);
        let there = self.place();
        if self.gone && !moving || self.leaving && there { return self.hide() }
        if there && !moving && !warm { self.clock.stop(); unsafe { let _ = KillTimer(self.window, MOVE); } }
    }
    /// Where the pointer is on the screen.
    fn pointer(&self, l: LPARAM) -> (i32, i32) {
        let pair = |n: isize| (n as i16 as i32, (n >> 16) as i16 as i32);
        if crate::shot::pretended().is_none() { return pair(unsafe { GetMessagePos() } as isize) }
        let p = pair(l.0);
        (self.at.x + self.x.at.round() as i32 + p.0, self.at.y + self.y.at.round() as i32 + p.1)
    }
    fn drag(&mut self, p: (i32, i32)) {
        let Some(h) = &mut self.held else { return };
        let (dx, dy) = ((p.0 - h.from.0) as f32, (p.1 - h.from.1) as f32);
        if !h.moved && dx.abs().max(dy.abs()) < 5.0 * self.scale { return }
        h.moved = true;
        let now = crate::keys::now();
        if crate::keys::seconds(now - h.late.0) > 0.05 { h.early = h.late; h.late = (now, p) }
        // It follows to the right and down. The other ways it only gives a little.
        let give = |n: f32| if n < 0.0 { n * 0.12 } else { n };
        self.x.jump(h.start.0 + give(dx));
        self.y.jump(h.start.1 + give(dy));
        self.warm.goal = 0.0;
        self.wake();
        self.place();
    }
    /// Far enough or quick enough, and it is gone. Otherwise it goes back to its place.
    fn drop(&mut self, p: (i32, i32), h: Held) {
        let s = self.scale;
        let time = crate::keys::seconds(crate::keys::now() - h.early.0).max(0.01);
        let quick = |a: i32, b: i32| if time < 0.2 { (a - b) as f32 / time } else { 0.0 };
        let right = (self.x.at / (80.0 * s)).max(if self.x.at > 0.0 { quick(p.0, h.early.1 .0) / (600.0 * s) } else { 0.0 });
        let down = (self.y.at / (40.0 * s)).max(if self.y.at > 0.0 { quick(p.1, h.early.1 .1) / (600.0 * s) } else { 0.0 });
        (self.x.goal, self.y.goal) = (0.0, 0.0);
        if right.max(down) >= 1.0 {
            self.gone = true;
            if right >= down { self.x.goal = self.at.w as f32 * 1.1; self.y.goal = self.y.at } else { self.y.goal = self.at.h as f32 * 1.1; self.x.goal = self.x.at }
            // Already past the end: no way back.
            self.x.goal = self.x.goal.max(self.x.at);
            self.y.goal = self.y.goal.max(self.y.at);
            unsafe { let _ = KillTimer(self.window, REST); }
        }
        self.clock.stop();
        self.wake();
    }

    /// True for a click that wants the picture.
    pub fn event(&mut self, msg: u32, w: WPARAM, l: LPARAM) -> (bool, Option<LRESULT>) { unsafe {
        let real = crate::shot::pretended().is_none();
        let p = (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32);
        match msg {
            WM_TIMER if w.0 == MOVE => self.tick(),
            WM_TIMER => {
                // It waits as long as the pointer rests on it or holds it.
                let mut p = POINT::default();
                let _ = GetCursorPos(&mut p);
                if self.held.is_some() || self.at.has((p.x, p.y)) { SetTimer(self.window, REST, 1000, None); } else { self.leave() }
            }
            WM_SETCURSOR => {
                let mut c = POINT::default();
                let _ = GetCursorPos(&mut c);
                let hand = self.image.is_some() || self.cross().has((c.x - self.at.x, c.y - self.at.y));
                SetCursor(LoadCursorW(None, if hand { IDC_HAND } else { IDC_ARROW }).unwrap_or_default());
                return (false, Some(LRESULT(1)));
            }
            WM_MOUSEACTIVATE => return (false, Some(LRESULT(MA_NOACTIVATE as isize))),
            _ if (self.gone || self.leaving) && matches!(msg, WM_LBUTTONDOWN | WM_MOUSEMOVE | WM_LBUTTONUP | WM_RBUTTONUP) => {}
            WM_LBUTTONDOWN => {
                let (at, now) = (self.pointer(l), crate::keys::now());
                self.held = Some(Held { from: at, start: (self.x.at.max(0.0), self.y.at.max(0.0)), moved: false, cross: self.cross().has(p), early: (now, at), late: (now, at) });
                if real { SetCapture(self.window); }
            }
            WM_MOUSEMOVE => {
                if real { let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.window, dwHoverTime: 0 }); }
                let goal = if self.cross().has(p) { 1.0 } else { 0.0 };
                if goal != self.warm.goal { self.warm.goal = goal; self.wake() }
                let at = self.pointer(l);
                self.drag(at);
            }
            LEFT => { self.warm.goal = 0.0; self.wake() }
            WM_LBUTTONUP => {
                let at = self.pointer(l);
                // Taken before the capture ends, because its end counts as letting go without a click.
                let Some(h) = self.held.take() else { return (false, Some(LRESULT(0))) };
                if real { let _ = ReleaseCapture(); }
                if h.moved { self.drop(at, h) }
                else if h.cross { if self.cross().has(p) { self.leave() } }
                else if self.image.is_some() { return (true, Some(LRESULT(0))) }
                else { self.leave() }
            }
            WM_CAPTURECHANGED => if self.held.take().is_some() { self.x.goal = 0.0; self.y.goal = 0.0; self.clock.stop(); self.wake() },
            WM_RBUTTONUP => self.leave(),
            _ => return (false, None),
        }
        (false, Some(LRESULT(0)))
    } }
    pub fn seen(&self) -> Option<Image> { self.pic.as_ref().map(|p| { p.flush(); Image { w: p.w, h: p.h, px: p.px().to_vec(), clear: true } }) }
}
