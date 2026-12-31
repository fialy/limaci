//! The first chat's three steps, for someone who never had one (the owner,
//! 2026-12-31): the AI breaks a topic into small notes, he writes what he
//! knows in the first, and it asks him about it. The first step is in the
//! empty chat (`welcome`); the others are in a strip above the message
//! field (`strip`). Skip ends it for good, and so does a quiz that begins.
//!
//! What's kept, in `meta` on this Mac only: the step and its notes' uids.
//! All else is read from the notes and the chat as they are, so a note
//! that's deleted, an answer that fails or another chat only changes what
//! the strip offers. The notes are made by the AI's own tools.

use crate::agent_panel::Line;
use crate::app::{Provider, Workspace};
use crate::chat::Chat;
use crate::design::button::{Kind, button};
use crate::design::{Pointer, color, shape};
use gpui::prelude::FluentBuilder;
use gpui::*;
use learning_skills_core::{Block, DocId, Library};

const KEY: &str = "first_chat.steps";
const OVER: &str = "over";

const QUESTION: &str = "What do you want to learn?";
const HOW: &str = "Three small steps show you how it works.";
const STEPS: [&str; 3] = ["Break a topic into small notes", "Explain one in your own words", "Let me quiz you"];
/// The start of his own request, put in the field.
pub(crate) const OWN: &str = "Break this into pieces, as notes under this one: ";
const EXAMPLE: &str = "Break machine learning into pieces, as notes under this one";
const AGAIN: &str = "Break this into pieces, as notes under this one";
pub(crate) const CHECK: &str = "Check my explanation of this note: what I wrote under \u{201C}In my own words\u{201D} in it, or in this chat. If I haven\u{2019}t explained it yet (nothing there, or only a line that says to write there), ask me to explain it in my own words, here or in the note. Don\u{2019}t judge an empty text, and don\u{2019}t write the explanation for me.";
const QUIZ: &str = "Quiz me on this note";

/// The buttons' places among the panel's stops (`Sent::chip_focus`).
const AT: usize = 30;

/// Where he is, with the notes' uids.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum At {
    /// Not begun.
    #[default]
    New,
    /// The note the pieces go under, and what was asked for it. `None`:
    /// nothing was sent yet, by him either.
    Asked { note: String, words: Option<String> },
    /// The first piece, and its text (`print`) while it's still the AI's.
    Write { note: String, piece: String, was: String },
    /// He wrote in it.
    Written { note: String, piece: String },
    Quiz { note: String, piece: String },
    Over,
}

impl At {
    fn read(kept: &str) -> At {
        let parts: Vec<String> = kept.split('\t').map(str::to_string).collect();
        match parts.iter().map(String::as_str).collect::<Vec<_>>()[..] {
            ["asked", note] => At::Asked { note: note.into(), words: None },
            ["asked", note, words] => At::Asked { note: note.into(), words: Some(words.into()) },
            ["write", note, piece, was] => At::Write { note: note.into(), piece: piece.into(), was: was.into() },
            ["written", note, piece] => At::Written { note: note.into(), piece: piece.into() },
            ["quiz", note, piece] => At::Quiz { note: note.into(), piece: piece.into() },
            // Something newer: rather not at all than in the way.
            _ => At::Over,
        }
    }

    fn kept(&self) -> String {
        match self {
            At::New => String::new(),
            At::Asked { note, words: None } => format!("asked\t{note}"),
            At::Asked { note, words: Some(w) } => format!("asked\t{note}\t{}", w.replace('\t', " ")),
            At::Write { note, piece, was } => format!("write\t{note}\t{piece}\t{was}"),
            At::Written { note, piece } => format!("written\t{note}\t{piece}"),
            At::Quiz { note, piece } => format!("quiz\t{note}\t{piece}"),
            At::Over => OVER.into(),
        }
    }

    fn notes(&self) -> Option<(&str, Option<&str>)> {
        match self {
            At::New | At::Over => None,
            At::Asked { note, .. } => Some((note, None)),
            At::Write { note, piece, .. } | At::Written { note, piece } | At::Quiz { note, piece } => Some((note, Some(piece))),
        }
    }
}

