//! The AI panel's header and its model picker
//! (`docs/tasks/ai-panel-provider-picker.md`, owner 2026-12-20).
//!
//! - The header is the top of the panel's sheet (the owner's pick, 2026-12-30):
//!   the chats on the left, the name in the middle, New Chat and more on the
//!   right. It holds the chat: a history button (the recent chats in a
//!   popover, newest first, searchable past 10 by their titles and what was
//!   said in them (`chat_search`), the current one highlighted),
//!   the chat's title (a double-click renames it where it is), New Chat,
//!   and ⋯ with the chat's menu (`sidebar::chat_menu`), which a right-click
//!   on the title or on a row of the history opens too. The chat is
//!   app-wide, so every window's header is the same.
//! - In the flat layout it's in the title row, over the panel (`flat`).
//! - The panel's show/hide button (`door`) isn't in it: it's always in the
//!   title row's right group, above the right panel (owner, 2026-12-27).
//! - The name is in the middle of the sheet and grows to both sides; once
//!   it's at New Chat it grows to the left only, and is cut when it's at the
//!   chats too (the owner, 2026-12-30). Live's sign counts with it; what doesn't fit beside it
//!   isn't drawn (`fit`).
//! - The model picker is a chip in the composer, beside Send: Claude Code,
//!   or one of the models Ollama has installed (`GET /api/tags`, asked in
//!   the background, never on the main thread).

use crate::app::Workspace;
use crate::app::Provider;
use crate::design::menu::{EDGE, MenuItem, MenuSeparator, Popover};
use crate::design::text_field::{TextField, TextFieldEvent};
use crate::design::tooltip::Tipped;
use crate::design::{Pointer, color, icon, shape};
use crate::persistence::ChatSummary;
use crate::sidebar::RowKey;
use gpui::prelude::FluentBuilder;
use gpui::FocusHandle;
use gpui::*;

/// Past this many chats, the history popover has a search field.
pub const SEARCH_PAST: usize = 10;
/// How long the picker waits for Ollama's list.
pub const TAGS_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);
/// The title of a chat with none yet.
pub const NEW_CHAT: &str = "New chat";
/// The header's New Chat button: the compose icon (a square with a pen,
/// as in Messages), since the tab row's + is a new note. The iPhone's chat
/// uses the same icon.
pub const NEW_CHAT_ICON: &str = "square-pen";
/// Its tooltip and VoiceOver label; the key bound to `NewChat` is beside it.
pub const NEW_CHAT_LABEL: &str = "New Chat";
/// The AI panel's own button (`door`): the app's own snail. It also
/// moves while the AI thinks (`thinking_mark`); here it's still.
pub const AI_ICON: &str = "snail";
/// The disabled line when Ollama doesn't answer.
pub const OLLAMA_DOWN: &str = "Ollama isn\u{2019}t running";

/// The header's and the picker's state, per window.
pub struct HeaderState {
    /// The history popover, open at this point.
    pub history: Option<Point<Pixels>>,
    pub history_field: Entity<TextField>,
    /// Where its list is scrolled to.
    history_scroll: ScrollHandle,
    /// What was said in the chats, searched.
    pub(crate) search: crate::chat_search::ChatSearch,
    /// Where the keys were as the history opened (its search field takes them).
    pub history_back: Option<FocusHandle>,
    /// The model picker, open at this point (it opens upwards).
    pub models_menu: Option<Point<Pixels>>,
    /// What the chat used, open at this point (`chat_usage`).
    pub usage_menu: Option<Point<Pixels>>,
    /// Ollama's models, as last asked; `None` while asking.
    pub models: Option<Result<Vec<crate::settings::OllamaModel>, String>>,
    models_task: Option<Task<()>>,
    /// The AI on this Mac's models, as last asked; `None` while asking.
    pub local_models: Option<Result<Vec<String>, String>>,
    local_task: Option<Task<()>>,
    /// OpenRouter has a key, as last read (`openrouter_settings::used`).
    pub(crate) openrouter_used: bool,
    /// Looking for Claude Code by the login shell, for the menu.
    claude_task: Option<Task<()>>,
    /// The chat's rename is in the header (not in the sidebar's row).
    pub renaming_here: bool,
    /// The first screen's, while no AI is chosen.
    pub first: crate::ai_first::First,
    /// The Ollama model chosen (or the AI on this Mac's), as the chip shows it.
    pub model: String,
    /// The AI on this Mac's address, as last read: the state line names
    /// the program by it.
    pub local_host: String,
    /// The sheet's width, as last drawn.
    room: std::rc::Rc<std::cell::Cell<Option<f32>>>,
    /// Where its title was last drawn.
    title_at: crate::tree_drag::Area,
}

const ROW: f32 = 44.;
const PAD: f32 = 12.;
const GAP: f32 = 4.;
const BTN: f32 = 28.;
/// The two buttons on the right.
const SIDE: f32 = 2. * BTN + GAP;
/// Between the name and the buttons, at least.
const CLEAR: f32 = 8.;
/// Room for a few letters of the title; with less, there's no title.
const TITLE_MIN: f32 = 40.;
/// The narrowest it is in the flat layout's title row: its buttons.
pub(crate) const LEAST: f32 = 2. * PAD + BTN + 2. * CLEAR + SIDE;

