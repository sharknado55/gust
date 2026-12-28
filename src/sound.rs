//! The click of a shutter, made here: one low, full knock. Windows' sound part is loaded with the first one.
//! Speakers that were quiet for a while need a moment to wake up and swallow what is played meanwhile. So something nobody can
//! hear plays while the overlay is open, and a click without an overlay before it gets a quiet start.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::OnceLock;
use windows::core::PCWSTR;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::SystemInformation::GetTickCount64;

const RATE: usize = 44100;
/// How long speakers take to wake up, and how long they surely stay awake, in milliseconds.
const WAKING: u64 = 250;
const AWAKE: u64 = 2000;

/// The quiet sound is playing.
static LOOP: AtomicBool = AtomicBool::new(false);
/// Since when something plays, and when the last of it ended.
static SINCE: AtomicU64 = AtomicU64::new(0);
static ENDED: AtomicU64 = AtomicU64::new(0);

/// Some milliseconds of almost nothing, then the knock. Complete silence would let some speakers sleep on.
fn wave(quiet: usize, knock: bool) -> Vec<u8> {
    let lead = RATE * quiet / 1000;
    let n = lead + if knock { RATE * 6 / 100 } else { 0 };
    let mut seed = 0x2545_F491u32;
    let (mut soft, mut b) = (0.0f32, Vec::with_capacity(44 + n * 2));
    let long = (n * 2) as u32;
    b.extend(b"RIFF"); b.extend((36 + long).to_le_bytes()); b.extend(b"WAVEfmt "); b.extend(16u32.to_le_bytes());
    b.extend([1, 0, 1, 0]); b.extend((RATE as u32).to_le_bytes()); b.extend((RATE as u32 * 2).to_le_bytes()); b.extend([2, 0, 16, 0]);
    b.extend(b"data"); b.extend(long.to_le_bytes());
    for i in 0..n {
        if i < lead { b.extend((if i / 50 % 2 == 0 { 1i16 } else { -1 }).to_le_bytes()); continue }
        seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5;
        let noise = seed as f32 / u32::MAX as f32 * 2.0 - 1.0;
        soft += (noise - soft) * 0.45;
        let t = (i - lead) as f32 / RATE as f32;
        let rise = (t * 4000.0).min(1.0);
        let v = rise * 0.42 * (soft * (-t * 260.0).exp() + 0.5 * (t * 1500.0 * std::f32::consts::TAU).sin() * (-t * 208.0).exp());
        b.extend(((v.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    b
}

/// Windows reads the sound while it plays, so it has to stay where it is.
fn play(w: &'static [u8], more: SND_FLAGS) { unsafe { let _ = PlaySoundW(PCWSTR(w.as_ptr() as *const u16), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT | more); } }
fn now() -> u64 { unsafe { GetTickCount64() } }
fn awake() -> bool { LOOP.load(Relaxed) || now() < ENDED.load(Relaxed) + AWAKE }

/// Wakes the speakers, because a click may follow.
pub fn ready() {
    static W: OnceLock<Vec<u8>> = OnceLock::new();
    if crate::shot::pretended().is_some() { return }
    if !awake() { SINCE.store(now(), Relaxed) }
    LOOP.store(true, Relaxed);
    play(W.get_or_init(|| wave(1000, false)), SND_LOOP);
}
/// No click came.
pub fn hush() {
    if !LOOP.swap(false, Relaxed) { return }
    ENDED.store(now(), Relaxed);
    unsafe { let _ = PlaySoundW(PCWSTR::null(), None, SND_FLAGS(0)); }
}
pub fn click() {
    static SHORT: OnceLock<Vec<u8>> = OnceLock::new();
    static LONG: OnceLock<Vec<u8>> = OnceLock::new();
    if crate::shot::pretended().is_some() { return }
    let warm = awake() && now() >= SINCE.load(Relaxed) + WAKING;
    if !awake() { SINCE.store(now(), Relaxed) }
    LOOP.store(false, Relaxed);
    ENDED.store(now(), Relaxed);
    play(if warm { SHORT.get_or_init(|| wave(15, true)) } else { LONG.get_or_init(|| wave(WAKING as usize, true)) }, SND_FLAGS(0));
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_short_quiet_click() {
        for quiet in [15, 250] {
            let w = super::wave(quiet, true);
            let v: Vec<i16> = w[44..].chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
            let loud = v.iter().map(|v| v.unsigned_abs()).max().unwrap();
            assert!((8000..26000).contains(&loud), "{loud}");
            assert!(v[..super::RATE * quiet / 1000].iter().all(|v| v.abs() == 1));
            assert!(v[v.len() - 50..].iter().all(|v| v.unsigned_abs() < 60));
        }
    }
    /// How long the waking holds up the overlay: `cargo test --release -- --ignored --nocapture`. Nothing can be heard.
    #[test]
    #[ignore]
    fn waking_is_quick() {
        for _ in 0..4 {
            let t = std::time::Instant::now();
            super::ready();
            let a = t.elapsed();
            std::thread::sleep(std::time::Duration::from_millis(400));
            let t = std::time::Instant::now();
            super::hush();
            println!("ready {a:?}, hush {:?}", t.elapsed());
        }
    }
}
