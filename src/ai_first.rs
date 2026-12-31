//! The AI panel before anything was asked: while no AI is chosen, one
//! short row for each ("Who should help you?"); once one is, whether it's
//! ready and, until the first message has gone to it, where the text goes.
//! And the line under the message field: an AI's answers can be wrong.
//!
//! A row's mark claims no more than the app can know without asking an AI
//! a question: see `Mark`.

use crate::app::{Provider, Workspace};
use crate::assistants::{CLAUDE_PRIVACY_URL, Found, key};
use crate::design::icons::icon;
use crate::design::{Pointer, color, shape};
use crate::helper_check::Helper;
use crate::ollama_where::Goes;
use gpui::prelude::FluentBuilder;
use gpui::*;

pub const WHO: &str = "Who should help you?";
pub const ANY_TIME: &str = "You can change this at any time.";
pub const ADD: &str = "Add an AI to help you";
pub const NEW_TO_THIS: &str = "New to this? Start with the first one.";
pub const MORE: &str = "More ways to connect";
pub const START_HERE: &str = "Start here";
const TRAINING: &str = "With a personal plan, it may be used for training. You can turn that off.";
const PRIVACY_LINK: &str = "Claude privacy settings";
const CAN: &str = "Ask about your notes, break a skill into pieces, or have something written into a note.";
/// Behind the "i", with where files go: what a row's one line has no room
/// for.
const EXCEPT: &str = "With one of Ollama\u{2019}s cloud models, your text goes to Ollama. OpenRouter passes it on to the company that runs the model.";
/// Under the message field, all the time.
const WRITTEN: &str = "AI answers can be wrong";

/// What this screen knows, in the header's state (`HeaderState::first`).
#[derive(Clone, Debug, Default)]
pub struct First {
    /// As last looked (`look`); `None` before that.
    pub look: Option<Look>,
    /// OpenRouter has a key, as far as that's known without the Keychain.
    pub openrouter: bool,
    /// "More ways to connect", opened or closed by hand.
    pub more: Option<bool>,
    /// What the small "i" says is shown.
    pub about: bool,
}

/// Each AI's state, looked for while none is chosen. Nothing of the
/// person's is sent: Claude Code says whether someone is signed in,
/// Ollama and another program list their models, all on this Mac.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub claude: Helper,
    pub ollama: Helper,
    pub local: Helper,
}

/// Blocking: off the main thread.
pub fn look(fake: Option<std::path::PathBuf>, ask: bool) -> Look {
    let (host, model) = crate::settings::ollama_target();
    let ollama = crate::helper_check::check_ollama(&host, &model);
    let (host, model) = crate::settings::local_target();
    let local = crate::local_ai::check(&host, &model);
    // (A test without a fake one finds none, whatever this Mac has.)
    let claude = fake.or_else(|| if cfg!(test) { None } else { claude_here() });
    Look { claude: crate::helper_check::claude_state(claude, ask), ollama, local }
}

/// The login shell, which may be the only one to know, is asked at most
/// every ten minutes: it's their whole shell start, and this is looked for
/// at each return to the window. Who comes while it's asked waits for it.
fn claude_here() -> Option<std::path::PathBuf> {
    use std::time::{Duration, Instant};
    static ASKED: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
    let mut asked = ASKED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(p) = crate::claude_bin::find_quick() {
        return Some(p);
    }
    if asked.is_some_and(|t| t.elapsed() < Duration::from_secs(600)) {
        return None;
    }
    let found = crate::claude_bin::find();
    *asked = Some(Instant::now());
    found
}

#[cfg(test)]
thread_local! {
    /// Tests look only when they say so: Ollama may run on this Mac.
    pub static LOOKS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn may_look() -> bool {
    #[cfg(test)]
    return LOOKS.with(|l| l.get());
    #[cfg(not(test))]
    true
}

/// What's beside a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// It works, as far as can be known without a question: Claude Code is
    /// signed in; Ollama or the other program answers and has the model.
    Ready,
    /// OpenRouter: whether the key works, or has credit, isn't known.
    KeySaved,
    /// It's there, and more can't be known: Claude Code didn't say whether
    /// anyone is signed in; an Ollama cloud model needs its own sign-in.
    Installed,
    /// It's on this Mac, or its address is saved, and it doesn't answer:
    /// most often only closed.
    NotRunning,
    SetUp,
}

