//! Drawing on a snip: pen, highlighter, eraser, crop, undo, copy, save. A process of its own, so the waiting one stays small.

use crate::look;
use crate::motion::{Clock, Drop, Spring, POP, SOFT};
use crate::pic::{around, mix, Image, Pic, Rect};
use crate::settings::{inside, reveal, scale_of, window};
use crate::signs::{self, Sign};
use crate::text::{self, How, BOLD, PLAIN};
use crate::{out, running, ASK, NAME};
use std::rc::Rc;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const PEN: [u32; 6] = [0xE5484D, 0xF5A524, 0x30A46C, 0x3E7BFA, 0x101010, 0xFFFFFF];
const FELT: [u32; 6] = [0xFFE14D, 0x7BE495, 0xFF9ACB, 0x86CCFF, 0xFFBE70, 0xC7A6FF];
const BAR: [Sign; 9] = [Sign::New, Sign::Pen, Sign::Felt, Sign::Eraser, Sign::Crop, Sign::Undo, Sign::Redo, Sign::Copy, Sign::Save];
const NAMES: [&str; 9] = ["New snip", "Pen", "Highlighter", "Eraser", "Crop", "Undo", "Redo", "Copy", "Save"];

struct Stroke { felt: bool, colour: u32, width: f32, points: Vec<(f32, f32)> }
impl Stroke {
    fn around(&self) -> Rect { around(&self.points, self.width / 2.0 + 2.0) }
    /// Rounds the corners between the points the mouse gave.
    fn draw(&self, on: &mut Pic) {
        let p = &self.points;
        let mut l = vec![p[0]];
        for i in 1..p.len().saturating_sub(1) {
            let mid = |a: (f32, f32), b: (f32, f32)| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
            let (a, c, b) = (mid(p[i - 1], p[i]), p[i], mid(p[i], p[i + 1]));
            for s in 0..=4 { let t = s as f32 / 4.0; let u = 1.0 - t; l.push((u * u * a.0 + 2.0 * u * t * c.0 + t * t * b.0, u * u * a.1 + 2.0 * u * t * c.1 + t * t * b.1)) }
        }
        if p.len() > 1 { l.push(p[p.len() - 1]) }
        on.line(&l, self.width, self.colour, 255, self.felt)
    }
    fn near(&self, at: (f32, f32), reach: f32) -> bool {
        let far = |p: (f32, f32), a: (f32, f32), b: (f32, f32)| {
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy).max(1e-6)).clamp(0.0, 1.0);
            (p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dy)
        };
        let r = reach + self.width / 2.0;
        far(at, self.points[0], self.points[0]) < r || self.points.windows(2).any(|s| far(at, s[0], s[1]) < r)
    }
}

/// Everything that can be undone.
#[derive(Clone)]
struct State { strokes: Vec<Rc<Stroke>>, crop: Rect }

#[derive(Clone, Copy, PartialEq)]
enum Hit { Bar(usize), Colour(usize), Size(usize), Yes, No, Stay, Close }

struct Editor {
    base: Image, flat: Pic, now: State, undo: Vec<State>, redo: Vec<State>,
    tool: Sign, colour: [usize; 2], size: [usize; 2], stroke: Option<Stroke>, rubbing: bool,
    /// The new frame while cropping, and the drag on it: which sides move and where it began.
    crop: Option<Rect>, pull: Option<(u8, (f32, f32), Rect)>,
    zoom: Option<f32>, pan: (f32, f32), hand: Option<((i32, i32), (f32, f32))>,
    scale: f32, view: (i32, i32), hover: Option<Hit>, down: Option<Hit>, unkept: bool, copied: bool,
    /// The question before unsaved changes are lost, and how visible it is. Nothing else can be used meanwhile.
    ask: bool, asked: Spring,
    // What moves: the mark on the tool, the row above the bar, the marks in it, the light below the pointer, the sign on Copy.
    clock: Clock, mark: Drop, risen: Spring, dot: Spring, big: Spring, warm: [Spring; 9], done: Spring,
}
static mut EDITOR: Option<Editor> = None;
fn editor() -> Option<&'static mut Editor> { unsafe { (*std::ptr::addr_of_mut!(EDITOR)).as_mut() } }