/// The title row's four buttons with the room round them.
const FOUR: f32 = 4. * BTN + 3. * 4. + 8.;

/// The room between the buttons of a sheet `room` wide.
fn middle(room: f32) -> f32 {
    room - 2. * (PAD + CLEAR) - BTN - SIDE
}

/// Whether the title fits in a sheet `room` wide.
pub fn fit(room: f32) -> bool {
    middle(room) >= TITLE_MIN
}

/// Whether `title` is wider than its place, as that was last drawn.
fn name_cut(title: &str, ws: &Workspace, cx: &App) -> bool {
    let Some(at) = ws.ai_header.title_at.get() else { return false };
    let font = Font { weight: FontWeight::MEDIUM, ..font(".SystemUIFont") };
    let (sys, size) = (cx.text_system(), px(shape::ui_text()));
    let id = sys.resolve_font(&font);
    let w: Pixels = title.chars().filter_map(|c| sys.advance(id, size, c).ok()).map(|a| a.width).sum();
    // (Its place is as wide as its words, to the pixel.)
    w > at.size.width + px(1.)
}

fn room(ws: &Workspace) -> f32 {
    ws.ai_header.room.get().unwrap_or_else(|| ws.agent_width_in())
}

impl HeaderState {
    pub fn new(cx: &mut Context<Workspace>) -> Self {
        let field = cx.new(|cx| TextField::new(cx).placeholder("Search chats"));
        cx.subscribe(&field, |ws, _, ev: &TextFieldEvent, cx| match ev {
            TextFieldEvent::Cancel => {
                ws.ai_header.history = None;
                cx.notify();
            }
            _ => ws.search_chats(cx),
        })
        .detach();
        HeaderState { history: None, history_field: field, history_scroll: ScrollHandle::new(), search: Default::default(), history_back: None, models_menu: None, usage_menu: None, models: None, models_task: None, local_models: None, local_task: None, first: Default::default(), openrouter_used: false, claude_task: None,
            renaming_here: false, model: crate::settings::ollama_target().1, local_host: String::new(), room: Default::default(), title_at: Default::default() }
    }
}

/// The chat's title in the header, each as `shown`.
pub fn title_of(chats: &[ChatSummary], current: Option<i64>, shown: impl Fn(&ChatSummary) -> String) -> String {
    current
        .and_then(|id| chats.iter().find(|c| c.id == id))
        .filter(|c| !c.title.trim().is_empty())
        .map_or_else(|| NEW_CHAT.to_string(), shown)
}

/// The chats in the history, newest first, those matching every word of
/// `query` (case ignored) in the title saved, or in the one `shown`.
pub fn history(chats: &[ChatSummary], query: &str, shown: impl Fn(&ChatSummary) -> String) -> Vec<ChatSummary> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let mut out: Vec<ChatSummary> = chats
        .iter()
        .filter(|c| {
            let has = |t: &str| {
                let t = t.to_lowercase();
                words.iter().all(|w| t.contains(w.as_str()))
            };
            has(&c.title) || has(&shown(c))
        })
        .cloned()
        .collect();
    out.sort_by(|a, b| b.updated.cmp(&a.updated).then(b.id.cmp(&a.id)));
    out
}

/// When a chat was last written: "Today 14:32", "Yesterday 09:05", or
/// "18 Dec" ("18 Dec 2025" in another year), in local time.
pub fn when(t: i64, now: i64) -> String {
    let local = |t: i64| t + crate::sidebar::utc_offset(t);
    let (lt, ln) = (local(t), local(now));
    let (day, today) = (lt.div_euclid(86_400), ln.div_euclid(86_400));
    let clock = || {
        let s = lt.rem_euclid(86_400);
        format!("{:02}:{:02}", s / 3600, s % 3600 / 60)
    };
    match today - day {
        0 => format!("Today {}", clock()),
        1 => format!("Yesterday {}", clock()),
        _ => {
            let (y, m, d) = civil(day);
            let (ny, _, _) = civil(today);
            const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
            let mon = MONTHS[(m - 1) as usize];
            if y == ny { format!("{d} {mon}") } else { format!("{d} {mon} {y}") }
        }
    }
}