impl Mark {
    pub fn words(self) -> &'static str {
        match self {
            Mark::Ready => "Ready",
            Mark::KeySaved => "Key saved",
            Mark::Installed => "Installed",
            Mark::NotRunning => "Not running",
            Mark::SetUp => "Not set up",
        }
    }
}

/// `None`: not known (yet), and nothing is said.
pub fn mark(p: Provider, found: Found, first: &First, ollama: Goes) -> Option<Mark> {
    let state = first.look.as_ref();
    match p {
        Provider::OpenRouter => Some(if first.openrouter { Mark::KeySaved } else { Mark::SetUp }),
        Provider::Claude => match &state?.claude {
            Helper::Ready => Some(Mark::Ready),
            Helper::ClaudeUnsure => Some(Mark::Installed),
            _ => Some(Mark::SetUp),
        },
        Provider::Ollama => match &state?.ollama {
            Helper::Ready if ollama == Goes::Cloud => Some(Mark::Installed),
            Helper::Ready => Some(Mark::Ready),
            Helper::OllamaNotRunning if found.ollama => Some(Mark::NotRunning),
            // On another computer: it isn't asked.
            Helper::Unknown => None,
            _ => Some(Mark::SetUp),
        },
        Provider::Local => match &state?.local {
            Helper::Ready => Some(Mark::Ready),
            Helper::LocalNotRunning => Some(Mark::NotRunning),
            Helper::Unknown => None,
            _ => Some(Mark::SetUp),
        },
        Provider::Nobody => None,
    }
}

/// None of them is here: the words for someone new.
pub fn none_here(found: Found, first: &First, local_host: &str) -> bool {
    let looked = first.look.as_ref().is_some_and(|l| {
        l.claude != Helper::ClaudeMissing || !matches!(l.ollama, Helper::OllamaNotRunning) || !matches!(l.local, Helper::LocalNoAddress | Helper::LocalNotRunning)
    });
    !(found.claude || found.ollama || found.local || first.openrouter || looked || !local_host.trim().is_empty())
}

/// A row's one line.
pub fn row_line(p: Provider, new: bool, ollama: Goes) -> &'static str {
    match p {
        Provider::Claude if new => "For Claude plans. Goes to Anthropic.",
        Provider::Claude => "Uses your Claude plan. Goes to Anthropic.",
        Provider::OpenRouter => "Pay per question. Goes to OpenRouter.",
        Provider::Local => "LM Studio, llama.cpp or another, on this Mac.",
        Provider::Ollama => match ollama {
            Goes::Here => "Free. Your text stays on this Mac.",
            Goes::Cloud => "Your model runs in Ollama\u{2019}s cloud. Goes to Ollama.",
            Goes::Address => "Goes to the computer at Ollama\u{2019}s address.",
            Goes::Untold => "Stays on this Mac, except with cloud models.",
        },
        Provider::Nobody => "",
    }
}

/// Whether a Mac is beside it, or a globe.
fn on_this_mac(p: Provider, ollama: Goes) -> bool {
    match p {
        Provider::Ollama => matches!(ollama, Goes::Here | Goes::Untold),
        Provider::Local => true,
        _ => false,
    }
}

fn place_icon(here: bool) -> &'static str {
    if here { "laptop" } else { "globe" }
}

/// The other program's name in a sentence.
fn program(local_host: &str) -> &'static str {
    crate::local_ai::program_name(local_host).unwrap_or("your program")
}

/// Under the message field with `p` chosen. Not where the text goes (the
/// owner, 2026-12-31: it scares people): the list to choose from,
/// `where_it_goes` and Settings say that.
pub fn under_field(p: Provider) -> String {
    if p == Provider::Nobody { format!("Nothing is sent until you choose \u{b7} {WRITTEN}") } else { WRITTEN.into() }
}

