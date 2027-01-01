//! One small process waits for the keys and takes the snips. Settings and drawing are the same program started again, so
//! nothing of them is loaded before it is needed, and it is gone from memory when their window closes.
#![windows_subsystem = "windows"]

mod card;
mod menu;
mod config;
mod editor;
mod keys;
mod look;
mod motion;
mod out;
mod overlay;
mod pic;
mod settings;
mod shot;
mod signs;
mod sound;
mod text;

use config::Config;
use overlay::{End, Overlay};
use pic::{Image, Rect};
use shot::{everything, screen_at, screens, Screen};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// The name of the app. Everything the user reads, the folder of the settings and the entry for starting with Windows use it.
pub const NAME: &str = "Gust";

pub const KEY: u32 = WM_APP + 1;
const TRAY: u32 = WM_APP + 2;
/// The settings were changed by their window.
pub const RELOAD: u32 = WM_APP + 3;
/// Asks how the keys are doing.
pub const STATE: u32 = WM_APP + 4;
const SAVED: u32 = WM_APP + 5;
/// Another start of the program: 0 settings, 1 a snip now, else a snip after so many seconds.
pub const ASK: u32 = WM_APP + 6;
/// For tests: writes what the overlay (0), the card (1) or another window shows into a file.
pub const DUMP: u32 = WM_APP + 7;

const DELAY: usize = 1;
const RENEW: usize = 2;
const SCREENS: usize = 5;

struct App { main: HWND, config: Config, overlay: Overlay, card: card::Card, menu: menu::Menu, menu_again: u32, icon: HICON }
static mut APP: Option<App> = None;
fn app() -> Option<&'static mut App> { unsafe { (*std::ptr::addr_of_mut!(APP)).as_mut() } }

pub fn main_class() -> PCWSTR { if shot::pretended().is_some() { w!("GustMainTest") } else { w!("GustMain") } }
pub fn running() -> Option<HWND> { unsafe { FindWindowW(main_class(), None).ok().filter(|w| !w.is_invalid()) } }

/// Starts this program again for one of its windows.
fn again(args: &[String]) {
    if let Ok(me) = std::env::current_exe() {
        if let Ok(child) = std::process::Command::new(me).args(args).spawn() { unsafe { let _ = AllowSetForegroundWindow(child.id()); } }
    }
}

fn main() {
    unsafe { let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2); dark_menus(); }
    look::refresh();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(|a| a.as_str()) {
        Some("--edit") => return editor::run(&args[1..]),
        Some("--settings") => return settings::run(),
        _ => {}
    }
    let has = |a: &str| args.iter().any(|b| b == a);
    if let Some(other) = running() {
        unsafe {
            let _ = AllowSetForegroundWindow(u32::MAX);
            let _ = if has("--quit") { PostMessageW(other, WM_CLOSE, None, None) } else { PostMessageW(other, ASK, WPARAM(has("--snip") as usize), None) };
        }
        return;
    }
    if has("--quit") { return }
    if let Err(e) = unsafe { stay(has("--quiet")) } {
        unsafe { MessageBoxW(None, &HSTRING::from(format!("{NAME} could not start.\n\n{e}")), &HSTRING::from(NAME), MB_ICONERROR); }
    }
}

/// Menus follow the dark setting of Windows. There is no public way to ask for that, so it is skipped where it is missing.
unsafe fn dark_menus() {
    if let Ok(ux) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) {
        if let Some(f) = GetProcAddress(ux, PCSTR(135 as *const u8)) { let f: extern "system" fn(i32) -> i32 = std::mem::transmute(f); f(1); }
    }
}

