//! The frozen screen with its bar: rectangle, freeform, window, full screen. The windows wait hidden. Reading the screen takes
//! two or three frames, so a press first shows a dark veil and the bar, which Windows leaves out of what is read. The frozen
//! picture, just as dark, then takes their place without anyone noticing.

use crate::keys;
use crate::look;
use crate::motion::{moves, Clock, Drop, Spring, POP, SOFT};
use crate::pic::{around, covered, mix, Image, Pic, Rect};
use crate::shot::{everything, read, screen_at, screens, Screen};
use crate::signs::{self, Sign};
use crate::text::{self, How, PLAIN};
use std::sync::atomic::Ordering::Relaxed;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const AREA: u32 = 0;
pub const FREE: u32 = 1;
pub const WINDOW: u32 = 2;
const BUTTONS: [(Sign, &str); 5] = [(Sign::Area, "Rectangle"), (Sign::Free, "Freeform"), (Sign::Window, "Window"), (Sign::Full, "Full screen"), (Sign::Close, "Close")];

pub struct Overlay {
    pub window: HWND, pub veil: HWND, front: HWND, open: Option<Open>,
    /// Whether Windows can leave the veil out of a picture (since version 2004). Before that the picture comes first.
    early: bool,
}

struct Open {
    shot: Pic, back: Pic, all: Rect, bar: Rect, scale: f32, mode: u32,
    hover: Option<usize>, down: Option<usize>,
    /// Where the drag began and is now, and the way between them for a freeform snip.
    drag: Option<((i32, i32), (i32, i32))>, path: Vec<(f32, f32)>,
    windows: Option<Vec<(Rect, Vec<Rect>)>>, over: Rect,
    before: HWND, active: bool,
    /// When it opened, and how often it had to ask for the front.
    since: i64, asked: u32,
    // What moves. The first picture is complete without any of it.
    clock: Clock, ticking: bool,
    /// How far above its place the bar still is.
    above: Spring, chosen: Drop, warm: [Spring; 5],
    /// The name of a button: where it is, how visible, and which one.
    name_at: Spring, name_seen: Spring, name: usize,
    /// The frame around a window glides to the next one.
    glide: Option<[Spring; 4]>,
    /// The end: since when, and what lights up.
    leaving: Option<(i64, Rect)>, dim: f32, flash: Rect,
}

/// What an event ended in.
pub enum End { Not, Leave(u32), Took(Image), Gone }

const TICK: usize = 1;
const FRONT: usize = 2;

