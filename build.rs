//! Puts the icon and what Windows says about the file into the program. No resource compiler is needed.

use std::{env, fs, path::Path};

/// The icon and what Windows says about the file, as an object that goes into the program. No resource compiler is needed.
fn about(ico: &[u8]) -> Vec<u8> {
    let u16_at = |i: usize| u16::from_le_bytes([ico[i], ico[i + 1]]);
    let u32_at = |i: usize| u32::from_le_bytes(ico[i..i + 4].try_into().unwrap());
    let count = u16_at(4);
    // Kind, number and content. The list of the pictures points to them by their numbers.
    let mut all: Vec<(u32, u32, Vec<u8>)> = Vec::new();
    let mut list = ico[..6].to_vec();
    for n in 0..count as usize {
        let at = 6 + 16 * n;
        list.extend(&ico[at..at + 12]);
        list.extend((n as u16 + 1).to_le_bytes());
        let (size, from) = (u32_at(at + 8) as usize, u32_at(at + 12) as usize);
        all.push((3, n as u32 + 1, ico[from..from + size].to_vec()));
    }
    all.push((14, 1, list));
    all.push((16, 1, version()));

    // Three levels of folders: kind, number, language. Then where each one lies, and all of them.
    let kinds = [3u32, 14, 16];
    let mut out: Vec<u8> = Vec::new();
    let folder = |out: &mut Vec<u8>, n: usize| { out.extend([0u8; 12]); out.extend(0u16.to_le_bytes()); out.extend((n as u16).to_le_bytes()) };
    let of = |k: u32| all.iter().filter(move |a| a.0 == k).count();
    let (first, second) = (16 + 8 * kinds.len(), kinds.iter().map(|k| 16 + 8 * of(*k)).sum::<usize>());
    let (third, about) = (first + second, first + second + 24 * all.len());
    let mut content = about + 16 * all.len();
    folder(&mut out, kinds.len());
    let mut at = first;
    for k in kinds { out.extend(k.to_le_bytes()); out.extend((at as u32 | 1 << 31).to_le_bytes()); at += 16 + 8 * of(k) }
    let mut n = 0;
    for k in kinds {
        folder(&mut out, of(k));
        for a in all.iter().filter(|a| a.0 == k) { out.extend(a.1.to_le_bytes()); out.extend(((third + 24 * n) as u32 | 1 << 31).to_le_bytes()); n += 1 }
    }
    for i in 0..all.len() { folder(&mut out, 1); out.extend(1033u32.to_le_bytes()); out.extend(((about + 16 * i) as u32).to_le_bytes()) }
    let mut moves = Vec::new();
    for a in &all {
        moves.push(out.len() as u32);
        out.extend((content as u32).to_le_bytes()); out.extend((a.2.len() as u32).to_le_bytes()); out.extend([0u8; 8]);
        content += a.2.len().next_multiple_of(8);
    }
    for a in &all { out.extend(&a.2); out.resize(out.len().next_multiple_of(8), 0) }

    // The object: one section, its places that move with the program, and one name.
    let mut o: Vec<u8> = Vec::new();
    let signs = 60 + out.len() + 10 * moves.len();
    o.extend(0x8664u16.to_le_bytes()); o.extend(1u16.to_le_bytes()); o.extend(0u32.to_le_bytes()); o.extend((signs as u32).to_le_bytes()); o.extend(1u32.to_le_bytes()); o.extend([0u8; 4]);
    o.extend(b".rsrc\0\0\0"); o.extend([0u8; 8]); o.extend((out.len() as u32).to_le_bytes()); o.extend(60u32.to_le_bytes()); o.extend((60 + out.len() as u32).to_le_bytes()); o.extend([0u8; 4]);
    o.extend((moves.len() as u16).to_le_bytes()); o.extend(0u16.to_le_bytes()); o.extend(0x4030_0040u32.to_le_bytes());
    o.extend(&out);
    for m in moves { o.extend(m.to_le_bytes()); o.extend(0u32.to_le_bytes()); o.extend(3u16.to_le_bytes()) }
    o.extend(b".rsrc\0\0\0"); o.extend(0u32.to_le_bytes()); o.extend(1u16.to_le_bytes()); o.extend(0u16.to_le_bytes()); o.extend([3, 0]);
    o.extend(4u32.to_le_bytes());
    o
}

/// What the properties of the file and the task manager show.
fn version() -> Vec<u8> {
    let number = env::var("CARGO_PKG_VERSION").unwrap();
    let parts: Vec<u16> = number.split('.').map(|n| n.parse().unwrap_or(0)).collect();
    fn block(name: &str, value: &[u8], long: u16, text: bool, inside: &[Vec<u8>]) -> Vec<u8> {
        let mut b = vec![0, 0];
        b.extend(long.to_le_bytes()); b.extend((text as u16).to_le_bytes());
        for c in name.encode_utf16().chain([0]) { b.extend(c.to_le_bytes()) }
        b.resize(b.len().next_multiple_of(4), 0);
        b.extend(value);
        for i in inside { b.resize(b.len().next_multiple_of(4), 0); b.extend(i) }
        let n = b.len() as u16;
        b[..2].copy_from_slice(&n.to_le_bytes());
        b
    }
    let mut fixed: Vec<u8> = Vec::new();
    let (high, low) = ((parts[0] as u32) << 16 | parts[1] as u32, (parts[2] as u32) << 16);
    for n in [0xFEEF_04BDu32, 0x10000, high, low, high, low, 0x3F, 0, 0x40004, 1, 0, 0, 0] { fixed.extend(n.to_le_bytes()) }
    let says = |name: &str, text: &str| { let t: Vec<u8> = text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect(); block(name, &t, t.len() as u16 / 2, true, &[]) };
    let strings = block("040904B0", &[], 0, true, &[says("CompanyName", "sharknado55"), says("FileDescription", "Gust"), says("FileVersion", &number), says("InternalName", "gust"), says("LegalCopyright", "GPL-3.0"), says("OriginalFilename", "gust.exe"), says("ProductName", "Gust"), says("ProductVersion", &number)]);
    block("VS_VERSION_INFO", &fixed, 52, false, &[block("StringFileInfo", &[], 0, true, &[strings]), block("VarFileInfo", &[], 0, true, &[block("Translation", &[9, 4, 0xB0, 4], 4, false, &[])])])
}


fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/gust.ico");
    let Ok(ico) = fs::read("assets/gust.ico") else { return };
    let out = Path::new(&env::var("OUT_DIR").unwrap()).join("about.o");
    fs::write(&out, about(&ico)).unwrap();
    println!("cargo:rustc-link-arg-bins={}", out.display());
}
