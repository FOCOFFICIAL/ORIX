use crate::{Event, Sender, native};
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
}
pub enum Job {
    Stop,
    Read,
    Paste(usize, usize),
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
        if GetClipboardSequenceNumber() == OWN.load(Ordering::Acquire) {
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
            });
        }
        for kind in [DIB, V5, PNG, TEXT] {
            let id = if kind == PNG { format("PNG") } else { kind };
            if IsClipboardFormatAvailable(id) == 0 {
                continue;
            }
            if let Some(data) = bytes(id, if kind == TEXT { 4 * 1024 * 1024 } else { LIMIT }) {
                if kind == TEXT {
                    let Some(end) = data.chunks_exact(2).position(|p| p == [0, 0]) else {
                        continue;
                    };
                    if end == 0 {
                        continue;
                    }
                    let len = end * 2 + 2;
                    let data = if len == data.len() {
                        data
                    } else {
                        Arc::from(&data[..len])
                    };
                    return Some(Payload { kind, data });
                }
                return Some(Payload { kind, data });
            }
        }
        None
    }
}
pub fn string(b: &[u8], n: usize) -> String {
    let v: Vec<_> = b
        .chunks_exact(2)
        .take(n)
        .map(|a| u16::from_le_bytes([a[0], a[1]]))
        .take_while(|&a| a != 0)
        .collect();
    String::from_utf16_lossy(&v)
}
fn write(owner: HWND, p: &Payload) -> bool {
    let Some(_guard) = open(owner) else {
        return false;
    };
    unsafe {
        let h = GlobalAlloc(
            GMEM_MOVEABLE | GMEM_ZEROINIT,
            p.data.len() + if p.kind == TEXT { 2 } else { 0 },
        );
        if h.is_null() {
            return false;
        }
        let ptr = GlobalLock(h);
        if ptr.is_null() {
            GlobalFree(h);
            return false;
        }
        copy_nonoverlapping(p.data.as_ptr(), ptr.cast(), p.data.len());
        GlobalUnlock(h);
        let id = if p.kind == PNG { format("PNG") } else { p.kind };
        if id == 0 || EmptyClipboard() == 0 || SetClipboardData(id, h).is_null() {
            GlobalFree(h);
            return false;
        }
        OWN.store(GetClipboardSequenceNumber(), Ordering::Release);
        drop(_guard);
        true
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
            for i in (1..=65).rev() {
                let title = match i {
                    1 => "ORIX 剪贴板".to_owned(),
                    2 => "把灵感留在手边。".to_owned(),
                    3 => "设计稿 · 280 × 453".to_owned(),
                    4 => "会议纪要与下周安排".to_owned(),
                    5 => "取色值  #0067C0".to_owned(),
                    _ => format!("示例文本 {i:03}"),
                };
                let data: Vec<u8> = wide(&title)
                    .into_iter()
                    .flat_map(u16::to_le_bytes)
                    .collect();
                let _ = store.add(&Payload {
                    kind: TEXT,
                    data: data.into(),
                });
            }
            let _ = store.pin(64, true);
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
                Job::Read => {
                    if crate::preview() {
                        return Ok(());
                    }
                    let Some(payload) = read(owner as HWND) else {
                        return Ok(());
                    };
                    store.add(&payload)?;
                    tx.try_send(Event::Batch(store.batch(i64::MAX)?))?;
                }
                Job::Paste(id, target) => {
                    let payload = store.fetch(id)?;
                    if !crate::preview() {
                        if !write(owner as HWND, &payload) {
                            let _ = tx.try_send(Event::Error("剪贴板正忙"));
                        } else {
                            native::paste(target);
                        }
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