/// Where the text goes, in a sentence or two.
pub fn sentence(p: Provider, ollama: Goes, local_host: &str) -> String {
    match p {
        Provider::Nobody => String::new(),
        Provider::Claude => format!("Your text goes to Anthropic. {TRAINING}"),
        Provider::OpenRouter => "Your text goes to OpenRouter, and from there to the company that runs the model.".into(),
        Provider::Local => format!("Your text goes to {}, which you run on this Mac.", program(local_host)),
        Provider::Ollama => match ollama {
            Goes::Here => "Your text stays on this Mac. With one of Ollama\u{2019}s cloud models, it would go to Ollama.",
            Goes::Cloud => "This model runs in Ollama\u{2019}s cloud, so your text goes to Ollama.",
            Goes::Address => "Your text goes to the computer at Ollama\u{2019}s address.",
            Goes::Untold => "Your text stays on this Mac, except with Ollama\u{2019}s cloud models.",
        }
        .into(),
    }
}

/// The line before it. "Is ready" only where that's known.
pub fn title(p: Provider, name: &str, h: &Helper, ollama: Goes) -> String {
    match (p, h) {
        // (A key: whether it works isn't known.)
        (Provider::OpenRouter, Helper::Ready) => format!("{name} has your key"),
        (Provider::Ollama, Helper::Ready) if ollama == Goes::Cloud => format!("{name} is running"),
        (_, Helper::Ready) => format!("{name} is ready"),
        (_, Helper::Checking) => format!("{name}: checking\u{2026}"),
        (_, Helper::ClaudeUnsure) => format!("{name}: sign-in not checked"),
        _ => name.to_string(),
    }
}

fn small() -> Div {
    div().text_size(px(shape::ui_small())).line_height(px(16.)).text_color(color::muted_foreground())
}

fn heading(words: impl Into<SharedString>) -> Div {
    div().text_size(px(15.)).line_height(px(20.)).font_weight(FontWeight::SEMIBOLD).text_color(color::foreground()).child(words.into())
}

/// The small "i": what it says is shown under it, or put away.
fn about_button(ws: &Workspace, cx: &mut Context<Workspace>) -> Stateful<Div> {
    crate::design::button::icon_inline("ai-about", "info", color::muted_foreground(), color::hover_on_ai())
        .debug_selector(|| "ai-about".into())
        .role(Role::Button)
        .aria_label(if ws.ai_header.first.about { "Hide what happens with files" } else { "What happens with files" })
        .on_click(cx.listener(|ws, _, _, cx| {
            ws.ai_header.first.about = !ws.ai_header.first.about;
            cx.notify();
        }))
}

/// The AIs the panel lists: "Other AI app" only under "More ways to
/// connect".
fn listed(ws: &Workspace) -> Vec<crate::assistants::Row> {
    let all = crate::assistants::rows(ws.assistants_found);
    let (mut first, more): (Vec<_>, Vec<_>) = all.into_iter().partition(|r| r.provider != Provider::Local);
    if more_open(&ws.ai_header.first) {
        first.extend(more);
    }
    first
}

/// Open by hand, or because the one behind it is ready.
fn more_open(first: &First) -> bool {
    first.more.unwrap_or_else(|| first.look.as_ref().is_some_and(|l| l.local == Helper::Ready))
}

/// How many stops the keys have here: the rows, and "More ways".
pub fn stops(ws: &Workspace, cx: &App) -> usize {
    let chat = ws.chat.read(cx);
    if chat.provider == Provider::Nobody && chat.agent_log.is_empty() { listed(ws).len() + 1 } else { 0 }
}

/// Where "More ways to connect" is among them.
const MORE_AT: usize = 3;

