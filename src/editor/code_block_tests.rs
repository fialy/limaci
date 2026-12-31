//! Code blocks (desktop-polish-1.md #3).

use crate::editor::Editor;
use crate::theme::{self, Theme};
use gpui::{Entity, TestAppContext, VisualTestContext};
use learning_skills_core::{Block, BlockId, BlockKind, Document, RichText};

const CODE: BlockId = BlockId(2);

fn note(lang: Option<&str>, text: &str) -> Document {
    let mut p = Block::new(BlockId(1), BlockKind::Text);
    p.text = RichText::plain("Before.");
    let mut c = Block::new(CODE, BlockKind::Code { lang: lang.map(str::to_string) });
    c.text = RichText::plain(text);
    Document { blocks: vec![p, c], ..Document::default() }
}

fn open(cx: &mut TestAppContext, doc: Document) -> (Entity<Editor>, &mut VisualTestContext) {
    cx.update(|cx| {
        crate::editor::init(cx);
        crate::design::text_field::init(cx);
    });
    let (ed, cx) = cx.add_window_view(|_, cx| Editor::with_doc(cx, doc));
    cx.run_until_parked();
    (ed, cx)
}

/// The colours the editor draws the code block with, once any background
/// highlighting is done.
fn drawn_colours(ed: &Entity<Editor>, cx: &mut VisualTestContext) -> Option<crate::highlight::Highlights> {
    for _ in 0..50 {
        cx.run_until_parked();
        let hl = ed.update(cx, |ed, cx| {
            let b = ed.core.doc.blocks.iter().find(|b| b.id == CODE).cloned().unwrap();
            ed.code_highlights(&b, cx)
        });
        if hl.is_some() {
            return hl;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    None
}

/// In Paper's dark a Rust block is coloured, as in Paper.
#[gpui::test]
fn papers_dark_colours_code(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (was_t, was_d) = (theme::theme(), theme::dark());
    theme::set_theme(Theme::Paper);
    for dark in [false, true] {
        theme::set_dark(dark);
        let (ed, cx) = open(cx, note(Some("rust"), "fn main() {\n    let x = 1;\n}"));
        let hl = drawn_colours(&ed, cx);
        assert!(hl.is_some_and(|h| h.len() > 2), "Paper {}: the block is coloured", if dark { "dark" } else { "light" });
    }
    theme::set_theme(was_t);
    theme::set_dark(was_d);
}

/// From Grey to Paper and back, the block drawn already gets the words'
/// colours for its new ground, not the ones kept for the old.
#[gpui::test]
fn another_set_of_colours_colours_the_code_anew(cx: &mut TestAppContext) {
    use crate::theme::Colours;
    let _look = crate::design::theme_tests::hold_look();
    let (was_t, was_d) = (theme::theme(), theme::dark());
    theme::set_theme(Theme::Floating);
    theme::set_dark(false);
    let text = "// a comment\nfn main() {\n    let x = \"words\";\n}";
    let (ed, cx) = open(cx, note(Some("rust"), text));
    let grey = drawn_colours(&ed, cx).expect("coloured");
    theme::set_palette(Colours::Paper);
    let paper = drawn_colours(&ed, cx).expect("coloured");
    assert_ne!(grey, paper, "not the kept ones");
    for (r, c) in paper.iter() {
        let n = crate::highlight::contrast(*c, crate::design::color::code_fill());
        assert!(n >= 4.49, "{:?} is {n:.2}", &text[r.clone()]);
    }
    theme::set_palette(Colours::Grey);
    assert_eq!(drawn_colours(&ed, cx).expect("coloured"), grey);
    theme::set_theme(was_t);
    theme::set_dark(was_d);
}

fn bounds(cx: &mut VisualTestContext, selector: &str) -> gpui::Bounds<gpui::Pixels> {
    cx.debug_bounds(Box::leak(selector.to_string().into_boxed_str())).unwrap_or_else(|| panic!("{selector} is drawn"))
}

/// An empty code block isn't a blank bar: it shows a faint "Code".
#[gpui::test]
fn an_empty_code_block_shows_a_hint(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (_ed, cx) = open(cx, note(None, ""));
    assert!(cx.debug_bounds("code-hint-2").is_some(), "the hint is drawn");
}

/// A language's first small block is coloured in the background: syntect
/// compiles a grammar the first time it's used (41–123 ms frames on the
/// main thread in the bench). Once that grammar has been used, its small
/// blocks are coloured right away, in the frame that draws them.
#[gpui::test]
fn a_languages_first_small_block_is_coloured_off_the_main_thread(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    // Erlang: no other test uses it, so its grammar is cold here. The
    // note's own block is plain text, so nothing warms it on opening.
    let _ = learning_skills_core::highlight::syntaxes();
    assert!(!learning_skills_core::highlight::warm(Some("erlang")), "cold before");
    let (ed, cx) = open(cx, note(Some("text"), "plain"));
    let erlang = |id: u64, text: &str| {
        let mut b = Block::new(BlockId(id), BlockKind::Code { lang: Some("erlang".into()) });
        b.text = RichText::plain(text);
        b
    };
    let first = erlang(70, "-module(a).\nf(X) -> X + 1.");
    let at_once = ed.update(cx, |ed, cx| ed.code_highlights(&first, cx));
    assert!(at_once.is_none(), "the first block of a language waits for the background");
    let mut later = None;
    for _ in 0..50 {
        cx.run_until_parked();
        later = ed.update(cx, |ed, cx| ed.code_highlights(&first, cx));
        if later.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(later.is_some_and(|h| h.len() > 1), "and is coloured from there");
    assert!(learning_skills_core::highlight::warm(Some("erlang")), "its grammar is warm now");
    let second = erlang(71, "g(Y) -> Y * 2.");
    let at_once = ed.update(cx, |ed, cx| ed.code_highlights(&second, cx));
    assert!(at_once.is_some_and(|h| h.len() > 1), "the next small block is coloured at once");
}

/// ```rust and Return, typed: a Rust block with the caret in it, with Vim
/// on as well.
#[gpui::test]
fn typed_backticks_and_return_make_a_code_block(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("typed-backticks");
    let mut doc = note(None, "");
    doc.blocks[1].kind = BlockKind::Text;
    let (ed, cx) = open(cx, doc);
    for vim in [false, true] {
        ed.update_in(cx, |ed, window, cx| {
            ed.core.doc.blocks[1].kind = BlockKind::Text;
            ed.core.doc.blocks[1].text = RichText::default();
            ed.core.set_sel(learning_skills_core::editor::Sel::caret(learning_skills_core::editor::Pos { block: CODE, offset: 0 }));
            ed.set_vim(vim, false, cx);
            window.focus(&ed.focus, cx);
        });
        cx.run_until_parked();
        if vim {
            cx.simulate_keystrokes("i");
        }
        cx.simulate_input("```rust");
        cx.simulate_keystrokes("enter");
        cx.simulate_input("let x = 1;");
        cx.run_until_parked();
        ed.read_with(cx, |ed, _| {
            let b = &ed.core.doc.blocks[1];
            assert_eq!((&b.kind, b.text.text.as_str(), ed.core.doc.blocks.len()), (&BlockKind::Code { lang: Some("rust".into()) }, "let x = 1;", 2), "vim {vim}");
        });
        assert!(drawn_colours(&ed, cx).is_some_and(|h| h.len() > 1), "coloured");
    }
}

/// Where the code's text is drawn: its lines, without the room around them.
fn text_bounds(ed: &Entity<Editor>, cx: &mut VisualTestContext) -> gpui::Bounds<gpui::Pixels> {
    ed.read_with(cx, |ed, _| ed.text_cache.borrow().get(&CODE).expect("the code is drawn").bounds)
}

const LONG: &str = "a_very_long_single_line_of_code_that_does_not_wrap = some_function_call(argument_one, argument_two, argument_three, argument_four)";

/// "Block code appears on top of text inside the code block": the sideways
/// bar lay over the lower part of the last line, and its strip took the
/// clicks meant for it. Both are under the text now, in a note and in a
/// reply, with one line and with several, with and without a language.
#[gpui::test]
fn the_sideways_bar_is_under_the_last_line_never_over_it(cx: &mut TestAppContext) {
    use crate::design::scroll::{STRIP_W, painted_thumb};
    let _look = crate::design::theme_tests::hold_look();
    for reply in [false, true] {
        for lang in [None, Some("python")] {
            for text in [LONG.to_string(), format!("a = 1\nb = 2\n{LONG}")] {
                let what = format!("reply {reply}, {lang:?}, {} lines", text.lines().count());
                cx.update(|cx| {
                    crate::editor::init(cx);
                    crate::design::text_field::init(cx);
                });
                let doc = note(lang, &text);
                let (ed, cx) = cx.add_window_view(move |_, cx| if reply { Editor::read_only(doc.blocks, cx) } else { Editor::with_doc(cx, doc) });
                cx.simulate_resize(gpui::size(gpui::px(500.), gpui::px(400.)));
                cx.run_until_parked();
                let area = bounds(cx, "code-scroll-2");
                cx.simulate_event(gpui::ScrollEvent {
                    position: area.center(),
                    delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(-40.), gpui::px(0.))),
                    ..Default::default()
                });
                cx.run_until_parked();
                let thumb = painted_thumb(("code-bar", 2usize)).unwrap_or_else(|| panic!("{what}: the bar shows"));
                let code = text_bounds(&ed, cx);
                assert!(thumb.top() >= code.bottom(), "{what}: the bar ({thumb:?}) is over the text ({code:?})");
                assert!(area.bottom() - gpui::px(STRIP_W) >= code.bottom(), "{what}: its strip is over the text ({code:?} in {area:?})");
                assert!(thumb.bottom() <= area.bottom(), "{what}: inside the block");
            }
        }
    }
}

/// With the bar showing, a click low on the last line, beside the thumb,
/// lands in the text: it used to scroll the block a page.
#[gpui::test]
fn a_click_low_on_the_last_line_is_the_texts(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (ed, cx) = open(cx, note(None, &LONG.repeat(4)));
    cx.simulate_resize(gpui::size(gpui::px(500.), gpui::px(400.)));
    cx.run_until_parked();
    let area = bounds(cx, "code-scroll-2");
    cx.simulate_mouse_move(area.center(), None, gpui::Modifiers::none());
    cx.run_until_parked();
    let code = text_bounds(&ed, cx);
    let at = gpui::point(area.right() - gpui::px(20.), code.bottom() - gpui::px(2.));
    assert!(crate::design::scroll::painted_thumb(("code-bar", 2usize)).is_some_and(|t| at.x > t.right()), "the bar shows, and the click is beside its thumb");
    cx.simulate_click(at, gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(text_bounds(&ed, cx).left(), code.left(), "nothing scrolled");
    assert_eq!(ed.read_with(cx, |ed, _| ed.core.sel.map(|s| s.caret.block)), Some(CODE), "the caret is in the code");
}

/// Scrolls the code `dx` sideways, the pointer over it.
fn swipe(cx: &mut VisualTestContext, dx: f32) {
    let position = bounds(cx, "code-scroll-2").center();
    cx.simulate_event(gpui::ScrollEvent { position, delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(dx), gpui::px(0.))), ..Default::default() });
    cx.run_until_parked();
}

