//! Tries Gust on pretended screens nobody sees. No key, no clipboard and no part of the real screen is touched.
use std::{fs, path::PathBuf, process::Command, thread::sleep, time::Duration};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn rest(ms: u64) { sleep(Duration::from_millis(ms)) }
fn at(x: i32, y: i32) -> LPARAM { LPARAM(((y as u16 as u32) << 16 | x as u16 as u32) as isize) }
fn post(w: HWND, m: u32, a: usize, l: LPARAM) { unsafe { PostMessageW(w, m, WPARAM(a), l).unwrap() } }
fn find(class: PCWSTR, pid: Option<u32>) -> HWND { unsafe {
    let mut w = HWND::default();
    for _ in 0..60 {
        w = HWND::default();
        while let Ok(n) = FindWindowExW(None, w, class, None) {
            w = n;
            let mut p = 0; GetWindowThreadProcessId(w, Some(&mut p));
            if pid.is_none_or(|q| p == q) { return w }
        }
        rest(50);
    }
    w
} }
fn drag(w: HWND, points: &[(i32, i32)]) {
    let (f, l) = (points[0], points[points.len() - 1]);
    post(w, WM_MOUSEMOVE, 0, at(f.0, f.1));
    post(w, WM_LBUTTONDOWN, 1, at(f.0, f.1));
    for p in points { post(w, WM_MOUSEMOVE, 1, at(p.0, p.1)); rest(6) }
    post(w, WM_LBUTTONUP, 0, at(l.0, l.1));
}
fn click(w: HWND, x: i32, y: i32) { post(w, WM_MOUSEMOVE, 0, at(x, y)); post(w, WM_LBUTTONDOWN, 1, at(x, y)); post(w, WM_LBUTTONUP, 0, at(x, y)); rest(150) }
fn picture(w: HWND, to: &PathBuf) { unsafe { SendMessageW(w, WM_APP + 7, WPARAM(2), LPARAM(0)); } let _ = fs::rename(to.with_file_name("seen.png"), to); }
fn size(p: &PathBuf) -> String { fs::read(p).map(|b| format!("{}x{} kind {} {} bytes", u32::from_be_bytes(b[16..20].try_into().unwrap()), u32::from_be_bytes(b[20..24].try_into().unwrap()), b[25], b.len())).unwrap_or("MISSING".into()) }

