//! The settings window. It is a process of its own that writes the settings and tells the waiting one to read them again.

use crate::config::Config;
use crate::look;
use crate::motion::{Clock, Spring, SOFT};
use crate::pic::{mix, Pic, Rect};
use crate::text::{self, How, BOLD, PLAIN};
use crate::{main_class, running, NAME, RELOAD, STATE};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const WIDE: f32 = 460.0;

/// A number from the user's part of the registry.
pub fn number(key: PCWSTR, name: PCWSTR) -> Option<u32> { unsafe {
    let (mut v, mut n) = (0u32, 4u32);
    RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as *mut _), Some(&mut n)).is_ok().then_some(v)
} }

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
fn start_line() -> String { format!("\"{}\" --quiet", std::env::current_exe().unwrap_or_default().display()) }
pub fn starts() -> bool { unsafe {
    let mut text = [0u16; 1024];
    let mut n = 2048u32;
    RegGetValueW(HKEY_CURRENT_USER, RUN, &HSTRING::from(NAME), RRF_RT_REG_SZ, None, Some(text.as_mut_ptr() as *mut _), Some(&mut n)).is_ok()
        && String::from_utf16_lossy(&text[..(n as usize / 2).saturating_sub(1)]) == start_line()
} }
pub fn set_starts(on: bool) { unsafe {
    if crate::shot::pretended().is_some() { return }
    if on {
        let line: Vec<u16> = start_line().encode_utf16().chain([0]).collect();
        let _ = RegSetKeyValueW(HKEY_CURRENT_USER, RUN, &HSTRING::from(NAME), REG_SZ.0, Some(line.as_ptr() as *const _), line.len() as u32 * 2);
    } else { let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, &HSTRING::from(NAME)); }
} }

/// A dark window of the ordinary kind. `size` is what lies inside.
pub unsafe fn window(class: PCWSTR, title: &str, proc: WNDPROC, style: WINDOW_STYLE, screen: crate::shot::Screen, size: (i32, i32)) -> Result<HWND> {
    let me = GetModuleHandleW(None)?;
    let icon = LoadIconW(me, PCWSTR(1 as *const u16)).unwrap_or_default();
    RegisterClassW(&WNDCLASSW { lpfnWndProc: proc, hInstance: me.into(), lpszClassName: class, hIcon: icon, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() });
    let mut r = RECT { right: size.0, bottom: size.1, ..Default::default() };
    let _ = AdjustWindowRectExForDpi(&mut r, style, false, WINDOW_EX_STYLE(0), (screen.scale * 96.0) as u32);
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let (x, y) = (screen.work.x + (screen.work.w - w) / 2, screen.work.y + (screen.work.h - h) / 2);
    let hidden = if crate::shot::pretended().is_some() { WS_EX_NOACTIVATE } else { WINDOW_EX_STYLE(0) };
    let win = CreateWindowExW(hidden, class, &HSTRING::from(title), style, x, y, w, h, None, None, me, None)?;
    dress(win);
    Ok(win)
}
/// The title bar in the look of the rest.
pub unsafe fn dress(win: HWND) { let dark = BOOL::from(!look::light()); let _ = DwmSetWindowAttribute(win, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as *const _, 4); }
pub unsafe fn reveal(win: HWND) {
    if crate::shot::pretended().is_some() { let _ = ShowWindow(win, SW_SHOWNOACTIVATE); } else { let _ = ShowWindow(win, SW_SHOWNORMAL); let _ = SetForegroundWindow(win); }
}
/// The size and scale of a window's inside.
pub unsafe fn inside(win: HWND) -> (i32, i32) { let mut r = RECT::default(); let _ = GetClientRect(win, &mut r); (r.right.max(1), r.bottom.max(1)) }
pub fn scale_of(win: HWND) -> f32 { crate::shot::pretended().map_or_else(|| unsafe { GetDpiForWindow(win) } as f32 / 96.0, |s| s[0].scale) }

