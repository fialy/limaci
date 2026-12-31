//! Agent panel: a chat column between the editor and the right column, on
//! a sheet of its own (`color::agent_surface()`) with a resizable left
//! edge. Its header, the transcript, and a composer card at the bottom
//! (mic, the message field, send).
//!
//! Your messages are bubbles on the right; replies are full width,
//! rendered as Markdown by read-only editors (`Workspace::reply_views`),
//! with one copy button under a whole answer; system lines are small and
//! muted.
//!
//! Also the pure parts of the agent wiring: reading `claude -p
//! --output-format stream-json` lines, and trimming a chat's earlier turns
//! into a prompt section or an Ollama history.

use crate::app::Workspace;
use crate::design::tooltip::Tipped;
use crate::design::{Pointer, color, icon, shadow};
use gpui::prelude::FluentBuilder;
use gpui::*;

/// The panel's least width, which it also starts with (and goes back to on
/// a double click on its edge), and its most. In a small window the side
/// panels make way for it: `narrow`.
pub const AGENT_MIN_W: f32 = 400.;
pub const AGENT_W: f32 = AGENT_MIN_W;
pub const AGENT_MAX_W: f32 = 640.;
/// The editor never gets narrower than this because of the panel.
pub const EDITOR_MIN_W: f32 = 360.;
/// Within this of the bottom counts as at the bottom (a streaming reply
/// keeps it there).
pub const BOTTOM_SLOP: f32 = 24.;

#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    User(String),
    Assistant(String),
    System(String),
    /// A system line that's an error (shown with an alert icon).
    Error(String),
}

/// A chat to copy: what was asked and answered, in Markdown. The steps
/// and the app's own lines stay out.
pub(crate) fn chat_markdown(lines: &[Line]) -> String {
    let said = lines.iter().filter_map(|l| match l {
        Line::User(t) => Some(("You", t.trim())),
        Line::Assistant(t) => Some(("Assistant", t.trim())),
        Line::System(_) | Line::Error(_) => None,
    });
    said.filter(|(_, t)| !t.is_empty()).map(|(who, t)| format!("**{who}:**\n\n{t}")).collect::<Vec<_>>().join("\n\n")
}

/// The answers in a chat: each turn's first and last piece of text (its
/// steps come between them). A turn with no text has none.
pub(crate) fn answers(log: &[Line]) -> Vec<(usize, usize)> {
    let mut all: Vec<(usize, usize)> = Vec::new();
    let mut open = false;
    for (i, l) in log.iter().enumerate() {
        match l {
            Line::User(_) => open = false,
            Line::Assistant(t) if !t.trim().is_empty() => match all.last_mut().filter(|_| open) {
                Some(a) => a.1 = i,
                None => {
                    all.push((i, i));
                    open = true;
                }
            },
            _ => {}
        }
    }
    all
}

/// The whole answer that line `i` is a piece of, in Markdown: its pieces
/// in order, a blank line between two. The steps stay out.
pub(crate) fn answer_markdown(log: &[Line], i: usize) -> Option<String> {
    let (first, last) = answers(log).into_iter().find(|a| (a.0..=a.1).contains(&i))?;
    let pieces: Vec<&str> = log[first..=last].iter().filter_map(|l| if let Line::Assistant(t) = l { Some(t.as_str()) } else { None }).filter(|t| !t.trim().is_empty()).collect();
    Some(match pieces[..] {
        [one] => one.to_string(),
        _ => pieces.iter().map(|t| t.trim_matches('\n')).collect::<Vec<_>>().join("\n\n"),
    })
}