/// The one chat's, for every window.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct FirstSteps {
    at: At,
    /// "Check my explanation" was sent, and its answer isn't there yet.
    checking: bool,
    /// The same for "Quiz me".
    quizzing: bool,
    /// The AI was at work when last looked.
    was_busy: bool,
    /// "My own topic…" was pressed, and nothing sent since.
    own: bool,
}

impl FirstSteps {
    /// As kept, when the app starts.
    pub(crate) fn load() -> FirstSteps {
        let at = crate::persistence::read_meta(KEY).filter(|k| !k.is_empty()).map_or(At::New, |k| At::read(&k));
        FirstSteps { at, ..FirstSteps::default() }
    }
}

fn set(chat: &mut Chat, at: At) {
    if chat.first_steps.at != at {
        crate::persistence::write_meta(KEY, &at.kept());
        chat.first_steps.at = at;
    }
}

/// A note's words, all of them, in few letters.
fn print(lib: &Library, id: DocId) -> String {
    lib.get(id).map(|d| print_of(&d.blocks)).unwrap_or_else(|| "0".into())
}

fn print_of(blocks: &[Block]) -> String {
    fn words(blocks: &[Block], out: &mut String) {
        for b in blocks {
            out.push_str(b.text.text.trim());
            words(&b.children, out);
        }
    }
    let mut all = String::new();
    words(blocks, &mut all);
    if all.is_empty() {
        return "0".into();
    }
    // FNV-1a: the same in every version of the app.
    let hash = all.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    format!("{hash:x}")
}

/// Note `id` as the AI made or left it, newest first, and as it was before
/// that: what an Undo puts back. From its list of changes.
fn the_ais(id: DocId) -> Vec<String> {
    let journal = crate::ai_journal::journal();
    let touched = journal.entries.iter().rev().flat_map(|e| &e.notes).filter(|t| t.id == id);
    touched.flat_map(|t| [&t.after, &t.before]).flatten().map(|d| print_of(&d.blocks)).collect()
}

/// Note `id` has words, and not those it had (`was`) nor the AI's.
fn has_his(lib: &Library, id: DocId, was: &str) -> bool {
    let now = print(lib, id);
    now != "0" && now != was && !the_ais(id).contains(&now)
}

/// The turn that just ended had an answer: not an error, nor stopped.
fn answered(log: &[Line]) -> bool {
    let turn = log.iter().rposition(|l| matches!(l, Line::User(_))).map_or(log, |i| &log[i..]);
    let failed = |l: &Line| matches!(l, Line::Error(_)) || matches!(l, Line::System(t) if t == crate::chat::STOPPED);
    turn.iter().any(|l| matches!(l, Line::Assistant(t) if !t.trim().is_empty())) && !turn.iter().any(failed)
}

