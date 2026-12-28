//! Keeps watching the screen for a few seconds, as a screen recorder does, so Gust can be tried beside it.
use windows::core::*;
use windows::Win32::Graphics::{Direct3D::*, Direct3D11::*, Dxgi::*};
use windows::Win32::Foundation::HMODULE;
fn main() -> Result<()> { unsafe {
    let mut d = None;
    D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_FLAG(0), None, D3D11_SDK_VERSION, Some(&mut d), None, None)?;
    let d = d.unwrap();
    let c = d.cast::<IDXGIDevice>()?.GetAdapter()?.EnumOutputs(0)?.cast::<IDXGIOutput1>()?.DuplicateOutput(&d)?;
    let end = std::time::Instant::now() + std::time::Duration::from_secs(8);
    while std::time::Instant::now() < end { let (mut i, mut r) = (Default::default(), None); if c.AcquireNextFrame(50, &mut i, &mut r).is_ok() { let _ = c.ReleaseFrame(); } }
    Ok(())
} }