/// The up and down arrows, with the keys on a row: to the next one. False:
/// not ours.
pub fn arrow(ws: &mut Workspace, key: &Keystroke, window: &mut Window, cx: &mut Context<Workspace>) -> bool {
    let by = match key.key.as_str() {
        "down" => 1,
        "up" => -1,
        _ => return false,
    };
    if key.modifiers.modified() {
        return false;
    }
    let all: Vec<FocusHandle> = crate::new_chat::list_stops(ws, cx).into_iter().map(|i| ws.sent.chip_focus(i, cx)).collect();
    let Some(at) = all.iter().position(|h| h.is_focused(window)) else { return false };
    let to = (at as isize + by).clamp(0, all.len() as isize - 1) as usize;
    window.focus(&all[to], cx);
    crate::new_chat::keys_moved();
    cx.notify();
    true
}

/// No AI chosen yet: one row for each.
pub fn choose(ws: &Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    let first = &ws.ai_header.first;
    let new = none_here(ws.assistants_found, first, &ws.ai_header.local_host);
    let ollama = crate::ollama_where::goes();
    let open = more_open(first);
    let rows = listed(ws);
    let mut list: Vec<AnyElement> = Vec::new();
    for (n, r) in rows.iter().enumerate() {
        if n == MORE_AT {
            list.push(more_ways(ws, open, cx));
        }
        // (After "More ways", which is a stop itself.)
        let stop = if n >= MORE_AT { n + 1 } else { n };
        let start = new && n == 0;
        let marked = if new { None } else { mark(r.provider, ws.assistants_found, first, ollama) };
        list.push(row(ws, r, stop, start, marked, row_line(r.provider, new, ollama), on_this_mac(r.provider, ollama), cx));
    }
    if rows.len() <= MORE_AT {
        list.push(more_ways(ws, open, cx));
    }
    div()
        .debug_selector(|| "agent-choose".into())
        .flex()
        .flex_col()
        .gap(px(8.))
        .py(px(8.))
        .child(
            div()
                .flex()
                .items_start()
                .gap(px(8.))
                .child(div().debug_selector(move || if new { "agent-add".into() } else { "agent-who".into() }).flex_1().min_w_0().child(heading(if new { ADD } else { WHO })).child(small().pt(px(2.)).child(if new { NEW_TO_THIS } else { ANY_TIME })))
                .child(about_button(ws, cx)),
        )
        .when(first.about, |d| d.child(small().debug_selector(|| "ai-about-words".into()).child(format!("{CAN} {EXCEPT} {}", crate::assistants::FILES_GO))))
        .children(list)
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn row(ws: &Workspace, r: &crate::assistants::Row, stop: usize, start: bool, marked: Option<Mark>, line: &'static str, here: bool, cx: &mut Context<Workspace>) -> AnyElement {
    let (p, id) = (r.provider, format!("choose-{}", key(r.provider)));
    let beside = if start { Some(START_HERE) } else { marked.map(Mark::words) };
    let spoken = [Some(r.name), beside, Some(line)].into_iter().flatten().collect::<Vec<_>>().join(". ");
    // (Darker than the fill green: it's small words.)
    let tone = match marked {
        _ if start => color::link(),
        Some(Mark::Ready) => crate::design::mix(color::success(), color::foreground(), 0.35),
        _ => color::muted_foreground(),
    };
    #[cfg(test)]
    DRAWN.with(|d| d.borrow_mut().push((p, beside, line, here)));
    let sel = id.clone();
    div()
        .id(SharedString::from(id))
        .debug_selector(move || sel.clone())
        .track_focus(&ws.sent.chip_focus(stop, cx))
        .role(Role::Button)
        .aria_label(spoken)
        .w_full()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(10.))
        .py(px(8.))
        .rounded(px(shape::radius()))
        .border_1()
        .border_color(if start { color::link() } else { color::panel_hairline() })
        .cursor_control()
        .hover(|d| d.bg(color::hover_on_ai()))
        .focus_visible(|d| d.bg(color::hover_on_ai()).border_color(color::ring()))
        .child(div().flex_none().size(px(30.)).rounded(px(shape::radius())).bg(color::muted()).flex().items_center().justify_center().child(icon(place_icon(here), 16., color::foreground())))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(1.))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_x(px(8.))
                        .child(div().text_size(px(shape::ui_text())).line_height(px(18.)).font_weight(FontWeight::SEMIBOLD).text_color(color::foreground()).child(r.name))
                        .children(beside.map(|b| div().text_size(px(shape::ui_caption())).line_height(px(16.)).text_color(tone).child(b))),
                )
                .child(small().child(line)),
        )
        .child(icon("chevron-right", 14., color::muted_foreground()))
        // Return and Space are clicks too, GPUI's own.
        .on_click(cx.listener(move |ws, _, window, cx| ws.pick_first(p, window, cx)))
        .into_any_element()
}