/// The step as the chat and the notes are now: on to the next one, or back
/// to one that can be done. `had`: there's a saved chat.
fn next(chat: &Chat, lib: &Library, had: bool) -> FirstSteps {
    let (now, busy) = (&chat.first_steps, chat.busy());
    let mut next = FirstSteps { was_busy: busy, ..now.clone() };
    // Someone who had a chat isn't new, also once it's deleted.
    match &mut next.at {
        at @ At::New if had => *at = At::Over,
        At::Asked { words, .. } if had && words.is_none() => *words = Some(String::new()),
        _ => {}
    }
    let Some((note, piece)) = now.at.notes().map(|(n, p)| (n.to_string(), p.map(str::to_string))) else { return next };
    if chat.quiz.is_some() {
        next.at = At::Over;
        return next;
    }
    let piece_was = piece.is_some();
    let Some((piece, id)) = piece.and_then(|p| lib.id_for_slug(&p).map(|id| (p, id))) else {
        if !busy {
            // The first of the notes made, also after that one was deleted.
            let first = lib.id_for_slug(&note).and_then(|id| lib.children(id).first().copied());
            match first.and_then(|id| Some((lib.slug(id)?.to_string(), id))) {
                Some((piece, id)) => next.at = At::Write { note, piece, was: the_ais(id).into_iter().next().unwrap_or_else(|| print(lib, id)) },
                None if piece_was => next.at = At::Asked { note, words: Some(String::new()) },
                None => {}
            }
            (next.checking, next.quizzing) = (false, false);
        }
        return next;
    };
    match &now.at {
        At::Write { was, .. } => {
            // (While it works, its change may be here before it's listed.)
            let at_rest = !busy || !now.was_busy;
            let has = print(lib, id);
            if at_rest && has_his(lib, id, was) {
                next.at = At::Written { note, piece };
            } else if has != *was && the_ais(id).contains(&has) {
                // Kept: the list of changes doesn't go back for ever.
                next.at = At::Write { note, piece, was: has };
            }
        }
        At::Written { .. } if now.checking && now.was_busy && !busy => {
            next.checking = false;
            // An error or a stop: it can be asked again.
            if answered(&chat.agent_log) {
                next.at = At::Quiz { note, piece };
            }
        }
        At::Quiz { .. } if now.quizzing && now.was_busy && !busy => {
            next.quizzing = false;
            if answered(&chat.agent_log) {
                next.at = At::Over;
            }
        }
        _ => {}
    }
    next
}

/// The chat or the notes changed: keep the step it's at now.
pub(crate) fn follow(ws: &mut Workspace, cx: &mut Context<Workspace>) {
    let next = next(ws.chat.read(cx), ws.lib(cx), !ws.sh(cx).chats.is_empty());
    let now = &ws.chat.read(cx).first_steps;
    if *now == next {
        return;
    }
    let ended = now.was_busy && !next.was_busy;
    let empty = match &next.at {
        At::Asked { note, .. } if ended => ws.lib(cx).id_for_slug(note),
        _ => None,
    };
    ws.chat.update(cx, |c, _| {
        set(c, next.at.clone());
        c.first_steps = next;
    });
    // Kept for the AI (`fills`), which made nothing of it: if he left it
    // meanwhile and it's still blank, it goes, as any other. "Ask again"
    // makes another.
    // (Unless a question about it still waits.)
    if let Some(id) = empty.filter(|&id| !ws.chat.read(cx).waiting().iter().any(|q| q.note.as_deref() == ws.lib(cx).slug(id))) {
        ws.no_picture_came(id, cx);
    }
}

/// When the app starts, with its notes open again: the topic's note, left
/// empty in the middle of an answer, goes as any blank one he leaves.
pub(crate) fn at_start(ws: &mut Workspace, cx: &mut Context<Workspace>) {
    follow(ws, cx);
    let At::Asked { note, .. } = &ws.chat.read(cx).first_steps.at else { return };
    let Some(id) = ws.lib(cx).id_for_slug(note).filter(|&id| ws.lib(cx).is_blank(id)) else { return };
    // (The steps made it, in the last run.)
    ws.shared.update(cx, |sh, _| sh.made_here.insert(id));
    ws.no_picture_came(id, cx);
}

/// His own topic is about to be sent: in a note of its own, also when he
/// looked at another one after "My own topic…". What he sends, if it's that.
pub(crate) fn before_sending(ws: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) -> Option<String> {
    let words = his_topic(ws, cx)?;
    its_note(ws, None, window, cx);
    Some(words)
}

/// What's in the field, if it's his own topic.
pub(crate) fn his_topic(ws: &Workspace, cx: &App) -> Option<String> {
    let steps = &ws.chat.read(cx).first_steps;
    let words = ws.agent_text(cx).trim().to_string();
    (steps.own && !ws.live_on && matches!(steps.at, At::Asked { .. }) && words.starts_with(OWN.trim_end())).then_some(words)
}

/// Return was pressed: if the field is empty now, it went.
pub(crate) fn after_sending(ws: &mut Workspace, topic: Option<String>, cx: &mut Context<Workspace>) {
    if !ws.chat.read(cx).first_steps.own || !ws.agent_text(cx).trim().is_empty() {
        return;
    }
    ws.chat.update(cx, |c, _| {
        c.first_steps.own = false;
        if let (Some(words), At::Asked { note, .. }) = (topic, c.first_steps.at.clone()) {
            set(c, At::Asked { note, words: Some(words) });
        }
    });
}

