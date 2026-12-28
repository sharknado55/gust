//! Where a snip goes: the clipboard or a file.

use crate::pic::{header, Image};
use std::path::{Path, PathBuf};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::BITMAPINFOHEADER;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::SystemInformation::GetLocalTime;

/// On white paper, for programs that know no see-through pixels.
fn solid(p: u32) -> u32 { let a = p >> 24; if a == 255 { p } else { crate::pic::mix(0xFFFFFF, p, a) } }

unsafe fn block(size: usize, fill: impl FnOnce(&mut [u8])) -> Result<HANDLE> {
    let m = GlobalAlloc(GMEM_MOVEABLE, size)?;
    let p = GlobalLock(m) as *mut u8;
    if p.is_null() { let _ = GlobalFree(m); return Err(E_OUTOFMEMORY.into()) }
    fill(std::slice::from_raw_parts_mut(p, size));
    let _ = GlobalUnlock(m);
    Ok(HANDLE(m.0))
}

pub fn copy(owner: HWND, image: &Image) -> Result<()> { unsafe {
    if crate::shot::pretended().is_some() { return save_as(image, &crate::config::home().join("clipboard.png")) }
    // Only a freeform snip has see-through parts, and only a PNG can carry them everywhere.
    let png = if image.clear { Some(encode(image)?) } else { None };
    let head = size_of::<BITMAPINFOHEADER>();
    let bitmap = block(head + image.px.len() * 4, |to| {
        let mut h = header(image.w, image.h).bmiHeader;
        h.biSizeImage = (image.px.len() * 4) as u32;
        std::ptr::copy_nonoverlapping(&h as *const _ as *const u8, to.as_mut_ptr(), head);
        // The lowest row comes first.
        for (row, out) in image.px.chunks_exact(image.w as usize).rev().zip(to[head..].chunks_exact_mut(image.w as usize * 4)) {
            if image.clear { for (p, o) in row.iter().zip(out.chunks_exact_mut(4)) { o.copy_from_slice(&solid(*p).to_le_bytes()) } }
            else { std::ptr::copy_nonoverlapping(row.as_ptr() as *const u8, out.as_mut_ptr(), out.len()) }
        }
    })?;
    // Another program may be reading it right now.
    let mut open = OpenClipboard(owner);
    for _ in 0..20 { if open.is_ok() { break } std::thread::sleep(std::time::Duration::from_millis(10)); open = OpenClipboard(owner) }
    if let Err(e) = open { let _ = GlobalFree(HGLOBAL(bitmap.0)); return Err(e) }
    let done = (|| {
        EmptyClipboard()?;
        if let Some(png) = &png {
            let b = block(png.len(), |to| to.copy_from_slice(png))?;
            SetClipboardData(RegisterClipboardFormatW(w!("PNG")), b)?;
        }
        SetClipboardData(8, bitmap).map(|_| ())
    })();
    let _ = CloseClipboard();
    done
} }

/// The picture on the clipboard, if there is one.
pub fn paste() -> Option<Image> { unsafe {
    OpenClipboard(None).ok()?;
    let got = (|| {
        let h = GetClipboardData(8).ok()?;
        let m = HGLOBAL(h.0);
        let p = GlobalLock(m) as *const u8;
        if p.is_null() { return None }
        let image = read_dib(std::slice::from_raw_parts(p, GlobalSize(m)));
        let _ = GlobalUnlock(m);
        image
    })();
    let _ = CloseClipboard();
    got
} }

fn read_dib(all: &[u8]) -> Option<Image> {
    let n = |at: usize| Some(i32::from_le_bytes(all.get(at..at + 4)?.try_into().ok()?));
    let (size, w, h, kind, colours) = (n(0)? as usize, n(4)?, n(8)?, n(16)?, n(32)?);
    let deep = (n(12)? as u32 >> 16) as usize;
    if !(40..=256).contains(&size) || w <= 0 || h == 0 || w > 65535 || h.unsigned_abs() > 65535 || !matches!(deep, 24 | 32) || !matches!(kind, 0 | 3) { return None }
    let from = size + if kind == 3 && size == 40 { 12 } else { 0 } + colours.clamp(0, 256) as usize * 4;
    let (step, tall) = ((w as usize * deep / 8).next_multiple_of(4), h.unsigned_abs() as usize);
    let rows = all.get(from..from + step * tall)?;
    let mut px = Vec::with_capacity(w as usize * tall);
    for y in 0..tall {
        let row = &rows[if h > 0 { tall - 1 - y } else { y } * step..];
        px.extend(row[..w as usize * deep / 8].chunks_exact(deep / 8).map(|p| 0xFF00_0000 | (p[2] as u32) << 16 | (p[1] as u32) << 8 | p[0] as u32));
    }
    Some(Image { w, h: tall as i32, px, clear: false })
}