/// Takes the picture out of the memory the waiting process shared.
unsafe fn received(args: &[String]) -> Option<Image> {
    use windows::Win32::System::Memory::*;
    let n: Vec<usize> = args.iter().filter_map(|a| a.parse().ok()).collect();
    if n.len() != 4 || n[1] == 0 || n[2] == 0 || n[1] > 65535 || n[2] > 65535 { return None }
    let memory = HANDLE(n[0] as *mut _);
    let from = MapViewOfFile(memory, FILE_MAP_READ, 0, 0, n[1] * n[2] * 4);
    if from.Value.is_null() { return None }
    let px = std::slice::from_raw_parts(from.Value as *const u32, n[1] * n[2]).to_vec();
    let _ = UnmapViewOfFile(from);
    let _ = CloseHandle(memory);
    Some(Image { w: n[1] as i32, h: n[2] as i32, px, clear: n[3] == 1 })
}

pub fn run(args: &[String]) { unsafe {
    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    let Some(base) = (if args.is_empty() { out::paste() } else { received(args) }) else {
        MessageBoxW(None, w!("There is no picture on the clipboard."), &HSTRING::from(NAME), MB_ICONINFORMATION);
        return;
    };
    let Some(flat) = Pic::new(base.w, base.h) else { return };
    let whole = flat.whole();
    let s = crate::here();
    let mut e = Editor { base, flat, now: State { strokes: vec![], crop: whole }, undo: vec![], redo: vec![], tool: Sign::Pen, colour: [0, 0], size: [1, 1], stroke: None, rubbing: false, crop: None, pull: None, zoom: None, pan: (0.0, 0.0), hand: None, scale: s.scale, view: (1, 1), hover: None, down: None, unkept: false, copied: false, ask: false, asked: Spring::new(0.0, SOFT),
        clock: Clock::default(), mark: Drop::new(place_of(Sign::Pen)), risen: Spring::from(0.0, 1.0, POP), dot: Spring::new(0.0, SOFT), big: Spring::new(1.0, SOFT), warm: [Spring::new(0.0, SOFT); 9], done: Spring::new(1.0, POP) };
    e.render(whole);
    let size = ((whole.w + (64.0 * s.scale) as i32).clamp((560.0 * s.scale) as i32, s.work.w * 9 / 10), (whole.h + (190.0 * s.scale) as i32).clamp((420.0 * s.scale) as i32, s.work.h * 85 / 100));
    EDITOR = Some(e);
    let Ok(win) = window(w!("GustEditor"), NAME, Some(event), WS_OVERLAPPEDWINDOW, s, size) else { return };
    reveal(win);
    SetTimer(win, 1, 10, None);
    let mut msg = MSG::default();
    while GetMessageW(&mut msg, None, 0, 0).as_bool() { DispatchMessageW(&msg); }
} }

/// Where a button is, in steps of 48. The gaps between the groups count too.
fn place_of(sign: Sign) -> f32 { let i = BAR.iter().position(|b| *b == sign).unwrap_or(0); i as f32 + [0.0, 1.0, 1.0, 1.0, 1.0, 2.0, 2.0, 3.0, 3.0][i] * 0.25 }

impl Editor {
    unsafe fn wake(&mut self, win: HWND) {
        let k = self.kind();
        self.mark.go(place_of(self.tool));
        if self.small().is_none() { self.risen.jump(0.0) } else { self.risen.goal = 1.0 }
        self.dot.goal = self.colour[k] as f32;
        self.big.goal = self.size[k] as f32;
        self.asked.goal = if self.ask { 1.0 } else { 0.0 };
        for (i, w) in self.warm.iter_mut().enumerate() { w.goal = if self.hover == Some(Hit::Bar(i)) { 1.0 } else { 0.0 } }
        SetTimer(win, 1, 10, None);
    }
    fn step_all(&mut self) -> bool {
        let dt = self.clock.tick();
        let mut on = self.mark.step(dt) | self.risen.step(dt) | self.dot.step(dt) | self.big.step(dt) | self.done.step(dt) | self.asked.step(dt);
        for w in &mut self.warm { on |= w.step(dt) }
        on
    }
    fn d(&self, n: f32) -> i32 { (n * self.scale).round() as i32 }