/// The date of day `z` since 1970-01-01 (Howard Hinnant's
/// `civil_from_days`).
pub(crate) fn civil(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// The picker chip's words: the model, or "Claude Code" on its own choice.
pub fn chip_label(p: Provider, model: &str) -> String {
    match p {
        Provider::Claude if model.is_empty() => "Claude Code".into(),
        Provider::Claude => format!("Claude {}", crate::claude_model::label(model)),
        Provider::Ollama => model.to_string(),
        Provider::OpenRouter => crate::openrouter::shown_name(model).to_string(),
        Provider::Local if model.is_empty() => crate::local_ai::ANY_NAME.into(),
        Provider::Local => model.to_string(),
        Provider::Nobody => "Choose an assistant".into(),
    }
}

impl Workspace {
    /// The history popover, opened at `at` (or closed if it's open).
    pub(crate) fn toggle_history(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if self.ai_header.history.take().is_some() {
            cx.notify();
            return;
        }
        self.ai_header.models_menu = None;
        self.ai_header.usage_menu = None;
        self.ai_header.history = Some(at);
        // From the top each time.
        self.ai_header.history_scroll = ScrollHandle::new();
        self.ai_header.history_field.update(cx, |f, cx| f.set_text("", cx));
        // The search field takes the keys; they come back here after.
        self.ai_header.history_back = window.focused(cx);
        // Nothing found from the last time, with the field or without it.
        self.ai_header.search.search("");
        if self.sh(cx).chats.len() > SEARCH_PAST {
            let f = self.ai_header.history_field.focus_handle(cx);
            window.focus(&f, cx);
            self.read_chats_to_search(cx);
        }
        cx.notify();
    }

    /// Where the AI's sheet starts in the window (the owner's pick, 2026-12-30,
    /// "Buttons stay in the corner"): `SHEET_GAP` from its top beside the
    /// right list, over the title row, whose buttons are above the list
    /// then; else under the title row.
    pub(crate) fn ai_top(&self) -> f32 {
        let f = self.fit();
        if !crate::flat::on() && f.ai && f.list && f.alone.is_none() && FOUR <= self.right_w() { shape::SHEET_GAP } else { crate::app::HEADER_H }
    }

    /// `chat.history` from a menu: the panel open, the popover under its
    /// history button.
    pub(crate) fn open_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.agent_open = true;
        self.panel_to_front(crate::narrow::Front::Ai, cx);
        // From the middle of its button, as a click there.
        let list = if self.fit().list { self.right_w() } else { 0. };
        let left = f32::from(window.viewport_size().width) - list - shape::sheet_gap() - self.agent_width_in();
        let y = if crate::flat::on() { crate::app::HEADER_H / 2. } else { self.ai_top() + ROW / 2. };
        let at = point(px((left + PAD).max(EDGE)), px(y));
        self.ai_header.history = None;
        self.toggle_history(at, window, cx);
    }

    /// A model picked in the model menu: the keys to the field after.
    pub(crate) fn pick_model(&mut self, p: Provider, model: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.set_provider(p, model, window, cx);
        self.agent_keys_to_field(window, cx);
    }

    /// A chat picked in the history.
    pub(crate) fn pick_chat(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.ai_header.history = None;
        self.open_chat(id, window, cx);
        self.jump_to_found(id, cx);
        self.agent_keys_to_field(window, cx);
        cx.notify();
    }

    /// The chat's title renamed in the header (a double-click on it).
    pub(crate) fn start_header_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.chat.read(cx).current_chat else { return };
        self.start_chat_rename(id, window, cx);
        self.ai_header.renaming_here = self.chat_renaming == Some(id);
        cx.notify();
    }

    /// Chat `id` renamed in the header: it's opened there first, if it
    /// isn't the one showing.
    pub(crate) fn rename_in_header(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        if self.chat.read(cx).current_chat != Some(id) {
            self.open_chat(id, window, cx);
        }
        if self.chat.read(cx).current_chat == Some(id) {
            self.start_header_rename(window, cx);
        }
    }

    /// One of Ollama's cloud models was chosen: the chat says, once, that
    /// the text goes to Ollama's servers.
    pub(crate) fn say_cloud(&mut self, cx: &mut Context<Self>) {
        let notice = crate::settings::OLLAMA_CLOUD_NOTICE;
        self.chat.update(cx, |c, cx| {
            if !c.agent_log.iter().any(|l| matches!(l, crate::agent_panel::Line::System(t) if t == notice)) {
                c.agent_log.push(crate::agent_panel::Line::System(notice.to_string()));
                cx.notify();
            }
        });
    }

    /// The model picker, opened at `at` (or closed): Ollama is asked for
    /// its models in the background each time it opens.
    pub(crate) fn toggle_models(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        if self.ai_header.models_menu.take().is_some() {
            cx.notify();
            return;
        }
        self.ai_header.history = None;
        self.ai_header.usage_menu = None;
        self.ai_header.models_menu = Some(at);
        self.ai_header.models = None;
        let (host, _) = crate::settings::ollama_target();
        let task = cx.background_executor().spawn(async move { crate::settings::ollama_models(&host, TAGS_TIMEOUT) });
        self.ai_header.models_task = Some(cx.spawn(async move |this, cx| {
            let got = task.await;
            let _ = this.update(cx, |ws, cx| {
                ws.ai_header.models = Some(got);
                cx.notify();
            });
        }));
        // A question may have read the key since.
        crate::settings_overlay::openrouter_settings::remember_key();
        self.ai_header.openrouter_used = crate::settings_overlay::openrouter_settings::used();
        // Only the login shell may know where Claude Code is, and it isn't
        // asked while another assistant is chosen. Once a run: it's their
        // whole shell start.
        if !cfg!(test) && !self.assistants_found.claude && self.ai_header.claude_task.is_none() {
            let task = cx.background_executor().spawn(async { crate::claude_bin::find().is_some() });
            self.ai_header.claude_task = Some(cx.spawn(async move |this, cx| {
                let there = task.await;
                let _ = this.update(cx, |ws, cx| {
                    ws.assistants_found.claude |= there;
                    cx.notify();
                });
            }));
        }
        // And the other AI app, if an address is set: only this Mac.
        let (host, _) = crate::settings::local_target();
        self.ai_header.local_host = host.clone();
        self.ai_header.local_models = None;
        self.ai_header.local_task = None;
        if !host.is_empty() {
            let task = cx.background_executor().spawn(async move { crate::local_ai::models(&host) });
            self.ai_header.local_task = Some(cx.spawn(async move |this, cx| {
                let got = task.await;
                let _ = this.update(cx, |ws, cx| {
                    ws.ai_header.local_models = Some(got);
                    cx.notify();
                });
            }));
        }
        cx.notify();
    }

    /// `p`, with `model` if one was picked: saved (`ai.provider` and the
    /// provider's own model; Ollama's environment still wins), used from
    /// the next message. The chat goes on.
    pub(crate) fn set_provider(&mut self, p: Provider, model: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.ai_header.models_menu = None;
        let cloud = p == Provider::Ollama && model.as_ref().is_some_and(|m| matches!(&self.ai_header.models, Some(Ok(list)) if list.iter().any(|x| x.name == *m && x.cloud)));
        if let Some(m) = model {
            use crate::settings::Change;
            let change = match p {
                Provider::Claude => Change::ClaudeModel(m),
                Provider::OpenRouter => Change::OpenRouterModel(m),
                Provider::Local => Change::LocalModel(m),
                Provider::Ollama | Provider::Nobody => Change::OllamaModel(m),
            };
            // Not stored: said, and the choice doesn't take effect.
            if !self.store_setting(&change, window, cx) {
                cx.notify();
                return;
            }
        }
        if !self.store_setting(&crate::settings::Change::Provider(p), window, cx) {
            cx.notify();
            return;
        }
        if cloud {
            self.say_cloud(cx);
        }
        // The placeholder names the model: every window, as the chat is.
        self.refresh_placeholder(cx);
        let me = cx.entity_id();
        crate::shared::for_other_windows(cx, me, |ws, _, cx| ws.refresh_placeholder(cx));
        cx.notify();
    }

    /// The model button's name, and the field's words, as chosen.
    pub(crate) fn refresh_placeholder(&mut self, cx: &mut Context<Self>) {
        let p = self.chat.read(cx).provider;
        self.ai_header.model = match p {
            Provider::Local => {
                let (host, model) = crate::settings::local_target();
                self.ai_header.local_host = host;
                model
            }
            Provider::Claude => crate::claude_model::now().model,
            Provider::OpenRouter => crate::settings::openrouter_target().0,
            Provider::Ollama | Provider::Nobody => crate::settings::ollama_target().1,
        };
        // (With its microphone on, what that does.)
        let text = match self.field_says(cx) {
            Some(words) => format!("{words}\u{2026}"),
            None => crate::helper_check::composer_placeholder(p).to_string(),
        };
        self.agent_field.update(cx, |f, cx| f.set_placeholder(text, cx));
    }
}