pub fn render(ws: &Workspace, width: f32, window: &mut Window, cx: &mut Context<Workspace>) -> impl IntoElement {
    let scroll = ws.agent_scroll.clone();
    // First: the chat's end follows the message field's height.
    crate::field_size::frame(ws, window, cx);
    // The one chat's lines (`Chat`), as this window draws them.
    let (log, error_details) = {
        let c = ws.chat.read(cx);
        (c.agent_log.clone(), c.error_details.clone())
    };
    let is_empty = log.iter().all(crate::chat_lines::hidden);
    // Each answer has one copy button, under its end once it's finished
    // (stopped and failed too), seen as its line is (`quiet_line`).
    let all_answers = answers(&log);
    let writing = all_answers.last().copied().filter(|a| ws.chat.read(cx).agent_streaming && !log[a.1..].iter().any(|l| matches!(l, Line::User(_))));
    // Until the turn is over: the working mark at the end (`ai_mark`).
    let working = crate::ai_mark::working(ws.chat.read(cx));
    // Followed, and at its end when last laid out: at its end in this frame
    // too, whatever took room from it with no text coming to scroll it (the
    // message field growing, a line above it, a lower window). So the mark
    // stays under the text, in view. Moved off the end (the bar's thumb,
    // which tells nobody), it's left where it was put.
    if working.is_some() && ws.agent_follow && at_bottom(&scroll) {
        scroll.scroll_to_bottom();
    }
    // Tool lines: one line a turn, or their steps (`live_steps::Look`).
    let one_line = crate::live_steps::look() == crate::live_steps::Look::OneLine;
    let turns = crate::step_pill::pills(ws, &log, cx);
    let pills = if one_line { turns.clone() } else { Default::default() };
    let blocks: std::collections::HashMap<usize, crate::live_steps::Block> =
        if one_line { Default::default() } else { step_blocks(ws, &log, cx).into_iter().map(|b| (b.start, b)).collect() };
    // Each edit step's journal entry: undone or not, and can be redone.
    let undo_state: std::collections::HashMap<u64, (bool, bool)> = {
        let ids: Vec<u64> = blocks.values().flat_map(|b| b.items.iter()).flat_map(|it| match it {
            crate::live_steps::Item::Step(s) => vec![s.journal],
            crate::live_steps::Item::Group { steps, .. } | crate::live_steps::Item::Fold { steps, .. } => steps.iter().map(|s| s.journal).collect(),
        }).flatten().collect();
        let lib = ws.lib(cx);
        let j = crate::ai_journal::journal();
        j.entries.iter().filter(|e| ids.contains(&e.id) && e.can_undo()).map(|e| (e.id, (e.is_undone(lib), e.can_redo()))).collect()
    };
    // The last turn (your last message and all after it) is at least the
    // room high: sent, the message is at the room's top, and the answer
    // grows down under it with nothing scrolling until it fills the room.
    let last_sent = log.iter().rposition(|l| matches!(l, Line::User(_)));
    // The one sent from here stays at the top; and on its way there
    // (`sent_lift`).
    ws.sent.hold(&scroll, last_sent.is_some());
    let lift = crate::sent_lift::now(ws, &log, width, window, cx);
    let turn_start = ws.sent.turn_start(last_sent);
    // Where it starts in `transcript`, and the gap above it.
    let mut turn_at: Option<(usize, f32)> = None;
    let mut skip_to = 0;
    // The transcript's length where the answer began, and after its last
    // piece so far.
    let mut next_answer = all_answers.iter().copied().peekable();
    let mut answer_at = 0;
    let mut piece_end = None;
    let mut transcript: Vec<AnyElement> = Vec::new();
    // The line at the cut: before the first line at or past it (after a
    // steps block it falls in), or at the end.
    let mut cut = ws.chat.read(cx).cut_line();
    // The pill of the turn at hand: under your message, or with its text
    // (below).
    let mut turn_pill = None;
    for (i, l) in log.iter().enumerate() {
        if let Some(t) = pills.get(&i) {
            turn_pill = Some(t);
            if t.last_text.is_none() {
                transcript.extend(pill_row(ws, t, None, width, window, cx));
            }
        }
        if let Some((_, words)) = cut.filter(|&(at, _)| i >= at) {
            transcript.push(cut_line_view(words));
            cut = None;
        }
        if i < skip_to {
            continue;
        }
        if one_line && crate::live_steps::tool_of(l).is_some() || crate::chat_lines::hidden(l) {
            continue;
        }
        if working.is_some() && i + 1 == log.len() && matches!(l, Line::Assistant(t) if t.is_empty()) {
            continue;
        }
        if let Some(b) = blocks.get(&i) {
            skip_to = b.end + 1;
            if let Some(el) = steps_block(ws, b, &undo_state, cx) {
                transcript.push(div().pt(px(8.)).child(el).into_any_element());
            }
            continue;
        }
        // 16pt between turns (before each message of yours), 8pt within.
        let mut gap = if log[..i].iter().all(crate::chat_lines::hidden) {
            if matches!(l, Line::User(_)) { TOP_GAP } else { 0. }
        } else if matches!(l, Line::User(_)) { 16. } else { 8. };
        // Two pieces with nothing drawn between them read as two
        // paragraphs: their own margins are the space.
        if matches!(l, Line::Assistant(_)) && piece_end == Some(transcript.len()) {
            gap = 0.;
        }
        while next_answer.peek().is_some_and(|a| a.1 < i) {
            next_answer.next();
        }
        let answer = next_answer.peek().copied().filter(|a| a.0 <= i);
        if answer.is_some_and(|a| a.0 == i) {
            answer_at = transcript.len();
        }
        if Some(i) == turn_start {
            // (The gap under the header is its turn's own, which is as tall
            // as the room with it: nothing scrolls for it.)
            turn_at = Some((transcript.len(), (gap - TOP_GAP).max(0.)));
            gap = TOP_GAP;
        }
        let row = match l {
            Line::User(t) => user_bubble(ws, i, t, lift.as_ref().is_some_and(|l| l.line() == i), cx),
            Line::Assistant(t) => reply(ws, i, t, width, cx),
            Line::System(t) if t.starts_with(crate::chat_lines::HEARD_WRONG) => error_with_details(i, crate::chat_lines::RECORDING_STOPPED, t.clone(), cx),
            Line::System(t) if crate::chat_lines::dictation_off(t) => dictation_off_line(i, t, cx),
            Line::System(t) => match error_details.get(&i).cloned() {
                None => system_line(t, false),
                Some(details) => error_with_details(i, t, details, cx),
            },
            Line::Error(t) => match error_details.get(&i).cloned() {
                None => system_line(t, true),
                Some(details) => error_with_details(i, t, details, cx),
            },
        };
        transcript.push(div().pt(px(gap)).child(row).into_any_element());
        if matches!(l, Line::Assistant(_)) {
            piece_end = Some(transcript.len());
        }
        // Pointing anywhere at the whole answer shows its line. Right under its
        // text is the turn's line, which starts with Copy; an answer whose
        // turn had no step has Copy alone.
        if let Some(answer) = answer.filter(|a| a.1 == i) {
            let pieces = transcript.split_off(answer_at);
            let turn = turn_pill.filter(|t| t.last_text == Some(i));
            let mut copy = (Some(answer) != writing).then(|| copy_place(ws, i, cx).into_any_element());
            let pill = turn.filter(|t| t.running || !t.steps.is_empty()).and_then(|t| pill_row(ws, t, copy.take(), width, window, cx));
            let pill = match turn {
                // (One without a step has no line once it's over: nothing
                // of this one fades.)
                Some(t) if !(t.running && t.steps.is_empty()) => pill.map(|p| {
                    let open = t.key().is_some_and(|k| ws.chat.read(cx).opened_steps.contains(&k));
                    let stays = crate::quiet_line::stays(t, open) || crate::quiet_line::has_keys(ws, t, window);
                    crate::quiet_line::drawn(ws, i, stays, p, window, cx)
                }),
                _ => pill,
            };
            // The last-three look has the turn's Undo beside Copy.
            let undo = turns.values().find(|t| !one_line && t.last_text == Some(i)).and_then(|t| crate::step_pill::turn_undo(ws, t, cx));
            let column = div().relative().flex().flex_col();
            let column = match pill {
                Some(pill) if turn.is_some_and(|t| crate::step_pill::moves(ws, t, cx)) => {
                    column.child(crate::step_pill::uncovered(ws, div().flex().flex_col().children(pieces).into_any_element())).child(pill)
                }
                pill => column.children(pieces).children(pill),
            };
            let column = column
                .children(copy.map(|c| {
                    let stays = undo.is_some();
                    let line = div().pt(px(COPY_GAP)).flex().items_center().child(c).child(div().flex_1()).children(undo);
                    crate::quiet_line::drawn(ws, i, stays, line.into_any_element(), window, cx)
                }))
                .children(turn.and_then(|t| crate::step_pill::leaving(ws, t, COPY_GAP + crate::design::button::INLINE, window, cx)))
                .child(crate::quiet_line::watch(i, cx));
            transcript.push(column.into_any_element());
            piece_end = None;
        }
    }
    // Your message is the last line, or there's none.
    if let Some(t) = pills.get(&log.len()) {
        transcript.extend(pill_row(ws, t, None, width, window, cx));
    }
    if let Some((_, words)) = cut {
        transcript.push(cut_line_view(words));
    }
    if let Some(a) = working.as_ref().filter(|_| !one_line) {
        let words = ws.chat.read(cx).state_words();
        transcript.push(div().pt(px(8.)).child(crate::ai_mark::placeholder(a, &words, ws.mark_beside.draw(ws, cx))).into_any_element());
    }
    // What he sent since waits under it.
    transcript.extend(crate::waiting::rows(ws, cx));
    let empty = is_empty.then(|| empty_state(ws, cx));
    // What's above the last turn ends with the gap between turns; with no
    // message of yours, all of it as it was.
    let (above_pb, turn) = match turn_at {
        Some((at, gap)) => (gap, Some(transcript.split_off(at))),
        None => (12., None),
    };
    let at_bottom = at_bottom(&scroll);
    let dragging = ws.agent_drag.is_some();
    crate::agent_click::watch(crate::agent_drop::drops(crate::tree_drag::track(div().id("agent-panel-root"), cx), cx), cx)
        .relative()
        .w(px(width))
        .flex_none()
        .h_full()
        .flex()
        .flex_col()
        // A sheet beside the note's (the owner's pick, 2026-12-30).
        .bg(color::agent_surface())
        .rounded(px(crate::design::shape::sheet_r()))
        .shadow(shadow::page())
        .overflow_hidden()
        // Over the title row, which isn't pressed through it.
        .when(ws.ai_top() < crate::app::HEADER_H, |d| d.occlude())
        .debug_selector(|| "agent-panel".into())
        .on_key_down(cx.listener(|ws, ev: &gpui::KeyDownEvent, window, cx| {
            if ws.tab(&ev.keystroke, window, cx) || crate::ai_first::arrow(ws, &ev.keystroke, window, cx) {
                cx.stop_propagation();
            }
        }))
        // In the flat layout it's in the title row.
        .when(!crate::flat::on(), |d| d.child(crate::ai_panel_header::header(ws, cx)))
        .children(crate::ai_panel_header::name_lost(ws, cx))
        .child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                // Before the transcript, so the offset it sets is the one
                // the transcript is laid out with this frame. A glide up
                // stops following the reply, as the transcript's own
                // scroll does.
                .child(ws.agent_pace.element({
                    let me = cx.entity().downgrade();
                    move |dy, _, cx| {
                        let _ = me.update(cx, |ws, _| ws.sent.scrolled(dy, &ws.agent_scroll));
                        if dy > 0. {
                            let _ = me.update(cx, |ws, cx| {
                                if ws.agent_follow {
                                    ws.agent_follow = false;
                                    cx.notify();
                                }
                            });
                        }
                    }
                }))
                .child(
                    // Up and down only: a wide table or code block in a
                    // reply takes the sideways part of a swipe.
                    crate::design::scroll::vertical(div().id("agent-scroll").debug_selector(|| "agent-scroll".into()))
                        .size_full()
                        // A click into the iPhone's chat while it runs
                        // keeps it shown after (`ai_relay`).
                        .on_mouse_down(MouseButton::Left, cx.listener(|ws, _, _, cx| {
                            ws.chat.update(cx, |c, _| {
                                if c.phone_turn {
                                    c.phone_chat_kept = true;
                                }
                            });
                        }))
                        .track_scroll(&scroll)
                        // Scrolling up to read stops a streaming reply from
                        // pulling the view down; any scroll updates "↓".
                        .on_scroll(cx.listener(|ws, ev: &ScrollEvent, _, cx| {
                            let d = ev.delta.pixel_delta(px(20.));
                            let dy = f32::from(d.y);
                            // (A sideways swipe is a table's.)
                            if d.y.abs() >= d.x.abs() {
                                ws.sent.scrolled(dy, &ws.agent_scroll);
                            }
                            if dy > 0. {
                                ws.agent_follow = false;
                            }
                            cx.notify();
                        }))
                        .child(crate::sent_lift::above(
                            div()
                                .flex()
                                .flex_col()
                                .px(px(12.))
                                .pb(px(above_pb))
                                // Nothing said yet: the room's height, for
                                // what's in its middle (`new_chat`).
                                .when(is_empty, |d| d.min_h_full())
                                .children(empty)
                                .children(transcript),
                            lift.as_ref(),
                            &scroll,
                        ))
                        // The room's own height at least (a share of the
                        // scroll area's, laid out in the same frame: no
                        // height is measured or kept).
                        .children(turn.map(|turn| div().debug_selector(|| "agent-last-turn".into()).min_h_full().flex().flex_col().px(px(12.)).pb(px(12.)).opacity(lift.as_ref().map_or(1., |l| l.turn_seen())).children(turn))),
                )
                .child(ws.sent.note_place(&scroll, at_bottom))
                .children(ws.go_to_found())
                .child(crate::design::scroll::bar("agent-bar", scroll.clone()))
                // (An empty chat has no end to go to: it would only cover words.)
                .when(!at_bottom && !is_empty, |d| d.child(to_bottom_button(cx))),
        )
        .children(crate::ai_panel_header::menus(ws, cx))
        .children(crate::ai_ask::card(cx))
        .children(crate::quiz::strip(ws, cx))
        .children(crate::first_steps::strip(ws, cx))
        .children(crate::ai_first::where_it_goes(ws, is_empty, cx))
        // The message on its way comes out from behind it.
        .child(crate::sent_lift::behind(composer(ws, window, cx), lift, ws))
        .when(dragging, |d| d.child(drag_listeners(cx)))
        // Where it's measured for what's dragged over it (`agent_drop`).
        // In flat its header, in the title row, takes a drop too.
        .child(div().absolute().inset_0().when(crate::flat::on(), |d| d.top(px(-crate::app::HEADER_H))).child(crate::tree_drag::measure(&ws.drop_zones.ai)))
        .child(crate::tree_drag::measure(&ws.sent.size.panel))
}

/// Whether the transcript is scrolled to its end (within `BOTTOM_SLOP`).
/// Whether a window keeps following the chat's end when new text comes:
/// only scrolling up stops it (`on_scroll`). Being at the end turns it on
/// again, but not being there doesn't turn it off: in a window behind
/// others, drawn less often, text can arrive before the last piece was
/// laid out, and the end looks "not reached" for a moment.
pub fn follow_after_change(following: bool, at_bottom: bool) -> bool {
    following || at_bottom
}

pub fn at_bottom(scroll: &ScrollHandle) -> bool {
    let max = f32::from(scroll.max_offset().y);
    let off = -f32::from(scroll.offset().y);
    max - off <= BOTTOM_SLOP
}


