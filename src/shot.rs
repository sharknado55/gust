//! The screens and reading them.

use crate::pic::{Pic, Rect};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::*;

#[derive(Clone, Copy, Debug)]
pub struct Screen { pub at: Rect, pub work: Rect, pub scale: f32 }

/// The screens of this PC, or pretended ones for tests that nobody should see: `GUST_SCREENS=x,y,width,height,scale;...`
pub fn screens() -> Vec<Screen> {
    if let Some(p) = pretended() { return p.clone() }
    unsafe extern "system" fn one(m: HMONITOR, _: HDC, _: *mut RECT, to: LPARAM) -> BOOL {
        let all = &mut *(to.0 as *mut Vec<Screen>);
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let (mut x, mut y) = (96, 96);
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
        if GetMonitorInfoW(m, &mut i).as_bool() { all.push(Screen { at: i.rcMonitor.into(), work: i.rcWork.into(), scale: x as f32 / 96.0 }) }
        TRUE
    }
    let mut all: Vec<Screen> = Vec::new();
    unsafe { let _ = EnumDisplayMonitors(None, None, Some(one), LPARAM(&mut all as *mut _ as isize)); }
    all
}

pub fn pretended() -> Option<&'static Vec<Screen>> {
    static P: std::sync::OnceLock<Option<Vec<Screen>>> = std::sync::OnceLock::new();
    P.get_or_init(|| {
        let text = std::env::var("GUST_SCREENS").ok()?;
        let all: Vec<Screen> = text.split(';').filter_map(|s| {
            let n: Vec<f32> = s.split(',').filter_map(|n| n.trim().parse().ok()).collect();
            if n.len() != 5 { return None }
            let at = Rect::new(n[0] as i32, n[1] as i32, n[2] as i32, n[3] as i32);
            Some(Screen { at, work: Rect { h: at.h - (40.0 * n[4]) as i32, ..at }, scale: n[4] })
        }).collect();
        (!all.is_empty()).then_some(all)
    }).as_ref()
}

pub fn everything(screens: &[Screen]) -> Rect { screens.iter().fold(Rect::default(), |a, s| a.with(&s.at)) }
/// The screen a point is on, or the first one.
pub fn screen_at(screens: &[Screen], p: (i32, i32)) -> Screen {
    screens.iter().find(|s| s.at.has(p)).or(screens.first()).copied().unwrap_or(Screen { at: Rect::new(0, 0, 640, 480), work: Rect::new(0, 0, 640, 480), scale: 1.0 })
}

/// Everything on all screens. The corner of `all` is the corner of the picture. DXGI duplication would be faster, but one that
/// was just opened gives an empty picture while nothing on the screen moves, and one that stays open costs all the time.
pub fn read(all: Rect) -> Option<Pic> {
    let mut pic = Pic::new(all.w, all.h)?;
    if pretended().is_some() { pattern(&mut pic); return Some(pic) }
    let done = unsafe {
        let screen = GetDC(None);
        let done = BitBlt(pic.dc, 0, 0, all.w, all.h, screen, all.x, all.y, SRCCOPY);
        ReleaseDC(None, screen);
        done
    };
    pic.flush();
    done.ok().map(|_| pic)
}

/// What the pretended screens show.
fn pattern(pic: &mut Pic) {
    let w = pic.w;
    for (i, p) in pic.px_mut().iter_mut().enumerate() {
        let (x, y) = (i as i32 % w, i as i32 / w);
        let check = if (x / 40 + y / 40) % 2 == 0 { 24 } else { 0 };
        *p = 0xFF00_0000 | ((x * 200 / w + check) as u32) << 16 | ((y % 256 / 2 + 60 + check) as u32) << 8 | (200 - x * 120 / w) as u32;
    }
}
