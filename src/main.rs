#![windows_subsystem = "windows"]
mod clip;
mod db;
mod history;
#[cfg(test)]
mod history_test;
mod native;
mod panel;
mod pins;
mod rich;
mod search;
mod settings;
mod thumb;
mod update;
use gpui_kit::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{borrow::Cow, sync::Arc};
type Sender = async_channel::Sender<Event>;
enum Navigation {
    Up,
    Down,
    Paste(bool),
    Search,
    Close,
}

enum Event {
    Batch(history::Batch),
    SearchResult(u64, Option<history::Batch>),
    Navigate(Navigation),
    Changed(usize, Option<bool>),
    Settings,
    ThemeChanged,
    Update(update::Check),
    Shortcut(Option<u16>),
    Thumb(usize, Arc<RenderImage>),
    Toggle(usize),
    Target(usize),
    Hide,
    Clear,
    Error(&'static str),
    LoadFailed,
    Quit,
}
struct Assets;
impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        macro_rules! lookup {($($id:literal),*)=>{match path{
            $($id=>Some(Cow::Borrowed(&include_bytes!(concat!("../assets/",$id,"_20_regular.svg"))[..]))),*,
            _=>None
        }}}
        Ok(lookup!(
            "pin",
            "pin_off",
            "delete",
            "dismiss",
            "more_horizontal",
            "clipboard",
            "clipboard_paste",
            "image",
            "video",
            "play",
            "document",
            "text_align_left",
            "settings",
            "arrow_sync",
            "keyboard",
            "search",
            "checkmark"
        ))
    }
    fn list(&self, _: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(vec![])
    }
}
const HEIGHT: f32 = 453.;
const WIDTH: f32 = HEIGHT * 0.618;
fn preview() -> bool {
    static PREVIEW: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *PREVIEW.get_or_init(|| std::env::args().any(|s| s == "--preview"))
}
fn interaction_test() -> bool {
    static RUN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *RUN.get_or_init(|| preview() && std::env::args().any(|s| s == "--interaction-test"))
}
fn main() {
    if !native::instance() {
        return;
    }
    gpui_kit::application().with_assets(Assets).run(|cx| {
        let (tx, rx) = async_channel::unbounded();
        let thumb_sender = tx.clone();
        native::start(tx);
        cx.set_global(gpui_kit::component::Theme::default());
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(100.), px(100.)),
                size(px(WIDTH), px(HEIGHT)),
            ))),
            titlebar: None,
            show: false,
            focus: false,
            kind: WindowKind::PopUp,
            is_resizable: false,
            is_movable: false,
            is_minimizable: false,
            inactive_frame_interval: None,
            ..Default::default()
        };
        cx.open_window(options, move |win, cx| {
            let RawWindowHandle::Win32(h) = HasWindowHandle::window_handle(win).unwrap().as_raw()
            else {
                unreachable!()
            };
            let hwnd = h.hwnd.get() as usize;
            native::prepare(hwnd);
            cx.new(move |cx| {
                cx.spawn(async move |view, cx| {
                    while let Ok(event) = rx.recv().await {
                        if matches!(event, Event::Quit) {
                            cx.update(|cx| cx.quit());
                            break;
                        }
                        if view
                            .update(cx, |v: &mut panel::Panel, cx| v.event(event, cx))
                            .is_err()
                        {
                            break;
                        }
                    }
                })
                .detach();
                panel::Panel::new(thumb_sender)
            })
        })
        .detach_and_log_err(cx);
    });
}