/// `id` is the note the AI is filling now: left behind while it's still
/// empty, it stays.
pub(crate) fn fills(ws: &Workspace, id: DocId, cx: &App) -> bool {
    let c = ws.chat.read(cx);
    c.busy() && matches!(&c.first_steps.at, At::Asked { note, .. } if ws.lib(cx).slug(id) == Some(note))
}

/// The empty chat shows the three steps: never a chat before, and none of
/// it done.
pub(crate) fn is_new(ws: &Workspace, cx: &App) -> bool {
    ws.sh(cx).chats.is_empty() && matches!(ws.chat.read(cx).first_steps.at, At::New | At::Asked { words: None, .. })
}

/// What a button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Do {
    Own,
    Example,
    Again,
    Open,
    Check,
    Quiz,
    QuizLoud,
    Skip,
    Voice,
}

impl Do {
    fn name(self) -> &'static str {
        match self {
            Do::Own => "first-own",
            Do::Example => "first-example",
            Do::Again => "first-again",
            Do::Open => "first-open",
            Do::Check => "first-check",
            Do::Quiz => "first-quiz",
            Do::QuizLoud => "first-quiz-loud",
            Do::Skip => "first-skip",
            Do::Voice => "first-voice",
        }
    }

    /// It sends something now.
    fn asks(self) -> bool {
        matches!(self, Do::Example | Do::Again | Do::Check | Do::Quiz | Do::QuizLoud)
    }
}

/// Whether the AI can be asked something now.
fn can_ask(ws: &Workspace, cx: &App) -> bool {
    let c = ws.chat.read(cx);
    !ws.live_on && !c.busy() && c.quiz.is_none() && c.provider != Provider::Nobody && crate::helper_check::shown(&ws.helper, c.provider).send_blocked().is_none()
}

/// The buttons of the empty chat, top to bottom.
const FIRST: [Do; 4] = [Do::Own, Do::Example, Do::Skip, Do::Voice];

/// The panel's stops here, after the ones `new_chat` has.
pub(crate) fn stops(ws: &Workspace, in_the_middle: bool, cx: &App) -> Vec<usize> {
    let buttons = if in_the_middle { FIRST.to_vec() } else { says(ws, cx).map(|s| s.buttons.into_iter().map(|b| b.0).collect()).unwrap_or_default() };
    buttons.into_iter().filter(|b| !b.asks() || can_ask(ws, cx)).map(|b| AT + b as usize).collect()
}

/// A button that Tab reaches; Return and Space press it (GPUI's own).
fn press(ws: &Workspace, what: Do, label: String, kind: Kind, cx: &mut Context<Workspace>) -> AnyElement {
    let can = !what.asks() || can_ask(ws, cx);
    button(what.name(), label.clone(), kind, can)
        // As high as the one with a border beside it.
        .when(kind == Kind::Primary, |d| d.border_1().border_color(transparent_black()))
        .role(Role::Button)
        .aria_label(label)
        .when(can, |d| {
            d.track_focus(&ws.sent.chip_focus(AT + what as usize, cx))
                .focus_visible(|d| d.shadow(vec![crate::design::shadow::ring(color::ring(), 2.)]))
                .on_click(cx.listener(move |ws, _, window, cx| act(ws, what, window, cx)))
        })
        .into_any_element()
}

/// Quieter than a button: Skip, and "Use your voice".
fn quiet(ws: &Workspace, what: Do, label: &'static str, cx: &mut Context<Workspace>) -> AnyElement {
    div()
        .id(what.name())
        .debug_selector(move || what.name().into())
        .track_focus(&ws.sent.chip_focus(AT + what as usize, cx))
        .role(Role::Button)
        .aria_label(label)
        .flex_none()
        .px(px(8.))
        .py(px(4.))
        .rounded(px(shape::radius()))
        .text_size(px(shape::ui_small()))
        .text_color(color::muted_foreground())
        .cursor_control()
        .hover(|d| d.bg(color::hover_on_ai()))
        .focus_visible(|d| d.bg(color::hover_on_ai()))
        .child(label)
        .on_click(cx.listener(move |ws, _, window, cx| act(ws, what, window, cx)))
        .into_any_element()
}

