use super::*;
use std::{ffi::c_void, process::Command};
use windows_sys::{Win32::UI::WindowsAndMessaging::*, core::w};

#[link(name = "user32")]
unsafe extern "system" {
    fn CreateWindowStationW(
        name: *const u16,
        flags: u32,
        access: u32,
        security: *const c_void,
    ) -> *mut c_void;
    fn SetProcessWindowStation(station: *mut c_void) -> i32;
    fn CreateDesktopW(
        name: *const u16,
        device: *const u16,
        mode: *const c_void,
        flags: u32,
        access: u32,
        security: *const c_void,
    ) -> *mut c_void;
    fn SetThreadDesktop(desktop: *mut c_void) -> i32;
}

#[test]
fn rich_roundtrip_in_private_clipboard() {
    if std::env::var_os("ORIX_TEST_PRIVATE_CLIPBOARD").is_none() {
        let result = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "clip::tests::rich_roundtrip_in_private_clipboard",
                "--nocapture",
            ])
            .env("ORIX_TEST_PRIVATE_CLIPBOARD", "1")
            .status()
            .unwrap();
        assert!(result.success());
        return;
    }
    // A different window station has its own clipboard. Never write before both
    // the station and its desktop have been selected in this child process.
    unsafe {
        let name = wide(&format!("ORIXClipboardTest{}", std::process::id()));
        let station = CreateWindowStationW(name.as_ptr(), 0, 0x37f, null());
        assert!(
            !station.is_null(),
            "create station: {}",
            std::io::Error::last_os_error()
        );
        assert_ne!(SetProcessWindowStation(station), 0, "select station");
        let desktop = CreateDesktopW(w!("ORIXTest"), null(), null(), 0, 0x01ff, null());
        assert!(
            !desktop.is_null(),
            "create desktop: {}",
            std::io::Error::last_os_error()
        );
        assert_ne!(SetThreadDesktop(desktop), 0, "select desktop");
        let owner = CreateWindowExW(
            0,
            w!("STATIC"),
            w!("ORIX test"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        let reader = CreateWindowExW(
            0,
            w!("STATIC"),
            w!("ORIX peer"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        assert!(!owner.is_null() && !reader.is_null());
        let html = html_fixture();
        let rtf = b"{\\rtf1\\ansi This is {\\b bold} and a table.}\0";
        let item = Payload {
            kind: TEXT,
            data: wide("This is bold and a table.")
                .into_iter()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>()
                .into(),
            rich: RichText {
                html: Some(Arc::from(html.as_bytes())),
                rtf: Some(Arc::from(&rtf[..])),
            },
        };
        let dir = std::env::temp_dir().join(format!("orix-rich-store-{}", std::process::id()));
        let path = dir.join("history.db");
        let mut store = crate::history::Store::open(&path).unwrap();
        store.add(&item).unwrap();
        let recovered = store.fetch(1).unwrap();
        assert_eq!(recovered.rich.html, item.rich.html);
        assert_eq!(recovered.rich.rtf, item.rich.rtf);
        drop(store);
        assert!(
            !std::fs::read(&path)
                .unwrap()
                .windows(rtf.len())
                .any(|window| window == rtf)
        );
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
        assert!(write(owner, &recovered, false));
        OWN.store(0, Ordering::Release);
        let observed = read(reader).expect("read rich text");
        assert_eq!(observed.data, item.data);
        assert!(
            observed
                .rich
                .html
                .as_ref()
                .unwrap()
                .starts_with(html.as_bytes())
        );
        assert!(observed.rich.rtf.as_ref().unwrap().starts_with(rtf));
        assert!(write(owner, &item, true));
        OWN.store(0, Ordering::Release);
        let observed = read(reader).expect("read plain text");
        assert_eq!(observed.data, item.data);
        assert!(observed.rich.html.is_none() && observed.rich.rtf.is_none());
    }
}

fn html_fixture() -> String {
    let prefix = "<html><body><!--StartFragment-->";
    let fragment = "<table><tr><td>This is <b>bold</b></td></tr></table>";
    let suffix = "<!--EndFragment--></body></html>";
    let header = |html, end, start_fragment, end_fragment| {
        format!(
            "Version:1.0\r\nStartHTML:{html:010}\r\nEndHTML:{end:010}\r\nStartFragment:{start_fragment:010}\r\nEndFragment:{end_fragment:010}\r\n"
        )
    };
    let start = header(0, 0, 0, 0).len();
    let frag_start = start + prefix.len();
    let frag_end = frag_start + fragment.len();
    format!(
        "{}{prefix}{fragment}{suffix}\0",
        header(start, frag_end + suffix.len(), frag_start, frag_end)
    )
}
