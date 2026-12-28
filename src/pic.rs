//! A picture in memory that both we and Windows can draw into, and the few shapes the whole app is made of.

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Rect { pub x: i32, pub y: i32, pub w: i32, pub h: i32 }

impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self { Rect { x, y, w, h } }
    pub fn between(a: (i32, i32), b: (i32, i32)) -> Self { Rect::new(a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs(), (a.1 - b.1).abs()) }
    pub fn right(&self) -> i32 { self.x + self.w }
    pub fn bottom(&self) -> i32 { self.y + self.h }
    pub fn empty(&self) -> bool { self.w <= 0 || self.h <= 0 }
    pub fn has(&self, p: (i32, i32)) -> bool { p.0 >= self.x && p.0 < self.right() && p.1 >= self.y && p.1 < self.bottom() }
    pub fn grow(&self, n: i32) -> Rect { Rect::new(self.x - n, self.y - n, self.w + 2 * n, self.h + 2 * n) }
    pub fn cut(&self, o: &Rect) -> Rect {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        Rect::new(x, y, (self.right().min(o.right()) - x).max(0), (self.bottom().min(o.bottom()) - y).max(0))
    }
    /// The smallest one around both. An empty one does not count.
    pub fn with(&self, o: &Rect) -> Rect {
        if self.empty() { return *o }
        if o.empty() { return *self }
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        Rect::new(x, y, self.right().max(o.right()) - x, self.bottom().max(o.bottom()) - y)
    }
    pub fn win(&self) -> RECT { RECT { left: self.x, top: self.y, right: self.right(), bottom: self.bottom() } }
}
impl From<RECT> for Rect { fn from(r: RECT) -> Self { Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top) } }

/// A finished snip. Pixels are 0xAARRGGBB.
#[derive(Clone)]
pub struct Image { pub w: i32, pub h: i32, pub px: Vec<u32>, pub clear: bool }

pub struct Pic { pub dc: HDC, bitmap: HBITMAP, old: HGDIOBJ, px: *mut u32, pub w: i32, pub h: i32, pub clip: Rect }

impl Drop for Pic {
    fn drop(&mut self) { unsafe { SelectObject(self.dc, self.old); let _ = DeleteObject(self.bitmap); let _ = DeleteDC(self.dc); } }
}

pub fn header(w: i32, h: i32) -> BITMAPINFO {
    BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() }
}

/// Lays a colour over another, `a` from 0 to 255.
#[inline(always)]
pub fn mix(under: u32, over: u32, a: u32) -> u32 {
    let b = 255 - a;
    let two = |c: u32, k: u32| (c & 0xFF00FF) * k;
    let rb = two(under, b) + two(over, a) + 0x800080;
    let g = (under >> 8 & 0xFF) * b + (over >> 8 & 0xFF) * a + 0x80;
    0xFF00_0000 | (rb + (rb >> 8 & 0xFF00FF)) >> 8 & 0xFF00FF | (g + (g >> 8)) & 0xFF00
}
/// Like a felt pen on paper: what is dark stays dark. On a dark picture it glows a little, or nobody would see it.
#[inline(always)]
fn stain(under: u32, over: u32, a: u32) -> u32 {
    let part = |c: u32, s: u32| c >> s & 0xFF;
    let light = (part(under, 16) * 3 + part(under, 8) * 6 + part(under, 0)) / 10;
    let one = |s: u32| ((part(under, s) * part(over, s) + (255 - light) * part(over, s) * 2 / 5) / 255).min(255) << s;
    mix(under, one(16) | one(8) | one(0), a)
}

impl Pic {
    pub fn new(w: i32, h: i32) -> Option<Pic> { unsafe {
        let (w, h) = (w.max(1), h.max(1));
        let dc = CreateCompatibleDC(None);
        let mut bits = std::ptr::null_mut();
        let Ok(bitmap) = CreateDIBSection(dc, &header(w, -h), DIB_RGB_COLORS, &mut bits, None, 0) else { let _ = DeleteDC(dc); return None };
        let old = SelectObject(dc, bitmap);
        SetBkMode(dc, TRANSPARENT);
        Some(Pic { dc, bitmap, old, px: bits as *mut u32, w, h, clip: Rect::new(0, 0, w, h) })
    } }
    pub fn whole(&self) -> Rect { Rect::new(0, 0, self.w, self.h) }
    /// GDI may still be drawing. Call `flush` before reading what it drew.
    pub fn px(&self) -> &[u32] { unsafe { std::slice::from_raw_parts(self.px, (self.w * self.h) as usize) } }
    pub fn px_mut(&mut self) -> &mut [u32] { unsafe { std::slice::from_raw_parts_mut(self.px, (self.w * self.h) as usize) } }
    pub fn flush(&self) { unsafe { let _ = GdiFlush(); } }
    pub fn clip(&mut self, r: Rect) {
        self.clip = r.cut(&self.whole());
        let c = self.clip;
        unsafe { SelectClipRgn(self.dc, None); IntersectClipRect(self.dc, c.x, c.y, c.right(), c.bottom()); }
    }
    pub fn image(&self, r: Rect) -> Image {
        let r = r.cut(&self.whole());
        self.flush();
        let mut px = Vec::with_capacity((r.w * r.h) as usize);
        for y in r.y..r.bottom() { let at = (y * self.w + r.x) as usize; px.extend(self.px()[at..at + r.w as usize].iter().map(|p| p | 0xFF00_0000)) }
        Image { w: r.w, h: r.h, px, clear: false }
    }