fn main() {
    let home = PathBuf::from(std::env::args().nth(1).expect("a folder for the results"));
    let screens = std::env::args().nth(2).unwrap_or("-20000,0,1920,1080,1".into());
    fs::create_dir_all(&home).unwrap();
    let exe = std::env::current_dir().unwrap().join("target/release/gust.exe");
    let start = |args: &[&str]| Command::new(&exe).args(args).env("GUST_HOME", &home).env("GUST_SCREENS", &screens).spawn().unwrap();
    let mut gust = start(&["--quiet"]);
    let main = find(w!("GustMainTest"), None);
    // Three windows have this class. The one that is wanted lies on top once the start is over.
    rest(500);
    let over = find(w!("GustOverlay"), Some(gust.id()));
    rest(300);
    let s: Vec<f32> = screens.split(';').next().unwrap().split(',').map(|n| n.parse().unwrap()).collect();
    let k = s[4];
    // The first screen seen from the corner of all of them.
    let all: Vec<Vec<f32>> = screens.split(';').map(|t| t.split(',').map(|n| n.parse().unwrap()).collect()).collect();
    let (ox, oy) = ((s[0] - all.iter().map(|a| a[0]).fold(f32::MAX, f32::min)) as i32, (s[1] - all.iter().map(|a| a[1]).fold(f32::MAX, f32::min)) as i32);
    let button = |i: i32| (ox + (s[2] / 2.0 + (-122.0 + 4.0 + 48.0 * i as f32 + 22.0) * k) as i32, oy + (42.0 * k) as i32);
    let clip = home.join("clipboard.png");
    let snip = || { post(main, WM_APP + 1, 1, LPARAM(1)); rest(150) };
    let dump = |n: usize, name: &str| { unsafe { SendMessageW(main, WM_APP + 7, WPARAM(n), LPARAM(0)); } let _ = fs::rename(home.join(format!("seen{n}.png")), home.join(name)); };
    let mode = |i: i32| { let b = button(i); click(over, b.0, b.1) };
    let long = if all.len() > 1 { 1500 } else { 250 };
    let done = |what: &str| { rest(long); println!("{what:22} {}", size(&clip)); let _ = fs::rename(&clip, home.join(format!("{what}.png"))); };

    snip(); mode(0);
    post(over, WM_MOUSEMOVE, 0, at(button(1).0, button(1).1)); rest(450); dump(0, "bar.png");
    post(over, WM_LBUTTONDOWN, 1, at(ox + 400, oy + 300)); post(over, WM_MOUSEMOVE, 1, at(ox + 1040, oy + 660)); rest(100); dump(0, "dragging.png");
    post(over, WM_LBUTTONUP, 0, at(ox + 1040, oy + 660)); done("rectangle 640x360"); dump(1, "card.png");
    snip(); mode(1);
    let ring: Vec<(i32, i32)> = (0..60).map(|i| { let a = i as f32 / 60.0 * 6.283; (ox + 700 + (200.0 * a.cos()) as i32, oy + 500 + (150.0 * a.sin()) as i32) }).collect();
    drag(over, &ring); done("freeform 400x300");
    snip(); mode(2);
    post(over, WM_MOUSEMOVE, 0, at(400, 300)); rest(700); dump(0, "window.png");
    click(over, 400, 300); done("window 500x300");
    snip(); mode(3); done("full by button");
    snip(); snip(); done("full by second press");
    snip(); post(over, WM_KEYDOWN, 0x1B, LPARAM(0)); done("nothing after Esc");
    snip(); mode(4); done("nothing after Close");
    snip(); post(over, WM_KEYDOWN, 0x46, LPARAM(0)); done("full by F");
    post(main, WM_APP + 1, 3, LPARAM(1)); done("full by Ctrl");
    post(main, WM_APP + 1, 4, LPARAM(1)); rest(900 + long); done("full by Win");
    println!("files after Win + Print Screen: {}", fs::read_dir(home.join("Screenshots")).map_or(0, |d| d.count()));
    // The settings window switches to the folder, and the waiting process hears of it.
    let mut set = start(&["--settings"]);
    let w = find(w!("GustSettings"), Some(set.id())); rest(200);
    click(w, (200.0 * k) as i32, (110.0 * k) as i32); rest(400); picture(w, &home.join("settings.png"));
    snip(); mode(0); drag(over, &[(ox + 100, oy + 100), (ox + 300, oy + 200)]); rest(700); done("nothing copied");
    println!("files after a snip to the folder: {}", fs::read_dir(home.join("Screenshots")).map_or(0, |d| d.count()));
    click(w, (200.0 * k) as i32, (110.0 * k) as i32);
    post(w, WM_CLOSE, 0, LPARAM(0)); let _ = set.wait();
    // The menu of the icon: down to the first switch, over with Enter and back, then Esc.
    post(main, WM_APP + 2, 1, LPARAM(WM_RBUTTONUP as isize)); rest(400);
    let menu = find(w!("GustMenu"), Some(gust.id()));
    let shown = || unsafe { IsWindowVisible(menu).as_bool() };
    println!("menu open: {}", shown());
    for _ in 0..7 { post(menu, WM_KEYDOWN, 0x28, LPARAM(0)) }
    post(menu, WM_KEYDOWN, 0x0D, LPARAM(0)); rest(500); dump(3, "menu.png");
    let folder = || fs::read_to_string(home.join("settings.txt")).unwrap_or_default().lines().find(|l| l.contains("folder")).unwrap_or("").to_string();
    println!("switched on: {}", folder());
    click(menu, (100.0 * k) as i32, ((8.0 + 6.0 * 36.0 + 2.0 * 13.0 + 18.0) * k) as i32); rest(300);
    println!("switched off by a click: {}, still open: {}", folder(), shown());
    let set_to = |name: &str| fs::read_to_string(home.join("settings.txt")).unwrap_or_default().lines().find(|l| l.starts_with(name)).unwrap_or("").to_string();
    for (i, name) in ["preview", "sound"].iter().enumerate() {
        let y = ((8.0 + (7 + i) as f32 * 36.0 + 2.0 * 13.0 + 18.0) * k) as i32;
        let was = set_to(name); click(menu, (100.0 * k) as i32, y); let now = set_to(name); click(menu, (100.0 * k) as i32, y);
        println!("{was}, clicked {now}, again {}", set_to(name));
    }
    post(menu, WM_KEYDOWN, 0x1B, LPARAM(0)); rest(400); println!("menu closed by Esc: {}", !shown());
    post(main, WM_APP + 2, 1, LPARAM(WM_RBUTTONUP as isize)); rest(300);
    click(menu, (100.0 * k) as i32, (26.0 * k) as i32); rest(500); post(over, WM_KEYDOWN, 0x46, LPARAM(0)); done("full through the menu");
    // The editor, opened through the card.
    snip(); drag(over, &[(ox + 100, oy + 100), (ox + 900, oy + 600)]); rest(300);
    let card = find(w!("GustCard"), Some(gust.id()));
    // A small drag goes back, a long one or a quick one to the right or down sends it away, and so does the cross.
    let there = || unsafe { let mut r = RECT::default(); let _ = GetWindowRect(card, &mut r); (IsWindowVisible(card).as_bool(), r.left, r.top) };
    let pull = |dx: i32, dy: i32, slow: u64| {
        let (_, x, y) = there();
        post(card, WM_LBUTTONDOWN, 1, at(60, 40));
        for i in 1..=10 { let (_, nx, ny) = there(); post(card, WM_MOUSEMOVE, 1, at(x + 60 + dx * i / 10 - nx, y + 40 + dy * i / 10 - ny)); rest(slow) }
        if slow > 20 { rest(250) }
        let (_, nx, ny) = there();
        println!("pulled by {dx},{dy}: it moved {},{}", nx - x, ny - y);
        post(card, WM_LBUTTONUP, 0, at(x + 60 + dx - nx, y + 40 + dy - ny)); rest(700);
        let (on, nx, ny) = there();
        println!("  then {}", if on { format!("back at {},{}", nx - x, ny - y) } else { "gone".into() });
    };
    let again = || { post(over, WM_KEYDOWN, 0x1B, LPARAM(0)); rest(300); snip(); drag(over, &[(ox + 100, oy + 100), (ox + 900, oy + 600)]); rest(500) };
    rest(300); pull(30, 0, 30); pull(0, 25, 30); pull(-200, -100, 30);
    pull((140.0 * k) as i32, 0, 30); again(); pull(0, (60.0 * k) as i32, 30); again(); pull((70.0 * k) as i32, 0, 8); again();
    let cross = at(((336.0 - 24.0) * k) as i32, (24.0 * k) as i32);
    post(card, WM_MOUSEMOVE, 0, cross); rest(400); dump(1, "cross.png");
    post(card, WM_LBUTTONDOWN, 1, cross); post(card, WM_LBUTTONUP, 0, cross); rest(500); println!("gone by the cross: {}", !there().0); again();
    post(card, WM_LBUTTONDOWN, 1, at(20, 20)); post(card, WM_LBUTTONUP, 0, at(20, 20)); rest(300);
    let e = find(w!("GustEditor"), None); rest(300);
    let mut r = RECT::default(); unsafe { GetClientRect(e, &mut r).unwrap() }
    let (w2, h2) = (r.right, r.bottom);
    let tool = |i: usize| { let g = [0, 1, 1, 1, 1, 2, 2, 3, 3][i] as f32; ((w2 as f32 - 472.0 * k) as i32 / 2 + ((4.0 + 48.0 * i as f32 + 12.0 * g + 22.0) * k) as i32, h2 - (42.0 * k) as i32) };
    let (cx, cy) = (w2 / 2, h2 / 2 - (60.0 * k) as i32);
    drag(e, &(0..40).map(|i| (cx - 200 + i * 10, cy + (60.0 * (i as f32 / 5.0).sin()) as i32)).collect::<Vec<_>>());
    click(e, tool(2).0, tool(2).1);
    drag(e, &[(cx - 200, cy + 90), (cx, cy + 92), (cx + 200, cy + 90)]);
    drag(e, &[(cx - 200, cy - 90), (cx, cy - 92), (cx + 200, cy - 90)]);
    rest(500); picture(e, &home.join("drawn.png"));
    click(e, tool(3).0, tool(3).1); drag(e, &[(cx, cy - 130), (cx, cy - 92), (cx, cy - 80)]);
    rest(500); picture(e, &home.join("erased.png"));
    click(e, tool(5).0, tool(5).1); click(e, tool(6).0, tool(6).1);
    click(e, tool(4).0, tool(4).1); drag(e, &[(cx - 150, cy - 50), (cx, cy), (cx + 150, cy + 110)]);
    rest(500); picture(e, &home.join("cropping.png"));
    post(e, WM_KEYDOWN, 0x0D, LPARAM(0)); rest(600); picture(e, &home.join("cropped.png"));
    // Closing with unsaved changes asks first. Esc stays, Enter closes.
    post(e, WM_CLOSE, 0, LPARAM(0)); rest(600); picture(e, &home.join("question.png"));
    post(e, WM_KEYDOWN, 0x1B, LPARAM(0)); rest(500);
    println!("still there after Esc: {}", unsafe { IsWindow(e).as_bool() });
    click(e, tool(7).0, tool(7).1); done("copied by the editor");
    click(e, tool(8).0, tool(8).1); rest(200); println!("saved by the editor    {}", size(&home.join("saved.png")));
    drag(e, &[(cx - 40, cy), (cx, cy), (cx + 40, cy)]);
    post(e, WM_CLOSE, 0, LPARAM(0)); rest(300);
    println!("asks again: {}", unsafe { IsWindow(e).as_bool() });
    post(e, WM_KEYDOWN, 0x0D, LPARAM(0)); rest(200);
    println!("editor gone: {}", unsafe { !IsWindow(e).as_bool() });
    println!("still running: {}", gust.try_wait().unwrap().is_none());
    post(main, WM_CLOSE, 0, LPARAM(0));
    println!("quit: {}", gust.wait().unwrap());
}