fn act(ws: &mut Workspace, what: Do, window: &mut Window, cx: &mut Context<Workspace>) {
    if what.asks() && !can_ask(ws, cx) {
        return;
    }
    follow(ws, cx);
    let at = ws.chat.read(cx).first_steps.at.clone();
    let id_of = |uid: Option<&str>, ws: &Workspace, cx: &App| uid.and_then(|u| ws.lib(cx).id_for_slug(u));
    let piece = id_of(at.notes().and_then(|n| n.1), ws, cx);
    match what {
        Do::Skip => {
            // (Told: the other windows show it too.)
            ws.chat.update(cx, |c, cx| {
                set(c, At::Over);
                cx.notify();
            });
            if let (At::Asked { .. }, Some(id)) = (&at, id_of(at.notes().map(|n| n.0), ws, cx)) {
                ws.no_picture_came(id, cx);
            }
            ws.focus_agent(window, cx);
        }
        Do::Voice => ws.show_settings(Some(crate::settings_overlay::Section::Help), window, cx),
        Do::Own => {
            its_note(ws, None, window, cx);
            ws.chat.update(cx, |c, _| c.first_steps.own = true);
            let typed = ws.agent_text(cx);
            if !typed.starts_with(OWN.trim_end()) {
                ws.set_agent_text(&format!("{OWN}{}", typed.trim_start()), cx);
            }
            ws.focus_agent(window, cx);
        }
        Do::Example => {
            its_note(ws, Some(EXAMPLE), window, cx);
            send(ws, EXAMPLE, cx);
        }
        // The same as before, by its name, also when its note is gone.
        Do::Again => {
            let words = if let At::Asked { words: Some(w), .. } = &at { w.clone() } else { String::new() };
            let note = id_of(at.notes().map(|n| n.0), ws, cx);
            if note.is_none() {
                its_note(ws, None, window, cx);
            }
            if about(ws, note.or(ws.current), window, cx) {
                send(ws, if words.is_empty() { AGAIN } else { &words }, cx);
            }
        }
        Do::Open => {
            if let Some(id) = piece {
                ws.open(id, window, cx);
            }
        }
        Do::Check => {
            if about(ws, piece, window, cx) && send(ws, CHECK, cx) {
                ws.chat.update(cx, |c, _| c.first_steps.checking = true);
            }
        }
        Do::Quiz => {
            if about(ws, piece, window, cx) && send(ws, QUIZ, cx) {
                ws.chat.update(cx, |c, _| c.first_steps.quizzing = true);
            }
        }
        // `follow` sees that it began.
        Do::QuizLoud => {
            if about(ws, piece, window, cx) {
                ws.start_quiz(cx);
            }
        }
    }
    cx.notify();
}

/// Note `id` open, and the AI panel there with the keys in its field, in a
/// window with room for one of them too.
fn beside(ws: &mut Workspace, id: DocId, window: &mut Window, cx: &mut Context<Workspace>) {
    if ws.current != Some(id) {
        ws.open(id, window, cx);
    }
    to_the_ai(ws, window, cx);
}

fn to_the_ai(ws: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    ws.panel_to_front(crate::narrow::Front::Ai, cx);
    ws.focus_agent(window, cx);
}

/// `beside`, to ask about it. Locked from the AI: that's said, and no.
fn about(ws: &mut Workspace, id: Option<DocId>, window: &mut Window, cx: &mut Context<Workspace>) -> bool {
    let Some(id) = id else { return false };
    if let Some(why) = ws.no_quiz_on(Some(id), cx) {
        ws.editor.update(cx, |ed, cx| ed.show_notice(why, cx));
        return false;
    }
    beside(ws, id, window, cx);
    true
}

