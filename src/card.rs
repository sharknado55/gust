//! The small picture in the corner after a snip. A click opens it for drawing on. It never takes the focus and is left out of
//! the next snip.

use crate::pic::{Image, Pic, Rect};
use crate::look;
use crate::shot::Screen;
use crate::text::{self, How, BOLD, PLAIN};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const MOVE: usize = 3;
const REST: usize = 4;

pub struct Card { pub window: HWND, pub image: Option<Image>, pic: Option<Pic>, at: Rect, begun: i64, leaving: bool, scale: f32 }

impl Card {
    pub fn new() -> Result<Card> { unsafe {
        let window = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED, w!("GustCard"), w!("Gust"), WS_POPUP, 0, 0, 0, 0, None, None, None, None)?;
        let _ = SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE);
        Ok(Card { window, image: None, pic: None, at: Rect::default(), begun: 0, leaving: false, scale: 1.0 })
    } }

    pub fn show(&mut self, screen: Screen, image: Option<Image>, title: &str, line: &str) {
        let s = screen.scale;
        let d = |n: f32| (n * s).round() as i32;
        let (w, h) = (d(if image.is_some() { 320.0 } else { 300.0 }), d(if image.is_some() { 96.0 } else { 76.0 }));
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
        text::write(&mut p, title, Rect::new(left, middle - d(23.0), w - left - d(16.0), d(24.0)), 16.0 * s, BOLD, look::ink(), How::Left);
        text::write(&mut p, line, Rect::new(left, middle + d(1.0), w - left - d(16.0), d(22.0)), 13.0 * s, PLAIN, look::quiet(), How::Left);
        p.edge(p.whole(), 24.0 * s, s.max(1.0), look::ink(), 38);
        p.cut_round(24.0 * s);
        self.at = Rect::new(screen.work.right() - w - d(16.0), screen.work.bottom() - h - d(16.0), w, h);
        self.pic = Some(p);
        self.image = image;
        self.scale = s;
        self.leaving = false;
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
        let at = POINT { x: self.at.x, y: self.at.y + ((1.0 - up) * 20.0 * self.scale) as i32 };
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: (up * 255.0) as u8, AlphaFormat: AC_SRC_ALPHA as u8 };
        let _ = UpdateLayeredWindow(self.window, None, Some(&at), Some(&SIZE { cx: p.w, cy: p.h }), p.dc, Some(&POINT::default()), COLORREF(0), Some(&blend), ULW_ALPHA);
        t >= 1.0
    } }

    pub fn hide(&mut self) {
        if self.pic.is_none() { return }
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

    /// True for a click that wants the picture.
    pub fn event(&mut self, msg: u32, w: WPARAM) -> (bool, Option<LRESULT>) { unsafe {
        match msg {
            WM_TIMER if w.0 == MOVE => if self.place() { if self.leaving { self.hide() } else { let _ = KillTimer(self.window, MOVE); } },
            WM_TIMER => {
                // It waits as long as the pointer rests on it.
                let mut p = POINT::default();
                let _ = GetCursorPos(&mut p);
                if self.at.has((p.x, p.y)) { SetTimer(self.window, REST, 1000, None); } else { self.leave() }
            }
            WM_SETCURSOR => { SetCursor(LoadCursorW(None, if self.image.is_some() { IDC_HAND } else { IDC_ARROW }).unwrap_or_default()); return (false, Some(LRESULT(1))) }
            WM_MOUSEACTIVATE => return (false, Some(LRESULT(MA_NOACTIVATE as isize))),
            WM_LBUTTONUP => { if self.image.is_some() { return (true, Some(LRESULT(0))) } self.leave() }
            WM_RBUTTONUP => self.leave(),
            _ => return (false, None),
        }
        (false, Some(LRESULT(0)))
    } }
    pub fn seen(&self) -> Option<Image> { self.pic.as_ref().map(|p| { p.flush(); Image { w: p.w, h: p.h, px: p.px().to_vec(), clear: true } }) }
}