#[derive(Clone, Copy, PartialEq)]
enum Part { Folder, Choose, Preview, Sound, Start }
const PARTS: [Part; 5] = [Part::Folder, Part::Choose, Part::Preview, Part::Sound, Part::Start];

struct Page { config: Config, starts: bool, places: Vec<(Part, Rect)>, hover: Option<Part>, focus: Option<Part>, tall: f32, clock: Clock, knobs: [Spring; 5], warm: [Spring; 5] }
static mut PAGE: Option<Page> = None;
fn page() -> Option<&'static mut Page> { unsafe { (*std::ptr::addr_of_mut!(PAGE)).as_mut() } }

pub fn run() { unsafe {
    if crate::shot::pretended().is_none() { if let Ok(w) = FindWindowW(w!("GustSettings"), None) { if !w.is_invalid() { let _ = ShowWindow(w, SW_RESTORE); let _ = SetForegroundWindow(w); return } } }
    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    PAGE = Some(Page { config: Config::load(), starts: starts(), places: vec![], hover: None, focus: None, tall: 0.0, clock: Clock::default(), knobs: [Spring::new(0.0, SOFT); 5], warm: [Spring::new(0.0, SOFT); 5] });
    if let Some(p) = page() { for i in 0..5 { let on = p.is_on(PARTS[i]); p.knobs[i].jump(on) } }
    let s = crate::here();
    if let Some(p) = page() { if let Some(mut pic) = Pic::new((WIDE * s.scale) as i32, 8) { p.draw(&mut pic, s.scale) } }
    let tall = page().map_or(600.0, |p| p.tall);
    let Ok(win) = window(w!("GustSettings"), &format!("{NAME} settings"), Some(event), WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX, s, ((WIDE * s.scale) as i32, (tall * s.scale) as i32)) else { return };
    reveal(win);
    let mut msg = MSG::default();
    while GetMessageW(&mut msg, None, 0, 0).as_bool() { DispatchMessageW(&msg); }
} }

/// How the keys are doing, in words.
fn keys_say() -> String {
    let Some(w) = running() else { return format!("{NAME} is not running, so the keys do what Windows does.") };
    let state = unsafe { SendMessageW(w, STATE, None, None) }.0;
    if state & 2 == 0 { return format!("Windows did not let {NAME} listen to the keys. Quit it and start it again.") }
    let taken = state >> 2 & 0x1E != 0;
    let windows = number(w!("Control Panel\\Keyboard"), w!("PrintScreenKeyForSnippingEnabled")) == Some(1);
    let mut t = if taken && windows { format!("Windows is set to use Print Screen too. {NAME} gets it first. ") }
        else if taken { format!("Another program asked for Print Screen too. {NAME} gets it first. ") }
        else { format!("The keys belong to {NAME}. ") };
    t += &if taken { "Only while a program run as administrator is in front, the other one answers." } else { "Only while a program run as administrator is in front, Win + Shift + S opens the tool of Windows." };
    t
}

impl Page {
    fn is_on(&self, part: Part) -> f32 {
        let c = &self.config;
        if match part { Part::Folder => c.to_folder, Part::Preview => c.preview, Part::Sound => c.sound, Part::Start => self.starts, Part::Choose => false } { 1.0 } else { 0.0 }
    }
    /// Sends everything to where it belongs now.
    unsafe fn wake(&mut self, win: HWND) {
        for i in 0..5 { self.knobs[i].goal = self.is_on(PARTS[i]); self.warm[i].goal = if self.hover == Some(PARTS[i]) { 1.0 } else { 0.0 } }
        self.clock.stop();
        SetTimer(win, 1, 10, None);
    }