/// A button's fill under the pointer: the title row's own in the flat
/// layout, where the header is on the ground.
fn under_pointer() -> Hsla {
    if crate::flat::on() { color::sidebar_hover() } else { color::muted() }
}

/// A 28pt icon button of the header.
fn header_button(id: &'static str, name: &'static str, enabled: bool, tip: impl Into<SharedString>) -> Stateful<Div> {
    header_button_with_key(id, name, enabled, tip, None)
}

fn header_button_with_key(id: &'static str, name: &'static str, enabled: bool, tip: impl Into<SharedString>, key: Option<SharedString>) -> Stateful<Div> {
    crate::design::button::icon_tool(id, name, color::muted_foreground())
        .debug_selector(move || id.into())
        .when(!enabled, |d| d.opacity(0.5))
        .when(enabled, |d| d.cursor_control().hover(|d| d.bg(under_pointer())))
        .tip(tip, key)
}

/// The AI button's words, the View menu's: what a click does.
pub(crate) fn door_label(open: bool) -> &'static str {
    if open { "Hide AI Panel" } else { "Show AI Panel" }
}

/// The key beside them: the first one bound to Go to AI Panel, as drawn
/// in menus. Read, so it follows the binding.
pub(crate) fn door_key(cx: &App) -> Option<SharedString> {
    crate::shortcuts::key_of(&crate::app::FocusAgent, cx)
}

/// The AI panel's show/hide button, in the title row's right group: lit
/// while the panel is open, as the toggles beside it (`app::toggle_button`).
pub(crate) fn door(open: bool, cx: &mut Context<Workspace>) -> AnyElement {
    use crate::ui::TitleBarExt;
    let label = door_label(open);
    let ink = if open { color::sidebar_text_on() } else { color::sidebar_text() };
    let key = door_key(cx);
    crate::design::button::icon_tool("toggle-agent", AI_ICON, ink)
        .debug_selector(|| "toggle-agent".into())
        .aria_label(label)
        .cursor_control()
        .map(|d| if open { d.bg(color::sidebar_row_selected()) } else { d.hover(|d| d.bg(color::sidebar_hover())) })
        .no_drag()
        .tip_keeping_name(label, key)
        .on_click(cx.listener(|ws, _, window, cx| ws.toggle_agent(window, cx)))
        .into_any_element()
}