fn more_ways(ws: &Workspace, open: bool, cx: &mut Context<Workspace>) -> AnyElement {
    div()
        .flex()
        .child(
            div()
                .id("choose-more")
                .debug_selector(|| "choose-more".into())
                .track_focus(&ws.sent.chip_focus(MORE_AT, cx))
                .role(Role::Button)
                .aria_expanded(open)
                .aria_label(MORE)
                .flex()
                .items_center()
                .gap(px(4.))
                .px(px(6.))
                .py(px(3.))
                .rounded(px(shape::radius()))
                .text_size(px(shape::ui_small()))
                .line_height(px(16.))
                .text_color(color::muted_foreground())
                .cursor_control()
                .hover(|d| d.bg(color::hover_on_ai()))
                .focus_visible(|d| d.bg(color::hover_on_ai()))
                .child(MORE)
                .child(icon(if open { "chevron-down" } else { "chevron-right" }, 12., color::muted_foreground()))
                .on_click(cx.listener(move |ws, _, _, cx| {
                    ws.ai_header.first.more = Some(!open);
                    cx.notify();
                })),
        )
        .into_any_element()
}

impl Workspace {
    /// A row's click: the AI chosen, and the keys to the message field.
    fn pick_first(&mut self, p: Provider, window: &mut Window, cx: &mut Context<Self>) {
        self.ai_header.first.about = false;
        self.pick_model(p, None, window, cx);
    }
}

/// `p`'s name in this panel: the other program's own, if it's known.
pub fn name(ws: &Workspace, p: Provider) -> &'static str {
    match p {
        Provider::Local => crate::local_ai::program_name(&ws.ai_header.local_host).unwrap_or(crate::local_ai::ANY_NAME),
        p => crate::helper_check::provider_name(p),
    }
}

/// The keys' stops in `where_it_goes`, among the panel's own
/// (`Sent::chip_focus`): Claude's privacy settings, and the "i".
const PRIVACY_AT: usize = 20;
const ABOUT_AT: usize = 21;

/// What `where_it_goes` shows: nothing of it, only the title, or all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shows {
    Nothing,
    Title,
    All,
}

fn shows(ws: &Workspace, empty: bool, cx: &App) -> Shows {
    let p = ws.chat.read(cx).provider;
    let helper = crate::helper_check::shown(&ws.helper, p);
    if p == Provider::Nobody || helper.send_blocked().is_some() {
        // The panel says what to do instead; nothing can be sent.
        Shows::Nothing
    } else if crate::where_goes::to_say(p) {
        Shows::All
    } else if empty && matches!(helper, Helper::Checking | Helper::ClaudeUnsure) {
        Shows::Title
    } else {
        Shows::Nothing
    }
}

/// The stops of what `where_it_goes` shows now.
pub fn where_stops(ws: &Workspace, cx: &App) -> Vec<usize> {
    let empty = ws.chat.read(cx).agent_log.iter().all(crate::chat_lines::hidden);
    match shows(ws, empty, cx) {
        Shows::All if ws.chat.read(cx).provider == Provider::Claude => vec![PRIVACY_AT, ABOUT_AT],
        Shows::All => vec![ABOUT_AT],
        _ => Vec::new(),
    }
}