unsafe fn stay(quiet: bool) -> Result<()> {
    let me: HINSTANCE = GetModuleHandleW(None)?.into();
    for (class, style) in [(main_class(), WNDCLASS_STYLES(0)), (w!("GustOverlay"), WNDCLASS_STYLES(0)), (w!("GustCard"), WNDCLASS_STYLES(0)), (w!("GustMenu"), WNDCLASS_STYLES(0))] {
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(event), hInstance: me, lpszClassName: class, style, ..Default::default() });
    }
    let main = CreateWindowExW(WS_EX_TOOLWINDOW, main_class(), &HSTRING::from(NAME), WS_POPUP, 0, 0, 0, 0, None, None, me, None)?;
    let mut config = Config::load();
    let first = !config.known;
    APP = Some(App { main, config: config.clone(), overlay: Overlay::new()?, card: card::Card::new()?, menu: menu::Menu::new()?, menu_again: RegisterWindowMessageW(w!("TaskbarCreated")), icon: HICON::default() });
    let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    // Once through everything without showing it, so the first press is as fast as the others.
    warm();
    if shot::pretended().is_none() {
        keys::listen(main);
        tray(true);
        let _ = WTSRegisterSessionNotification(main, NOTIFY_FOR_THIS_SESSION);
        SetTimer(main, RENEW, 30 * 1000, None);
        if !quiet { tell(&format!("{NAME} is ready"), "Press Print Screen to snip") }
    }
    if first { config.known = true; let _ = config.save(); if let Some(a) = app() { a.config = config } }
    let mut msg = MSG::default();
    while GetMessageW(&mut msg, None, 0, 0).as_bool() { DispatchMessageW(&msg); }
    if shot::pretended().is_none() { tray(false) }
    Ok(())
}

fn warm() { if let Some(a) = app() { a.overlay.show(a.config.mode, true); } }

fn mouse() -> (i32, i32) { let mut p = POINT::default(); unsafe { let _ = GetCursorPos(&mut p); } (p.x, p.y) }
fn here() -> Screen { screen_at(&screens(), mouse()) }
fn tell(title: &str, line: &str) { if let Some(a) = app() { a.card.show(here(), None, title, line) } }

fn asked(what: usize, bit: isize) {
    let Some(a) = app() else { return };
    if a.overlay.leaving() { a.overlay.close() }
    if a.overlay.is_open() {
        match what {
            keys::LEAVE => leave(),
            // Print Screen a second time takes everything.
            keys::SNIP if bit != 2 => if let Some(i) = a.overlay.whole() { took(i) },
            _ => {}
        }
        return;
    }
    a.card.hide();
    match what {
        keys::SNIP => if !a.overlay.show(a.config.mode, false) { tell("The screen could not be read", "Please try again") } else if a.config.sound { sound::ready() },
        keys::WINDOW | keys::FULL | keys::FILE => {
            let all = everything(&screens());
            let front = if what == keys::WINDOW { let f = overlay::frame(unsafe { GetForegroundWindow() }); Rect { x: f.x - all.x, y: f.y - all.y, ..f } } else { Rect::new(0, 0, all.w, all.h) };
            match shot::read(all) {
                Some(p) if !front.cut(&p.whole()).empty() => deliver(p.image(front), what == keys::FILE),
                _ => tell("The screen could not be read", "Please try again"),
            }
        }
        _ => {}
    }
}

fn leave() { sound::hush(); if let Some(a) = app() { a.overlay.fade() } }
fn took(image: Image) {
    let Some(a) = app() else { return };
    let mode = a.overlay.mode();
    // First the copy, then the show.
    deliver(image, false);
    leave();
    if mode != a.config.mode { a.config.mode = mode; let _ = a.config.save(); }
}

type Done = (Image, std::result::Result<std::path::PathBuf, String>, bool);
/// To the clipboard or into the folder. `file` is Win + Print Screen, which does both, as in Windows.
fn deliver(image: Image, file: bool) {
    let Some(a) = app() else { return };
    let mut copied = false;
    if file || !a.config.to_folder {
        let done = out::copy(a.main, &image);
        copied = done.is_ok();
        if !file { return match done { Ok(()) => { a.click(); a.preview(image, "Copied") } Err(_) => tell("Could not copy", "Another program is using the clipboard") } }
    }
    a.click();
    // Making a PNG takes longer than anything else, so nobody waits for it.
    let (folder, main) = (a.config.folder.clone(), a.main.0 as isize);
    std::thread::spawn(move || {
        let done = out::save(&image, &folder).map_err(|e| e.message());
        let all: Box<Done> = Box::new((image, done, copied));
        unsafe { let _ = PostMessageW(HWND(main as *mut _), SAVED, None, LPARAM(Box::into_raw(all) as isize)); }
    });
}