/// The header: the chats, the name, New Chat and more.
pub fn header(ws: &Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    use crate::ui::TitleBarExt;
    // In the title row its free parts move the window, as the row's do.
    let over_row = ws.ai_top() < crate::app::HEADER_H;
    let in_row = over_row || crate::flat::on();
    let (current, busy) = {
        let c = ws.chat.read(cx);
        (c.current_chat, c.busy())
    };
    let title = title_of(&ws.sh(cx).chats, current, |c| ws.chat.read(cx).shown_title(c));
    #[cfg(test)]
    crate::chat_name::drawn("header", cx.entity_id(), &title);
    let renaming = ws.ai_header.renaming_here && ws.chat_renaming.is_some() && ws.chat_renaming == current;
    let title_fits = renaming || fit(room(ws));
    // Its menu needs a saved chat.
    let saved = current.filter(|id| ws.sh(cx).chats.iter().any(|c| c.id == *id));
    let menu_open = saved.is_some_and(|id| ws.row_menu.is_some_and(|m| m.row == RowKey::PanelChat(id)));
    let name = if renaming {
        None
    } else {
        title_fits.then(|| {
            div()
                .id("ai-chat-title")
                .debug_selector(|| "ai-chat-title".into())
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(shape::ui_text()))
                .line_height(px(20.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(color::foreground())
                .relative()
                // Cut: the whole name, on hover.
                .when(name_cut(&title, ws, cx), |d| d.tip_wrapped(title.clone()))
                .child(title)
                .when(in_row, |d| d.no_drag())
                .child(crate::tree_drag::measure(&ws.ai_header.title_at))
                .map(|d| crate::agent_click::control(d, cx))
                .when_some(saved, |d, id| crate::context_menu::on_row(d, RowKey::PanelChat(id), cx))
                .on_click(cx.listener(|ws, ev: &ClickEvent, window, cx| {
                    if ev.click_count() == 2 {
                        ws.start_header_rename(window, cx);
                    }
                }))
                .into_any_element()
        })
    };
    let new_tip: SharedString = if busy { crate::app::commands::stop_first(cx).into() } else { NEW_CHAT_LABEL.into() };
    let new_key = if busy { None } else { crate::shortcuts::key_of(&crate::app::NewChat, cx) };

    let (measured, me) = (ws.ai_header.room.clone(), cx.entity());
    // (A click on its blank part puts the keys in the field, as anywhere on
    // the panel: `agent_click`.)
    div()
        .id("ai-header")
        .debug_selector(|| "ai-header".into())
        // (In flat it's in the row itself.)
        .when(over_row, |d| d.title_bar())
        .relative()
        .flex_none()
        .h(px(if crate::flat::on() { crate::app::HEADER_H } else { ROW }))
        .px(px(PAD))
        .flex()
        .items_center()
        .child(
            canvas(
                move |b, _, cx| {
                    let w = Some(f32::from(b.size.width));
                    if measured.replace(w) != w {
                        // Drawn again after this frame, with what fits.
                        cx.defer(move |cx| me.update(cx, |_, cx| cx.notify()));
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
        .child(div().id("ai-header-left").flex_none().when(in_row, |d| d.no_drag()).child(header_button("ai-history", "rotate-ccw-clock", true, "Chat history").aria_label("Chat history").map(|d| crate::agent_click::control(d, cx)).on_click(
            cx.listener(|ws, ev: &ClickEvent, window, cx| ws.toggle_history(ev.position(), window, cx)),
        )))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .mx(px(CLEAR))
                .flex()
                .items_center()
                .map(|d| if renaming { d.gap(px(GAP)).child(div().id("ai-header-rename").flex_1().min_w_0().flex().when(in_row, |d| d.no_drag()).child(crate::sidebar::rename_input(ws, cx))) } else { d })
                // As much more on the left as the right's buttons are wider:
                // with that, the name is in the middle of the sheet. It gives
                // way before the name does.
                .when(!renaming, |d| d.child(div().flex_basis(px(SIDE - BTN)).flex_grow(1.).flex_shrink(1e6).min_w_0()))
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(GAP))
                        .children(name),
                )
                .when(!renaming, |d| d.child(div().flex_basis(px(0.)).flex_grow(1.).min_w_0())),
        )
        .child(
            div()
                .id("ai-header-right")
                .when(in_row, |d| d.no_drag())
                .flex_none()
                .w(px(SIDE))
                .flex()
                .justify_end()
                .gap(px(GAP))
                .child(header_button_with_key("ai-new-chat", NEW_CHAT_ICON, !busy, new_tip, new_key).aria_label(NEW_CHAT_LABEL).map(|d| crate::agent_click::control(d, cx)).on_click(cx.listener(move |ws, _, window, cx| {
                    if !busy {
                        ws.new_chat(window, cx);
                    }
                })))
                .child(options_button(saved, menu_open, cx)),
        )
        .into_any_element()
}

/// A name this chat lost to another device, under its title, until it's
/// renamed again (losses-said.md part 4).
pub fn name_lost(ws: &Workspace, cx: &App) -> Option<AnyElement> {
    name_lost_line(ws, cx).map(|line| {
        div()
            .id("ai-chat-name-lost")
            .debug_selector(|| "ai-chat-name-lost".into())
            .flex_none()
            .px(px(PAD))
            .mb(px(4.))
            .text_size(px(shape::ui_caption()))
            .text_color(color::muted_foreground())
            .child(line)
            .into_any_element()
    })
}

/// Chats' names that lost to another device by clock, by chat id: said
/// in that chat's header while its name is still the kept one. Drawing
/// only: never the title the AI sees, never a chat's path line, and gone
/// when the app quits.
#[derive(Default)]
struct NamesLost(std::collections::HashMap<i64, crate::phone::ChatNameLoss>);
impl Global for NamesLost {}

/// A round's lost chat names (`after_phone_sync`); a chat's later loss
/// replaces its earlier one.
pub(crate) fn remember_names_lost(lost: Vec<crate::phone::ChatNameLoss>, cx: &mut App) {
    let names = &mut cx.default_global::<NamesLost>().0;
    for l in lost {
        names.insert(l.chat, l);
    }
}

/// The open chat's line, while its saved name is the one that was kept.
pub(crate) fn name_lost_line(ws: &Workspace, cx: &App) -> Option<String> {
    let id = ws.chat.read(cx).current_chat?;
    let l = cx.try_global::<NamesLost>()?.0.get(&id)?;
    let now = ws.sh(cx).chats.iter().find(|c| c.id == id)?;
    // Neutral: `dropped` can be this Mac's own name (the other device's
    // was later), and the event doesn't say which; `device` is always the
    // other one.
    (now.title == l.kept).then(|| format!("This chat was renamed here and on {}. The later name was kept, not \u{201C}{}\u{201D}.", l.device, l.dropped))
}

/// The chat's ⋯, off until the chat is saved. As a row's ⋯, it opens on the
/// press, and a press while its menu is open only closes it.
fn options_button(saved: Option<i64>, open: bool, cx: &mut Context<Workspace>) -> AnyElement {
    header_button("ai-chat-options", "ellipsis", saved.is_some(), "Chat Options")
        .aria_label("Chat Options")
        .map(|d| crate::agent_click::control(d, cx))
        .when(open, |d| d.bg(under_pointer()))
        .when_some(saved, |d, id| {
            d.on_mouse_down(
                MouseButton::Left,
                cx.listener(move |ws, ev: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    if open {
                        crate::sidebar::close_row_menu(ws, window, cx);
                    } else {
                        crate::context_menu::open_row(ws, RowKey::PanelChat(id), point(ev.position.x, ev.position.y + px(16.)), window, cx);
                    }
                }),
            )
        })
        .into_any_element()
}

/// The model chip, beside Send.
pub fn model_chip(ws: &Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    let p = ws.chat.read(cx).provider;
    let label = chip_label(p, &ws.ai_header.model);
    div()
        .id("ai-model-chip")
        .debug_selector(|| "ai-model-chip".into())
        // A long local model's name gives way (cut with "…"), so the
        // send button always stays in the panel.
        .flex_shrink(1.)
        .min_w_0()
        .h(px(28.))
        .px(px(8.))
        .flex()
        .items_center()
        .gap(px(2.))
        .rounded(px(8.))
        .cursor_control()
        .hover(|d| d.bg(color::on_ai_box()))
        .text_size(px(shape::ui_caption()))
        .text_color(color::muted_foreground())
        .map(|d| crate::agent_click::control(d, cx))
        .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(label))
        .child(div().flex_none().child(icon("chevron-down", 12., color::muted_foreground())))
        .on_click(cx.listener(|ws, ev: &ClickEvent, _, cx| ws.toggle_models(ev.position(), cx)))
        .into_any_element()
}

