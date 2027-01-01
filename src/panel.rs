use crate::{
    Event, Navigation, Sender,
    clip::*,
    native,
    search::{self, Kind},
    settings::{self, Retention, Settings, Theme},
};
use gpui_kit::{
    base::input::{Input, InputEvent, InputState},
    component::{h_flex, label::Label, v_flex},
    prelude::*,
    *,
};
use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::Duration,
};
struct Item {
    row: crate::history::Summary,
    pending: Option<Arc<()>>,
    thumb: Option<Arc<RenderImage>>,
    tried: bool,
}
impl std::ops::Deref for Item {
    type Target = crate::history::Summary;
    fn deref(&self) -> &Self::Target {
        &self.row
    }
}
pub struct Panel {
    items: Vec<Item>,
    list: ListState,
    settings_scroll: ScrollHandle,
    more: bool,
    loading: Option<i64>,
    confirm: bool,
    selected: Option<usize>,
    pinned_only: bool,
    search_open: bool,
    search_kind: Kind,
    search_text: String,
    search_input: Option<(Entity<InputState>, Subscription)>,
    search_initialized: bool,
    search_queue: Option<mpsc::Sender<search::Request>>,
    search_generation: Arc<AtomicU64>,
    search_debounce: Option<Task<()>>,
    searching: bool,
    menu: Option<usize>,
    target: usize,
    settings_view: bool,
    prefs: Settings,
    dark: bool,
    capturing: bool,
    status: Option<&'static str>,
    update: Option<crate::update::Check>,
    checking_update: bool,
    thumbnail_queue: Option<mpsc::Sender<(usize, std::sync::Weak<()>)>>,
    thumbnail_sender: Sender,
    cached: VecDeque<usize>,
    error: Option<&'static str>,
}
#[derive(Clone, Copy)]
struct Palette {
    bg: u32,
    card: u32,
    line: u32,
    text: u32,
    sub: u32,
    accent: u32,
    hover: u32,
    danger: u32,
    tint: u32,
}
impl Palette {
    fn new(dark: bool) -> Self {
        if dark {
            Self {
                bg: 0x202329,
                card: 0x2a2e36,
                line: 0x414752,
                text: 0xf1f3f7,
                sub: 0xb6c1cd,
                accent: 0x88c6ff,
                hover: 0x333d4c,
                danger: 0xff999c,
                tint: 0x303c4d,
            }
        } else {
            Self {
                bg: 0xeff3f8,
                card: 0xffffff,
                line: 0xdce2ea,
                text: 0x202630,
                sub: 0x516275,
                accent: 0x095f9f,
                hover: 0xe8f1fa,
                danger: 0xa4262c,
                tint: 0xeef5fc,
            }
        }
    }
}
fn icon(name: &'static str, n: f32, color: u32) -> Svg {
    svg()
        .path(name)
        .text_color(rgb(color))
        .size(px(n))
        .flex_none()
}
fn button(id: impl Into<ElementId>, name: &'static str, p: Palette) -> Stateful<Div> {
    h_flex()
        .id(id)
        .size(px(29.))
        .justify_center()
        .rounded(px(5.))
        .cursor_pointer()
        .hover(move |s| s.bg(rgb(p.hover)))
        .child(icon(name, 17., p.sub))
}
impl Panel {
    pub fn new(thumbnail_sender: Sender) -> Self {
        let prefs = settings::current();
        Self {
            items: vec![],
            list: ListState::new(0, ListAlignment::Top, px(160.)),
            settings_scroll: ScrollHandle::new(),
            more: false,
            loading: None,
            confirm: false,
            selected: None,
            pinned_only: false,
            search_open: false,
            search_kind: Kind::All,
            search_text: String::new(),
            search_input: None,
            search_initialized: false,
            search_queue: None,
            search_generation: Arc::new(AtomicU64::new(0)),
            search_debounce: None,
            searching: false,
            menu: None,
            target: 0,
            settings_view: false,
            prefs,
            dark: settings::dark(prefs.theme),
            capturing: false,
            status: None,
            update: None,
            checking_update: false,
            thumbnail_queue: None,
            thumbnail_sender,
            cached: VecDeque::new(),
            error: None,
        }
    }
    fn release_thumbnails(&mut self, cx: &mut Context<Self>) {
        for item in &mut self.items {
            if let Some(pic) = item.thumb.take() {
                cx.drop_image(pic, None);
            }
            item.pending = None;
            item.tried = false;
        }
        self.cached.clear();
    }
    fn batch(&mut self, batch: crate::history::Batch, cx: &mut Context<Self>) {
        if batch.before == i64::MAX {
            self.release_thumbnails(cx);
            self.items.clear();
            self.list.reset(0);
            self.selected = None;
            self.menu = None;
        } else if self.loading != Some(batch.before) {
            return;
        }
        let old = self.items.len();
        self.items.extend(batch.items.into_iter().map(|row| Item {
            row,
            pending: None,
            thumb: None,
            tried: false,
        }));
        self.list.splice(old..old, self.items.len() - old);
        self.more = batch.more;
        self.loading = None;
    }
    fn filtered(&self) -> bool {
        self.pinned_only || self.search_kind != Kind::All || !self.search_text.trim().is_empty()
    }
    fn discard_matches(&mut self, cx: &mut Context<Self>) {
        self.release_thumbnails(cx);
        self.items.clear();
        self.list.reset(0);
        self.selected = None;
        self.loading = None;
        self.more = false;
        self.menu = None;
    }
    fn reset_browser(&mut self, cx: &mut Context<Self>) {
        self.search_generation.fetch_add(1, Ordering::Relaxed);
        self.search_debounce = None;
        self.searching = false;
        if self.filtered() {
            self.discard_matches(cx);
            native::job(Job::Batch(i64::MAX));
        }
        self.search_kind = Kind::All;
        self.pinned_only = false;
        self.search_text.clear();
        self.search_open = false;
        self.search_input = None;
        self.selected = None;
    }
    fn query(&mut self, before: i64) {
        let request = search::Request {
            generation: self.search_generation.load(Ordering::Relaxed),
            before,
            text: self.search_text.clone(),
            kind: self.search_kind,
            pinned: self.pinned_only,
        };
        let queue = self.search_queue.get_or_insert_with(|| {
            let (tx, rx) = mpsc::channel();
            let sender = self.thumbnail_sender.clone();
            let active = self.search_generation.clone();
            std::thread::spawn(move || search::run(rx, sender, active));
            tx
        });
        let _ = queue.send(request);
    }
    fn refresh_query(&mut self, debounce: bool, cx: &mut Context<Self>) {
        self.search_generation.fetch_add(1, Ordering::Relaxed);
        self.search_debounce = None;
        self.discard_matches(cx);
        self.error = None;
        self.searching = self.filtered();
        if !self.searching {
            native::job(Job::Batch(i64::MAX));
        } else if debounce {
            self.search_debounce = Some(cx.spawn(async move |weak, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(130))
                    .await;
                let _ = weak.update(cx, |panel, _| panel.query(i64::MAX));
            }));
        } else {
            self.query(i64::MAX);
        }
    }
    fn paste_item(&mut self, id: usize, plain: bool, cx: &mut Context<Self>) {
        let target = if self.prefs.paste { self.target } else { 0 };
        native::hide();
        self.reset_browser(cx);
        native::job(Job::Paste(id, target, plain));
    }
    fn navigate(&mut self, action: Navigation, cx: &mut Context<Self>) {
        if self.settings_view || !native::visible() {
            return;
        }
        match action {
            Navigation::Up | Navigation::Down => {
                let length = self.items.len();
                if length == 0 {
                    return;
                }
                let index = match self.selected {
                    None => 0,
                    Some(index) if matches!(action, Navigation::Down) => {
                        (index + 1).min(length - 1)
                    }
                    Some(index) => index.saturating_sub(1),
                };
                self.selected = Some(index);
                self.list.scroll_to_reveal_item(index);
                if index + 8 >= length {
                    self.load_more();
                }
            }
            Navigation::Paste(plain) => {
                if let Some(item) = self.items.get(self.selected.unwrap_or(0)) {
                    self.paste_item(item.id, plain, cx);
                }
            }
            Navigation::Search => {
                if native::focus_search() {
                    self.search_open = true;
                } else {
                    self.error = Some("无法聚焦搜索框，请点击搜索按钮");
                }
            }
            Navigation::Close => self.event(Event::Hide, cx),
        }
    }
    fn load_more(&mut self) {
        if self.more
            && self.loading.is_none()
            && let Some(last) = self.items.last()
        {
            let before = last.id as i64;
            self.loading = Some(before);
            if self.filtered() {
                self.query(before)
            } else {
                native::job(Job::Batch(before));
            }
        }
    }
    fn request_thumbnail(&mut self, index: usize) {
        let item = &mut self.items[index];
        if !self.prefs.thumbnails || item.tried || !matches!(item.glyph, "image" | "video") {
            return;
        }
        item.tried = true;
        let live = Arc::new(());
        let queue = self.thumbnail_queue.get_or_insert_with(|| {
            let (tx, rx) = mpsc::channel();
            let sender = self.thumbnail_sender.clone();
            std::thread::spawn(move || crate::thumb::run(rx, sender));
            tx
        });
        if queue.send((item.id, Arc::downgrade(&live))).is_ok() {
            item.pending = Some(live);
        }
    }
    pub fn event(&mut self, e: Event, cx: &mut Context<Self>) {
        match e {
            Event::Toggle(target) => {
                self.confirm = false;
                self.menu = None;
                if native::visible() && !self.settings_view {
                    self.event(Event::Hide, cx);
                    return;
                }
                self.settings_view = false;
                self.capturing = false;
                native::cancel_capture();
                self.target = target;
                self.selected = None;
                native::navigation_target(if target == 0 {
                    native::foreground_window()
                } else {
                    target
                });
                if self.items.len() > crate::history::PAGE_SIZE
                    || self.list.logical_scroll_top().item_ix > 0
                {
                    native::job(Job::Batch(i64::MAX));
                }
                self.list.scroll_to(ListOffset::default());
                self.dark = settings::dark(self.prefs.theme);
                native::show(false);
            }
            Event::Settings => {
                self.prefs = settings::current();
                self.dark = settings::dark(self.prefs.theme);
                native::restore_search_focus();
                self.reset_browser(cx);
                self.settings_view = true;
                self.settings_scroll.set_offset(point(px(0.), px(0.)));
                self.status = None;
                self.capturing = false;
                native::cancel_capture();
                native::show(true);
            }
            Event::Update(result) => {
                self.update = Some(result);
                self.checking_update = false;
            }
            Event::ThemeChanged => self.dark = settings::dark(self.prefs.theme),
            Event::Shortcut(value) => {
                if !self.capturing {
                    return;
                }
                self.capturing = false;
                if let Some(value) = value {
                    self.change_shortcut(value);
                }
            }
            Event::Hide => {
                native::hide();
                self.capturing = false;
                self.menu = None;
                self.error = None;
            }
            Event::Target(target) => {
                self.target = target;
                native::navigation_target(target);
            }
            Event::Navigate(action) => self.navigate(action, cx),
            Event::Clear => {
                self.confirm = false;
                native::job(Job::Clear);
            }
            Event::Batch(batch) => {
                if !self.filtered() {
                    self.batch(batch, cx);
                } else if batch.before == i64::MAX && native::visible() {
                    self.refresh_query(true, cx);
                }
            }
            Event::SearchResult(generation, batch) => {
                if generation != self.search_generation.load(Ordering::Relaxed) || !self.filtered()
                {
                    return;
                }
                self.searching = false;
                if let Some(batch) = batch {
                    self.batch(batch, cx);
                } else {
                    self.error = Some("搜索失败，请重试");
                    self.loading = None;
                }
            }
            Event::Changed(id, pin) => {
                if let Some(index) = self.items.iter().position(|item| item.id == id) {
                    if let Some(pin) = pin {
                        self.items[index].row.pinned = pin;
                    } else {
                        let item = self.items.remove(index);
                        if let Some(pic) = item.thumb {
                            cx.drop_image(pic, None);
                        }
                        self.cached.retain(|value| *value != id);
                        self.list.splice(index..index + 1, 0);
                        self.selected = self.selected.and_then(|i| {
                            if self.items.is_empty() {
                                None
                            } else {
                                Some((if i > index { i - 1 } else { i }).min(self.items.len() - 1))
                            }
                        });
                        if self.items.len() < 8 {
                            self.load_more();
                        }
                    }
                }
                self.menu = None;
                if self.pinned_only && pin.is_some() {
                    self.refresh_query(false, cx);
                }
            }
            Event::Thumb(id, pic) => {
                if let Some(item) = self
                    .items
                    .iter_mut()
                    .find(|item| item.id == id && item.pending.is_some())
                {
                    item.pending = None;
                    item.thumb = Some(pic);
                    self.cached.push_back(id);
                    if self.cached.len() > 32
                        && let Some(evict) = self.cached.pop_front()
                        && let Some(item) = self.items.iter_mut().find(|item| item.id == evict)
                    {
                        item.tried = false;
                        if let Some(pic) = item.thumb.take() {
                            cx.drop_image(pic, None);
                        }
                    }
                }
            }
            Event::LoadFailed => {
                self.loading = None;
                self.error = Some("无法读取更多记录");
            }
            Event::Error(message) => self.error = Some(message),
            Event::Quit => {}
        }
        cx.notify();
    }

    fn save_settings(&mut self, updated: Settings) -> bool {
        if settings::save(updated).is_err() {
            self.status = Some("设置保存失败");
            return false;
        }
        let retention_changed = self.prefs.retention != updated.retention;
        self.prefs = updated;
        if retention_changed {
            native::refresh_retention();
        }
        self.dark = settings::dark(updated.theme);
        self.status = None;
        true
    }
    fn change_shortcut(&mut self, value: u16) {
        if !settings::valid(value) {
            self.status = Some("请使用 Ctrl、Alt 或 Win 组合键");
            return;
        }
        if value == self.prefs.shortcut {
            return;
        }
        if !native::shortcut(value) {
            self.status = Some("快捷键已被其他程序或系统占用");
            return;
        }
        let old = self.prefs.shortcut;
        if !self.save_settings(Settings {
            shortcut: value,
            ..self.prefs
        }) {
            native::shortcut(old);
        }
    }
    fn row(&self, it: &Item, selected: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let id = it.id;
        let pin = it.pinned;
        let menu = self.menu == Some(id);
        let p = Palette::new(self.dark);
        let media = it.thumb.is_some();
        let tall = self.prefs.thumbnails && matches!(it.glyph, "image" | "video");
        let row = h_flex()
            .id(("row", id))
            .w_full()
            .flex_none()
            .gap(px(6.))
            .px(px(8.))
            .py(px(10.))
            .min_h(px(if tall { 112. } else { 64. }))
            .rounded(px(7.))
            .border_1()
            .border_color(rgb(if selected { p.accent } else { p.line }))
            .bg(rgb(if selected { p.tint } else { p.card }))
            .hover(move |s| s.bg(rgb(p.hover)))
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |v, _, _, cx| {
                    v.menu = if menu { None } else { Some(id) };
                    cx.notify();
                }),
            );
        if menu {
            return row
                .justify_between()
                .child(
                    h_flex().gap(px(8.)).children(
                        [
                            (
                                if pin { "pin_off" } else { "pin" },
                                if pin { "取消固定" } else { "固定" },
                                false,
                            ),
                            ("delete", "删除", true),
                        ]
                        .into_iter()
                        .map(|(sym, title, delete)| {
                            h_flex()
                                .id((sym, id))
                                .gap(px(6.))
                                .px(px(9.))
                                .h(px(34.))
                                .rounded(px(5.))
                                .hover(move |s| s.bg(rgb(p.hover)))
                                .text_color(rgb(if delete { p.danger } else { p.accent }))
                                .child(icon(sym, 17., if delete { p.danger } else { p.accent }))
                                .child(title)
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    native::job(if delete {
                                        Job::Delete(id)
                                    } else {
                                        Job::Pin(id, !pin)
                                    });
                                    v.menu = None;
                                    cx.notify();
                                }))
                        }),
                    ),
                )
                .child(
                    button(("back", id), "dismiss", p).on_click(cx.listener(|v, _, _, cx| {
                        v.menu = None;
                        cx.notify();
                    })),
                );
        }
        let mut body = h_flex().flex_1().min_w_0().gap(px(6.)).overflow_hidden();
        if let Some(pic) = &it.thumb {
            let dim = pic.size(0);
            let factor = ((if it.kind == FILES { 86.0f32 } else { 170.0f32 })
                / dim.width.0.max(1) as f32)
                .min(90.0 / dim.height.0.max(1) as f32);
            body = body.child(
                h_flex()
                    .justify_center()
                    .rounded(px(4.))
                    .overflow_hidden()
                    .flex_none()
                    .w(px(if it.kind == FILES { 86. } else { 170. }))
                    .h(px(90.))
                    .bg(rgb(p.tint))
                    .child(
                        img(pic.clone())
                            .w(px(dim.width.0 as f32 * factor))
                            .h(px(dim.height.0 as f32 * factor))
                            .object_fit(ObjectFit::Contain),
                    ),
            );
        } else {
            body = body.child(
                h_flex()
                    .justify_center()
                    .size(px(27.))
                    .flex_none()
                    .rounded(px(6.))
                    .bg(rgb(p.tint))
                    .text_color(rgb(p.accent))
                    .child(icon(it.glyph, 18., p.accent)),
            );
        }
        if !media || it.kind == FILES {
            body = body.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .line_clamp(3)
                    .line_height(px(20.))
                    .overflow_hidden()
                    .child(it.title.clone()),
            );
        }
        row.child(body)
            .when(pin, |s| {
                s.child(
                    div()
                        .text_color(rgb(p.accent))
                        .child(icon("pin", 16., p.accent)),
                )
            })
            .child(
                button(("options", id), "more_horizontal", p)
                    .text_color(rgb(p.sub))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        cx.stop_propagation();
                        v.menu = Some(id);
                        cx.notify();
                    })),
            )
            .on_click(cx.listener(move |v, _, _, cx| {
                if v.menu.take().is_some() {
                    cx.notify();
                    return;
                }
                if v.items.iter().any(|it| it.id == id) {
                    v.paste_item(id, false, cx);
                }
            }))
    }
}
impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::new(self.dark);
        if self.settings_view {
            return self.settings_card(p, cx).into_any_element();
        }
        if self.search_open && self.search_input.is_none() {
            if !self.search_initialized {
                gpui_kit::base::init(cx);
                self.search_initialized = true;
            }
            let input = cx.new(|cx| InputState::new(window, cx).placeholder("搜索历史"));
            let subscription = cx.subscribe_in(&input, window, |panel, input, event, _, cx| {
                if let InputEvent::Change = event {
                    let text: String = input.read(cx).value().chars().take(512).collect();
                    if text != panel.search_text {
                        panel.search_text = text;
                        panel.refresh_query(true, cx);
                        cx.notify();
                    }
                }
            });
            input.update(cx, |input, cx| input.focus(window, cx));
            self.search_input = Some((input, subscription));
        }
        let header = h_flex()
            .w_full()
            .flex_none()
            .h(px(49.))
            .gap(px(4.))
            .pl(px(4.))
            .child(
                h_flex()
                    .id("move")
                    .h_full()
                    .flex_1()
                    .gap(px(7.))
                    .cursor_move()
                    .on_mouse_down(MouseButton::Left, |_, _, _| native::start_drag())
                    .child(icon("clipboard", 20., p.accent))
                    .child(
                        Label::new("剪贴板")
                            .text_color(rgb(p.text))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(15.)),
                    ),
            )
            .when(
                !self.items.is_empty() && !self.filtered() && !self.search_open,
                |s| {
                    s.child(
                        h_flex()
                            .id("clear")
                            .cursor_pointer()
                            .rounded(px(5.))
                            .hover(|s| s.bg(rgba(0x72869a22)))
                            .px(px(5.))
                            .h(px(28.))
                            .text_size(px(12.))
                            .text_color(rgb(if self.confirm { p.danger } else { p.accent }))
                            .child(if self.confirm {
                                "确认清除"
                            } else {
                                "清除未固定项"
                            })
                            .on_click(cx.listener(|v, _, _, cx| {
                                if v.confirm {
                                    v.event(Event::Clear, cx)
                                } else {
                                    v.confirm = true;
                                    cx.notify();
                                }
                            })),
                    )
                },
            )
            .child(
                button("search", "search", p)
                    .aria_label("搜索历史")
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.navigate(Navigation::Search, cx);
                        cx.notify();
                    })),
            )
            .child(
                button("pinned-only", "pin", p)
                    .aria_label("固定项")
                    .when(self.pinned_only, |b| {
                        b.bg(rgb(p.tint)).border_1().border_color(rgb(p.accent))
                    })
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.pinned_only = !v.pinned_only;
                        v.refresh_query(false, cx);
                        cx.notify();
                    })),
            )
            .child(
                button("close", "dismiss", p)
                    .on_click(cx.listener(|v, _, _, cx| v.event(Event::Hide, cx))),
            );
        let view = cx.weak_entity();
        self.list.set_scroll_handler(move |event, _, cx| {
            if event.visible_range.end + 8 >= event.count {
                let _ = view.update(cx, |panel, _| panel.load_more());
            }
        });
        let content = if self.items.is_empty() {
            v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap(px(13.))
                .text_color(rgb(p.sub))
                .child(icon("clipboard_paste", 42., p.sub))
                .child(if self.searching {
                    "正在搜索…"
                } else if self.filtered() {
                    "没有匹配记录"
                } else {
                    "暂无记录"
                })
                .into_any_element()
        } else {
            let view = cx.entity();
            list(self.list.clone(), move |index, _, cx| {
                view.update(cx, |panel, cx| {
                    panel.request_thumbnail(index);
                    div()
                        .pb(px(7.))
                        .child(panel.row(&panel.items[index], panel.selected == Some(index), cx))
                        .into_any_element()
                })
            })
            .flex_1()
            .min_h_0()
            .w_full()
            .into_any_element()
        };
        v_flex()
            .id("clipboard-root")
            .capture_key_down(cx.listener(|panel, event: &KeyDownEvent, _, cx| {
                if !panel.search_open
                    || panel
                        .search_input
                        .as_ref()
                        .is_some_and(|(input, _)| input.read(cx).is_composing())
                {
                    return;
                }
                let modifiers = event.keystroke.modifiers;
                if modifiers.alt || modifiers.platform || modifiers.shift {
                    return;
                }
                let action = match (event.keystroke.key.as_str(), modifiers.control) {
                    ("up", false) => Navigation::Up,
                    ("down", false) => Navigation::Down,
                    ("enter", plain) => Navigation::Paste(plain),
                    ("escape", false) => Navigation::Close,
                    _ => return,
                };
                cx.stop_propagation();
                panel.navigate(action, cx);
                cx.notify();
            }))
            .size_full()
            .rounded(px(9.))
            .border_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.bg))
            .px(px(9.))
            .pb(px(12.))
            .font_family("Microsoft YaHei UI")
            .text_color(rgb(p.text))
            .text_size(px(14.))
            .child(header)
            .when_some(self.search_input.as_ref(), |root, (input, _)| {
                root.child(self.search_controls(input, p, cx))
            })
            .when_some(self.error, |s, m| {
                s.child(div().text_color(rgb(p.danger)).child(m))
            })
            .child(content)
            .into_any_element()
    }
}

