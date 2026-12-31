//! What is really painted, read from the picture: colours no layout test
//! sees. Drawn off the screen, on a new library with made-up notes.

use crate::app::Workspace;
use crate::packs_ui::Backend;
use crate::persistence;
use crate::settings::{Appearance, Change};
use crate::settings_overlay::{SECTIONS, SettingsHost as _, open_settings};
use crate::theme::{Accent, Theme};
use gpui::{AppContext as _, HeadlessAppContext, Hsla, Rgba, WindowHandle, px, size};
use std::sync::Arc;
use std::time::Duration;

const W: f32 = 1200.;
const H: f32 = 780.;

struct Drawn {
    cx: HeadlessAppContext,
    w: WindowHandle<Workspace>,
}

impl Drawn {
    /// `None` on a Mac that can't draw (some virtual ones).
    fn new() -> Option<Self> {
        Self::sized(W, H)
    }

    fn sized(w: f32, h: f32) -> Option<Self> {
        if let Err(e) = gpui_platform_apple::metal_renderer::MetalHeadlessRenderer::new() {
            eprintln!("not checked, nothing draws here: {e}");
            return None;
        }
        persistence::write_meta(crate::update_check::CHECKED_KEY, &persistence::now().to_string());
        let mut cx = HeadlessAppContext::with_platform(Arc::new(gpui_platform_apple::AppleTextSystem::new()), Arc::new(crate::design::icons::Assets), || {
            Ok(Some(Box::new(gpui_platform_apple::metal_renderer::MetalHeadlessRenderer::new()?)))
        });
        cx.update(|cx| {
            crate::app::init(cx);
            crate::editor::init(cx);
            cx.set_global(Backend {
                server: None,
                api: Arc::new(learning_skills_net::account::HttpAccount::new("http://127.0.0.1:9")),
                tokens: Arc::new(crate::account_client::MemoryTokens::default()),
                packs: Arc::new(learning_skills_net::packs::HttpPacks::new("https://packs.invalid")),
            });
        });
        let w = cx.open_window(size(px(w), px(h)), |window, cx| cx.new(|cx| Workspace::new_in(window, cx))).unwrap();
        Some(Drawn { cx, w })
    }

    fn look(&mut self, theme: Theme, accent: Accent, dark: bool) {
        // Read again whenever the window asks how it looks.
        persistence::write_meta("appearance", if dark { "dark" } else { "light" });
        self.w
            .update(&mut self.cx, |ws, window, cx| {
                for c in [Change::Appearance(if dark { Appearance::Dark } else { Appearance::Light }), Change::Theme(theme), Change::Accent(accent)] {
                    ws.apply_setting(&c, window, cx);
                }
            })
            .unwrap();
        self.rest();
        assert_eq!(crate::theme::dark(), dark);
    }

    fn rest(&mut self) {
        for _ in 0..12 {
            self.cx.advance_clock(Duration::from_millis(50));
            self.cx.update(|cx| cx.refresh_windows());
            self.cx.run_until_parked();
        }
    }

    /// The window's picture, at rest.
    fn picture(&mut self) -> Picture {
        self.rest();
        // The first one draws what changed.
        self.cx.capture_screenshot(self.w.into()).unwrap();
        let image = self.cx.capture_screenshot(self.w.into()).unwrap();
        let w = image.width();
        Picture { w, k: w as f32 / W, rgb: image.pixels().map(|p| [p.0[0], p.0[1], p.0[2]]).collect() }
    }
}

struct Picture {
    w: u32,
    /// Its dots for one point.
    k: f32,
    rgb: Vec<[u8; 3]>,
}

fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 2)
}

fn of(c: Hsla) -> [u8; 3] {
    let c = Rgba::from(c);
    [c.r, c.g, c.b].map(|v| (v * 255.).round() as u8)
}

impl Picture {
    fn at(&self, x: f32, y: f32) -> [u8; 3] {
        self.rgb[((y * self.k) as u32 * self.w + (x * self.k) as u32) as usize]
    }
}

/// With nothing beside the note, the title row is the page's colour from
/// edge to edge: no box around the panels' buttons, nor, with the sidebar
/// closed, around the sidebar's.
#[test]
fn the_title_row_has_no_box_in_it() {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = persistence::TestDir::new("title-row-pixels");
    let Some(mut d) = Drawn::new() else { return };
    d.w.update(&mut d.cx, |ws, _, _| assert!(ws.sidebar_open && !ws.agent_open && !ws.subtree_open)).unwrap();
    for (theme, dark) in [(Theme::Ink, true), (Theme::Paper, true), (Theme::Ink, false)] {
        d.look(theme, Accent::Blue, dark);
        let page = of(crate::theme::title_surface().expect("a look with its own title row"));
        let surface = of(crate::theme::window_surface());
        assert!(!near(page, surface), "they differ, or this proves nothing");
        for open in [true, false] {
            d.w.update(&mut d.cx, |ws, window, cx| {
                if ws.sidebar_open != open {
                    ws.toggle_sidebar(window, cx);
                }
            })
            .unwrap();
            let p = d.picture();
            let what = format!("{theme:?} dark={dark}, the sidebar open: {open}");
            // Beside the last button, and above the panels' buttons.
            for (x, y) in [(W - 3., 20.), (W - 70., 2.)] {
                assert!(near(p.at(x, y), page), "{what}: at {x}, {y} {:?}, not {page:?}", p.at(x, y));
            }
            let left = if open { surface } else { page };
            for (x, y) in [(4., 20.), (60., 3.)] {
                assert!(near(p.at(x, y), left), "{what}: at {x}, {y} {:?}, not {left:?}", p.at(x, y));
            }
        }
    }
}

/// Every page of Settings as it's painted, for looking at: by hand,
/// `LSK_PICTURES=<folder> cargo test --bin learning-skills-app -- --ignored settings_pages_as_pictures`.
/// The Floating page's look, light and dark, wide and narrow; then the
/// pop-ups that say the most. Made-up notes.
#[test]
#[ignore = "makes pictures to look at"]
fn settings_pages_as_pictures() {
    let _look = crate::design::theme_tests::hold_look();
    let _key = crate::openrouter::tests::fresh(None);
    let _dir = persistence::TestDir::new("settings-pictures");
    let to = std::path::PathBuf::from(std::env::var("LSK_PICTURES").expect("LSK_PICTURES: the folder"));
    for (dark, narrow) in [(false, false), (true, false), (false, true), (true, true)] {
        // Opened at its size: a window drawn off screen isn't laid out anew.
        let Some(mut d) = (if narrow { Drawn::sized(600., 640.) } else { Drawn::new() }) else { return };
        d.look(Theme::Paper, Accent::Purpleheart, dark);
        crate::theme::set_theme(Theme::Floating);
        let kind = format!("{}{}", if dark { "dark" } else { "light" }, if narrow { "-narrow" } else { "" });
        let shot = |d: &mut Drawn, name: String| {
            d.rest();
            d.cx.capture_screenshot(d.w.into()).unwrap();
            d.cx.capture_screenshot(d.w.into()).unwrap().save(to.join(format!("{kind}-{name}.png"))).unwrap();
        };
        for (i, sec) in SECTIONS.into_iter().enumerate() {
            d.w.update(&mut d.cx, |ws, window, cx| open_settings(ws, Some(sec), window, cx)).unwrap();
            shot(&mut d, format!("{i:02}-{sec:?}"));
        }
        // More's lower half, OpenRouter and the other AI app chosen, a menu.
        use crate::app::Provider;
        use crate::settings_overlay::{Section, show_for_test};
        for (n, provider, menu, down) in [
            ("claude-menu", Provider::Claude, Some("assistant"), 0.),
            ("claude-model-menu", Provider::Claude, Some("claude-model"), 0.),
            ("openrouter", Provider::OpenRouter, None, 0.),
            ("openrouter-end", Provider::OpenRouter, None, 5000.),
            ("ollama", Provider::Ollama, None, 0.),
            ("other-app", Provider::Local, None, 0.),
        ] {
            d.w.update(&mut d.cx, |ws, window, cx| {
                open_settings(ws, Some(Section::Ai), window, cx);
                show_for_test(ws, provider, menu, cx);
            })
            .unwrap();
            d.rest();
            d.w.update(&mut d.cx, |ws, _, _| crate::settings_overlay::scroll_of(&ws.settings).set_offset(gpui::point(px(0.), px(-down)))).unwrap();
            shot(&mut d, format!("ai-{n}"));
        }
        d.w.update(&mut d.cx, |ws, window, cx| open_settings(ws, Some(Section::AiMore), window, cx)).unwrap();
        for (n, down) in [(1, 480.), (2, 960.), (3, 5000.)] {
            d.rest();
            d.w.update(&mut d.cx, |ws, _, _| crate::settings_overlay::scroll_of(&ws.settings).set_offset(gpui::point(px(0.), px(-down)))).unwrap();
            shot(&mut d, format!("more-{n}"));
        }
        // How to add Whisper: the steps, and a wrong file in this run's own folder.
        let folder = crate::settings::whisper_folder();
        assert!(folder.starts_with(std::env::temp_dir().canonicalize().unwrap()) || folder.starts_with(std::env::temp_dir()), "never the person's own folder: {}", folder.display());
        std::fs::create_dir_all(&folder).unwrap();
        for wrong in ["ggml-large-v3-turbo.bin", "ggml-base.en.bin"] {
            std::fs::write(folder.join(wrong), "not it").unwrap();
        }
        d.w.update(&mut d.cx, |ws, _, cx| {
            ws.settings.whisper_steps = true;
            cx.notify();
        })
        .unwrap();
        for (n, down) in [(4, 0.), (5, 400.)] {
            d.rest();
            d.w.update(&mut d.cx, |ws, _, _| crate::settings_overlay::scroll_of(&ws.settings).set_offset(gpui::point(px(0.), px(-down)))).unwrap();
            shot(&mut d, format!("more-{n}-whisper"));
        }
        d.w.update(&mut d.cx, |ws, _, _| ws.settings.whisper_steps = false).unwrap();
        // The account's page, signed in; then with the keys on a button.
        let ws = d.w.update(&mut d.cx, |_, _, cx| cx.entity()).unwrap();
        d.cx.update(|cx| crate::account_page::tests::signed_in_for_test(&ws, cx));
        d.w.update(&mut d.cx, |ws, window, cx| open_settings(ws, Some(Section::Account), window, cx)).unwrap();
        shot(&mut d, "account-signed-in".into());
        d.cx.update_window(d.w.into(), |_, window, cx| window.dispatch_keystroke(gpui::Keystroke::parse("tab").unwrap(), cx)).unwrap();
        d.w.update(&mut d.cx, |ws, window, cx| {
            ws.settings.stop("account-open-back", cx).focus(window, cx);
        })
        .unwrap();
        shot(&mut d, "account-focus".into());
        d.w.update(&mut d.cx, |ws, window, cx| crate::settings_overlay::close_settings(ws, window, cx)).unwrap();
    }
    crate::theme::set_theme(Theme::Default);
}