/// The open popovers: the history and the model picker.
pub fn menus(ws: &Workspace, cx: &mut Context<Workspace>) -> Vec<AnyElement> {
    let mut out = Vec::new();
    if let Some(at) = ws.ai_header.history {
        out.push(hung(history_menu(ws, cx), point(at.x, at.y + px(16.)), Anchor::TopLeft));
    }
    if let Some(at) = ws.ai_header.models_menu {
        out.push(hung(models_menu(ws, cx), point(at.x, at.y - px(16.)), Anchor::BottomRight));
    }
    if let Some(at) = ws.ai_header.usage_menu {
        out.push(hung(crate::chat_usage::card(ws, cx), point(at.x, at.y - px(16.)), Anchor::BottomRight));
    }
    out
}

fn hung(menu: impl IntoElement, at: Point<Pixels>, corner: Anchor) -> AnyElement {
    deferred(anchored().position(at).anchor(corner).snap_to_window_with_margin(px(EDGE)).child(menu)).with_priority(1).into_any_element()
}

fn history_menu(ws: &Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    let chats = &ws.sh(cx).chats;
    let searching = chats.len() > SEARCH_PAST;
    let query = if searching { ws.ai_header.history_field.read(cx).text().to_string() } else { String::new() };
    let search = &ws.ai_header.search;
    let list = search.with_said(history(chats, &query, |c| ws.chat.read(cx).shown_title(c)), chats);
    let current = ws.chat.read(cx).current_chat;
    let now = crate::persistence::now();
    let mut menu = Popover::new("ai-history-menu")
        .debug_selector(|| "ai-history-menu".into())
        .w(px(280.))
        .keys_back(ws.ai_header.history_back.clone())
        .scrolls(&ws.ai_header.history_scroll)
        .on_dismiss(cx.listener(|ws, _: &(), _, cx| {
            ws.ai_header.history = None;
            cx.notify();
        }));
    if searching {
        menu = menu.searched(query).child(
            div()
                .px(px(8.))
                .py(px(6.))
                .text_size(px(shape::ui_text()))
                .text_color(color::foreground())
                .child(ws.ai_header.history_field.clone()),
        );
        menu = menu.child(MenuSeparator::new());
    }
    if list.is_empty() {
        let none = if chats.is_empty() {
            "No chats yet"
        } else if search.reading() {
            "Searching\u{2026}"
        } else {
            "No chat matches"
        };
        menu = menu.child(MenuItem::new("ai-history-none", none).disabled(true));
    }
    let rows = list.into_iter().map(|c| {
        let id = c.id;
        let title = ws.chat.read(cx).shown_title(&c);
        #[cfg(test)]
        crate::chat_name::drawn("history", cx.entity_id(), &title);
        let item = MenuItem::new(SharedString::from(format!("ai-history-{id}")), title)
            .hint(when(c.updated, now))
            .on_click(cx.listener(move |ws, _, window, cx| ws.pick_chat(id, window, cx)));
        let item = item.selected(current == Some(id)).detail(ws.ai_header.search.piece(id));
        crate::context_menu::on_row(div().id(("ai-history-row", id as usize)), RowKey::PanelChat(id), cx).child(item)
    });
    let scroll = &ws.ai_header.history_scroll;
    menu.child(crate::design::scroll::vertical(div().id("ai-history-rows")).track_scroll(scroll).max_h(px(360.)).flex().flex_col().children(rows))
        .child(crate::design::scroll::bar("ai-history-bar", scroll.clone()).always())
        .into_any_element()
}