/// The empty panel: the snail and its question (`new_chat`), or what to do
/// while the helper is missing.
/// Nothing of yours in it.
fn empty_state(ws: &Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    use crate::design::shape;
    use crate::helper_check::{shown, state_line};
    let provider = ws.chat.read(cx).provider;
    let helper = shown(&ws.helper, provider);
    let mut line = state_line(provider, &helper);
    line.provider = crate::ai_first::name(ws, provider);
    // No assistant chosen yet: a row for each.
    if provider == crate::app::Provider::Nobody {
        return div().id("agent-empty").debug_selector(|| "agent-empty".into()).child(crate::ai_first::choose(ws, cx)).into_any_element();
    }
    if !line.missing {
        return div()
            .id("agent-empty")
            .debug_selector(|| "agent-empty".into())
            .flex_1()
            .flex()
            .flex_col()
            .child(crate::new_chat::middle(ws, cx))
            .into_any_element();
    }
    let signed_out = signed_out(ws, cx);
    let state = line
        .state_part()
        // A missing helper: something to do (warning), not an error.
        .map(|st| div().text_color(color::warning_foreground()).child(st));
    let check_again = div()
        .id("agent-check-again")
        .debug_selector(|| "agent-check-again".into())
        .text_color(color::link())
        .cursor_control()
        .hover(|d| d.underline())
        .child("Check Again")
        .on_click(cx.listener(|ws, _, _, cx| {
            // Asked for: a Keychain that said no is asked once more.
            if ws.chat.read(cx).provider == crate::app::Provider::OpenRouter {
                crate::openrouter::unread_key();
            }
            ws.check_helper(cx)
        }));
    div()
        .id("agent-empty")
        .debug_selector(|| "agent-empty".into())
        .flex()
        .flex_col()
        .gap(px(8.))
        .py(px(4.))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.))
                .text_size(px(shape::ui_small()))
                .child(div().text_color(color::foreground()).child(line.provider))
                .children(state)
                .child(check_again),
        )
        .children(line.help.as_deref().map(help_text))
        .children(signed_out.then(|| signed_out_others(ws, cx)))
        .into_any_element()
}

fn signed_out(ws: &Workspace, cx: &App) -> bool {
    use crate::helper_check::Helper::{ClaudeOnlyInSettings, ClaudeSignedOut};
    matches!(crate::helper_check::shown(&ws.helper, ws.chat.read(cx).provider), ClaudeSignedOut | ClaudeOnlyInSettings)
}

/// What to do about a missing helper: muted, its link underlined and
/// opening in the browser.
/// Claude Code isn't signed in: the other assistants that are set up, as
/// choices; with none, a line to Settings › AI.
fn signed_out_others(ws: &Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    use crate::assistants::{OTHERS_IN_SETTINGS, OTHERS_READY, key, others_ready};
    use crate::design::shape;
    let has_key = crate::openrouter::key().is_some();
    let small = || div().text_size(px(shape::ui_small())).line_height(px(16.)).text_color(color::muted_foreground());
    let others = others_ready(ws.assistants_found, has_key);
    if others.is_empty() {
        return small().debug_selector(|| "signed-out-settings".into()).child(OTHERS_IN_SETTINGS).into_any_element();
    }
    div()
        .debug_selector(|| "signed-out-others".into())
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(small().child(OTHERS_READY))
        .children(others.into_iter().map(|row| {
            let p = row.provider;
            let id = format!("signed-out-{}", key(p));
            let sel = id.clone();
            div()
                .id(SharedString::from(id))
                .debug_selector(move || sel.clone())
                .w_full()
                .px(px(10.))
                .py(px(6.))
                .rounded(px(shape::radius()))
                .border_1()
                .border_color(color::panel_hairline())
                .cursor_control()
                .hover(|d| d.bg(color::hover_on_ai()))
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().text_size(px(shape::ui_small())).text_color(color::foreground()).child(row.name))
                .child(small().child(row.goes))
                .on_click(cx.listener(move |ws, _, window, cx| ws.set_provider(p, None, window, cx)))
        }))
        .into_any_element()
}

fn help_text(text: &str) -> AnyElement {
    let (before, link, _) = split_link(text);
    let base = div().text_size(px(crate::design::shape::ui_small())).line_height(px(16.)).text_color(color::muted_foreground());
    match link {
        None => base.child(text.to_string()).into_any_element(),
        Some(url) => {
            let range = before.len()..before.len() + url.len();
            let open = url.to_string();
            let styled = StyledText::new(text.to_string()).with_highlights([(
                range.clone(),
                HighlightStyle {
                    color: Some(color::link()),
                    underline: Some(UnderlineStyle { thickness: px(1.), color: Some(color::link()), wavy: false }),
                    ..Default::default()
                },
            )]);
            base.child(InteractiveText::new("agent-help-link", styled).on_click(vec![range], move |_, _, cx| {
                crate::agent_click::link_opened();
                cx.open_url(&open)
            }))
                .into_any_element()
        }
    }
}

/// From the header to a message at the top of the chat's room.
pub(crate) const TOP_GAP: f32 = 14.;

/// Your message: a bubble on the right, at most 85% of the width, drawn
/// by a read-only editor so it can be selected, a long one folded
/// (`sent_prompt`); under it, on hover, the copy button an answer has.
/// `lifting`: still on its way here, so only its room is.
fn user_bubble(ws: &Workspace, i: usize, text: &str, lifting: bool, cx: &mut Context<Workspace>) -> AnyElement {
    let group = SharedString::from(format!("agent-message-{i}"));
    let quoted = ws.chat.read(cx).quoted(i, text).cloned();
    let text = quoted.as_ref().map_or(text, |q| &q.seen);
    let body = match ws.reply_views.get(&i) {
        Some(v) => div().debug_selector(move || format!("agent-message-{i}")).child(crate::sent_prompt::body(ws, i, text, v.editor.clone(), cx)).into_any_element(),
        None => div().child(text.to_string()).into_any_element(),
    };
    let copied = ws.copied_reply == Some(i);
    div()
        .group(group.clone())
        .w_full()
        .flex()
        .flex_col()
        .items_end()
        .child(
            div()
                .relative()
                .when(lifting, |d| d.opacity(0.))
                .max_w(relative(0.85))
                .px(px(crate::sent_prompt::PAD_X))
                .py(px(crate::sent_prompt::PAD_Y))
                .rounded(px(crate::sent_prompt::RADIUS))
                .bg(color::own_message())
                .text_size(px(crate::editor::text::COMPACT_SIZE))
                .line_height(px(crate::editor::text::COMPACT_LINE))
                .text_color(color::foreground())
                .children(quoted.as_ref().map(|q| crate::ask_quote::in_bubble(&q.quotes).debug_selector(move || format!("agent-quote-{i}"))))
                .child(body)
                .child(crate::tree_drag::measure(&ws.sent.bubble(i))),
        )
        .child(div().flex().pt(px(2.)).debug_selector(move || format!("agent-copy-message-{i}")).child(copy_button(("agent-copy-message", i), Some(group), copied, cx).on_click(cx.listener(move |ws, _, _, cx| ws.copy_reply(i, cx)))))
        .into_any_element()
}

/// The copy button under a message (while its `group` is hovered) or in an
/// answer's line: a check for a moment after copying.
fn copy_button(id: impl Into<ElementId>, group: Option<SharedString>, copied: bool, cx: &mut Context<Workspace>) -> Stateful<Div> {
    let button = crate::design::button::icon_inline(id, if copied { "check" } else { "copy" }, color::muted_foreground(), color::hover_on_ai())
        .when_some(group.filter(|_| !copied), |d, group| d.opacity(0.).group_hover(group, |s| s.opacity(1.)))
        .tip("Copy", None);
    crate::agent_click::control(button, cx)
}

/// A piece of an answer: full width on the surface, as Markdown (its
/// read-only editor).
fn reply(ws: &Workspace, i: usize, text: &str, width: f32, cx: &mut Context<Workspace>) -> AnyElement {
    let chat = ws.chat.read(cx);
    let label = chat
        .line_providers
        .get(&i)
        .filter(|p| **p != chat.provider)
        .map(|p| crate::app::provider_label(*p));
    // Claude Code's: that another model answered than the one chosen.
    // (What an answer cost is behind Usage, `chat_usage`.)
    let note = chat.line_notes.get(&i).cloned();
    let body = match ws.reply_views.get(&i) {
        Some(v) => div().debug_selector(move || format!("agent-reply-{i}")).child(crate::far_reply::far_reply(v, width, ws.looks_for(i), cx)).into_any_element(),
        None => div()
            .text_size(px(crate::editor::text::COMPACT_SIZE))
            .line_height(px(crate::editor::text::COMPACT_LINE))
            .text_color(color::muted_foreground())
            .child(if text.is_empty() { "\u{2026}".to_string() } else { text.to_string() })
            .into_any_element(),
    };
    div()
        .w_full()
        .flex()
        .flex_col()
        .children(label.map(|l| {
            div()
                .text_size(px(crate::design::shape::ui_caption()))
                .line_height(px(16.))
                .text_color(color::muted_foreground())
                .child(l)
        }))
        .child(body)
        .children(note.map(|words| {
            div()
                .debug_selector(move || format!("agent-note-{i}"))
                .text_size(px(crate::design::shape::ui_caption()))
                .line_height(px(16.))
                .text_color(color::muted_foreground())
                .child(words)
        }))
        .into_any_element()
}

/// Above the copy button.
const COPY_GAP: f32 = 2.;