impl Overlay {
    pub fn new() -> Result<Overlay> { unsafe {
        let window = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, w!("GustOverlay"), w!("Gust"), WS_POPUP, 0, 0, 0, 0, None, None, None, None)?;
        let yes = TRUE;
        let _ = DwmSetWindowAttribute(window, DWMWA_TRANSITIONS_FORCEDISABLED, &yes as *const _ as *const _, 4);
        let veil = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED, w!("GustOverlay"), w!("Gust"), WS_POPUP, 0, 0, 0, 0, None, None, None, None)?;
        let front = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT, w!("GustOverlay"), w!("Gust"), WS_POPUP, 0, 0, 0, 0, None, None, None, None)?;
        let _ = SetLayeredWindowAttributes(veil, COLORREF(0), 128, LWA_ALPHA);
        for w in [veil, front] { let _ = DwmSetWindowAttribute(w, DWMWA_TRANSITIONS_FORCEDISABLED, &yes as *const _ as *const _, 4); }
        // `GUST_SEEN` is for measuring only: a second program can see the veil then, and it is in the picture.
        let early = std::env::var_os("GUST_SEEN").is_some() || SetWindowDisplayAffinity(veil, WDA_EXCLUDEFROMCAPTURE).is_ok() && SetWindowDisplayAffinity(front, WDA_EXCLUDEFROMCAPTURE).is_ok();
        cloak(window, true);
        cloak(veil, true);
        Ok(Overlay { window, veil, front, open: None, early })
    } }
    pub fn is_open(&self) -> bool { self.open.is_some() }

    /// The dark and the bar, before the screen is read.
    unsafe fn cover(&self, all: Rect, bar: Rect, scale: f32, mode: u32) {
        let _ = SetWindowPos(self.veil, HWND_TOPMOST, all.x, all.y, all.w, all.h, SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOREDRAW | SWP_NOCOPYBITS);
        let dc = GetDC(self.veil);
        // Together with its half transparency this is the dark of `compose`.
        SetDCBrushColor(dc, COLORREF(0x140E0A));
        FillRect(dc, &Rect::new(0, 0, all.w, all.h).win(), HBRUSH(GetStockObject(DC_BRUSH).0));
        ReleaseDC(self.veil, dc);
        if let (Some(none), Some(back)) = (Pic::new(1, 1), Pic::new(bar.w, bar.h)) {
            let mut o = Open::new(none, back, all, Rect { x: 0, y: 0, ..bar }, scale, mode);
            o.above.jump(0.0);
            o.draw_bar();
            o.back.cut_round(bar.h as f32);
            let up = if moves() { o.d(14.0) } else { 0 };
            let at = POINT { x: all.x + bar.x, y: all.y + bar.y - up };
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            let _ = UpdateLayeredWindow(self.front, None, Some(&at), Some(&SIZE { cx: bar.w, cy: bar.h }), o.back.dc, Some(&POINT::default()), COLORREF(0), Some(&blend), ULW_ALPHA);
            let _ = SetWindowPos(self.front, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
        let _ = GdiFlush();
        cloak(self.veil, false);
        // Reading the screen holds up Windows' drawing. Without this wait the veil sometimes came two frames late.
        let _ = DwmFlush();
    }
    unsafe fn uncover(&self) { let _ = ShowWindow(self.front, SW_HIDE); let _ = ShowWindow(self.veil, SW_HIDE); cloak(self.veil, true) }

    /// The one path that has to be fast. With `quiet` everything happens but nothing is shown.
    pub fn show(&mut self, mode: u32, quiet: bool) -> bool { unsafe {
        let begun = keys::now();
        let screens = screens();
        let all = everything(&screens);
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        if crate::shot::pretended().is_some() { p = POINT { x: screens[0].at.x + 5, y: screens[0].at.y + 5 } }
        let s: Screen = screen_at(&screens, (p.x, p.y));
        let d = |n: f32| (n * s.scale).round() as i32;
        let bar = Rect::new(s.at.x - all.x + (s.at.w - d(244.0)) / 2, s.at.y - all.y + d(16.0), d(244.0), d(52.0));
        let before = GetForegroundWindow();
        if self.early && !quiet { self.cover(all, bar, s.scale, mode) }
        let covered = keys::now();
        let (Some(shot), Some(back)) = (read(all), Pic::new(all.w, all.h)) else { self.uncover(); return false };
        let read = keys::now();
        let mut open = Open::new(shot, back, all, bar, s.scale, mode);
        open.before = before;
        open.compose(open.back.whole());
        let drawn = keys::now();
        let _ = SetWindowPos(self.window, HWND_TOPMOST, all.x, all.y, all.w, all.h, SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOREDRAW | SWP_NOCOPYBITS);
        let dc = GetDC(self.window);
        let _ = BitBlt(dc, 0, 0, all.w, all.h, open.back.dc, 0, 0, SRCCOPY);
        ReleaseDC(self.window, dc);
        let _ = GdiFlush();
        let _ = ValidateRect(self.window, None);
        self.open = Some(open);
        if quiet { self.close(); return true }
        cloak(self.window, false);
        // Only now, so there is no frame without the dark.
        self.uncover();
        let shown = keys::now();
        keys::OPEN.store(true, Relaxed);
        if crate::shot::pretended().is_none() {
            let _ = ClipCursor(None);
            forward(self.window, 0);
            SetTimer(self.window, FRONT, 40, None);
        }
        if let Some(o) = &mut self.open { o.wake(self.window) }
        if let Some(to) = std::env::var_os("GUST_TRACE") {
            use std::io::Write;
            let mut f = 0; let _ = windows::Win32::System::Performance::QueryPerformanceFrequency(&mut f);
            let press = keys::PRESSED.load(Relaxed);
            let ms = |t: i64| (t - press) as f64 * 1e3 / f as f64;
            if let Ok(mut file) = std::fs::OpenOptions::new().append(true).create(true).open(to) {
                let _ = writeln!(file, "{press} message {:.2} covered {:.2} read {:.2} drawn {:.2} shown {:.2}", ms(begun), ms(covered), ms(read), ms(drawn), ms(shown));
            }
        }
        true
    } }

    /// True while the picture only fades away.
    pub fn leaving(&self) -> bool { self.open.as_ref().is_some_and(|o| o.leaving.is_some()) }
    /// Lets the desktop come back softly. What was taken lights up for a moment.
    pub fn fade(&mut self) {
        let window = self.window;
        let Some(o) = &mut self.open else { return };
        if !moves() { return self.close() }
        keys::OPEN.store(false, Relaxed);
        o.leaving = Some((keys::now(), o.flash));
        o.wake(window);
    }

    pub fn close(&mut self) {
        let Some(open) = self.open.take() else { return };
        keys::OPEN.store(false, Relaxed);
        cloak(self.window, true);
        unsafe {
            let _ = KillTimer(self.window, TICK);
            let _ = KillTimer(self.window, FRONT);
            let front = GetForegroundWindow() == self.window;
            let _ = ShowWindow(self.window, SW_HIDE);
            if front && !open.before.is_invalid() { let _ = SetForegroundWindow(open.before); }
        }
    }
    /// The whole picture, as it was when the key was pressed.
    pub fn whole(&mut self) -> Option<Image> { self.open.as_ref().map(|o| o.shot.image(o.shot.whole())) }
    pub fn mode(&self) -> u32 { self.open.as_ref().map_or(0, |o| o.mode) }
    /// For tests: what the window shows.
    pub fn seen(&mut self) -> Option<Image> { self.open.as_ref().map(|o| o.back.image(o.back.whole())) }

    pub fn event(&mut self, msg: u32, w: WPARAM, l: LPARAM) -> (End, Option<LRESULT>) {
        let window = self.window;
        let Some(o) = &mut self.open else { return (End::Not, None) };
        let p = (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32);
        let real = crate::shot::pretended().is_none();
        if o.leaving.is_some() && !matches!(msg, WM_ERASEBKGND | WM_PAINT | WM_TIMER | WM_SETCURSOR) { return (End::Not, None) }
        let end = unsafe { match msg {
            WM_TIMER => if w.0 == FRONT { o.hold(window) } else { o.tick(window) },
            WM_ERASEBKGND => return (End::Not, Some(LRESULT(1))),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let _ = BeginPaint(window, &mut ps);
                let r: Rect = ps.rcPaint.into();
                let _ = EndPaint(window, &ps);
                o.compose(r);
                // Windows notes which area changed and reads the pixels a little later, when the next paint may already be there.
                // It then shows the new one inside the old area only, and a border that is moving out is cut off. So the area
                // is wider than what changed, by more than the mouse moves in that time.
                let r = if o.drag.is_some() || o.glide.is_some() { r.grow(o.d(400.0)).cut(&o.back.whole()) } else { r };
                let dc = GetDC(window);
                let _ = BitBlt(dc, r.x, r.y, r.w, r.h, o.back.dc, r.x, r.y, SRCCOPY);
                ReleaseDC(window, dc);
                End::Not
            }
            WM_SETCURSOR => {
                let mut c = POINT::default();
                let _ = GetCursorPos(&mut c);
                let on_bar = o.drag.is_none() && o.bar.has((c.x - o.all.x, c.y - o.all.y));
                SetCursor(LoadCursorW(None, if on_bar || o.mode == WINDOW { IDC_ARROW } else { IDC_CROSS }).unwrap_or_default());
                return (End::Not, Some(LRESULT(1)));
            }
            WM_ACTIVATE => {
                if w.0 & 0xFFFF != 0 { o.active = true; End::Not } else if o.active && !o.young() { End::Leave(o.mode) } else { End::Not }
            }
            WM_MOUSEMOVE => { o.moved(window, p); End::Not }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                if let Some(b) = o.button(p) { o.down = Some(b); o.redraw_bar(window) }
                else if o.mode == WINDOW { o.moved(window, p); o.drag = Some((p, p)) }
                else if !o.bar.has(p) {
                    if real { SetCapture(window); }
                    o.drag = Some((p, p));
                    o.path = vec![(p.0 as f32, p.1 as f32)];
                    o.redraw_bar(window);
                }
                End::Not
            }
            WM_LBUTTONUP => {
                if real { let _ = ReleaseCapture(); }
                match (o.down.take(), o.drag.take()) {
                    (Some(b), _) => { o.redraw_bar(window); if o.button(p) == Some(b) { o.choose(window, b) } else { End::Not } }
                    (_, Some((from, _))) => o.finish(window, from, p),
                    _ => End::Not,
                }
            }
            WM_RBUTTONUP => if o.drag.is_some() { o.stop_drag(window); End::Not } else { End::Leave(o.mode) },
            WM_KEYDOWN => match VIRTUAL_KEY(w.0 as u16) {
                VK_ESCAPE => End::Leave(o.mode),
                VK_TAB => { let n = if GetKeyState(VK_SHIFT.0 as i32) < 0 { 2 } else { 1 }; o.choose(window, ((o.mode + n) % 3) as usize) }
                VK_1 | VK_2 | VK_3 | VK_4 => o.choose(window, w.0 - VK_1.0 as usize),
                VK_RETURN | VK_F => o.choose(window, 3),
                _ => End::Not,
            },
            _ => return (End::Not, None),
        } };
        (end, Some(LRESULT(0)))
    }
}

