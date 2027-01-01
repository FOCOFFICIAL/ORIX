use crate::{clip::*, db::Db, pins::dpapi};
use anyhow::{Result, ensure};
use std::{
    path::{Path, PathBuf},
    ptr::null_mut,
    sync::Arc,
};
use windows_sys::Win32::Security::Cryptography::*;

pub const PAGE_SIZE: usize = 24;
pub fn file() -> PathBuf {
    if crate::preview() {
        return std::env::temp_dir()
            .join(format!("orix-preview-{}", std::process::id()))
            .join("history.db");
    }
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
        .join("ORIX")
        .join("history.db")
}

#[derive(Clone)]
pub struct Summary {
    pub id: usize,
    pub kind: u32,
    pub pinned: bool,
    pub title: String,
    pub glyph: &'static str,
}
pub struct Batch {
    pub items: Vec<Summary>,
    pub more: bool,
    pub before: i64,
}
pub struct Store {
    db: Db,
    secret: Vec<u8>,
    alg: BCRYPT_ALG_HANDLE,
}
impl Drop for Store {
    fn drop(&mut self) {
        unsafe {
            BCryptCloseAlgorithmProvider(self.alg, 0);
        }
    }
}
fn label(p: &Payload) -> String {
    match p.kind {
        TEXT => string(&p.data, 420).trim().replace('\r', ""),
        FILES => {
            let path = string(&p.data[20..], 32768);
            let name = Path::new(&path)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy();
            let count = p.data[20..]
                .chunks_exact(2)
                .filter(|s| *s == [0, 0])
                .count()
                .saturating_sub(1);
            if count > 1 {
                format!("{name}  +{}", count - 1)
            } else {
                name.into_owned()
            }
        }
        _ => "图片".into(),
    }
}
pub(crate) fn glyph(kind: u32, title: &str) -> &'static str {
    match kind {
        TEXT => "text_align_left",
        FILES => {
            let name = title
                .rsplit_once("  +")
                .filter(|(_, n)| n.parse::<usize>().is_ok())
                .map_or(title, |(s, _)| s);
            match Path::new(name)
                .extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_ascii_lowercase()
                .as_str()
            {
                "png" | "jpg" | "jpeg" | "bmp" | "gif" | "webp" | "tiff" | "heic" | "avif" => {
                    "image"
                }
                "mp4" | "avi" | "mkv" | "webm" | "mov" | "wmv" | "m4v" | "mpeg" | "mpg" | "flv" => {
                    "video"
                }
                _ => "document",
            }
        }
        _ => "image",
    }
}
pub(crate) fn decode_body(kind: u32, body: &[u8]) -> Result<Vec<u8>> {
    let raw = dpapi(body, false)?;
    ensure!(raw.len() > 4 && raw.len() <= LIMIT + 4 && raw[..4] == kind.to_le_bytes());
    let data = &raw[4..];
    ensure!(matches!(kind, TEXT | FILES | DIB | V5 | PNG) && (kind != FILES || data.len() >= 24));
    Ok(raw)
}
pub fn fetch(db: &Db, id: usize) -> Result<Payload> {
    let mut q = db
        .sql("SELECT kind,body,rich FROM clips WHERE id=?")?
        .num(1, id as i64)?;
    ensure!(q.next()?);
    let kind = q.int(0) as u32;
    let raw = decode_body(kind, q.bytes(1)?)?;
    let mut p = Payload {
        kind,
        data: Arc::from(&raw[4..]),
        rich: Default::default(),
    };
    if let Some(data) = q.optional_bytes(2)? {
        // Keep the primary text readable if optional formatting is damaged.
        p.rich = dpapi(data, false)
            .ok()
            .and_then(|raw| crate::rich::RichText::decode(&raw).ok())
            .unwrap_or_default();
    }
    Ok(p)
}
fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |time| time.as_secs() as i64)
}
fn migrate_columns(db: &Db) -> Result<()> {
    db.transaction(||{
        let has_column=|name:&[u8]|->Result<bool>{
            let mut query=db.sql("SELECT name FROM pragma_table_info('clips')")?;
            while query.next()? {if query.bytes(0)?==name{return Ok(true)}}
            Ok(false)
        };
        if !has_column(b"copied_at")?{db.exec("ALTER TABLE clips ADD COLUMN copied_at INTEGER NOT NULL DEFAULT 0")?;}
        if !has_column(b"rich")?{db.exec("ALTER TABLE clips ADD COLUMN rich BLOB")?;}
        db.exec("CREATE INDEX IF NOT EXISTS clips_retention ON clips(copied_at) WHERE pin=0 OR copied_at=0")?;
        db.sql("UPDATE clips SET copied_at=? WHERE (pin=0 OR copied_at=0) AND copied_at=0")?.num(1,now())?.finish()
    })
}
impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        std::fs::create_dir_all(path.parent().unwrap())?;
        let db = Db::open(path, false)?;
        db.exec("PRAGMA auto_vacuum=INCREMENTAL")?;
        db.exec("PRAGMA journal_mode=WAL")?;
        db.exec("PRAGMA synchronous=NORMAL")?;
        db.exec("PRAGMA secure_delete=ON")?;
        db.exec("CREATE TABLE IF NOT EXISTS meta(id INTEGER PRIMARY KEY, value BLOB NOT NULL)")?;
        db.exec("CREATE TABLE IF NOT EXISTS clips(id INTEGER PRIMARY KEY AUTOINCREMENT,kind INTEGER NOT NULL,tag BLOB UNIQUE NOT NULL,pin INTEGER NOT NULL, title BLOB NOT NULL,body BLOB NOT NULL)")?;
        migrate_columns(&db)?;
        let secret = {
            let mut q = db.sql("SELECT value FROM meta WHERE id=1")?;
            if q.next()? {
                dpapi(q.bytes(0)?, false)?
            } else {
                let mut key = vec![0u8; 32];
                ensure!(
                    unsafe {
                        BCryptGenRandom(
                            null_mut(),
                            key.as_mut_ptr(),
                            32,
                            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
                        )
                    } >= 0
                );
                db.sql("INSERT INTO meta VALUES(1,?)")?
                    .blob(1, &dpapi(&key, true)?)?
                    .finish()?;
                key
            }
        };
        ensure!(secret.len() == 32);
        let mut alg = null_mut();
        ensure!(
            unsafe {
                BCryptOpenAlgorithmProvider(
                    &mut alg,
                    BCRYPT_SHA256_ALGORITHM,
                    std::ptr::null(),
                    BCRYPT_ALG_HANDLE_HMAC_FLAG,
                )
            } >= 0
        );
        Ok(Self { db, secret, alg })
    }
    pub fn migrate(&self) -> Result<()> {
        if self.db.sql("SELECT id FROM meta WHERE id=2")?.next()? {
            return Ok(());
        }
        let legacy = crate::pins::load()?;
        self.db.transaction(|| {
            for p in legacy.iter().rev() {
                self.insert(p, true, now(), false)?;
            }
            self.db.exec("INSERT INTO meta VALUES(2,1)")
        })
    }
    fn insert(&self, p: &Payload, pin: bool, copied_at: i64, initial: bool) -> Result<()> {
        let mut raw = Vec::with_capacity(p.data.len() + 4);
        raw.extend(p.kind.to_le_bytes());
        raw.extend_from_slice(&p.data);
        let mut tag = [0u8; 32];
        ensure!(
            unsafe {
                BCryptHash(
                    self.alg,
                    self.secret.as_ptr(),
                    32,
                    raw.as_ptr(),
                    raw.len() as u32,
                    tag.as_mut_ptr(),
                    32,
                )
            } >= 0
        );
        if initial
            && self
                .db
                .sql("SELECT id FROM clips WHERE tag=?")?
                .blob(1, &tag)?
                .next()?
        {
            return Ok(());
        }
        let title = label(p);
        let enc = dpapi(
            if title.is_empty() {
                b" "
            } else {
                title.as_bytes()
            },
            true,
        )?;
        let body = dpapi(&raw, true)?;
        // A new row ID promotes duplicates to the front while retaining the pin.
        let rich = p.rich.encode().map(|raw| dpapi(&raw, true)).transpose()?;
        let stmt=self.db.sql("INSERT OR REPLACE INTO clips(kind,tag,pin,title,body,copied_at,rich) VALUES(?1,?2,MAX(?3,COALESCE((SELECT pin FROM clips WHERE tag=?2),0)),?4,?5,?6,?7)")?
            .num(1,p.kind as i64)?.blob(2,&tag)?.num(3,pin as i64)?.blob(4,&enc)?.blob(5,&body)?.num(6,copied_at)?;
        match rich {
            Some(rich) => stmt.blob(7, &rich)?.finish(),
            None => stmt.finish(),
        }
    }
    pub fn add(&mut self, p: &Payload) -> Result<()> {
        self.insert(p, false, now(), false)
    }
    pub fn add_initial(&self, p: &Payload) -> Result<()> {
        self.insert(p, false, now(), true)
    }
    pub fn prune(&self, retention: crate::settings::Retention) -> Result<bool> {
        self.prune_at(retention, now())
    }
    pub(crate) fn prune_at(
        &self,
        retention: crate::settings::Retention,
        time: i64,
    ) -> Result<bool> {
        let Some(days) = retention.days() else {
            return Ok(false);
        };
        self.db
            .sql("DELETE FROM clips WHERE pin=0 AND copied_at>0 AND copied_at<=?")?
            .num(1, time.saturating_sub(days * 86400))?
            .finish()?;
        let changed = self.db.changes() != 0;
        if changed {
            let _ = self.db.exec("PRAGMA incremental_vacuum(128)");
        }
        Ok(changed)
    }
    #[cfg(test)]
    pub(crate) fn add_at(&self, p: &Payload, time: i64) -> Result<()> {
        self.insert(p, false, time, false)
    }
    pub fn pin(&self, id: usize, pin: bool) -> Result<()> {
        self.db
            .sql("UPDATE clips SET pin=? WHERE id=?")?
            .num(1, pin as i64)?
            .num(2, id as i64)?
            .finish()
    }
    pub fn delete(&self, id: usize) -> Result<()> {
        self.db
            .sql("DELETE FROM clips WHERE id=?")?
            .num(1, id as i64)?
            .finish()?;
        let _ = self.db.exec("PRAGMA incremental_vacuum(128)");
        Ok(())
    }
    pub fn clear(&mut self) -> Result<()> {
        self.db.exec("DELETE FROM clips WHERE pin=0")?;
        let _ = self.db.exec("PRAGMA incremental_vacuum");
        let _ = self.db.exec("PRAGMA wal_checkpoint(TRUNCATE)");
        Ok(())
    }
    pub fn fetch(&self, id: usize) -> Result<Payload> {
        fetch(&self.db, id)
    }
    pub fn batch(&self, before: i64) -> Result<Batch> {
        let mut query = self
            .db
            .sql("SELECT id,kind,pin,title FROM clips WHERE id<? ORDER BY id DESC LIMIT ?")?
            .num(1, before)?
            .num(2, (PAGE_SIZE + 1) as i64)?;
        let mut items = Vec::with_capacity(PAGE_SIZE);
        while query.next()? {
            if items.len() == PAGE_SIZE {
                return Ok(Batch {
                    items,
                    more: true,
                    before,
                });
            }
            let title = String::from_utf8(dpapi(query.bytes(3)?, false)?)?;
            let kind = query.int(1) as u32;
            items.push(Summary {
                id: query.int(0) as usize,
                kind,
                pinned: query.int(2) != 0,
                glyph: glyph(kind, &title),
                title,
            });
        }
        Ok(Batch {
            items,
            more: false,
            before,
        })
    }
}