/// The Copy button of a finished answer whose last piece is line `i`.
fn copy_place(ws: &Workspace, i: usize, cx: &mut Context<Workspace>) -> Div {
    let copied = ws.copied_reply == Some(i);
    div()
        .debug_selector(move || format!("agent-copy-{i}"))
        .flex()
        .child(copy_button(("agent-copy", i), None, copied, cx).on_click(cx.listener(move |ws, _, _, cx| ws.copy_answer(i, cx))))
}

/// Turn `t`'s line (`step_pill`) in the transcript, if it has one, under
/// what's above it.
fn pill_row(ws: &Workspace, t: &crate::step_pill::Turn, copy: Option<AnyElement>, width: f32, window: &Window, cx: &mut Context<Workspace>) -> Option<AnyElement> {
    let pill = crate::step_pill::view(ws, t, copy, width - 24., window, cx)?;
    let row = div().pt(px(crate::step_pill::GAP)).child(pill).into_any_element();
    Some(if crate::step_pill::moves(ws, t, cx) { crate::step_pill::gliding(ws, t, row, cx) } else { row })
}

/// The last-three look's steps: folded into one line (a click opens it, a click
/// on it closes it), its steps under it, then the edits; each finished
/// step with its tick, repeats grouped, an edit with the journal's Undo.
fn steps_block(
    ws: &Workspace,
    b: &crate::live_steps::Block,
    undo_state: &std::collections::HashMap<u64, (bool, bool)>,
    cx: &mut Context<Workspace>,
) -> Option<AnyElement> {
    use crate::live_steps::{Item, Shown};
    let small = crate::design::shape::ui_small();
    let step = |s: &Shown, cx: &mut Context<Workspace>| step_row(s, s.journal.and_then(|id| undo_state.get(&id).copied()), cx);
    let mut rows: Vec<AnyElement> = Vec::new();
    if let Some(words) = b.folded.as_ref() {
        let start = b.start;
        rows.push(
            div()
                .id(("agent-steps-fold", start))
                .debug_selector(move || format!("agent-steps-fold-{start}"))
                .aria_label(crate::live_steps::spoken_closed(b).unwrap_or_default())
                // One step alone is its own words: nothing to open.
                .when(b.lone, |d| d.child(words.clone()))
                .when(!b.lone, |d| {
                    d.role(gpui::Role::Button)
                        .cursor_control()
                        .child(format!("{words} {}", if b.open { "\u{25BE}" } else { "\u{25B8}" }))
                        .on_click(cx.listener(move |ws, _, _, cx| {
                            ws.chat.update(cx, |c, cx| {
                                c.toggle_steps(start);
                                cx.notify();
                            });
                        }))
                })
                .into_any_element(),
        );
    }
    for item in b.inside.iter().chain(&b.items) {
        match item {
            Item::Step(s) => rows.push(step(s, cx)),
            Item::Group { words, steps } => {
                let first = steps.first().map_or(0, |s| s.at);
                let inner: Vec<AnyElement> = steps.iter().map(|s| step(s, cx)).collect();
                rows.push(
                    div()
                        .id(("agent-steps-group", first))
                        .debug_selector(move || format!("agent-steps-group-{first}"))
                        .aria_label(crate::live_steps::spoken_group(words, steps.len()))
                        .flex()
                        .flex_col()
                        .child(words.clone())
                        .child(div().pl(px(16.)).flex().flex_col().children(inner))
                        .into_any_element(),
                );
            }
            Item::Fold { first, words, steps, open } => {
                let (first, open) = (*first, *open);
                let journal: Vec<u64> = steps.iter().filter_map(|s| s.journal).collect();
                let FoldNow { state, left, all_undone, redo } = fold_now(steps, ws.lib(cx));
                let focus = ws.edit_fold_focus.borrow_mut().entry(first).or_insert_with(|| cx.focus_handle().tab_stop(true)).clone();
                let all = left.then(|| {
                    div()
                        .id(("agent-edits-undo-all", first))
                        .debug_selector(move || format!("agent-edits-undo-all-{first}"))
                        .role(gpui::Role::Button)
                        .px(px(6.))
                        .rounded(px(crate::design::shape::radius()))
                        .cursor_control()
                        .text_color(color::foreground())
                        .hover(|d| d.bg(color::muted()))
                        .child("Undo All")
                        .on_click(cx.listener(move |ws, _, window, cx| {
                            cx.stop_propagation();
                            // Its edits left to undo at the click, newest
                            // first (one undone by its own Undo is
                            // passed over); undone after this event.
                            let ids: Vec<u64> = left_newest_first(&journal, ws.lib(cx));
                            cx.defer_in(window, move |ws, _, cx| {
                                ws.undo_ai_entries(&ids, cx);
                                cx.notify();
                            });
                        }))
                        .into_any_element()
                });
                let redo = (!redo.is_empty())
                    .then(|| redo_word(("agent-edits-redo-all", first), "Redo all of them".into(), redo, cx).debug_selector(move || format!("agent-edits-redo-all-{first}")));
                let toggle = move |ws: &mut Workspace, cx: &mut Context<Workspace>| {
                    ws.chat.update(cx, |c, cx| {
                        c.toggle_edits(first);
                        cx.notify();
                    });
                };
                let head = div()
                    .id(("agent-edits-fold", first))
                    .debug_selector(move || format!("agent-edits-fold-{first}"))
                    .track_focus(&focus)
                    // As the grey line's: a press leaves the keys where
                    // they are, and the ring is the keyboard's.
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    .rounded(px(crate::design::shape::radius()))
                    .focus_visible(|d| d.shadow(crate::design::shadow::focus()))
                    .role(gpui::Role::Button)
                    .aria_label(crate::live_steps::spoken_edit_fold(words, &state, open))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .cursor_control()
                    .child(div().flex_1().min_w_0().truncate().child(format!("{words}{state} {}", if open { "\u{25BE}" } else { "\u{25B8}" })))
                    .children(all.or_else(|| all_undone.then(|| div().debug_selector(move || format!("agent-edits-undone-{first}")).child("Undone").into_any_element())))
                    .children(redo)
                    .on_click(cx.listener(move |ws, ev: &gpui::ClickEvent, _, cx| {
                        // Enter and Space are below: GPUI makes a click
                        // of them too.
                        if !ev.is_keyboard() {
                            toggle(ws, cx);
                        }
                    }))
                    .on_key_down(cx.listener(move |ws, ev: &gpui::KeyDownEvent, _, cx| {
                        if matches!(ev.keystroke.key.as_str(), "enter" | "space") && !ev.keystroke.modifiers.modified() {
                            cx.stop_propagation();
                            toggle(ws, cx);
                        }
                    }));
                let inner: Vec<AnyElement> = if open { steps.iter().map(|s| step(s, cx)).collect() } else { Vec::new() };
                rows.push(
                    div()
                        .flex()
                        .flex_col()
                        .child(head)
                        .when(open, |d| d.child(div().pl(px(16.)).flex().flex_col().children(inner)))
                        .into_any_element(),
                );
            }
        }
    }
    if rows.is_empty() {
        return None;
    }
    Some(
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .pl(px(4.))
            .text_size(px(small))
            .text_color(color::muted_foreground())
            .children(rows)
            .into_any_element(),
    )
}

/// What a row says of its changes: all of them undone, those left to undo
/// (newest first) and to redo (oldest first), and when they were made.
#[derive(Default)]
pub(crate) struct RowUndo {
    pub undone: bool,
    pub left: Vec<u64>,
    pub redo: Vec<u64>,
    pub time: Option<String>,
}

/// An undone change's words.
pub(crate) fn undone(words: &str) -> String {
    format!("Undone: {words}")
}

/// The word "Undo" as a button that takes back the changes `ids` (newest
/// first), after this event: one that can't put everything back doesn't
/// stop the rest, and says so on its row. `says`: for VoiceOver.
pub(crate) fn undo_word(id: impl Into<ElementId>, says: String, ids: Vec<u64>, cx: &mut Context<Workspace>) -> Stateful<Div> {
    word("Undo", id, says, cx, move |ws, cx| {
        for &id in &ids {
            ws.undo_ai_entry(id, cx);
        }
    })
}

/// "Redo", which makes the undone changes `ids` (oldest first) again: one
/// that can't be made any more is passed over; one that fails stops it.
pub(crate) fn redo_word(id: impl Into<ElementId>, says: String, ids: Vec<u64>, cx: &mut Context<Workspace>) -> Stateful<Div> {
    word("Redo", id, says, cx, move |ws, cx| {
        for &id in &ids {
            // (As it is now: the one before may have brought back the
            // note this one goes under.)
            let e = crate::ai_journal::journal().entries.iter().find(|e| e.id == id).cloned();
            if e.is_some_and(|e| e.can_redo()) && ws.redo_ai_entry(id, cx).is_none() {
                break;
            }
        }
    })
}

/// A word as a button, whose click needs the window (`waiting`).
pub(crate) fn word_button(name: &'static str, id: impl Into<ElementId>, says: String, cx: &mut Context<Workspace>, run: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static) -> Stateful<Div> {
    let el = word_look(name, id, says).on_click(cx.listener(move |ws, _, window, cx| {
        cx.stop_propagation();
        run(ws, window, cx);
    }));
    crate::agent_click::control(el, cx)
}

fn word_look(name: &'static str, id: impl Into<ElementId>, says: String) -> Stateful<Div> {
    div()
        .id(id)
        .role(gpui::Role::Button)
        .aria_label(says)
        .flex_none()
        .px(px(6.))
        .rounded(px(crate::design::shape::radius()))
        .cursor_control()
        .text_size(px(crate::design::shape::ui_small()))
        .text_color(color::foreground())
        .hover(|d| d.bg(color::muted()))
        .child(name)
}