/// Paper, light and dark, in both layouts, as it's painted, to look at: by
/// hand, `LSK_PICTURES=<folder> cargo test --bin learning-skills-app --
/// --ignored paper_as_pictures`. Made-up notes, fake answers.
#[test]
#[ignore = "makes pictures to look at"]
fn paper_as_pictures() {
    use crate::agent_panel::{ClaudeEvent, Line};
    use crate::chat::RunEvent;
    use crate::settings::{Colours, Layout};
    use crate::settings_overlay::{Section, close_settings};
    use crate::sidebar::{RowKey, Slot};
    use learning_skills_core::{BlockKind, DocId, Pos, Sel, format::markdown::from_markdown};
    let _look = crate::design::theme_tests::hold_look();
    let _ask = crate::ai_ask::tests::turn();
    let _key = crate::openrouter::tests::fresh(None);
    let to = std::path::PathBuf::from(std::env::var("LSK_PICTURES").expect("LSK_PICTURES: the folder"));
    std::fs::create_dir_all(&to).unwrap();
    let bread = "Bread needs flour, water, salt and time. See [the oven](https://example.org) first.\n\n## What to do\n\n- [ ] Weigh the flour\n- [x] Warm the water\n\n> Slow dough tastes better.\n\n```rust\n// grams of water\nfn water(flour: u32) -> u32 {\n    let part = \"0.7\";\n    flour * 7 / 10\n}\n```\n\n| Flour | Water |\n|---|---|\n| 500 g | 350 g |\n| 750 g | 525 g |\n\nUse `cold` water in summer.";
    for (layout, place) in [(Layout::Floating, "floating"), (Layout::Flat, "flat")] {
        for dark in [false, true] {
            let _dir = persistence::TestDir::new("paper-pictures");
            let Some(mut d) = Drawn::sized(1440., 900.) else { return };
            d.w.update(&mut d.cx, |ws, window, cx| {
                for c in [Change::Appearance(if dark { Appearance::Dark } else { Appearance::Light }), Change::Colours(Colours::Paper), Change::Layout(layout)] {
                    ws.write_setting(&c).unwrap();
                    ws.apply_setting(&c, window, cx);
                }
            })
            .unwrap();
            let kind = format!("{place}-{}", if dark { "dark" } else { "light" });
            let shot = |d: &mut Drawn, name: &str| {
                d.rest();
                d.cx.capture_screenshot(d.w.into()).unwrap();
                d.cx.capture_screenshot(d.w.into()).unwrap().save(to.join(format!("{kind}-{name}.png"))).unwrap();
            };
            let ids: Vec<DocId> = d
                .w
                .update(&mut d.cx, |ws, window, cx| {
                    let ids = ws.shared.update(cx, |sh, _| {
                        let old = sh.library.roots().to_vec();
                        let mut ids = Vec::new();
                        for (title, under, body) in [("Bread", false, bread), ("Sourdough", true, "A starter, fed every day."), ("Rye", true, "Dense and dark."), ("Bow grip", false, "Keep the thumb bent. The little finger rests on top.")] {
                            let id = sh.library.create_note(title, under.then(|| ids[0])).unwrap();
                            sh.library.get_mut(id).unwrap().blocks = from_markdown(body);
                            ids.push(id);
                        }
                        old.into_iter().for_each(|id| sh.library.remove(id));
                        persistence::save_changes(&mut sh.library);
                        ids
                    });
                    ws.open(ids[0], window, cx);
                    ws.agent_open = true;
                    ws.subtree_open = true;
                    ws.chat.update(cx, |c, _| {
                        c.provider = crate::app::Provider::Claude;
                        c.agent_log = vec![
                            Line::User("How much water for 750 grams of flour?".into()),
                            Line::Assistant("**525 grams**, by your note [Bread](https://example.org):\n\n```rust\nlet water = 750 * 7 / 10; // grams\n```\n\nIn summer, use it cold.".into()),
                        ];
                    });
                    cx.notify();
                    ids
                })
                .unwrap();
            shot(&mut d, "01-window-field-empty");
            d.w.update(&mut d.cx, |ws, window, cx| {
                ws.set_agent_text("And for 500 grams?", cx);
                ws.focus_agent(window, cx);
            })
            .unwrap();
            shot(&mut d, "02-field-words");
            d.w.update(&mut d.cx, |ws, _, cx| {
                ws.set_agent_text("", cx);
                ws.live_on = true;
                cx.notify();
            })
            .unwrap();
            shot(&mut d, "03-field-live-red");
            // A question on its way, and two that wait.
            let (tx, rx) = async_channel::unbounded::<RunEvent>();
            d.w.update(&mut d.cx, |ws, window, cx| {
                ws.live_on = false;
                ws.chat.update(cx, |c, _| c.fake_runs.push_back(rx));
                for q in ["And for 500 grams?", "Is rye any different?", "How long does it rest?"] {
                    ws.set_agent_text(q, cx);
                    ws.send_agent_message(window, cx);
                }
            })
            .unwrap();
            tx.send_blocking(RunEvent::Claude(ClaudeEvent::Delta("350 grams.".into()))).unwrap();
            shot(&mut d, "04-waiting-questions");
            // The AI asks before a delete, and a run that failed.
            let (reply, _answer) = std::sync::mpsc::channel();
            let id = crate::ai_ask::park("delete_note", serde_json::json!({ "id_or_slug": "1" }), "Delete \u{201C}Rye\u{201D}? It goes to the trash.".into(), reply).unwrap();
            d.w.update(&mut d.cx, |ws, _, cx| {
                ws.chat.update(cx, |c, _| c.agent_log.push(Line::Error("Claude Code couldn\u{2019}t be reached.".into())));
                ws.editor.update(cx, |ed, cx| ed.show_notice("This note couldn\u{2019}t be saved. Limaci tries again.".into(), cx));
                cx.notify();
            })
            .unwrap();
            shot(&mut d, "05-delete-question-and-warning");
            crate::ai_ask::time_out(id);
            tx.send_blocking(RunEvent::Done).unwrap();
            drop(tx);
            d.rest();
            // The bar above selected words.
            d.w.update(&mut d.cx, |ws, window, cx| {
                ws.editor.update(cx, |ed, cx| {
                    let block = ed.core.doc.blocks.iter().find(|b| matches!(b.kind, BlockKind::Text)).unwrap().id;
                    ed.core.set_sel(Sel { anchor: Pos { block, offset: 0 }, caret: Pos { block, offset: 11 } });
                    let f = ed.focus.clone();
                    window.focus(&f, cx);
                    cx.notify();
                });
            })
            .unwrap();
            d.rest();
            d.cx.update_window(d.w.into(), |_, window, cx| window.dispatch_keystroke(gpui::Keystroke::parse("cmd-b").unwrap(), cx)).unwrap();
            shot(&mut d, "06-text-style-bar");
            let focus = |d: &mut Drawn| {
                d.w.update(&mut d.cx, |ws, window, cx| {
                    ws.row_menu = None;
                    ws.editor.update(cx, |ed, _| ed.core.sel = None);
                    ws.focus_agent(window, cx);
                    cx.notify();
                })
                .unwrap();
            };
            focus(&mut d);
            d.w.update(&mut d.cx, |ws, window, cx| crate::context_menu::open_row(ws, RowKey::Doc(ids[3], Slot::Tree), gpui::point(px(120.), px(180.)), window, cx)).unwrap();
            shot(&mut d, "07-menu");
            focus(&mut d);
            d.w.update(&mut d.cx, |ws, window, cx| {
                ws.agent_open = false;
                ws.split_with(ids[3], crate::app::panes::Side::Right, window, cx);
            })
            .unwrap();
            shot(&mut d, "08-two-panes");
            d.w.update(&mut d.cx, |ws, window, cx| open_settings(ws, Some(Section::Appearance), window, cx)).unwrap();
            shot(&mut d, "09-settings-look");
            d.w.update(&mut d.cx, |ws, window, cx| open_settings(ws, Some(Section::Editor), window, cx)).unwrap();
            shot(&mut d, "10-settings-switches");
            d.w.update(&mut d.cx, |ws, window, cx| close_settings(ws, window, cx)).unwrap();
        }
    }
    crate::theme::set_palette(Colours::Grey);
    crate::theme::set_layout(Layout::Floating);
    crate::theme::set_theme(Theme::Default);
}

