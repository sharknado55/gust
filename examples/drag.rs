//! Drags a snip quickly on the real screen and looks at every picture Windows puts on it: is the moving border there?
//! Gust has to be running. The mouse is not used, the messages go straight to the overlay. A black window covers the screen
//! first, so nothing private is read. Esc ends it, so nothing is copied.
use std::{process::Command, thread::sleep, time::{Duration, Instant}};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::{Direct3D::*, Direct3D11::*, Dxgi::*, Gdi::*};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const ROWS: [usize; 5] = [230, 330, 430, 530, 630];
const COLUMNS: [usize; 5] = [230, 330, 430, 530, 630];
/// Where the white lines are along five rows or five columns.
type Seen = Vec<Vec<i32>>;

fn lines(mut at: impl FnMut(usize) -> u32, n: usize) -> Vec<i32> {
    let mut out = vec![];
    let mut on = false;
    for i in 0..n { let white = at(i) & 0xFFFFFF == 0xFFFFFF; if white && !on { out.push(i as i32) } on = white }
    out
}

fn main() -> Result<()> { unsafe {
    let exe = std::env::args().nth(1).expect("which gust.exe");
    let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let (w, h) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
    let black = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("Static"), w!(""), WS_POPUP, 0, 0, w, h, None, None, None, None)?;
    let _ = ShowWindow(black, SW_SHOWNOACTIVATE);
    let dc = GetDC(black);
    FillRect(dc, &RECT { left: 0, top: 0, right: w, bottom: h }, HBRUSH(GetStockObject(BLACK_BRUSH).0));
    ReleaseDC(black, dc);
    let _ = GdiFlush();
    sleep(Duration::from_millis(200));

    let (mut d, mut c) = (None, None);
    D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, None, D3D11_CREATE_DEVICE_FLAG(0), None, D3D11_SDK_VERSION, Some(&mut d), None, Some(&mut c))?;
    let (device, context) = (d.unwrap(), c.unwrap());
    let copy = device.cast::<IDXGIDevice>()?.GetAdapter()?.EnumOutputs(0)?.cast::<IDXGIOutput1>()?.DuplicateOutput(&device)?;
    let mut stage: Option<ID3D11Texture2D> = None;

    Command::new(&exe).arg("--snip").status().unwrap();
    sleep(Duration::from_millis(900));
    let over = FindWindowW(w!("GustOverlay"), None)?;
    let post = |m: u32, x: i32, y: i32| { let _ = PostMessageW(over, m, WPARAM(0), LPARAM((y << 16 | x) as isize)); };
    for (name, across, speed) in [("right, slow", true, 0.4f32), ("right, fast", true, 4.0), ("right, very fast", true, 8.0), ("down, slow", false, 0.4), ("down, fast", false, 4.0)] {
        let (mut frames, mut missing, mut torn, mut late) = (0, 0, 0, vec![]);
        for _ in 0..if speed < 1.0 { 1 } else { 5 } {
            post(WM_LBUTTONDOWN, 200, 200);
            post(WM_MOUSEMOVE, 700, 700);
            sleep(Duration::from_millis(60));
            while copy.AcquireNextFrame(20, &mut DXGI_OUTDUPL_FRAME_INFO::default(), &mut None).is_ok() { let _ = copy.ReleaseFrame(); }
            let far = if across { w - 60 } else { h - 60 };
            let start = Instant::now();
            // The moves come from their own thread, one every 4 ms, like from a mouse.
            let raw = over.0 as isize;
            let mover = std::thread::spawn(move || loop {
                let at = 700 + (start.elapsed().as_secs_f32() * 1000.0 * speed) as i32;
                let p = at.min(far);
                let (x, y) = if across { (p, 700) } else { (700, p) };
                let _ = PostMessageW(HWND(raw as *mut _), WM_MOUSEMOVE, WPARAM(1), LPARAM((y << 16 | x) as isize));
                if at >= far { break }
                sleep(Duration::from_millis(4));
            });
            while !mover.is_finished() {
                let (mut i, mut r) = (DXGI_OUTDUPL_FRAME_INFO::default(), None);
                if copy.AcquireNextFrame(20, &mut i, &mut r).is_err() { continue }
                if i.LastPresentTime != 0 {
                    let t: ID3D11Texture2D = r.unwrap().cast()?;
                    if stage.is_none() {
                        let mut d = D3D11_TEXTURE2D_DESC::default(); t.GetDesc(&mut d);
                        device.CreateTexture2D(&D3D11_TEXTURE2D_DESC { MipLevels: 1, ArraySize: 1, Usage: D3D11_USAGE_STAGING, BindFlags: 0, CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32, MiscFlags: 0, ..d }, None, Some(&mut stage))?;
                    }
                    let s = stage.as_ref().unwrap();
                    context.CopyResource(s, &t);
                    let mut m = D3D11_MAPPED_SUBRESOURCE::default();
                    context.Map(s, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
                    let px = |x: usize, y: usize| *((m.pData as *const u8).add(y * m.RowPitch as usize + x * 4) as *const u32);
                    let seen: Seen = if across { ROWS.iter().map(|y| lines(|x| px(x, *y), w as usize)).collect() } else { COLUMNS.iter().map(|x| lines(|y| px(*x, y), 1080.min(h as usize))).collect() };
                    if std::env::var_os("SHOW").is_some() && across && frames % 9 == 0 {
                        for y in [ROWS[0], ROWS[4]] {
                            let mut runs: Vec<(usize, u32)> = vec![];
                            for x in 0..w as usize { let p = px(x, y) & 0xFFFFFF; if runs.last().map_or(true, |r| r.1 != p) { runs.push((x, p)) } }
                            println!("  {y}: {}", runs.iter().take(12).map(|(x, p)| format!("{x}={p:06X}")).collect::<Vec<_>>().join(" "));
                        }
                    }
                    context.Unmap(s, 0);
                    frames += 1;
                    let ends: Vec<Option<i32>> = seen.iter().map(|l| l.iter().copied().filter(|p| *p > 600).next()).collect();
                    if ends.iter().any(|e| e.is_none()) { missing += 1 }
                    else if ends.iter().any(|e| *e != ends[0]) { torn += 1 }
                    if let Some(Some(e)) = ends.first() { late.push((700 + (start.elapsed().as_secs_f32() * 1000.0 * speed) as i32).min(far) - e) }
                }
                let _ = copy.ReleaseFrame();
            }
            let _ = mover.join();
            sleep(Duration::from_millis(50));
            post(WM_RBUTTONUP, 700, 700);
            sleep(Duration::from_millis(50));
        }
        late.sort();
        println!("{name:18} {frames:3} pictures, border missing in {missing}, in two places in {torn}, behind by {:?} px", late.get(late.len() / 2));
    }
    let _ = PostMessageW(over, WM_KEYDOWN, WPARAM(VK_ESCAPE.0 as usize), LPARAM(0));
    sleep(Duration::from_millis(400));
    let _ = DestroyWindow(black);
    Ok(())
} }
