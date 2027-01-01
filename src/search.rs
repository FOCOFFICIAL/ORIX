use crate::{
    Event, Sender,
    clip::{DIB, FILES, PNG, TEXT, V5, string},
    db::Db,
    history::{self, Batch, Summary},
    pins::dpapi,
};
use anyhow::Result;
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    All,
    Text,
    Image,
    File,
}
impl Kind {
    fn sql(self) -> i64 {
        match self {
            Self::All => 0,
            Self::Text => 1,
            Self::Image => 2,
            Self::File => 3,
        }
    }
}
pub struct Request {
    pub generation: u64,
    pub before: i64,
    pub text: String,
    pub kind: Kind,
    pub pinned: bool,
}
fn files_match(data: &[u8], needle: &str) -> bool {
    let paths: Vec<u16> = data[20..]
        .chunks_exact(2)
        .map(|bytes| u16::from_le_bytes([bytes[0], bytes[1]]))
        .collect();
    paths
        .split(|&value| value == 0)
        .take_while(|part| !part.is_empty())
        .any(|part| {
            let path = String::from_utf16_lossy(part);
            Path::new(&path)
                .file_name()
                .is_some_and(|name| name.to_string_lossy().to_lowercase().contains(needle))
        })
}
fn read_title(rows: &crate::db::Statement<'_>) -> Result<String> {
    Ok(String::from_utf8(dpapi(rows.bytes(3)?, false)?)?)
}
pub fn find(path: &Path, request: &Request, active: &AtomicU64) -> Result<Option<Batch>> {
    let db = Db::open(path, true)?;
    let mut rows = db
        .sql(
            "SELECT id,kind,pin,title,CASE WHEN kind IN (13,15) THEN body END FROM clips
        WHERE id<?1 AND (?2=0 OR pin=1)
        AND (?3=0 OR (?3=1 AND kind=13) OR (?3=2 AND kind IN(8,15,17,65536)) OR (?3=3 AND kind=15))
        ORDER BY id DESC",
        )?
        .num(1, request.before)?
        .num(2, request.pinned as i64)?
        .num(3, request.kind.sql())?;
    let needle = request.text.trim().to_lowercase();
    let mut items = Vec::with_capacity(history::PAGE_SIZE);
    let mut more = false;
    while active.load(Ordering::Relaxed) == request.generation && rows.next()? {
        let kind = rows.int(1) as u32;
        let mut title = None;
        if request.kind == Kind::Image && kind == FILES {
            let name = read_title(&rows)?;
            if history::glyph(kind, &name) != "image" {
                continue;
            }
            title = Some(name);
        }
        let matched = if needle.is_empty() {
            true
        } else {
            match kind {
                TEXT | FILES => {
                    let body = history::decode_body(kind, rows.bytes(4)?)?;
                    let data = &body[4..];
                    if kind == TEXT {
                        string(data, usize::MAX).to_lowercase().contains(&needle)
                    } else {
                        files_match(data, &needle)
                    }
                }
                DIB | V5 | PNG => "图片".contains(&needle),
                _ => false,
            }
        };
        if matched {
            let title = match title {
                Some(title) => title,
                None => read_title(&rows)?,
            };
            if items.len() == history::PAGE_SIZE {
                more = true;
                break;
            }
            items.push(Summary {
                id: rows.int(0) as usize,
                kind,
                pinned: rows.int(2) != 0,
                glyph: history::glyph(kind, &title),
                title,
            });
        }
    }
    if active.load(Ordering::Relaxed) != request.generation {
        return Ok(None);
    }
    Ok(Some(Batch {
        items,
        more,
        before: request.before,
    }))
}
pub fn run(rx: mpsc::Receiver<Request>, tx: Sender, active: Arc<AtomicU64>) {
    let path = history::file();
    for request in rx {
        if active.load(Ordering::Relaxed) != request.generation {
            continue;
        }
        if let Ok(Some(batch)) = find(&path, &request, &active) {
            let _ = tx.try_send(Event::SearchResult(request.generation, Some(batch)));
        } else if active.load(Ordering::Relaxed) == request.generation {
            let _ = tx.try_send(Event::SearchResult(request.generation, None));
        }
    }
}