/// "Code block still doesn't show what is under the button, it cuts the
/// text": the tools had a column of their own beside the code, so every
/// line ended there. The code is as wide as the text above it now, with
/// the tools over its first line: with and without a language, in a note
/// and in a reply, wrapped or not. Scrolled to its end, a long line is
/// seen whole.
#[gpui::test]
fn a_long_line_runs_to_the_blocks_edge_under_the_tools(cx: &mut TestAppContext) {
    use crate::editor::text;
    use gpui::px;
    let _look = crate::design::theme_tests::hold_look();
    let was = text::look();
    for wrap in [false, true] {
        for reply in [false, true] {
            for lang in [None, Some("rust")] {
                for w in [340., 700.] {
                    let what = format!("wrap {wrap}, reply {reply}, {lang:?}, {w} wide");
                    text::set_look(text::Look { code_wrap: wrap, ..was });
                    cx.update(|cx| {
                        crate::editor::init(cx);
                        crate::design::text_field::init(cx);
                    });
                    let doc = note(lang, &format!("{LONG}\nb = 2"));
                    let (ed, cx) = cx.add_window_view(move |_, cx| if reply { Editor::read_only(doc.blocks, cx) } else { Editor::with_doc(cx, doc) });
                    cx.simulate_resize(gpui::size(px(w), px(500.)));
                    cx.run_until_parked();
                    let area = bounds(cx, "code-scroll-2");
                    let above = ed.read_with(cx, |ed, _| ed.text_cache.borrow().get(&BlockId(1)).expect("drawn").bounds);
                    assert!((area.left() - above.left()).abs() < px(1.) && (area.right() - above.right()).abs() < px(1.), "{what}: the code's area {area:?} is as wide as the text above, {above:?}");
                    let code = text_bounds(&ed, cx);
                    let copy = bounds(cx, "code-copy-2");
                    assert!(copy.bottom() <= code.top() && copy.right() <= area.right(), "{what}: Copy ({copy:?}) is over the first line ({code:?})");
                    match cx.debug_bounds("code-lang-2") {
                        Some(label) => assert!(label.bottom() <= code.top() && label.right() <= area.right(), "{what}: so is the language ({label:?})"),
                        None => assert!(reply && lang.is_none(), "{what}: a note's block has its label"),
                    }
                    if wrap {
                        assert!(code.right() <= area.right(), "{what}: wrapped inside the block");
                        continue;
                    }
                    assert!(code.right() > area.right(), "{what}: more than fits");
                    swipe(cx, -100_000.);
                    let end = ed.read_with(cx, |ed, _| ed.text_cache.borrow().get(&CODE).expect("drawn").caret_position(LONG.len(), false).x);
                    let room = area.right() - end;
                    assert!(room >= px(11.) && room <= px(14.), "{what}: {room:?} after the last character");
                }
            }
        }
    }
    text::set_look(was);
}

