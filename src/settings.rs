use std::{
    io,
    os::windows::ffi::OsStrExt,
    ptr::*,
    sync::atomic::{AtomicU32, Ordering::Relaxed},
};
use windows_sys::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
        System::Registry::*,
    },
    core::w,
};

pub const CTRL: u16 = 0x100;
pub const ALT: u16 = 0x200;
pub const SHIFT: u16 = 0x400;
pub const WIN: u16 = 0x800;
pub const WIN_V: u16 = WIN | b'V' as u16;
pub const DEFAULT_SHORTCUT: u16 = CTRL | ALT | b'V' as u16;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Retention {
    Off,
    Week,
    Month,
}
impl Retention {
    pub fn days(self) -> Option<i64> {
        match self {
            Self::Off => None,
            Self::Week => Some(7),
            Self::Month => Some(30),
        }
    }
}
pub fn retention() -> Retention {
    match (packed() >> 17) & 3 {
        1 => Retention::Week,
        2 => Retention::Month,
        _ => Retention::Off,
    }
}
#[derive(Clone, Copy)]
pub struct Settings {
    pub replace: bool,
    pub shortcut: u16,
    pub theme: Theme,
    pub thumbnails: bool,
    pub paste: bool,
    pub startup: bool,
    pub retention: Retention,
}
static VALUE: AtomicU32 =
    AtomicU32::new(DEFAULT_SHORTCUT as u32 | (1 << 12) | (1 << 15) | (1 << 16));
static PREVIEW_STARTUP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
const KEY: *const u16 = w!("Software\\ORIX");
const RUN: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NAME: *const u16 = w!("ORIX");

pub fn valid(shortcut: u16) -> bool {
    shortcut & (CTRL | ALT | WIN) != 0
        && shortcut != WIN_V
        && matches!(shortcut & 0xff, 0x20 | 0x2d | 0x30..=0x39 | 0x41..=0x5a | 0x70..=0x87)
}
pub fn shortcut_label(shortcut: u16) -> String {
    let mut parts = Vec::new();
    for (flag, name) in [(CTRL, "Ctrl"), (ALT, "Alt"), (SHIFT, "Shift"), (WIN, "Win")] {
        if shortcut & flag != 0 {
            parts.push(name.to_owned());
        }
    }
    let key = shortcut & 0xff;
    parts.push(match key {
        0x20 => "空格".into(),
        0x2d => "Insert".into(),
        0x70..=0x87 => format!("F{}", key - 0x6f),
        _ => char::from(key as u8).to_string(),
    });
    parts.join(" + ")
}
fn dword(key: *const u16, name: *const u16) -> Option<u32> {
    let mut value = 0u32;
    let mut size = 4;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut value as *mut u32).cast(),
            &mut size,
        )
    };
    (status == ERROR_SUCCESS && size == 4).then_some(value)
}
fn write_value(
    subkey: *const u16,
    name: *const u16,
    value: Option<(u32, &[u8])>,
) -> io::Result<()> {
    fn ok(code: u32) -> io::Result<()> {
        if code == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(code as i32))
        }
    }
    unsafe {
        let mut key = null_mut();
        ok(RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey,
            0,
            null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            null(),
            &mut key,
            null_mut(),
        ))?;
        let status = match value {
            Some((kind, bytes)) => {
                RegSetValueExW(key, name, 0, kind, bytes.as_ptr(), bytes.len() as u32)
            }
            None => match RegDeleteValueW(key, name) {
                ERROR_FILE_NOT_FOUND => ERROR_SUCCESS,
                code => code,
            },
        };
        RegCloseKey(key);
        ok(status)
    }
}
pub fn load() {
    if !crate::preview()
        && let Some(value) = dword(KEY, w!("Preferences"))
    {
        VALUE.store(value, Relaxed);
    }
}
pub fn packed() -> u32 {
    VALUE.load(Relaxed)
}

pub fn current() -> Settings {
    let value = packed();
    let shortcut = (value & 0xfff) as u16;
    Settings {
        replace: value & (1 << 12) != 0,
        shortcut: if valid(shortcut) {
            shortcut
        } else {
            DEFAULT_SHORTCUT
        },
        theme: match (value >> 13) & 3 {
            1 => Theme::Light,
            2 => Theme::Dark,
            _ => Theme::System,
        },
        thumbnails: value & (1 << 15) != 0,
        paste: value & (1 << 16) != 0,
        retention: retention(),
        startup: if crate::preview() {
            PREVIEW_STARTUP.load(Relaxed)
        } else {
            unsafe {
                RegGetValueW(
                    HKEY_CURRENT_USER,
                    RUN,
                    NAME,
                    RRF_RT_REG_SZ,
                    null_mut(),
                    null_mut(),
                    &mut 0,
                ) == ERROR_SUCCESS
            }
        },
    }
}
pub fn save(settings: Settings) -> io::Result<()> {
    let value = settings.shortcut as u32
        | ((settings.replace as u32) << 12)
        | ((settings.theme as u32) << 13)
        | ((settings.thumbnails as u32) << 15)
        | ((settings.paste as u32) << 16)
        | ((settings.retention as u32) << 17);
    if !crate::preview() {
        write_value(
            KEY,
            w!("Preferences"),
            Some((REG_DWORD, &value.to_le_bytes())),
        )?;
    }
    VALUE.store(value, Relaxed);
    Ok(())
}
pub fn set_startup(enabled: bool) -> io::Result<()> {
    if crate::preview() {
        PREVIEW_STARTUP.store(enabled, Relaxed);
        return Ok(());
    }
    if !enabled {
        return write_value(RUN, NAME, None);
    }
    let path = std::env::current_exe()?;
    let command: Vec<u16> = [b'"' as u16]
        .into_iter()
        .chain(path.as_os_str().encode_wide())
        .chain("\" --startup".encode_utf16())
        .chain([0])
        .collect();
    let bytes: Vec<u8> = command
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect();
    write_value(RUN, NAME, Some((REG_SZ, &bytes)))
}
pub fn dark(theme: Theme) -> bool {
    match theme {
        Theme::Dark => true,
        Theme::Light => false,
        Theme::System => {
            dword(
                w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
                w!("AppsUseLightTheme"),
            ) == Some(0)
        }
    }
}
