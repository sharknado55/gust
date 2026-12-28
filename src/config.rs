//! What is remembered: a few lines of text in the user's own folder.

use std::path::PathBuf;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::*;

#[derive(Clone, PartialEq, Debug)]
pub struct Config {
    /// Snips go into the folder instead of the clipboard.
    pub to_folder: bool,
    pub folder: PathBuf,
    /// The small picture in the corner after a snip.
    pub preview: bool,
    /// The click of a shutter.
    pub sound: bool,
    /// The way of snipping used last, 0 to 2.
    pub mode: u32,
    pub known: bool,
}

fn known_folder(id: &windows::core::GUID) -> Option<PathBuf> { unsafe {
    let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
    let s = p.to_string().ok();
    CoTaskMemFree(Some(p.0 as *const _));
    s.map(PathBuf::from)
} }

pub fn home() -> PathBuf {
    if let Some(h) = std::env::var_os("GUST_HOME") { return h.into() }
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default().join(crate::NAME)
}

/// The folder Windows uses for Win + Print Screen.
pub fn usual_folder() -> PathBuf {
    if let Some(h) = std::env::var_os("GUST_HOME") { return PathBuf::from(h).join("Screenshots") }
    known_folder(&FOLDERID_Screenshots).or_else(|| known_folder(&FOLDERID_Pictures).map(|p| p.join("Screenshots"))).unwrap_or_else(|| home().join("Screenshots"))
}

impl Config {
    pub fn load() -> Config {
        let text = std::fs::read_to_string(home().join("settings.txt")).unwrap_or_default();
        let get = |key: &str| text.lines().find_map(|l| l.split_once('=').filter(|(k, _)| *k == key).map(|(_, v)| v.trim()));
        let yes = |key: &str, usual: bool| get(key).map_or(usual, |v| v == "yes");
        Config {
            to_folder: yes("to_folder", false),
            folder: get("folder").filter(|f| !f.is_empty()).map(PathBuf::from).unwrap_or_else(usual_folder),
            preview: yes("preview", true),
            sound: yes("sound", true),
            mode: get("mode").and_then(|m| m.parse().ok()).filter(|m| *m < 3).unwrap_or(0),
            known: yes("known", false),
        }
    }
    pub fn save(&self) -> std::io::Result<()> {
        let yes = |b: bool| if b { "yes" } else { "no" };
        std::fs::create_dir_all(home())?;
        std::fs::write(home().join("settings.txt"), format!("to_folder={}\nfolder={}\npreview={}\nsound={}\nmode={}\nknown={}\n", yes(self.to_folder), self.folder.display(), yes(self.preview), yes(self.sound), self.mode, yes(self.known)))
    }
}