/// Above the message field, quietly, until the first message has gone to
/// this AI (`where_goes`): its name, and where the text goes. In an empty
/// chat (`empty`) also whether it's still being checked.
pub fn where_it_goes(ws: &Workspace, empty: bool, cx: &mut Context<Workspace>) -> Option<AnyElement> {
    let shows = shows(ws, empty, cx);
    if shows == Shows::Nothing {
        return None;
    }
    let p = ws.chat.read(cx).provider;
    let ollama = crate::ollama_where::goes();
    let title = title(p, name(ws, p), &crate::helper_check::shown(&ws.helper, p), ollama);
    let all = shows == Shows::All;
    let words = if all { sentence(p, ollama, &ws.ai_header.local_host) } else { String::new() };
    #[cfg(test)]
    SAID.with(|s| *s.borrow_mut() = (title.clone(), words.clone()));
    let link = (all && p == Provider::Claude).then(|| {
        div()
            .id("agent-claude-privacy")
            .debug_selector(|| "agent-claude-privacy".into())
            .track_focus(&ws.sent.chip_focus(PRIVACY_AT, cx))
            .role(Role::Link)
            .aria_label(PRIVACY_LINK)
            .px(px(4.))
            .rounded(px(shape::radius_small()))
            .text_color(color::link())
            .cursor_control()
            .hover(|d| d.underline())
            .focus_visible(|d| d.bg(color::hover_on_ai()))
            .child(PRIVACY_LINK)
            // A click leaves the keys in the field; Tab brings them here.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(|_, _, cx| cx.open_url(CLAUDE_PRIVACY_URL))
    });
    let about = all.then(|| {
        about_button(ws, cx).on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default()).track_focus(&ws.sent.chip_focus(ABOUT_AT, cx)).rounded(px(shape::radius())).focus_visible(|d| d.bg(color::hover_on_ai()))
    });
    let files = all && ws.ai_header.first.about;
    Some(
        div()
            .debug_selector(|| "agent-chosen".into())
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(2.))
            .px(px(16.))
            .pb(px(10.))
            .text_center()
            .child(small().font_weight(FontWeight::SEMIBOLD).child(title))
            .when(all, |d| d.child(small().max_w(px(320.)).child(words)).child(small().flex().items_center().gap(px(4.)).children(link).children(about)))
            .when(files, |d| d.child(small().max_w(px(320.)).debug_selector(|| "ai-about-words".into()).child(crate::assistants::FILES_GO)))
            .into_any_element(),
    )
}

/// Always there under the message box: that an answer is an AI's and can
/// be wrong. One quiet line (the owner, 2026-12-31), with what the chat
/// used behind a word of it, and Live's cost only near its limit.
pub fn line_under(ws: &Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    let chat = ws.chat.read(cx);
    let words = under_field(chat.provider);
    let near = chat.live_purse.as_ref().filter(|_| ws.live_on).and_then(|p| p.near_limit());
    let words = near.map_or(words.clone(), |n| format!("{words} \u{b7} {n}"));
    #[cfg(test)]
    UNDER.with(|u| *u.borrow_mut() = words.clone());
    let usage = crate::chat_usage::button(ws, cx);
    div()
        .id("agent-written-by-ai")
        .debug_selector(|| "agent-written-by-ai".into())
        .aria_label(words.replace(" \u{b7} ", ". "))
        .mx(px(16.))
        .mb(px(8.))
        .flex()
        .items_center()
        .justify_center()
        .text_center()
        .gap(px(4.))
        .text_size(px(11.))
        .line_height(px(14.))
        .text_color(color::muted_foreground())
        .child(div().min_w_0().child(words))
        .children(usage.map(|u| div().flex().flex_none().gap(px(4.)).child("\u{b7}").child(u)))
        .into_any_element()
}

#[cfg(test)]
type DrawnRow = (Provider, Option<&'static str>, &'static str, bool);

#[cfg(test)]
thread_local! {
    /// The rows drawn: whose, what's beside the name, the line, a Mac or not.
    pub static DRAWN: std::cell::RefCell<Vec<DrawnRow>> = const { std::cell::RefCell::new(Vec::new()) };
    /// `where_it_goes`' title and sentence, as last drawn.
    pub static SAID: std::cell::RefCell<(String, String)> = const { std::cell::RefCell::new((String::new(), String::new())) };
    /// The line under the field, as last drawn.
    pub static UNDER: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

#[cfg(test)]
#[path = "ai_first_tests.rs"]
mod tests;
