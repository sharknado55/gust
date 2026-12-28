//! Presses the real keys and measures when the screen shows the overlay. It takes over keyboard and screen for a while.
//! The time runs from just before the key is sent until the picture of the desktop with the overlay was presented, as seen by a
//! second program that watches the desktop (DXGI duplication, `LastPresentTime`). Esc ends each run, so nothing is copied.
use std::{process::Command, thread::sleep, time::Duration};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::{Direct3D::*, Direct3D11::*, Dxgi::*};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Performance::*;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::WindowsProgramming::QueryProcessCycleTime;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn rest(ms: u64) { sleep(Duration::from_millis(ms)) }
fn now() -> i64 { let mut t = 0; unsafe { QueryPerformanceCounter(&mut t).unwrap() } t }
fn keys(all: &[(VIRTUAL_KEY, bool)]) {
    let list: Vec<INPUT> = all.iter().map(|(k, down)| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: *k, dwFlags: if *down { KEYBD_EVENT_FLAGS(0) } else { KEYEVENTF_KEYUP }, ..Default::default() } } }).collect();
    unsafe { SendInput(&list, size_of::<INPUT>() as i32); }
}
struct Watch { device: ID3D11Device, context: ID3D11DeviceContext, copy: IDXGIOutputDuplication, last: Vec<u32>, freq: f64 }
impl Watch {
    fn new() -> Result<Watch> { unsafe {
        let (mut d, mut c) = (None, None);
        D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, None, D3D11_CREATE_DEVICE_FLAG(0), None, D3D11_SDK_VERSION, Some(&mut d), None, Some(&mut c))?;
        let (device, context) = (d.unwrap(), c.unwrap());
        let copy = device.cast::<IDXGIDevice>()?.GetAdapter()?.EnumOutputs(0)?.cast::<IDXGIOutput1>()?.DuplicateOutput(&device)?;
        let mut f = 0; QueryPerformanceFrequency(&mut f)?;
        Ok(Watch { device, context, copy, last: vec![], freq: f as f64 })
    } }
    /// The next picture of the desktop: when it was presented, and a grid of its pixels.
    fn next(&mut self, wait: u32) -> Option<(i64, Vec<u32>)> { unsafe {
        let (mut i, mut r) = (DXGI_OUTDUPL_FRAME_INFO::default(), None);
        self.copy.AcquireNextFrame(wait, &mut i, &mut r).ok()?;
        let got = (|| {
            if i.LastPresentTime == 0 { return None }
            let t: ID3D11Texture2D = r?.cast().ok()?;
            let mut d = D3D11_TEXTURE2D_DESC::default(); t.GetDesc(&mut d);
            let (w, h) = (d.Width, d.Height);
            let mut s = None;
            self.device.CreateTexture2D(&D3D11_TEXTURE2D_DESC { MipLevels: 1, ArraySize: 1, Usage: D3D11_USAGE_STAGING, BindFlags: 0, CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32, MiscFlags: 0, ..d }, None, Some(&mut s)).ok()?;
            let s = s?;
            self.context.CopyResource(&s, &t);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            self.context.Map(&s, 0, D3D11_MAP_READ, 0, Some(&mut m)).ok()?;
            let mut px = vec![];
            for y in (150..h).step_by(41) { for x in (0..w).step_by(37) { px.push(*((m.pData as *const u8).add((y * m.RowPitch + x * 4) as usize) as *const u32) & 0xFFFFFF) } }
            self.context.Unmap(&s, 0);
            Some((i.LastPresentTime, px))
        })();
        let _ = self.copy.ReleaseFrame();
        got
    } }
    fn drain(&mut self) { for _ in 0..12 { let Some((_, p)) = self.next(30) else { break }; self.last = p } }
    /// Milliseconds from the key to the first picture that is the dark one from before, then to the frozen one. While it is
    /// measured the frozen one has the veil in it, so it is dark twice and can be told apart.
    fn until_shown(&mut self, from: i64) -> Option<(f64, f64)> {
        let dark = |p: u32| (p >> 1 & 0x7F7F7F) + 0x05070A;
        let near = |a: u32, b: u32| [0, 8, 16].iter().all(|s| ((a >> s & 0xFF) as i32 - (b >> s & 0xFF) as i32).abs() < 5);
        let mut first = None;
        let limit = now() + (self.freq * 0.5) as i64;
        while now() < limit {
            let Some((t, p)) = self.next(100) else { continue };
            let like = |f: &dyn Fn(u32) -> u32| p.iter().zip(&self.last).filter(|(a, b)| near(**a, f(**b))).count() * 10 > p.len() * 8;
            let ms = (t - from) as f64 * 1e3 / self.freq;
            if like(&|b| dark(dark(b))) { return Some((first.unwrap_or(ms), ms)) }
            if first.is_none() && like(&dark) { first = Some(ms) }
        }
        first.map(|f| (f, f64::NAN))
    }
}
fn tell(name: &str, both: Vec<(f64, f64)>, asked: usize) {
    one_line(name, both.iter().map(|b| b.0).collect(), asked);
    one_line("   the frozen picture in place", both.iter().map(|b| b.1).filter(|b| !b.is_nan()).collect(), asked);
}
fn one_line(name: &str, mut all: Vec<f64>, asked: usize) {
    if all.is_empty() { println!("{name}: nothing seen in {asked} runs"); return }
    let first = all[0];
    all.sort_by(f64::total_cmp);
    println!("{name:34} {}/{asked} seen, first {first:5.1}, median {:5.1}, p95 {:5.1}, worst {:5.1} ms", all.len(), all[all.len() / 2], all[all.len() * 95 / 100], all[all.len() - 1]);
}
fn screen(x: i32, y: i32, w: i32, h: i32) -> Vec<u32> { unsafe {
    use windows::Win32::Graphics::Gdi::*;
    let dc = GetDC(None); let m = CreateCompatibleDC(dc);
    let i = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: 40, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
    let mut bits = std::ptr::null_mut();
    let b = CreateDIBSection(m, &i, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
    SelectObject(m, b);
    let _ = BitBlt(m, 0, 0, w, h, dc, x, y, SRCCOPY); let _ = GdiFlush();
    std::slice::from_raw_parts(bits as *const u32, (w * h) as usize).to_vec()
} }
fn main() -> Result<()> { unsafe {
    let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let home = std::env::args().nth(1).expect("a folder for settings and times");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(format!("{home}/settings.txt"), "known=yes\n").unwrap();
    let start = |seen: bool| { let mut c = Command::new("target/release/gust.exe"); if seen { c.env("GUST_SEEN", "1"); } let c = c.arg("--quiet").env("GUST_HOME", &home).env("GUST_TRACE", format!("{home}/trace.txt")).spawn().unwrap(); rest(900); c };
    let mut watch = Watch::new()?;
    let prt = [(VK_SNAPSHOT, true), (VK_SNAPSHOT, false)];
    let wss = [(VK_LWIN, true), (VK_LSHIFT, true), (VK_S, true), (VK_S, false), (VK_LSHIFT, false), (VK_LWIN, false)];
    let one = |watch: &mut Watch, k: &[(VIRTUAL_KEY, bool)], n: u64| {
        watch.drain();
        let t = now();
        keys(k);
        let r = watch.until_shown(t);
        rest(40);
        keys(&[(VK_ESCAPE, true), (VK_ESCAPE, false)]);
        rest(170 + n * 7 % 40);
        r
    };
    // The very first press after a start, five starts.
    let mut cold = vec![];
    for i in 0..5 { let mut g = start(true); cold.extend(one(&mut watch, &prt, i)); let _ = Command::new("target/release/gust.exe").arg("--quit").status(); let _ = g.wait(); }
    tell("first press after a start", cold, 5);
    let mut g = start(true);
    tell("Print Screen", (0..50).filter_map(|i| one(&mut watch, &prt, i)).collect(), 50);
    tell("Win + Shift + S", (0..20).filter_map(|i| one(&mut watch, &wss, i)).collect(), 20);
    // As after hours of waiting: Windows has taken its memory away.
    let p = OpenProcess(PROCESS_SET_QUOTA | PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, false, g.id())?;
    tell("Print Screen, memory taken away", (0..10).filter_map(|i| { let _ = EmptyWorkingSet(p); rest(50); one(&mut watch, &prt, i) }).collect(), 10);
    let mut class = [0u16; 64];
    let n = GetClassNameW(GetForegroundWindow(), &mut class);
    println!("in front afterwards: {}", String::from_utf16_lossy(&class[..n as usize]));

    let _ = Command::new("target/release/gust.exe").arg("--quit").status(); let _ = g.wait();
    // From here on as it really runs, with the veil left out of the picture.
    let mut g = start(false);
    let p = OpenProcess(PROCESS_SET_QUOTA | PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, false, g.id())?;
    // One real copy. What was on the clipboard is put back.
    let mut kept = vec![];
    if OpenClipboard(None).is_ok() {
        let mut f = 0;
        loop {
            f = EnumClipboardFormats(f);
            if f == 0 { break }
            if matches!(f, 2 | 3 | 9 | 14 | 0x80..=0x8E | 0x300..=0x3FF) { continue }
            let Ok(h) = GetClipboardData(f) else { continue };
            let m = HGLOBAL(h.0); let p = GlobalLock(m) as *const u8;
            if !p.is_null() { kept.push((f, std::slice::from_raw_parts(p, GlobalSize(m)).to_vec())); let _ = GlobalUnlock(m); }
        }
        let _ = CloseClipboard();
    }
    let main = FindWindowW(w!("GustMain"), None)?;
    watch.drain();
    let plain = screen(300, 300, 120, 80);
    keys(&prt); rest(250);
    let over = FindWindowW(w!("GustOverlay"), None)?;
    println!("the overlay is in front: {}", GetForegroundWindow() == over);
    for (m, x, y) in [(WM_LBUTTONDOWN, 300, 300), (WM_MOUSEMOVE, 420, 380), (WM_LBUTTONUP, 420, 380)] { let _ = PostMessageW(over, m, WPARAM(0), LPARAM((y << 16 | x) as isize)); rest(30) }
    rest(150);
    if OpenClipboard(None).is_ok() {
        if let Ok(h) = GetClipboardData(8) { let m = HGLOBAL(h.0); let p = GlobalLock(m) as *const i32; if !p.is_null() { println!("copied: {} x {}", *p.add(1), *p.add(2));
            let got = std::slice::from_raw_parts(p.add(10) as *const u32, 120 * 80);
            let same = (0..80).flat_map(|y| (0..120).map(move |x| (x, y))).filter(|(x, y)| (got[(79 - y) * 120 + x] ^ plain[y * 120 + x]) & 0xFFFFFF == 0).count();
            println!("pixels like the screen before, without the veil: {same} of 9600"); let _ = GlobalUnlock(m); } }
        let _ = EmptyClipboard();
        let mut back = 0;
        for (f, b) in &kept { if let Ok(m) = GlobalAlloc(GMEM_MOVEABLE, b.len()) { let p = GlobalLock(m) as *mut u8; std::ptr::copy_nonoverlapping(b.as_ptr(), p, b.len()); let _ = GlobalUnlock(m); if SetClipboardData(*f, HANDLE(m.0)).is_ok() { back += 1 } } }
        let _ = CloseClipboard();
        println!("clipboard: {back} of {} formats put back", kept.len());
    }
    let state = SendMessageW(main, WM_APP + 4, WPARAM(0), LPARAM(0)).0;
    println!("state: hook {}, keys taken by others {:#b}", state >> 1 & 1, state >> 2 & 0x1F);
    // At rest.
    rest(6500);
    let times = || { let mut t = [FILETIME::default(); 4]; let [a, b, c, d] = &mut t; let _ = GetProcessTimes(p, a, b, c, d); (t[2].dwLowDateTime as u64 | (t[2].dwHighDateTime as u64) << 32) + (t[3].dwLowDateTime as u64 | (t[3].dwHighDateTime as u64) << 32) };
    let (a, mut c0, mut c1) = (times(), 0, 0);
    let _ = QueryProcessCycleTime(p, &mut c0);
    rest(15000);
    let _ = QueryProcessCycleTime(p, &mut c1);
    let mut m = PROCESS_MEMORY_COUNTERS_EX::default();
    let _ = GetProcessMemoryInfo(p, &mut m as *mut _ as *mut _, size_of_val(&m) as u32);
    println!("at rest for 15 s: {:.1} ms of CPU, {} cycles, private {:.1} MB, working set {:.1} MB", (times() - a) as f64 / 1e4, c1 - c0, m.PrivateUsage as f64 / 1048576.0, m.WorkingSetSize as f64 / 1048576.0);
    let _ = PostMessageW(main, WM_CLOSE, WPARAM(0), LPARAM(0));
    println!("quit: {}", g.wait().unwrap());
    Ok(())
} }
