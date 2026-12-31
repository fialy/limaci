//! The ⌘, settings: a card over the window, like the search's
//! (`design::dialog`): the eight pages listed on the left, on the window's
//! colour, and the selected one on a sheet beside them (the owner, 2026-12-30,
//! "Short list with side menu"); below 640pt the pages are tabs across the
//! top. ↑ ↓ move between the pages, Tab between a page's controls, Esc or a
//! click outside closes.
//!
//! A setting is one line: its name on the left, its value on the right as
//! a quiet pop-up ([`choice`], [`popup`]) or a switch. A small second line
//! only where someone needs it to choose safely; what else there is to say
//! is behind an ⓘ ([`row_info`]). Nothing here is in the accent.
//!
//! A setting takes effect when it's changed: a switch or a choice at once,
//! a typed value on Return, when its field loses the focus, or when the
//! card closes (if it's valid; else the error shows under it).
//!
//! The state is a [`SettingsState`], kept by a [`SettingsHost`] (the
//! Workspace), so the popup is drawn and tested without the rest of the app.

use crate::app::Provider;
use crate::design::text_field::{TextField, TextFieldEvent};
use crate::design::menu::{MenuItem, MenuSeparator, Popover};
use crate::design::{color, dialog};
use crate::settings::{
    Appearance, BodyFont, Change, Colours, Layout, OLLAMA_TEST_TIMEOUT, OllamaEnv, Settings, Spacing, TextSize, check_device_name,
    check_ollama_host, check_port, ollama_models,
};
use gpui::prelude::FluentBuilder;
use gpui::*;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

actions!(settings_overlay, [OpenSettings, OpenPrivacy, OpenShortcuts, OpenHelp, SettingsUp, SettingsDown, CloseSettings, SettingsPageUp, SettingsPageDown, SettingsTop, SettingsBottom, SettingsSearch, SettingsNextStop, SettingsPrevStop]);

/// The key context around the card: ↑ ↓ and Esc there.
const CONTEXT: &str = "SettingsOverlay";
const SECTIONS_W: f32 = 200.;

/// The key that opens Settings, as bound below (the welcome notes name it).
pub const OPEN_KEY: &str = "cmd-,";

/// ⌘, anywhere; ↑ ↓ Esc ⌘F on the card (a field inside keeps its own ↑ ↓).
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new(OPEN_KEY, OpenSettings, None),
        KeyBinding::new("up", SettingsUp, Some(CONTEXT)),
        KeyBinding::new("down", SettingsDown, Some(CONTEXT)),
        KeyBinding::new("escape", CloseSettings, Some(CONTEXT)),
        KeyBinding::new("cmd-f", SettingsSearch, Some(CONTEXT)),
        // To each control on the page, and back.
        KeyBinding::new("tab", SettingsNextStop, Some(CONTEXT)),
        KeyBinding::new("shift-tab", SettingsPrevStop, Some(CONTEXT)),
        // The page scrolls by the keys too (a field's own Home and End
        // come first while it has the keys).
        KeyBinding::new("pageup", SettingsPageUp, Some(CONTEXT)),
        KeyBinding::new("pagedown", SettingsPageDown, Some(CONTEXT)),
        KeyBinding::new("home", SettingsTop, Some(CONTEXT)),
        KeyBinding::new("end", SettingsBottom, Some(CONTEXT)),
    ]);
}

/// A page. The names are the code's own; `title` is what's shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    /// "Look".
    Appearance,
    /// "Writing".
    Editor,
    /// The assistant, and what it may do. "Set up another AI…" in the AI
    /// panel opens it.
    Ai,
    /// Under AI: "More AI settings".
    AiMore,
    /// Under AI: "Set up another AI".
    AiSetup,
    /// Under AI: "What the AI is told" (`ai_instructions`).
    AiTold,
    Shortcuts,
    /// "iPhone and sync".
    Sync,
    Privacy,
    /// Under Privacy: "What goes where".
    PrivacyWhere,
    Account,
    /// How to talk to the AI, and the keys (`help_page`).
    Help,
    About,
}

/// The pages, in order, each one opened from another after it. Another one
/// is one entry here, and its arm in `title`, `selector` and
/// `section_body`; one opened from a page names that page in `parent`.
pub const SECTIONS: [Section; 13] = [
    Section::Appearance,
    Section::Editor,
    Section::Ai,
    Section::AiMore,
    Section::AiSetup,
    Section::AiTold,
    Section::Shortcuts,
    Section::Sync,
    Section::Privacy,
    Section::PrivacyWhere,
    Section::Account,
    Section::Help,
    Section::About,
];

/// One of the two settings about how the AI's work looks isn't at its
/// default: only then they're shown, to change them back.
fn look_changed(v: &Settings) -> bool {
    let d = Settings::default();
    v.rings_accent != d.rings_accent || v.steps_look != d.steps_look
}

/// The pages in the list, each with its place in `SECTIONS`.
fn listed() -> impl Iterator<Item = (usize, Section)> {
    SECTIONS.into_iter().enumerate().filter(|(_, s)| s.parent().is_none())
}

fn place(section: Section) -> usize {
    SECTIONS.iter().position(|s| *s == section).unwrap_or(0)
}

/// Accounts don't exist yet: "Sign in" is shown, and does nothing. The
/// server work turns this on (and gives `SettingsHost` a sign-in).
pub const ACCOUNTS: bool = false;

impl Section {
    pub fn title(self) -> &'static str {
        match self {
            Section::Appearance => "Look",
            Section::Editor => "Writing",
            Section::Ai => "AI",
            Section::AiMore => "More AI settings",
            Section::AiSetup => "Set up another AI",
            Section::AiTold => "What the AI is told",
            Section::Shortcuts => "Shortcuts",
            Section::Sync => "iPhone and sync",
            Section::Privacy => "Privacy",
            Section::PrivacyWhere => "What goes where",
            Section::Account => "Account",
            Section::Help => "Help",
            Section::About => "About",
        }
    }

    /// What it was called before 2026-12-30: the search still finds it so.
    fn old_title(self) -> &'static str {
        match self {
            Section::Appearance => "Appearance",
            Section::Editor => "Editor",
            _ => "",
        }
    }

    /// Its row (or tab), for tests.
    pub fn selector(self) -> &'static str {
        match self {
            Section::Appearance => "settings-section-Appearance",
            Section::Editor => "settings-section-Editor",
            Section::Ai => "settings-section-AI",
            Section::AiMore => "settings-section-AI-More",
            Section::AiSetup => "settings-section-AI-Setup",
            Section::AiTold => "settings-section-AI-Told",
            Section::Shortcuts => "settings-section-Shortcuts",
            Section::Sync => "settings-section-Sync",
            Section::Privacy => "settings-section-Privacy",
            Section::PrivacyWhere => "settings-section-Privacy-Where",
            Section::Account => "settings-section-Account",
            Section::Help => "settings-section-Help",
            Section::About => "settings-section-About",
        }
    }

    /// The page this one is opened from, and goes back to.
    pub fn parent(self) -> Option<Section> {
        match self {
            Section::AiMore | Section::AiSetup | Section::AiTold => Some(Section::Ai),
            Section::PrivacyWhere => Some(Section::Privacy),
            _ => None,
        }
    }

    /// The page's row in the list: itself, or the page it's under.
    fn in_list(self) -> Section {
        self.parent().unwrap_or(self)
    }

    /// As the search's matches are headed: "AI › More AI settings".
    fn path(self) -> String {
        match self.parent() {
            Some(p) => format!("{} \u{203a} {}", p.title(), self.title()),
            None => self.title().to_string(),
        }
    }

    /// Its icon in the list (for a page under another, that one's).
    pub fn icon(self) -> &'static str {
        match self.in_list() {
            Section::Appearance => "palette",
            Section::Editor => "type",
            Section::Shortcuts => "keyboard",
            Section::Sync => "smartphone",
            Section::Privacy => "lock",
            Section::Account => "user",
            Section::Help => "circle-question-mark",
            Section::About => "info",
            _ => "snail",
        }
    }
}