fn setting_row(label: &'static str, control: impl IntoElement) -> Div {
    h_flex()
        .min_h(px(40.))
        .gap(px(8.))
        .justify_between()
        .child(label)
        .child(control)
}
fn toggle(id: &'static str, checked: bool, p: Palette) -> Stateful<Div> {
    h_flex()
        .id(id)
        .cursor_pointer()
        .w(px(39.))
        .h(px(21.))
        .px(px(3.))
        .rounded_full()
        .border_1()
        .border_color(rgb(if checked { p.accent } else { p.sub }))
        .bg(rgb(if checked { p.accent } else { p.card }))
        .when(checked, |s| s.justify_end())
        .child(
            div()
                .size(px(13.))
                .rounded_full()
                .bg(rgb(if checked { p.bg } else { p.sub })),
        )
}
impl Panel {
    fn search_controls(
        &self,
        input: &Entity<InputState>,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let filters = [
            (Kind::All, "全部"),
            (Kind::Text, "文本"),
            (Kind::Image, "图片"),
            (Kind::File, "文件"),
        ];
        v_flex()
            .flex_none()
            .gap(px(5.))
            .pb(px(8.))
            .child(
                h_flex()
                    .id("search-editor")
                    .on_mouse_down(MouseButton::Left, |_, _, _| {
                        native::focus_search();
                    })
                    .w_full()
                    .h(px(32.))
                    .px(px(7.))
                    .gap(px(5.))
                    .rounded(px(6.))
                    .bg(rgb(p.card))
                    .border_1()
                    .border_color(rgb(p.accent))
                    .text_color(rgb(p.text))
                    .child(icon("search", 16., p.accent))
                    .child(div().flex_1().min_w_0().child(Input::new(input))),
            )
            .child(
                h_flex()
                    .gap(px(4.))
                    .children(filters.into_iter().map(|(kind, label)| {
                        div()
                            .id(label)
                            .px(px(8.))
                            .py(px(4.))
                            .text_size(px(12.))
                            .rounded(px(5.))
                            .cursor_pointer()
                            .bg(rgb(if self.search_kind == kind {
                                p.tint
                            } else {
                                p.bg
                            }))
                            .text_color(rgb(if self.search_kind == kind {
                                p.accent
                            } else {
                                p.sub
                            }))
                            .on_click(cx.listener(move |panel, _, _, cx| {
                                panel.search_kind = kind;
                                panel.refresh_query(false, cx);
                                cx.notify();
                            }))
                            .child(label)
                    })),
            )
    }
    fn settings_card(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let title = h_flex()
            .h(px(46.))
            .w_full()
            .flex_none()
            .gap(px(8.))
            .child(
                h_flex()
                    .id("settings-move")
                    .h_full()
                    .flex_1()
                    .gap(px(8.))
                    .cursor_move()
                    .on_mouse_down(MouseButton::Left, |_, _, _| native::start_drag())
                    .child(icon("settings", 20., p.accent))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(17.))
                            .child("设置"),
                    ),
            )
            .child(
                button("settings-close", "dismiss", p)
                    .on_click(cx.listener(|v, _, _, cx| v.event(Event::Hide, cx))),
            );
        let replace =
            toggle("replace", self.prefs.replace, p).on_click(cx.listener(|v, _, _, cx| {
                v.save_settings(Settings {
                    replace: !v.prefs.replace,
                    ..v.prefs
                });
                cx.notify();
            }));
        let startup =
            toggle("startup", self.prefs.startup, p).on_click(cx.listener(|v, _, _, cx| {
                let enabled = !v.prefs.startup;
                match settings::set_startup(enabled) {
                    Ok(()) => {
                        v.prefs.startup = enabled;
                        v.status = None;
                    }
                    Err(_) => v.status = Some("开机自启动设置失败"),
                }
                cx.notify();
            }));
        let shortcut = h_flex()
            .id("shortcut")
            .cursor_pointer()
            .gap(px(5.))
            .rounded(px(5.))
            .px(px(8.))
            .h(px(29.))
            .bg(rgb(p.tint))
            .text_color(rgb(p.accent))
            .text_size(px(12.))
            .hover(move |s| s.bg(rgb(p.hover)))
            .child(icon("keyboard", 16., p.accent))
            .child(if self.capturing {
                "按下组合键…".to_owned()
            } else {
                settings::shortcut_label(self.prefs.shortcut)
            })
            .on_click(cx.listener(|v, _, _, cx| {
                v.status = None;
                v.capturing = !v.capturing;
                if v.capturing {
                    native::start_capture();
                } else {
                    native::cancel_capture();
                }
                cx.notify();
            }));
        let theme = h_flex().gap(px(3.)).children(
            [
                (Theme::Light, "亮色"),
                (Theme::Dark, "暗色"),
                (Theme::System, "跟随系统"),
            ]
            .into_iter()
            .map(|(theme, label)| {
                let selected = self.prefs.theme == theme;
                div()
                    .id(label)
                    .cursor_pointer()
                    .rounded(px(5.))
                    .px(px(7.))
                    .py(px(5.))
                    .text_size(px(12.))
                    .bg(rgb(if selected { p.tint } else { p.card }))
                    .text_color(rgb(if selected { p.accent } else { p.sub }))
                    .hover(move |s| s.bg(rgb(p.hover)))
                    .child(label)
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.save_settings(Settings { theme, ..v.prefs });
                        cx.notify();
                    }))
            }),
        );
        let thumbnails =
            toggle("thumbnails", self.prefs.thumbnails, p).on_click(cx.listener(|v, _, _, cx| {
                if v.save_settings(Settings {
                    thumbnails: !v.prefs.thumbnails,
                    ..v.prefs
                }) {
                    v.release_thumbnails(cx);
                }
                cx.notify();
            }));
        let paste = toggle("paste", self.prefs.paste, p).on_click(cx.listener(|v, _, _, cx| {
            v.save_settings(Settings {
                paste: !v.prefs.paste,
                ..v.prefs
            });
            cx.notify();
        }));
        let updates = h_flex()
            .id("updates")
            .cursor_pointer()
            .gap(px(5.))
            .rounded(px(5.))
            .px(px(8.))
            .h(px(30.))
            .text_color(rgb(p.accent))
            .hover(move |s| s.bg(rgb(p.hover)))
            .child(icon("arrow_sync", 16., p.accent))
            .child(if self.checking_update {
                "检查中…"
            } else if matches!(self.update, Some(crate::update::Check::Available(..))) {
                "查看更新"
            } else {
                "检查更新"
            })
            .on_click(cx.listener(|v, _, _, cx| {
                if v.checking_update {
                    return;
                }
                if let Some(crate::update::Check::Available(_, url)) = &v.update {
                    cx.open_url(url);
                    return;
                }
                v.status = None;
                v.update = None;
                v.checking_update = true;
                let tx = v.thumbnail_sender.clone();
                std::thread::spawn(move || {
                    let _ = tx.try_send(Event::Update(crate::update::check()));
                });
                cx.notify();
            }));
        let update_message = self.update.as_ref().map(|result| match result {
            crate::update::Check::Available(version, _) => format!("可用更新 v{version}"),
            crate::update::Check::Current => "当前已是最新版本".into(),
            crate::update::Check::Missing => "暂无可下载的稳定版".into(),
            crate::update::Check::Limited => "GitHub 暂时限制请求，请稍后再试".into(),
            crate::update::Check::Failed => "检查失败，请检查网络后重试".into(),
        });
        let retention = h_flex().gap(px(3.)).children(
            [
                (Retention::Off, "关闭"),
                (Retention::Week, "7 天"),
                (Retention::Month, "30 天"),
            ]
            .into_iter()
            .map(|(retention, label)| {
                let selected = self.prefs.retention == retention;
                div()
                    .id(label)
                    .px(px(7.))
                    .py(px(5.))
                    .text_size(px(12.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .bg(rgb(if selected { p.tint } else { p.card }))
                    .text_color(rgb(if selected { p.accent } else { p.sub }))
                    .hover(move |s| s.bg(rgb(p.hover)))
                    .on_click(cx.listener(move |panel, _, _, cx| {
                        panel.save_settings(Settings {
                            retention,
                            ..panel.prefs
                        });
                        cx.notify();
                    }))
                    .child(label)
            }),
        );
        let controls = v_flex()
            .flex_none()
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.card))
            .px(px(10.))
            .child(setting_row("接管系统 Win + V", replace))
            .child(setting_row("ORIX 快捷键", shortcut))
            .child(setting_row("开机自启动", startup))
            .child(setting_row("主题", theme))
            .child(setting_row("媒体缩略图", thumbnails))
            .child(setting_row("点选后直接粘贴", paste))
            .child(setting_row("清理未固定历史", retention));
        v_flex()
            .size_full()
            .px(px(13.))
            .pb(px(12.))
            .bg(rgb(p.bg))
            .border_1()
            .border_color(rgb(p.line))
            .rounded(px(9.))
            .font_family("Microsoft YaHei UI")
            .text_color(rgb(p.text))
            .text_size(px(14.))
            .child(title)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        v_flex()
                            .id("settings-scroll")
                            .overflow_y_scroll()
                            .track_scroll(&self.settings_scroll)
                            .size_full()
                            .min_h_0()
                            .gap(px(8.))
                            .child(controls)
                            .child(
                                h_flex()
                                    .flex_none()
                                    .min_h(px(44.))
                                    .justify_between()
                                    .px(px(10.))
                                    .rounded(px(8.))
                                    .border_1()
                                    .border_color(rgb(p.line))
                                    .bg(rgb(p.card))
                                    .child(
                                        div()
                                            .text_color(rgb(p.sub))
                                            .child(concat!("ORIX ", env!("CARGO_PKG_VERSION"))),
                                    )
                                    .child(updates),
                            )
                            .when_some(
                                self.status
                                    .or(self.error)
                                    .map(str::to_owned)
                                    .or(update_message),
                                |s, message| {
                                    s.child(
                                        div()
                                            .text_size(px(12.))
                                            .text_color(rgb(p.sub))
                                            .child(message),
                                    )
                                },
                            ),
                    )
                    .child(
                        gpui_kit::component::scroll::Scrollbar::vertical(&self.settings_scroll)
                            .mode(gpui_kit::component::scroll::ScrollbarMode::Always)
                            .styles(|styles| styles.thumb(|thumb| thumb.bg(rgb(p.sub)))),
                    ),
            )
    }
}