/// The tools' row is always there: a block is as high with a language as
/// without, with a long line as with a short one, and pointed at or not.
#[gpui::test]
fn the_tools_never_change_a_blocks_height(cx: &mut TestAppContext) {
    use gpui::px;
    let _look = crate::design::theme_tests::hold_look();
    let mut heights = Vec::new();
    for reply in [false, true] {
        for lang in [None, Some("python")] {
            for text in ["a = 1", LONG, ""] {
                cx.update(|cx| {
                    crate::editor::init(cx);
                    crate::design::text_field::init(cx);
                });
                let doc = note(lang, text);
                let (ed, cx) = cx.add_window_view(move |_, cx| if reply { Editor::read_only(doc.blocks, cx) } else { Editor::with_doc(cx, doc) });
                cx.simulate_resize(gpui::size(px(500.), px(400.)));
                cx.run_until_parked();
                // An empty one's code area goes by its hint's name.
                let area = if text.is_empty() { "code-hint-2" } else { "code-scroll-2" };
                let drawn = |cx: &mut VisualTestContext| {
                    let above = ed.read_with(cx, |ed, _| ed.text_cache.borrow().get(&BlockId(1)).expect("drawn").bounds);
                    let (area, code) = (bounds(cx, area), text_bounds(&ed, cx));
                    // From the text above, to the block's end and to its
                    // first line (a reply has no rows to measure).
                    (area.bottom() - above.bottom(), code.top() - above.bottom(), area)
                };
                let was = drawn(cx);
                cx.simulate_mouse_move(was.2.center(), None, gpui::Modifiers::none());
                cx.run_until_parked();
                assert_eq!(drawn(cx), was, "reply {reply}, {lang:?}, {text:?}: nothing moves under the pointer");
                if let Some(label) = cx.debug_bounds("code-lang-2") {
                    let copy = bounds(cx, "code-copy-2");
                    assert!((copy.center().y - label.center().y).abs() <= px(0.5), "on one line: {copy:?}, {label:?}");
                }
                heights.push(((reply, (was.0, was.1)), (lang, text)));
            }
        }
    }
    for ((reply, h), what) in &heights {
        let first = heights.iter().find(|((r, _), _)| r == reply).unwrap();
        assert_eq!(*h, first.0.1, "reply {reply}, {what:?}: as high as the others");
    }
}