impl App {
    fn switches(&self) -> menu::Switches { [self.config.to_folder, self.config.preview, self.config.sound, settings::starts()] }
    fn click(&self) { if self.config.sound { sound::click() } }
    fn preview(&mut self, image: Image, title: &str) {
        if self.config.preview { self.card.show(here(), Some(image), title, "Click to draw on it") }
    }
}

/// Hands a picture to a new window for drawing, through memory only.
fn edit(image: &Image) { unsafe {
    use windows::Win32::Security::SECURITY_ATTRIBUTES;
    use windows::Win32::System::Memory::*;
    let bytes = image.px.len() * 4;
    let share = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, bInheritHandle: TRUE, ..Default::default() };
    let Ok(memory) = CreateFileMappingW(INVALID_HANDLE_VALUE, Some(&share), PAGE_READWRITE, (bytes as u64 >> 32) as u32, bytes as u32, None) else { return };
    let to = MapViewOfFile(memory, FILE_MAP_WRITE, 0, 0, bytes);
    if !to.Value.is_null() {
        std::ptr::copy_nonoverlapping(image.px.as_ptr() as *const u8, to.Value as *mut u8, bytes);
        let _ = UnmapViewOfFile(to);
        again(&["--edit".into(), (memory.0 as usize).to_string(), image.w.to_string(), image.h.to_string(), (image.clear as u32).to_string()]);
    }
    let _ = CloseHandle(memory);
} }

fn tray(on: bool) { unsafe {
    let Some(a) = app() else { return };
    let mut d = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: a.main, uID: 1, ..Default::default() };
    if !on { let _ = Shell_NotifyIconW(NIM_DELETE, &d); return }
    if !a.icon.is_invalid() { let _ = DestroyIcon(a.icon); }
    a.icon = tray_icon();
    d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    d.uCallbackMessage = TRAY;
    d.hIcon = a.icon;
    for (i, c) in NAME.encode_utf16().enumerate() { d.szTip[i] = c }
    if !Shell_NotifyIconW(NIM_ADD, &d).as_bool() { let _ = Shell_NotifyIconW(NIM_MODIFY, &d); }
} }

/// The icon of the program in the size of the taskbar.
unsafe fn tray_icon() -> HICON {
    let n = GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForSystem()).max(16);
    let Ok(me) = GetModuleHandleW(None) else { return HICON::default() };
    LoadImageW(me, PCWSTR(1 as *const u16), IMAGE_ICON, n, n, LR_DEFAULTCOLOR).map(|h| HICON(h.0)).unwrap_or_default()
}

fn chosen(what: usize) { unsafe {
    let Some(a) = app() else { return };
    match what {
        // The menu needs a moment to be gone from the screen.
        1 => later(1, 150), 2 => later(2, 150), 3 => later(1, 3000), 4 => later(1, 10000),
        5 => again(&["--edit".into()]),
        menu::FOLDER | menu::PREVIEW | menu::SOUND | menu::START => {
            match what {
                menu::FOLDER => a.config.to_folder = !a.config.to_folder,
                menu::PREVIEW => a.config.preview = !a.config.preview,
                menu::SOUND => { a.config.sound = !a.config.sound; a.click() }
                _ => settings::set_starts(!settings::starts()),
            }
            let _ = a.config.save();
            a.menu.set(a.switches());
        }
        7 => { let _ = std::fs::create_dir_all(&a.config.folder); ShellExecuteW(None, w!("open"), &HSTRING::from(a.config.folder.as_os_str()), None, None, SW_SHOWNORMAL); }
        8 => again(&["--settings".into()]),
        9 => { let _ = PostMessageW(a.main, WM_CLOSE, None, None); }
        _ => {}
    }
} }

