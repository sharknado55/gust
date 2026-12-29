//! The keys. Win + Shift + S belongs to Windows, so a hook catches it on its way, and Print Screen with it. The hook has a
//! thread of its own and only sends a message, so typing never waits. It is not called while a program that runs as
//! administrator is in front. For that case Print Screen is also asked for the ordinary way.

use crate::KEY;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicIsize, AtomicU32, Ordering::Relaxed};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// What a key asks for.
pub const SNIP: usize = 1;
pub const WINDOW: usize = 2;
pub const FULL: usize = 3;
pub const FILE: usize = 4;
pub const LEAVE: usize = 5;

static MAIN: AtomicIsize = AtomicIsize::new(0);
static THREAD: AtomicU32 = AtomicU32::new(0);
/// The overlay is open, so Esc is ours whatever is in front.
pub static OPEN: AtomicBool = AtomicBool::new(false);
/// When the last press arrived.
pub static PRESSED: AtomicI64 = AtomicI64::new(0);
/// Keys whose press was kept back, so the release is too.
static HELD: AtomicU32 = AtomicU32::new(0);
/// Which keys another program or Windows itself has asked for: bit 1 Print Screen, 2 with Alt, 3 with Ctrl, 4 with Win.
pub static TAKEN: AtomicU32 = AtomicU32::new(0);

pub fn now() -> i64 { let mut t = 0; unsafe { let _ = QueryPerformanceCounter(&mut t); } t }
pub fn seconds(ticks: i64) -> f32 { let mut f = 1; unsafe { let _ = QueryPerformanceFrequency(&mut f); } (ticks as f64 / f as f64) as f32 }
pub fn hooked() -> bool { THREAD.load(Relaxed) != 0 }

pub fn listen(main: HWND) {
    MAIN.store(main.0 as isize, Relaxed);
    let mut taken = 0;
    for (id, with) in [(SNIP, HOT_KEY_MODIFIERS(0)), (WINDOW, MOD_ALT), (FULL, MOD_CONTROL), (FILE, MOD_WIN)] {
        if unsafe { RegisterHotKey(main, id as i32, with | MOD_NOREPEAT, VK_SNAPSHOT.0 as u32) }.is_err() { taken |= 1 << id }
    }
    TAKEN.store(taken, Relaxed);
    let (ready, there) = std::sync::mpsc::channel();
    let _ = std::thread::Builder::new().stack_size(64 << 10).spawn(move || unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        let hook = || GetModuleHandleW(None).and_then(|me| SetWindowsHookExW(WH_KEYBOARD_LL, Some(key), me, 0));
        let mut at = hook();
        let _ = ready.send(if at.is_ok() { GetCurrentThreadId() } else { 0 });
        // Games set hooks of their own when they come to the front, and some keep keys for themselves. The newest hook is
        // asked first, so ours is set anew with every change of the window in front, and once more after the game had its turn.
        SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(front), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        let mut soon = 0;
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            match msg.message {
                FRONT => { if soon != 0 { let _ = KillTimer(None, soon); } soon = SetTimer(None, 0, 1500, None); again() }
                WM_TIMER => { let _ = KillTimer(None, msg.wParam.0); soon = 0; again() }
                // Windows drops a hook without a word when it was too slow, as in a busy game, so it is set anew now and then.
                HOOK => { if let Ok(new) = hook() { if let Ok(old) = at { let _ = UnhookWindowsHookEx(old); } at = Ok(new) } }
                NUDGE => nudge(),
                _ => {}
            }
        }
        if let Ok(h) = at { let _ = UnhookWindowsHookEx(h); }
    });
    THREAD.store(there.recv().unwrap_or(0), Relaxed);
}

const HOOK: u32 = WM_APP + 1;
const NUDGE: u32 = WM_APP + 2;
const FRONT: u32 = WM_APP + 3;
unsafe extern "system" fn front(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) { let _ = PostThreadMessageW(GetCurrentThreadId(), FRONT, WPARAM(0), LPARAM(0)); }
pub fn again() { let t = THREAD.load(Relaxed); if t != 0 { unsafe { let _ = PostThreadMessageW(t, HOOK, WPARAM(0), LPARAM(0)); } } }

/// Presses a key that does nothing. Otherwise Windows would see Win or Alt pressed alone and open Start or a menu.
fn nudge() {
    let one = |flags| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0xE8), dwFlags: flags, ..Default::default() } } };
    unsafe { SendInput(&[one(KEYBD_EVENT_FLAGS(0)), one(KEYEVENTF_KEYUP)], size_of::<INPUT>() as i32); }
}

unsafe extern "system" fn key(code: i32, what: WPARAM, info: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let k = &*(info.0 as *const KBDLLHOOKSTRUCT);
        let bit = match VIRTUAL_KEY(k.vkCode as u16) { VK_SNAPSHOT => 1, VK_S => 2, VK_ESCAPE => 4, _ => 0 };
        if bit != 0 {
            let down = matches!(what.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            if ours(bit, down, k.flags.contains(LLKHF_ALTDOWN)) {
                // Other hooks may see the key, so they know that Win was not pressed alone.
                CallNextHookEx(None, code, what, info);
                return LRESULT(1);
            }
        }
    }
    CallNextHookEx(None, code, what, info)
}

/// True for a press or release that goes no further.
unsafe fn ours(bit: u32, down: bool, alt: bool) -> bool {
    let before = HELD.load(Relaxed);
    if !down { HELD.store(before & !bit, Relaxed); return before & bit != 0 }
    if before & bit != 0 { return true }
    let held = |k: VIRTUAL_KEY| GetAsyncKeyState(k.0 as i32) < 0;
    let win = held(VK_LWIN) || held(VK_RWIN);
    let (ctrl, shift) = (held(VK_CONTROL), held(VK_SHIFT));
    let asks = match bit {
        1 if shift => return false,
        1 => if win { FILE } else if alt { WINDOW } else if ctrl { FULL } else { SNIP },
        2 if win && shift && !ctrl && !alt => SNIP,
        4 if OPEN.load(Relaxed) => LEAVE,
        _ => return false,
    };
    HELD.store(before | bit, Relaxed);
    PRESSED.store(now(), Relaxed);
    let _ = PostMessageW(HWND(MAIN.load(Relaxed) as *mut _), KEY, WPARAM(asks), LPARAM(bit as isize));
    if win || alt { let _ = PostThreadMessageW(GetCurrentThreadId(), NUDGE, WPARAM(0), LPARAM(0)); }
    true
}