    fn draw(&mut self, p: &mut Pic, s: f32) {
        let d = |n: f32| (n * s).round() as i32;
        let (ink, paper, quiet) = (look::ink(), look::paper(), look::quiet());
        self.places.clear();
        p.fill(p.whole(), paper);
        text::write(p, NAME, Rect::new(d(28.0), d(20.0), d(300.0), d(48.0)), 34.0 * s, BOLD, ink, How::Left);
        let mut y = 80.0;
        let folder = self.config.folder.display().to_string();
        let rows = [
            (Part::Folder, "Save to a folder", if self.config.to_folder { "Snips become files instead" } else { "Snips go to the clipboard" }),
            (Part::Choose, "Folder", &folder),
            (Part::Preview, "Show a preview", "A small picture in the corner after each snip"),
            (Part::Sound, "Sound", "The click of a shutter"),
            (Part::Start, "Start with Windows", "Runs quietly beside the clock"),
        ];
        for (i, (part, title, line)) in rows.into_iter().enumerate() {
            let whole = Rect::new(d(14.0), d(y + 1.0), d(WIDE - 28.0), d(58.0));
            let warm = (self.warm[i].at.clamp(0.0, 1.0) * 16.0) as u32;
            if warm > 0 { p.round(whole, 18.0 * s, ink, warm) }
            if self.focus == Some(part) { p.edge(whole, 18.0 * s, 2.0 * s, ink, 255) }
            let room = if part == Part::Choose { WIDE - 156.0 } else { WIDE - 124.0 };
            text::write(p, title, Rect::new(d(28.0), d(y + 10.0), d(room), d(22.0)), 15.5 * s, BOLD, ink, How::Left);
            text::write(p, line, Rect::new(d(28.0), d(y + 31.0), d(room), d(20.0)), 13.0 * s, PLAIN, quiet, if part == Part::Choose { How::Path } else { How::Left });
            if part == Part::Choose {
                let b = Rect::new(d(WIDE - 28.0 - 84.0), d(y + 13.0), d(84.0), d(34.0));
                p.edge(b, b.h as f32, s.max(1.0), ink, 120);
                text::write(p, "Choose", b, 13.0 * s, PLAIN, ink, How::Middle);
            } else {
                let on = self.knobs[i].at.clamp(0.0, 1.0);
                let t = Rect::new(d(WIDE - 28.0 - 48.0), d(y + 16.0), d(48.0), d(28.0));
                p.round(t, t.h as f32, mix(mix(paper, ink, 60), ink, (on * 255.0) as u32), 255);
                p.round(Rect::new(t.x + ((3.0 + 20.0 * on) * s).round() as i32, t.y + d(3.0), d(22.0), d(22.0)), 11.0 * s, paper, 255);
            }
            self.places.push((part, whole));
            y += 60.0;
        }
        y += 22.0;
        text::write(p, "Keys", Rect::new(d(28.0), d(y), d(300.0), d(30.0)), 20.0 * s, BOLD, ink, How::Left);
        y += 38.0;
        for (key, does) in [("Print Screen", "Snip, or everything when pressed twice"), ("Win + Shift + S", "Snip"), ("Ctrl + Print Screen", "Full screen"), ("Alt + Print Screen", "The window in front"), ("Win + Print Screen", "Full screen, copied and saved")] {
            text::write(p, key, Rect::new(d(28.0), d(y), d(150.0), d(28.0)), 13.0 * s, PLAIN, ink, How::Left);
            text::write(p, does, Rect::new(d(178.0), d(y), d(WIDE - 178.0 - 24.0), d(28.0)), 13.0 * s, PLAIN, quiet, How::Left);
            y += 28.0;
        }
        y += 14.0;
        text::write(p, &keys_say(), Rect::new(d(28.0), d(y), d(WIDE - 56.0), d(60.0)), 13.0 * s, PLAIN, quiet, How::Lines);
        self.tall = y + 72.0;
    }

    unsafe fn press(&mut self, win: HWND, part: Part) {
        match part {
            Part::Folder => self.config.to_folder = !self.config.to_folder,
            Part::Preview => self.config.preview = !self.config.preview,
            Part::Sound => { self.config.sound = !self.config.sound; if self.config.sound { crate::sound::click() } }
            Part::Start => { set_starts(!self.starts); self.starts = starts() }
            Part::Choose => match pick(win, &self.config.folder) { Some(f) => self.config.folder = f, None => return },
        }
        // The way of snipping may have changed since this window opened.
        let now = Config::load();
        self.config.mode = now.mode;
        if let Err(e) = self.config.save() { MessageBoxW(win, &HSTRING::from(format!("The settings could not be saved.\n\n{e}")), &HSTRING::from(NAME), MB_ICONWARNING); }
        if let Ok(w) = FindWindowW(main_class(), None) { let _ = PostMessageW(w, RELOAD, None, None); }
        self.wake(win);
        let _ = InvalidateRect(win, None, false);
    }
}