/// The AI panel as wide as it starts beside one note and beside two, in
/// both layouts, the right list closed and open: by hand, as `paper_as_pictures`.
#[test]
#[ignore = "makes pictures to look at"]
fn the_ai_panels_width_as_pictures() {
    use crate::agent_panel::Line;
    use crate::settings::Layout;
    let _look = crate::design::theme_tests::hold_look();
    let to = std::path::PathBuf::from(std::env::var("LSK_PICTURES").expect("LSK_PICTURES: the folder"));
    std::fs::create_dir_all(&to).unwrap();
    for layout in [Layout::Floating, Layout::Flat] {
        let _dir = persistence::TestDir::new("agent-width-pictures");
        let Some(mut d) = Drawn::sized(1512., 900.) else { return };
        d.look(Theme::Paper, Accent::Blue, false);
        for (two, list) in [(false, false), (false, true), (true, false), (true, true)] {
            d.w.update(&mut d.cx, |ws, window, cx| {
                if two && ws.panes.count() == 1 {
                    let other = ws.lib(cx).children(ws.current.unwrap())[0];
                    ws.split_with(other, crate::app::panes::Side::Right, window, cx);
                }
                ws.apply_setting(&Change::Layout(layout), window, cx);
                (ws.agent_open, ws.subtree_open) = (true, list);
                ws.chat.update(cx, |c, _| {
                    c.agent_log = vec![
                        Line::User("How much water for 750 grams of flour?".into()),
                        Line::Assistant("**525 grams**, by your note Bread. In summer, use it cold, and give the dough an hour more.".into()),
                    ]
                });
                cx.notify();
            })
            .unwrap();
            d.rest();
            d.cx.capture_screenshot(d.w.into()).unwrap();
            let name = format!("{layout:?}-1512{}{}.png", if two { "-two-notes" } else { "" }, if list { "-right-list" } else { "" }).to_lowercase();
            d.cx.capture_screenshot(d.w.into()).unwrap().save(to.join(name)).unwrap();
        }
    }
    crate::theme::set_layout(Layout::Floating);
    crate::theme::set_theme(Theme::Default);
}

/// Lists in an answer, light and dark: by hand, as
/// `paper_as_pictures`.
#[test]
#[ignore = "makes pictures to look at"]
fn reply_lists_as_pictures() {
    use crate::agent_panel::Line;
    let _look = crate::design::theme_tests::hold_look();
    let to = std::path::PathBuf::from(std::env::var("LSK_PICTURES").expect("LSK_PICTURES: the folder"));
    std::fs::create_dir_all(&to).unwrap();
    let numbers: String = (1..=11).map(|n| format!("{n}. Step {n} of the bread\n")).collect();
    let answer = format!(
        "Before you start:\n\n- Weigh the flour and the water, and keep a little of the water back for the salt later on\n- Use it cold in summer\n    - The dough gets warm while you knead it, more than you would think\n        - A fridge is cold enough\n    - In winter, warm\n- Salt last\n\nThen:\n\n{numbers}    - A list in the last step, under its text, long enough to go on to a second line\n\nTo do:\n\n- [ ] Buy rye\n- [x] Feed the starter\n"
    );
    for dark in [false, true] {
        let _dir = persistence::TestDir::new("reply-lists-pictures");
        let Some(mut d) = Drawn::sized(1000., 1000.) else { return };
        d.look(Theme::Default, Accent::Blue, dark);
        d.w.update(&mut d.cx, |ws, _, cx| {
            ws.sidebar_open = false;
            ws.agent_open = true;
            let lines = vec![Line::User("How do I bake it?".into()), Line::Assistant(answer.clone())];
            ws.chat.update(cx, |c, _| c.show_chat(None, lines, None));
            cx.notify();
        })
        .unwrap();
        d.rest();
        d.cx.capture_screenshot(d.w.into()).unwrap();
        d.cx.capture_screenshot(d.w.into()).unwrap().save(to.join(format!("reply-lists-{}.png", if dark { "dark" } else { "light" }))).unwrap();
    }
    crate::theme::set_theme(Theme::Default);
}

