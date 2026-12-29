//! Pretends to be a game in a window without a border, on the real screen, and presses Print Screen in it. Each round behaves
//! badly in another way. Gust has to be running and the mouse and keys left alone. Esc ends each snip, so nothing is copied.
//! Not covered: real 3D drawing, games that run as administrator, exclusive full screen, and what an anti-cheat does.
use std::{sync::atomic::{AtomicBool, Ordering::Relaxed}, time::{Duration, Instant}};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

static REACHED: AtomicBool = AtomicBool::new(false);
unsafe extern "system" fn swallow(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == 0 && (*(l.0 as *const KBDLLHOOKSTRUCT)).vkCode == VK_SNAPSHOT.0 as u32 { REACHED.store(true, Relaxed); return LRESULT(1) }
    CallNextHookEx(None, code, w, l)
}
unsafe extern "system" fn event(w: HWND, m: u32, a: WPARAM, l: LPARAM) -> LRESULT { DefWindowProcW(w, m, a, l) }
unsafe fn tap(k: VIRTUAL_KEY) {
    for flags in [KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP] {
        SendInput(&[INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: k, dwFlags: flags, ..Default::default() } } }], size_of::<INPUT>() as i32);
    }
}
unsafe fn take_front(w: HWND) {
    let other = GetWindowThreadProcessId(GetForegroundWindow(), None);
    let me = GetCurrentThreadId();
    if other != 0 && other != me { let _ = AttachThreadInput(me, other, true); }
    let _ = SetForegroundWindow(w);
    if other != 0 && other != me { let _ = AttachThreadInput(me, other, false); }
}

fn main() -> Result<()> { unsafe {
    let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
    let me: HINSTANCE = GetModuleHandleW(None)?.into();
    RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(event), hInstance: me, lpszClassName: w!("PretendedGame"), hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0), ..Default::default() });
    let over = FindWindowW(w!("GustMain"), None).and_then(|_| FindWindowW(w!("GustOverlay"), None)).expect("Gust is not running");
    // Several windows have this class. The one that comes to the front is the frozen picture.
    let _ = over;
    let is_gust = |w: HWND| { let mut n = [0u16; 32]; let k = GetClassNameW(w, &mut n); String::from_utf16_lossy(&n[..k as usize]) == "GustOverlay" };
    let mut before = RECT::default(); let _ = GetClipCursor(&mut before);
    for round in ["plain", "holds the mouse", "keeps the key", "takes the front back", "locks the front", "goes on top again"] {
        let game = CreateWindowExW(WS_EX_TOPMOST, w!("PretendedGame"), w!("Pretended game"), WS_POPUP | WS_VISIBLE, 0, 0, sw, sh, None, None, me, None)?;
        take_front(game);
        let hook = if round == "keeps the key" { Some(SetWindowsHookExW(WH_KEYBOARD_LL, Some(swallow), me, 0)?) } else { None };
        REACHED.store(false, Relaxed);
        if round == "locks the front" { let _ = LockSetForegroundWindow(LSFW_LOCK); }
        let start = Instant::now();
        let (mut pressed, mut back, mut early) = (false, false, false);
        let mut result = String::new();
        while start.elapsed() < Duration::from_millis(3900) {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() { DispatchMessageW(&msg); }
            let t = start.elapsed().as_millis();
            if round == "holds the mouse" && (GetForegroundWindow() == game || t < 2300) { let _ = ClipCursor(Some(&RECT { left: sw / 2, top: sh / 2, right: sw / 2 + 1, bottom: sh / 2 + 1 })); }
            if t >= 2000 && !pressed { pressed = true; if GetForegroundWindow() != game { result = "the game was not in front, ".into() } tap(VK_SNAPSHOT) }
            if round == "takes the front back" && t >= 2300 && !back { back = true; take_front(game) }
            if round == "goes on top again" && t >= 2300 && !back { back = true; let _ = SetWindowPos(game, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); let _ = SetForegroundWindow(game); }
            if t >= 3400 && !early {
                early = true;
                let mut c = RECT::default(); let _ = GetClipCursor(&mut c);
                let top = is_gust(WindowFromPoint(POINT { x: sw / 3, y: sh / 2 }));
                result += &format!("open {top}, in front {}, mouse free {}{}", is_gust(GetForegroundWindow()), c.right - c.left > 1, if REACHED.load(Relaxed) { ", the game got the key" } else { "" });
                if top { tap(VK_ESCAPE) }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        println!("{round:22} {result}");
        if let Some(h) = hook { let _ = UnhookWindowsHookEx(h); }
        if round == "locks the front" { let _ = LockSetForegroundWindow(LSFW_UNLOCK); }
        let _ = ClipCursor(None);
        let _ = DestroyWindow(game);
    }
    Ok(())
} }
