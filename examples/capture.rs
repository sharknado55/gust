//! Compares ways to read the screen. Nothing that is read is kept or written.
use std::time::Instant;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::{Direct3D::*, Direct3D11::*, Dxgi::*, Gdi::*};
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn ms(t: Instant) -> f64 { t.elapsed().as_secs_f64() * 1e3 }
fn tell(name: &str, all: &[f64]) {
    let mut s = all[1..].to_vec();
    s.sort_by(f64::total_cmp);
    println!("{name:34} first {:6.2}  median {:6.2}  p95 {:6.2}  worst {:6.2} ms", all[0], s[s.len() / 2], s[s.len() * 95 / 100], s[s.len() - 1]);
}
fn memory() -> f64 { unsafe {
    let mut m = PROCESS_MEMORY_COUNTERS_EX::default();
    let _ = GetProcessMemoryInfo(GetCurrentProcess(), &mut m as *mut _ as *mut _, size_of_val(&m) as u32);
    m.PrivateUsage as f64 / 1048576.0
} }

fn main() -> Result<()> { unsafe {
    let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let (w, h) = (GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
    println!("{w}x{h}, private memory {:.1} MB", memory());
    let runs = 60;
    let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
    for (name, mode) in [("BitBlt, fresh DIB section", SRCCOPY), ("BitBlt with CAPTUREBLT", SRCCOPY | CAPTUREBLT)] {
        let mut all = vec![];
        for _ in 0..runs {
            let t = Instant::now();
            let screen = GetDC(None);
            let dc = CreateCompatibleDC(screen);
            let mut bits = std::ptr::null_mut();
            let b = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let old = SelectObject(dc, b);
            BitBlt(dc, 0, 0, w, h, screen, 0, 0, mode)?;
            let _ = GdiFlush();
            all.push(ms(t));
            SelectObject(dc, old); let _ = DeleteObject(b); let _ = DeleteDC(dc); ReleaseDC(None, screen);
            std::thread::sleep(std::time::Duration::from_millis(23));
        }
        tell(name, &all);
    }
    {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(screen);
        let mut bits = std::ptr::null_mut();
        let b = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
        SelectObject(dc, b);
        let mut all = vec![];
        for _ in 0..runs { let t = Instant::now(); BitBlt(dc, 0, 0, w, h, screen, 0, 0, SRCCOPY)?; let _ = GdiFlush(); all.push(ms(t)); std::thread::sleep(std::time::Duration::from_millis(23)); }
        tell("BitBlt, kept DIB section", &all);
    }
    println!("private memory after GDI {:.1} MB", memory());

    let t = Instant::now();
    let (mut device, mut context) = (None, None);
    D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, None, D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context))?;
    let (device, context) = (device.unwrap(), context.unwrap());
    println!("D3D11 device: {:.1} ms", ms(t));
    let output: IDXGIOutput1 = device.cast::<IDXGIDevice>()?.GetAdapter()?.EnumOutputs(0)?.cast()?;
    let staging = |d: &D3D11_TEXTURE2D_DESC| -> Result<ID3D11Texture2D> {
        let mut t = None;
        device.CreateTexture2D(&D3D11_TEXTURE2D_DESC { MipLevels: 1, ArraySize: 1, Usage: D3D11_USAGE_STAGING, BindFlags: 0, CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32, MiscFlags: 0, ..*d }, None, Some(&mut t))?;
        Ok(t.unwrap())
    };
    let mut buffer = vec![0u8; (w * h * 4) as usize];
    let (mut fresh, mut kept) = (vec![], vec![]);
    let mut empty = 0;
    let mut take = |dup: &IDXGIOutputDuplication, wait: u32| -> Result<()> {
        let (mut f, mut r) = (DXGI_OUTDUPL_FRAME_INFO::default(), None);
        dup.AcquireNextFrame(wait, &mut f, &mut r)?;
        let tex: ID3D11Texture2D = r.unwrap().cast()?;
        let mut d = D3D11_TEXTURE2D_DESC::default();
        tex.GetDesc(&mut d);
        let s = staging(&d)?;
        context.CopyResource(&s, &tex);
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        context.Map(&s, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
        for y in 0..d.Height as usize { std::ptr::copy_nonoverlapping((m.pData as *const u8).add(y * m.RowPitch as usize), buffer.as_mut_ptr().add(y * w as usize * 4), w as usize * 4) }
        if buffer.iter().step_by(4099).all(|b| matches!(b, 0 | 255)) { empty += 1 }
        context.Unmap(&s, 0);
        dup.ReleaseFrame()
    };
    for _ in 0..runs {
        let t = Instant::now();
        let dup = output.DuplicateOutput(&device)?;
        if take(&dup, 200).is_ok() { fresh.push(ms(t)) }
        drop(dup);
        std::thread::sleep(std::time::Duration::from_millis(23));
    }
    if fresh.len() > 2 { tell("Duplication, opened per press", &fresh) }
    let dup = output.DuplicateOutput(&device)?;
    for _ in 0..runs { let t = Instant::now(); if take(&dup, 0).is_ok() { kept.push(ms(t)) } std::thread::sleep(std::time::Duration::from_millis(23)); }
    println!("kept open: {} of {runs} had a new frame", kept.len());
    if kept.len() > 2 { tell("Duplication, kept open", &kept) }
    println!("empty pictures: {empty} of {}", fresh.len() + kept.len());
    println!("private memory with Direct3D {:.1} MB", memory());
    let _ = HWND::default();
    Ok(())
} }
