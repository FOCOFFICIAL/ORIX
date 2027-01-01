use crate::{clip::*, history::*};
use std::sync::Arc;
fn text(i: usize) -> Payload {
    let data: Vec<_> = wide(&format!("ORIX test record {i}"))
        .into_iter()
        .flat_map(u16::to_le_bytes)
        .collect();
    Payload {
        kind: TEXT,
        data: Arc::from(data),
        rich: Default::default(),
    }
}
#[test]
fn stress_and_reopen() {
    let dir = std::env::temp_dir().join(format!(
        "ORIX-storage-check-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let path = dir.join("stress.db");
    let mut db = Store::open(&path).unwrap();
    let start = std::time::Instant::now();
    let n = 1500;
    for i in 1..=n {
        db.add(&text(i)).unwrap();
        if i <= 85 {
            db.pin(i, true).unwrap();
        }
    }
    println!(
        "Stored {n} unique records and 85 pins in {:?}",
        start.elapsed()
    );
    drop(db);
    let bytes = std::fs::read(&path).unwrap();
    assert!(!bytes.windows(9).any(|s| s == b"ORIX test"));
    let mut db = Store::open(&path).unwrap();
    let mut page = db.batch(i64::MAX).unwrap();
    let mut seen = 0;
    let mut pages = 1;
    let mut pins = 0;
    loop {
        assert!(page.items.len() <= PAGE_SIZE);
        for item in &page.items {
            assert_eq!(item.id, n - seen);
            assert_eq!(item.title, format!("ORIX test record {}", item.id));
            pins += item.pinned as usize;
            seen += 1;
        }
        if !page.more {
            break;
        }
        page = db.batch(page.items.last().unwrap().id as i64).unwrap();
        pages += 1;
    }
    assert_eq!((seen, pins), (n, 85));
    assert_eq!(db.fetch(1).unwrap().data, text(1).data);
    println!(
        "Reopened {seen} records, {pins} pins, {} pages, oldest entry intact",
        pages
    );
    db.add(&text(1)).unwrap();
    let top = db.batch(i64::MAX).unwrap();
    assert!(top.items[0].pinned);
    assert_eq!(top.items[0].id, n + 1);
    assert!(db.fetch(1).is_err());
    db.pin(3, false).unwrap();
    db.delete(4).unwrap();
    db.clear().unwrap();
    let mut page = db.batch(i64::MAX).unwrap();
    let mut left = 0;
    loop {
        left += page.items.len();
        assert!(page.items.iter().all(|it| it.pinned));
        if !page.more {
            break;
        }
        page = db.batch(page.items.last().unwrap().id as i64).unwrap();
    }
    assert_eq!(left, 83);
    drop(db);
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
#[test]
fn regular_media() {
    let path = std::env::temp_dir().join(format!("orix-image-{}.db", std::process::id()));
    let mut store = Store::open(&path).unwrap();
    let p = Payload {
        kind: PNG,
        data: Arc::from(&include_bytes!("../assets/orix.png")[..]),
        rich: Default::default(),
    };
    store.add(&p).unwrap();
    let entry = store.batch(i64::MAX).unwrap().items.remove(0);
    assert_eq!(entry.glyph, "image");
    assert_eq!(store.fetch(entry.id).unwrap().data, p.data);
    drop(store);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn search_all_history_and_file_names() {
    use crate::search::{self, Kind, Request};
    use std::sync::atomic::AtomicU64;
    let dir = std::env::temp_dir().join(format!("orix-search-{}", std::process::id()));
    let path = dir.join("history.db");
    let mut db = Store::open(&path).unwrap();
    let text_bytes = |value: &str| {
        wide(value)
            .into_iter()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>()
    };
    let data = text_bytes(&format!("{} 你好 Needle-MixedCase", "前缀".repeat(300)));
    db.add(&Payload {
        kind: TEXT,
        data: data.into(),
        rich: Default::default(),
    })
    .unwrap();
    db.pin(1, true).unwrap();
    for i in 2..=1500 {
        db.add(&text(i)).unwrap();
    }
    let mut data = vec![0u8; 20];
    data[0] = 20;
    data[16] = 1;
    for path in [r"C:\Example\first.txt", r"C:\Example\预算 Second.xlsx"] {
        data.extend(text_bytes(path));
    }
    data.extend([0, 0]);
    db.add(&Payload {
        kind: FILES,
        data: data.into(),
        rich: Default::default(),
    })
    .unwrap();
    let active = AtomicU64::new(1);
    let run = |text: &str, kind, pinned, before| {
        search::find(
            &path,
            &Request {
                generation: 1,
                before,
                text: text.into(),
                kind,
                pinned,
            },
            &active,
        )
        .unwrap()
        .unwrap()
    };
    let start = std::time::Instant::now();
    let result = run("你好 needle-mixedcase", Kind::Text, false, i64::MAX);
    assert_eq!(
        result.items.iter().map(|it| it.id).collect::<Vec<_>>(),
        vec![1]
    );
    println!(
        "Full-text miss-through across 1500 encrypted rows: {:?}",
        start.elapsed()
    );
    assert_eq!(
        run("预算 SECOND.xlsx", Kind::File, false, i64::MAX).items[0].id,
        1501
    );
    assert!(run("预算", Kind::Text, false, i64::MAX).items.is_empty());
    assert_eq!(run("", Kind::All, true, i64::MAX).items[0].id, 1);
    let page = run("orix test", Kind::All, false, i64::MAX);
    let oldest = page.items.last().unwrap().id;
    assert!(page.more && page.items.len() == 24);
    assert!(
        run("orix test", Kind::All, false, oldest as i64)
            .items
            .iter()
            .all(|item| item.id < oldest)
    );
    drop(db);
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn migrate_existing_history_and_preserve_pins_on_cleanup() {
    use crate::{db::Db, pins::dpapi, settings::Retention};
    let dir = std::env::temp_dir().join(format!("orix-retention-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("history.db");
    let legacy = Db::open(&path, false).unwrap();
    legacy.exec("CREATE TABLE clips(id INTEGER PRIMARY KEY AUTOINCREMENT,kind INTEGER NOT NULL,tag BLOB UNIQUE NOT NULL,pin INTEGER NOT NULL,title BLOB NOT NULL,body BLOB NOT NULL)").unwrap();
    let mut raw = TEXT.to_le_bytes().to_vec();
    raw.extend_from_slice(&text(100).data);
    legacy
        .sql("INSERT INTO clips(kind,tag,pin,title,body) VALUES(13,?1,0,?2,?3)")
        .unwrap()
        .blob(1, b"distinct-old-tag")
        .unwrap()
        .blob(2, &dpapi(b"old title", true).unwrap())
        .unwrap()
        .blob(3, &dpapi(&raw, true).unwrap())
        .unwrap()
        .finish()
        .unwrap();
    drop(legacy);
    let db = Store::open(&path).unwrap();
    assert_eq!(db.fetch(1).unwrap().data, text(100).data);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let day = 86400;
    db.add_at(&text(2), now - 31 * day).unwrap();
    db.add_at(&text(3), now - 30 * day).unwrap();
    db.add_at(&text(4), now - 7 * day).unwrap();
    db.add_at(&text(5), now - 7 * day + 1).unwrap();
    db.pin(2, true).unwrap();
    assert!(!db.prune_at(Retention::Off, now).unwrap());
    assert!(db.prune_at(Retention::Month, now).unwrap());
    assert!(db.fetch(3).is_err());
    assert!(db.fetch(2).is_ok() && db.fetch(4).is_ok());
    assert!(db.prune_at(Retention::Week, now).unwrap());
    assert!(db.fetch(4).is_err());
    assert!(db.fetch(1).is_ok() && db.fetch(2).is_ok() && db.fetch(5).is_ok());
    drop(db);
    let db = Store::open(&path).unwrap();
    assert!(db.fetch(1).is_ok());
    drop(db);
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
