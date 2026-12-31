use crate::{Event, Sender, clip::*};
use gpui_kit::RenderImage;
use image::{DynamicImage, Frame, ImageDecoder};
use std::{io::Cursor, ptr::*, sync::Arc};
use windows::Win32::{Foundation::SIZE, System::Com::*, UI::Shell::*};
use windows_sys::Win32::Graphics::Gdi::*;
fn shell(path: &str) -> Option<image::RgbaImage> {
    if path.starts_with("\\\\") || path.contains("://") {
        return None;
    }
    unsafe {
        let wide = wide(path);
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(windows::core::PCWSTR(wide.as_ptr()), None).ok()?;
        let bitmap = factory
            .GetImage(SIZE { cx: 288, cy: 192 }, SIIGBF_THUMBNAILONLY)
            .ok()?
            .0;
        let mut bm = BITMAP::default();
        let ok = GetObjectW(
            bitmap,
            size_of::<BITMAP>() as _,
            (&mut bm as *mut BITMAP).cast(),
        );
        let (w, h) = (bm.bmWidth, bm.bmHeight);
        if ok == 0 || !(1..=4096).contains(&w) || !(1..=4096).contains(&h) {
            DeleteObject(bitmap);
            return None;
        }
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let mut info = BITMAPINFO::default();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as _,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let dc = GetDC(null_mut());
        let n = GetDIBits(
            dc,
            bitmap,
            0,
            h as u32,
            buf.as_mut_ptr().cast(),
            &mut info,
            DIB_RGB_COLORS,
        );
        ReleaseDC(null_mut(), dc);
        DeleteObject(bitmap);
        if n == 0 {
            return None;
        }
        for p in buf.chunks_exact_mut(4) {
            p[3] = 255;
        }
        image::RgbaImage::from_raw(w as _, h as _, buf)
    }
}
fn decode(p: &Payload) -> Option<image::RgbaImage> {
    if p.kind == FILES {
        return shell(&string(&p.data[20..], 32768));
    }
    let reader = Cursor::new(&*p.data);
    let decoder: Box<dyn ImageDecoder> = match p.kind {
        DIB | V5 => Box::new(image::codecs::bmp::BmpDecoder::new_without_file_header(reader).ok()?),
        PNG => Box::new(image::codecs::png::PngDecoder::new(reader).ok()?),
        _ => return None,
    };
    if decoder.total_bytes() > 100 * 1024 * 1024 {
        return None;
    }
    let im = DynamicImage::from_decoder(decoder).ok()?;
    let mut small = im.thumbnail(288, 192).into_rgba8();
    for px in small.pixels_mut() {
        px.0.swap(0, 2);
    }
    Some(small)
}
pub fn run(rx: std::sync::mpsc::Receiver<(usize, std::sync::Weak<()>)>, tx: Sender) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    for (id, live) in rx {
        if live.strong_count() == 0 {
            continue;
        }
        let Ok(db) = crate::db::Db::open(&crate::history::file(), true) else {
            continue;
        };
        let Ok(p) = crate::history::fetch(&db, id) else {
            continue;
        };
        drop(db);
        if live.strong_count() > 0
            && let Some(pic) = decode(&p)
        {
            let _ = tx.try_send(Event::Thumb(
                id,
                Arc::new(RenderImage::new([Frame::new(pic)])),
            ));
        }
    }
    unsafe {
        CoUninitialize();
    }
}
