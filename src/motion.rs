//! Springs for everything that moves. A timer drives them only while something is on its way, so rest costs nothing.

use windows::Win32::Foundation::BOOL;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Damping and stiffness.
type Kind = (f32, f32);
pub const SOFT: Kind = (1.0, 640.0);
pub const POP: Kind = (0.7, 520.0);
/// The two ends of something that stretches as it goes.
const FRONT: Kind = (0.86, 1100.0);
const BACK: Kind = (0.9, 420.0);

#[derive(Clone, Copy)]
pub struct Spring { pub at: f32, pub goal: f32, speed: f32, kind: Kind }

impl Spring {
    pub fn new(at: f32, kind: Kind) -> Spring { Spring { at, goal: at, speed: 0.0, kind } }
    /// Starts somewhere else and goes to its place.
    pub fn from(at: f32, goal: f32, kind: Kind) -> Spring { Spring { at, goal, speed: 0.0, kind } }
    pub fn jump(&mut self, to: f32) { self.at = to; self.goal = to; self.speed = 0.0 }
    /// True while it still moves.
    pub fn step(&mut self, seconds: f32) -> bool {
        if self.at == self.goal && self.speed == 0.0 { return false }
        if !moves() { self.jump(self.goal); return true }
        let (damping, stiffness) = self.kind;
        // Small steps keep it steady when a frame came late.
        let n = (seconds / 0.004).ceil().max(1.0);
        let dt = seconds / n;
        for _ in 0..n as i32 {
            self.speed += (stiffness * (self.goal - self.at) - 2.0 * damping * stiffness.sqrt() * self.speed) * dt;
            self.at += self.speed * dt;
        }
        if (self.at - self.goal).abs() < 0.004 && self.speed.abs() < 0.05 { self.jump(self.goal) }
        true
    }
}

/// A shape whose front hurries ahead and whose back follows. Counted in buttons, not in pixels.
#[derive(Clone, Copy)]
pub struct Drop { pub left: Spring, pub right: Spring }
impl Drop {
    pub fn new(at: f32) -> Drop { Drop { left: Spring::new(at, SOFT), right: Spring::new(at, SOFT) } }
    pub fn go(&mut self, to: f32) {
        if to == self.left.goal { return }
        let right = to > self.left.goal;
        self.left.kind = if right { BACK } else { FRONT };
        self.right.kind = if right { FRONT } else { BACK };
        self.left.goal = to;
        self.right.goal = to;
    }
    pub fn step(&mut self, seconds: f32) -> bool { self.left.step(seconds) | self.right.step(seconds) }
    /// How much of a button it covers, 0 to 1.
    pub fn covers(&self, i: f32) -> f32 { let (a, b) = (self.left.at.min(self.right.at), self.left.at.max(self.right.at)); (1.0 - (a - i).max(i - b).max(0.0) * 1.6).max(0.0) }
}

/// Time since the last frame.
#[derive(Clone, Copy, Default)]
pub struct Clock(i64);
impl Clock {
    pub fn tick(&mut self) -> f32 {
        let now = crate::keys::now();
        let gone = if self.0 == 0 { 0.016 } else { crate::keys::seconds(now - self.0) };
        self.0 = now;
        gone.clamp(0.001, 0.05)
    }
    pub fn stop(&mut self) { self.0 = 0 }
}

/// False when Windows is told to show no animations.
pub fn moves() -> bool {
    let mut on = BOOL(1);
    unsafe { let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)); }
    on.as_bool()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn arrives() {
        for kind in [SOFT, POP, FRONT, BACK] {
            let mut s = Spring::from(0.0, 1.0, kind);
            let mut n = 0;
            while s.step(0.016) { n += 1; assert!(s.at < 1.2 && n < 100) }
            assert_eq!(s.at, 1.0);
        }
    }
}