/// The model menu's words for the other AI app, when it doesn't answer.
pub const LOCAL_DOWN: &str = "Nothing answers at its address";

/// The rows of an assistant whose models the app lists itself: each
/// (`model`, words), and the one in use after them if it was typed in
/// Settings › AI. Ids: `id`, then `id`-1 and on.
fn with_models(rows: &mut Vec<AnyElement>, now: Provider, p: Provider, id: &str, mut list: Vec<(String, String)>, used: &str, cx: &mut Context<Workspace>) {
    if !list.iter().any(|(m, _)| m == used) {
        list.push((used.to_string(), chip_label(p, used)));
    }
    for (i, (model, words)) in list.into_iter().enumerate() {
        let id = if i == 0 { id.to_string() } else { format!("{id}-{i}") };
        let on = now == p && model == used;
        let item = MenuItem::new(SharedString::from(id), words).on_click(cx.listener(move |ws, _, window, cx| ws.pick_model(p, Some(model.clone()), window, cx)));
        rows.push(item.checked(on).into_any_element());
    }
}

/// The model menu's last row, while an assistant isn't set up: opens
/// Settings \u{203A} AI.
pub const CONNECT: &str = "Set up another AI\u{2026}";

/// Whether the model menu lists `p`: it's set up, or it's the one chosen.
/// The others are in Settings.
fn listed(ws: &Workspace, now: Provider, p: Provider) -> bool {
    let h = &ws.ai_header;
    p == now
        || match p {
            Provider::Claude => ws.assistants_found.claude,
            // Not found here, it may still answer from another computer.
            Provider::Ollama => ws.assistants_found.ollama || matches!(h.models, Some(Ok(_))),
            Provider::Local => !h.local_host.is_empty(),
            Provider::OpenRouter => h.openrouter_used || crate::openrouter::key().is_some(),
            Provider::Nobody => false,
        }
}

/// The chosen model's name beside its AI's: small, so without the AI's.
pub(crate) fn beside(p: Provider, model: &str) -> Option<SharedString> {
    match p {
        Provider::Claude if model.is_empty() => Some("Own choice".into()),
        Provider::Claude => Some(crate::claude_model::label(model).into()),
        Provider::Nobody => None,
        _ if model.is_empty() => None,
        p => Some(chip_label(p, model).into()),
    }
}

