use crate::{
    Event, Sender, native,
    rich::{self, RichText},
};
use std::{
    ptr::*,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    thread,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::*,
    System::{DataExchange::*, Memory::*},
    UI::Shell::DragQueryFileW,
};
pub const TEXT: u32 = 13;
pub const DIB: u32 = 8;
pub const FILES: u32 = 15;
pub const V5: u32 = 17;
pub const PNG: u32 = 0x10000;
pub const LIMIT: usize = 48 * 1024 * 1024;

static OWN: AtomicU32 = AtomicU32::new(0);
#[derive(Clone)]
pub struct Payload {
    pub kind: u32,
    pub data: Arc<[u8]>,
    pub rich: RichText,
}
pub enum Job {
    Stop,
    Read,
    InitialRead,
    Paste(usize, usize, bool),
    Prune,
    Pin(usize, bool),
    Delete(usize),
    Clear,
    Batch(i64),
}
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn format(name: &str) -> u32 {
    unsafe { RegisterClipboardFormatW(wide(name).as_ptr()) }
}
struct Lock;
impl Drop for Lock {
    fn drop(&mut self) {
        unsafe {
            CloseClipboard();
        }
    }
}
fn open(owner: HWND) -> Option<Lock> {
    for ms in [0, 2, 4, 8, 16, 32, 64] {
        thread::sleep(Duration::from_millis(ms));
        if unsafe { OpenClipboard(owner) } != 0 {
            return Some(Lock);
        }
    }
    None
}
fn bytes(fmt: u32, cap: usize) -> Option<Arc<[u8]>> {
    unsafe {
        let h = GetClipboardData(fmt);
        if h.is_null() {
            return None;
        }
        let size = GlobalSize(h);
        if size == 0 || size > cap {
            return None;
        }
        let ptr = GlobalLock(h);
        if ptr.is_null() {
            return None;
        }
        let data = Arc::from(std::slice::from_raw_parts(ptr as *const u8, size));
        GlobalUnlock(h);
        Some(data)
    }
}
fn read(owner: HWND) -> Option<Payload> {
    let _guard = open(owner)?;
    unsafe {
        if GetClipboardOwner() == owner
            || GetClipboardSequenceNumber() == OWN.load(Ordering::Acquire)
        {
            return None;
        }
        if [
            "ExcludeClipboardContentFromMonitorProcessing",
            "Clipboard Viewer Ignore",
            "DisableClipboardRecording",
            "CanIncludeInClipboardHistory",
        ]
        .iter()
        .any(|s| {
            let id = format(s);
            IsClipboardFormatAvailable(id) != 0
                && (*s != "CanIncludeInClipboardHistory"
                    || !bytes(id, 64).is_some_and(|b| b.starts_with(&1u32.to_le_bytes())))
        }) {
            return None;
        }
        let drop = GetClipboardData(FILES);
        if !drop.is_null() {
            let n = DragQueryFileW(drop, u32::MAX, null_mut(), 0);
            if n == 0 || n > 4096 {
                return None;
            }
            // Rebuild a Unicode DROPFILES block so no raw pointers are retained.
            let mut data = vec![0u8; 20];
            data[0] = 20;
            data[16] = 1;
            for i in 0..n {
                let len = DragQueryFileW(drop, i, null_mut(), 0);
                if len == 0 || len > 32767 || data.len() > 2_000_000 {
                    return None;
                }
                let mut path = vec![0u16; len as usize + 1];
                if DragQueryFileW(drop, i, path.as_mut_ptr(), len + 1) != len {
                    return None;
                }
                data.extend(path.iter().flat_map(|a| a.to_le_bytes()));
            }
            data.extend([0, 0]);
            return Some(Payload {
                kind: FILES,
                data: data.into(),
                rich: RichText::default(),
            });
        }
        let html_id = format("HTML Format");
        let rtf_id = format("Rich Text Format");
        let rich = RichText {
            html: bytes(html_id, rich::LIMIT),
            rtf: bytes(rtf_id, rich::LIMIT),
        };
        if (rich.html.is_some() || rich.rtf.is_some())
            && let Some(data) = text_data()
        {
            return Some(Payload {
                kind: TEXT,
                data,
                rich,
            });
        }
        for kind in [DIB, V5, PNG] {
            let id = if kind == PNG { format("PNG") } else { kind };
            if let Some(data) = bytes(id, LIMIT) {
                return Some(Payload {
                    kind,
                    data,
                    rich: RichText::default(),
                });
            }
        }
        if let Some(data) = text_data() {
            return Some(Payload {
                kind: TEXT,
                data,
                rich: RichText::default(),
            });
        }
        None
    }
}
fn text_data() -> Option<Arc<[u8]>> {
    let data = bytes(TEXT, 4 * 1024 * 1024)?;
    let end = data.chunks_exact(2).position(|p| p == [0, 0])?;
    if end == 0 {
        return None;
    }
    let len = end * 2 + 2;
    Some(if len == data.len() {
        data
    } else {
        Arc::from(&data[..len])
    })
}
pub fn string(b: &[u8], n: usize) -> String {
    char::decode_utf16(
        b.chunks_exact(2)
            .take(n)
            .map(|a| u16::from_le_bytes([a[0], a[1]]))
            .take_while(|&a| a != 0),
    )
    .map(|decoded| decoded.unwrap_or(char::REPLACEMENT_CHARACTER))
    .collect()
}
fn formats(p: &Payload, plain: bool) -> Vec<(u32, &[u8], usize)> {
    let id = if p.kind == PNG { format("PNG") } else { p.kind };
    let mut entries = Vec::with_capacity(3);
    if p.kind == TEXT && !plain {
        for (kind, data) in [
            ("HTML Format", &p.rich.html),
            ("Rich Text Format", &p.rich.rtf),
        ] {
            if let Some(data) = data {
                entries.push((format(kind), data.as_ref(), 1));
            }
        }
    }
    entries.push((id, p.data.as_ref(), if p.kind == TEXT { 2 } else { 0 }));
    entries
}
struct ClipboardBuffer {
    kind: u32,
    handle: HGLOBAL,
}
impl Drop for ClipboardBuffer {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                GlobalFree(self.handle);
            }
        }
    }
}
fn write(owner: HWND, p: &Payload, plain: bool) -> bool {
    let mut buffers = Vec::new();
    unsafe {
        for (kind, data, padding) in formats(p, plain) {
            if kind == 0 {
                return false;
            }
            let buffer = ClipboardBuffer {
                kind,
                handle: GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, data.len() + padding),
            };
            if buffer.handle.is_null() {
                return false;
            }
            let ptr = GlobalLock(buffer.handle);
            if ptr.is_null() {
                return false;
            }
            copy_nonoverlapping(data.as_ptr(), ptr.cast(), data.len());
            GlobalUnlock(buffer.handle);
            buffers.push(buffer);
        }
        let Some(_guard) = open(owner) else {
            return false;
        };
        if EmptyClipboard() == 0 {
            return false;
        }
        let mut main_written = false;
        for buffer in &mut buffers {
            if !SetClipboardData(buffer.kind, buffer.handle).is_null() {
                if buffer.kind == p.kind || p.kind == PNG {
                    main_written = true
                }
                buffer.handle = null_mut();
            }
        }
        OWN.store(GetClipboardSequenceNumber(), Ordering::Release);
        main_written
    }
}
pub fn worker(owner: usize, tx: Sender, jobs: std::sync::mpsc::Receiver<Job>) {
    let path = crate::history::file();
    let Ok(mut store) = crate::history::Store::open(&path) else {
        let _ = tx.try_send(Event::Error("无法打开历史库"));
        return;
    };
    if crate::preview() {
        if std::env::args().any(|a| a == "--samples") {
            let count = if crate::interaction_test() { 1500 } else { 65 };
            for i in (1..=count).rev() {
                let title = match i {
                    1 => "ORIX 剪贴板".to_owned(),
                    2 => "把灵感留在手边。".to_owned(),
                    3 => "设计稿 · 280 × 453".to_owned(),
                    4 => "会议纪要与下周安排".to_owned(),
                    5 => "取色值  #0067C0".to_owned(),
                    1500 => "ORIX 长期历史 Needle-1500".to_owned(),
                    _ => format!("示例文本 {i:03}"),
                };
                let data: Vec<u8> = wide(&title)
                    .into_iter()
                    .flat_map(u16::to_le_bytes)
                    .collect();
                let _ = store.add(&Payload {
                    kind: TEXT,
                    data: data.into(),
                    rich: RichText::default(),
                });
            }
            let _ = store.pin((count - 1) as usize, true);
        }
    } else if store.migrate().is_err() {
        let _ = tx.try_send(Event::Error("旧版固定项导入失败"));
    }
    let show = |store: &crate::history::Store, before| -> anyhow::Result<()> {
        tx.try_send(Event::Batch(store.batch(before)?))
            .map_err(|_| anyhow::anyhow!("closed"))
    };
    if show(&store, i64::MAX).is_err() {
        let _ = tx.try_send(Event::LoadFailed);
    }
    for job in jobs {
        if matches!(job, Job::Stop) {
            break;
        }
        let result = (|| -> anyhow::Result<()> {
            match job {
                Job::Read | Job::InitialRead => {
                    if crate::preview() {
                        return Ok(());
                    }
                    let Some(payload) = read(owner as HWND) else {
                        return Ok(());
                    };
                    if matches!(job, Job::InitialRead) {
                        store.add_initial(&payload)?;
                    } else {
                        store.add(&payload)?;
                    }
                    tx.try_send(Event::Batch(store.batch(i64::MAX)?))?;
                }
                Job::Paste(id, target, plain) => {
                    let payload = store.fetch(id)?;
                    if !crate::preview() {
                        if !write(owner as HWND, &payload, plain) {
                            let _ = tx.try_send(Event::Error("剪贴板正忙"));
                        } else {
                            native::paste(target);
                        }
                    } else if crate::interaction_test() {
                        native::paste(target);
                    }
                }
                Job::Pin(id, state) => {
                    store.pin(id, state)?;
                    tx.try_send(Event::Changed(id, Some(state)))?;
                }
                Job::Delete(id) => {
                    store.delete(id)?;
                    tx.try_send(Event::Changed(id, None))?;
                }
                Job::Clear => {
                    store.clear()?;
                    tx.try_send(Event::Batch(store.batch(i64::MAX)?))?;
                }
                Job::Batch(before) => {
                    if show(&store, before).is_err() {
                        let _ = tx.try_send(Event::LoadFailed);
                    }
                }
                Job::Prune => {
                    if !crate::preview() && store.prune(crate::settings::retention())? {
                        show(&store, i64::MAX)?;
                    }
                }
                Job::Stop => {}
            }
            Ok(())
        })();
        if result.is_err() {
            let _ = tx.try_send(Event::Error("读写失败，请检查磁盘空间"));
        }
    }
    drop(store);
    if crate::preview() {
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir(path.parent().unwrap());
    }
}

#[cfg(test)]
#[path = "clip_test.rs"]
mod tests;
