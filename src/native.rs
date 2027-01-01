use crate::{
    Event, Navigation, Sender,
    clip::{Job, wide},
    settings,
};
use std::{
    ptr::*,
    sync::{
        OnceLock,
        atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
        mpsc,
    },
    thread,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::{
        DataExchange::*,
        LibraryLoader::GetModuleHandleW,
        Threading::{AttachThreadInput, CreateMutexW, GetCurrentThreadId},
    },
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};
static TX: OnceLock<Sender> = OnceLock::new();
static JOBS: OnceLock<mpsc::Sender<Job>> = OnceLock::new();
static PANEL: AtomicUsize = AtomicUsize::new(0);
static HOST: AtomicUsize = AtomicUsize::new(0);
static V_DOWN: AtomicBool = AtomicBool::new(false);
static MOUSE: AtomicUsize = AtomicUsize::new(0);
const TRAY: u32 = WM_APP + 4;
const WATCH: u32 = WM_APP + 5;
const OUTSIDE: u32 = WM_APP + 6;
const SETTINGS: u32 = WM_APP + 7;
const SHORTCUT: u32 = WM_APP + 8;
const READY: u32 = WM_APP + 9;
const CAPTURE_HOOK: u32 = WM_APP + 10;
const RETENTION: u32 = WM_APP + 11;
const TEST_OPEN: u32 = WM_APP + 12;
static INPUT_OWNER: AtomicUsize = AtomicUsize::new(0);
static SEARCH_OWNER: AtomicUsize = AtomicUsize::new(0);
static NAV_HELD: AtomicUsize = AtomicUsize::new(0);
const TITLE: &str = "ORIX Clipboard";
static SETTINGS_VIEW: AtomicBool = AtomicBool::new(false);
static CAPTURING: AtomicBool = AtomicBool::new(false);
static EAT_KEY: AtomicUsize = AtomicUsize::new(0);
static HOTKEY_ID: AtomicUsize = AtomicUsize::new(0);
static KEYBOARD: AtomicUsize = AtomicUsize::new(0);
const CLASS: &str = "ORIX.Listener.1";
fn class_name() -> &'static str {
    if crate::preview() {
        "ORIX.Preview.11"
    } else {
        CLASS
    }
}
static DRAG: std::sync::Mutex<Option<(i32, i32)>> = std::sync::Mutex::new(None);
static MOVED: std::sync::Mutex<Option<(i32, i32)>> = std::sync::Mutex::new(None);
static SETTINGS_MOVED: std::sync::Mutex<Option<(i32, i32)>> = std::sync::Mutex::new(None);
pub fn start_drag() {
    unsafe {
        let mut r = RECT::default();
        let mut p = POINT::default();
        if GetWindowRect(panel(), &mut r) != 0 && GetCursorPos(&mut p) != 0 && held(VK_LBUTTON) {
            *DRAG.lock().unwrap() = Some((p.x - r.left, p.y - r.top));
        }
    }
}
fn drag_to(p: POINT) {
    let Some((dx, dy)) = *DRAG.lock().unwrap() else {
        return;
    };
    unsafe {
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        let mut r = RECT::default();
        if GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), &mut mi) == 0
            || GetWindowRect(panel(), &mut r) == 0
        {
            return;
        }
        let work = mi.rcWork;
        let x = (p.x - dx)
            .min(work.right - (r.right - r.left))
            .max(work.left);
        let y = (p.y - dy)
            .min(work.bottom - (r.bottom - r.top))
            .max(work.top);
        if SETTINGS_VIEW.load(Relaxed) {
            *SETTINGS_MOVED.lock().unwrap() = Some((x, y));
        } else {
            *MOVED.lock().unwrap() = Some((x, y));
        }
        SetWindowPos(
            panel(),
            null_mut(),
            x,
            y,
            0,
            0,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSIZE | SWP_ASYNCWINDOWPOS,
        );
    }
}
fn post(e: Event) {
    if let Some(tx) = TX.get() {
        let _ = tx.try_send(e);
    }
}
pub fn job(j: Job) {
    if let Some(tx) = JOBS.get() {
        let _ = tx.send(j);
    }
}
pub fn instance() -> bool {
    unsafe {
        let class = wide(class_name());
        let old = FindWindowW(class.as_ptr(), null());
        let first_release = !crate::preview()
            && !old.is_null()
            && (FindWindowW(class.as_ptr(), wide("ORIX Ready").as_ptr()) == old
                || FindWindowW(class.as_ptr(), wide("ORIX 1.1 Ready").as_ptr()) == old
                || FindWindowW(class.as_ptr(), wide("ORIX 1.2 Ready").as_ptr()) == old
                || FindWindowW(class.as_ptr(), wide("ORIX 1.2.1 Ready").as_ptr()) == old);
        if std::env::args().any(|a| a == "--quit") {
            if !old.is_null() && !first_release {
                PostMessageW(old, WM_CLOSE, 0, 0);
            }
            return false;
        }
        if first_release {
            // The old process is the only copy of the user's unpinned session.
            let choice = MessageBoxW(
                null_mut(),
                wide(
                    "正在运行旧版 ORIX。现在切换到 1.4 吗？\n如使用 1.0，请先固定需要保留的记录。",
                )
                .as_ptr(),
                wide("ORIX 1.4").as_ptr(),
                MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
            );
            if choice != IDYES {
                return false;
            }
            PostMessageW(old, WM_CLOSE, 0, 0);
        }
        let mutex = wide(if crate::preview() {
            "Local\\ORIX.Preview.11"
        } else {
            "Local\\ORIX.Clipboard.1"
        });
        for _ in 0..100 {
            let m = CreateMutexW(null(), 0, mutex.as_ptr());
            if m.is_null() {
                return false;
            }
            if GetLastError() != ERROR_ALREADY_EXISTS {
                return true;
            }
            CloseHandle(m);
            if !first_release {
                if !old.is_null() && !std::env::args().any(|a| a == "--startup") {
                    PostMessageW(old, TRAY, 0, WM_LBUTTONUP as isize);
                }
                return false;
            }
            thread::sleep(Duration::from_millis(30));
        }
        MessageBoxW(
            null_mut(),
            wide("旧版仍在退出，请稍后再试。").as_ptr(),
            wide("ORIX").as_ptr(),
            MB_ICONINFORMATION,
        );
        false
    }
}
fn held(key: u16) -> bool {
    unsafe { GetAsyncKeyState(key as i32) < 0 }
}
fn send(keys: &[(u16, bool)]) {
    let inputs: Vec<_> = keys
        .iter()
        .map(|&(vk, up)| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                    ..Default::default()
                },
            },
        })
        .collect();
    unsafe {
        SendInput(inputs.len() as _, inputs.as_ptr(), size_of::<INPUT>() as _);
    }
}
pub fn paste(target: usize) {
    if target == 0 {
        return;
    }
    for _ in 0..80 {
        if !held(VK_LWIN)
            && !held(VK_RWIN)
            && !held(VK_MENU)
            && !held(VK_SHIFT)
            && !held(VK_CONTROL)
        {
            if unsafe { GetForegroundWindow() as usize } == target {
                send(&[
                    (VK_CONTROL, false),
                    (VK_V, false),
                    (VK_V, true),
                    (VK_CONTROL, true),
                ]);
            }
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }
}
fn panel() -> HWND {
    PANEL.load(Relaxed) as HWND
}
fn host() -> HWND {
    HOST.load(Relaxed) as HWND
}
pub fn visible() -> bool {
    unsafe { IsWindowVisible(panel()) != 0 }
}
pub fn foreground_window() -> usize {
    unsafe { GetForegroundWindow() as usize }
}
pub fn navigation_target(target: usize) {
    INPUT_OWNER.store(target, Relaxed);
}
pub fn refresh_retention() {
    unsafe {
        PostMessageW(host(), RETENTION, 0, 0);
    }
}
unsafe fn foreground(h: HWND) -> bool {
    unsafe {
        if h.is_null() || IsWindow(h) == 0 {
            return false;
        }
        if SetForegroundWindow(h) != 0 {
            return true;
        }
        let current = GetCurrentThreadId();
        let other = GetWindowThreadProcessId(GetForegroundWindow(), null_mut());
        if other == 0 || other == current || AttachThreadInput(current, other, 1) == 0 {
            return false;
        }
        let result = SetForegroundWindow(h) != 0;
        AttachThreadInput(current, other, 0);
        result
    }
}
pub fn focus_search() -> bool {
    unsafe {
        let previous = GetForegroundWindow();
        if previous == panel() {
            return true;
        }
        if !foreground(panel()) {
            return false;
        }
        SEARCH_OWNER.store(previous as usize, Relaxed);
        SetFocus(panel());
        true
    }
}
pub fn restore_search_focus() {
    let previous = SEARCH_OWNER.swap(0, Relaxed) as HWND;
    unsafe {
        if !previous.is_null() && GetForegroundWindow() == panel() {
            let _ = foreground(previous);
        }
    }
}
fn navigate(key: u16, down: bool) -> bool {
    let bit = match key {
        VK_UP => 1,
        VK_DOWN => 2,
        VK_RETURN => 4,
        VK_ESCAPE => 8,
        0x46 => 16,
        _ => return false,
    };
    if !down {
        return NAV_HELD.fetch_and(!bit, Relaxed) & bit != 0;
    }
    if !visible() || SETTINGS_VIEW.load(Relaxed) {
        return false;
    }
    let focused = unsafe { GetForegroundWindow() as usize };
    if focused == 0 || focused != INPUT_OWNER.load(Relaxed) || focused == panel() as usize {
        return false;
    }
    let mods = modifiers();
    let action = match (key, mods) {
        (VK_UP, 0) => Navigation::Up,
        (VK_DOWN, 0) => Navigation::Down,
        (VK_RETURN, 0) => Navigation::Paste(false),
        (VK_RETURN, settings::CTRL) => Navigation::Paste(true),
        (VK_ESCAPE, 0) => Navigation::Close,
        (0x46, settings::CTRL) => Navigation::Search,
        _ => return false,
    };
    let previous = NAV_HELD.fetch_or(bit, Relaxed);
    if bit <= 2 || previous & bit == 0 {
        post(Event::Navigate(action));
    }
    true
}
fn modifiers() -> u16 {
    (if held(VK_CONTROL) { settings::CTRL } else { 0 })
        | (if held(VK_MENU) { settings::ALT } else { 0 })
        | (if held(VK_SHIFT) { settings::SHIFT } else { 0 })
        | (if held(VK_LWIN) || held(VK_RWIN) {
            settings::WIN
        } else {
            0
        })
}
fn register(h: HWND, value: u16) -> bool {
    let old = HOTKEY_ID.load(Relaxed);
    let next = if old == 1 { 2 } else { 1 };
    let mods = u32::from((value & settings::CTRL != 0) as u8) * MOD_CONTROL
        | u32::from((value & settings::ALT != 0) as u8) * MOD_ALT
        | u32::from((value & settings::SHIFT != 0) as u8) * MOD_SHIFT
        | u32::from((value & settings::WIN != 0) as u8) * MOD_WIN;
    unsafe {
        if RegisterHotKey(h, next as i32, mods | MOD_NOREPEAT, (value & 0xff) as u32) == 0 {
            return false;
        }
        if old != 0 {
            UnregisterHotKey(h, old as i32);
        }
    }
    HOTKEY_ID.store(next, Relaxed);
    true
}
pub fn shortcut(value: u16) -> bool {
    crate::preview() || unsafe { SendMessageW(host(), SHORTCUT, value as usize, 0) != 0 }
}
pub fn start_capture() {
    CAPTURING.store(true, Relaxed);
    if crate::preview() {
        unsafe {
            SendMessageW(host(), CAPTURE_HOOK, 1, 0);
        }
    }
}
pub fn cancel_capture() {
    CAPTURING.store(false, Relaxed);
}
unsafe extern "system" fn keyboard(code: i32, w: usize, l: isize) -> isize {
    unsafe {
        if code == HC_ACTION as i32 {
            let key = (*(l as *const KBDLLHOOKSTRUCT)).vkCode as u16;
            let down = matches!(w as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            if EAT_KEY.load(Relaxed) == key as usize {
                if !down {
                    EAT_KEY.store(0, Relaxed);
                }
                return 1;
            }
            if CAPTURING.load(Relaxed)
                && down
                && !matches!(key,0x10..=0x12|0x5b..=0x5c|0xa0..=0xa5|0xe8)
            {
                let mods = modifiers();
                EAT_KEY.store(key as usize, Relaxed);
                CAPTURING.store(false, Relaxed);
                if mods & settings::WIN != 0 {
                    send(&[(0xe8, false), (0xe8, true)]);
                }
                post(Event::Shortcut(if key == VK_ESCAPE {
                    None
                } else {
                    Some(mods | key)
                }));
                return 1;
            }
            if navigate(key, down) {
                return 1;
            }
            if !crate::preview() {
                if key == VK_V {
                    if !down && V_DOWN.swap(false, Relaxed) {
                        return 1;
                    }
                    if down && settings::packed() & (1 << 12) != 0 && modifiers() == settings::WIN {
                        if !V_DOWN.swap(true, Relaxed) {
                            send(&[(0xe8, false), (0xe8, true)]);
                            post(Event::Toggle(GetForegroundWindow() as usize));
                        }
                        return 1;
                    }
                }
                if key == VK_ESCAPE && down && visible() && GetForegroundWindow() != panel() {
                    post(Event::Hide);
                    return 1;
                }
            }
        }
        CallNextHookEx(null_mut(), code, w, l)
    }
}
unsafe extern "system" fn mouse(code: i32, w: usize, l: isize) -> isize {
    unsafe {
        if code == HC_ACTION as i32 {
            if w as u32 == WM_MOUSEMOVE {
                drag_to((*(l as *const MSLLHOOKSTRUCT)).pt);
            }
            if w as u32 == WM_LBUTTONUP {
                *DRAG.lock().unwrap() = None;
            }
        }
        if code == HC_ACTION as i32
            && matches!(
                w as u32,
                WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN
            )
        {
            let p = (*(l as *const MSLLHOOKSTRUCT)).pt;
            let mut r = RECT::default();
            GetWindowRect(panel(), &mut r);
            if p.x < r.left || p.x >= r.right || p.y < r.top || p.y >= r.bottom {
                PostMessageW(host(), OUTSIDE, p.x as usize, p.y as isize);
            }
        }
        CallNextHookEx(null_mut(), code, w, l)
    }
}
fn is_edit(p: POINT) -> bool {
    unsafe {
        let h = WindowFromPoint(p);
        let mut name = [0u16; 128];
        let len = GetClassNameW(h, name.as_mut_ptr(), 128).max(0) as usize;
        let class = String::from_utf16_lossy(&name[..len]).to_lowercase();
        let mut ci = CURSORINFO {
            cbSize: size_of::<CURSORINFO>() as _,
            ..Default::default()
        };
        class == "edit"
            || class.contains("richedit")
            || class.starts_with("windowsforms10.edit")
            || (GetCursorInfo(&mut ci) != 0 && ci.hCursor == LoadCursorW(null_mut(), IDC_IBEAM))
    }
}
pub fn start(tx: Sender) {
    settings::load();
    let _ = TX.set(tx.clone());
    thread::spawn(move || listen(tx));
}
pub fn prepare(hwnd: usize) {
    PANEL.store(hwnd, Relaxed);
    unsafe {
        let h = panel();
        SetWindowTextW(h, wide(TITLE).as_ptr());
        let s = GetWindowLongW(h, GWL_STYLE) as u32;
        SetWindowLongW(
            h,
            GWL_STYLE,
            ((s & !(WS_CAPTION | WS_THICKFRAME | WS_SYSMENU)) | WS_POPUP) as i32,
        );
        let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        SetWindowLongW(
            h,
            GWL_EXSTYLE,
            ((ex & !(WS_EX_APPWINDOW | WS_EX_WINDOWEDGE)) | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW)
                as i32,
        );
        SetWindowPos(
            h,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOMOVE | SWP_HIDEWINDOW,
        );
        let on: i32 = 1;
        DwmSetWindowAttribute(
            h,
            DWMWA_TRANSITIONS_FORCEDISABLED as _,
            (&on as *const i32).cast(),
            4,
        );
        let round: i32 = 2;
        DwmSetWindowAttribute(h, 33, (&round as *const i32).cast(), 4);
    }
    unsafe {
        let h = host();
        if !h.is_null() {
            PostMessageW(h, READY, 0, 0);
        }
    }
}
pub fn hide() {
    unsafe {
        *DRAG.lock().unwrap() = None;
        cancel_capture();
        restore_search_focus();
        INPUT_OWNER.store(0, Relaxed);
        ShowWindow(panel(), SW_HIDE);
        PostMessageW(host(), WATCH, 0, 0);
    }
}
pub fn show(settings_view: bool) {
    SETTINGS_VIEW.store(settings_view, Relaxed);
    unsafe {
        let h = panel();
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as _,
            ..Default::default()
        };
        let mut p = POINT::default();
        if !settings_view && GetGUIThreadInfo(0, &mut info) != 0 && !info.hwndCaret.is_null() {
            p.x = info.rcCaret.left;
            p.y = info.rcCaret.bottom;
            ClientToScreen(info.hwndCaret, &mut p);
        } else {
            GetCursorPos(&mut p);
        }
        let mon = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        GetMonitorInfoW(mon, &mut mi);
        let r = mi.rcWork;
        let (mut dpi, mut y_dpi) = (96, 96);
        GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dpi, &mut y_dpi);
        let scale = |v: i32| v * dpi as i32 / 96;
        let logical_height = if settings_view { 418. } else { crate::HEIGHT };
        let ratio = if settings_view { 360. / 418. } else { 0.618 };
        let height = (logical_height * dpi as f32 / 96.)
            .round()
            .min((r.bottom - r.top) as f32)
            .min((r.right - r.left) as f32 / ratio) as i32;
        let width = (height as f32 * ratio).round() as i32;
        let x = (p.x - scale(8)).min(r.right - width).max(r.left);
        let y = if p.y + height + scale(8) <= r.bottom {
            p.y + scale(8)
        } else {
            (p.y - height - scale(30)).max(r.top)
        };
        let saved = if settings_view {
            *SETTINGS_MOVED.lock().unwrap()
        } else {
            *MOVED.lock().unwrap()
        };
        let (x, y) = match saved {
            Some((x, y)) if MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONULL) == mon => (
                x.min(r.right - width).max(r.left),
                y.min(r.bottom - height).max(r.top),
            ),
            _ => (x, y),
        };
        static LAST_SIZE: AtomicUsize = AtomicUsize::new(0);
        let size_key = ((width as usize) << 32) | height as usize;
        if LAST_SIZE.swap(size_key, Relaxed) != size_key {
            let radius = scale(18);
            let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, radius, radius);
            if SetWindowRgn(h, region, 0) == 0 {
                DeleteObject(region);
            }
        }
        SetWindowPos(
            h,
            HWND_TOPMOST,
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        PostMessageW(host(), WATCH, 1, 0);
    }
}
fn tray(h: HWND, action: u32) {
    unsafe {
        let mut icon = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as _,
            hWnd: h,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: TRAY,
            hIcon: LoadIconW(GetModuleHandleW(null()), 1usize as _),
            ..Default::default()
        };
        let tip = wide("ORIX  ·  Win + V");
        icon.szTip[..tip.len()].copy_from_slice(&tip);
        Shell_NotifyIconW(action, &icon);
    }
}
unsafe extern "system" fn proc(h: HWND, msg: u32, w: usize, l: isize) -> isize {
    unsafe {
        match msg {
            WM_CLIPBOARDUPDATE => {
                SetTimer(h, 2, 18, None);
            }
            WATCH => {
                let old = MOUSE.swap(0, Relaxed);
                if old != 0 {
                    UnhookWindowsHookEx(old as _);
                }
                if w == 1 {
                    MOUSE.store(
                        SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), GetModuleHandleW(null()), 0)
                            as usize,
                        Relaxed,
                    );
                }
            }
            OUTSIDE => {
                if !SETTINGS_VIEW.load(Relaxed)
                    && is_edit(POINT {
                        x: w as i32,
                        y: l as i32,
                    })
                {
                    SetTimer(h, 1, 50, None);
                } else {
                    post(Event::Hide);
                }
            }
            RETENTION => {
                KillTimer(h, 3);
                if settings::retention().days().is_some() {
                    SetTimer(h, 3, 3600000, None);
                    job(Job::Prune);
                }
            }
            WM_TIMER if w == 3 => job(Job::Prune),
            WM_TIMER if w == 2 => {
                KillTimer(h, 2);
                job(Job::Read);
            }
            WM_TIMER => {
                KillTimer(h, 1);
                post(Event::Target(GetForegroundWindow() as usize));
            }
            TRAY => match l as u32 {
                WM_LBUTTONUP => post(Event::Toggle(0)),
                WM_RBUTTONUP => {
                    let mut pt = POINT::default();
                    GetCursorPos(&mut pt);
                    let menu = CreatePopupMenu();
                    AppendMenuW(menu, MF_STRING, 1, wide("打开剪贴板").as_ptr());
                    AppendMenuW(menu, MF_STRING, 5, wide("设置").as_ptr());
                    AppendMenuW(menu, MF_STRING, 2, wide("清除未固定项").as_ptr());
                    AppendMenuW(menu, MF_STRING, 4, wide("恢复跟随光标").as_ptr());
                    AppendMenuW(menu, MF_SEPARATOR, 0, null());
                    AppendMenuW(menu, MF_STRING, 3, wide("退出 ORIX").as_ptr());
                    SetForegroundWindow(h);
                    let id = TrackPopupMenu(
                        menu,
                        TPM_RETURNCMD | TPM_RIGHTBUTTON,
                        pt.x,
                        pt.y,
                        0,
                        h,
                        null(),
                    );
                    DestroyMenu(menu);
                    match id {
                        1 => post(Event::Toggle(0)),
                        5 => post(Event::Settings),
                        2 => {
                            if MessageBoxW(
                                h,
                                wide("清除全部未固定的历史记录？").as_ptr(),
                                wide("ORIX").as_ptr(),
                                MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
                            ) == IDYES
                            {
                                post(Event::Clear);
                            }
                        }
                        4 => {
                            *MOVED.lock().unwrap() = None;
                            *SETTINGS_MOVED.lock().unwrap() = None;
                            post(Event::Hide);
                        }
                        3 => {
                            PostMessageW(h, WM_CLOSE, 0, 0);
                        }
                        _ => {}
                    }
                }
                _ => {}
            },
            TEST_OPEN if crate::interaction_test() => post(Event::Toggle(w)),
            SETTINGS => post(Event::Settings),
            WM_SETTINGCHANGE => post(Event::ThemeChanged),
            READY => set_ready(h),
            SHORTCUT => return register(h, w as u16) as isize,
            CAPTURE_HOOK if crate::preview() => {
                if KEYBOARD.load(Relaxed) == 0 && w != 0 {
                    KEYBOARD.store(
                        SetWindowsHookExW(
                            WH_KEYBOARD_LL,
                            Some(keyboard),
                            GetModuleHandleW(null()),
                            0,
                        ) as usize,
                        Relaxed,
                    );
                }
            }
            WM_HOTKEY if w == HOTKEY_ID.load(Relaxed) && !CAPTURING.load(Relaxed) => {
                post(Event::Toggle(GetForegroundWindow() as usize))
            }
            WM_CLOSE => {
                DestroyWindow(h);
            }
            WM_DESTROY => {
                RemoveClipboardFormatListener(h);
                tray(h, NIM_DELETE);
                PostQuitMessage(0);
            }
            _ => return DefWindowProcW(h, msg, w, l),
        }
        0
    }
}
unsafe fn set_ready(h: HWND) {
    if !panel().is_null() {
        unsafe {
            SetWindowTextW(
                h,
                wide(if crate::preview() {
                    "ORIX Ready"
                } else {
                    "ORIX 1.4 Ready"
                })
                .as_ptr(),
            );
        }
    }
}
fn listen(tx: Sender) {
    unsafe {
        let class = wide(class_name());
        let ins = GetModuleHandleW(null());
        let wc = WNDCLASSW {
            hInstance: ins,
            lpszClassName: class.as_ptr(),
            lpfnWndProc: Some(proc),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let h = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.as_ptr(),
            null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            ins,
            null(),
        );
        HOST.store(h as _, Relaxed);
        let hook = if crate::preview() && !crate::interaction_test() {
            null_mut()
        } else {
            SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), ins, 0)
        };
        if h.is_null()
            || (!crate::preview() && (hook.is_null() || AddClipboardFormatListener(h) == 0))
        {
            MessageBoxW(
                null_mut(),
                wide("无法注册 Win+V 或剪贴板监听器").as_ptr(),
                wide("ORIX").as_ptr(),
                MB_ICONERROR,
            );
            post(Event::Quit);
            return;
        }
        let (jobs, rx) = mpsc::channel();
        let _ = JOBS.set(jobs);
        let owner = h as usize;
        let worker = thread::spawn(move || crate::clip::worker(owner, tx, rx));
        if !crate::preview() {
            tray(h, NIM_ADD);
            job(Job::InitialRead);
            if settings::retention().days().is_some() {
                SetTimer(h, 3, 3600000, None);
                job(Job::Prune);
            }
        }
        KEYBOARD.store(hook as usize, Relaxed);
        if !crate::preview() && !register(h, settings::current().shortcut) {
            post(Event::Error("快捷键被占用，请在设置中更改"));
        }
        set_ready(h);
        let taskbar = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message == taskbar && !crate::preview() {
                tray(h, NIM_ADD);
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let keyboard = KEYBOARD.swap(0, Relaxed);
        if keyboard != 0 {
            UnhookWindowsHookEx(keyboard as _);
        }
        let m = MOUSE.swap(0, Relaxed);
        if m != 0 {
            UnhookWindowsHookEx(m as _);
        }
        job(Job::Stop);
        let _ = worker.join();
        post(Event::Quit);
    }
}