fn word(name: &'static str, id: impl Into<ElementId>, says: String, cx: &mut Context<Workspace>, run: impl Fn(&mut Workspace, &mut Context<Workspace>) + Clone + 'static) -> Stateful<Div> {
    let el = word_look(name, id, says)
        .on_click(cx.listener(move |_, _, window, cx| {
            cx.stop_propagation();
            let run = run.clone();
            cx.defer_in(window, move |ws, _, cx| {
                run(ws, cx);
                cx.notify();
            });
        }));
    crate::agent_click::control(el, cx)
}

/// One step's row: its mark, its words and its change's Undo (`undone`:
/// `None` when there's nothing to undo; else undone, and can be redone).
pub(crate) fn step_row(s: &crate::live_steps::Shown, state: Option<(bool, bool)>, cx: &mut Context<Workspace>) -> AnyElement {
    let mut s = s.clone();
    let is_undone = state.is_some_and(|s| s.0);
    if is_undone {
        s.words = undone(&s.words);
    }
    let left = s.journal.filter(|_| state.is_some_and(|s| !s.0)).into_iter().collect();
    let redo = s.journal.filter(|_| state.is_some_and(|s| s.1)).into_iter().collect();
    step_row_with(&s, RowUndo { undone: is_undone, left, redo, time: None }, None, cx)
}

/// `step_row`; `what`: the mark and the words as a button of their own,
/// beside the Undo (the opened list, `step_pill`).
pub(crate) fn step_row_with(s: &crate::live_steps::Shown, state: RowUndo, what: Option<AnyElement>, cx: &mut Context<Workspace>) -> AnyElement {
    let at = s.at;
    let undo = (!state.left.is_empty())
        .then(|| undo_word(("agent-step-undo", at), format!("Undo: {}", s.words), state.left, cx).debug_selector(move || format!("agent-step-undo-{at}")));
    let redo = (!state.redo.is_empty())
        .then(|| redo_word(("agent-step-redo", at), format!("Redo: {}", s.words.trim_start_matches("Undone: ")), state.redo, cx).debug_selector(move || format!("agent-step-redo-{at}")));
    // A page's whole address, or a web search's whole text; or why a step
    // didn't work. And when a change was made.
    let tip: Vec<String> = crate::live_steps::hover(s).into_iter().chain(state.time).collect();
    div()
        .id(("agent-step", at))
        .debug_selector(move || format!("agent-step-{at}"))
        .aria_label(crate::live_steps::spoken_step(s))
        .flex()
        .items_center()
        .gap(px(6.))
        .map(|d| match what {
            Some(what) => d.child(what),
            None => d.child(step_mark(s)).child(div().flex_1().min_w_0().truncate().child(s.words.clone())),
        })
        // (For the tests.)
        .when(state.undone, |d| d.child(div().size_0().debug_selector(move || format!("agent-step-undone-{at}"))))
        .children(undo)
        .children(redo)
        .when(!tip.is_empty(), |d| d.tip_wrapped(tip.join("\n")))
        .into_any_element()
}

/// A step's mark: the cross in the theme's warning red; the words stay
/// muted.
pub(crate) fn step_mark(s: &crate::live_steps::Shown) -> Div {
    div().flex_none().when(s.failed || s.missed, |d| d.text_color(crate::live_steps::cross_color())).child(crate::live_steps::mark(s))
}

/// The tool lines of `log` as the panel draws them: `live_steps::view`,
/// then repeated edits to one note folded (`fold_edits`), the note being
/// that of each journal entry that touched exactly one.
pub(crate) fn step_blocks(ws: &Workspace, log: &[Line], cx: &App) -> Vec<crate::live_steps::Block> {
    let c = ws.chat.read(cx);
    let mut blocks = crate::live_steps::view(log, c.agent_streaming, &c.steps, &c.opened_steps);
    let notes: std::collections::HashMap<u64, learning_skills_core::DocId> = crate::ai_journal::journal()
        .entries
        .iter()
        .filter_map(|e| match &e.notes[..] {
            [t] => Some((e.id, t.id)),
            _ => None,
        })
        .collect();
    crate::live_steps::fold_edits(&mut blocks, |id| notes.get(&id).copied(), &c.opened_edits);
    blocks
}

/// A fold of edits now, by the journal: the words after its own (" · 2
/// undone"), whether Undo All has anything to undo, whether all of it is
/// undone.
pub(crate) struct FoldNow {
    pub state: String,
    pub left: bool,
    pub all_undone: bool,
    /// Its undone ones that can be redone, oldest first.
    pub redo: Vec<u64>,
}

pub(crate) fn fold_now(steps: &[crate::live_steps::Shown], lib: &learning_skills_core::Library) -> FoldNow {
    let j = crate::ai_journal::journal();
    let entries: Vec<&crate::ai_journal::Entry> = steps.iter().filter_map(|s| s.journal).filter_map(|id| j.entries.iter().find(|e| e.id == id && e.can_undo())).collect();
    let undone = entries.iter().filter(|e| e.is_undone(lib)).count();
    let partly = entries.iter().filter(|e| e.is_undone(lib) && e.outcome.is_some()).count();
    let ids: Vec<u64> = entries.iter().map(|e| e.id).collect();
    let redo = if entries.iter().any(|e| e.can_redo()) { entries.iter().filter(|e| e.may_redo()).map(|e| e.id).collect() } else { Vec::new() };
    drop(j);
    FoldNow { state: crate::live_steps::fold_state(steps.len(), undone, partly), left: !left_newest_first(&ids, lib).is_empty(), all_undone: !ids.is_empty() && undone == ids.len(), redo }
}

/// What Undo All would undo now, newest first: a fold's entries not yet
/// undone. One undone cleanly on its own (its row's Undo, or ⌘Z) is
/// passed over; one whose undo couldn't put everything back stops it
/// there, so the older ones stay as they are, as when Undo All itself
/// stopped there.
fn left_newest_first(ids: &[u64], lib: &learning_skills_core::Library) -> Vec<u64> {
    let j = crate::ai_journal::journal();
    let mut out = Vec::new();
    for id in ids.iter().rev() {
        let Some(e) = j.entries.iter().find(|e| e.id == *id && e.can_undo()) else { continue };
        if !e.is_undone(lib) {
            out.push(e.id);
        } else if e.outcome.is_some() {
            break;
        }
    }
    out
}

/// The line at a chat's cut: plain text between two hairlines, so it reads
/// as a boundary and VoiceOver reads its words.
fn cut_line_view(words: &'static str) -> AnyElement {
    div()
        .id("chat-cut-line")
        .debug_selector(|| "chat-cut-line".into())
        .pt(px(16.))
        .pb(px(8.))
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(div().h(px(1.)).bg(color::panel_hairline()))
        .child(div().text_size(px(crate::design::shape::ui_small())).text_color(color::muted_foreground()).child(words))
        .child(div().h(px(1.)).bg(color::panel_hairline()))
        .into_any_element()
}

/// An error, with its technical text behind Copy Details.
fn error_with_details(i: usize, text: &str, details: String, cx: &mut Context<Workspace>) -> AnyElement {
    let copy = move |cx: &mut App| cx.write_to_clipboard(ClipboardItem::new_string(details.clone()));
    line_with_button(i, text, true, ("error-details", "Copy Details"), copy, cx)
}

/// That Dictation is off, with the way to where it's turned on.
fn dictation_off_line(i: usize, text: &str, cx: &mut Context<Workspace>) -> AnyElement {
    line_with_button(i, text, false, ("open-settings", "Open Settings"), |cx| cx.open_url(crate::chat_lines::KEYBOARD_SETTINGS_URL), cx)
}

/// `system_line` with a button (its name and its words) under it.
fn line_with_button(i: usize, text: &str, error: bool, (name, words): (&'static str, &'static str), click: impl Fn(&mut App) + 'static, cx: &mut Context<Workspace>) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(system_line(text, error))
        .child(
            div()
                .id((name, i))
                .debug_selector(move || format!("{name}-{i}"))
                .when(error, |d| d.pl(px(20.)))
                .text_size(px(crate::design::shape::ui_small()))
                .text_color(color::link())
                .cursor_pointer()
                .child(words)
                .map(|d| crate::agent_click::control(d, cx))
                .on_click(move |_, _, cx| click(cx)),
        )
        .into_any_element()
}

/// A system line: 12pt, muted; an error has an alert icon.
fn system_line(text: &str, error: bool) -> AnyElement {
    let (before, link, _) = split_link(text);
    let body = match link {
        None => div().flex_1().min_w_0().child(text.to_string()),
        // A web link in the message (where to install Claude Code or
        // Ollama) is underlined and opens in the browser; the line still
        // wraps as one text.
        Some(url) => {
            let range = before.len()..before.len() + url.len();
            let open = url.to_string();
            let styled = StyledText::new(text.to_string()).with_highlights([(
                range.clone(),
                HighlightStyle {
                    color: Some(color::link()),
                    underline: Some(UnderlineStyle { thickness: px(1.), color: Some(color::link()), wavy: false }),
                    ..Default::default()
                },
            )]);
            div().flex_1().min_w_0().child(
                InteractiveText::new("system-line-link", styled).on_click(vec![range], move |_, _, cx| {
                    crate::agent_click::link_opened();
                    cx.open_url(&open)
                }),
            )
        }
    };
    div()
        .flex()
        .items_start()
        .gap(px(6.))
        .text_size(px(crate::design::shape::ui_small()))
        .line_height(px(16.))
        .text_color(color::muted_foreground())
        .when(error, |d| d.child(div().pt(px(1.)).child(icon("alert-circle", 14., color::muted_foreground()))))
        .child(body)
        .into_any_element()
}