/// A press in the empty part of the tools' row puts the caret in the code,
/// at its very top too, where the paragraph above is nearer than the
/// code's first line.
#[gpui::test]
fn a_press_in_the_tools_row_is_the_codes(cx: &mut TestAppContext) {
    use gpui::px;
    let _look = crate::design::theme_tests::hold_look();
    let (ed, cx) = open(cx, note(Some("rust"), "let a = 1;\nlet b = 2;"));
    let (area, copy) = (bounds(cx, "code-scroll-2"), bounds(cx, "code-copy-2"));
    for y in [copy.top(), copy.center().y, copy.bottom() - px(1.)] {
        ed.update(cx, |ed, _| ed.core.set_sel(learning_skills_core::editor::Sel::caret(learning_skills_core::editor::Pos { block: BlockId(1), offset: 0 })));
        cx.simulate_click(gpui::point(area.left() + px(40.), y), gpui::Modifiers::none());
        cx.run_until_parked();
        let at = ed.read_with(cx, |ed, _| ed.core.sel.expect("a caret").caret);
        assert!(at.block == CODE && at.offset <= "let a = 1;".len(), "pressed at {y:?}: {at:?}, on the first line");
    }
}

/// An answer's code block that grows while it's written keeps its colours:
/// never plain between two rebuilds (it flashed every 100 ms once it was
/// over `INLINE_MAX`).
#[gpui::test]
fn a_growing_reply_keeps_its_codes_colours(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let mut text = "fn long(x: u32) -> u32 {\n    // a comment\n    x + 1\n}\n".repeat(20);
    assert!(text.len() > crate::highlight::INLINE_MAX);
    cx.update(crate::editor::init);
    let blocks = |t: &str| note(Some("rust"), t).blocks;
    let first = blocks(&text);
    let (ed, cx) = cx.add_window_view(|_, cx| Editor::read_only(first, cx));
    let was = drawn_colours(&ed, cx).expect("coloured at first");
    for _ in 0..3 {
        text.push_str("fn more() -> u32 { 7 }\n");
        // The rebuild, and the frame right after it: nothing in the
        // background has run yet.
        let now = ed.update(cx, |ed, cx| {
            ed.set_blocks(blocks(&text), cx);
            let b = ed.core.doc.blocks[1].clone();
            ed.code_highlights(&b, cx)
        });
        let now = now.expect("the colours it had");
        assert!(now.len() >= was.len(), "all of them");
        assert_eq!(now.last().unwrap().0.end, text.len(), "for the whole text");
    }
    // And the new ones when they're there.
    let mut last = 0;
    for _ in 0..100 {
        cx.run_until_parked();
        last = ed.update(cx, |ed, cx| {
            let b = ed.core.doc.blocks[1].clone();
            ed.code_highlights(&b, cx).map_or(0, |h| h.len())
        });
        if last > was.len() + 6 {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("the new text is coloured too ({last} runs)");
}

/// A code block's language is quiet: nothing of it is painted until the
/// pointer is on the block, then its words alone, with no box behind them.
/// On the words themselves a note's gets the wash that says it can be
/// clicked; a reply's never does. Read from the picture, as the layout is
/// the same either way.
#[cfg(target_os = "macos")]
#[test]
fn the_language_shows_only_under_the_pointer_and_without_a_box() {
    use crate::design::color;
    use crate::editor::render::{CODE_PAD, CODE_TOOLS_MIDDLE};
    use gpui::{AppContext as _, HeadlessAppContext, Pixels, Point, Rgba, point, px, size};
    use gpui_platform_apple::{AppleTextSystem, metal_renderer::MetalHeadlessRenderer};
    use std::sync::Arc;

    let _look = crate::design::theme_tests::hold_look();
    if let Err(e) = MetalHeadlessRenderer::new() {
        eprintln!("not checked, nothing draws here: {e}");
        return;
    }
    let near = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 1);
    let (was_t, was_d) = (theme::theme(), theme::dark());
    theme::set_theme(Theme::Floating);
    for dark in [true, false] {
        theme::set_dark(dark);
        let fill = Rgba::from(color::code_fill());
        let fill = [fill.r, fill.g, fill.b].map(|v| (v * 255.).round() as u8);
        for reply in [false, true] {
            for lang in [Some("python"), None] {
                let what = format!("dark {dark}, reply {reply}, {lang:?}");
                let mut cx = HeadlessAppContext::with_platform(Arc::new(AppleTextSystem::new()), Arc::new(crate::design::icons::Assets), || {
                    Ok(Some(Box::new(MetalHeadlessRenderer::new()?)))
                });
                cx.update(|cx| {
                    crate::editor::init(cx);
                    crate::design::text_field::init(cx);
                });
                let doc = note(lang, "a = 1\nb = 2");
                let w = cx
                    .open_window(size(px(500.), px(300.)), |_, cx| cx.new(|cx| if reply { Editor::read_only(doc.blocks, cx) } else { Editor::with_doc(cx, doc) }))
                    .unwrap();
                // The picture with the pointer at `at`, as (x, y) in points.
                let mut picture = |at: Point<Pixels>| {
                    cx.update_window(w.into(), |_, window, cx| window.simulate_mouse_move(at, cx)).unwrap();
                    for _ in 0..4 {
                        cx.update(|cx| cx.refresh_windows());
                        cx.run_until_parked();
                    }
                    let block = w.update(&mut cx, |ed, _, _| ed.images.codes.borrow().get(&CODE).copied()).unwrap().expect("the block is drawn");
                    let image = cx.capture_screenshot(w.into()).unwrap();
                    let k = image.width() as f32 / 500.;
                    let dot = move |p: Point<Pixels>| {
                        let c = image.get_pixel((f32::from(p.x) * k) as u32, (f32::from(p.y) * k) as u32).0;
                        [c[0], c[1], c[2]]
                    };
                    (block, dot)
                };
                let (block, rest) = picture(point(px(1.), px(299.)));
                // The label's box ends 4pt inside the code's room, its words
                // 4pt before that; every label here is wider than 30pt.
                let end = block.right() - px(CODE_PAD - 4.);
                let middle = block.top() + px(CODE_TOOLS_MIDDLE);
                let beside = point(end - px(2.), middle);
                let words = |dot: &dyn Fn(Point<Pixels>) -> [u8; 3]| {
                    (0..60).any(|x| (0..24).any(|y| !near(dot(point(end - px(4. + x as f32 / 2.), middle - px(6.) + px(y as f32 / 2.))), fill)))
                };
                assert!(!words(&rest) && near(rest(beside), fill), "{what}: nothing at rest");
                if reply && lang.is_none() {
                    // No label at all: Copy is in its place.
                    continue;
                }

                let (_, pointed) = picture(point(block.left() + px(60.), block.bottom() - px(20.)));
                assert!(words(&pointed), "{what}: its words, the pointer on the block");
                assert!(near(pointed(beside), fill), "{what}: no box behind them");

                let (_, on_it) = picture(point(end - px(15.), middle));
                assert!(words(&on_it), "{what}: its words, the pointer on them");
                assert_eq!(near(on_it(beside), fill), reply, "{what}: a wash only where a click changes it");
            }
        }
    }
    theme::set_theme(was_t);
    theme::set_dark(was_d);
}