    /// Draws a part of the picture again, with everything on it.
    fn render(&mut self, r: Rect) {
        let r = r.cut(&self.flat.whole());
        if r.empty() { return }
        self.flat.clip(r);
        let w = self.base.w;
        for y in r.y..r.bottom() {
            let at = (y * w + r.x) as usize..(y * w + r.right()) as usize;
            for (t, f) in self.flat.px_mut()[at.clone()].iter_mut().zip(&self.base.px[at]) { *t = if f >> 24 == 255 { *f } else { mix(0xFFFFFF, *f, f >> 24) } }
        }
        for s in &self.now.strokes { if !s.around().cut(&r).empty() { s.draw(&mut self.flat) } }
        if let Some(s) = &self.stroke { s.draw(&mut self.flat) }
    }
    fn result(&self) -> Image {
        let c = self.now.crop;
        let mut i = self.flat.image(c);
        if self.base.clear {
            i.clear = true;
            for (n, p) in i.px.iter_mut().enumerate() {
                let b = self.base.px[((c.y + n as i32 / c.w) * self.base.w + c.x + n as i32 % c.w) as usize];
                let untouched = *p == mix(0xFFFFFF, b, b >> 24);
                *p = if untouched { b } else { b & 0xFF00_0000 | *p & 0xFFFFFF };
            }
        }
        i
    }
    fn change(&mut self, f: impl FnOnce(&mut State)) {
        self.undo.push(self.now.clone());
        self.redo.clear();
        f(&mut self.now);
        self.unkept = true;
        self.copied = false;
    }
    fn step(&mut self, back: bool) {
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        if let Some(s) = from.pop() { to.push(std::mem::replace(&mut self.now, s)); self.unkept = true; self.copied = false; self.render(self.flat.whole()) }
    }

    // Where things are.

    fn shown(&self) -> Rect { if self.crop.is_some() { self.flat.whole() } else { self.now.crop } }
    fn field(&self) -> Rect { let m = self.d(24.0); Rect::new(m, m, (self.view.0 - 2 * m).max(1), (self.view.1 - m - self.d(136.0)).max(1)) }
    fn fit(&self) -> f32 { let (f, c) = (self.field(), self.shown()); (f.w as f32 / c.w as f32).min(f.h as f32 / c.h as f32).min(1.0) }
    fn z(&self) -> f32 { self.zoom.unwrap_or_else(|| self.fit()) }
    /// Where the corner of the shown part lies.
    fn corner(&self) -> (f32, f32) { let (f, c, z) = (self.field(), self.shown(), self.z()); (f.x as f32 + (f.w as f32 - c.w as f32 * z) / 2.0 + self.pan.0, f.y as f32 + (f.h as f32 - c.h as f32 * z) / 2.0 + self.pan.1) }
    fn to_picture(&self, p: (i32, i32)) -> (f32, f32) { let (o, c, z) = (self.corner(), self.shown(), self.z()); ((p.0 as f32 + 0.5 - o.0) / z + c.x as f32, (p.1 as f32 + 0.5 - o.1) / z + c.y as f32) }
    fn to_view(&self, r: Rect) -> Rect {
        let (o, c, z) = (self.corner(), self.shown(), self.z());
        let at = |x: i32, y: i32| ((o.0 + (x - c.x) as f32 * z).round() as i32, (o.1 + (y - c.y) as f32 * z).round() as i32);
        Rect::between(at(r.x, r.y), at(r.right(), r.bottom()))
    }
    fn bar(&self) -> Rect { let w = self.d(9.0 * 48.0 + 3.0 * 12.0 + 4.0); Rect::new((self.view.0 - w) / 2, self.view.1 - self.d(68.0), w, self.d(52.0)) }
    fn button(&self, i: usize) -> Rect {
        let gaps = [0, 1, 1, 1, 1, 2, 2, 3, 3][i] as f32;
        let b = self.bar();
        Rect::new(b.x + self.d(4.0 + 48.0 * i as f32 + 12.0 * gaps), b.y + self.d(4.0), self.d(44.0), self.d(44.0))
    }
    fn small(&self) -> Option<Rect> {
        let w = self.d(match self.tool { Sign::Pen | Sign::Felt => 9.0 * 36.0 + 20.0, Sign::Crop => 200.0, _ => return None });
        Some(Rect::new((self.view.0 - w) / 2, self.view.1 - self.d(120.0), w, self.d(44.0)))
    }
    fn small_parts(&self) -> Vec<(Hit, Rect)> {
        let Some(b) = self.small() else { return vec![] };
        if self.tool == Sign::Crop { return vec![(Hit::Yes, Rect::new(b.x + self.d(4.0), b.y + self.d(4.0), self.d(94.0), self.d(36.0))), (Hit::No, Rect::new(b.x + self.d(102.0), b.y + self.d(4.0), self.d(94.0), self.d(36.0)))] }
        (0..9).map(|i| (if i < 6 { Hit::Colour(i) } else { Hit::Size(i - 6) }, Rect::new(b.x + self.d(4.0 + 36.0 * i as f32 + if i > 5 { 12.0 } else { 0.0 }), b.y + self.d(4.0), self.d(36.0), self.d(36.0)))).collect()
    }
    fn question(&self) -> Rect { let (w, h) = (self.d(320.0), self.d(158.0)); Rect::new((self.view.0 - w) / 2, (self.view.1 - h) / 2, w, h) }
    fn answers(&self) -> [(Hit, Rect); 2] {
        let q = self.question();
        let (m, w, h) = (self.d(20.0), self.d(136.0), self.d(40.0));
        let y = q.bottom() - m - h;
        [(Hit::Stay, Rect::new(q.x + m, y, w, h)), (Hit::Close, Rect::new(q.right() - m - w, y, w, h))]
    }
    fn hit(&self, p: (i32, i32)) -> Option<Hit> {
        if self.ask { return self.answers().into_iter().find(|(_, r)| r.has(p)).map(|(h, _)| h) }
        (0..9).find(|i| self.button(*i).has(p)).map(Hit::Bar).or_else(|| self.small_parts().into_iter().find(|(_, r)| r.has(p)).map(|(h, _)| h))
    }
    fn kind(&self) -> usize { (self.tool == Sign::Felt) as usize }