/// One row for each AI that's set up, the chosen one ticked with its
/// model beside it; its models are in the menu beside the row. (The owner,
/// 2026-12-30: all of them in one list was too long.)
fn models_menu(ws: &Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    let p = ws.chat.read(cx).provider;
    let model = ws.ai_header.model.clone();
    let mut menu = Popover::new("ai-models-menu").debug_selector(|| "ai-models-menu".into()).on_dismiss(cx.listener(|ws, _: &(), _, cx| {
        ws.ai_header.models_menu = None;
        cx.notify();
    }));
    let off = |id: &'static str, words: &'static str| MenuItem::new(id, words).disabled(true).into_any_element();
    // The same order as "Choose an assistant" (local-ai.md §4), but only
    // those set up, each under its own name.
    let all = crate::assistants::rows(ws.assistants_found);
    let some_missing = !all.iter().all(|r| listed(ws, p, r.provider));
    let mut any = false;
    for row in all.into_iter().filter(|r| listed(ws, p, r.provider)) {
        let mut rows: Vec<AnyElement> = Vec::new();
        let (id, name) = match row.provider {
            Provider::Claude => {
                let used = crate::claude_model::now().model;
                let mut list = vec![(String::new(), crate::claude_model::OWN.to_string())];
                list.extend(crate::claude_model::SHORT.iter().map(|(m, name)| (m.to_string(), name.to_string())));
                with_models(&mut rows, p, Provider::Claude, "ai-model-claude", list, &used, cx);
                ("ai-with-claude", row.name)
            }
            Provider::OpenRouter => {
                let used = crate::settings::openrouter_target().0;
                let list = crate::openrouter::MODELS.iter().map(|(id, name)| (id.to_string(), name.to_string())).collect();
                with_models(&mut rows, p, Provider::OpenRouter, "ai-model-openrouter", list, &used, cx);
                // Any other is typed in Settings, where the field is there
                // only with OpenRouter chosen: looking never switches to it.
                if p == Provider::OpenRouter {
                    let other = MenuItem::new("ai-openrouter-other", crate::settings_overlay::OTHER_MODEL).on_click(cx.listener(|ws, _, window, cx| {
                        ws.ai_header.models_menu = None;
                        crate::settings_overlay::open_settings(ws, Some(crate::settings_overlay::Section::AiMore), window, cx);
                    }));
                    rows.push(other.into_any_element());
                }
                ("ai-with-openrouter", row.name)
            }
            Provider::Ollama => {
                match &ws.ai_header.models {
                    None => rows.push(off("ai-models-asking", "Asking Ollama\u{2026}")),
                    Some(Err(_)) => rows.push(off("ai-models-down", OLLAMA_DOWN)),
                    Some(Ok(list)) if list.is_empty() => rows.push(off("ai-models-none", "Ollama has no models")),
                    Some(Ok(list)) => {
                        for m in list {
                            let name = m.name.clone();
                            let item = MenuItem::new(SharedString::from(format!("ai-model-{}", m.name)), m.name.clone())
                                .when(m.cloud, |i| i.hint(crate::settings::OLLAMA_CLOUD))
                                .on_click(cx.listener(move |ws, _, window, cx| ws.pick_model(Provider::Ollama, Some(name.clone()), window, cx)));
                            rows.push(item.checked(p == Provider::Ollama && m.name == model).into_any_element());
                        }
                    }
                }
                ("ai-with-ollama", row.name)
            }
            Provider::Local => {
                match &ws.ai_header.local_models {
                    // Chosen, but its address was taken out since.
                    None if ws.ai_header.local_host.is_empty() => rows.push(off("ai-local-no-address", "Its address isn\u{2019}t set")),
                    None => rows.push(off("ai-local-asking", "Asking\u{2026}")),
                    Some(Err(_)) => rows.push(off("ai-local-down", LOCAL_DOWN)),
                    Some(Ok(list)) if list.is_empty() => rows.push(off("ai-local-none", "No model there can chat")),
                    Some(Ok(list)) => {
                        for (i, m) in list.iter().enumerate() {
                            let pick = m.clone();
                            let item = MenuItem::new(SharedString::from(format!("ai-local-{i}")), m.clone())
                                .on_click(cx.listener(move |ws, _, window, cx| ws.pick_model(Provider::Local, Some(pick.clone()), window, cx)));
                            rows.push(item.checked(p == Provider::Local && *m == model).into_any_element());
                        }
                    }
                }
                // By the program's name, where its address tells it.
                ("ai-with-local", crate::local_ai::program_name(&ws.ai_header.local_host).unwrap_or(crate::local_ai::ANY_NAME))
            }
            Provider::Nobody => continue,
        };
        let on = row.provider == p;
        menu = menu.child(MenuItem::new(id, name).checked(on).beside(on.then(|| beside(p, &model)).flatten()).long_submenu(rows));
        any = true;
    }
    if some_missing {
        let connect = MenuItem::new("ai-connect", CONNECT).on_click(cx.listener(|ws, _, window, cx| {
            ws.ai_header.models_menu = None;
            crate::settings_overlay::open_settings(ws, Some(crate::settings_overlay::Section::AiSetup), window, cx);
        }));
        menu = menu.when(any, |m| m.child(MenuSeparator::new())).child(connect);
    }
    menu.into_any_element()
}

#[cfg(test)]
#[path = "ai_panel_header_tests.rs"]
mod tests;