/// The first `https://` link in a message, with the text around it. A
/// full stop or comma right after the link isn't part of it.
fn split_link(text: &str) -> (&str, Option<&str>, &str) {
    let Some(start) = text.find("https://") else { return (text, None, "") };
    let end = text[start..].find(char::is_whitespace).map_or(text.len(), |i| start + i);
    let url = text[start..end].trim_end_matches(['.', ',', ')', ';', ':']);
    if url.len() <= "https://".len() {
        return (text, None, "");
    }
    let end = start + url.len();
    (&text[..start], Some(url), &text[end..])
}

/// "↓": a round button centred above the composer, while you're scrolled
/// up; scrolls to the end.
fn to_bottom_button(cx: &mut Context<Workspace>) -> AnyElement {
    div()
        .absolute()
        .bottom(px(8.))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(
            div()
                .id("agent-to-bottom")
                .debug_selector(|| "agent-to-bottom".into())
                .flex()
                .items_center()
                .justify_center()
                .size(px(28.))
                .rounded(px(999.))
                .bg(color::popover())
                .shadow(shadow::frame())
                .cursor_control()
                .child(icon("arrow-down", 14., color::foreground()))
                .on_click(cx.listener(|ws, _, _, cx| {
                    ws.sent.held.set(false);
                    ws.agent_follow = true;
                    ws.agent_scroll.scroll_to_bottom();
                    ws.agent_pace.stop();
                    cx.notify();
                })),
        )
        .into_any_element()
}

/// A live drag of the panel's left edge.
pub struct AgentDrag {
    /// The mouse's x, and the panel's width as drawn, when it was pressed.
    x: f32,
    w: f32,
    moved: bool,
}

impl AgentDrag {
    pub(crate) fn moved(&self) -> bool {
        self.moved
    }
}

/// The left edge: resizes the panel, as the side panels' dividers do and
/// looking as they do (`divider::strip`). A double click
/// goes back to the width it starts with.
pub(crate) fn resize_handle(at: crate::divider::At, ws: &Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    let id = "agent-resize";
    crate::divider::strip(id, at, crate::divider::lit(ws, id, ws.agent_drag.is_some()), cx)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|ws, ev: &MouseDownEvent, _, cx| {
                if crate::design::scroll::thumb_pressed(ev) {
                    return;
                }
                cx.stop_propagation();
                if ev.click_count >= 2 {
                    ws.reset_agent_width(cx);
                } else {
                    // From the edge as drawn, so it doesn't jump.
                    ws.agent_drag = Some(AgentDrag { x: f32::from(ev.position.x), w: ws.agent_width_in(), moved: false });
                }
                cx.notify();
            }),
        )
        .into_any_element()
}

/// While the edge is dragged: follow the mouse anywhere in the window, and
/// save the width on release.
fn drag_listeners(cx: &mut Context<Workspace>) -> AnyElement {
    let ws = cx.entity();
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            let e = ws.clone();
            window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                e.update(cx, |ws, cx| {
                    let Some(drag) = &mut ws.agent_drag else { return };
                    if ev.pressed_button != Some(MouseButton::Left) {
                        ws.end_agent_drag(window, cx);
                    } else {
                        let by = f32::from(ev.position.x) - drag.x;
                        // A press that hasn't moved the edge chooses nothing.
                        drag.moved |= by != 0.;
                        if !drag.moved {
                            return;
                        }
                        // The edge is on the left: dragging left widens.
                        let w = drag.w - by;
                        ws.set_agent_width(w, window, false);
                    }
                    cx.notify();
                });
            });
            let e = ws.clone();
            window.on_mouse_event(move |ev: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble && ev.button == MouseButton::Left {
                    e.update(cx, |ws, cx| {
                        ws.end_agent_drag(window, cx);
                        cx.notify();
                    });
                }
            });
        },
    )
    .absolute()
    .size_0()
    .into_any_element()
}

/// The composer's buttons: 28pt squares at 8pt corners.
const BUTTON: f32 = 28.;
const BUTTON_R: f32 = 8.;
const BUTTON_ICON: f32 = 16.;

/// Send's ground and arrow: the icon's colour while it can be pressed, else
/// neutral. With `true` also Stop's and Live's (`filled_or_line`).
pub(crate) fn send_colours(enabled: bool) -> (gpui::Hsla, gpui::Hsla) {
    if enabled { (color::send(), color::send_foreground()) } else { (color::signature(), color::signature_foreground()) }
}

/// Send (`send_colours`); 40% and inert with nothing to send, or while
/// the helper is missing (`blocked`: why, in
/// its tooltip).
fn send_button(enabled: bool, blocked: Option<String>, cx: &mut Context<Workspace>) -> AnyElement {
    let enabled = enabled && blocked.is_none();
    let (ground, arrow) = send_colours(enabled);
    div()
        .id("agent-send")
        .debug_selector(|| "agent-send".into())
        .when_some(blocked, |d, why| d.tip_keeping_name(why, None))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .size(px(BUTTON))
        .rounded(px(BUTTON_R))
        .bg(ground)
        .child(icon("arrow-up", BUTTON_ICON, arrow))
        .when(!enabled, |d| d.opacity(0.4))
        .when(enabled, |d| {
            d.cursor_control()
                .hover(|d| d.bg(color::send_hover()))
                .on_click(cx.listener(|ws, _, window, cx| ws.send_agent_message(window, cx)))
        })
        .into_any_element()
}

/// The ground of Stop, and of Live while the AI thinks or answers: Send's
/// colours, or, `quiet`, a line only, with a filled one beside it, so one of
/// them is coloured. With what's drawn on it.
pub(crate) fn filled_or_line(d: Stateful<Div>, quiet: bool) -> (Stateful<Div>, gpui::Hsla) {
    if quiet {
        return (d.border_1().border_color(color::input()).hover(|d| d.bg(color::on_ai_box())), color::foreground());
    }
    let (ground, ink) = send_colours(true);
    (d.bg(ground).hover(|d| d.bg(color::send_hover())), ink)
}

/// Stop, in Send's place while a reply runs: a filled square, still until
/// the turn ends (the owner: no animation while it waits). A click is ⌘.
/// (`StopAi`). It keeps Send's colours (the owner, 2026-12-30). `quiet`: a
/// line only, with Send beside it (`filled_or_line`).
fn stop_button(provider: crate::app::Provider, quiet: bool, cx: &mut Context<Workspace>) -> AnyElement {
    // "Stop" and the key bound to it. What OpenRouter was already sent
    // may be billed whatever Stop does: its own sentence, alone.
    let stop: (SharedString, _) = ("Stop".into(), crate::shortcuts::key_of(&crate::app::StopAi, cx));
    let (tip, key) = if provider == crate::app::Provider::OpenRouter { (crate::openrouter::stop_tip(cx).into(), None) } else { stop };
    let stop = div()
        .id("agent-stop")
        .debug_selector(|| "agent-stop".into())
        .aria_label("Stop")
        .tip_keeping_name(tip, key)
        .relative()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .size(px(BUTTON))
        .rounded(px(BUTTON_R))
        .cursor_control();
    let (stop, square) = filled_or_line(stop, quiet);
    stop.child(div().size(px(10.)).rounded(px(2.)).bg(square))
        .on_click(cx.listener(|_, _, window, cx| window.dispatch_action(Box::new(crate::app::StopAi), cx)))
        .into_any_element()
}

/// How long Send takes to turn into Stop: what pops in.
pub(crate) fn swap_fade() -> std::time::Duration {
    crate::design::motion::pop()
}

/// Stop coming: one fade in (`swap_fade`, the app's
/// one motion, `design::motion`), played once for turn `turn`; at once under
/// Reduce Motion or with fades off.
fn swapped_in(button: AnyElement, id: &'static str, turn: u64, _cx: &App) -> AnyElement {
    if crate::design::motion::reduced() {
        return button;
    }
    div()
        .flex_none()
        .child(button)
        .with_animation(
            (id, turn),
            gpui::Animation::new(swap_fade()).with_easing(crate::design::motion::ease_out),
            |b, t| b.opacity(t),
        )
        .into_any_element()
}

/// The composer: a card at the bottom with the message field (`field_size`:
/// one line to ten) over a row with the files, the model, the microphone and Send
/// (`live_button`). (Beside them, the
/// field had no room left in a narrow panel.)
fn composer(ws: &Workspace, window: &Window, cx: &mut Context<Workspace>) -> AnyElement {
    let field = composer_field(ws, window, cx);
    let one_line = crate::live_steps::look() == crate::live_steps::Look::OneLine;
    let (phone, activity) = {
        let c = ws.chat.read(cx);
        // The state shows once: in the transcript (the pill, or the mark at
        // its end) while that can be seen, else here.
        let in_view = if one_line { crate::step_pill::in_view(ws) } else { at_bottom(&ws.agent_scroll) };
        let placeholder_seen = crate::ai_mark::working(c).is_some() && in_view;
        (c.phone_turn, c.activity_line().filter(|_| !placeholder_seen))
    };
    let line = |id: &'static str, text: String| {
        div()
            .id(id)
            .debug_selector(move || id.into())
            .mx(px(16.))
            .mb(px(4.))
            .text_size(px(crate::design::shape::ui_small()))
            .text_color(color::muted_foreground())
            .child(text)
    };
    // (The last-three look has it at the transcript's end otherwise.)
    if activity.is_none() && (one_line || crate::ai_mark::working(ws.chat.read(cx)).is_none()) {
        ws.mark_beside.gone();
    }
    #[cfg(test)]
    crate::ai_mark::ABOVE.with(|a| a.set(a.get() + usize::from(activity.is_some())));
    div()
        .flex_none()
        .flex()
        .flex_col()
        // A turn from the iPhone: Send waits, and says why.
        .when(phone, |d| d.child(line("phone-turn", "Answering your iPhone\u{2026}".into())))
        // What the reply is doing now.
        .children(activity.map(|a| {
            div()
                .flex()
                .items_center()
                .child(div().ml(px(16.)).mb(px(4.)).child(ws.mark_beside.draw(ws, cx)))
                .child(line("agent-activity", a).ml(px(6.)))
        }))
        .children(crate::chat_lines::notice_view(ws, cx))
        .child(field)
        .child(crate::ai_first::line_under(ws, cx))
        .into_any_element()
}

