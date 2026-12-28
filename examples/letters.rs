//! Turns Google Sans Flex into the few outlines Gust needs: `cargo run --example letters -- google_sans_flex.ttf`.
//! The font has 3.9 MB, the result a few KB. For each weight: number of letters, then for each one its code, its width, its
//! lines, and for each line its points in thousandths of the size, measured from the baseline downwards.
use std::cell::RefCell;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::{Direct2D::Common::*, DirectWrite::*};

#[implement(ID2D1SimplifiedGeometrySink)]
struct Lines(RefCell<Vec<Vec<(f32, f32)>>>);
impl ID2D1SimplifiedGeometrySink_Impl for Lines_Impl {
    fn SetFillMode(&self, _: D2D1_FILL_MODE) {}
    fn SetSegmentFlags(&self, _: D2D1_PATH_SEGMENT) {}
    fn BeginFigure(&self, p: &D2D_POINT_2F, _: D2D1_FIGURE_BEGIN) { self.0.borrow_mut().push(vec![(p.x, p.y)]) }
    fn AddLines(&self, p: *const D2D_POINT_2F, n: u32) { for p in unsafe { std::slice::from_raw_parts(p, n as usize) } { self.0.borrow_mut().last_mut().unwrap().push((p.x, p.y)) } }
    fn AddBeziers(&self, b: *const D2D1_BEZIER_SEGMENT, n: u32) {
        for b in unsafe { std::slice::from_raw_parts(b, n as usize) } {
            let mut all = self.0.borrow_mut();
            let l = all.last_mut().unwrap();
            let a = *l.last().unwrap();
            let bend = (a.0 - 2.0 * b.point1.x + b.point2.x).hypot(a.1 - 2.0 * b.point1.y + b.point2.y).max((b.point1.x - 2.0 * b.point2.x + b.point3.x).hypot(b.point1.y - 2.0 * b.point2.y + b.point3.y));
            let steps = ((bend * 0.75 / 3.0).sqrt().ceil()).max(1.0) as i32;
            for i in 1..=steps {
                let t = i as f32 / steps as f32; let u = 1.0 - t;
                let f = |a: f32, b: f32, c: f32, d: f32| u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d;
                l.push((f(a.0, b.point1.x, b.point2.x, b.point3.x), f(a.1, b.point1.y, b.point2.y, b.point3.y)));
            }
        }
    }
    fn EndFigure(&self, _: D2D1_FIGURE_END) {}
    fn Close(&self) -> Result<()> { Ok(()) }
}

fn main() -> Result<()> { unsafe {
    let path = HSTRING::from(std::env::args().nth(1).expect("the font"));
    let works: IDWriteFactory6 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
    let file = works.CreateFontFileReference(&path, None)?;
    let mut out: Vec<u8> = Vec::new();
    for weight in [500.0, 700.0] {
        let axis = |tag: &[u8; 4], value| DWRITE_FONT_AXIS_VALUE { axisTag: DWRITE_FONT_AXIS_TAG(u32::from_le_bytes(*tag)), value };
        let face = works.CreateFontFaceReference(&file, 0, DWRITE_FONT_SIMULATIONS_NONE, &[axis(b"wght", weight), axis(b"ROND", 100.0), axis(b"opsz", 18.0)])?.CreateFontFace()?;
        let mut m = DWRITE_FONT_METRICS::default();
        face.cast::<IDWriteFontFace>()?.GetMetrics(&mut m);
        println!("capitals {} of {}", m.capHeight, m.designUnitsPerEm);
        let codes: Vec<u32> = (0x20..0x7F).chain(0xC0..0x100).chain([0x2026, 0xD7]).collect();
        let mut glyphs = vec![0u16; codes.len()];
        face.GetGlyphIndices(codes.as_ptr(), codes.len() as u32, glyphs.as_mut_ptr())?;
        let mut all: Vec<(u32, u16)> = codes.into_iter().zip(glyphs).filter(|(_, g)| *g != 0).collect();
        all.sort(); all.dedup();
        out.extend((all.len() as u16).to_le_bytes());
        for (code, glyph) in all {
            let mut g = DWRITE_GLYPH_METRICS::default();
            face.GetDesignGlyphMetrics(&glyph, 1, &mut g, false)?;
            let sink: ID2D1SimplifiedGeometrySink = Lines(RefCell::default()).into();
            face.GetGlyphRunOutline(1000.0, &glyph, None, None, 1, false, false, &sink)?;
            let lines = sink.cast_object_ref::<Lines>()?.0.borrow().clone();
            out.extend((code as u16).to_le_bytes());
            out.extend(((g.advanceWidth * 1000 / m.designUnitsPerEm as u32) as u16).to_le_bytes());
            out.extend((lines.len() as u16).to_le_bytes());
            for l in lines { out.extend((l.len() as u16).to_le_bytes()); for p in l { out.extend((p.0.round() as i16).to_le_bytes()); out.extend((p.1.round() as i16).to_le_bytes()) } }
        }
    }
    std::fs::write("assets/letters.bin", &out).unwrap();
    println!("{} bytes", out.len());
    let _ = HWND::default();
    Ok(())
} }