/// Selected words for the AI: the bar with its AI button, the quote above
/// the field, and the sent bubble. By hand, as `paper_as_pictures`.
#[test]
#[ignore = "makes pictures to look at"]
fn ask_selection_as_pictures() {
    use learning_skills_core::{Pos, Sel, format::markdown::from_markdown};
    let _look = crate::design::theme_tests::hold_look();
    let to = std::path::PathBuf::from(std::env::var("LSK_PICTURES").expect("LSK_PICTURES: the folder"));
    std::fs::create_dir_all(&to).unwrap();
    let bodies = [
        ("long", "In basic attention, every token is compared with every token, so work grows roughly as n\u{00B2}. \"the cat sat on the mat\" has 22 characters but about 6 tokens, and that is why the pieces are words and parts of words, not letters: a long text would take far too much work."),
        ("formula", "22\u{00B2} = 484, 6\u{00B2} = 36"),
        ("list", "- Weigh the flour\n- Use cold water\n- Salt last\n- Knead for ten minutes"),
        ("code", "```rust\nfn water(flour: u32) -> u32 {\n    flour * 7 / 10\n}\n```\n\nIn grams."),
    ];
    for dark in [false, true] {
        let _dir = persistence::TestDir::new("ask-selection-pictures");
        let Some(mut d) = Drawn::sized(1000., 700.) else { return };
        d.look(Theme::Default, Accent::Blue, dark);
        d.cx.update(|cx| cx.set_reduce_motion(true));
        let shot = |d: &mut Drawn, name: &str| {
            d.rest();
            d.cx.capture_screenshot(d.w.into()).unwrap();
            d.cx.capture_screenshot(d.w.into()).unwrap().save(to.join(format!("{name}-{}.png", if dark { "dark" } else { "light" }))).unwrap();
        };
        for (name, body) in bodies {
            let (tx, rx) = async_channel::unbounded::<crate::chat::RunEvent>();
            d.w.update(&mut d.cx, |ws, window, cx| {
                let id = ws.shared.update(cx, |sh, _| {
                    let id = sh.library.create_note("What tokens are", None).unwrap();
                    sh.library.get_mut(id).unwrap().blocks = from_markdown(body);
                    persistence::save_changes(&mut sh.library);
                    id
                });
                (ws.sidebar_open, ws.agent_open) = (false, true);
                ws.open(id, window, cx);
                ws.chat.update(cx, |c, _| {
                    c.show_chat(None, Vec::new(), None);
                    c.provider = crate::app::Provider::Claude;
                    c.fake_runs.push_back(rx);
                });
            })
            .unwrap();
            d.rest();
            d.w.update(&mut d.cx, |ws, window, cx| {
                ws.editor.update(cx, |ed, cx| {
                    let (a, b) = (ed.core.doc.blocks.first().unwrap(), ed.core.doc.blocks.last().unwrap());
                    ed.core.set_sel(Sel { anchor: Pos { block: a.id, offset: 0 }, caret: Pos { block: b.id, offset: b.text.text.len() } });
                    let f = ed.focus.clone();
                    window.focus(&f, cx);
                    cx.notify();
                });
            })
            .unwrap();
            shot(&mut d, &format!("{name}-1-bar"));
            d.w.update(&mut d.cx, |ws, _, cx| ws.editor.update(cx, |ed, cx| ed.write_about_selection(cx))).unwrap();
            shot(&mut d, &format!("{name}-2-quote"));
            d.w.update(&mut d.cx, |ws, window, cx| {
                ws.set_agent_text("what does this mean", cx);
                ws.send_agent_message(window, cx);
            })
            .unwrap();
            shot(&mut d, &format!("{name}-3-sent"));
            tx.send_blocking(crate::chat::RunEvent::Done).unwrap();
            d.rest();
        }
    }
    crate::theme::set_theme(Theme::Default);
}

/// The AI's message field: empty, with the keys, with ten lines, and once
/// they're sent. By hand, as `paper_as_pictures`.
#[test]
#[ignore = "makes pictures to look at"]
fn ai_field_as_pictures() {
    use crate::agent_panel::Line;
    let _look = crate::design::theme_tests::hold_look();
    let to = std::path::PathBuf::from(std::env::var("LSK_PICTURES").expect("LSK_PICTURES: the folder"));
    std::fs::create_dir_all(&to).unwrap();
    for dark in [false, true] {
        let _dir = persistence::TestDir::new("ai-field-pictures");
        let Some(mut d) = Drawn::sized(1000., 700.) else { return };
        d.look(Theme::Default, Accent::Blue, dark);
        // (The caret doesn't blink then.)
        d.cx.update(|cx| cx.set_reduce_motion(true));
        let (_tx, rx) = async_channel::unbounded::<crate::chat::RunEvent>();
        d.w.update(&mut d.cx, |ws, _, cx| {
            ws.sidebar_open = false;
            ws.agent_open = true;
            let lines = vec![Line::User("How much water for 750 grams of flour?".into()), Line::Assistant("**525 grams**, by your note Bread.".into())];
            ws.chat.update(cx, |c, _| {
                c.show_chat(None, lines, None);
                c.fake_runs.push_back(rx);
            });
            cx.notify();
        })
        .unwrap();
        for step in ["1-empty", "2-cursor", "3-ten-lines", "4-sent"] {
            d.w.update(&mut d.cx, |ws, window, cx| {
                match step {
                    "1-empty" => window.blur(cx),
                    "2-cursor" => ws.agent_keys_to_field(window, cx),
                    "3-ten-lines" => {
                        let text: Vec<_> = (1..=10).map(|n| format!("Line {n} of a long question")).collect();
                        ws.set_agent_text(&text.join("\n"), cx);
                    }
                    _ => ws.send_agent_message(window, cx),
                }
                cx.notify();
            })
            .unwrap();
            d.rest();
            d.cx.capture_screenshot(d.w.into()).unwrap();
            d.cx.capture_screenshot(d.w.into()).unwrap().save(to.join(format!("field-{step}-{}.png", if dark { "dark" } else { "light" }))).unwrap();
        }
    }
    crate::theme::set_theme(Theme::Default);
}

/// The AI chat's small lines and the notice above the message field, in
/// both sets of colours and both layouts: by hand, as `paper_as_pictures`.
#[test]
#[ignore = "makes pictures to look at"]
fn chat_lines_as_pictures() {
    use crate::agent_panel::Line;
    use crate::app::Provider;
    use crate::chat::RunEvent;
    use crate::settings::{Colours, Layout};
    let _look = crate::design::theme_tests::hold_look();
    let _key = crate::openrouter::tests::fresh(None);
    let to = std::path::PathBuf::from(std::env::var("LSK_PICTURES").expect("LSK_PICTURES: the folder"));
    std::fs::create_dir_all(&to).unwrap();
    let (q, a) = (|t: &str| Line::User(t.into()), |t: &str| Line::Assistant(t.into()));
    let sys = |t: &str| Line::System(t.into());
    let plain = vec![q("How much water for 750 grams of flour?"), a("**525 grams**, by your note Bread. In summer, use it cold.")];
    for (layout, place) in [(Layout::Floating, "floating"), (Layout::Flat, "flat")] {
        for (set, name) in [(Colours::Grey, "grey"), (Colours::Paper, "paper")] {
            for dark in [false, true] {
                let _dir = persistence::TestDir::new("chat-lines-pictures");
                let Some(mut d) = Drawn::sized(900., 640.) else { return };
                d.w.update(&mut d.cx, |ws, window, cx| {
                    for c in [Change::Appearance(if dark { Appearance::Dark } else { Appearance::Light }), Change::Colours(set), Change::Layout(layout)] {
                        ws.write_setting(&c).unwrap();
                        ws.apply_setting(&c, window, cx);
                    }
                    ws.sidebar_open = false;
                    ws.agent_open = true;
                    ws.chat.update(cx, |c, _| c.provider = Provider::Claude);
                })
                .unwrap();
                let kind = format!("{place}-{name}-{}", if dark { "dark" } else { "light" });
                let shot = |d: &mut Drawn, name: &str| {
                    d.rest();
                    d.cx.capture_screenshot(d.w.into()).unwrap();
                    d.cx.capture_screenshot(d.w.into()).unwrap().save(to.join(format!("{kind}-{name}.png"))).unwrap();
                };
                let lines = |d: &mut Drawn, lines: Vec<Line>| {
                    d.w.update(&mut d.cx, |ws, _, cx| {
                        ws.chat.update(cx, |c, _| c.show_chat(None, lines, None));
                        cx.notify();
                    })
                    .unwrap();
                };
                let choose = |d: &mut Drawn, p: Provider| d.w.update(&mut d.cx, |ws, _, cx| ws.switch_provider_to(p, cx)).unwrap();
                // A real first turn, so it's known who had the chat.
                let (tx, rx) = async_channel::unbounded::<RunEvent>();
                d.w.update(&mut d.cx, |ws, window, cx| {
                    ws.chat.update(cx, |c, _| c.fake_runs.push_back(rx));
                    ws.set_agent_text("How much water for 750 grams of flour?", cx);
                    ws.send_agent_message(window, cx);
                })
                .unwrap();
                tx.send_blocking(RunEvent::Claude(crate::agent_panel::ClaudeEvent::Delta("**525 grams**, by your note Bread. In summer, use it cold.".into()))).unwrap();
                tx.send_blocking(RunEvent::Done).unwrap();
                d.rest();
                choose(&mut d, Provider::OpenRouter);
                shot(&mut d, "1-notice");
                d.w.update(&mut d.cx, |ws, _, cx| ws.chat.update(cx, |c, cx| c.hand_over_bytes("SYNC TEST plan.md", b"# Plan", None, cx))).unwrap();
                shot(&mut d, "2-notice-and-file");
                let wide = d.w.update(&mut d.cx, |ws, window, _| {
                    let was = ws.agent_width_in();
                    ws.set_agent_width(crate::agent_panel::AGENT_MIN_W, window, false);
                    was
                })
                .unwrap();
                shot(&mut d, "3-notice-narrowest");
                d.w.update(&mut d.cx, |ws, window, cx| {
                    ws.set_agent_width(wide, window, false);
                    ws.chat.update(cx, |c, _| c.drop_files());
                })
                .unwrap();
                choose(&mut d, Provider::Claude);
                shot(&mut d, "4-switched-back");
                lines(
                    &mut d,
                    vec![
                        sys("Live started, with claude."),
                        plain[0].clone(),
                        plain[1].clone(),
                        sys("(recognition error: No speech detected)"),
                        sys("live session stopped"),
                        sys("This chat so far goes to Ollama with your next message."),
                        sys("This chat so far goes to Claude Code with your next message."),
                        q("And for rye?"),
                        a("A little more: **600 grams**."),
                        sys("(recognition error: 1101)"),
                        sys(crate::chat::STOPPED),
                    ],
                );
                shot(&mut d, "5-old-chat");
                lines(&mut d, [plain.clone(), vec![sys(crate::chat_lines::LIVE_LOCKED)]].concat());
                shot(&mut d, "6-live-is-off");
                lines(&mut d, plain.clone());
                choose(&mut d, Provider::OpenRouter);
                d.w.update(&mut d.cx, |ws, _, cx| {
                    let spent = crate::openrouter::Spent { model: "DeepSeek V4.1 Flash 1214".into(), cost: Some(0.0005), tokens_in: 900, tokens_out: 137, ..Default::default() };
                    ws.chat.update(cx, |c, _| c.add_cost(&spent));
                    cx.notify();
                })
                .unwrap();
                shot(&mut d, "7-under-an-answer");
                d.w.update(&mut d.cx, |ws, _, cx| {
                    ws.ai_header.usage_menu = Some(gpui::point(px(760.), px(620.)));
                    cx.notify();
                })
                .unwrap();
                shot(&mut d, "7b-usage");
                d.w.update(&mut d.cx, |ws, _, _| ws.ai_header.usage_menu = None).unwrap();
                lines(&mut d, plain.clone());
                let model = |d: &mut Drawn, m: &str| {
                    d.w.update(&mut d.cx, |ws, window, cx| {
                        let c = Change::OllamaModel(m.into());
                        ws.write_setting(&c).unwrap();
                        ws.apply_setting(&c, window, cx);
                    })
                    .unwrap();
                };
                model(&mut d, "qwen3:8b");
                d.w.update(&mut d.cx, |ws, _, cx| {
                    ws.chat.update(cx, |c, _| {
                        c.provider = Provider::Ollama;
                        c.asks(Provider::Ollama);
                        c.it_got_there();
                    });
                    ws.refresh_placeholder(cx);
                })
                .unwrap();
                model(&mut d, "gpt-oss:120b-cloud");
                shot(&mut d, "8-leaves-this-mac");
            }
        }
    }
    crate::theme::set_palette(Colours::Grey);
    crate::theme::set_layout(Layout::Floating);
    crate::theme::set_theme(Theme::Default);
}