#[cfg(test)]
thread_local! {
    /// Whether the composer was last drawn ringed.
    pub static RINGED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The composer's border and shadow. With the keys only the border's colour
/// changes (the owner, 2026-12-30: softer); something held over it has the
/// border and a ring, 2pt in all.
pub(crate) fn composer_edge(drop: bool, keys: bool) -> (gpui::Hsla, Vec<gpui::BoxShadow>) {
    match (drop, keys) {
        (true, _) => (color::ring(), shadow::focus_in(color::ring())),
        (_, true) => (color::ai_box_focus(), composer_shadow(true)),
        _ => (color::ai_box_edge(), composer_shadow(false)),
    }
}

/// The composer's shadow: its frame, and with the keys a quiet ring over
/// it. None for a box with an edge of its own (the look that shows).
pub(crate) fn composer_shadow(keys: bool) -> Vec<gpui::BoxShadow> {
    if color::ai_box_edge().a > 0. {
        return Vec::new();
    }
    let mut s = shadow::frame();
    if keys {
        s.extend(shadow::focus_in(color::quiet_line()));
    }
    s
}

fn composer_field(ws: &Workspace, window: &Window, cx: &mut Context<Workspace>) -> AnyElement {
    // While the field has the keys its border says so (`composer_edge`); the
    // border is always there, so nothing moves.
    let keys = crate::design::text_field::has_keys(&ws.agent_field, window, cx);
    #[cfg(test)]
    RINGED.with(|r| r.set(keys));
    // Something the panel takes is held over it (`agent_drop`).
    let drop = ws.drop_says().is_some();
    let (edge, around) = composer_edge(drop, keys);
    let (provider, turn) = {
        let c = ws.chat.read(cx);
        (c.provider, c.turns())
    };
    let after = crate::live_button::after(ws, cx);
    let buttons = usize::from(after.stop.is_some()) + usize::from(after.send.is_some());
    div()
        .debug_selector(|| "agent-composer".into())
        .relative()
        .flex_none()
        .mx(px(12.))
        .mb(px(6.))
        .p(px(7.))
        .border_1()
        .border_color(edge)
        .rounded(px(crate::design::shape::composer_r()))
        .bg(color::ai_box())
        .shadow(around)
        // (For the tests: the edge is all that shows with words typed.)
        .when(drop, |d| d.child(div().debug_selector(|| "agent-drop-edge".into()).absolute().inset_0()))
        .flex()
        .flex_col()
        .gap(px(4.))
        .children(crate::ask_about::chips(ws, cx))
        .children(crate::file_chips::chips(ws, cx))
        .child(
            div()
                .debug_selector(|| "agent-field-box".into())
                .w_full()
                .px(px(4.))
                .py(px(4.))
                .text_color(color::foreground())
                .child(ws.agent_field.clone()),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(crate::file_chips::add_button(BUTTON, BUTTON_R, BUTTON_ICON, cx))
                .child(div().flex_1())
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(crate::ai_panel_header::model_chip(ws, cx))
                        .child(crate::live_button::mic(ws, buttons, cx).size(px(BUTTON)).rounded(px(BUTTON_R)))
                        .children(after.stop.map(|quiet| swapped_in(stop_button(provider, quiet, cx), "agent-stop-in", turn, cx)))
                        .children(after.send.map(|on| {
                            // (While it answers, Send is for what waits.)
                            let blocked = if after.stop.is_some() { None } else { crate::helper_check::shown(&ws.helper, provider).send_blocked() };
                            send_button(on, blocked, cx)
                        })),
                ),
        )
        .child(crate::tree_drag::measure(&ws.sent.composer))
        .into_any_element()
}

// ---- claude stream-json ----

/// What one line of `claude -p --output-format stream-json --verbose
/// --include-partial-messages` says, of what the panel uses.
#[derive(Debug, Clone, PartialEq)]
pub enum ClaudeEvent {
    /// The session this run is in (from the `system`/`init` line).
    Session(String),
    /// A new assistant message starts (after a tool call, say).
    MessageStart,
    /// Text streamed into the reply.
    Delta(String),
    /// A tool call starts.
    ToolUse(String),
    /// A piece of its arguments, as JSON. (A message's blocks come one
    /// after the other, so it's the last `ToolUse`'s.)
    ToolInput(String),
    /// The call is written, or a text block is.
    BlockEnd,
    /// What a finished web call found or opened (`web_pages`).
    Web(crate::web_pages::Answer),
    /// A web tool's call starts (its `ToolUse`), with its id.
    WebUse { id: String, tool: String },
    /// The run's end. `text` is the reply (or the errors, joined);
    /// `resume_failed`: the session to resume wasn't there.
    Result { text: String, is_error: bool, session: Option<String>, resume_failed: bool },
}

/// Read one stream-json line. Lines of other kinds (status, rate limits,
/// whole `assistant` messages, a subagent's stream) give nothing.
pub fn parse_stream_line(line: &str) -> Option<ClaudeEvent> {
    let v: serde_json::Value = serde_json::from_str(line.trim()).ok()?;
    let str_of = |v: &serde_json::Value, k: &str| v.get(k).and_then(|s| s.as_str()).map(str::to_string);
    match v.get("type")?.as_str()? {
        "system" if v.get("subtype").and_then(|s| s.as_str()) == Some("init") => {
            str_of(&v, "session_id").map(ClaudeEvent::Session)
        }
        "stream_event" => {
            // A subagent's tokens aren't the reply.
            if v.get("parent_tool_use_id").is_some_and(|p| !p.is_null()) {
                return None;
            }
            let ev = v.get("event")?;
            match ev.get("type")?.as_str()? {
                "message_start" => Some(ClaudeEvent::MessageStart),
                "content_block_start" => {
                    let b = ev.get("content_block")?;
                    let tool = str_of(b, "name").unwrap_or_default();
                    (b.get("type")?.as_str()? == "tool_use").then(|| match crate::live_steps::is_web(&tool) {
                        true => ClaudeEvent::WebUse { id: str_of(b, "id").unwrap_or_default(), tool },
                        false => ClaudeEvent::ToolUse(tool),
                    })
                }
                "content_block_delta" => {
                    let d = ev.get("delta")?;
                    match d.get("type")?.as_str()? {
                        "text_delta" => Some(ClaudeEvent::Delta(str_of(d, "text").unwrap_or_default())),
                        "input_json_delta" => Some(ClaudeEvent::ToolInput(str_of(d, "partial_json").unwrap_or_default())),
                        _ => None,
                    }
                }
                "content_block_stop" => Some(ClaudeEvent::BlockEnd),
                _ => None,
            }
        }
        "user" => crate::web_pages::answer(&v).map(ClaudeEvent::Web),
        "result" => {
            let is_error = v.get("is_error").and_then(|b| b.as_bool()).unwrap_or(false);
            let errors: Vec<String> = v
                .get("errors")
                .and_then(|e| e.as_array())
                .map(|a| a.iter().filter_map(|e| e.as_str().map(str::to_string)).collect())
                .unwrap_or_default();
            let text = str_of(&v, "result").filter(|t| !t.is_empty()).unwrap_or_else(|| errors.join("\n"));
            let resume_failed = str_of(&v, "startup_failure_reason").as_deref() == Some("resume_target_not_found")
                || errors.iter().any(|e| e.contains("No conversation found"));
            Some(ClaudeEvent::Result { text, is_error, session: str_of(&v, "session_id"), resume_failed })
        }
        _ => None,
    }
}

// ---- a chat's earlier turns ----

/// How much of a chat's earlier turns goes with a message: about this
/// many characters, the newest kept.
pub const HISTORY_BUDGET: usize = 40_000;

/// A chat's turns (your messages and replies; system lines and empty
/// replies left out), the newest kept within `budget` characters, oldest
/// first, and how many older ones were left out. A newest turn longer than
/// the budget keeps its end.
pub fn trim_turns(lines: &[Line], budget: usize) -> (Vec<(bool, String)>, usize) {
    let turns: Vec<(bool, &str)> = lines
        .iter()
        .filter_map(|l| match l {
            Line::User(t) => Some((true, t.as_str())),
            Line::Assistant(t) if !t.trim().is_empty() => Some((false, t.as_str())),
            _ => None,
        })
        .collect();
    let mut kept: Vec<(bool, String)> = Vec::new();
    let mut used = 0usize;
    for &(user, t) in turns.iter().rev() {
        let n = t.chars().count();
        if used + n > budget {
            if kept.is_empty() {
                let tail: String = t.chars().skip(n - budget).collect();
                kept.push((user, format!("\u{2026}{tail}")));
            }
            break;
        }
        used += n;
        kept.push((user, t.to_string()));
    }
    let left_out = turns.len() - kept.len();
    kept.reverse();
    (kept, left_out)
}

