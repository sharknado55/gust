//! Black on white or white on black, whichever Windows is set to.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use windows::core::w;

static LIGHT: AtomicBool = AtomicBool::new(false);

/// Reads the setting of Windows again.
pub fn refresh() {
    let light = match std::env::var("GUST_LOOK").as_deref() { Ok("light") => true, Ok("dark") => false, _ => crate::settings::number(w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"), w!("AppsUseLightTheme")) != Some(0) };
    LIGHT.store(light, Relaxed);
}
pub fn light() -> bool { LIGHT.load(Relaxed) }
pub fn paper() -> u32 { if light() { 0xFFFFFF } else { 0x000000 } }
pub fn ink() -> u32 { if light() { 0x000000 } else { 0xFFFFFF } }
pub fn quiet() -> u32 { if light() { 0x5E5E5E } else { 0xA6A6A6 } }
/// What a picture lies on.
pub fn table() -> u32 { if light() { 0xEDEDED } else { 0x161616 } }