    fn draw(&mut self, dc: HDC) { unsafe {
        let Some(mut b) = Pic::new(self.view.0, self.view.1) else { return };
        let s = self.scale;
        let (ink, paper) = (look::ink(), look::paper());
        b.fill(b.whole(), look::table());
        // Only the part of the picture that is in view, so zooming in costs nothing.
        let shown = self.shown();
        let (a, c) = (self.to_picture((0, 0)), self.to_picture(self.view));
        let part = Rect::between((a.0.floor() as i32 - 1, a.1.floor() as i32 - 1), (c.0.ceil() as i32 + 1, c.1.ceil() as i32 + 1)).cut(&shown);
        if !part.empty() {
            let to = self.to_view(part);
            SetStretchBltMode(b.dc, if self.z() < 1.0 { HALFTONE } else { COLORONCOLOR });
            let _ = SetBrushOrgEx(b.dc, 0, 0, None);
            let _ = StretchBlt(b.dc, to.x, to.y, to.w, to.h, self.flat.dc, part.x, part.y, part.w, part.h, SRCCOPY);
            b.flush();
        }
        if let Some(c) = self.crop {
            let (all, v) = (self.to_view(shown), self.to_view(c));
            for r in [Rect::between((all.x, all.y), (all.right(), v.y)), Rect::between((all.x, v.bottom()), (all.right(), all.bottom())), Rect::between((all.x, v.y), (v.x, v.bottom())), Rect::between((v.right(), v.y), (all.right(), v.bottom()))] { b.veil(r, 0, 150) }
            let n = self.d(2.0).max(1);
            for side in [Rect { h: n, ..v }, Rect { y: v.bottom() - n, h: n, ..v }, Rect { w: n, ..v }, Rect { x: v.right() - n, w: n, ..v }] { b.fill(side, 0xFFFFFF) }
            for p in [(v.x, v.y), (v.right(), v.y), (v.x, v.bottom()), (v.right(), v.bottom())] { b.round(Rect::new(p.0 - self.d(6.0), p.1 - self.d(6.0), self.d(12.0), self.d(12.0)), 6.0 * s, 0xFFFFFF, 255) }
        }
        let bar = self.bar();
        let k = self.kind();
        let pill = |b: &mut Pic, r: Rect| { b.round(r, r.h as f32, paper, 255); b.edge(r, r.h as f32, s.max(1.0), ink, 34) };
        // The row above comes out from behind the bar.
        if let Some(small) = self.small() {
            let down = ((1.0 - self.risen.at) * (bar.y - small.y) as f32).round() as i32;
            pill(&mut b, Rect { y: small.y + down, ..small });
            let parts: Vec<(Hit, Rect)> = self.small_parts().into_iter().map(|(h, r)| (h, Rect { y: r.y + down, ..r })).collect();
            let ball = |b: &mut Pic, r: Rect, n: f32, colour, a| { let n = self.d(n); b.round(Rect::new(r.x + (r.w - n) / 2, r.y + (r.h - n) / 2, n, n), n as f32, colour, a) };
            if self.tool != Sign::Crop {
                let step = 36.0 * s;
                let ring = Rect { x: parts[0].1.x + (self.dot.at * step) as i32, ..parts[0].1 };
                ball(&mut b, ring, 28.0, ink, 255);
                ball(&mut b, ring, 24.0, paper, 255);
                ball(&mut b, Rect { x: parts[6].1.x + (self.big.at * step) as i32, ..parts[6].1 }, 32.0, ink, 40);
            }
            for (h, r) in parts {
                match h {
                    Hit::Colour(i) => {
                        ball(&mut b, r, 18.0, if k == 1 { FELT[i] } else { PEN[i] }, 255);
                        let n = self.d(18.0);
                        if k == 0 && i > 3 { b.edge(Rect::new(r.x + (r.w - n) / 2, r.y + (r.h - n) / 2, n, n), 9.0 * s, s, ink, 110) }
                    }
                    Hit::Size(i) => ball(&mut b, r, [6.0, 11.0, 17.0][i], ink, 255),
                    _ => {
                        let yes = h == Hit::Yes;
                        b.round(r, r.h as f32, ink, if yes { 255 } else if self.hover == Some(h) { 40 } else { 0 });
                        text::write(&mut b, if yes { "Crop" } else { "Cancel" }, r, 14.0 * s, BOLD, if yes { paper } else { ink }, How::Middle);
                    }
                }
            }
        }
        pill(&mut b, bar);
        let first = self.button(0);
        let (from, to) = (self.mark.left.at.min(self.mark.right.at), self.mark.left.at.max(self.mark.right.at));
        let (step, thin) = (48.0 * s, ((to - from).min(1.5) * 5.0 * s) as i32);
        b.round(Rect::new(first.x + (from * step).round() as i32, first.y + thin, first.w + ((to - from) * step).round() as i32, first.h - 2 * thin), first.h as f32, ink, 255);
        for (i, sign) in BAR.iter().enumerate() {
            let r = self.button(i);
            let on = self.mark.covers(place_of(*sign));
            let can = match sign { Sign::Undo => !self.undo.is_empty(), Sign::Redo => !self.redo.is_empty(), _ => true };
            let light = (self.warm[i].at.clamp(0.0, 1.0) * (1.0 - on) * 34.0) as u32;
            if light > 0 && can { b.round(r, r.h as f32, ink, light) }
            let copied = *sign == Sign::Copy && self.copied;
            signs::draw(&mut b, if copied { Sign::Check } else { *sign }, r, 25.0 * s * if copied { self.done.at } else { 1.0 }, mix(ink, paper, (on * 255.0) as u32), if can { 255 } else { 80 });
        }
        if let Some(Hit::Bar(i)) = self.hover {
            let r = self.button(i);
            text::write(&mut b, NAMES[i], Rect::new(r.x - self.d(40.0), bar.bottom(), r.w + self.d(80.0), self.d(16.0)), 11.5 * s, PLAIN, look::quiet(), How::Middle);
        }
        if self.asked.at > 0.01 { self.draw_question(&mut b) }
        let _ = BitBlt(dc, 0, 0, b.w, b.h, b.dc, 0, 0, SRCCOPY);
    } }
    fn draw_question(&self, b: &mut Pic) {
        let (s, seen) = (self.scale, self.asked.at.clamp(0.0, 1.0));
        let (ink, paper) = (look::ink(), look::paper());
        b.veil(b.whole(), 0, (seen * 130.0) as u32);
        // It rises a little while it comes, and is mixed with what is behind it.
        let up = self.d((1.0 - seen) * 14.0);
        let q = self.question();
        let q = Rect { y: q.y + up, ..q };
        let all = q.cut(&b.whole());
        let behind = b.image(all);
        b.round(q, 24.0 * s, paper, 255);
        b.edge(q, 24.0 * s, s.max(1.0), ink, 34);
        text::write(b, "Close without saving?", Rect::new(q.x, q.y + self.d(22.0), q.w, self.d(24.0)), 17.0 * s, BOLD, ink, How::Middle);
        text::write(b, "Your changes are not copied or saved.", Rect::new(q.x, q.y + self.d(50.0), q.w, self.d(20.0)), 13.0 * s, PLAIN, look::quiet(), How::Middle);
        for (h, r) in self.answers() {
            let r = Rect { y: r.y + up, ..r };
            let (close, over) = (h == Hit::Close, self.hover == Some(h));
            b.round(r, r.h as f32, ink, match (close, over) { (true, false) => 255, (true, true) => 215, (_, false) => 22, _ => 46 });
            text::write(b, if close { "Close" } else { "Cancel" }, r, 14.0 * s, BOLD, if close { paper } else { ink }, How::Middle);
        }
        if seen < 1.0 {
            let (w, a) = (b.w, (seen * 255.0) as u32);
            for y in 0..all.h { for x in 0..all.w {
                let p = &mut b.px_mut()[((all.y + y) * w + all.x + x) as usize];
                *p = mix(behind.px[(y * all.w + x) as usize], *p, a);
            } }
        }
    }