/// The prompt's "# Conversation so far" section for `lines` (the chat's
/// turns before the message being sent), or `None` if there are none.
pub fn conversation_section(lines: &[Line], budget: usize) -> Option<String> {
    let (turns, left_out) = trim_turns(lines, budget);
    if turns.is_empty() {
        return None;
    }
    let mut out = String::from("# Conversation so far\n\n");
    if left_out > 0 {
        out.push_str(&format!("({left_out} earlier turns left out.)\n\n"));
    }
    for (user, t) in turns {
        out.push_str(if user { "User: " } else { "Assistant: " });
        out.push_str(&t);
        out.push_str("\n\n");
    }
    Some(out)
}

/// An Ollama history for a reopened chat: `system`, then its turns as
/// user / assistant messages, trimmed as `trim_turns` does.
pub fn ollama_history(system: &str, lines: &[Line], budget: usize) -> Vec<serde_json::Value> {
    let mut out = vec![serde_json::json!({ "role": "system", "content": system })];
    for (user, t) in trim_turns(lines, budget).0 {
        out.push(serde_json::json!({ "role": if user { "user" } else { "assistant" }, "content": t }));
    }
    out
}

#[cfg(test)]
#[path = "stop_button_tests.rs"]
mod stop_button_tests;

#[cfg(test)]
#[path = "message_menu_tests.rs"]
mod message_menu_tests;

#[cfg(test)]
mod tests {

    /// A window following the end keeps following when new text comes
    /// before it was laid out (the end not reached for a moment); only
    /// scrolling up stops it. One at the end starts following again.
    #[test]
    fn following_survives_text_that_isnt_laid_out_yet() {
        assert!(follow_after_change(true, false), "following, the end not laid out yet: still following");
        assert!(follow_after_change(false, true), "at the end again: following");
        assert!(!follow_after_change(false, false), "scrolled up: not following");
    }
    // By name: `super::*` would bring in gpui's `test` attribute too.
    use super::{ClaudeEvent, HISTORY_BUDGET, Line, conversation_section, follow_after_change, ollama_history, parse_stream_line, split_link, trim_turns};

    /// Lines from a real `claude -p "Reply with exactly: hello there"
    /// --output-format stream-json --verbose --include-partial-messages`
    /// run (cut down to the fields that matter), then a failed resume.
    const SAMPLE: &[&str] = &[
        r#"{"type":"system","subtype":"init","cwd":"/tmp/x","session_id":"c3319124-468b-46e9-ad99-69a15d77db12","tools":[],"mcp_servers":[],"model":"claude-opus-5-5"}"#,
        r#"{"type":"system","subtype":"status","status":"requesting","session_id":"c3319124-468b-46e9-ad99-69a15d77db12"}"#,
        r#"{"type":"stream_event","event":{"type":"message_start","message":{"id":"msg_011","type":"message","role":"assistant","content":[]}},"session_id":"c3319124-468b-46e9-ad99-69a15d77db12","parent_tool_use_id":null}"#,
        r#"{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}},"session_id":"c3319124-468b-46e9-ad99-69a15d77db12","parent_tool_use_id":null}"#,
        r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"hello there"}},"session_id":"c3319124-468b-46e9-ad99-69a15d77db12","parent_tool_use_id":null}"#,
        r#"{"type":"assistant","message":{"id":"msg_011","type":"message","role":"assistant","content":[{"type":"text","text":"hello there"}]},"session_id":"c3319124-468b-46e9-ad99-69a15d77db12"}"#,
        r#"{"type":"stream_event","event":{"type":"content_block_stop","index":0},"session_id":"c3319124-468b-46e9-ad99-69a15d77db12","parent_tool_use_id":null}"#,
        r#"{"type":"stream_event","event":{"type":"message_stop"},"session_id":"c3319124-468b-46e9-ad99-69a15d77db12","parent_tool_use_id":null}"#,
        r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed"}}"#,
        r#"{"duration_api_ms":1593,"stop_reason":"end_turn","session_id":"c3319124-468b-46e9-ad99-69a15d77db12","is_error":false,"num_turns":1,"subtype":"success","result":"hello there","type":"result"}"#,
    ];

    #[test]
    fn parses_a_real_run() {
        let evs: Vec<ClaudeEvent> = SAMPLE.iter().filter_map(|l| parse_stream_line(l)).collect();
        assert_eq!(
            evs,
            vec![
                ClaudeEvent::Session("c3319124-468b-46e9-ad99-69a15d77db12".into()),
                ClaudeEvent::MessageStart,
                ClaudeEvent::Delta("hello there".into()),
                // The text block's end: only a call's means something.
                ClaudeEvent::BlockEnd,
                ClaudeEvent::Result {
                    text: "hello there".into(),
                    is_error: false,
                    session: Some("c3319124-468b-46e9-ad99-69a15d77db12".into()),
                    resume_failed: false,
                },
            ]
        );
    }

    #[test]
    fn parses_a_failed_resume_and_tool_calls() {
        let failed = r#"{"type":"result","subtype":"error_during_execution","is_error":true,"num_turns":0,"session_id":"00000000-0000-0000-0000-000000000000","errors":["No conversation found with session ID: 00000000-0000-0000-0000-000000000000"],"startup_failure_reason":"resume_target_not_found"}"#;
        assert_eq!(
            parse_stream_line(failed),
            Some(ClaudeEvent::Result {
                text: "No conversation found with session ID: 00000000-0000-0000-0000-000000000000".into(),
                is_error: true,
                session: Some("00000000-0000-0000-0000-000000000000".into()),
                resume_failed: true,
            })
        );
        let tool = r#"{"type":"stream_event","event":{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"t1","name":"mcp__learning-skills-app__search","input":{}}},"parent_tool_use_id":null}"#;
        assert_eq!(parse_stream_line(tool), Some(ClaudeEvent::ToolUse("mcp__learning-skills-app__search".into())));
        let piece = r#"{"type":"stream_event","event":{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"query\": \"wg"}},"parent_tool_use_id":null}"#;
        assert_eq!(parse_stream_line(piece), Some(ClaudeEvent::ToolInput("{\"query\": \"wg".into())));
        let end = r#"{"type":"stream_event","event":{"type":"content_block_stop","index":1},"parent_tool_use_id":null}"#;
        assert_eq!(parse_stream_line(end), Some(ClaudeEvent::BlockEnd));
        // A subagent's text isn't the reply; junk is nothing.
        let sub = r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"x"}},"parent_tool_use_id":"t1"}"#;
        assert_eq!(parse_stream_line(sub), None);
        assert_eq!(parse_stream_line("not json"), None);
    }

    #[test]
    fn a_system_line_s_web_link_is_split_out_to_be_clickable() {
        assert_eq!(
            split_link("Install it from https://claude.com/claude-code, then send again."),
            ("Install it from ", Some("https://claude.com/claude-code"), ", then send again.")
        );
        assert_eq!(split_link("Ends with https://ollama.com."), ("Ends with ", Some("https://ollama.com"), "."));
        assert_eq!(split_link("no link here"), ("no link here", None, ""));
        // Only web links: nothing else is opened from a message.
        assert_eq!(split_link("see file:///etc/passwd"), ("see file:///etc/passwd", None, ""));
        assert_eq!(split_link("bare https:// alone"), ("bare https:// alone", None, ""));
    }

    fn chat() -> Vec<Line> {
        vec![
            Line::User("first question".into()),
            Line::System("→ search".into()),
            Line::Assistant("first answer".into()),
            Line::User("second question".into()),
            Line::Error("boom".into()),
            Line::Assistant(String::new()),
            Line::User("third".into()),
            Line::Assistant("third answer".into()),
        ]
    }

    #[test]
    fn trims_from_the_oldest() {
        let (all, out) = trim_turns(&chat(), HISTORY_BUDGET);
        assert_eq!(out, 0);
        assert_eq!(all.len(), 5, "system lines and the empty reply left out");
        // Room for the last three turns only ("second question" is 15).
        let (kept, out) = trim_turns(&chat(), 5 + 12 + 15);
        assert_eq!(out, 2);
        assert_eq!(
            kept,
            vec![(true, "second question".into()), (true, "third".into()), (false, "third answer".into())]
        );
        // A newest turn over the budget keeps its end.
        let (kept, out) = trim_turns(&[Line::User("abcdefghij".into())], 4);
        assert_eq!((kept, out), (vec![(true, "\u{2026}ghij".to_string())], 0));
    }

    #[test]
    fn conversation_section_notes_what_was_left_out() {
        assert_eq!(conversation_section(&[], HISTORY_BUDGET), None);
        let s = conversation_section(&chat(), 5 + 12).unwrap();
        assert_eq!(s, "# Conversation so far\n\n(3 earlier turns left out.)\n\nUser: third\n\nAssistant: third answer\n\n");
        let full = conversation_section(&chat(), HISTORY_BUDGET).unwrap();
        assert!(full.starts_with("# Conversation so far\n\nUser: first question\n\nAssistant: first answer\n\n"));
    }

    #[test]
    fn rebuilds_an_ollama_history_from_lines() {
        let h = ollama_history("sys", &chat(), HISTORY_BUDGET);
        let pairs: Vec<(String, String)> = h
            .iter()
            .map(|m| (m["role"].as_str().unwrap().to_string(), m["content"].as_str().unwrap().to_string()))
            .collect();
        let want = [
            ("system", "sys"),
            ("user", "first question"),
            ("assistant", "first answer"),
            ("user", "second question"),
            ("user", "third"),
            ("assistant", "third answer"),
        ];
        assert_eq!(pairs, want.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<Vec<_>>());
        // A new chat: the system prompt alone.
        assert_eq!(ollama_history("sys", &[], HISTORY_BUDGET).len(), 1);
    }
}