/// Windows lets only the program with the last input come forward. An empty one is enough, except where a game has locked the
/// front. Then the overlay joins the input of the game for a moment.
unsafe fn forward(window: HWND, tries: u32) {
    SendInput(&[INPUT { r#type: INPUT_MOUSE, ..Default::default() }], size_of::<INPUT>() as i32);
    if SetForegroundWindow(window).as_bool() && GetForegroundWindow() == window || tries < 2 { return }
    let game = GetForegroundWindow();
    let (theirs, ours) = (GetWindowThreadProcessId(game, None), GetCurrentThreadId());
    if theirs == 0 || theirs == ours || IsHungAppWindow(game).as_bool() { return }
    if AttachThreadInput(ours, theirs, true).as_bool() {
        let _ = BringWindowToTop(window);
        let _ = SetForegroundWindow(window);
        let _ = AttachThreadInput(ours, theirs, false);
    }
}

fn cloak(window: HWND, on: bool) { let v = BOOL::from(on); unsafe { let _ = DwmSetWindowAttribute(window, DWMWA_CLOAK, &v as *const _ as *const _, 4); } }

impl Open {
    fn new(shot: Pic, back: Pic, all: Rect, bar: Rect, scale: f32, mode: u32) -> Open {
        Open { shot, back, all, bar, scale, mode, hover: None, down: None, drag: None, path: vec![], windows: None, over: Rect::default(), before: HWND::default(), active: false, since: keys::now(), asked: 0,
            clock: Clock::default(), ticking: false, above: Spring::from(if moves() { 1.0 } else { 0.0 }, 0.0, POP), chosen: Drop::new(mode as f32), warm: [Spring::new(0.0, SOFT); 5],
            name_at: Spring::new(0.0, SOFT), name_seen: Spring::new(0.0, SOFT), name: 0, glide: None, leaving: None, dim: 1.0, flash: Rect::default() }
    }
    fn d(&self, n: f32) -> i32 { (n * self.scale).round() as i32 }
    fn place(&self, i: usize) -> Rect { Rect::new(self.bar.x + self.d(4.0) + i as i32 * self.d(48.0), self.bar.y + self.d(4.0), self.d(44.0), self.d(44.0)) }
    fn button(&self, p: (i32, i32)) -> Option<usize> { if self.drag.is_some() { None } else { (0..BUTTONS.len()).find(|i| self.place(*i).has(p)) } }
    /// Everything the bar and the name below it can cover.
    fn bar_all(&self) -> Rect { let b = self.bar.grow(self.d(16.0)); Rect { x: b.x - self.d(30.0), w: b.w + self.d(60.0), h: b.h + self.d(30.0), ..b } }

    fn wake(&mut self, window: HWND) { if !self.ticking { self.ticking = true; self.clock.stop(); unsafe { SetTimer(window, TICK, 10, None); } } }
    fn young(&self) -> bool { keys::seconds(keys::now() - self.since) < 1.0 }
    /// A game in a window without a border may keep the mouse inside it, take the front back or put itself on top again.
    /// The overlay stays above it, and in the first second it does not give the front away.
    unsafe fn hold(&mut self, window: HWND) -> End {
        if self.leaving.is_some() { return End::Not }
        let front = GetForegroundWindow();
        if front == window || front == self.before { let _ = ClipCursor(None); }
        let mut above = GetWindow(window, GW_HWNDPREV).unwrap_or_default();
        while !above.is_invalid() && above != self.before { above = GetWindow(above, GW_HWNDPREV).unwrap_or_default() }
        if !above.is_invalid() { let _ = SetWindowPos(window, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); }
        if front == window { return End::Not }
        // Another window, such as Start, came because the user wanted it.
        if self.active && front != self.before && !front.is_invalid() { return End::Leave(self.mode) }
        if self.young() {
            forward(window, self.asked);
            self.asked += 1;
            return End::Not;
        }
        if self.active { End::Leave(self.mode) } else { End::Not }
    }
    fn tick(&mut self, window: HWND) -> End {
        let dt = self.clock.tick();
        if let Some((since, _)) = self.leaving {
            let t = keys::seconds(keys::now() - since) / 0.13;
            if t >= 1.0 { return End::Gone }
            self.dim = (1.0 - t) * (1.0 - t);
            let all = self.back.whole();
            self.redraw(window, all);
            return End::Not;
        }
        let mut bar = self.above.step(dt) | self.chosen.step(dt) | self.name_at.step(dt) | self.name_seen.step(dt);
        for w in &mut self.warm { bar |= w.step(dt) }
        if bar { self.redraw_bar(window) }
        let old = self.trace_of(&self.chosen());
        let mut frame = false;
        if let Some(g) = &mut self.glide { for s in g { frame |= s.step(dt) } }
        if frame { let new = self.trace_of(&self.chosen()); self.redraw(window, old); self.redraw(window, new) }
        if !bar && !frame { self.ticking = false; unsafe { let _ = KillTimer(window, TICK); } }
        End::Not
    }
    /// Windows never asks windows on pretended screens to paint, so there it is done at once.
    fn redraw(&mut self, window: HWND, r: Rect) { if crate::shot::pretended().is_some() { self.compose(r) } else if !r.empty() { unsafe { let _ = InvalidateRect(window, Some(&r.win()), false); } } }

    fn redraw_bar(&mut self, window: HWND) { let r = self.bar_all(); self.redraw(window, r) }

    fn size_label(&self, s: &Rect) -> Rect {
        let (w, h, gap) = (self.d(108.0), self.d(28.0), self.d(8.0));
        let x = (s.right() - w).clamp(0, (self.all.w - w).max(0));
        let y = if s.bottom() + gap + h <= self.all.h { s.bottom() + gap } else { (s.bottom() - gap - h).max(0) };
        Rect::new(x, y, w, h)
    }
    fn chosen(&self) -> Rect {
        match (self.mode, self.drag) {
            (AREA, Some((a, b))) => Rect::between(a, b).cut(&self.back.whole()),
            (WINDOW, _) => self.glide.map_or(self.over, |g| { let g = g.map(|s| s.at.round() as i32); Rect::new(g[0], g[1], g[2] - g[0], g[3] - g[1]).cut(&self.back.whole()) }),
            _ => Rect::default(),
        }
    }
    fn trace_of(&self, r: &Rect) -> Rect { if r.empty() { *r } else { r.grow(3).with(&self.size_label(r)) } }

    fn moved(&mut self, window: HWND, p: (i32, i32)) {
        let old = self.trace_of(&self.chosen());
        if self.mode == WINDOW && self.down.is_none() {
            let over = if self.bar.has(p) { Rect::default() } else { self.window_at(p) };
            if over != self.over {
                self.over = over;
                if over.empty() { self.glide = None } else {
                    let to = [over.x, over.y, over.right(), over.bottom()].map(|v| v as f32);
                    let d = 14.0 * self.scale;
                    match &mut self.glide {
                        Some(g) => for (s, t) in g.iter_mut().zip(to) { s.goal = t },
                        None => self.glide = Some([Spring::from(to[0] + d, to[0], SOFT), Spring::from(to[1] + d, to[1], SOFT), Spring::from(to[2] - d, to[2], SOFT), Spring::from(to[3] - d, to[3], SOFT)]),
                    }
                }
                let new = self.trace_of(&self.chosen());
                self.redraw(window, old);
                self.redraw(window, new);
                self.wake(window);
            }
        } else if let Some((_, now)) = &mut self.drag {
            if *now == p { return }
            *now = p;
            if self.mode == AREA { let new = self.trace_of(&self.chosen()); self.redraw(window, old.with(&new)) }
            else {
                let last = *self.path.last().unwrap_or(&(0.0, 0.0));
                let next = (p.0 as f32, p.1 as f32);
                self.path.push(next);
                self.redraw(window, around(&[last, next], 4.0 * self.scale));
            }
        }
        let hover = self.button(p);
        if hover != self.hover {
            self.hover = hover;
            for (i, w) in self.warm.iter_mut().enumerate() { w.goal = if hover == Some(i) { 1.0 } else { 0.0 } }
            self.name_seen.goal = if hover.is_some() { 1.0 } else { 0.0 };
            if let Some(i) = hover { self.name = i; if self.name_seen.at < 0.05 { self.name_at.jump(i as f32) } else { self.name_at.goal = i as f32 } }
            self.wake(window);
        }
    }
    fn stop_drag(&mut self, window: HWND) { self.drag = None; self.path.clear(); { let all = self.back.whole(); self.redraw(window, all) } }

    fn choose(&mut self, window: HWND, b: usize) -> End {
        match b {
            0..=2 => { self.mode = b as u32; self.over = Rect::default(); self.glide = None; self.chosen.go(b as f32); self.stop_drag(window); self.wake(window); End::Not }
            3 => { self.flash = self.shot.whole(); End::Took(self.shot.image(self.shot.whole())) }
            _ => End::Leave(self.mode),
        }
    }

    fn finish(&mut self, window: HWND, from: (i32, i32), to: (i32, i32)) -> End {
        match self.mode {
            AREA => {
                let r = Rect::between(from, to).cut(&self.shot.whole());
                if r.w < 3 || r.h < 3 { self.stop_drag(window); return End::Not }
                self.flash = r;
                End::Took(self.shot.image(r))
            }
            FREE => {
                let r = around(&self.path, 0.0).cut(&self.shot.whole());
                if r.w < 3 || r.h < 3 { self.stop_drag(window); return End::Not }
                let mut image = self.shot.image(r);
                cut_out(&mut image, &self.path, (r.x, r.y));
                End::Took(image)
            }
            _ => if self.over.empty() { End::Not } else { self.flash = self.over; End::Took(self.shot.image(self.over)) },
        }
    }

    /// The window below a point, as they lay when the key was pressed.
    fn window_at(&mut self, p: (i32, i32)) -> Rect {
        if self.windows.is_none() { self.windows = Some(windows_of(self.all)) }
        let whole = self.back.whole();
        self.windows.iter().flatten().find(|(r, parts)| r.has(p) && (parts.is_empty() || parts.iter().any(|q| q.has(p)))).map(|(r, _)| r.cut(&whole)).unwrap_or_else(|| {
            let s = screen_at(&screens(), (p.0 + self.all.x, p.1 + self.all.y)).at;
            Rect::new(s.x - self.all.x, s.y - self.all.y, s.w, s.h).cut(&whole)
        })
    }

    /// Draws a part of what is seen.
    fn compose(&mut self, r: Rect) {
        let r = r.cut(&self.back.whole());
        if r.empty() { return }
        self.back.clip(r);
        let w = self.back.w;
        let clear = self.chosen();
        for y in r.y..r.bottom() {
            let at = (y * w + r.x) as usize..(y * w + r.right()) as usize;
            let from = &self.shot.px()[at.clone()];
            let to = unsafe { std::slice::from_raw_parts_mut(self.back.px_mut().as_mut_ptr().add(at.start), at.len()) };
            if self.dim >= 1.0 { for (t, f) in to.iter_mut().zip(from) { *t = (f >> 1 & 0x7F7F7F) + 0x05070A } }
            else {
                let k = (self.dim * 255.0) as u32;
                for (t, f) in to.iter_mut().zip(from) { *t = mix(*f, (f >> 1 & 0x7F7F7F) + 0x05070A, k) }
            }
            let c = clear.cut(&Rect::new(r.x, y, r.w, 1));
            if !c.empty() { let (a, b) = ((c.x - r.x) as usize, (c.right() - r.x) as usize); to[a..b].copy_from_slice(&from[a..b]) }
        }
        let s = self.scale;
        if let Some((_, flash)) = self.leaving {
            let light = (self.dim * 150.0) as u32;
            if light > 0 { self.back.veil(flash, 0xFFFFFF, light) }
            return;
        }
        if !clear.empty() {
            let (o, n) = (clear.grow(self.d(1.5).max(1)), self.d(1.5).max(1));
            for side in [Rect { h: n, ..o }, Rect { y: o.bottom() - n, h: n, ..o }, Rect { w: n, ..o }, Rect { x: o.right() - n, w: n, ..o }] { self.back.fill(side, 0xFFFFFF) }
            let l = self.size_label(&clear);
            if !l.cut(&r).empty() {
                self.pill(l);
                let size = if self.mode == WINDOW { self.over } else { clear };
                text::write(&mut self.back, &format!("{} × {}", size.w, size.h), l, 13.0 * s, PLAIN, look::ink(), How::Middle);
            }
        }
        if self.mode == FREE && self.path.len() > 1 { self.back.line(&self.path, 2.0 * s, 0xFFFFFF, 255, false) }
        // Out of the way while a snip is being drawn.
        if self.drag.is_none() && !self.bar_all().cut(&r).empty() { self.draw_bar() }
    }

    fn pill(&mut self, r: Rect) {
        self.back.round(r, r.h as f32, look::paper(), 255);
        self.back.edge(r, r.h as f32, self.scale.max(1.0), look::ink(), 34);
    }

    fn draw_bar(&mut self) {
        let s = self.scale;
        let up = (self.above.at * 14.0 * s).round() as i32;
        let (ink, paper) = (look::ink(), look::paper());
        self.pill(Rect { y: self.bar.y - up, ..self.bar });
        let first = Rect { y: self.place(0).y - up, ..self.place(0) };
        let step = 48.0 * s;
        let (a, b) = (self.chosen.left.at.min(self.chosen.right.at), self.chosen.left.at.max(self.chosen.right.at));
        // The longer it gets, the thinner.
        let thin = ((b - a).min(1.5) * 5.0 * s) as i32;
        self.back.round(Rect::new(first.x + (a * step).round() as i32, first.y + thin, first.w + ((b - a) * step).round() as i32, first.h - 2 * thin), first.h as f32, ink, 255);
        for (i, (sign, _)) in BUTTONS.iter().enumerate() {
            let b = Rect { x: self.place(i).x, ..first };
            let on = self.chosen.covers(i as f32);
            let light = (self.warm[i].at.clamp(0.0, 1.0) * (1.0 - on) * if self.down == Some(i) { 60.0 } else { 34.0 }) as u32;
            if light > 0 { self.back.round(b, b.h as f32, ink, light) }
            signs::draw(&mut self.back, *sign, b, 26.0 * s, mix(ink, paper, (on * 255.0) as u32), 255);
        }
        let seen = self.name_seen.at.clamp(0.0, 1.0);
        if seen > 0.02 {
            let w = (text::width(BUTTONS[self.name].1, 13.0 * s, PLAIN) + 24.0 * s) as i32;
            let n = Rect::new(first.x + (self.name_at.at * step) as i32 + (first.w - w) / 2, self.bar.bottom() - up + self.d(8.0 - 5.0 * (1.0 - seen)), w, self.d(28.0));
            self.back.round(n, n.h as f32, paper, (seen * 255.0) as u32);
            if seen > 0.4 { text::write(&mut self.back, BUTTONS[self.name].1, n, 13.0 * s, PLAIN, mix(paper, ink, (seen * 255.0) as u32), How::Middle) }
        }
    }
}

/// Makes everything outside of a closed line see-through.
fn cut_out(image: &mut Image, path: &[(f32, f32)], corner: (i32, i32)) {
    let w = image.w as usize;
    let (mut cover, mut hits) = (vec![0.0f32; w], Vec::new());
    let line = [path.to_vec()];
    for y in 0..image.h as usize {
        covered(&line, (corner.0, corner.1 + y as i32), &mut cover, &mut hits);
        for (p, c) in image.px[y * w..(y + 1) * w].iter_mut().zip(&cover) {
            let a = (c.min(1.0) * 255.0).round() as u32;
            *p = if a == 0 { 0 } else { a << 24 | *p & 0xFFFFFF };
        }
    }
    image.clear = true;
}

/// The frame a window seems to have, without its invisible border.
pub fn frame(w: HWND) -> Rect { unsafe {
    let mut r = RECT::default();
    if DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, size_of::<RECT>() as u32).is_err() { let _ = GetWindowRect(w, &mut r); }
    r.into()
} }

/// All visible windows from front to back, measured from the corner of `all`. Some are cut to a shape, whose parts are listed too.
fn windows_of(all: Rect) -> Vec<(Rect, Vec<Rect>)> { unsafe {
    if crate::shot::pretended().is_some() { return vec![(Rect::new(300, 200, 500, 300), vec![]), (Rect::new(100, 100, 900, 700), vec![])] }
    unsafe extern "system" fn one(w: HWND, to: LPARAM) -> BOOL { (*(to.0 as *mut Vec<HWND>)).push(w); TRUE }
    let mut found: Vec<HWND> = Vec::new();
    let _ = EnumWindows(Some(one), LPARAM(&mut found as *mut _ as isize));
    let me = std::process::id();
    let mut out = Vec::new();
    for w in found {
        if !IsWindowVisible(w).as_bool() || IsIconic(w).as_bool() { continue }
        let mut whose = 0;
        GetWindowThreadProcessId(w, Some(&mut whose));
        // Windows that let every click through are not seen as windows by anyone.
        if whose == me || GetWindowLongPtrW(w, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT.0 != 0 { continue }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(w, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4);
        if cloaked != 0 { continue }
        let f = frame(w);
        if f.w < 8 || f.h < 8 { continue }
        let f = Rect::new(f.x - all.x, f.y - all.y, f.w, f.h);
        let mut parts = Vec::new();
        let region = CreateRectRgn(0, 0, 0, 0);
        if GetWindowRgn(w, region).0 > 1 {
            let mut at = RECT::default();
            let _ = GetWindowRect(w, &mut at);
            let size = GetRegionData(region, 0, None);
            let mut data = vec![0u32; size as usize / 4 + 1];
            if size > 0 && GetRegionData(region, size, Some(data.as_mut_ptr() as *mut _)) > 0 {
                let d = data.as_ptr() as *const RGNDATA;
                let r = std::slice::from_raw_parts((*d).Buffer.as_ptr() as *const RECT, (*d).rdh.nCount as usize);
                parts = r.iter().map(|r| { let r: Rect = (*r).into(); Rect::new(r.x + at.left - all.x, r.y + at.top - all.y, r.w, r.h) }).collect();
            }
        }
        let _ = DeleteObject(region);
        let seen = if parts.is_empty() { f } else { parts.iter().fold(Rect::default(), |a, p| a.with(p)).cut(&f) };
        if !seen.empty() { out.push((seen, parts)) }
    }
    out
} }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn freeform() {
        let mut i = Image { w: 10, h: 10, px: vec![0xFF123456; 100], clear: false };
        cut_out(&mut i, &[(12.0, 12.0), (18.0, 12.0), (18.0, 18.0), (12.0, 18.0)], (10, 10));
        assert_eq!(i.px[0], 0);
        assert_eq!(i.px[55], 0xFF123456);
        assert_eq!(i.px.iter().filter(|p| **p >> 24 == 255).count(), 36);
    }
}