    unsafe fn act(&mut self, win: HWND, h: Hit) {
        let k = self.kind();
        match h {
            Hit::Stay => { self.ask = false; self.hover = None }
            Hit::Close => { let _ = DestroyWindow(win); return }
            Hit::Colour(i) => self.colour[k] = i,
            Hit::Size(i) => self.size[k] = i,
            Hit::Yes => { if let Some(c) = self.crop.take() { if c != self.now.crop { self.change(|s| s.crop = c) } } self.tool = Sign::Pen; self.whole_view() }
            Hit::No => { self.crop = None; self.tool = Sign::Pen; self.whole_view() }
            Hit::Bar(i) => match BAR[i] {
                Sign::New => new_snip(win),
                Sign::Undo => { self.crop_off(); self.step(true) }
                Sign::Redo => { self.crop_off(); self.step(false) }
                Sign::Copy => { let i = self.result(); if out::copy(win, &i).is_ok() { if !self.copied { self.done = Spring::from(0.4, 1.0, POP) } self.copied = true; self.unkept = false } else { MessageBoxW(win, w!("Another program is using the clipboard. Please try again."), &HSTRING::from(NAME), MB_ICONWARNING); } }
                Sign::Save => self.save(win),
                t => { self.crop_off(); if t == Sign::Crop { self.crop = Some(self.now.crop) } self.tool = t; if t == Sign::Crop { self.whole_view() } }
            },
        }
        self.wake(win);
        let _ = InvalidateRect(win, None, false);
    }
    fn crop_off(&mut self) { if self.crop.take().is_some() { self.tool = Sign::Pen; self.whole_view() } }
    fn whole_view(&mut self) { self.zoom = None; self.pan = (0.0, 0.0) }

