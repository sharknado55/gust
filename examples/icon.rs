//! Draws the icon of the app: `cargo run --example icon`.
#![allow(dead_code)]
#[path = "../src/pic.rs"] mod pic;
use pic::Pic;

/// The largest one as a PNG, which is far smaller than a bitmap.
fn png(n: i32, bgra: &[u8]) -> Vec<u8> { unsafe {
    use windows::Win32::{Graphics::Imaging::*, System::Com::*};
    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    let works: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap();
    let mut room = vec![0u8; 1 << 20];
    let stream = works.CreateStream().unwrap();
    stream.InitializeFromMemory(&room).unwrap();
    let coder = works.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null()).unwrap();
    coder.Initialize(&stream, WICBitmapEncoderNoCache).unwrap();
    let (mut frame, mut options) = (None, None);
    coder.CreateNewFrame(&mut frame, &mut options).unwrap();
    let frame = frame.unwrap();
    frame.Initialize(None).unwrap();
    frame.SetSize(n as u32, n as u32).unwrap();
    frame.SetPixelFormat(&mut GUID_WICPixelFormat32bppBGRA.clone()).unwrap();
    frame.WritePixels(n as u32, n as u32 * 4, bgra).unwrap();
    frame.Commit().unwrap();
    coder.Commit().unwrap();
    let end = room.windows(8).position(|w| w == b"IEND\xAE\x42\x60\x82").unwrap() + 8;
    room.truncate(end);
    room
} }

/// Three streaks of wind: where each starts, where its curl begins, its height, how wide the curl is, and whether it goes up.
const GUST: [(f32, f32, f32, f32, bool); 3] = [(0.26, 0.44, 0.385, 0.085, true), (0.16, 0.72, 0.525, 0.115, true), (0.30, 0.56, 0.665, 0.085, false)];
/// Two are enough where there are few pixels.
const SMALL: [(f32, f32, f32, f32, bool); 2] = [(0.16, 0.64, 0.50, 0.15, true), (0.28, 0.50, 0.69, 0.085, false)];
/// A straight line that rolls up at its end.
fn curl(left: f32, x: f32, y: f32, r: f32, up: bool) -> Vec<(f32, f32)> {
    let way = if up { -1.0 } else { 1.0 };
    let mut all = vec![(left, y)];
    for i in 0..=48 { let a = i as f32 / 48.0 * 225f32.to_radians(); all.push((x + r * a.sin(), y + way * r * (1.0 - a.cos()))) }
    all
}

fn main() {
    let sizes = [16, 20, 24, 32, 48, 64, 256];
    let mut all = Vec::new();
    for n in sizes {
        let mut p = Pic::new(n, n).unwrap();
        let whole = p.whole();
        p.fill(whole, 0xFFFFFF);
        p.edge(whole, n as f32 * 0.24, (n as f32 / 48.0).max(0.8), 0x000000, 40);
        // Small ones get a thicker line, or it turns grey.
        let thick = n as f32 * if n < 32 { 0.095 } else { 0.075 };
        for (left, x, y, r, up) in if n < 32 { &SMALL[..] } else { &GUST[..] } {
            // On the middle of a pixel, so a thin line stays sharp.
            let y = &(((y * n as f32).floor() + 0.5) / n as f32);
            p.line(&curl(*left, *x, *y, *r, *up).iter().map(|q| (q.0 * n as f32, q.1 * n as f32)).collect::<Vec<_>>(), thick, 0x0A0A0A, 255, false) }
        p.cut_round(n as f32 * 0.24);
        // A bitmap with its rows from below, colours not yet multiplied, and an empty mask.
        let mut b = Vec::new();
        for v in [40u32, n as u32, 2 * n as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] { b.extend(v.to_le_bytes()) }
        for y in (0..n).rev() { for x in 0..n {
            let q = p.px()[(y * n + x) as usize]; let a = (q >> 24).max(1);
            let one = |s: u32| ((q >> s & 0xFF) * 255 / a).min(255) << s;
            b.extend((q & 0xFF00_0000 | one(16) | one(8) | one(0)).to_le_bytes());
        } }
        b.resize(b.len() + ((n as usize + 31) / 32 * 4) * n as usize, 0);
        if n == 256 { let rows: Vec<u8> = b[40..40 + 256 * 256 * 4].chunks(1024).rev().flatten().copied().collect(); b = png(n, &rows) }
        all.push((n, b));
    }
    let mut out = vec![0, 0, 1, 0, all.len() as u8, 0];
    let mut at = 6 + 16 * all.len();
    for (n, b) in &all { out.extend([*n as u8, *n as u8, 0, 0, 1, 0, 32, 0]); out.extend((b.len() as u32).to_le_bytes()); out.extend((at as u32).to_le_bytes()); at += b.len() }
    for (_, b) in all { out.extend(b) }
    std::fs::write("assets/gust.ico", out).unwrap();
}
