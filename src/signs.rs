//! The signs on buttons: lines with round ends, drawn on a field of 24 by 24.

use crate::pic::{Pic, Rect};
use std::f32::consts::PI;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sign { Area, Free, Window, Full, Close, Pen, Felt, Eraser, Crop, Undo, Redo, Copy, Save, New, Check }

type Line = Vec<(f32, f32)>;

fn arc(x: f32, y: f32, r: f32, from: f32, to: f32) -> Line {
    (0..=12).map(|i| { let a = (from + (to - from) * i as f32 / 12.0) * PI / 180.0; (x + r * a.cos(), y + r * a.sin()) }).collect()
}
fn boxed(x: f32, y: f32, w: f32, h: f32, r: f32) -> Line {
    let mut l = arc(x + r, y + r, r, 180.0, 270.0);
    l.extend(arc(x + w - r, y + r, r, 270.0, 360.0));
    l.extend(arc(x + w - r, y + h - r, r, 0.0, 90.0));
    l.extend(arc(x + r, y + h - r, r, 90.0, 180.0));
    l.push(l[0]);
    l
}
/// Four corners of a frame, which is also the sign of the app.
fn corners() -> Vec<Line> {
    let corner = |x: f32, y: f32, dx: f32, dy: f32, from: f32| {
        let mut l = vec![(x, y + 5.0 * dy)];
        let mut a = arc(x + 2.0 * dx, y + 2.0 * dy, 2.0, from, from + 90.0);
        if (a[0].0 - x).abs() > 0.01 { a.reverse() }
        l.extend(a);
        l.push((x + 5.0 * dx, y));
        l
    };
    vec![corner(4.0, 5.0, 1.0, 1.0, 180.0), corner(20.0, 5.0, -1.0, 1.0, 270.0), corner(20.0, 19.0, -1.0, -1.0, 0.0), corner(4.0, 19.0, 1.0, -1.0, 90.0)]
}

fn lines(sign: Sign) -> Vec<Line> {
    match sign {
        Sign::Area => vec![boxed(4.0, 6.0, 16.0, 12.0, 2.5)],
        Sign::Free => vec![(0..=40).map(|i| { let a = i as f32 / 40.0 * 2.0 * PI; let r = 7.2 + 1.3 * (2.0 * a + 0.6).sin() + 0.8 * (3.0 * a).cos(); (12.0 + r * a.cos(), 12.0 + 0.86 * r * a.sin()) }).collect()],
        Sign::Window => vec![boxed(4.0, 5.0, 16.0, 14.0, 2.5), vec![(4.0, 9.5), (20.0, 9.5)]],
        Sign::Full => corners(),
        Sign::Close => vec![vec![(7.0, 7.0), (17.0, 17.0)], vec![(17.0, 7.0), (7.0, 17.0)]],
        Sign::Pen => vec![vec![(5.0, 19.0), (6.0, 15.0), (16.0, 5.0), (19.0, 8.0), (9.0, 18.0), (5.0, 19.0)], vec![(13.7, 7.3), (16.7, 10.3)]],
        Sign::Felt => vec![vec![(9.0, 12.0), (16.5, 4.5), (19.5, 7.5), (12.0, 15.0)], vec![(9.0, 12.0), (12.0, 15.0), (9.5, 17.0), (7.0, 14.5), (9.0, 12.0)], vec![(4.5, 20.0), (19.5, 20.0)]],
        Sign::Eraser => vec![vec![(10.0, 19.0), (5.0, 14.0), (14.0, 5.0), (20.0, 11.0), (12.0, 19.0), (10.0, 19.0)], vec![(9.2, 9.8), (15.2, 15.8)], vec![(12.0, 19.0), (19.0, 19.0)]],
        Sign::Crop => vec![vec![(7.0, 3.5), (7.0, 17.0), (20.5, 17.0)], vec![(3.5, 7.0), (17.0, 7.0), (17.0, 20.5)]],
        Sign::Undo | Sign::Redo => {
            let mut l = vec![(5.0, 9.0), (14.0, 9.0)];
            l.extend(arc(14.0, 13.5, 4.5, -90.0, 90.0));
            l.push((9.0, 18.0));
            let mut all = vec![l, vec![(8.5, 5.5), (5.0, 9.0), (8.5, 12.5)]];
            if sign == Sign::Redo { for p in all.iter_mut().flatten() { p.0 = 24.0 - p.0 } }
            all
        }
        Sign::Copy => vec![boxed(8.5, 8.5, 11.0, 11.0, 2.5), vec![(5.5, 15.5), (4.5, 14.0), (4.5, 7.0), (5.2, 5.2), (7.0, 4.5), (14.0, 4.5), (15.5, 5.5)]],
        Sign::Save => vec![vec![(12.0, 4.5), (12.0, 15.0)], vec![(7.5, 10.5), (12.0, 15.0), (16.5, 10.5)], vec![(5.0, 19.5), (19.0, 19.5)]],
        Sign::New => vec![vec![(12.0, 5.0), (12.0, 19.0)], vec![(5.0, 12.0), (19.0, 12.0)]],
        Sign::Check => vec![vec![(5.5, 12.5), (10.0, 17.0), (18.5, 7.5)]],
    }
}

/// Draws a sign in the middle of a button, `size` pixels wide.
pub fn draw(on: &mut Pic, sign: Sign, button: Rect, size: f32, colour: u32, alpha: u32) {
    let k = size / 24.0;
    let (x, y) = (button.x as f32 + (button.w as f32 - size) / 2.0, button.y as f32 + (button.h as f32 - size) / 2.0);
    for l in lines(sign) {
        let l: Line = l.iter().map(|p| (x + p.0 * k, y + p.1 * k)).collect();
        on.line(&l, (1.8 * k).max(1.2), colour, alpha, false);
    }
}
