//! Google Sans Flex, as outlines. `letters.bin` is made by `examples/letters.rs`. A text with a letter that is not in there is
//! written by Windows in its own font.

use crate::pic::{Pic, Rect};
use std::sync::OnceLock;
use windows::core::w;
use windows::Win32::Foundation::COLORREF;
use windows::Win32::Graphics::Gdi::*;

pub const PLAIN: usize = 0;
pub const BOLD: usize = 1;
#[derive(Clone, Copy, PartialEq)]
pub enum How { Left, Middle, /// Cut in its middle when it is too long, as a path is.
    Path, /// As many lines as it takes.
    Lines }

struct Letter { wide: f32, lines: Vec<Vec<(f32, f32)>> }
type Font = Vec<(u16, Letter)>;

fn fonts() -> &'static [Font; 2] {
    static F: OnceLock<[Font; 2]> = OnceLock::new();
    F.get_or_init(|| {
        let mut b = include_bytes!("../assets/letters.bin").as_slice();
        let mut two = || { let v = u16::from_le_bytes([b[0], b[1]]); b = &b[2..]; v };
        std::array::from_fn(|_| (0..two()).map(|_| {
            let (code, wide) = (two(), two() as f32 / 1000.0);
            let lines = (0..two()).map(|_| (0..two()).map(|_| { let x = two() as i16 as f32 / 1000.0; (x, two() as i16 as f32 / 1000.0) }).collect()).collect();
            (code, Letter { wide, lines })
        }).collect())
    })
}
fn letter(weight: usize, c: char) -> Option<&'static Letter> { let f = &fonts()[weight]; f.binary_search_by_key(&(c as u32), |l| l.0 as u32).ok().map(|i| &f[i].1) }
fn known(text: &str) -> bool { text.chars().all(|c| letter(PLAIN, c).is_some()) }
pub fn width(text: &str, size: f32, weight: usize) -> f32 { text.chars().map(|c| letter(weight, c).map_or(0.6, |l| l.wide)).sum::<f32>() * size }

fn shorten(text: &str, size: f32, weight: usize, room: f32, path: bool) -> String {
    if width(text, size, weight) <= room { return text.into() }
    let all: Vec<char> = text.chars().collect();
    for n in (0..all.len()).rev() {
        // The beginning and the end of a path say the most.
        let head = if path { n.min(3) } else { n };
        let t: String = all[..head].iter().chain(&['…']).chain(&all[all.len() - (n - head)..]).collect();
        if width(&t, size, weight) <= room { return t }
    }
    String::new()
}

fn wrap(text: &str, size: f32, weight: usize, room: f32) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split(' ') {
        let last = lines.last_mut().unwrap();
        let longer = if last.is_empty() { word.to_string() } else { format!("{last} {word}") };
        if last.is_empty() || width(&longer, size, weight) <= room { *last = longer } else { lines.push(word.into()) }
    }
    lines
}

pub fn write(on: &mut Pic, text: &str, r: Rect, size: f32, weight: usize, colour: u32, how: How) {
    if how == How::Lines {
        let step = (size * 1.4).round() as i32;
        for (i, l) in wrap(text, size, weight, r.w as f32).iter().enumerate() { write(on, l, Rect::new(r.x, r.y + i as i32 * step, r.w, step), size, weight, colour, How::Left) }
        return;
    }
    if !known(text) { return by_windows(on, text, r, size, weight, colour, how) }
    let text = shorten(text, size, weight, r.w as f32, how == How::Path);
    let mut x = r.x as f32 + if how == How::Middle { ((r.w as f32 - width(&text, size, weight)) / 2.0).max(0.0) } else { 0.0 };
    // Capitals are 0.71 high. Their middle is the middle of the line, and they stand on whole pixels.
    let y = (r.y as f32 + r.h as f32 / 2.0 + 0.355 * size).round();
    for c in text.chars() {
        let Some(l) = letter(weight, c) else { continue };
        let lines: Vec<Vec<(f32, f32)>> = l.lines.iter().map(|l| l.iter().map(|p| (x + p.0 * size, y + p.1 * size)).collect()).collect();
        on.solid(&lines, colour);
        x += l.wide * size;
    }
}

fn by_windows(on: &mut Pic, text: &str, r: Rect, size: f32, weight: usize, colour: u32, how: How) { unsafe {
    let font = CreateFontW(-size.round() as i32, 0, 0, 0, if weight == BOLD { 600 } else { 400 }, 0, 0, 0, DEFAULT_CHARSET.0 as u32, 0, 0, ANTIALIASED_QUALITY.0 as u32, 0, w!("Segoe UI"));
    let old = SelectObject(on.dc, font);
    SetTextColor(on.dc, COLORREF((colour & 0xFF) << 16 | colour & 0xFF00 | colour >> 16 & 0xFF));
    let mut t: Vec<u16> = text.encode_utf16().collect();
    let place = match how { How::Middle => DT_CENTER, How::Path => DT_PATH_ELLIPSIS, _ => DT_LEFT };
    DrawTextW(on.dc, &mut t, &mut r.win(), place | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
    SelectObject(on.dc, old);
    let _ = DeleteObject(font);
    on.flush();
} }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn letters() {
        assert!(known("Win + Shift + S, 640 × 380 … Größe"));
        assert!(!known("日本"));
        assert!(width("MM", 10.0, BOLD) > width("ii", 10.0, BOLD));
        let s = shorten(r"C:\Users\Somebody\Pictures\Screenshots", 13.0, PLAIN, 150.0, true);
        assert!(s.starts_with(r"C:\…") && s.ends_with("shots"), "{s}");
        assert_eq!(wrap("one two three", 10.0, PLAIN, width("one two", 10.0, PLAIN) + 0.1), ["one two", "three"]);
    }
}