unsafe fn pick(win: HWND, from: &std::path::Path) -> Option<std::path::PathBuf> {
    let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
    d.SetOptions(d.GetOptions().ok()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
    let _ = std::fs::create_dir_all(from);
    if let Ok(i) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(from.as_os_str()), None) { let _ = d.SetFolder(&i); }
    d.Show(win).ok()?;
    let name = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
    let path = name.to_string().ok();
    CoTaskMemFree(Some(name.0 as *const _));
    path.map(Into::into)
}

unsafe extern "system" fn event(win: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(p) = page() else { return DefWindowProcW(win, msg, w, l) };
    let at = (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32);
    let hit = |p: &Page| p.places.iter().find(|(_, r)| r.has(at)).map(|(q, _)| *q);
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(win, &mut ps);
            let (cw, ch) = inside(win);
            if let Some(mut pic) = Pic::new(cw, ch) { p.draw(&mut pic, scale_of(win)); let _ = BitBlt(dc, 0, 0, cw, ch, pic.dc, 0, 0, SRCCOPY); }
            let _ = EndPaint(win, &ps);
        }
        crate::DUMP => { let (cw, ch) = inside(win); if let Some(mut pic) = Pic::new(cw, ch) { p.draw(&mut pic, scale_of(win)); let _ = crate::out::save_as(&pic.image(pic.whole()), &crate::config::home().join("seen.png")); } }
        WM_ERASEBKGND => return LRESULT(1),
        WM_MOUSEMOVE => { let h = hit(p); if h != p.hover { p.hover = h; p.wake(win) } }
        WM_TIMER => {
            let dt = p.clock.tick();
            let mut on = false;
            for s in p.knobs.iter_mut().chain(&mut p.warm) { on |= s.step(dt) }
            if on { let _ = InvalidateRect(win, None, false); } else { let _ = KillTimer(win, 1); }
        }
        WM_SETTINGCHANGE => { look::refresh(); dress(win); let _ = InvalidateRect(win, None, false); }
        WM_LBUTTONUP => { p.focus = None; if let Some(q) = hit(p) { p.press(win, q) } }
        WM_KEYDOWN => match VIRTUAL_KEY(w.0 as u16) {
            VK_ESCAPE => { let _ = DestroyWindow(win); }
            VK_TAB | VK_DOWN | VK_UP => {
                let back = VIRTUAL_KEY(w.0 as u16) == VK_UP || VIRTUAL_KEY(w.0 as u16) == VK_TAB && GetKeyState(VK_SHIFT.0 as i32) < 0;
                let n = p.focus.and_then(|f| PARTS.iter().position(|q| *q == f));
                p.focus = Some(PARTS[match n { None => if back { 4 } else { 0 }, Some(n) => (n + if back { 4 } else { 1 }) % 5 }]);
                let _ = InvalidateRect(win, None, false);
            }
            VK_SPACE | VK_RETURN => if let Some(f) = p.focus { p.press(win, f) },
            _ => {}
        },
        WM_DPICHANGED => { let r: Rect = (*(l.0 as *const RECT)).into(); let _ = SetWindowPos(win, None, r.x, r.y, r.w, r.h, SWP_NOZORDER | SWP_NOACTIVATE); }
        // The menu beside the clock has the same switches.
        WM_ACTIVATE => { p.config = Config::load(); p.starts = starts(); p.wake(win); let _ = InvalidateRect(win, None, false); return DefWindowProcW(win, msg, w, l) }
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(win, msg, w, l),
    }
    LRESULT(0)
}
