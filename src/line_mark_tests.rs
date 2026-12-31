//! The line that draws itself: its pieces are the whole line, each comes and
//! goes at its moment, and it's still once it's finished.

use super::*;
use core::prelude::v1::test;
use gpui::AssetSource;

const EPS: f32 = 0.01;

thread_local! {
    /// Each piece is drawn as it is right now, standing still.
    pub(crate) static FROZEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// What GPUI makes of `t` when its clock has run for `ran`.
pub(crate) fn at(t: TimedTransformation, ran: Duration) -> Transformation {
    let said = format!("{t:?}");
    let period = &said[said.find("period: ").unwrap() + 8..];
    let end = period.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap();
    let unit = if period[end..].starts_with("ms") { 0.001 } else { 1. };
    let period = period[..end].parse::<f64>().unwrap() * unit;
    Transformation::alpha(alpha(t, (ran.as_secs_f64() % period / period) as f32).clamp(0., 1.))
}

/// `t`'s alpha at `far` (0 to 1) of its period, before GPUI clamps it.
fn alpha(t: TimedTransformation, far: f32) -> f32 {
    // (GPUI's own sum isn't public: the same, from what `Debug` says.)
    let said = format!("{t:?}");
    let of = |what: &str| -> f32 {
        let at = said.find(what).unwrap_or_else(|| panic!("{what} in {said}"));
        let rest = &said[at..];
        let from = rest.find("alpha: ").unwrap() + 7;
        rest[from..].chars().take_while(|c| "0123456789.-e".contains(*c)).collect::<String>().parse().unwrap()
    };
    let (from, to) = (of("from: "), of("to: "));
    from + (to - from) * far
}

#[test]
fn every_path_is_read_whole() {
    let ends = |p: Picture| (points(p.path())[0], *points(p.path()).last().unwrap());
    assert_eq!(ends(Book), ((8., 4.2), (8., 13.2)));
    assert_eq!(ends(Pencil), ((2.6, 13.4), (13.4, 13.4)));
    assert_eq!(ends(Tick), ((3., 8.6), (13., 4.6)));
    for p in Picture::ALL {
        for (x, y) in points(p.path()) {
            assert!((0.75..=15.25).contains(&x) && (0.75..=15.25).contains(&y), "{p:?}: {x} {y} is inside its box");
        }
    }
}

/// The pieces, one after the other, are the line: none is left out, and
/// each goes a little into the next.
#[test]
fn the_pieces_are_the_whole_line() {
    for p in Picture::ALL {
        let line = points(p.path());
        let (n, long) = (p.pieces(), length(&line));
        let part = |i: usize| cut(&line, long * i as f32 / n as f32 - LAP, long * (i + 1) as f32 / n as f32 + LAP);
        assert!(apart(part(0)[0], line[0]) < EPS && apart(*part(n - 1).last().unwrap(), *line.last().unwrap()) < EPS, "{p:?}");
        for i in 0..n {
            let ends = LAP * if i == 0 || i + 1 == n { 1. } else { 2. };
            assert!((length(&part(i)) - (long / n as f32 + ends)).abs() < 0.05, "{p:?} {i}: {}", length(&part(i)));
        }
    }
}

/// `Assets` has each part, and nothing else by such a name.
#[test]
fn every_part_can_be_drawn() {
    let there = |f: &str| crate::design::icons::Assets.load(f).unwrap().is_some_and(|b| String::from_utf8(b.into_owned()).unwrap().starts_with("<svg"));
    for p in Picture::ALL {
        assert!(there(&file(p, Part::Whole)));
        for i in 0..p.pieces() {
            assert!(there(&file(p, Part::Piece(i))), "{p:?} {i}");
        }
        assert!(!there(&file(p, Part::Piece(p.pieces()))));
    }
    assert!(!there("line-cat.svg") && !there("line-book/frob/1.svg"));
}

/// The easing: slow at its ends, and every piece after the one before.
#[test]
fn the_pieces_come_in_turn() {
    assert!(when(0.) < EPS && when(1.) > 1. - EPS);
    // cubic-bezier(.6, 0, .2, 1) is half way at 0.425 of its time.
    assert!((when(0.5) - 0.425).abs() < EPS, "{}", when(0.5));
    for p in Picture::ALL {
        let at = moments(p);
        assert_eq!(at.len(), p.pieces() + 1);
        assert!(at.windows(2).all(|w| w[0] < w[1]), "{p:?}");
    }
}

/// GPUI's clock runs from the app's start; a round of the period begins
/// when the picture does, whenever that is.
#[test]
fn a_round_begins_with_the_picture() {
    for secs in [17., 61.3, 5000.1, 400_000.] {
        let ran = Duration::from_secs_f64(secs);
        let c = Clock::new(ran, ONCE);
        let into = ran.as_nanos() % c.period.as_nanos();
        let off = into.min(c.period.as_nanos() - into);
        assert!(off < 2_000_000 && c.begins == 0., "{secs}: {off} ns off");
        assert!((c.period.as_secs_f32() / ONCE - 1.).abs() < 0.4, "{secs}: {:?}", c.period);
    }
    // In the first seconds of the app it's counted from where the clock is.
    let c = Clock::new(Duration::from_secs(1), ONCE);
    assert_eq!((c.period.as_secs_f32(), c.begins), (ONCE, 1.));
}

/// An alpha passes from 0 to 1 just between its two moments.
#[test]
fn a_piece_fades_in_at_its_moment() {
    for ran in [Duration::ZERO, Duration::from_secs(1), Duration::from_secs(40)] {
        let c = Clock::new(ran, ONCE);
        let t = c.fades(0.5, 0.6);
        let at = |s: f32| alpha(t, (c.begins + s) / c.period.as_secs_f32());
        assert!((at(0.5)).abs() < EPS && (at(0.6) - 1.).abs() < EPS && (at(0.55) - 0.5).abs() < EPS, "{ran:?}: {t:?}");
        assert!(at(0.) < 0. && at(2.) > 1., "clamped before and after");
    }
}

#[test]
fn a_picture_is_finished() {
    let t0 = Instant::now();
    let after = |p: Picture| (p.finished(t0) - t0).as_millis();
    assert_eq!(Picture::ALL.map(after), [1000, 1000, 500]);
}

/// Every tool has its mark: which have a picture, and which keep an icon.
#[test]
fn every_tool_has_a_mark() {
    use crate::live_steps::Kind;
    let named: Vec<&str> = crate::mcp::TOOLS.iter().copied().filter(|t| matches!(of_tool(t), Mark::Named(_))).collect();
    for t in &named {
        assert!(!matches!(Kind::of_tool(t), Kind::Read | Kind::Search), "{t}");
    }
    for t in ["search", "list_notes", "outline", "read_note", "backlinks", "WebSearch", "WebFetch", crate::attachments::TOOL, crate::past_chats::TOOL] {
        assert_eq!(of_tool(t), Mark::Line(Book), "{t}");
    }
    for t in ["write_note", "append_to_note", "insert_after_block", "replace_block", "rename_note", "create_note", "add_page"] {
        assert_eq!(of_tool(t), Mark::Line(Pencil), "{t}");
    }
    assert_eq!(of_tool("delete_note"), Mark::Named("trash"));
    assert_eq!(of_tool("frob_x"), Mark::Named("snail"));
    use crate::chat::Activity;
    assert_eq!(of_state(&Activity::Answering), Mark::Answer);
    for a in [Activity::Starting, Activity::Thinking, Activity::Working] {
        assert_eq!(of_state(&a), Mark::Thinking, "{a:?}");
    }
}

/// The colour is of what runs, not of its picture: a tool's is plum, light
/// and dark and in Paper too; the answer's pencil is grey, as the words are.
#[test]
fn a_tools_mark_is_plum_and_the_answers_pencil_grey() {
    use crate::chat::Activity;
    use crate::settings::Colours;
    let _look = crate::design::theme_tests::hold_look();
    let (was, plum) = (crate::theme::dark(), |dark: bool| Hsla::from(rgb(if dark { 0xe19feb } else { 0x953ea3 })));
    for set in [Colours::Grey, Colours::Paper] {
        crate::theme::set_palette(set);
        for dark in [false, true] {
            crate::theme::set_dark(dark);
            for t in ["read_note", "append_to_note", "delete_note", "frob_x"] {
                assert_eq!(of_tool(t).ink(), plum(dark), "{t} {set:?} dark={dark}");
            }
            assert_eq!(of_tool("append_to_note").picture(), of_state(&Activity::Answering).picture());
            assert_eq!(of_state(&Activity::Answering).ink(), color::muted_foreground(), "{set:?} dark={dark}");
        }
    }
    crate::theme::set_palette(Colours::Grey);
    crate::theme::set_dark(was);
}

/// The line as Metal draws it in the panel, in light and dark: pictures to
/// look at, with no screen.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "draws pictures: LSA_PICTURES=<folder>"]
fn line_pictures() {
    use crate::chat::RunEvent;
    use crate::agent_panel::ClaudeEvent;
    use crate::settings_overlay::SettingsHost as _;
    use gpui::{AppContext as _, HeadlessAppContext, px, size};
    use std::sync::Arc;
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("line-pictures");
    let _turn = crate::ai_ask::tests::turn();
    FROZEN.set(true);
    let to = std::path::PathBuf::from(std::env::var_os("LSA_PICTURES").expect("LSA_PICTURES"));
    let mut cx = HeadlessAppContext::with_platform(Arc::new(gpui_platform_apple::AppleTextSystem::new()), Arc::new(crate::design::icons::Assets), || {
        Ok(Some(Box::new(gpui_platform_apple::metal_renderer::MetalHeadlessRenderer::new()?)))
    });
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let window = cx.open_window(size(px(900.), px(420.)), |window, cx| cx.new(|cx| Workspace::new_in(window, cx))).unwrap();
    cx.simulate_window_scale_factor_change(window.into(), 3.);
    let pass = |ms: u64, cx: &mut HeadlessAppContext| {
        for _ in 0..ms / 20 {
            cx.advance_clock(Duration::from_millis(20));
            cx.run_until_parked();
        }
    };
    for (look, dark) in [("light", crate::settings::Appearance::Light), ("dark", crate::settings::Appearance::Dark)] {
        crate::persistence::write_meta("appearance", look);
        window.update(&mut cx, |ws, window, cx| ws.apply_setting(&crate::settings::Change::Appearance(dark), window, cx)).unwrap();
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(25));
            pass(40, &mut cx);
        }
        let (tx, rx) = async_channel::unbounded::<RunEvent>();
        window
            .update(&mut cx, |ws, window, cx| {
                ws.agent_open = true;
                ws.chat.update(cx, |c, _| {
                    c.agent_log.clear();
                    c.provider = crate::app::Provider::Claude;
                    c.fake_runs.push_back(rx);
                });
                ws.set_agent_text("SYNC TEST", cx);
                ws.send_agent_message(window, cx);
            })
            .unwrap();
        let mut n = 0;
        let mut shoot = |what: &str, every: u64, times: usize, cx: &mut HeadlessAppContext| {
            for _ in 0..times {
                pass(every, cx);
                cx.update(|cx| cx.refresh_windows());
                cx.run_until_parked();
                cx.capture_screenshot(window.into()).unwrap().save(to.join(format!("{look}-{n:02}-{what}.png"))).unwrap();
                n += 1;
            }
        };
        shoot("thinking", 320, 11, &mut cx);
        for (tool, args, what) in [("search", "{\"query\":\"a\"}", "searching"), ("get_context", "{}", "named"), ("append_to_note", "{}", "writing")] {
            for ev in [ClaudeEvent::ToolUse(format!("mcp__learning-skills-app__{tool}")), ClaudeEvent::ToolInput(args.into()), ClaudeEvent::BlockEnd] {
                tx.send_blocking(RunEvent::Claude(ev)).unwrap();
            }
            shoot(what, 240, 6, &mut cx);
        }
        tx.send_blocking(RunEvent::Claude(ClaudeEvent::Delta("Two notes say so.".into()))).unwrap();
        shoot("answer", 240, 4, &mut cx);
        tx.send_blocking(RunEvent::Done).unwrap();
        shoot("done", 160, 5, &mut cx);
    }
    FROZEN.set(false);
}