    /// Goes through the visible part of a rectangle. `f` gets the place and the pixel.
    #[inline(always)]
    fn each(&mut self, r: Rect, mut f: impl FnMut(i32, i32, &mut u32)) {
        let r = r.cut(&self.clip);
        let w = self.w;
        for y in r.y..r.bottom() {
            let at = (y * w + r.x) as usize;
            for (i, p) in self.px_mut()[at..at + r.w as usize].iter_mut().enumerate() { f(r.x + i as i32, y, p) }
        }
    }

    pub fn fill(&mut self, r: Rect, colour: u32) { self.each(r, |_, _, p| *p = 0xFF00_0000 | colour) }
    /// A plain rectangle with a see-through colour.
    pub fn veil(&mut self, r: Rect, colour: u32, alpha: u32) { self.each(r, |_, _, p| *p = mix(*p, colour, alpha)) }

    /// A rectangle with round corners.
    pub fn round(&mut self, r: Rect, radius: f32, colour: u32, alpha: u32) {
        let shape = Shape::new(r, radius);
        self.each(r, |x, y, p| { let c = shape.cover(x, y); if c > 0.0 { *p = mix(*p, colour, (c * alpha as f32) as u32) } })
    }
    /// The line around a rectangle with round corners.
    pub fn edge(&mut self, r: Rect, radius: f32, width: f32, colour: u32, alpha: u32) {
        let shape = Shape::new(r, radius);
        self.each(r, |x, y, p| {
            let d = shape.depth(x, y);
            let c = (d + 0.5).clamp(0.0, 1.0) - (d - width + 0.5).clamp(0.0, 1.0);
            if c > 0.0 { *p = mix(*p, colour, (c * alpha as f32) as u32) }
        })
    }
    /// A line with round ends through all points.
    pub fn line(&mut self, points: &[(f32, f32)], width: f32, colour: u32, alpha: u32, felt: bool) {
        let half = width / 2.0;
        let r = around(points, half + 1.0).cut(&self.clip);
        if r.empty() { return }
        let mut mask = vec![0u8; (r.w * r.h) as usize];
        let one = [points[0], points[0]];
        for s in if points.len() == 1 { one.windows(2) } else { points.windows(2) } {
            let ((ax, ay), (bx, by)) = (s[0], s[1]);
            let (dx, dy) = (bx - ax, by - ay);
            let long = (dx * dx + dy * dy).max(1e-6);
            let part = around(s, half + 1.0).cut(&r);
            for y in part.y..part.bottom() { for x in part.x..part.right() {
                let (px, py) = (x as f32 + 0.5 - ax, y as f32 + 0.5 - ay);
                let t = ((px * dx + py * dy) / long).clamp(0.0, 1.0);
                let (ex, ey) = (px - t * dx, py - t * dy);
                let c = (half + 0.5 - (ex * ex + ey * ey).sqrt()).clamp(0.0, 1.0);
                if c > 0.0 { let m = &mut mask[((y - r.y) * r.w + x - r.x) as usize]; *m = (*m).max((c * 255.0) as u8) }
            } }
        }
        self.each(r, |x, y, p| {
            let m = mask[((y - r.y) * r.w + x - r.x) as usize] as u32;
            if m > 0 { let a = m * alpha / 255; *p = if felt { stain(*p, colour, a) } else { mix(*p, colour, a) } }
        })
    }

    /// Fills what lies inside of closed lines. Four lines per pixel keep the edge soft.
    pub fn solid(&mut self, lines: &[Vec<(f32, f32)>], colour: u32) {
        let mut r = Rect::default();
        for l in lines { r = r.with(&around(l, 1.0)) }
        let r = r.cut(&self.clip);
        if r.empty() { return }
        let mut cover = vec![0.0f32; r.w as usize];
        let mut hits = Vec::new();
        for y in r.y..r.bottom() {
            covered(lines, (r.x, y), &mut cover, &mut hits);
            self.each(Rect::new(r.x, y, r.w, 1), |x, _, p| { let c = cover[(x - r.x) as usize]; if c > 0.0 { *p = mix(*p, colour, (c.min(1.0) * 255.0) as u32) } });
        }
    }