    unsafe fn save(&mut self, win: HWND) {
        let folder = crate::config::Config::load().folder;
        let to = if crate::shot::pretended().is_some() { Some(crate::config::home().join("saved.png")) } else { save_where(win, &folder) };
        let Some(to) = to else { return };
        match out::save_as(&self.result(), &to) {
            Ok(()) => self.unkept = false,
            Err(e) => { MessageBoxW(win, &HSTRING::from(format!("The picture could not be saved.\n\n{}", e.message())), &HSTRING::from(NAME), MB_ICONWARNING); }
        }
    }

    fn press(&mut self, p: (i32, i32)) {
        let at = self.to_picture(p);
        match self.tool {
            Sign::Crop => {
                let Some(c) = self.crop else { return };
                let near = self.d(12.0) as f32 / self.z();
                let (l, r, t, b) = ((at.0 - c.x as f32).abs() < near, (at.0 - c.right() as f32).abs() < near, (at.1 - c.y as f32).abs() < near, (at.1 - c.bottom() as f32).abs() < near);
                let (within_x, within_y) = (at.0 > c.x as f32 - near && at.0 < c.right() as f32 + near, at.1 > c.y as f32 - near && at.1 < c.bottom() as f32 + near);
                let mut sides = 0;
                if within_y { if l { sides |= 1 } else if r { sides |= 2 } }
                if within_x { if t { sides |= 4 } else if b { sides |= 8 } }
                let inside = c.has((at.0 as i32, at.1 as i32));
                // Inside the untouched frame a drag marks a new one, inside a chosen one it moves it.
                if sides == 0 { sides = if inside && c != self.shown() { 15 } else { 16 } }
                self.pull = Some((sides, at, c));
            }
            Sign::Eraser => { self.rubbing = true; self.undo.push(self.now.clone()); self.rub(at) }
            _ => {
                let k = self.kind();
                let width = [[3.0, 6.0, 12.0], [14.0, 24.0, 40.0]][k][self.size[k]] * self.scale;
                self.stroke = Some(Stroke { felt: k == 1, colour: if k == 1 { FELT } else { PEN }[self.colour[k]], width, points: vec![at] });
                if let Some(r) = self.stroke.as_ref().map(|s| s.around()) { self.render(r) }
            }
        }
    }
    fn rub(&mut self, at: (f32, f32)) {
        let reach = 6.0 * self.scale / self.z();
        let mut gone = Rect::default();
        self.now.strokes.retain(|s| { let hit = s.near(at, reach); if hit { gone = gone.with(&s.around()) } !hit });
        self.render(gone);
    }
    fn drag(&mut self, p: (i32, i32)) {
        let at = self.to_picture(p);
        if let Some((from, pan)) = self.hand { self.pan = (pan.0 + (p.0 - from.0) as f32, pan.1 + (p.1 - from.1) as f32) }
        else if let Some((sides, from, c)) = self.pull {
            let whole = self.flat.whole();
            let (dx, dy) = ((at.0 - from.0).round() as i32, (at.1 - from.1).round() as i32);
            let new = match sides {
                15 => Rect { x: (c.x + dx).clamp(0, whole.w - c.w), y: (c.y + dy).clamp(0, whole.h - c.h), ..c },
                16 => Rect::between((from.0.round() as i32, from.1.round() as i32), (at.0.round() as i32, at.1.round() as i32)).cut(&whole),
                _ => {
                    let (mut l, mut t, mut r, mut b) = (c.x, c.y, c.right(), c.bottom());
                    if sides & 1 != 0 { l = (l + dx).clamp(0, r - 4) }
                    if sides & 2 != 0 { r = (r + dx).clamp(l + 4, whole.w) }
                    if sides & 4 != 0 { t = (t + dy).clamp(0, b - 4) }
                    if sides & 8 != 0 { b = (b + dy).clamp(t + 4, whole.h) }
                    Rect::new(l, t, r - l, b - t)
                }
            };
            if new.w >= 4 && new.h >= 4 { self.crop = Some(new) }
        } else if self.rubbing { self.rub(at) }
        else if let Some(s) = &mut self.stroke {
            s.points.push(at);
            // Only the end of the line changes.
            let end = &s.points[s.points.len().saturating_sub(4)..];
            let r = around(end, s.width / 2.0 + 2.0);
            self.render(r);
        }
    }
    fn release(&mut self) {
        self.hand = None;
        self.pull = None;
        if self.rubbing {
            self.rubbing = false;
            // Nothing was hit, so there is nothing to undo.
            if self.undo.last().is_some_and(|u| u.strokes.len() == self.now.strokes.len()) { self.undo.pop(); } else { self.redo.clear(); self.unkept = true; self.copied = false }
        }
        if let Some(s) = self.stroke.take() { self.change(|n| n.strokes.push(Rc::new(s))) }
    }
    fn wheel(&mut self, p: (i32, i32), turn: f32) {
        let at = self.to_picture(p);
        let z = (self.z() * 1.2f32.powf(turn)).clamp(self.fit().min(0.1), 16.0);
        self.zoom = Some(if (z - 1.0).abs() < 0.08 { 1.0 } else { z });
        // What lies below the pointer stays there.
        let now = self.to_picture(p);
        let z = self.z();
        self.pan = (self.pan.0 + (now.0 - at.0) * z, self.pan.1 + (now.1 - at.1) * z);
        if z <= self.fit() { self.whole_view() }
    }
}

