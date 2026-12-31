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
    };
    store.add(&p).unwrap();
    let entry = store.batch(i64::MAX).unwrap().items.remove(0);
    assert_eq!(entry.glyph, "image");
    assert_eq!(store.fetch(entry.id).unwrap().data, p.data);
    drop(store);
    std::fs::remove_file(path).unwrap();
}