/// The AI's message box with the keys and without, in both sets of
/// colours: by hand, as `paper_as_pictures`.
#[test]
#[ignore = "makes pictures to look at"]
fn the_message_box_in_grey_and_paper_as_pictures() {
    use crate::settings::Colours;
    let _look = crate::design::theme_tests::hold_look();
    let _dir = persistence::TestDir::new("box-pictures");
    let to = std::path::PathBuf::from(std::env::var("LSK_PICTURES").expect("LSK_PICTURES: the folder"));
    std::fs::create_dir_all(&to).unwrap();
    let Some(mut d) = Drawn::sized(760., 420.) else { return };
    for (set, name) in [(Colours::Grey, "grey"), (Colours::Paper, "paper")] {
        for dark in [false, true] {
            for keys in [false, true] {
                d.w.update(&mut d.cx, |ws, window, cx| {
                    for c in [Change::Appearance(if dark { Appearance::Dark } else { Appearance::Light }), Change::Colours(set)] {
                        ws.write_setting(&c).unwrap();
                        ws.apply_setting(&c, window, cx);
                    }
                    ws.sidebar_open = false;
                    ws.agent_open = true;
                    if keys {
                        ws.focus_agent(window, cx);
                    } else {
                        let f = ws.editor.read(cx).focus.clone();
                        window.focus(&f, cx);
                    }
                    cx.notify();
                })
                .unwrap();
                d.rest();
                d.cx.capture_screenshot(d.w.into()).unwrap();
                let kind = format!("box-{name}-{}-{}.png", if dark { "dark" } else { "light" }, if keys { "selected" } else { "not-selected" });
                d.cx.capture_screenshot(d.w.into()).unwrap().save(to.join(kind)).unwrap();
            }
        }
    }
    crate::theme::set_palette(Colours::Grey);
    crate::theme::set_theme(Theme::Default);
}

/// The message box's row in each state, painted in every set of colours,
/// light and dark: how much of it is Send's and Stop's own colour. With `to`, the
/// pictures are kept there, in both layouts.
fn send_painted(to: Option<&std::path::Path>) {
    use crate::agent_panel::Line;
    use crate::app::Provider;
    use crate::chat::RunEvent;
    use crate::helper_check::Helper;
    use crate::settings::{Colours, Layout};
    let _look = crate::design::theme_tests::hold_look();
    let layouts: &[_] = if to.is_some() { &[(Layout::Floating, "floating"), (Layout::Flat, "flat")] } else { &[(Layout::Floating, "floating")] };
    for &(layout, place) in layouts {
        for (set, name) in [(Colours::Grey, "grey"), (Colours::Paper, "paper")] {
            for dark in [false, true] {
                let _dir = persistence::TestDir::new("send-pixels");
                let Some(mut d) = Drawn::sized(760., 420.) else { return };
                d.w.update(&mut d.cx, |ws, window, cx| {
                    for c in [Change::Appearance(if dark { Appearance::Dark } else { Appearance::Light }), Change::Colours(set), Change::Layout(layout)] {
                        ws.write_setting(&c).unwrap();
                        ws.apply_setting(&c, window, cx);
                    }
                    ws.sidebar_open = false;
                    ws.agent_open = true;
                    ws.chat.update(cx, |c, _| c.provider = Provider::Claude);
                    ws.focus_agent(window, cx);
                })
                .unwrap();
                let plum = [if dark { [0xe1, 0x9f, 0xeb] } else { [0x95, 0x3e, 0xa3] }, of(crate::design::color::send())];
                assert_eq!(plum[0], plum[1]);
                let check = |d: &mut Drawn, state: &str, has: bool| {
                    d.rest();
                    d.cx.capture_screenshot(d.w.into()).unwrap();
                    let image = d.cx.capture_screenshot(d.w.into()).unwrap();
                    if let Some(to) = to {
                        image.save(to.join(format!("send-{place}-{name}-{}-{state}.png", if dark { "dark" } else { "light" }))).unwrap();
                    }
                    let k = image.width() as f32 / 760.;
                    // Only the corner Send, Stop and the microphone are in: Paper's links are the
                    // same plum.
                    let corner = |x: u32, y: u32| x as f32 / k > 760. - 90. && y as f32 / k > 420. - 100.;
                    let much = image.enumerate_pixels().filter(|&(x, y, p)| corner(x, y) && near([p.0[0], p.0[1], p.0[2]], plum[0])).count() as f32 / (k * k);
                    // Each is 28 by 28 points, less its corners and arrow or
                    // square: never both filled.
                    assert!(much < 784., "{place} {name} dark={dark}, {state}: {much} square points");
                    assert_eq!(much > 500., has, "{place} {name} dark={dark}, {state}: {much} square points");
                    assert!(has || much < 20., "{place} {name} dark={dark}, {state}: {much} square points");
                    // The microphone's red: while Live listens, and only then.
                    let red = of(crate::design::color::destructive());
                    let red = image.enumerate_pixels().filter(|&(x, y, p)| corner(x, y) && near([p.0[0], p.0[1], p.0[2]], red)).count() as f32 / (k * k);
                    assert_eq!(red > 400., state.contains("live-listening"), "{place} {name} dark={dark}, {state}: {red} square points of red");
                    assert!(red > 400. || red < 20., "{place} {name} dark={dark}, {state}: {red} square points of red");
                };
                let write = |d: &mut Drawn, words: &str| {
                    d.w.update(&mut d.cx, |ws, _, cx| {
                        ws.set_agent_text(words, cx);
                        cx.notify();
                    })
                    .unwrap()
                };
                let helper = |d: &mut Drawn, h: Helper| {
                    d.w.update(&mut d.cx, |ws, _, cx| {
                        ws.helper = (Provider::Claude, h);
                        cx.notify();
                    })
                    .unwrap()
                };
                let live = |d: &mut Drawn, on: bool| {
                    d.w.update(&mut d.cx, |ws, _, cx| {
                        ws.live_on = on;
                        ws.mic_words_in_field(cx);
                        cx.notify();
                    })
                    .unwrap()
                };
                helper(&mut d, Helper::Ready);
                check(&mut d, "0-nothing-typed", false);
                write(&mut d, "How much water for 750 grams of flour?");
                check(&mut d, "1-words-typed", true);
                live(&mut d, true);
                check(&mut d, "2-live-listening-and-words", true);
                write(&mut d, "");
                check(&mut d, "6-live-listening", false);
                // Live's own turn: `reply` is what's come of its answer.
                let turn = |d: &mut Drawn, reply: Option<&str>| {
                    d.w.update(&mut d.cx, |ws, _, cx| {
                        ws.chat.update(cx, |c, _| {
                            let said = [Line::User("How much water?".into()), Line::Assistant(reply.unwrap_or_default().into())];
                            c.show_chat(None, if reply.is_some() { said.into() } else { Vec::new() }, None);
                            c.agent_streaming = reply.is_some();
                        });
                        ws.mic_words_in_field(cx);
                        cx.notify();
                    })
                    .unwrap()
                };
                for (n, name, reply) in [(7, "thinking", ""), (8, "answering", "525 grams, by your note Bread.")] {
                    turn(&mut d, Some(reply));
                    check(&mut d, &format!("{n}-live-{name}"), true);
                    write(&mut d, "And for rye?");
                    check(&mut d, &format!("{n}-live-{name}-and-words"), true);
                    write(&mut d, "");
                }
                turn(&mut d, None);
                live(&mut d, false);
                write(&mut d, "How much water for 750 grams of flour?");
                helper(&mut d, Helper::ClaudeMissing);
                check(&mut d, "3-cannot-be-pressed", false);
                helper(&mut d, Helper::Ready);
                let (_tx, rx) = async_channel::unbounded::<RunEvent>();
                d.w.update(&mut d.cx, |ws, window, cx| {
                    ws.chat.update(cx, |c, _| c.fake_runs.push_back(rx));
                    ws.send_agent_message(window, cx);
                })
                .unwrap();
                check(&mut d, "4-answering", true);
                // Live beside a typed question's Stop: still one filled.
                live(&mut d, true);
                check(&mut d, "9-live-beside-stop", true);
                live(&mut d, false);
                write(&mut d, "And for rye?");
                check(&mut d, "5-answering-and-words", true);
            }
        }
    }
    crate::theme::set_palette(Colours::Grey);
    crate::theme::set_layout(Layout::Floating);
    crate::theme::set_theme(Theme::Default);
}