    /// Rounds the corners off for a window that is laid over the desktop by its own alpha.
    pub fn cut_round(&mut self, radius: f32) {
        self.flush();
        let shape = Shape::new(self.whole(), radius);
        let w = self.w;
        for (i, p) in self.px_mut().iter_mut().enumerate() {
            let a = (shape.cover(i as i32 % w, i as i32 / w) * 255.0) as u32;
            let one = |s: u32| (*p >> s & 0xFF) * a / 255 << s;
            *p = a << 24 | one(16) | one(8) | one(0);
        }
    }

    /// Draws a picture smaller, every pixel the average of what it covers.
    pub fn shrink(&mut self, from: &Image, r: Rect, radius: f32) {
        let shape = Shape::new(r, radius);
        self.each(r, |x, y, p| {
            let c = shape.cover(x, y);
            if c <= 0.0 { return }
            let span = |i: i32, n: i32, of: i32| { let a = (i as i64 * of as i64 / n as i64) as i32; (a, (((i + 1) as i64 * of as i64 / n as i64) as i32).max(a + 1).min(of)) };
            let ((x0, x1), (y0, y1)) = (span(x - r.x, r.w, from.w), span(y - r.y, r.h, from.h));
            let (mut sum, mut n) = ([0u32; 4], 0);
            // Eight steps each way are plenty for a thumbnail.
            for y in (y0..y1).step_by(((y1 - y0) / 8).max(1) as usize) { for x in (x0..x1).step_by(((x1 - x0) / 8).max(1) as usize) {
                let q = from.px[(y * from.w + x) as usize];
                sum[0] += q >> 16 & 0xFF; sum[1] += q >> 8 & 0xFF; sum[2] += q & 0xFF; sum[3] += q >> 24; n += 1;
            } }
            if n > 0 { *p = mix(*p, sum[0] / n << 16 | sum[1] / n << 8 | sum[2] / n, (c * (sum[3] / n) as f32) as u32) }
        })
    }
}

struct Shape { x: f32, y: f32, w: f32, h: f32, r: f32 }
impl Shape {
    fn new(r: Rect, radius: f32) -> Shape {
        let (w, h) = (r.w as f32 / 2.0, r.h as f32 / 2.0);
        Shape { x: r.x as f32 + w - 0.5, y: r.y as f32 + h - 0.5, w, h, r: radius.min(w).min(h) }
    }
    /// How far inside the edge the middle of a pixel lies.
    #[inline(always)]
    fn depth(&self, x: i32, y: i32) -> f32 {
        let (qx, qy) = ((x as f32 - self.x).abs() - self.w + self.r, (y as f32 - self.y).abs() - self.h + self.r);
        let (ox, oy) = (qx.max(0.0), qy.max(0.0));
        self.r - (ox * ox + oy * oy).sqrt() - qx.max(qy).min(0.0)
    }
    #[inline(always)]
    fn cover(&self, x: i32, y: i32) -> f32 { (self.depth(x, y) + 0.5).clamp(0.0, 1.0) }
}

/// How much of each pixel of a row lies inside of closed lines. Lines that cross each other still count as inside.
pub fn covered(lines: &[Vec<(f32, f32)>], from: (i32, i32), cover: &mut [f32], hits: &mut Vec<(f32, bool)>) {
    cover.fill(0.0);
    let w = cover.len() as f32;
    for sub in 0..4 {
        let at = from.1 as f32 + (sub as f32 + 0.5) / 4.0;
        hits.clear();
        for l in lines { for i in 0..l.len() {
            let (a, b) = (l[i], l[(i + 1) % l.len()]);
            if (a.1 <= at) != (b.1 <= at) { hits.push((a.0 + (at - a.1) / (b.1 - a.1) * (b.0 - a.0) - from.0 as f32, b.1 > a.1)) }
        } }
        hits.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut turns = 0;
        for pair in hits.windows(2) {
            turns += if pair[0].1 { 1 } else { -1 };
            if turns == 0 { continue }
            let (a, b) = (pair[0].0.clamp(0.0, w), pair[1].0.clamp(0.0, w));
            for x in a as usize..(b.ceil() as usize).min(cover.len()) { cover[x] += ((x as f32 + 1.0).min(b) - (x as f32).max(a)).max(0.0) / 4.0 }
        }
    }
}

pub fn around(points: &[(f32, f32)], more: f32) -> Rect {
    let (mut a, mut b) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
    for p in points { a = (a.0.min(p.0), a.1.min(p.1)); b = (b.0.max(p.0), b.1.max(p.1)) }
    if points.is_empty() { return Rect::default() }
    let (x, y) = ((a.0 - more).floor() as i32, (a.1 - more).floor() as i32);
    Rect::new(x, y, (b.0 + more).ceil() as i32 - x, (b.1 + more).ceil() as i32 - y)
}