unsafe fn new_snip(win: HWND) {
    let Some(main) = running() else { MessageBoxW(win, &HSTRING::from(format!("{NAME} is not running. Start it first.")), &HSTRING::from(NAME), MB_ICONINFORMATION); return };
    let Ok(m) = CreatePopupMenu() else { return };
    for (id, text) in [(1usize, w!("Now")), (3, w!("In 3 seconds")), (10, w!("In 10 seconds"))] { let _ = AppendMenuW(m, MF_STRING, id, text); }
    let mut p = POINT::default();
    let _ = GetCursorPos(&mut p);
    let n = TrackPopupMenu(m, TPM_RETURNCMD | TPM_BOTTOMALIGN, p.x, p.y, 0, win, None).0;
    let _ = DestroyMenu(m);
    if n > 0 {
        let _ = ShowWindow(win, SW_MINIMIZE);
        // The window needs a moment to be gone from the screen.
        if n == 1 { std::thread::sleep(std::time::Duration::from_millis(250)) }
        let _ = PostMessageW(main, ASK, WPARAM(n as usize), None);
    }
}

unsafe fn save_where(win: HWND, folder: &std::path::Path) -> Option<std::path::PathBuf> {
    let d: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
    d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("PNG picture"), pszSpec: w!("*.png") }]).ok()?;
    d.SetDefaultExtension(w!("png")).ok()?;
    let name = out::free_name(folder);
    d.SetFileName(&HSTRING::from(name.file_name()?)).ok()?;
    let _ = std::fs::create_dir_all(folder);
    if let Ok(i) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(folder.as_os_str()), None) { let _ = d.SetDefaultFolder(&i); }
    d.Show(win).ok()?;
    let name = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
    let path = name.to_string().ok();
    CoTaskMemFree(Some(name.0 as *const _));
    path.map(Into::into)
}