/// Send has the icon's colour only while it can be pressed, and the filled
/// Stop it turns into keeps it; a Send that can't be pressed hasn't it, nor
/// the outlined Stop beside Send. Live is red while it listens, has Send's
/// colour while the AI thinks or answers, and is a line beside another.
#[test]
fn only_a_send_that_can_be_pressed_and_a_filled_stop_are_painted_in_the_icons_colour() {
    send_painted(None);
}

/// The same, kept to look at: by hand, as `paper_as_pictures`.
#[test]
#[ignore = "makes pictures to look at"]
fn send_as_pictures() {
    let to = std::path::PathBuf::from(std::env::var("LSK_PICTURES").expect("LSK_PICTURES: the folder"));
    std::fs::create_dir_all(&to).unwrap();
    send_painted(Some(&to));
}

/// The new tab page's card, Grey and Paper, in both layouts, light and
/// dark, with and without a picked row, to look at: by hand,
/// `LSK_PICTURES=<folder> cargo test --bin learning-skills-app --
/// --ignored new_tab_as_pictures`. Made-up notes.
#[test]
#[ignore = "makes pictures to look at"]
fn new_tab_as_pictures() {
    use crate::settings::{Colours, Layout};
    let _look = crate::design::theme_tests::hold_look();
    let to = std::path::PathBuf::from(std::env::var("LSK_PICTURES").expect("LSK_PICTURES: the folder"));
    std::fs::create_dir_all(&to).unwrap();
    for (colours, set) in [(Colours::Grey, "grey"), (Colours::Paper, "paper")] {
        for (layout, place) in [(Layout::Floating, "floating"), (Layout::Flat, "flat")] {
            for dark in [false, true] {
                let _dir = persistence::TestDir::new("new-tab-pictures");
                let Some(mut d) = Drawn::new() else { return };
                d.w.update(&mut d.cx, |ws, window, cx| {
                    for c in [Change::Appearance(if dark { Appearance::Dark } else { Appearance::Light }), Change::Colours(colours), Change::Layout(layout)] {
                        ws.write_setting(&c).unwrap();
                        ws.apply_setting(&c, window, cx);
                    }
                    let ids = ws.shared.update(cx, |sh, _| {
                        let guitar = sh.library.create_note("Play the guitar", None).unwrap();
                        let ids = ["Rhythm", "Strumming", "First chords", "Tuning", "Changing chords"].map(|t| sh.library.create_note(t, Some(guitar)).unwrap());
                        persistence::save_changes(&mut sh.library);
                        ids
                    });
                    ids.into_iter().for_each(|id| ws.search.recent.push(id));
                    ws.open_new_tab(ws.panes.focused, window, cx);
                })
                .unwrap();
                for (row, name) in [(None, "list"), (Some(2), "picked")] {
                    d.w.update(&mut d.cx, |ws, _, cx| {
                        ws.new_tab.row = row;
                        cx.notify();
                    })
                    .unwrap();
                    d.rest();
                    d.cx.capture_screenshot(d.w.into()).unwrap();
                    d.cx.capture_screenshot(d.w.into()).unwrap().save(to.join(format!("{set}-{place}-{}-{name}.png", if dark { "dark" } else { "light" }))).unwrap();
                }
            }
        }
    }
    crate::theme::set_theme(Theme::Default);
}

/// The right list's line on the new tab page, a new note, a top-level note
/// and a new note under another, light and dark, to look at: by hand,
/// `LSK_PICTURES=<folder> cargo test --bin learning-skills-app --
/// --ignored right_list_as_pictures`. Made-up notes.
#[test]
#[ignore = "makes pictures to look at"]
fn right_list_as_pictures() {
    let _look = crate::design::theme_tests::hold_look();
    let to = std::path::PathBuf::from(std::env::var("LSK_PICTURES").expect("LSK_PICTURES: the folder"));
    std::fs::create_dir_all(&to).unwrap();
    for dark in [false, true] {
        let _dir = persistence::TestDir::new("right-list-pictures");
        let Some(mut d) = Drawn::new() else { return };
        let notes = d
            .w
            .update(&mut d.cx, |ws, window, cx| {
                for c in [Change::Appearance(if dark { Appearance::Dark } else { Appearance::Light }), Change::Colours(crate::settings::Colours::Grey), Change::Layout(crate::settings::Layout::Floating)] {
                    ws.write_setting(&c).unwrap();
                    ws.apply_setting(&c, window, cx);
                }
                ws.subtree_open = true;
                ws.subtree_outline = false;
                ws.shared.update(cx, |sh, _| {
                    let lib = &mut sh.library;
                    let guitar = lib.create_note("Play the guitar", None).unwrap();
                    lib.create_note("Rhythm", Some(guitar)).unwrap();
                    lib.create_note("First chords", Some(guitar)).unwrap();
                    let under = lib.create_note("", Some(guitar)).unwrap();
                    let new = lib.create_note("", None).unwrap();
                    persistence::save_changes(lib);
                    [None, Some(new), Some(guitar), Some(under)]
                })
            })
            .unwrap();
        for (note, name) in notes.into_iter().zip(["1-new-tab-page", "2-new-note", "3-no-parent", "4-new-note-under-another"]) {
            d.w.update(&mut d.cx, |ws, window, cx| match note {
                None => ws.open_new_tab(ws.panes.focused, window, cx),
                Some(id) => ws.open(id, window, cx),
            })
            .unwrap();
            d.rest();
            d.cx.capture_screenshot(d.w.into()).unwrap();
            d.cx.capture_screenshot(d.w.into()).unwrap().save(to.join(format!("{name}-{}.png", if dark { "dark" } else { "light" }))).unwrap();
        }
    }
    crate::theme::set_theme(Theme::Default);
}