static WHAT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
fn later(what: usize, ms: u32) {
    WHAT.store(if what == 2 { keys::FULL } else { keys::SNIP }, std::sync::atomic::Ordering::Relaxed);
    if let Some(a) = app() { unsafe { SetTimer(a.main, DELAY, ms, None); } }
}

unsafe extern "system" fn event(window: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(a) = app() else { return DefWindowProcW(window, msg, w, l) };
    // A press on the veil came before the frozen picture was there. Both cover the same place.
    if window == a.overlay.window || window == a.overlay.veil && matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP | WM_MOUSEMOVE) {
        let (end, back) = a.overlay.event(msg, w, l);
        match end {
            End::Not => {}
            End::Leave(mode) => { a.config.mode = mode; leave() }
            End::Took(image) => took(image),
            End::Gone => a.overlay.close(),
        }
        return back.unwrap_or_else(|| DefWindowProcW(window, msg, w, l));
    }
    if window == a.card.window {
        let (open, back) = a.card.event(msg, w, l);
        if open { if let Some(i) = a.card.image.take() { edit(&i) } a.card.hide() }
        return back.unwrap_or_else(|| DefWindowProcW(window, msg, w, l));
    }
    if window == a.menu.window {
        let (what, back) = a.menu.event(msg, w, l);
        chosen(what);
        return back.unwrap_or_else(|| DefWindowProcW(window, msg, w, l));
    }
    if window != a.main { return DefWindowProcW(window, msg, w, l) }
    match msg {
        KEY => asked(w.0, l.0),
        WM_HOTKEY => { keys::PRESSED.store(keys::now(), std::sync::atomic::Ordering::Relaxed); asked(w.0, 1) }
        TRAY => match l.0 as u32 { WM_LBUTTONUP => later(1, 60), WM_RBUTTONUP => a.menu.show(here(), mouse(), a.switches()), _ => {} },
        ASK => match w.0 { 0 => again(&["--settings".into()]), 1 => later(1, 60), n => later(1, (n as u32).min(60) * 1000) },
        RELOAD => { let mode = a.config.mode; a.config = Config { mode, ..Config::load() } }
        STATE => return LRESULT(1 | (keys::hooked() as isize) << 1 | (keys::TAKEN.load(std::sync::atomic::Ordering::Relaxed) as isize) << 2),
        SAVED => {
            let (image, done, copied) = *Box::from_raw(l.0 as *mut Done);
            match done {
                Ok(_) => a.preview(image, if copied { "Saved and copied" } else { "Saved" }),
                Err(e) => tell("Could not save", if e.is_empty() { "Check the folder in Settings" } else { &e }),
            }
        }
        WM_TIMER => match w.0 {
            DELAY => { let _ = KillTimer(window, DELAY); keys::PRESSED.store(keys::now(), std::sync::atomic::Ordering::Relaxed); asked(WHAT.load(std::sync::atomic::Ordering::Relaxed), 1) }
            RENEW => keys::again(),
            SCREENS => { let _ = KillTimer(window, SCREENS); if !a.overlay.is_open() { warm() } }
            _ => {}
        },
        WM_DISPLAYCHANGE => { if a.overlay.is_open() { sound::hush(); a.overlay.close() } SetTimer(window, SCREENS, 1500, None); }
        WM_WTSSESSION_CHANGE => keys::again(),
        WM_SETTINGCHANGE => if l.0 != 0 && PCWSTR(l.0 as *const u16).to_string().is_ok_and(|s| s == "ImmersiveColorSet") { look::refresh(); if shot::pretended().is_none() { tray(true) } },
        DUMP => { if let Some(i) = match w.0 { 0 => a.overlay.seen(), 3 => a.menu.seen(), _ => a.card.seen() } { let _ = out::save_as(&i, &config::home().join(format!("seen{}.png", w.0))); } }
        WM_CLOSE => { a.overlay.close(); a.card.hide(); a.menu.hide(); PostQuitMessage(0) }
        m if m == a.menu_again => if shot::pretended().is_none() { tray(true) },
        _ => return DefWindowProcW(window, msg, w, l),
    }
    LRESULT(0)
}