/// A new note for the topic, open, so no other note is changed; the one from
/// before while there's nothing under it. `words`: what's asked now.
fn its_note(ws: &mut Workspace, words: Option<&str>, window: &mut Window, cx: &mut Context<Workspace>) {
    let at = &ws.chat.read(cx).first_steps.at;
    let before = if let At::Asked { words, .. } = at { words.clone() } else { None };
    let had = at.notes().and_then(|n| ws.lib(cx).id_for_slug(n.0)).filter(|&id| ws.lib(cx).children(id).is_empty());
    let id = had.unwrap_or_else(|| ws.create_doc(None, window, cx));
    if let Some(note) = ws.lib(cx).slug(id).map(str::to_string) {
        let words = words.map(str::to_string).or(before);
        ws.chat.update(cx, |c, _| set(c, At::Asked { note, words }));
    }
    beside(ws, id, window, cx);
}

/// Sent at once; what's in the field stays there. Whether it went.
fn send(ws: &mut Workspace, words: &str, cx: &mut Context<Workspace>) -> bool {
    if ws.changed_elsewhere(cx) {
        return false;
    }
    let (note, screen, from) = (ws.current_uid(cx), ws.on_screen(cx), ws.lift_from(cx));
    let went = ws.chat.update(cx, |c, cx| c.start_alone(words.to_string(), note, screen, cx)).is_ok();
    if went {
        ws.message_went(from, cx);
    }
    went
}

/// The first chat of all, in the middle of the panel.
pub(crate) fn welcome(ws: &Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    let step = |i: usize| {
        div()
            .flex()
            .gap(px(10.))
            .child(
                div()
                    .flex_none()
                    .size(px(20.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(shape::ui_caption()))
                    .font_weight(FontWeight::SEMIBOLD)
                    .map(|d| if i == 0 { d.bg(color::button_primary()).text_color(color::button_primary_foreground()) } else { d.bg(color::muted()).text_color(color::muted_foreground()) })
                    .child((i + 1).to_string()),
            )
            .text_size(px(shape::ui_text()))
            .line_height(px(20.))
    };
    let seen = |what: Do, b: AnyElement, cx: &App| div().relative().child(b).child(crate::new_chat::in_view(ws, AT + what as usize, cx));
    let own = press(ws, Do::Own, "My own topic\u{2026}".into(), Kind::Primary, cx);
    let own = seen(Do::Own, own, cx);
    let example = press(ws, Do::Example, "Machine learning".into(), Kind::Secondary, cx);
    let example = seen(Do::Example, example, cx);
    let skip = quiet(ws, Do::Skip, "Skip", cx);
    let voice = quiet(ws, Do::Voice, crate::new_chat::USE_VOICE, cx);
    let row = |i: usize| div().px(px(14.)).py(px(10.)).when(i > 0, |d| d.border_t_1().border_color(color::border()).text_color(color::muted_foreground()));
    div()
        .debug_selector(|| "agent-first-chat".into())
        .flex_1()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(10.))
        .py(px(12.))
        .child(crate::new_chat::snail(84.))
        .child(crate::new_chat::heading(QUESTION))
        .child(div().text_center().text_size(px(shape::ui_text())).text_color(color::muted_foreground()).child(HOW))
        .child(
            div()
                .debug_selector(|| "first-steps".into())
                .w_full()
                .max_w(px(360.))
                .rounded(px(10.))
                .border_1()
                .border_color(color::border())
                .child(row(0).child(step(0).child(div().flex_1().min_w_0().flex().flex_col().gap(px(8.)).child(STEPS[0]).child(div().flex().flex_wrap().gap(px(8.)).child(own).child(example)))))
                .children([1, 2].map(|i| row(i).child(step(i).child(div().flex_1().min_w_0().child(STEPS[i]))))),
        )
        .child(div().flex().gap(px(4.)).child(seen(Do::Skip, skip, cx)).child(seen(Do::Voice, voice, cx)))
        .into_any_element()
}

/// What the strip says.
struct Says {
    step: usize,
    words: &'static str,
    buttons: Vec<(Do, String, Kind)>,
}