/// The big sign left of the step's words, painted: plum while a tool runs,
/// whichever it is; the answer's pencil, a finished turn and one whose step
/// failed have none of it. With `to`, the pictures are kept there.
fn tool_signs_painted(to: Option<&std::path::Path>) {
    use crate::agent_panel::ClaudeEvent;
    use crate::app::Provider;
    use crate::chat::RunEvent;
    use crate::settings::{Colours, Layout};
    let _look = crate::design::theme_tests::hold_look();
    for (set, name) in [(Colours::Grey, "grey"), (Colours::Paper, "paper")] {
        for dark in [false, true] {
            let _dir = persistence::TestDir::new("tool-signs");
            let Some(mut d) = Drawn::sized(900., 420.) else { return };
            let ask = |d: &mut Drawn| {
                let (tx, rx) = async_channel::unbounded::<RunEvent>();
                d.w.update(&mut d.cx, |ws, window, cx| {
                    ws.chat.update(cx, |c, cx| {
                        c.new_chat(cx);
                        c.provider = Provider::Claude;
                        c.fake_runs.push_back(rx);
                    });
                    ws.set_agent_text("How much water for the bread?", cx);
                    ws.send_agent_message(window, cx);
                })
                .unwrap();
                tx
            };
            d.w.update(&mut d.cx, |ws, window, cx| {
                for c in [Change::Appearance(if dark { Appearance::Dark } else { Appearance::Light }), Change::Colours(set), Change::Layout(Layout::Floating)] {
                    ws.write_setting(&c).unwrap();
                    ws.apply_setting(&c, window, cx);
                }
                ws.sidebar_open = false;
                ws.agent_open = true;
            })
            .unwrap();
            let plum = if dark { [0xe1, 0x9f, 0xeb] } else { [0x95, 0x3e, 0xa3] };
            let check = |d: &mut Drawn, state: &str, has: bool, red: bool| {
                // (Past the time a step shows at least, and the picture's own.)
                d.rest();
                d.rest();
                d.cx.capture_screenshot(d.w.into()).unwrap();
                let image = d.cx.capture_screenshot(d.w.into()).unwrap();
                if let Some(to) = to {
                    image.save(to.join(format!("tool-{name}-{}-{state}.png", if dark { "dark" } else { "light" }))).unwrap();
                }
                let k = image.width() as f32 / 900.;
                // The panel's left part, above the message field: not Stop, nor
                // the caret at the end of the answer.
                let much = |c: [u8; 3], to: f32| {
                    image.enumerate_pixels().filter(|&(x, y, p)| (490.0..to).contains(&(x as f32 / k)) && (50.0..300.).contains(&(y as f32 / k)) && near([p.0[0], p.0[1], p.0[2]], c)).count() as f32 / (k * k)
                };
                let sign = much(plum, 550.);
                assert!(if has { sign > 5. } else { sign < 0.5 }, "{name} dark={dark}, {state}: {sign} square points of plum");
                let wrong = much(of(crate::design::color::destructive()), 890.);
                assert!(if red { wrong > 3. } else { wrong < 0.5 }, "{name} dark={dark}, {state}: {wrong} square points of red");
            };
            let step = |tx: &async_channel::Sender<RunEvent>, tool: &str, args: &str| {
                for e in [ClaudeEvent::ToolUse(format!("mcp__learning-skills-app__{tool}")), ClaudeEvent::ToolInput(args.into()), ClaudeEvent::BlockEnd] {
                    tx.send_blocking(RunEvent::Claude(e)).unwrap();
                }
            };
            let tx = ask(&mut d);
            step(&tx, "search", r#"{"query":"bread"}"#);
            check(&mut d, "1-book", true, false);
            step(&tx, "append_to_note", "{}");
            check(&mut d, "2-pencil", true, false);
            step(&tx, "get_context", "{}");
            check(&mut d, "3-named", true, false);
            tx.send_blocking(RunEvent::Claude(ClaudeEvent::Delta("525 grams, by your note Bread.".into()))).unwrap();
            check(&mut d, "4-answer", false, false);
            tx.send_blocking(RunEvent::Done).unwrap();
            check(&mut d, "5-finished", false, false);
            let tx = ask(&mut d);
            step(&tx, "read_note", r#"{"id_or_slug":"999999"}"#);
            d.cx.run_until_parked();
            let (reply, _got) = std::sync::mpsc::channel();
            d.cx.update(|cx| crate::mcp_bridge::route_call(crate::mcp_bridge::Call::new("read_note", serde_json::json!({ "id_or_slug": "999999" }), reply), cx));
            d.cx.run_until_parked();
            tx.send_blocking(RunEvent::Claude(ClaudeEvent::Delta("I can\u{2019}t find that note.".into()))).unwrap();
            check(&mut d, "6-failed-and-answer", false, true);
            tx.send_blocking(RunEvent::Done).unwrap();
            check(&mut d, "7-failed-and-finished", false, true);
        }
    }
    crate::theme::set_palette(Colours::Grey);
    crate::theme::set_layout(Layout::Floating);
    crate::theme::set_theme(Theme::Default);
}

#[test]
fn a_running_tools_sign_is_painted_plum_and_nothing_else_beside_the_words() {
    tool_signs_painted(None);
}

/// The same, kept to look at: by hand, as `paper_as_pictures`.
#[test]
#[ignore = "makes pictures to look at"]
fn tool_signs_as_pictures() {
    let to = std::path::PathBuf::from(std::env::var("LSK_PICTURES").expect("LSK_PICTURES: the folder"));
    std::fs::create_dir_all(&to).unwrap();
    tool_signs_painted(Some(&to));
}

/// The AI model menu and the menu beside it, in grey and paper, light and
/// dark, to look at: by hand, as `paper_as_pictures`. No AI is asked.
#[test]
#[ignore = "makes pictures to look at"]
fn model_menu_as_pictures() {
    use crate::app::Provider;
    use crate::settings::{AI_CLAUDE_MODEL_KEY, AI_OLLAMA_HOST_KEY, AI_OPENROUTER_MODEL_KEY, Colours, Layout, OllamaModel};
    let _look = crate::design::theme_tests::hold_look();
    let to = std::path::PathBuf::from(std::env::var("LSK_PICTURES").expect("LSK_PICTURES: the folder"));
    std::fs::create_dir_all(&to).unwrap();
    const LONG: &str = "hf.co/someone/a-model-with-a-very-long-name-that-goes-on-GGUF:Q4_K_M";
    for (colours, set) in [(Colours::Grey, "grey"), (Colours::Paper, "paper")] {
        for dark in [false, true] {
            let _dir = persistence::TestDir::new("model-menu-pictures");
            persistence::write_meta(AI_OLLAMA_HOST_KEY, "http://127.0.0.1:9");
            persistence::write_meta(AI_CLAUDE_MODEL_KEY, "opus");
            persistence::write_meta(AI_OPENROUTER_MODEL_KEY, crate::openrouter::MODELS[0].0);
            let Some(mut d) = Drawn::new() else { return };
            d.w.update(&mut d.cx, |ws, window, cx| {
                for c in [Change::Appearance(if dark { Appearance::Dark } else { Appearance::Light }), Change::Colours(colours), Change::Layout(Layout::Floating)] {
                    ws.write_setting(&c).unwrap();
                    ws.apply_setting(&c, window, cx);
                }
                ws.agent_open = true;
                ws.assistants_found.claude = true;
                ws.ai_header.openrouter_used = true;
            })
            .unwrap();
            let openrouter = crate::openrouter::MODELS[0].0;
            for (n, p, model, keys) in [
                ("1-claude", Provider::Claude, "opus", ""),
                ("2-claude-side", Provider::Claude, "opus", "c l a right"),
                ("3-openrouter", Provider::OpenRouter, openrouter, ""),
                ("4-openrouter-side", Provider::OpenRouter, openrouter, "o p e right"),
                ("5-long-name", Provider::Ollama, LONG, ""),
                ("6-long-list", Provider::Ollama, LONG, "o l l right"),
            ] {
                d.w.update(&mut d.cx, |ws, _, cx| {
                    ws.chat.update(cx, |c, _| c.provider = p);
                    ws.ai_header.model = model.into();
                    let mut list: Vec<OllamaModel> = (1..=45).map(|i| OllamaModel { name: format!("model-{i}:8b"), cloud: i % 9 == 0 }).collect();
                    list.insert(3, OllamaModel { name: LONG.into(), cloud: false });
                    ws.ai_header.models = Some(Ok(list));
                    ws.ai_header.models_menu = Some(gpui::point(px(W - 110.), px(H - 40.)));
                    cx.notify();
                })
                .unwrap();
                d.rest();
                for k in keys.split_whitespace() {
                    d.cx.update_window(d.w.into(), |_, window, cx| window.dispatch_keystroke(gpui::Keystroke::parse(k).unwrap(), cx)).unwrap();
                    d.rest();
                }
                d.cx.capture_screenshot(d.w.into()).unwrap();
                d.cx.capture_screenshot(d.w.into()).unwrap().save(to.join(format!("menu-{set}-{}-{n}.png", if dark { "dark" } else { "light" }))).unwrap();
                d.w.update(&mut d.cx, |ws, _, cx| {
                    ws.ai_header.models_menu = None;
                    cx.notify();
                })
                .unwrap();
                d.rest();
            }
        }
    }
    crate::theme::set_palette(Colours::Grey);
    crate::theme::set_layout(Layout::Floating);
    crate::theme::set_theme(Theme::Default);
}

/// The empty chat with Claude Code: narrow, wide and in a low window, in
/// grey and paper, light and dark. By hand, as `paper_as_pictures`. No AI
/// is asked.
#[test]
#[ignore = "makes pictures to look at"]
fn new_chat_as_pictures() {
    use crate::app::Provider;
    use crate::helper_check::Helper;
    use crate::settings::Colours;
    let _look = crate::design::theme_tests::hold_look();
    let to = std::path::PathBuf::from(std::env::var("LSK_PICTURES").expect("LSK_PICTURES: the folder"));
    std::fs::create_dir_all(&to).unwrap();
    for (size, wide, height) in [("400", 400., 760.), ("640", 640., 760.), ("low", 400., 430.)] {
        for (set, name) in [(Colours::Grey, "grey"), (Colours::Paper, "paper")] {
            for dark in [false, true] {
              for shot in ["empty", "first", "step2", "step3"] {
                let _dir = persistence::TestDir::new("new-chat-pictures");
                let Some(mut d) = Drawn::sized(wide + 900., height) else { return };
                d.cx.update(|cx| cx.set_reduce_motion(true));
                d.w.update(&mut d.cx, |ws, window, cx| {
                    for c in [Change::Appearance(if dark { Appearance::Dark } else { Appearance::Light }), Change::Colours(set)] {
                        ws.write_setting(&c).unwrap();
                        ws.apply_setting(&c, window, cx);
                    }
                    let ids = ws.shared.update(cx, |sh, _| {
                        let ids = ["Bread", "What tokens are", "Sourdough"].map(|t| sh.library.create_note(t, None).unwrap());
                        persistence::save_changes(&mut sh.library);
                        if shot == "first" {
                            return ids;
                        }
                        let lines = [crate::agent_panel::Line::User("Rye?".into()), crate::agent_panel::Line::Assistant("Yes.".into())];
                        persistence::save_chat(None, "How much water for rye", &lines).unwrap();
                        sh.chats = persistence::list_chats();
                        sh.chats[0].updated -= 86_400;
                        ids
                    });
                    ids.into_iter().for_each(|id| ws.open(id, window, cx));
                    (ws.sidebar_open, ws.agent_open, ws.agent_width) = (false, true, wide);
                    ws.chat.update(cx, |c, _| c.provider = Provider::Claude);
                    ws.helper = (Provider::Claude, Helper::Ready);
                    let step = match shot {
                        "step2" => Some(2),
                        "step3" => Some(3),
                        _ => None,
                    };
                    crate::first_steps::tests::show(ws, step, cx);
                    cx.notify();
                })
                .unwrap();
                d.rest();
                let kind = format!("{size}-{name}-{}", if dark { "dark" } else { "light" });
                d.cx.capture_screenshot(d.w.into()).unwrap();
                let all = d.cx.capture_screenshot(d.w.into()).unwrap();
                // The panel alone, at the right.
                let w = (all.width() as f32 / (wide + 900.) * (wide + 16.)) as u32;
                image::imageops::crop_imm(&all, all.width() - w, 0, w, all.height()).to_image().save(to.join(format!("{shot}-{kind}.png"))).unwrap();
              }
            }
        }
    }
    crate::theme::set_palette(Colours::Grey);
    crate::theme::set_theme(Theme::Default);
}

/// The AI panel's first screens at 400 wide, in grey and paper, light and
/// dark, to look at: by hand, as `paper_as_pictures`. No AI is asked.
#[test]
#[ignore = "makes pictures to look at"]
fn first_ai_screens_as_pictures() {
    use crate::ai_first::{First, Look};
    use crate::app::Provider;
    use crate::assistants::Found;
    use crate::helper_check::Helper;
    use crate::settings::{AI_OLLAMA_HOST_KEY, AI_OLLAMA_MODEL_KEY, Colours, Layout};
    let _look = crate::design::theme_tests::hold_look();
    let to = std::path::PathBuf::from(std::env::var("LSK_PICTURES").expect("LSK_PICTURES: the folder"));
    std::fs::create_dir_all(&to).unwrap();
    for (colours, set) in [(Colours::Grey, "grey"), (Colours::Paper, "paper")] {
        for dark in [false, true] {
            let _dir = persistence::TestDir::new("first-ai-pictures");
            persistence::write_meta(AI_OLLAMA_HOST_KEY, "http://127.0.0.1:9");
            let Some(mut d) = Drawn::new() else { return };
            d.w.update(&mut d.cx, |ws, window, cx| {
                for c in [Change::Appearance(if dark { Appearance::Dark } else { Appearance::Light }), Change::Colours(colours), Change::Layout(Layout::Floating)] {
                    ws.write_setting(&c).unwrap();
                    ws.apply_setting(&c, window, cx);
                }
                ws.agent_open = true;
                ws.agent_width = 400.;
            })
            .unwrap();
            d.rest();
            let none = Look { claude: Helper::ClaudeMissing, ollama: Helper::OllamaNotRunning, local: Helper::LocalNoAddress };
            let some = Look { claude: Helper::Ready, ollama: Helper::OllamaNotRunning, local: Helper::LocalNoAddress };
            let (away, here) = ("gpt-oss:120b-cloud", crate::ollama::DEFAULT_MODEL);
            for (n, p, h, look, model, open) in [
                ("1-who", Provider::Nobody, Helper::NoChoice, &some, here, false),
                ("2-who-all-open", Provider::Nobody, Helper::NoChoice, &some, away, true),
                ("3-add", Provider::Nobody, Helper::NoChoice, &none, here, false),
                ("4-ollama-to-set-up", Provider::Ollama, Helper::OllamaNotRunning, &none, here, false),
                ("5-claude", Provider::Claude, Helper::Ready, &some, here, false),
                ("6-claude-about", Provider::Claude, Helper::Ready, &some, here, true),
                ("7-openrouter", Provider::OpenRouter, Helper::Ready, &some, here, false),
                ("8-ollama", Provider::Ollama, Helper::Ready, &some, here, false),
                ("9-ollama-cloud", Provider::Ollama, Helper::Ready, &some, away, false),
            ] {
                persistence::write_meta(AI_OLLAMA_MODEL_KEY, model);
                d.w.update(&mut d.cx, |ws, window, cx| {
                    // As a row's click chooses it.
                    ws.set_provider(p, None, window, cx);
                    ws.helper = (p, h);
                    let some = look.claude == Helper::Ready;
                    ws.assistants_found = Found { claude: some, ollama: some, local: false };
                    ws.ai_header.first = First { look: Some(look.clone()), openrouter: some, more: Some(open), about: open };
                    cx.notify();
                })
                .unwrap();
                d.rest();
                d.w.update(&mut d.cx, |ws, _, cx| {
                    // (Choosing one looks for it again; as it's meant here.)
                    ws.helper = (p, match n {
                        "4-ollama-to-set-up" => Helper::OllamaNotRunning,
                        _ if p == Provider::Nobody => Helper::NoChoice,
                        _ => Helper::Ready,
                    });
                    cx.notify();
                })
                .unwrap();
                d.rest();
                d.cx.capture_screenshot(d.w.into()).unwrap();
                d.cx.capture_screenshot(d.w.into()).unwrap().save(to.join(format!("first-{set}-{}-{n}.png", if dark { "dark" } else { "light" }))).unwrap();
            }
        }
    }
    crate::theme::set_palette(Colours::Grey);
    crate::theme::set_layout(Layout::Floating);
    crate::theme::set_theme(Theme::Default);
}