fn encode(image: &Image) -> Result<Vec<u8>> { unsafe {
    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    let done = (|| {
        let works: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = CreateStreamOnHGlobal(None, true)?;
        let coder = works.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        coder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let (mut frame, mut options): (Option<IWICBitmapFrameEncode>, Option<IPropertyBag2>) = (None, None);
        coder.CreateNewFrame(&mut frame, &mut options)?;
        let frame = frame.ok_or(E_FAIL)?;
        frame.Initialize(None)?;
        frame.SetSize(image.w as u32, image.h as u32)?;
        let mut kind = if image.clear { GUID_WICPixelFormat32bppBGRA } else { GUID_WICPixelFormat24bppBGR };
        frame.SetPixelFormat(&mut kind)?;
        if image.clear {
            let raw = std::slice::from_raw_parts(image.px.as_ptr() as *const u8, image.px.len() * 4);
            frame.WritePixels(image.h as u32, image.w as u32 * 4, raw)?;
        } else {
            let step = (image.w as usize * 3).next_multiple_of(4);
            let mut raw = vec![0u8; step * image.h as usize];
            for (row, out) in image.px.chunks_exact(image.w as usize).zip(raw.chunks_exact_mut(step)) {
                for (p, o) in row.iter().zip(out.chunks_exact_mut(3)) { o.copy_from_slice(&p.to_le_bytes()[..3]) }
            }
            frame.WritePixels(image.h as u32, step as u32, &raw)?;
        }
        frame.Commit()?;
        coder.Commit()?;
        let memory = GetHGlobalFromStream(&stream)?;
        let mut info = STATSTG::default();
        stream.Stat(&mut info, STATFLAG_NONAME)?;
        let p = GlobalLock(memory) as *const u8;
        let bytes = std::slice::from_raw_parts(p, info.cbSize as usize).to_vec();
        let _ = GlobalUnlock(memory);
        Ok(bytes)
    })();
    CoUninitialize();
    done
} }

pub fn save_as(image: &Image, to: &Path) -> Result<()> {
    let bytes = encode(image)?;
    std::fs::write(to, bytes).map_err(|e| Error::new(E_FAIL, e.to_string()))
}

/// A name with date and time that is still free.
pub fn free_name(folder: &Path) -> PathBuf {
    let t = unsafe { GetLocalTime() };
    let name = format!("Screenshot {}-{:02}-{:02} {:02}{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
    (1..).map(|n| folder.join(if n == 1 { format!("{name}.png") } else { format!("{name} ({n}).png") })).find(|p| !p.exists()).unwrap()
}

pub fn save(image: &Image, folder: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(folder).map_err(|e| Error::new(E_FAIL, e.to_string()))?;
    let to = free_name(folder);
    save_as(image, &to)?;
    Ok(to)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_what_other_programs_copy() {
        let mut d = vec![0u8; 40];
        d[0] = 40; d[4] = 1; d[8] = 2; d[12] = 1; d[14] = 24;
        d.extend([1, 2, 3, 0, 4, 5, 6, 0]);
        let i = read_dib(&d).unwrap();
        assert_eq!((i.w, i.h, i.px), (1, 2, vec![0xFF060504, 0xFF030201]));
        d.truncate(45);
        assert!(read_dib(&d).is_none());
        assert!(read_dib(&[]).is_none());
    }
    #[test]
    fn png() {
        let i = Image { w: 3, h: 1, px: vec![0xFF112233, 0x80445566, 0], clear: true };
        let b = encode(&i).unwrap();
        assert_eq!(&b[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(b[25], 6);
        assert_eq!(encode(&Image { clear: false, ..i }).unwrap()[25], 2);
    }
}