/// Nothing while the AI is at work, or in the chat `welcome` is in.
fn says(ws: &Workspace, cx: &App) -> Option<Says> {
    let (c, lib) = (ws.chat.read(cx), ws.lib(cx));
    if c.busy() || c.quiz.is_some() || (is_new(ws, cx) && c.agent_log.iter().all(crate::chat_lines::hidden)) {
        return None;
    }
    let at = &next(c, lib, !ws.sh(cx).chats.is_empty()).at;
    let (note, piece) = at.notes()?;
    let piece = piece.and_then(|p| lib.id_for_slug(p));
    let (step, words, mut buttons) = match (at, piece) {
        (At::Quiz { .. }, Some(_)) => (3, "Now let me quiz you on this note.", vec![(Do::Quiz, "Quiz me".to_string(), Kind::Primary), (Do::QuizLoud, "Quiz me out loud".to_string(), Kind::Secondary)]),
        (At::Write { .. }, Some(id)) => {
            let title: String = crate::search_overlay::title_of(lib, id);
            let short = if title.chars().count() > 28 { format!("{}\u{2026}", title.chars().take(27).collect::<String>().trim_end()) } else { title };
            // (It's open: nothing to open.)
            let open = (ws.current != Some(id)).then(|| (Do::Open, format!("Open \u{201C}{short}\u{201D}"), Kind::Primary));
            (2, "Open the first note and write what you already know about it.", open.into_iter().collect())
        }
        (At::Written { .. }, Some(_)) => (2, "Shall I look at what you wrote?", vec![(Do::Check, "Check my explanation".to_string(), Kind::Primary)]),
        // Its topic is known, or there's something in the note to go by.
        _ if matches!(at, At::Asked { words: Some(w), .. } if !w.is_empty()) || lib.id_for_slug(note).is_some_and(|id| !lib.is_blank(id)) => (1, "There are no small notes yet. Ask the AI again.", vec![(Do::Again, "Ask again".to_string(), Kind::Primary)]),
        _ => (1, "Break a topic into small notes.", vec![(Do::Own, "My own topic\u{2026}".to_string(), Kind::Primary)]),
    };
    buttons.push((Do::Skip, "Skip".into(), Kind::Secondary));
    Some(Says { step, words, buttons })
}

/// The next step, above the message field.
pub(crate) fn strip(ws: &Workspace, cx: &mut Context<Workspace>) -> Option<AnyElement> {
    let Says { step, words, buttons } = says(ws, cx)?;
    let buttons: Vec<AnyElement> =
        buttons.into_iter().map(|(what, label, kind)| if what == Do::Skip { quiet(ws, what, "Skip", cx) } else { press(ws, what, label, kind, cx) }).collect();
    let said = format!("Step {step} of 3. {words}");
    Some(
        div()
            .id("first-strip")
            .debug_selector(|| "first-strip".into())
            .role(Role::Group)
            // VoiceOver says the next step when it comes, wherever he is.
            .a11y_synthetic_children(move |b| {
                let mut n = accesskit::Node::new(Role::Label);
                n.set_value(said);
                n.set_live(accesskit::Live::Polite);
                b.push_child(b.synthetic_node_id("words"), n);
            })
            .flex_none()
            .mx(px(12.))
            .mb(px(8.))
            .px(px(14.))
            .py(px(10.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(12.))
            .border_1()
            .border_color(color::border())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().text_size(px(shape::ui_caption())).line_height(px(16.)).text_color(color::muted_foreground()).child(format!("Step {step} of 3")))
                    .child(div().text_size(px(shape::ui_text())).line_height(px(18.)).font_weight(FontWeight::MEDIUM).text_color(color::foreground()).child(words))
                    .child(div().pt(px(8.)).flex().flex_wrap().items_center().gap(px(6.)).children(buttons)),
            )
            .child(crate::new_chat::snail(62.))
            .into_any_element(),
    )
}

#[cfg(test)]
#[path = "first_steps_tests.rs"]
pub(crate) mod tests;