#[cfg(test)]
thread_local! {
    /// Tests: the labels of the rows drawn (`row`, `block`), in order.
    pub(crate) static SHOWN: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Rows' names and explanations, in order.
type Named = Vec<(String, Option<String>)>;

thread_local! {
    /// While the search's list is made: each row's name and explanation,
    /// as `row` and `block` are given them.
    static INDEX: std::cell::RefCell<Option<Named>> = const { std::cell::RefCell::new(None) };
    /// The row a search's match was clicked for, and the page's scroll:
    /// the page scrolls to it when it's next drawn.
    static GO_TO: std::cell::RefCell<Option<(String, ScrollHandle)>> = const { std::cell::RefCell::new(None) };
    /// Tab moved the keys: the page's scroll, for the control that has
    /// them now to bring itself into view ([`follow`]).
    static FOLLOW: std::cell::RefCell<Option<ScrollHandle>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
thread_local! {
    /// Tests: how many times the search's list was made.
    pub(crate) static INDEXED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A setting the search can find: its page, name and explanation.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Entry {
    pub section: Section,
    pub label: String,
    pub about: Option<String>,
}

/// A setting found: `entry` into the list searched, and where the words
/// are in its name.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Hit {
    pub entry: usize,
    pub label_marks: Vec<std::ops::Range<usize>>,
}

/// The settings holding every word of `query` in their name, what they say
/// (or once said), or their page's name, now or before, any case, in order.
pub(crate) fn find(all: &[Entry], query: &str) -> Vec<Hit> {
    use learning_skills_core::search::{match_ranges, query_words};
    let words = query_words(query);
    if words.is_empty() {
        return Vec::new();
    }
    all.iter()
        .enumerate()
        .filter(|(_, e)| {
            let hay = format!("{}\n{}\n{}\n{}", e.label, e.about.as_deref().unwrap_or(""), e.section.path(), e.section.old_title()).to_lowercase();
            words.iter().all(|w| hay.contains(w.as_str()))
        })
        .map(|(entry, e)| Hit { entry, label_marks: match_ranges(&e.label, &words) })
        .collect()
}

/// Every page's settings as drawn now (Shortcuts has its own search).
fn entries<H: SettingsHost>(h: &H, window: &Window, cx: &mut Context<H>) -> Vec<Entry> {
    #[cfg(test)]
    INDEXED.with(|n| n.set(n.get() + 1));
    let mut out = Vec::new();
    for section in SECTIONS.into_iter().filter(|s| *s != Section::Shortcuts) {
        INDEX.with(|i| *i.borrow_mut() = Some(Vec::new()));
        let _ = section_body(h, section, window, cx);
        let rows = INDEX.with(|i| i.borrow_mut().take()).unwrap_or_default();
        out.extend(rows.into_iter().map(|(label, about)| Entry { section, label, about }));
    }
    out
}

/// What `row` and `block` do with their name: put it in the search's list
/// while it's made; a test selector; and, for the row a match was clicked
/// for, a mark at its top that scrolls the page to it once laid out.
fn as_setting(d: Div, label: &str, about: Option<&str>) -> Div {
    INDEX.with(|i| {
        if let Some(v) = i.borrow_mut().as_mut() {
            v.push((label.to_string(), about.map(str::to_string)));
        }
    });
    let sel = format!("setting-row-{label}");
    let wanted = GO_TO.with(|g| g.borrow().as_ref().is_some_and(|(l, _)| l == label));
    d.debug_selector(move || sel.clone()).when(wanted, |d| {
        d.child(
            canvas(
                |bounds, window, _| {
                    if let Some((_, scroll)) = GO_TO.with(|g| g.borrow_mut().take()) {
                        let pane = scroll.bounds();
                        let down = bounds.origin.y - pane.origin.y - scroll.offset().y;
                        let to = (down - px(24.)).clamp(px(0.), scroll.max_offset().y);
                        scroll.set_offset(point(px(0.), -to));
                        // Drawn on the next frame: `refresh` does nothing
                        // while this one is being drawn (gpui 0.3).
                        window.request_animation_frame();
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            // Its row's top, not its middle (a row centres its parts).
            .top_0()
            .left_0()
            .size_0(),
        )
    })
}

/// A control that `has` the keys: after Tab, the page scrolls so that it's
/// in view. What isn't on the page (`on_page`: the search and its matches)
/// moves nothing.
fn follow<E: ParentElement>(d: E, has: bool, on_page: bool) -> E {
    if has && !on_page {
        FOLLOW.with(|f| f.borrow_mut().take());
    }
    if !has || FOLLOW.with(|f| f.borrow().is_none()) {
        return d;
    }
    d.child(
        canvas(
            |bounds, window, _| {
                let Some(scroll) = FOLLOW.with(|f| f.borrow_mut().take()) else { return };
                let pane = scroll.bounds();
                let over = (pane.top() + px(24.) - bounds.top()).max(px(0.));
                let under = (bounds.bottom() - pane.bottom() + px(24.)).max(px(0.));
                if over > px(0.) || under > px(0.) {
                    let to = (scroll.offset().y + over - under).clamp(-scroll.max_offset().y, px(0.));
                    scroll.set_offset(point(px(0.), to));
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full(),
    )
}

/// Tab and ⇧Tab: the next control, or the one before. While a menu is open
/// the keys stay in it.
fn next_stop<H: SettingsHost>(h: &mut H, back: bool, window: &mut Window, cx: &mut Context<H>) {
    if h.settings().menu.is_some() {
        return;
    }
    let scroll = h.settings().scroll.clone();
    FOLLOW.with(|f| *f.borrow_mut() = Some(scroll));
    if back { window.focus_prev(cx) } else { window.focus_next(cx) }
    cx.notify();
}

/// A match clicked: its page, scrolled to its row.
fn go_to<H: SettingsHost>(h: &mut H, i: usize, label: String, cx: &mut Context<H>) {
    select(h, i, cx);
    let scroll = h.settings().scroll.clone();
    GO_TO.with(|g| *g.borrow_mut() = Some((label, scroll)));
    cx.notify();
}

/// A link or a menu's row to `section`: that page, the keys on the card.
/// With `row`, scrolled to it.
fn open_page<H: SettingsHost>(h: &mut H, section: Section, row: Option<&str>, window: &mut Window, cx: &mut Context<H>) {
    match row {
        Some(row) => go_to(h, place(section), row.to_string(), cx),
        None => select(h, place(section), cx),
    }
    let focus = h.settings().focus.clone();
    window.focus(&focus, cx);
}

/// The Shortcuts match clicked: that page, searching for the same words.
fn go_to_shortcuts<H: SettingsHost>(h: &mut H, query: &str, cx: &mut Context<H>) {
    let field = h.settings().shortcuts_field.clone();
    field.update(cx, |f, cx| f.set_text(query, cx));
    select(h, place(Section::Shortcuts), cx);
    cx.notify();
}

/// Return in the search: the first match opened, as a click on it would.
fn go_to_first<H: SettingsHost>(h: &mut H, cx: &mut Context<H>) {
    let query = h.settings().search_field.read(cx).text().to_string();
    let first = h.settings().search_index.borrow().as_ref().and_then(|(_, all)| {
        let hits = find(all, &query);
        // As they're listed: page by page.
        let first = hits.iter().min_by_key(|hit| place(all[hit.entry].section))?;
        let e = &all[first.entry];
        Some((place(e.section), e.label.clone()))
    });
    match first {
        Some((i, label)) => go_to(h, i, label, cx),
        None if !query.trim().is_empty() && !crate::shortcuts::shown(&query, cx).is_empty() => go_to_shortcuts(h, &query, cx),
        None => {}
    }
}

/// What the search found, grouped by page, the words marked; a line into
/// Shortcuts' own search when it finds keys too.
fn results<H: SettingsHost>(h: &H, query: &str, window: &Window, cx: &mut Context<H>) -> AnyElement {
    let values = &h.settings().values;
    let kept = h.settings().search_index.borrow().as_ref().filter(|(v, _)| v == values).map(|(_, all)| all.clone());
    let all = kept.unwrap_or_else(|| {
        let all = entries(h, window, cx);
        *h.settings().search_index.borrow_mut() = Some((values.clone(), all.clone()));
        all
    });
    let hits = find(&all, query);
    let keys = crate::shortcuts::shown(query, cx).len();
    let mark = HighlightStyle { color: Some(color::foreground()), font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() };
    let mut list = div().id("settings-results").debug_selector(|| "settings-results".into()).flex().flex_col().gap(px(10.)).flex_1().min_h_0().overflow_y_scroll();
    let mut n = 0usize;
    for (si, &section) in SECTIONS.iter().enumerate() {
        let mine: Vec<&Hit> = hits.iter().filter(|hit| all[hit.entry].section == section).collect();
        if mine.is_empty() {
            continue;
        }
        let title = section.path();
        let mut g = div()
            .debug_selector(move || format!("settings-results-{}", section.title()))
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(div().px(px(10.)).text_size(px(crate::design::shape::ui_small())).font_weight(FontWeight::MEDIUM).text_color(color::settings::quiet()).child(title));
        for hit in mine {
            let label = all[hit.entry].label.clone();
            let marks: Vec<_> = hit.label_marks.iter().map(|r| (r.clone(), mark)).collect();
            let sel = format!("settings-hit-{}-{label}", section.title());
            let go = label.clone();
            g = g.child(
                pressable(div().id(("settings-hit", n)), h.settings(), &format!("settings-hit-{n}"), window, cx, move |h, window, cx| {
                    go_to(h, si, go.clone(), cx);
                    // The keys stay in the search, for the next match.
                    focus_search(h, window, cx);
                })
                    .debug_selector(move || sel.clone())
                    .px(px(10.))
                    .py(px(4.))
                    .rounded(px(crate::design::shape::radius()))
                    .text_size(px(crate::design::shape::ui_text()))
                    .text_color(color::settings::quiet())
                    .cursor_pointer()
                    .hover(|d| d.bg(color::settings::hover()).text_color(color::foreground()))
                    .child(StyledText::new(label).with_highlights(marks)),
            );
            n += 1;
        }
        list = list.child(g);
    }
    if keys > 0 {
        let q = query.to_string();
        list = list.child(
            pressable(div().id("settings-hit-shortcuts"), h.settings(), "settings-hit-shortcuts", window, cx, move |h, window, cx| {
                go_to_shortcuts(h, &q, cx);
                focus_search(h, window, cx);
            })
                .debug_selector(|| "settings-hit-shortcuts".into())
                .px(px(10.))
                .py(px(4.))
                .rounded(px(crate::design::shape::radius()))
                .text_size(px(crate::design::shape::ui_text()))
                .map(as_link)
                .hover(|d| d.bg(color::settings::hover()))
                .child(format!("{keys} shortcut{} in Shortcuts", if keys == 1 { "" } else { "s" })),
        );
    }
    if hits.is_empty() && keys == 0 {
        list = list.child(
            div()
                .debug_selector(|| "settings-results-none".into())
                .px(px(10.))
                .text_size(px(crate::design::shape::ui_small()))
                .text_color(color::settings::quiet())
                .child("No settings match."),
        );
    }
    list.into_any_element()
}

/// A link's look on this card: the text's colour, underlined (never the
/// accent, `color::settings`).
pub(crate) fn as_link<E: Styled>(e: E) -> E {
    e.text_color(color::foreground()).underline().cursor_pointer()
}

/// The search field, on top of the sections: in the boxes' colour, which
/// steps from the side in every theme.
fn search_box<H: SettingsHost>(h: &H, w: f32, window: &Window, cx: &mut Context<H>) -> Div {
    field_box(&h.settings().search_field, w, false, window, cx).bg(color::settings::group()).debug_selector(|| "settings-search".into())
}

/// The fields typed into.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    OllamaHost,
    /// The AI on this Mac's address (`local_ai`).
    LocalHost,
    Port,
    DeviceName,
    /// Claude Code's model, typed (`claude_model`).
    ClaudeModel,
    OpenRouterKey,
    OpenRouterModel,
    OpenRouterLimit,
}

/// Every field the card watches.
const FIELDS: &[Field] = &[
    Field::OllamaHost,
    Field::LocalHost,
    Field::Port,
    Field::DeviceName,
    Field::ClaudeModel,
    Field::OpenRouterKey,
    Field::OpenRouterModel,
    Field::OpenRouterLimit,
];

/// Any OpenRouter model, by its id: the menu's row and the field's words.
pub const OTHER_MODEL: &str = "Other model\u{2026}";
pub const CLAUDE_MODEL_ABOUT: &str = "From your next question, in Live too. A short name is the newest of its kind your account has. The model menu in the AI panel has the same list.";
pub const EFFORT_ABOUT: &str = "How long Claude thinks. Higher can answer better, but takes longer and uses more of your plan.";

/// What the field shows: a model typed there, not one with a button.
fn typed_model(model: &str) -> String {
    if crate::claude_model::SHORT.iter().any(|m| m.0 == model) { String::new() } else { model.to_string() }
}

#[path = "openrouter_settings.rs"]
pub mod openrouter_settings;

#[path = "settings_ai.rs"]
mod ai_page;

#[path = "help_page.rs"]
mod help_page;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OllamaTest {
    Idle,
    Testing,
    Found(Vec<crate::settings::OllamaModel>),
    Failed(String),
}

/// Asking the AI on this Mac for its models: at the address typed, or by
/// "Look on This Mac".
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LocalTest {
    Idle,
    Looking,
    /// Its address, and the models it has.
    Found(String, Vec<String>),
    Failed(String),
}

/// Where "Look on This Mac" asks, in turn: LM Studio's port, llama.cpp's
/// server's newer default, its older one. Only on the click.
pub const LOOK_PORTS: [u16; 3] = [1234, 9931, 8080];
pub const LOOKED_IN_VAIN: &str = "Nothing answered on this Mac at 1234, 9931 or 8080. Start the program\u{2019}s server, or type its address.";
/// How to start it, under its address. LM Studio 0.4.32 says Model Server,
/// Status and Library (seen 2026-12-29); its help pages still say
/// Developer, "Start server" and My Models (read 2026-12-31). So what to
/// look for is said first, and the names only help.
pub const LOCAL_START: &str = "In LM Studio, open the page for its server (Model Server, or Developer) and switch the server on (Status, or Start server).";
/// Why the model needs more room, and how much: `LOCAL_TAKES` for the
/// rules and the tools (a test counts them); the rest is for the note, what
/// the tools bring, and the answer.
pub const LOCAL_ROOM: &str = "Then give the model enough room. Limaci sends about 3,500 tokens (pieces of words) of instructions with each question, and your notes and the answer come on top. In LM Studio\u{2019}s list of your models (Library, or My Models), open the model\u{2019}s settings, set its context length to 16384 or more, and load the model again.";
#[cfg(test)]
pub const LOCAL_TAKES: usize = 3_500;
/// Under the AI on this Mac.
pub const LOCAL_ABOUT: &str = "Your questions, and the notes the assistant reads, go to this program. Limaci can\u{2019}t see what it does with them.";

#[cfg(test)]
thread_local! {
    /// The ports "Look on This Mac" asks in a test: free ones of its own,
    /// never the real programs'.
    pub static LOOK_PORTS_FOR_TESTS: std::cell::RefCell<Vec<u16>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn look_ports() -> Vec<u16> {
    #[cfg(test)]
    return LOOK_PORTS_FOR_TESTS.with(|p| p.borrow().clone());
    #[cfg(not(test))]
    LOOK_PORTS.to_vec()
}

/// The Account section's numbers (`SettingsHost::count_usage`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UsageState {
    /// Not asked for since the card opened.
    NotYet,
    Counting,
    Counted(crate::account::Usage),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Backup {
    Idle,
    Running,
    Done(String),
    /// What's shown, and the raw error behind Copy Details.
    Failed { shown: String, details: String },
}

impl Backup {
    /// A backup that failed with `error` (`backup_db`'s words, which
    /// removes its partial copy): plain words, and the disk's action only
    /// when the disk is full; the raw error only in Copy Details.
    pub fn failed(error: &str) -> Backup {
        // `backup_db` gives text, not an error code: SQLite's words for
        // SQLITE_FULL, or the system's for ENOSPC.
        let full = error.contains("database or disk is full") || error.contains("No space left on device") || error.contains("os error 28");
        let shown = if full {
            "Couldn\u{2019}t back up, so nothing was copied. Check there\u{2019}s room on the disk, then try again."
        } else if error.contains(learning_skills_store::BACKUP_KEPT_CHANGING) {
            // The copy's time limit passed (backup-copy-bounded.md).
            "Couldn\u{2019}t back up, because the library kept changing. Try again when nothing is syncing."
        } else {
            "Couldn\u{2019}t back up, so nothing was copied. Try again in a moment."
        };
        Backup::Failed { shown: shown.into(), details: crate::feedback::details("Backing up the library", error) }
    }
}

/// A paired phone, as listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Phone {
    pub id: String,
    pub name: String,
    pub last_seen: String,
}

pub struct SettingsState {
    pub open: bool,
    /// Into `SECTIONS`.
    pub section: usize,
    /// The settings of how the AI's work looks are shown (`look_changed`):
    /// settled as the card opens, so they stay while someone sets them back.
    ai_look: bool,
    /// As saved, read when the card opens and kept up to date.
    pub values: Settings,
    pub env: OllamaEnv,
    pub focus: FocusHandle,
    pub host_field: Entity<TextField>,
    pub local_field: Entity<TextField>,
    pub local: LocalTest,
    pub port_field: Entity<TextField>,
    pub name_field: Entity<TextField>,
    /// Settings › Shortcuts' search.
    pub shortcuts_field: Entity<TextField>,
    /// The search across every page, on top of the sections.
    pub search_field: Entity<TextField>,
    /// What it searches, made once for the settings as they are (making
    /// it draws every page; the Account page reads the library).
    search_index: std::cell::RefCell<Option<(Settings, Vec<Entry>)>>,
    /// The ⓘ open, by its key.
    pub info: Option<&'static str>,
    /// The pop-up open, by its key.
    menu: Option<&'static str>,
    /// The pop-up a press just closed, until that press is over: the same
    /// press, on its own button, doesn't open it again.
    menu_shut: Option<&'static str>,
    menu_scroll: ScrollHandle,
    /// Each control's focus, made as it's first drawn, so Tab reaches it.
    stops: std::cell::RefCell<HashMap<String, FocusHandle>>,
    /// OpenRouter has a key, as far as that's known without the Keychain
    /// (`openrouter_settings::used`, which reads the library).
    openrouter_used: bool,
    pub errors: HashMap<Field, String>,
    /// The steps under "How to Add Whisper" are shown, and whether its
    /// folder couldn't be opened.
    pub(crate) whisper_steps: bool,
    whisper_no_folder: bool,
    /// The last setting that couldn't be stored: its words, and what
    /// "Copy details" copies (`save_health`).
    not_saved: Option<(String, String)>,
    pub ollama: OllamaTest,
    /// Counts the questions to Ollama for its models: an answer from an
    /// address changed since doesn't count.
    ollama_n: usize,
    /// The Ollama model asked about (its address and name), and what
    /// Ollama said of it, once it has.
    ollama_model: Option<((String, String), Option<crate::ollama_room::Knows>)>,
    pub backup: Backup,
    pub usage: UsageState,
    claude_field: Entity<TextField>,
    pub openrouter: openrouter_settings::Row,
    scroll: ScrollHandle,
    /// The glide's smoothed end on the page (scroll-views-settle.md).
    pub(crate) pace: crate::design::paced_scroll::PacedScroll,
    /// "Installed" in the assistant list: looked for as the card opens.
    pub assistants_found: crate::assistants::Found,
}

impl SettingsState {
    pub fn new(cx: &mut App) -> Self {
        let field = |cx: &mut App, hint: &'static str| cx.new(|cx| TextField::new(cx).plain_marks().tab_stop().placeholder(hint));
        let scroll = ScrollHandle::new();
        Self {
            open: false,
            section: 0,
            ai_look: false,
            values: Settings::default(),
            env: OllamaEnv::default(),
            focus: cx.focus_handle(),
            host_field: field(cx, crate::ollama::DEFAULT_HOST),
            local_field: field(cx, "http://127.0.0.1:1234"),
            local: LocalTest::Idle,
            assistants_found: Default::default(),
            port_field: field(cx, "48000"),
            name_field: field(cx, "This Mac"),
            shortcuts_field: field(cx, "Search by name or key"),
            search_field: field(cx, "Search settings"),
            search_index: Default::default(),
            info: None,
            menu: None,
            menu_shut: None,
            menu_scroll: ScrollHandle::new(),
            stops: Default::default(),
            openrouter_used: false,
            errors: HashMap::new(),
            whisper_steps: false,
            whisper_no_folder: false,
            not_saved: None,
            ollama: OllamaTest::Idle,
            ollama_n: 0,
            ollama_model: None,
            backup: Backup::Idle,
            usage: UsageState::NotYet,
            claude_field: cx.new(|cx| TextField::new(cx).plain_marks().tab_stop().placeholder("claude-haiku-5-5")),
            openrouter: openrouter_settings::Row::new(cx),
            scroll: scroll.clone(),
            pace: crate::design::paced_scroll::PacedScroll::new(&scroll),
        }
    }

    /// The control `id`'s focus: a stop for Tab.
    pub(crate) fn stop(&self, id: &str, cx: &App) -> FocusHandle {
        self.stops.borrow_mut().entry(id.to_string()).or_insert_with(|| cx.focus_handle().tab_stop(true)).clone()
    }

    fn field(&self, f: Field) -> &Entity<TextField> {
        match f {
            Field::OllamaHost => &self.host_field,
            Field::LocalHost => &self.local_field,
            Field::Port => &self.port_field,
            Field::DeviceName => &self.name_field,
            Field::ClaudeModel => &self.claude_field,
            Field::OpenRouterKey => &self.openrouter.key_field,
            Field::OpenRouterModel => &self.openrouter.model_field,
            Field::OpenRouterLimit => &self.openrouter.limit_field,
        }
    }
}

/// Pictures of a page (`look_pixels_tests`): as if `provider` were chosen,
/// with the pop-up `menu` open. Stores nothing.
#[cfg(test)]
pub(crate) fn show_for_test<H: SettingsHost>(h: &mut H, provider: Provider, menu: Option<&'static str>, cx: &mut Context<H>) {
    let s = h.settings_mut();
    s.values.provider = provider;
    s.menu = menu;
    cx.notify();
}

/// What the popup needs of the view that keeps it.
pub trait SettingsHost: Sized + 'static {
    fn settings(&self) -> &SettingsState;
    fn settings_mut(&mut self) -> &mut SettingsState;
    /// The settings as saved now.
    fn load_settings(&self, cx: &App) -> Settings;
    /// `OLLAMA_HOST` and `OLLAMA_MODEL`.
    fn ollama_env(&self) -> OllamaEnv;
    /// Store `change`: first, so the page never shows what isn't stored.
    fn write_setting(&mut self, change: &Change) -> Result<(), crate::persistence::SaveFailure>;
    /// Make a stored `change` take effect.
    fn apply_setting(&mut self, change: &Change, window: &mut Window, cx: &mut Context<Self>);
    fn paired_phones(&self) -> Vec<Phone>;
    /// While sync with iPhone is on: this Mac's line and what Copy takes
    /// (`this_mac::line`).
    fn this_mac(&self, _cx: &App) -> Option<(String, String)> {
        None
    }
    fn remove_paired_phone(&mut self, id: &str, cx: &mut Context<Self>);
    fn library_path(&self) -> PathBuf;
    fn show_library(&mut self, cx: &mut Context<Self>);
    /// Start a backup; it reports in `settings_mut().backup`.
    fn back_up(&mut self, cx: &mut Context<Self>);
    /// Count the Account section's numbers off the main thread; they're
    /// put in `settings_mut().usage` when done.
    fn count_usage(&mut self, cx: &mut Context<Self>);
    /// The Account section once there's a server (`account_page`); `None`:
    /// as it was before.
    fn account_page(&self, _window: &Window, _cx: &mut Context<Self>) -> Option<crate::account_page::Page> {
        None
    }
    /// What the AI did that no chat here shows, with each one's Undo
    /// (`ai_activity`); `None`: nothing.
    fn other_ai_changes(&self, _cx: &mut Context<Self>) -> Option<AnyElement> {
        None
    }
    /// The instructions the AI chosen gets (`ai_instructions`); none while
    /// none is chosen.
    fn ai_told(&self) -> Vec<crate::ai_instructions::Part> {
        Vec::new()
    }
    /// A newer version to offer in About, if the daily check found one.
    fn update_offer(&self) -> Option<crate::update_check::Offer> {
        None
    }
    /// The Welcome note, for Help's row to it; `None`: it's gone.
    fn welcome_note(&self, _cx: &App) -> Option<learning_skills_core::DocId> {
        None
    }
    /// Open a note, the card closed.
    fn open_note(&mut self, _id: learning_skills_core::DocId, _window: &mut Window, _cx: &mut Context<Self>) {}
    /// The card closed: the focus goes back.
    fn settings_closed(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {}
    /// Settings is open and what had the keys is gone: to the card.
    fn keys_lost(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let card = self.settings().focus.clone();
        if !card.contains_focused(window, cx) {
            window.focus(&card, cx);
        }
    }
    /// One of Ollama's cloud models was chosen: say where the text goes.
    fn cloud_model_chosen(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {}
    /// The licences file in the app's bundle, if it's there.
    fn licences_file(&self) -> Option<PathBuf> {
        std::env::current_exe().ok().and_then(|exe| bundled_licences(&exe))
    }
    /// Open `path` in the app the system uses for it.
    fn open_file(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        cx.open_with_system(path);
    }
    /// The folder the old vault's files no note named were copied to,
    /// once there is one (vault-attachments.md).
    fn old_vault_folder(&self) -> Option<PathBuf> {
        None
    }
    /// The "Couldn't bring over" list: each line's note title (if it's in
    /// a note) and what it says. Shown on this Mac only.
    fn old_vault_left(&self, _cx: &App) -> Vec<(Option<String>, String)> {
        Vec::new()
    }
}

/// The fields' Return, Esc and focus loss, to the host. Once, with the
/// window.
pub fn watch<H: SettingsHost>(state: &SettingsState, window: &mut Window, cx: &mut Context<H>) -> Vec<Subscription> {
    let mut subs = Vec::new();
    for &f in FIELDS {
        let field = state.field(f).clone();
        subs.push(cx.subscribe_in(&field, window, move |h: &mut H, _, ev: &TextFieldEvent, window, cx| match ev {
            TextFieldEvent::Submit { .. } => commit(h, f, window, cx),
            TextFieldEvent::Cancel => close_settings(h, window, cx),
            TextFieldEvent::Changed => {}
        }));
        let focus = field.read(cx).focus_handle(cx);
        subs.push(cx.on_blur(&focus, window, move |h: &mut H, window, cx| {
            if h.settings().open {
                commit(h, f, window, cx);
            }
        }));
    }
    // The Shortcuts page's search, and the one across every page: the
    // list follows each key typed.
    for (field, across) in [(state.shortcuts_field.clone(), false), (state.search_field.clone(), true)] {
        subs.push(cx.subscribe_in(&field, window, move |h: &mut H, _, ev: &TextFieldEvent, window, cx| match ev {
            TextFieldEvent::Cancel => escape(h, window, cx),
            TextFieldEvent::Submit { .. } if across => go_to_first(h, cx),
            TextFieldEvent::Changed | TextFieldEvent::Submit { .. } => cx.notify(),
        }));
    }
    // A control that had the keys is gone (Remove, a link to another page):
    // back to the card, or ↑ ↓ and Esc would do nothing. After a closed
    // menu's own giving back, which comes with the same news.
    subs.push(cx.on_focus_lost(window, |_: &mut H, window, cx| {
        cx.defer_in(window, |h: &mut H, window, cx| {
            if h.settings().open {
                h.keys_lost(window, cx);
            }
        });
    }));
    subs
}

/// Open the card, on `section` or the one shown last.
pub fn open_settings<H: SettingsHost>(h: &mut H, section: Option<Section>, window: &mut Window, cx: &mut Context<H>) {
    let values = h.load_settings(cx);
    let env = h.ollama_env();
    let s = h.settings_mut();
    if let Some(i) = section.map(place) {
        if s.section != i {
            // As `select`: another page starts at its top.
            s.scroll.set_offset(point(px(0.), px(0.)));
            s.pace.stop();
        }
        s.section = i;
    }
    // Opened again while it's open (⌘, on the page): as it was.
    s.ai_look = (s.open && s.ai_look) || look_changed(&values);
    s.open = true;
    s.info = None;
    s.menu = None;
    s.search_index.take();
    if !cfg!(test) {
        s.assistants_found = crate::assistants::found();
    }
    s.errors.clear();
    s.ollama = OllamaTest::Idle;
    s.ollama_model = None;
    s.local = LocalTest::Idle;
    s.backup = Backup::Idle;
    s.usage = UsageState::NotYet;
    let texts = [
        (s.host_field.clone(), values.ollama_host.clone()),
        (s.local_field.clone(), values.local_host.clone()),
        (s.port_field.clone(), values.port.map(|p| p.to_string()).unwrap_or_default()),
        (s.name_field.clone(), values.device_name.clone()),
        (s.claude_field.clone(), typed_model(&values.claude_model)),
    ];
    s.values = values;
    s.env = env;
    let focus = s.focus.clone();
    for (field, text) in texts {
        field.update(cx, |f, cx| f.set_text(&text, cx));
    }
    window.focus(&focus, cx);
    openrouter_settings::opened(h, cx);
    openrouter_settings::note_used(h);
    openrouter_settings::look(h, window, cx);
    look_at_ollamas_model(h, cx);
    count_if_shown(h, cx);
    cx.notify();
}

/// On the Account section, its numbers are asked for (once a card open).
fn count_if_shown<H: SettingsHost>(h: &mut H, cx: &mut Context<H>) {
    let s = h.settings_mut();
    if SECTIONS[s.section] == Section::Account && s.usage == UsageState::NotYet {
        s.usage = UsageState::Counting;
        h.count_usage(cx);
    }
}

/// Esc: the search across pages cleared first, while it has words; then
/// the card closed.
fn escape<H: SettingsHost>(h: &mut H, window: &mut Window, cx: &mut Context<H>) {
    if h.settings_mut().menu.take().is_some() {
        // A pop-up open, the keys elsewhere (in it, Esc is its own).
        cx.notify();
        return;
    }
    if let Some(key) = h.settings_mut().info.take() {
        // An ⓘ open: it closes, the keys back on it.
        let f = h.settings().stop(&format!("info-{key}"), cx);
        window.focus(&f, cx);
        cx.notify();
        return;
    }
    let field = h.settings().search_field.clone();
    if field.read(cx).text().trim().is_empty() {
        return close_settings(h, window, cx);
    }
    field.update(cx, |f, cx| f.set_text("", cx));
    cx.notify();
}

/// ⌘F: the keys to the search across pages.
fn focus_search<H: SettingsHost>(h: &mut H, window: &mut Window, cx: &mut Context<H>) {
    let f = h.settings().search_field.read(cx).focus_handle(cx);
    window.focus(&f, cx);
    cx.notify();
}

/// Close the card: what's typed and valid is saved first.
pub fn close_settings<H: SettingsHost>(h: &mut H, window: &mut Window, cx: &mut Context<H>) {
    GO_TO.with(|g| g.borrow_mut().take());
    if !h.settings().open {
        return;
    }
    for &f in FIELDS {
        commit(h, f, window, cx);
    }
    h.settings_mut().open = false;
    h.settings_closed(window, cx);
    cx.notify();
}

/// Make `c`, if it changes anything: stored first, then shown and in
/// effect. If it can't be stored, the page shows what is (so what's in
/// force), and says so. Whether it was stored.
fn change<H: SettingsHost>(h: &mut H, c: Change, window: &mut Window, cx: &mut Context<H>) -> bool {
    let next = h.settings().values.clone().with(&c);
    if next == h.settings().values {
        return true;
    }
    if let Err(f) = h.write_setting(&c) {
        let stored = h.load_settings(cx);
        let s = h.settings_mut();
        s.values = stored;
        s.not_saved = Some((crate::save_health::setting_words(f.kind).to_string(), crate::feedback::details("Saving a setting", &f.raw)));
        cx.notify();
        return false;
    }
    let s = h.settings_mut();
    s.values = next;
    s.not_saved = None;
    h.apply_setting(&c, window, cx);
    if matches!(c, Change::OllamaHost(_)) {
        // The models were the other address's.
        let s = h.settings_mut();
        s.ollama = OllamaTest::Idle;
        s.ollama_n += 1;
    }
    if matches!(c, Change::Provider(Provider::OpenRouter)) {
        openrouter_settings::look(h, window, cx);
    }
    look_at_ollamas_model(h, cx);
    cx.notify();
    true
}

/// The field's text, checked: saved if it's valid and new, else its error
/// shown.
fn commit<H: SettingsHost>(h: &mut H, f: Field, window: &mut Window, cx: &mut Context<H>) {
    let text = h.settings().field(f).read(cx).text().to_string();
    let checked = match f {
        Field::OllamaHost => {
            if h.settings().env.host.is_some() {
                return;
            }
            check_ollama_host(&text).map(Change::OllamaHost)
        }
        Field::LocalHost => {
            if text.trim().is_empty() {
                // Nothing typed is none (and an address can be taken away).
                Ok(Change::LocalHost(String::new()))
            } else {
                crate::local_ai::check_address(&text).map(Change::LocalHost)
            }
        }
        Field::Port => {
            if text.trim().is_empty() && h.settings().values.port.is_none() {
                return;
            }
            check_port(&text).map(Change::Port)
        }
        Field::DeviceName => check_device_name(&text).map(Change::DeviceName),
        // An empty field leaves what the buttons chose.
        Field::ClaudeModel => {
            if text.trim().is_empty() && typed_model(&h.settings().values.claude_model).is_empty() {
                h.settings_mut().errors.remove(&f);
                return;
            }
            crate::claude_model::check(&text).map(Change::ClaudeModel)
        }
        Field::OpenRouterKey | Field::OpenRouterModel | Field::OpenRouterLimit => return openrouter_settings::commit(h, f, window, cx),
    };
    match checked {
        Ok(c) => {
            if h.settings_mut().errors.remove(&f).is_some() {
                cx.notify();
            }
            // Not stored: the typed text stays, and its line says so.
            if !change(h, c, window, cx) {
                h.settings_mut().errors.insert(f, crate::save_health::FIELD_NOT_SAVED.into());
            }
        }
        Err(e) => {
            h.settings_mut().errors.insert(f, e);
            cx.notify();
        }
    }
}

/// ↑ ↓: the page above or below in the list. From a page under another,
/// its page's neighbours.
fn step<H: SettingsHost>(h: &mut H, dir: isize, cx: &mut Context<H>) {
    let pages: Vec<usize> = listed().map(|(i, _)| i).collect();
    let now = place(SECTIONS[h.settings().section].in_list());
    let at = pages.iter().position(|&i| i == now).unwrap_or(0);
    select(h, pages[(at as isize + dir).clamp(0, pages.len() as isize - 1) as usize], cx);
}

/// Page Up / Page Down (`pages` -1 or 1), Home and End (`None`: the top,
/// `Some(f32::MAX)` the end): the page scrolls, a little less than its
/// height at a time, so a line stays in view.
fn scroll_page<H: SettingsHost>(h: &mut H, pages: Option<f32>, cx: &mut Context<H>) {
    let s = &h.settings().scroll;
    let max = f32::from(s.max_offset().y);
    let now = -f32::from(s.offset().y);
    let to = match pages {
        None => 0.,
        Some(p) if p == f32::MAX => max,
        Some(p) => now + p * (f32::from(s.bounds().size.height) - 40.).max(40.),
    };
    s.set_offset(point(px(0.), px(-to.clamp(0., max))));
    cx.notify();
}

fn select<H: SettingsHost>(h: &mut H, i: usize, cx: &mut Context<H>) {
    // A match's scroll waiting for a row not drawn: not for this page.
    GO_TO.with(|g| g.borrow_mut().take());
    let s = h.settings_mut();
    s.info = None;
    s.menu = None;
    if s.section != i {
        // Another page starts at its top, and a glide on the old one ends.
        s.scroll.set_offset(point(px(0.), px(0.)));
        s.pace.stop();
    }
    s.section = i;
    count_if_shown(h, cx);
    cx.notify();
}

/// Under the address, for `http://` to another computer.
pub const PLAIN_HTTP: &str = "Your text crosses your network unprotected.";

/// Where Ollama at `host` runs, as the Account section says it: "on
/// this Mac" only for this Mac itself, otherwise the address.
pub fn ollama_where(host: &str) -> String {
    if crate::helper_check::is_local(host) {
        "Ollama, on this Mac".to_string()
    } else {
        format!("Ollama, at {host}")
    }
}

/// `host` is plain `http://` to another computer.
fn plain_http(host: &str) -> bool {
    host.trim().to_ascii_lowercase().starts_with("http://") && !crate::helper_check::is_local(host.trim())
}

/// "Test": the models Ollama has, or why it can't be reached (after at
/// most `OLLAMA_TEST_TIMEOUT`), in the background.
fn test_ollama<H: SettingsHost>(h: &mut H, cx: &mut Context<H>) {
    let s = h.settings_mut();
    let host = match s.env.host.clone() {
        Some(env) => env,
        None => {
            let typed = s.host_field.read(cx).text().to_string();
            match check_ollama_host(&typed) {
                Ok(v) if v.is_empty() => crate::ollama::DEFAULT_HOST.to_string(),
                Ok(v) => v,
                Err(e) => {
                    s.ollama = OllamaTest::Failed(e);
                    cx.notify();
                    return;
                }
            }
        }
    };
    s.ollama = OllamaTest::Testing;
    s.ollama_n += 1;
    let n = s.ollama_n;
    cx.notify();
    cx.spawn(async move |this, cx| {
        let got = cx.background_executor().spawn(async move { ollama_models(&host, OLLAMA_TEST_TIMEOUT) }).await;
        let _ = this.update(cx, |h: &mut H, cx| {
            if h.settings().ollama_n != n {
                return;
            }
            h.settings_mut().ollama = match got {
                Ok(models) => OllamaTest::Found(models),
                Err(e) => OllamaTest::Failed(e),
            };
            // It answers now: its model is asked about again, if it didn't.
            let s = h.settings_mut();
            if matches!(s.ollama, OllamaTest::Found(_)) && matches!(s.ollama_model, Some((_, None))) {
                s.ollama_model = None;
                look_at_ollamas_model(h, cx);
            }
            cx.notify();
        });
    })
    .detach();
}

/// With Ollama chosen, what its model can do, for the rows about it: asked
/// once for each address and model, in the background.
fn look_at_ollamas_model<H: SettingsHost>(h: &mut H, cx: &mut Context<H>) {
    let s = h.settings_mut();
    if s.values.provider != Provider::Ollama {
        return;
    }
    let asked = (s.env.host(&s.values), s.env.model(&s.values));
    if s.ollama_model.as_ref().is_some_and(|(of, _)| *of == asked) {
        return;
    }
    s.ollama_model = Some((asked.clone(), None));
    // Tests ask only their own stand-in, never an Ollama that's there.
    if cfg!(test) && (asked.0 == crate::ollama::DEFAULT_HOST || !asked.0.starts_with("http://127.0.0.1:")) {
        return;
    }
    cx.spawn(async move |this, cx| {
        let (host, model) = asked.clone();
        let got = cx.background_executor().spawn(async move { crate::ollama_room::about(&host, &model) }).await;
        let _ = this.update(cx, |h: &mut H, cx| {
            let s = h.settings_mut();
            // Another was chosen since.
            if let Some((of, knows)) = &mut s.ollama_model
                && *of == asked
            {
                *knows = got;
                s.search_index.take();
                cx.notify();
            }
        });
    })
    .detach();
}

/// "Test" for the AI on this Mac: its models, at the address typed.
fn test_local<H: SettingsHost>(h: &mut H, window: &mut Window, cx: &mut Context<H>) {
    commit(h, Field::LocalHost, window, cx);
    let s = h.settings_mut();
    let typed = s.local_field.read(cx).text().to_string();
    let base = match crate::local_ai::check_address(&typed) {
        Ok(b) => b,
        Err(e) => {
            s.local = LocalTest::Failed(e);
            cx.notify();
            return;
        }
    };
    s.local = LocalTest::Looking;
    cx.notify();
    cx.spawn(async move |this, cx| {
        let got = cx.background_executor().spawn(async move { crate::local_ai::models(&base).map(|m| (base, m)) }).await;
        let _ = this.update(cx, |h: &mut H, cx| {
            h.settings_mut().local = match got {
                Ok((base, models)) => LocalTest::Found(base, models),
                Err(e) => LocalTest::Failed(e),
            };
            cx.notify();
        });
    })
    .detach();
}

/// "Look on This Mac": `LOOK_PORTS` on 127.0.0.1 in turn, the first that
/// answers with models taken as the address. Only on the click.
fn look_on_this_mac<H: SettingsHost>(h: &mut H, cx: &mut Context<H>) {
    h.settings_mut().local = LocalTest::Looking;
    cx.notify();
    let ports = look_ports();
    cx.spawn(async move |this, cx| {
        let got = cx
            .background_executor()
            .spawn(async move {
                ports.into_iter().find_map(|p| {
                    let base = format!("http://127.0.0.1:{p}");
                    crate::local_ai::models(&base).ok().map(|m| (base, m))
                })
            })
            .await;
        let _ = this.update(cx, |h: &mut H, cx| {
            match got {
                Some((base, models)) => {
                    h.settings_mut().local_field.update(cx, |f, cx| f.set_text(&base, cx));
                    h.settings_mut().local = LocalTest::Found(base, models);
                }
                None => h.settings_mut().local = LocalTest::Failed(LOOKED_IN_VAIN.into()),
            }
            cx.notify();
        });
    })
    .detach();
}

/// The card, over the whole window. A click outside it closes it.
pub fn render<H: SettingsHost>(h: &H, window: &Window, cx: &mut Context<H>) -> AnyElement {
    let s = h.settings();
    let view = window.viewport_size();
    let narrow = dialog::is_narrow(view);
    let (_, card_h) = dialog::card_size(view);
    let section = SECTIONS[s.section.min(SECTIONS.len() - 1)];

    let body = div()
        .id("settings-pane")
        .debug_selector(|| "settings-pane".into())
        .track_scroll(&s.scroll)
        .flex_1()
        .min_w_0()
        .min_h_0()
        .overflow_y_scroll()
        .px(px(24.))
        .py(px(18.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(px(4.))
                // Opened from another page: the way back to it.
                .children(section.parent().map(|p| {
                    pressable(div().id("settings-back"), s, "settings-back", window, cx, move |h, window, cx| open_page(h, p, None, window, cx))
                        .debug_selector(|| "settings-back".into())
                        .ml(px(-4.))
                        .pr(px(6.))
                        .flex()
                        .items_center()
                        .gap(px(2.))
                        .rounded(px(crate::design::shape::radius()))
                        .text_size(px(crate::design::shape::ui_text()))
                        .text_color(color::muted_foreground())
                        .cursor_pointer()
                        .hover(|d| d.bg(color::settings::group_hover()).text_color(color::foreground()))
                        .child(crate::design::icon("chevron-left", 16., color::muted_foreground()))
                        .child(p.title())
                }))
                .child(div().debug_selector(|| "settings-title".into()).text_size(px(crate::design::shape::dialog_title())).font_weight(FontWeight::SEMIBOLD).child(section.title())),
        )
        // A setting that couldn't be stored: said at the top of the page.
        .children(s.not_saved.clone().map(|(words, details)| {
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(error("setting-not-saved", &words))
                .child(
                    link(s, "setting-not-saved-copy", "Copy details", window, cx, move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(details.clone()))),
                )
        }))
        .children(section_body(h, section, window, cx))
        // Where the page ends: the tests check it can be reached.
        .child(div().debug_selector(|| "settings-end".into()).flex_none().h(px(1.)));
    // The page and its scroll bar (the app's own, over the page's right
    // edge); the sections beside it stay put.
    let body = div()
        .relative()
        .flex()
        .flex_1()
        .min_w_0()
        .min_h_0()
        // Before the page, so the offset it sets is the one the page is
        // laid out with this frame.
        .child(s.pace.element(|_, _, _| {}))
        .child(body)
        .child(crate::design::scroll::bar("settings-bar", s.scroll.clone()));

    dialog::backdrop()
        .on_mouse_down(MouseButton::Left, cx.listener(|h, _, window, cx| close_settings(h, window, cx)))
        .child(
            dialog::card("settings-card", view)
                .h(px(card_h))
                .rounded(px(CARD_R))
                .bg(color::settings::side())
                .key_context(CONTEXT)
                .track_focus(&s.focus)
                .on_action(cx.listener(|h, _: &SettingsUp, _, cx| step(h, -1, cx)))
                .on_action(cx.listener(|h, _: &SettingsDown, _, cx| step(h, 1, cx)))
                .on_action(cx.listener(|h, _: &CloseSettings, window, cx| escape(h, window, cx)))
                .on_action(cx.listener(|h, _: &SettingsSearch, window, cx| focus_search(h, window, cx)))
                .on_action(cx.listener(|h, _: &SettingsNextStop, window, cx| next_stop(h, false, window, cx)))
                .on_action(cx.listener(|h, _: &SettingsPrevStop, window, cx| next_stop(h, true, window, cx)))
                .on_action(cx.listener(|h, _: &SettingsPageUp, _, cx| scroll_page(h, Some(-1.), cx)))
                .on_action(cx.listener(|h, _: &SettingsPageDown, _, cx| scroll_page(h, Some(1.), cx)))
                .on_action(cx.listener(|h, _: &SettingsTop, _, cx| scroll_page(h, None, cx)))
                .on_action(cx.listener(|h, _: &SettingsBottom, _, cx| scroll_page(h, Some(f32::MAX), cx)))
                .map(|card| {
                    let query = s.search_field.read(cx).text().to_string();
                    let searching = !query.trim().is_empty();
                    if narrow {
                        // The pages at the top here, the sheet under them.
                        let top = div()
                            .flex()
                            .flex_col()
                            .flex_none()
                            .child(div().px(px(10.)).pt(px(8.)).child(search_box(h, 240., window, cx)))
                            .when(!searching, |c| c.child(tabs(place(section.in_list()), cx)))
                            .when(searching, |c| c.child(div().flex().flex_col().max_h(px(220.)).py(px(8.)).child(results(h, &query, window, cx))));
                        card.child(top).child(if crate::flat::on() { flat_page(body, true) } else { sheet(body).mx(px(SHEET_EDGE)) })
                    } else {
                        let side = div()
                            .w(px(SECTIONS_W))
                            .flex_none()
                            .flex()
                            .flex_col()
                            .min_h_0()
                            .child(div().px(px(8.)).pt(px(8.)).child(search_box(h, SECTIONS_W - 16., window, cx)))
                            .child(if searching {
                                div().flex().flex_col().flex_1().min_h_0().py(px(8.)).child(results(h, &query, window, cx)).into_any_element()
                            } else {
                                section_list(place(section.in_list()), cx)
                            });
                        card.child(div().flex().flex_1().min_h_0().child(side).child(if crate::flat::on() { flat_page(body, false) } else { sheet(body).mt(px(SHEET_EDGE)).mr(px(SHEET_EDGE)) }))
                    }
                }),
        )
        .into_any_element()
}

/// Settings' own corners (other dialogs keep `shape::dialog_r`), the
/// sheet's distance from its edges, and the sheet's corners: as much
/// rounder outside as the gap between them, so both curves run along.
const CARD_R: f32 = 18.;
const SHEET_EDGE: f32 = 8.;
const SHEET_R: f32 = CARD_R - SHEET_EDGE;

/// The page in the flat layout: to the card's edges, one line between it
/// and the list beside it, or the tabs above it.
fn flat_page(body: Div, under_tabs: bool) -> Div {
    // Inside the card's own line.
    let r = px(CARD_R - 1.);
    div()
        .debug_selector(|| "settings-sheet".into())
        .flex()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .bg(color::settings::page())
        .border_color(color::flat_line())
        .rounded_br(r)
        .map(|d| if under_tabs { d.border_t_1().rounded_bl(r) } else { d.border_l_1().rounded_tr(r) })
        .child(body)
}

/// The page's sheet, floating on the card's ground.
fn sheet(body: Div) -> Div {
    div()
        .debug_selector(|| "settings-sheet".into())
        .flex()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .mb(px(SHEET_EDGE))
        .rounded(px(SHEET_R))
        .bg(color::settings::page())
        .shadow(crate::design::shadow::sheet())
        .child(body)
}

/// A row of the list: its height, its corners, its icon, and the gap to
/// its words.
const SECTION_H: f32 = 32.;
const SECTION_R: f32 = 8.;
const SECTION_ICON: f32 = 16.;
const SECTION_GAP: f32 = 8.;
/// The hover group of a row: its icon follows its words' colour.
const SECTION_ROW: &str = "settings-section-row";

fn section_icon(name: &'static str, on: bool) -> Svg {
    let c = if on { color::foreground() } else { color::settings::quiet() };
    crate::design::icon(name, SECTION_ICON, c).group_hover(SECTION_ROW, |d| d.text_color(color::foreground()))
}

/// The page chosen, in the list or a tab: the selected colour and a small
/// shadow.
fn chosen_page<E: Styled>(d: E) -> E {
    d.bg(color::settings::selected()).shadow(crate::design::shadow::rest()).font_weight(FontWeight::MEDIUM)
}

fn section_list<H: SettingsHost>(selected: usize, cx: &mut Context<H>) -> AnyElement {
    div()
        .id("settings-sections")
        .debug_selector(|| "settings-sections".into())
        .w(px(SECTIONS_W))
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(2.))
        .p(px(8.))
        .children(listed().map(|(i, sec)| {
            let on = i == selected;
            div()
                .id(sec.selector())
                .debug_selector(|| sec.selector().into())
                .group(SECTION_ROW)
                .h(px(SECTION_H))
                .flex()
                .items_center()
                .gap(px(SECTION_GAP))
                .px(px(10.))
                .rounded(px(SECTION_R))
                .text_size(px(crate::design::shape::ui_text()))
                .cursor_pointer()
                .when(on, chosen_page)
                // The hover is weaker than the selected colour.
                .when(!on, |d| d.text_color(color::settings::quiet()).hover(|d| d.bg(color::settings::hover()).text_color(color::foreground())))
                .on_click(cx.listener(move |h, _, _, cx| select(h, i, cx)))
                .child(section_icon(sec.icon(), on))
                .child(div().debug_selector(move || format!("{}-words", sec.selector())).child(sec.title()))
        }))
        .into_any_element()
}

/// The list as tabs, on as many lines as they need: each is in view.
fn tabs<H: SettingsHost>(selected: usize, cx: &mut Context<H>) -> AnyElement {
    div()
        .id("settings-tabs")
        .debug_selector(|| "settings-tabs".into())
        .flex()
        .flex_wrap()
        .flex_none()
        .gap(px(2.))
        .px(px(10.))
        .py(px(8.))
        .children(listed().map(|(i, sec)| {
            let on = i == selected;
            div()
                .id(sec.selector())
                .debug_selector(move || sec.selector().into())
                .flex_none()
                .px(px(10.))
                .py(px(4.))
                .rounded(px(SECTION_R))
                .text_size(px(crate::design::shape::ui_text()))
                .cursor_pointer()
                .when(on, chosen_page)
                // The hover is weaker than the selected colour.
                .when(!on, |d| d.text_color(color::settings::quiet()).hover(|d| d.bg(color::settings::hover()).text_color(color::foreground())))
                .on_click(cx.listener(move |h, _, _, cx| select(h, i, cx)))
                .child(sec.title())
        }))
        .into_any_element()
}

// ---- the parts of a section ----

/// Around what has the keys: a line of the text's colour, a gap inside it
/// so it shows on a switch that's on too. Drawn as shadows, which are full
/// boxes behind the control, so the gap's covers the line's middle.
fn focus_ring<E: Styled>(d: E) -> E {
    use crate::design::shadow::ring;
    d.shadow(vec![ring(color::settings::mark(), 3.5), ring(color::settings::page(), 2.)])
}

/// `d` as something to press: by a click, or by Return or Space while it
/// has the keys (Tab reaches it; `id` names its stop). The ring shows for
/// someone at the keyboard, not after a click.
pub(crate) fn pressable<H: SettingsHost>(
    d: Stateful<Div>,
    s: &SettingsState,
    id: &str,
    window: &Window,
    cx: &mut Context<H>,
    f: impl Fn(&mut H, &mut Window, &mut Context<H>) + 'static,
) -> Stateful<Div> {
    let focus = s.stop(id, cx);
    let f = Rc::new(f);
    let by_key = f.clone();
    follow(d.track_focus(&focus), focus.is_focused(window), !id.starts_with("settings-hit"))
        .when(focus.is_focused(window) && window.last_input_was_keyboard(), focus_ring)
        // A key's click comes when it's let go; here it's the press.
        .on_click(cx.listener(move |h, ev: &ClickEvent, window, cx| {
            if !matches!(ev, ClickEvent::Keyboard(_)) {
                f(h, window, cx)
            }
        }))
        .on_key_down(cx.listener(move |h, ev: &KeyDownEvent, window, cx| {
            if matches!(ev.keystroke.key.as_str(), "enter" | "space") && !ev.keystroke.modifiers.modified() {
                if !ev.is_held {
                    by_key(h, window, cx);
                }
                cx.stop_propagation();
            }
        }))
}

/// A setting on one line: its name on the left (`about` small under it,
/// where someone needs it to choose), its control on the right.
pub(crate) fn row(label: &str, about: Option<&str>, control: impl IntoElement) -> Div {
    row_found(label, "", about, control)
}

/// `row`, found in the search by `words` too: its old names, and what was
/// said about it before.
pub(crate) fn row_found(label: &str, words: &str, about: Option<&str>, control: impl IntoElement) -> Div {
    let found = format!("{}\n{words}", about.unwrap_or(""));
    line(label, &found, about.map(|a| small(a).into_any_element()), None, control)
}

/// A row with an ⓘ beside its name, `key`'s, that shows `full`; `short` is
/// its second line, or nothing.
#[allow(clippy::too_many_arguments)]
fn row_info<H: SettingsHost>(
    s: &SettingsState,
    key: &'static str,
    label: &str,
    words: &str,
    short: &'static str,
    full: impl Into<SharedString>,
    control: impl IntoElement,
    window: &Window,
    cx: &mut Context<H>,
) -> Div {
    #[cfg(test)]
    SHORTS.with(|v| v.borrow_mut().push((key, short)));
    let full = full.into();
    let found = format!("{short}\n{full}\n{words}");
    let about = (!short.is_empty()).then(|| small(short).debug_selector(move || format!("info-short-{key}")).into_any_element());
    line(label, &found, about, Some(info(s, key, full, window, cx)), control)
}

/// What every row is: `found` is all the search finds it by besides its
/// name, `beside` goes after the name.
fn line(label: &str, found: &str, about: Option<AnyElement>, beside: Option<AnyElement>, control: impl IntoElement) -> Div {
    #[cfg(test)]
    SHOWN.with(|s| s.borrow_mut().push(label.to_string()));
    as_setting(div(), label, Some(found))
        .relative()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(16.))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .text_size(px(crate::design::shape::ui_text()))
                        .child(div().min_w_0().child(label.to_string()))
                        .children(beside),
                )
                .children(about),
        )
        .child(div().flex().flex_none().justify_end().max_w(relative(0.62)).child(control))
}

/// A row with more under it: an error, a note, a list.
pub(crate) fn under(row: impl IntoElement, more: impl IntoIterator<Item = AnyElement>) -> Div {
    div().flex().flex_col().gap(px(4.)).child(row).children(more)
}

/// A row that opens a page under this one (that page's `parent` gives it
/// its way back): the whole row is pressed, an arrow at its end.
#[allow(clippy::too_many_arguments)]
fn row_to<H: SettingsHost>(s: &SettingsState, id: &'static str, label: &str, words: &str, about: Option<&str>, to: Section, window: &Window, cx: &mut Context<H>) -> AnyElement {
    let arrow = crate::design::icon("chevron-right", 16., color::muted_foreground());
    pressable(div().id(id), s, id, window, cx, move |h, window, cx| open_page(h, to, None, window, cx))
        .debug_selector(move || id.into())
        .rounded(px(crate::design::shape::radius()))
        .cursor_pointer()
        .hover(|d| d.bg(color::settings::group_hover()))
        .child(row_found(label, words, about, arrow))
        .into_any_element()
}

type Go<H> = Rc<dyn Fn(&mut H, &mut Window, &mut Context<H>)>;

/// One entry of a pop-up: what it's called, and what choosing it does
/// (nothing: it's only said, greyed).
struct Pick<H> {
    id: SharedString,
    label: SharedString,
    on: bool,
    detail: Option<SharedString>,
    hint: Option<&'static str>,
    go: Option<Go<H>>,
}

impl<H> Pick<H> {
    fn new(id: impl Into<SharedString>, label: impl Into<SharedString>, on: bool, go: impl Fn(&mut H, &mut Window, &mut Context<H>) + 'static) -> Self {
        Pick { id: id.into(), label: label.into(), on, detail: None, hint: None, go: Some(Rc::new(go)) }
    }
    /// A line between two groups.
    fn rule() -> Self {
        Pick::said("", "")
    }
    /// Said in the menu, not to be chosen.
    fn said(id: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Pick { id: id.into(), label: label.into(), on: false, detail: None, hint: None, go: None }
    }
    fn detail(mut self, text: impl Into<SharedString>) -> Self {
        self.detail = Some(text.into());
        self
    }
}

/// The value of a setting as a quiet pop-up: `value` and a small arrow; a
/// press (or Return, Space) opens the menu of `picks`, the chosen one
/// ticked. `opened` runs as it opens (asking a program for its models).
#[allow(clippy::too_many_arguments)]
fn popup<H: SettingsHost>(
    s: &SettingsState,
    key: &'static str,
    value: impl Into<SharedString>,
    picks: Vec<Pick<H>>,
    opened: impl Fn(&mut H, &mut Window, &mut Context<H>) + 'static,
    window: &Window,
    cx: &mut Context<H>,
) -> AnyElement {
    let id = SharedString::from(format!("menu-{key}"));
    let focus = s.stop(&id, cx);
    let open = s.menu == Some(key);
    let toggle = Rc::new(move |h: &mut H, window: &mut Window, cx: &mut Context<H>| {
        let s = h.settings_mut();
        // The press that closed it: that's all it does.
        if s.menu_shut == Some(key) {
            return;
        }
        if s.menu.take() != Some(key) {
            s.menu = Some(key);
            s.info = None;
            s.menu_scroll = ScrollHandle::new();
            opened(h, window, cx);
        }
        cx.notify();
    });
    let by_key = toggle.clone();
    let sel = id.clone();
    let button = div()
        .id(id.clone())
        .debug_selector(move || sel.to_string())
        .track_focus(&focus)
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(4.))
        .pl(px(8.))
        .pr(px(4.))
        .py(px(3.))
        .rounded(px(crate::design::shape::radius()))
        .text_size(px(crate::design::shape::ui_text()))
        .text_color(color::muted_foreground())
        .cursor_pointer()
        .hover(|d| d.bg(color::settings::group_hover()).text_color(color::foreground()))
        .when(open, |d| d.bg(color::settings::group_hover()).text_color(color::foreground()))
        .when(focus.is_focused(window) && window.last_input_was_keyboard(), focus_ring)
        // On the press, as the Mac's own pop-ups; a menu open is closed by
        // the same press first (`menu_shut`).
        .on_mouse_down(MouseButton::Left, cx.listener(move |h, _, window, cx| toggle(h, window, cx)))
        .on_key_down(cx.listener(move |h, ev: &KeyDownEvent, window, cx| {
            if matches!(ev.keystroke.key.as_str(), "enter" | "space") && !ev.keystroke.modifiers.modified() {
                if !ev.is_held {
                    by_key(h, window, cx);
                }
                cx.stop_propagation();
            }
        }))
        .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(value.into()))
        .child(crate::design::icon("chevron-down", 14., color::muted_foreground()));
    let button = follow(button, focus.is_focused(window), true);
    let menu = open.then(|| {
        let rows = picks.into_iter().map(|p| {
            if p.id.is_empty() {
                return MenuSeparator::new().into_any_element();
            }
            let item = MenuItem::new(p.id, p.label).checked(p.on).detail(p.detail.map(|d| (d, vec![]))).disabled(p.go.is_none()).when_some(p.hint, |i, hint| i.hint(hint));
            match p.go {
                Some(go) => item.on_click(cx.listener(move |h: &mut H, _: &ClickEvent, window, cx| {
                    h.settings_mut().menu = None;
                    go(h, window, cx);
                    cx.notify();
                })).into_any_element(),
                None => item.into_any_element(),
            }
        });
        let list = div().id("settings-menu-rows").flex().flex_col().min_h_0().max_h(px(MENU_H)).overflow_y_scroll().track_scroll(&s.menu_scroll).children(rows);
        let sel = format!("{id}-list");
        let popover = Popover::new(SharedString::from(sel.clone()))
            .debug_selector(move || sel.clone())
            .scrolls(&s.menu_scroll)
            .keys_back(Some(focus))
            .on_dismiss(cx.listener(move |h: &mut H, _: &(), window, cx| {
                let s = h.settings_mut();
                s.menu = None;
                s.menu_shut = Some(key);
                cx.defer_in(window, |h: &mut H, _, _| h.settings_mut().menu_shut = None);
                cx.notify();
            }))
            .child(list);
        // From the button's bottom right corner, inside the window.
        div()
            .absolute()
            .right_0()
            .bottom_0()
            .size_0()
            .child(deferred(anchored().anchor(Anchor::TopRight).snap_to_window_with_margin(px(crate::design::menu::EDGE)).child(div().pt(px(crate::design::menu::SIDE_OFFSET)).child(popover))).with_priority(3))
    });
    div().relative().min_w_0().max_w_full().child(button).children(menu).into_any_element()
}

/// The tallest a pop-up's menu gets; past it, it scrolls.
const MENU_H: f32 = 340.;

/// The Vim row's words: its key only while one is bound.
fn vim_about(cx: &App) -> String {
    let also = crate::shortcuts::key_of(&crate::editor::vim::ToggleVim, cx).map(|key| format!(" (also {key})")).unwrap_or_default();
    format!("Normal, insert and visual modes in notes{also}.")
}

/// Something with its words or its list under its name.
pub(crate) fn block(label: &str, about: Option<&str>) -> Div {
    block_found(label, "", about)
}

/// `block`, found in the search by `words` too.
fn block_found(label: &str, words: &str, about: Option<&str>) -> Div {
    #[cfg(test)]
    SHOWN.with(|s| s.borrow_mut().push(label.to_string()));
    as_setting(div(), label, Some(&format!("{}\n{words}", about.unwrap_or(""))))
        .relative()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(div().text_size(px(crate::design::shape::ui_text())).child(label.to_string()))
        .children(about.map(small))
}

/// A setting's line of explanation.
fn small(text: &str) -> Div {
    div().min_w_0().text_size(px(crate::design::shape::ui_small())).text_color(color::muted_foreground()).child(text.to_string())
}

pub const SHORT_WEB: &str = "Searches go to Anthropic, and for pictures to Wikimedia Commons. They can contain words from your notes; pages open from this Mac.";
/// With another assistant than Claude Code.
pub const SHORT_WEB_OTHERS: &str = "With this AI, it finds pictures for your notes on Wikimedia Commons; a search can contain words from your notes. Web pages work with Claude Code only.";
pub const SHORT_IPHONE: &str = "Your iPhone asks this Mac\u{2019}s AI with your notes and locks; keeps the Mac awake up to 5 minutes per answer.";
pub const IPHONE_ABOUT: &str =
    "Your paired iPhone can ask this Mac\u{2019}s AI, with your notes, your locks and your questions as here. It keeps the Mac awake for at most 5 minutes per answer.";
pub const SENDS_BY_ITSELF: &str = "Your words go to the AI when you stop talking.";
pub const SENDS_BY_HAND: &str = "Press Send or Return, or say \u{201C}send\u{201D}.";
pub const SHORT_ENGINE: &str = "The Mac\u{2019}s is quicker. Whisper knows Dutch and keeps your mistakes; its words come 1 to 3 seconds later.";
pub const ENGINE_ABOUT: &str = "Who turns what you say into text: the dictation button, push-to-talk, Live and the spoken quiz. \
     Whisper runs on this Mac only and sends nothing anywhere. While you talk, its words come in steps, and the last ones may still change. \
     It uses about 2 GB of memory while it listens, and for 2 minutes after.";
/// Without its files Whisper can't be chosen.
pub const NO_WHISPER: &str = "The Mac\u{2019}s works right away. Whisper needs two files that you download yourself, 1.6 GB together.";
/// It was chosen, and they're gone (`mic::listen_without_whisper`).
pub const WHISPER_GONE: &str = "Whisper\u{2019}s files aren\u{2019}t on this Mac, so the Mac\u{2019}s speech recognition is used for now.";
pub const WHISPER_BROKEN: &str = "One of Whisper\u{2019}s files can\u{2019}t be used, so the Mac\u{2019}s speech recognition is used for now.";
pub const SHORT_THINK: &str = "Turn this off for faster answers.";
pub const THINK_ABOUT: &str = "Turn this off for faster answers. The AI may then fail to change your notes, and still say it did.";
/// Kept as they were: they warn (settings-page-a.md, step 4).
pub const PICTURES_ABOUT: &str = "Opening a note with a web picture tells that website your IP address. Pictures downloaded before still show.";
pub const DICTATION_ABOUT: &str = "Speech is turned into text on this Mac. Off: macOS may send the audio to Apple to recognise it.";

// Settings › Privacy, "What goes where". Each sentence names the code it
// rests on; change that code, and the sentence with it.
/// `openrouter::body`: every request carries `"zdr": true` and
/// `"data_collection": "deny"`. Asked of the providers, not checked.
pub const GOES_WHERE_OPENROUTER: &str = "Requests to OpenRouter ask every provider to keep nothing and use nothing for training.";
/// `Settings::default`: `web_search` off, `web_ask` on (`web_pages::Web::now`,
/// `claude_bin::WEB_SETTINGS_ASK`). The model writes the search's words.
pub const GOES_WHERE_WEB: &str =
    "A web search can carry words from your notes to the search provider. Web search is off until you turn it on, and then asks before each search unless you turn that off.";
/// `web_finds`: only with `web_search` on (`web_finds::web`).
pub const GOES_WHERE_PICTURES: &str = "Picture searches by the AI go to Wikimedia Commons, only when Search the web is on.";
/// `video_window`: only a link's Open in Shadowing Window opens it. The web view keeps
/// nothing (`learning_skills_video::Player`, a non-persistent store), and
/// takes stay with the note (`Workspace::record_under`).
pub const GOES_WHERE_YOUTUBE: &str = "A YouTube video played in the shadowing window comes from YouTube, which sees your IP address and what you play. It gets none of your notes or recordings.";
/// `page_window`: the sheet before a page's first question, and
/// `learning_skills_lesson::rules`: a page reaches no website, and its
/// fonts are the app's own.
pub const GOES_WHERE_PAGES: &str = "An interactive page can\u{2019}t read your notes; what you write in it goes to Anthropic only if you say yes when the page wants to ask the AI helper. It loads nothing from the internet: its fonts are inside the app. A link you press in it opens in your browser.";
/// `chat::claude_command`, `live::live_command`, `chat_name::command`: each
/// passes `--no-session-persistence`, none resumes a session (`no_copy_tests`).
pub const GOES_WHERE_CLAUDE: &str = "Claude Code on this Mac keeps no copy of the app\u{2019}s chats.";
/// Every copy is `cx.write_to_clipboard`: the Mac's general pasteboard,
/// with no "this Mac only" mark.
pub const GOES_WHERE_COPY: &str = "Anything you copy can reach your other Apple devices through Universal Clipboard.";
/// Nothing marks the library or its backups as left out of backups; only
/// the AI's Undo list is (`ai_undo_file::BACKUP_MARK`).
pub const GOES_WHERE_TIME_MACHINE: &str = "Time Machine backs up the app\u{2019}s folder, your notes and its backups included.";
/// `learning_skills_store::backups`: `prune_automatic` keeps the newest
/// `KEEP` of the recorded automatic backups and removes no other file;
/// Back up now (`backup_db`, "backup") is never recorded there.
pub fn goes_where_backups() -> String {
    format!("The app keeps its last {} automatic backups. Backups you make yourself stay until you remove them.", learning_skills_store::backups::KEEP)
}

#[cfg(test)]
thread_local! {
    /// Tests: each short line drawn with its ⓘ (key, line), and the text
    /// the open ⓘ shows.
    pub(crate) static SHORTS: std::cell::RefCell<Vec<(&'static str, &'static str)>> = const { std::cell::RefCell::new(Vec::new()) };
    pub(crate) static INFO_SHOWN: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// An ⓘ: a click, or Return or Space while it has the keys (Tab reaches
/// it), shows `full` under it; Esc or another click closes it.
fn info<H: SettingsHost>(s: &SettingsState, key: &'static str, full: impl Into<SharedString>, window: &Window, cx: &mut Context<H>) -> AnyElement {
    let full: SharedString = full.into();
    let open = s.info == Some(key);
    let stop = format!("info-{key}");
    let button = pressable(div().id(SharedString::from(stop.clone())), s, &stop, window, cx, move |h, window, cx| {
        let s = h.settings_mut();
        s.info = if s.info == Some(key) { None } else { Some(key) };
        let f = s.stop(&format!("info-{key}"), cx);
        window.focus(&f, cx);
        cx.notify();
    })
    .debug_selector(move || format!("info-{key}"))
    .flex_none()
    .size(px(16.))
    .rounded_full()
    .flex()
    .items_center()
    .justify_center()
    .text_size(px(crate::design::shape::ui_small()))
    .text_color(color::muted_foreground())
    .cursor_pointer()
    .hover(|d| d.bg(color::settings::group_hover()))
    .child("\u{24d8}");
    let pop = open.then(|| {
        #[cfg(test)]
        INFO_SHOWN.with(|v| *v.borrow_mut() = Some(full.to_string()));
        deferred(
            anchored().anchor(Anchor::TopLeft).snap_to_window_with_margin(px(8.)).child(
                div()
                    .id(SharedString::from(format!("info-text-{key}")))
                    .debug_selector(move || format!("info-text-{key}"))
                    .occlude()
                    .mt(px(20.))
                    .w(px(320.))
                    .p(px(10.))
                    .rounded(px(crate::design::shape::radius()))
                    .border_1()
                    .border_color(color::border())
                    .bg(color::popover())
                    .text_color(color::foreground())
                    .text_size(px(crate::design::shape::ui_small()))
                    .whitespace_normal()
                    .child(full),
            ),
        )
        .with_priority(3)
    });
    div().relative().flex_none().child(button).children(pop).into_any_element()
}

/// A row's least height, and the space over and under its words: 44 with
/// a name alone, 52 with a second line.
const ROW_H: f32 = 44.;
const ROW_PY: f32 = 5.;

/// Rows of the page, a thin line between them, and over them a quiet
/// heading on the long pages (none: ""). `n`: its place on the page, for
/// tests. Rows that aren't shown (`None`) leave no gap.
fn group(n: usize, heading: &'static str, rows: impl IntoIterator<Item = Option<AnyElement>>) -> AnyElement {
    let rows: Vec<AnyElement> = rows.into_iter().flatten().collect();
    let last = rows.len().saturating_sub(1);
    div()
        .flex()
        .flex_col()
        .when(!heading.is_empty(), |d| {
            d.pt(px(12.)).child(
                div()
                    .pb(px(2.))
                    .text_size(px(crate::design::shape::ui_small()))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(color::muted_foreground())
                    .child(heading),
            )
        })
        .child(
            div()
                .debug_selector(move || format!("settings-group-{n}"))
                .flex()
                .flex_col()
                .min_w_0()
                .children(rows.into_iter().enumerate().map(|(i, r)| {
                    div()
                        .min_h(px(ROW_H))
                        .py(px(ROW_PY))
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .justify_center()
                        .when(i < last, |d| d.border_b_1().border_color(color::border()))
                        .child(r)
                })),
        )
        .into_any_element()
}

#[cfg(test)]
thread_local! {
    /// Tests: the group headings drawn, in order, and the backup's lines.
    pub(crate) static HEADINGS: std::cell::RefCell<Vec<&'static str>> = const { std::cell::RefCell::new(Vec::new()) };
    pub(crate) static BACKUP_SAID: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// A backup line, recorded for tests.
fn backup_said(text: String) -> String {
    #[cfg(test)]
    BACKUP_SAID.with(|b| b.borrow_mut().push(text.clone()));
    text
}

/// A page's rows, in order, into groups of the given sizes.
pub(crate) fn regroup(rows: Vec<Option<AnyElement>>, groups: &[(&'static str, usize)]) -> Vec<AnyElement> {
    #[cfg(test)]
    HEADINGS.with(|h| h.borrow_mut().extend(groups.iter().map(|g| g.0)));
    debug_assert_eq!(rows.len(), groups.iter().map(|g| g.1).sum::<usize>(), "every row is in a group");
    let mut rows = rows.into_iter();
    groups.iter().enumerate().map(|(n, &(heading, k))| group(n, heading, rows.by_ref().take(k).collect::<Vec<_>>())).collect()
}

/// A switch, `on` or not: its look.
fn switch_look(d: Stateful<Div>, on: bool) -> Stateful<Div> {
    d.w(px(32.))
        .h(px(18.))
        .flex_none()
        .rounded(px(9.))
        .p(px(2.))
        .flex()
        .bg(if on { color::settings::mark() } else { color::settings::track_off() })
        .when(on, |d| d.justify_end())
        .child(div().size(px(14.)).rounded(px(7.)).bg(if on { color::settings::on_mark() } else { color::settings::knob_off() }))
}

/// A switch that can't be used now: `on` as it will be, greyed.
fn switch_greyed(id: impl Into<SharedString>, on: bool) -> AnyElement {
    let id = id.into();
    switch_look(div().id(id.clone()), on).debug_selector(move || id.to_string()).opacity(0.35).into_any_element()
}

/// What goes where when the assistant searches the web (Settings, AI).
pub const WEB_ABOUT: &str = "Searches go to Anthropic, and words from your notes can end up in one. Pages are opened from this Mac, so the website sees your internet address, and only if you typed the address yourself or a search found it. Pictures for your notes are looked up on Wikimedia Commons, which gets the search words and sees your internet address. Pictures work with every AI, web searches and pages with Claude Code only.";
pub const WEB_ABOUT_OTHERS: &str = "With this AI, only the search for pictures works. Wikimedia Commons gets the search words, and words from your notes can end up in them. The pictures are loaded from this Mac, so Wikimedia sees your internet address. Web searches and pages work with Claude Code only; those searches go to Anthropic.";
/// Over the tools' switches. The open note goes in the prompt
/// (`compose_prompt`), not through a tool: a lock keeps it out.
pub const TOOLS_NOTE: &str = "A switch turns off that one tool, in open chats too. It doesn\u{2019}t change what goes along with your message, such as the open note; to keep a note from the assistant, lock it.";
pub const TOOLS_WEB_OFF: &str = "First turn on \u{201C}Search the web\u{201D} on the AI page.";
pub const WEB_ASK_ABOUT: &str = "You see the exact words of a search first. Only what you see is sent, and only if you click Search.";

fn switch<H: SettingsHost>(
    s: &SettingsState,
    id: impl Into<SharedString>,
    on: bool,
    window: &Window,
    cx: &mut Context<H>,
    f: impl Fn(bool) -> Change + 'static,
) -> AnyElement {
    let id = id.into();
    let d = pressable(div().id(id.clone()), s, &id, window, cx, move |h, window, cx| {
        change(h, f(!on), window, cx);
    });
    switch_look(d, on).cursor_pointer().debug_selector(move || id.to_string()).into_any_element()
}

/// Whose packs aren't shown, with Unhide; nothing while there's no server
/// for packs and nobody is hidden, or Find packs is off.
fn hidden_authors<H: SettingsHost>(s: &SettingsState, window: &Window, cx: &mut Context<H>) -> Option<AnyElement> {
    let online = crate::packs_ui::backend(cx)?.server.is_some();
    let all = crate::packs_hidden::list(cx);
    if all.is_empty() && !online || !crate::packs_ui::find_packs_on(cx) {
        return None;
    }
    let lines: Vec<AnyElement> = all
        .iter()
        .enumerate()
        .map(|(i, h)| {
            let id = h.author_id.clone();
            div()
                .id(("hidden-author", i))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(16.))
                .child(
                    div()
                        .min_w_0()
                        .child(div().text_size(px(crate::design::shape::ui_text())).child(crate::packs_hidden::named(&h.name).to_string()))
                        .child(small(&format!("Hidden {}", learning_skills_engine::pack_hidden::since(h)))),
                )
                .child(button(s, SharedString::from(format!("unhide-author-{i}")), "Unhide", window, cx, move |_, _, cx| {
                    let _ = crate::packs_hidden::unhide(&id, cx);
                    cx.notify();
                }))
                .into_any_element()
        })
        .collect();
    Some(
        block("Hidden authors", Some("You don\u{2019}t see their packs in Find packs. They aren\u{2019}t told."))
            .debug_selector(|| "privacy-hidden-authors".into())
            .when(lines.is_empty(), |d| d.child(note("You haven\u{2019}t hidden anyone.")))
            .children(lines)
            .into_any_element(),
    )
}

/// A setting with a few values, each (value, name, id): the pop-up.
fn choice<H: SettingsHost, T: Copy + PartialEq + 'static>(
    s: &SettingsState,
    key: &'static str,
    options: &[(T, &'static str, &'static str)],
    chosen: T,
    window: &Window,
    cx: &mut Context<H>,
    f: impl Fn(T) -> Change + Copy + 'static,
) -> AnyElement {
    let value = options.iter().find(|o| o.0 == chosen).map_or("", |o| o.1);
    let picks = options
        .iter()
        .map(|&(v, label, id)| {
            Pick::new(id, label, v == chosen, move |h: &mut H, window: &mut Window, cx: &mut Context<H>| {
                change(h, f(v), window, cx);
            })
        })
        .collect();
    popup(s, key, value, picks, |_, _, _| {}, window, cx)
}

/// The question before a paired iPhone is removed: Cancel, then Remove,
/// as the delete questions (`app::delete_buttons`). Return presses the
/// first button and the alert gives Escape to the one called "Cancel", so
/// neither removes it. With Full Keyboard Access on, the first focus is on
/// Remove: kept so by the owner's choice (2026-12-23).
pub(crate) fn remove_phone_buttons() -> [gpui::PromptButton; 2] {
    [gpui::PromptButton::new("Cancel"), gpui::PromptButton::new("Remove")]
}

/// The phone's own name, as it sent it, cut to 60 characters with "…"
/// so a long one can't push the alert's buttons away.
pub(crate) fn shown_name(name: &str) -> String {
    let name = name.trim();
    if name.chars().count() <= 60 { name.to_string() } else { format!("{}\u{2026}", name.chars().take(59).collect::<String>().trim_end()) }
}

/// Asked first, then removed only on Remove (by its label): it stops
/// syncing with this Mac until it's paired again.
pub(crate) fn ask_remove_phone<H: SettingsHost>(_host: &mut H, id: String, name: &str, window: &mut Window, cx: &mut Context<H>) {
    let answer = window.prompt(
        gpui::PromptLevel::Warning,
        &format!("Remove \u{201C}{}\u{201D}?", shown_name(name)),
        Some("It stops syncing with this Mac until you pair it again. Its notes stay on it."),
        &remove_phone_buttons(),
        cx,
    );
    cx.spawn(async move |this, cx| {
        let chosen = answer.await.ok().and_then(|i| remove_phone_buttons().into_iter().nth(i));
        if chosen.is_some_and(|b| b.label().as_ref() == "Remove") {
            let _ = this.update(cx, |h, cx| h.remove_paired_phone(&id, cx));
        }
    })
    .detach();
}

fn button<H: SettingsHost>(
    s: &SettingsState,
    id: impl Into<SharedString>,
    label: &str,
    window: &Window,
    cx: &mut Context<H>,
    f: impl Fn(&mut H, &mut Window, &mut Context<H>) + 'static,
) -> Stateful<Div> {
    let id = id.into();
    let look = crate::design::button::button(ElementId::Name(id.clone()), label.to_string(), crate::design::button::Kind::Secondary, true);
    pressable(look, s, &id, window, cx, f)
}

/// Words to press: a link's look, `id` its name for tests too.
fn link<H: SettingsHost>(
    s: &SettingsState,
    id: &'static str,
    label: &'static str,
    window: &Window,
    cx: &mut Context<H>,
    f: impl Fn(&mut H, &mut Window, &mut Context<H>) + 'static,
) -> Stateful<Div> {
    as_link(pressable(div().id(id), s, id, window, cx, f))
        .debug_selector(move || id.into())
        .flex_none()
        .rounded(px(2.))
        .text_size(px(crate::design::shape::ui_small()))
        .child(label)
}

pub(crate) fn input(field: &Entity<TextField>, w: f32, window: &Window, cx: &App) -> Div {
    field_box(field, w, true, window, cx)
}

/// `input`, on the page or (the search) beside it: see [`follow`].
fn field_box(field: &Entity<TextField>, w: f32, on_page: bool, window: &Window, cx: &App) -> Div {
    let focused = crate::design::text_field::has_keys(field, window, cx);
    crate::design::text_field::ring_in(div(), focused, color::settings::mark())
        .w(px(w))
        .max_w_full()
        .min_w_0()
        .px(px(8.))
        .py(px(3.))
        .rounded(px(crate::design::shape::radius()))
        .border_1()
        .when(!focused, |d| d.border_color(color::input()))
        .bg(color::settings::field())
        // The search's magnifier, as the note tree's has.
        .when(!on_page, |d| d.flex().items_center().gap(px(6.)).child(crate::design::icon("search", 14., color::muted_foreground())))
        .child(div().flex_1().min_w_0().child(field.clone()))
        .map(|d| follow(d, focused, on_page))
}

/// Under "Sync with iPhone", while it's on (its hub runs): where this
/// Mac is, and Copy.
fn this_mac_line<H: SettingsHost>(h: &H, window: &Window, cx: &mut Context<H>) -> Option<Div> {
    let (shown, copy) = h.this_mac(cx)?;
    Some(
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(note(shown).debug_selector(|| "this-mac-line".into()))
            .child(
                button(h.settings(), "this-mac-copy", "Copy", window, cx, move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(copy.clone())))
                    .debug_selector(|| "this-mac-copy".into()),
            ),
    )
}

pub(crate) fn note(text: impl Into<SharedString>) -> Div {
    div().text_size(px(crate::design::shape::ui_small())).text_color(color::muted_foreground()).child(text.into())
}

pub(crate) fn error(id: &'static str, text: &str) -> AnyElement {
    div()
        .id(id)
        .debug_selector(move || id.into())
        .text_size(px(crate::design::shape::ui_small()))
        .text_color(color::destructive())
        .child(text.to_string())
        .into_any_element()
}

/// A short page: its rows, without headings.
fn page(rows: Vec<Option<AnyElement>>) -> Vec<AnyElement> {
    let n = rows.len();
    regroup(rows, &[("", n)])
}

fn section_body<H: SettingsHost>(h: &H, section: Section, window: &Window, cx: &mut Context<H>) -> Vec<AnyElement> {
    let s = h.settings();
    let v = &s.values;
    match section {
        Section::Appearance => page(vec![
            Some(
                row_found(
                    "Mode",
                    "Theme and colours, light, dark",
                    None,
                    choice(
                        s,
                        "appearance",
                        &[
                            (Appearance::Light, "Light", "appearance-light"),
                            (Appearance::Dark, "Dark", "appearance-dark"),
                            (Appearance::System, "Same as this Mac", "appearance-system"),
                        ],
                        v.appearance,
                        window,
                        cx,
                        Change::Appearance,
                    ),
                )
                .into_any_element(),
            ),
            Some(
                row_found(
                    "Colours",
                    "Theme, paper, grey, warm",
                    None,
                    choice(s, "colours", &[(Colours::Grey, "Grey", "colours-grey"), (Colours::Paper, "Paper", "colours-paper")], v.colours, window, cx, Change::Colours),
                )
                .into_any_element(),
            ),
            Some(
                row_found(
                    "Layout",
                    "Tabs, gaps between the panels",
                    Some("Flat has no gaps, and the open tab joins the note."),
                    choice(s, "layout", &[(Layout::Floating, "Floating", "layout-floating"), (Layout::Flat, "Flat", "layout-flat")], v.layout, window, cx, Change::Layout),
                )
                .into_any_element(),
            ),
            Some(
                row_found(
                    "Fade menus and popovers",
                    "Motion. Off: menus, lists and notices appear and go at once. The AI panel\u{2019}s steps and sent messages still move.",
                    None,
                    switch(s, "setting-fades", v.fades, window, cx, Change::Fades),
                )
                .into_any_element(),
            ),
            Some(
                row_found(
                    "Smooth glide ends",
                    "Motion. Smooths only the end of a trackpad glide, where it slows to a stop. Off: scrolling as before.",
                    Some("The end of a trackpad scroll slows evenly to a stop."),
                    switch(s, "setting-paced-scroll", v.paced_scroll, window, cx, Change::PacedScroll),
                )
                .into_any_element(),
            ),
        ]),
        Section::Shortcuts => {
            let query = s.shortcuts_field.read(cx).text().to_string();
            // The example is search's own key, drawn and as typed.
            let example = crate::shortcuts::key_of_command("search.open", None, cx)
                .zip(crate::shortcuts::typed_key_of_command("search.open", cx))
                .map(|(drawn, typed)| format!(" ({drawn}, {typed})"))
                .unwrap_or_default();
            std::iter::once(
                block("All shortcuts", Some(&format!("Every key the app has, read only. Search by a name or a key{example}. Letters as on a US keyboard.")))
                    .child(input(&s.shortcuts_field, 320., window, cx).debug_selector(|| "shortcuts-search".into()))
                    .into_any_element(),
            )
            .chain(crate::shortcuts::groups(&query, cx))
            .collect()
        }
        Section::Editor => {
            let size_ids = ["text-size-small", "text-size-default", "text-size-large", "text-size-larger"];
            let sizes: Vec<_> = TextSize::ALL.iter().zip(size_ids).map(|(&t, id)| (t, t.label(), id)).collect();
            let font_ids = ["font-system", "font-serif", "font-mono"];
            let fonts: Vec<_> = BodyFont::ALL.iter().zip(font_ids).map(|(&f, id)| (f, f.label(), id)).collect();
            let spacing_ids = ["spacing-compact", "spacing-default", "spacing-relaxed"];
            let spacings: Vec<_> = Spacing::ALL.iter().zip(spacing_ids).map(|(&sp, id)| (sp, sp.label(), id)).collect();
            let rows = vec![
                row_found("Text size", "Headings and code grow with it.", None, choice(s, "text-size", &sizes, v.look.size, window, cx, Change::TextSize)),
                row_found("Font", "For the note's text; code is always mono.", None, choice(s, "font", &fonts, v.look.font, window, cx, Change::BodyFont)),
                row("Line spacing", None, choice(s, "spacing", &spacings, v.look.spacing, window, cx, Change::Spacing)),
                row_found(
                    "Width",
                    "Reading width keeps lines to about 720 points.",
                    None,
                    choice(s, "width", &[(false, "Reading width", "width-reading"), (true, "Full width", "width-full")], v.full_width, window, cx, Change::FullWidth),
                ),
                row(
                    "Long code lines",
                    None,
                    choice(s, "code", &[(false, "Scroll sideways", "code-scroll"), (true, "Wrap", "code-wrap")], v.look.code_wrap, window, cx, Change::CodeWrap),
                ),
                row_found("Check spelling", "Misspelled words are underlined in notes.", None, switch(s, "setting-spelling", v.spelling, window, cx, Change::Spelling)),
                row("Vim keys", Some(&vim_about(cx)), switch(s, "setting-vim", v.vim, window, cx, Change::Vim)),
                row_found(
                    "Drag blocks to move them",
                    "Shows a handle beside each block, and lets a picture be dragged by itself.",
                    None,
                    switch(s, "setting-block-drag", v.block_drag, window, cx, Change::BlockDrag),
                ),
            ];
            page(rows.into_iter().map(|r| Some(r.into_any_element())).collect())
        }
        Section::Ai => ai_page::page(h, window, cx),
        Section::AiMore => ai_page::more(h, window, cx),
        Section::AiSetup => ai_page::setup(h, window, cx),
        Section::AiTold => ai_page::told(h, window, cx),
        Section::Sync => {
            let phones = h.paired_phones();
            let soon = phones.is_empty().then(|| note(crate::phone::IPHONE_SOON).debug_selector(|| "setting-phone-soon".into()).into_any_element());
            let list = if phones.is_empty() {
                note(crate::phone::NO_PHONE).into_any_element()
            } else {
                div()
                    .flex()
                    .flex_col()
                    .children(phones.into_iter().enumerate().map(|(i, p)| {
                        let id = p.id.clone();
                        let name = p.name.clone();
                        let sel = SharedString::from(format!("phone-remove-{i}"));
                        crate::phone::paired_row(
                            p.name,
                            p.last_seen,
                            button(s, sel, "Remove", window, cx, move |h, window, cx| ask_remove_phone(h, id.clone(), &name, window, cx)),
                        )
                    }))
                    .into_any_element()
            };
            page(vec![
                Some(
                    under(
                        row_found("Sync with iPhone", "Sync", Some("Your iPhone and Neovim sync with this Mac on your network."), switch(s, "setting-phone-sync", v.phone_sync, window, cx, Change::PhoneSync)),
                        soon.into_iter().chain(this_mac_line(h, window, cx).map(|l| l.into_any_element())),
                    )
                    .into_any_element(),
                ),
                Some(
                    under(
                        row("This Mac is called", Some("Other devices show it, as in \u{201C}also edited on \u{2026}\u{201D}."), input(&s.name_field, 240., window, cx)),
                        s.errors.get(&Field::DeviceName).map(|e| error("name-error", e)),
                    )
                    .into_any_element(),
                ),
                Some(
                    under(
                        row("Port", Some("Your iPhone finds the Mac by itself; change this only if the port is taken."), input(&s.port_field, 100., window, cx)),
                        s.errors.get(&Field::Port).map(|e| error("port-error", e)),
                    )
                    .into_any_element(),
                ),
                Some(block("Paired iPhones", None).child(list).into_any_element()),
            ])
        }
        Section::Privacy => page(vec![
            Some(row("Load pictures from the web", Some(PICTURES_ABOUT), switch(s, "setting-web-pictures", v.web_pictures, window, cx, Change::WebPictures)).into_any_element()),
            Some(row("Dictation on this Mac only", Some(DICTATION_ABOUT), switch(s, "setting-dictation-on-device", v.dictation_on_device, window, cx, Change::DictationOnDevice)).into_any_element()),
            hidden_authors(s, window, cx),
            Some(row_to(s, "privacy-where", "What goes where", "", Some("What leaves this Mac, what it keeps, and who sees it."), Section::PrivacyWhere, window, cx)),
        ]),
        Section::PrivacyWhere => {
            let said = |id: &'static str, label: &str, text: &str| Some(block(label, Some(text)).debug_selector(move || id.into()).into_any_element());
            page(vec![
                said("privacy-ai-undo", "The AI\u{2019}s Undo list", crate::ai_undo_file::PRIVACY_LINE),
                said("privacy-openrouter", "OpenRouter", GOES_WHERE_OPENROUTER),
                said("privacy-web", "Web search", GOES_WHERE_WEB),
                said("privacy-pictures", "Picture searches", GOES_WHERE_PICTURES),
                said("privacy-youtube", "YouTube", GOES_WHERE_YOUTUBE),
                said("privacy-pages", "Interactive pages", GOES_WHERE_PAGES),
                said("privacy-claude", "Claude Code", GOES_WHERE_CLAUDE),
                said("privacy-copy", "Copying", GOES_WHERE_COPY),
                said("privacy-time-machine", "Time Machine", GOES_WHERE_TIME_MACHINE),
                said("privacy-backups", "Backups", &goes_where_backups()),
            ])
        }
        Section::Help => help_page::body(h, window, cx),
        Section::Account => {
            let ai = match v.provider {
                Provider::Claude => "Claude Code, on this Mac".to_string(),
                Provider::OpenRouter => format!("OpenRouter: {}", crate::settings::openrouter_target().0),
                Provider::Ollama => {
                    ollama_where(&s.env.host(v))
                }
                Provider::Local => format!("{}, on this Mac", crate::local_ai::named(&v.local_host)),
                Provider::Nobody => "None chosen yet".to_string(),
            };
            // Made where they stand: the search lists rows as they're made.
            let usage = || match &s.usage {
                UsageState::Counted(u) => {
                    let line = |id: &'static str, label: &str, value: String| {
                        row_found(label, "Usage", None, note(value)).id(id).debug_selector(move || id.into()).into_any_element()
                    };
                    vec![
                        line("usage-notes", "Notes", u.notes.to_string()),
                        line("usage-library", "Library", crate::account::fmt_bytes(u.library_bytes)),
                        line("usage-pictures", "Pictures", format!("{}, {}", u.pictures, crate::account::fmt_bytes(u.picture_bytes))),
                    ]
                }
                _ => vec![row("Usage", None, note("\u{2026}").id("usage-counting").debug_selector(|| "usage-counting".into())).into_any_element()],
            };
            let sign_in = div()
                .id("sign-in")
                .debug_selector(|| "sign-in".into())
                .flex_none()
                .px(px(10.))
                .py(px(4.))
                .rounded(px(crate::design::shape::radius()))
                .border_1()
                .border_color(color::border())
                .text_size(px(crate::design::shape::ui_small()))
                .when(!ACCOUNTS, |d| d.text_color(color::muted_foreground()).opacity(0.6))
                .child("Sign in");
            let ai = || row("AI", None, note(ai)).id("account-ai").debug_selector(|| "account-ai".into()).into_any_element();
            if let Some(page) = h.account_page(window, cx) {
                let more = page.more.then(|| group(9, "This Mac", usage().into_iter().chain([ai()]).map(Some)));
                return page.rows.into_iter().chain(more).collect();
            }
            let mut rows = vec![
                row("Not signed in", Some("Your notes are stored on this Mac and sync with your own devices over your Wi-Fi."), div())
                    .id("account-status")
                    .debug_selector(|| "account-status".into())
                    .into_any_element(),
                row("Plan", None, note("Local: free")).id("account-plan").debug_selector(|| "account-plan".into()).into_any_element(),
            ];
            rows.extend(usage());
            rows.push(ai());
            rows.push(row("Account", Some(ACCOUNT_LATER), sign_in).into_any_element());
            page(rows.into_iter().map(Some).collect())
        }
        Section::About => {
            let path = h.library_path();
            let backup = match &s.backup {
                Backup::Idle => None,
                Backup::Running => Some(note(backup_said("Backing up…".into())).into_any_element()),
                Backup::Done(p) => Some(note(backup_said(format!("Saved as {p}"))).into_any_element()),
                Backup::Failed { shown, details } => {
                    let details = details.clone();
                    let line = error("backup-error", &backup_said(shown.clone()));
                    #[cfg(test)]
                    backup_said("Copy Details".into());
                    Some(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(line)
                            .child(
                                div().flex().child(
                                    link(s, "backup-copy-details", "Copy Details", window, cx, move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(details.clone()))),
                                ),
                            )
                            .into_any_element(),
                    )
                }
            };
            let update = h.update_offer().map(|o| {
                let (title, detail, url) = update_words(o);
                block(&title, None)
                    .debug_selector(|| "about-update".into())
                    .children(detail.map(note))
                    .child(div().flex().child(button(s, "download-update", DOWNLOAD, window, cx, move |_, _, cx| cx.open_url(&url))))
                    .into_any_element()
            });
            // The library first (settings-page-a.md, 2c): where it is, and
            // Back up now, with its words as they were.
            let path = path.display().to_string();
            let mut library = vec![
                row("Library", Some(&path), button(s, "show-library", "Show in Finder", window, cx, |h, _, cx| h.show_library(cx))).into_any_element(),
                under(
                    row(
                        "Back up now",
                        Some("Saves your notes, not the pictures, files and recordings in them."),
                        button(s, "back-up", "Back up now", window, cx, |h, _, cx| h.back_up(cx)).debug_selector(|| "back-up-button".into()),
                    ),
                    backup,
                )
                .into_any_element(),
            ];
            let mut rows = vec![row("Version", None, note(version_text()).debug_selector(|| "about-version".into())).into_any_element()];
            let licences = match h.licences_file() {
                Some(p) => row("Licences", Some(LICENCES_ABOUT), button(s, "show-licences", "Show Licences", window, cx, move |h, _, cx| h.open_file(&p, cx))),
                None => under(row("Licences", Some(LICENCES_ABOUT), div()), [note(LICENCES_MISSING).debug_selector(|| "licences-missing".into()).into_any_element()]),
            };
            rows.push(licences.id("about-licences").debug_selector(|| "about-licences".into()).into_any_element());
            // The old vault's files and what didn't come over: the library's
            // too, after Back up now.
            if let Some(folder) = h.old_vault_folder() {
                library.push(
                    div()
                        .debug_selector(|| "about-old-vault".into())
                        .child(row(
                            "Files from the old vault",
                            Some("The vault's files no note named, as they were, to look at or drag into a note."),
                            button(s, "show-old-vault", "Show in Finder", window, cx, move |h, _, cx| h.open_file(&folder, cx)),
                        ))
                        .into_any_element(),
                );
            }
            let left = h.old_vault_left(cx);
            if !left.is_empty() {
                let n = left.len();
                library.push(
                    block("Couldn't bring over", Some(&format!("{n} of the old vault's links didn't come into the library. They're still in their notes as text.")))
                        .debug_selector(|| "about-not-brought".into())
                        .children(left.into_iter().enumerate().map(|(i, (title, line))| {
                            let id = format!("not-brought-{i}");
                            note(match title {
                                Some(t) => format!("{t}: {line}"),
                                None => line,
                            })
                            .debug_selector(move || id.clone())
                        }))
                        .into_any_element(),
                );
            }
            rows.splice(1..1, update);
            page(library.into_iter().chain(rows).map(Some).collect())
        }
    }
}

/// About › Licences.
pub(crate) const LICENCES_ABOUT: &str = "The licences of the code and icons this app is built with.";

/// A build that isn't a bundle (`cargo run`) has no notices file.
pub(crate) const LICENCES_MISSING: &str = "This build came without them. The released app has the full list.";

/// The notices file `scripts/release.sh` puts beside the binary `exe`:
/// `Limaci.app/Contents/Resources/Licences.txt`.
pub fn bundled_licences(exe: &std::path::Path) -> Option<PathBuf> {
    let p = exe.parent()?.parent()?.join("Resources").join("Licences.txt");
    p.is_file().then_some(p)
}

/// Settings › Account, until accounts exist (no selling).
pub(crate) const ACCOUNT_LATER: &str = "Accounts are coming later. Your notes stay on this Mac either way.";

/// The update's button: it only opens the link in the browser.
pub(crate) const DOWNLOAD: &str = "Download";

/// About's words for an update found: its title, the line under it, and
/// the link the button opens.
pub(crate) fn update_words(o: crate::update_check::Offer) -> (String, Option<String>, String) {
    use crate::update_check::Offer;
    match o {
        Offer::Update { version, url, notes } => (format!("Version {version} is available"), (!notes.is_empty()).then_some(notes), url),
        // Nothing stops working today: no claim that sync stops.
        Offer::Unsupported { version, url } => (
            format!("Update to version {version}"),
            Some("This version is no longer supported. Your notes are safe on this Mac.".into()),
            url,
        ),
    }
}

/// About's version: the one the app was built as (Cargo.toml's, the
/// same the update check and the .app's Info.plist use).
pub(crate) fn version_text() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
#[path = "settings_overlay_tests.rs"]
pub(crate) mod tests;

/// Tests: Settings' pane's scroll.
#[cfg(test)]
pub(crate) fn scroll_of(s: &SettingsState) -> ScrollHandle {
    s.scroll.clone()
}

/// Tests: the words of the setting that couldn't be stored, if any.
#[cfg(test)]
pub(crate) fn not_saved_of(s: &SettingsState) -> Option<String> {
    s.not_saved.as_ref().map(|n| n.0.clone())
}

/// Tests: a typed field's Return.
#[cfg(test)]
pub(crate) fn commit_for_test<H: SettingsHost>(h: &mut H, f: Field, window: &mut Window, cx: &mut Context<H>) {
    commit(h, f, window, cx)
}