unsafe extern "system" fn event(win: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(e) = editor() else { return DefWindowProcW(win, msg, w, l) };
    let p = (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32);
    let real = crate::shot::pretended().is_none();
    let again = || { let _ = InvalidateRect(win, None, false); };
    let busy = e.stroke.is_some() || e.rubbing || e.pull.is_some() || e.hand.is_some();
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(win, &mut ps);
            e.scale = scale_of(win);
            e.view = inside(win);
            e.draw(dc);
            let _ = EndPaint(win, &ps);
        }
        crate::DUMP => if let Some(pic) = Pic::new(e.view.0, e.view.1) { e.draw(pic.dc); let _ = out::save_as(&pic.image(pic.whole()), &crate::config::home().join("seen.png")); },
        WM_ERASEBKGND => return LRESULT(1),
        WM_SIZE => { e.view = inside(win); again() }
        WM_DPICHANGED => { let r: Rect = (*(l.0 as *const RECT)).into(); let _ = SetWindowPos(win, None, r.x, r.y, r.w, r.h, SWP_NOZORDER | SWP_NOACTIVATE); }
        WM_GETMINMAXINFO => { let i = &mut *(l.0 as *mut MINMAXINFO); i.ptMinTrackSize = POINT { x: e.d(520.0), y: e.d(360.0) } }
        WM_SETCURSOR if l.0 & 0xFFFF == HTCLIENT as isize => {
            let mut c = POINT::default();
            let _ = GetCursorPos(&mut c);
            let _ = ScreenToClient(win, &mut c);
            let bar = e.ask || e.bar().has((c.x, c.y)) || e.small().is_some_and(|s| s.has((c.x, c.y)));
            SetCursor(LoadCursorW(None, if bar { IDC_ARROW } else { IDC_CROSS }).unwrap_or_default());
            return LRESULT(1);
        }
        WM_TIMER => if e.step_all() { again() } else { e.clock.stop(); let _ = KillTimer(win, 1); },
        WM_SETTINGCHANGE => { look::refresh(); crate::settings::dress(win); again() }
        WM_LBUTTONDOWN => {
            if busy { return LRESULT(0) }
            if real { SetCapture(win); }
            e.down = e.hit(p);
            if !e.ask && e.down.is_none() && !e.bar().has(p) && !e.small().is_some_and(|s| s.has(p)) { e.press(p) }
            again()
        }
        WM_MBUTTONDOWN => if !busy && !e.ask { if real { SetCapture(win); } e.hand = Some((p, e.pan)) },
        WM_MOUSEMOVE => {
            if busy { e.drag(p); again() } else { let h = e.hit(p); if h != e.hover { e.hover = h; e.wake(win); again() } }
        }
        WM_LBUTTONUP | WM_MBUTTONUP => {
            if real { let _ = ReleaseCapture(); }
            e.release();
            if let Some(h) = e.down.take() { if e.hit(p) == Some(h) { e.act(win, h) } }
            again()
        }
        WM_MOUSEWHEEL => {
            let mut at = POINT { x: p.0, y: p.1 };
            let _ = ScreenToClient(win, &mut at);
            let turn = (w.0 >> 16) as i16 as f32 / 120.0;
            if busy || e.ask {} else if w.0 & 8 != 0 { e.wheel((at.x, at.y), turn) }
            else if e.zoom.is_some() { let n = turn * 60.0 * e.scale; if w.0 & 4 != 0 { e.pan.0 += n } else { e.pan.1 += n } }
            again()
        }
        WM_KEYDOWN if e.ask => match VIRTUAL_KEY(w.0 as u16) { VK_RETURN => e.act(win, Hit::Close), VK_ESCAPE => e.act(win, Hit::Stay), _ => {} },
        WM_KEYDOWN if !busy => {
            let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
            let at = |s: Sign| BAR.iter().position(|b| *b == s).map(Hit::Bar);
            let does = match (VIRTUAL_KEY(w.0 as u16), ctrl) {
                (VK_Z, true) => at(if GetKeyState(VK_SHIFT.0 as i32) < 0 { Sign::Redo } else { Sign::Undo }),
                (VK_Y, true) => at(Sign::Redo), (VK_C, true) => at(Sign::Copy), (VK_S, true) => at(Sign::Save), (VK_N, true) => at(Sign::New),
                (VK_P, false) => at(Sign::Pen), (VK_H, false) => at(Sign::Felt), (VK_E, false) => at(Sign::Eraser), (VK_C, false) => at(Sign::Crop),
                (VK_RETURN, _) if e.crop.is_some() => Some(Hit::Yes), (VK_ESCAPE, _) if e.crop.is_some() => Some(Hit::No),
                (VK_0, true) => { e.whole_view(); again(); None }
                _ => None,
            };
            if let Some(h) = does { e.act(win, h) }
        }
        WM_CLOSE => {
            // A line that is still being drawn counts too.
            if busy { if real { let _ = ReleaseCapture(); } e.release() }
            if !e.unkept { let _ = DestroyWindow(win); return LRESULT(0) }
            if IsIconic(win).as_bool() { let _ = ShowWindow(win, SW_RESTORE); }
            e.ask = true;
            e.hover = None;
            e.down = None;
            e.wake(win);
            again()
        }
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(win, msg, w, l),
    }
    LRESULT(0)
}
