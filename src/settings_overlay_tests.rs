//! The ⌘, settings popup, drawn in a test window around a small host
//! (the Workspace opens the real library, so it isn't used here).

use super::{
    OllamaTest, OpenSettings, Phone, SECTIONS, Section, SettingsHost, SettingsState, UsageState, init, open_settings,
    render, select, watch,
};
use crate::settings::OllamaEnv;
use crate::settings::{Appearance, BodyFont, Change, Settings, Spacing, TextSize, Theme};
use gpui::{
    App, Context, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement, Modifiers, ParentElement, Render, Styled,
    TestAppContext, VisualTestContext, Window, div, px, size,
};

struct Host {
    state: SettingsState,
    saved: Settings,
    applied: Vec<Change>,
    editor: FocusHandle,
    renders: usize,
    phones: Vec<Phone>,
    removed: Vec<String>,
    counted: usize,
    offer: Option<crate::update_check::Offer>,
    /// How often choosing a cloud model said where the text goes.
    told_cloud: usize,
    /// The bundle's licences file, and what was opened.
    licences: Option<std::path::PathBuf>,
    opened: Vec<std::path::PathBuf>,
}

impl SettingsHost for Host {
    fn settings(&self) -> &SettingsState {
        &self.state
    }
    fn settings_mut(&mut self) -> &mut SettingsState {
        &mut self.state
    }
    fn load_settings(&self, _: &App) -> Settings {
        self.saved.clone()
    }
    fn ollama_env(&self) -> OllamaEnv {
        OllamaEnv::default()
    }
    /// Nothing is stored here: only a write made to fail fails.
    fn write_setting(&mut self, _: &Change) -> Result<(), crate::persistence::SaveFailure> {
        crate::persistence::test_write_result()
    }
    fn apply_setting(&mut self, change: &Change, _: &mut Window, cx: &mut Context<Self>) {
        self.saved = self.saved.clone().with(change);
        self.applied.push(change.clone());
        cx.notify();
    }
    fn paired_phones(&self) -> Vec<Phone> {
        self.phones.clone()
    }
    fn remove_paired_phone(&mut self, id: &str, cx: &mut Context<Self>) {
        self.removed.push(id.to_string());
        self.phones.retain(|p| p.id != id);
        cx.notify();
    }
    fn library_path(&self) -> std::path::PathBuf {
        "/tmp/library.db".into()
    }
    fn update_offer(&self) -> Option<crate::update_check::Offer> {
        self.offer.clone()
    }
    fn show_library(&mut self, _: &mut Context<Self>) {}
    fn back_up(&mut self, _: &mut Context<Self>) {}
    /// Counted later, by the test (`finish_count`).
    fn count_usage(&mut self, _: &mut Context<Self>) {
        self.counted += 1;
    }
    fn settings_closed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.editor, cx);
    }
    fn cloud_model_chosen(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.told_cloud += 1;
    }
    fn licences_file(&self) -> Option<std::path::PathBuf> {
        self.licences.clone()
    }
    fn open_file(&mut self, path: &std::path::Path, _: &mut Context<Self>) {
        self.opened.push(path.to_path_buf());
    }
}

impl Render for Host {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.renders += 1;
        let overlay = self.state.open.then(|| render(self, window, cx));
        div()
            .size_full()
            .track_focus(&self.editor)
            .on_action(cx.listener(|h, _: &OpenSettings, window, cx| open_settings(h, None, window, cx)))
            .children(overlay)
    }
}

/// The host in a `w` × `h` window, the "editor" focused, the popup shut.
fn host(cx: &mut TestAppContext, saved: Settings, w: f32, h: f32) -> (Entity<Host>, &mut VisualTestContext) {
    cx.update(|cx| {
        crate::design::text_field::init(cx);
        crate::design::menu::init(cx);
        init(cx);
    });
    let (host, cx) = cx.add_window_view(|window, cx| {
        let state = SettingsState::new(cx);
        watch(&state, window, cx).into_iter().for_each(|s| s.detach());
        Host { state, saved, applied: Vec::new(), editor: cx.focus_handle(), renders: 0, phones: Vec::new(), removed: Vec::new(), counted: 0, offer: None, told_cloud: 0, licences: None, opened: Vec::new() }
    });
    cx.simulate_resize(size(px(w), px(h)));
    host.update_in(cx, |h, window, cx| window.focus(&h.editor, cx));
    cx.run_until_parked();
    (host, cx)
}

/// The popup open on `section`.
fn open_on(cx: &mut TestAppContext, saved: Settings, section: Section) -> (Entity<Host>, &mut VisualTestContext) {
    let (host, cx) = host(cx, saved, 1200., 800.);
    host.update_in(cx, |h, window, cx| open_settings(h, Some(section), window, cx));
    cx.run_until_parked();
    (host, cx)
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    down_to(cx, selector);
    let b = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} isn't drawn"));
    cx.simulate_click(b.center(), Modifiers::none());
    cx.run_until_parked();
}

/// Opens the pop-up `key` and chooses `item` in it.
pub(crate) fn pick(cx: &mut VisualTestContext, key: &str, item: &str) {
    click(cx, format!("menu-{key}").leak());
    let item: &'static str = item.to_string().leak();
    let b = cx.debug_bounds(item).unwrap_or_else(|| panic!("{item} isn't in {key}'s menu"));
    cx.simulate_click(b.center(), Modifiers::none());
    cx.run_until_parked();
}

/// The pop-up `key`'s menu is open.
fn menu_open(cx: &mut VisualTestContext, key: &str) -> bool {
    cx.debug_bounds(format!("menu-{key}-list").leak()).is_some()
}

/// The control `id` has the keys.
fn has_keys(host: &Entity<Host>, cx: &mut VisualTestContext, id: &str) -> bool {
    host.update_in(cx, |h, window, cx| h.state.stop(id, cx).is_focused(window))
}

fn is_open(host: &Entity<Host>, cx: &mut VisualTestContext) -> bool {
    host.read_with(cx, |h, _| h.state.open)
}

fn applied(host: &Entity<Host>, cx: &mut VisualTestContext) -> Vec<Change> {
    host.read_with(cx, |h, _| h.applied.clone())
}

#[gpui::test]
fn cmd_comma_opens_it_and_escape_closes_it_with_the_focus_back_on_the_editor(cx: &mut TestAppContext) {
    let (host, cx) = host(cx, Settings::default(), 1200., 800.);
    cx.simulate_keystrokes("cmd-,");
    assert!(is_open(&host, cx));
    assert!(cx.debug_bounds("settings-card").is_some());
    let card_focused = host.update_in(cx, |h, window, _| h.state.focus.is_focused(window));
    assert!(card_focused, "the card takes the keys (↑ ↓, Esc)");

    cx.simulate_keystrokes("escape");
    assert!(!is_open(&host, cx));
    assert!(cx.debug_bounds("settings-card").is_none());
    let editor_focused = host.update_in(cx, |h, window, _| h.editor.is_focused(window));
    assert!(editor_focused);
}

#[gpui::test]
fn a_click_on_the_backdrop_closes_it(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings::default(), Section::Appearance);
    cx.simulate_click(gpui::point(px(6.), px(6.)), Modifiers::none());
    cx.run_until_parked();
    assert!(!is_open(&host, cx));
    // A click on the card doesn't.
    host.update_in(cx, |h, window, cx| open_settings(h, None, window, cx));
    cx.run_until_parked();
    click(cx, "settings-section-About");
    assert!(is_open(&host, cx));
}

#[gpui::test]
fn up_and_down_move_between_the_pages(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings::default(), Section::Appearance);
    for want in [Section::Editor, Section::Ai, Section::Shortcuts, Section::Sync, Section::Privacy, Section::Account, Section::Help, Section::About, Section::About] {
        cx.simulate_keystrokes("down");
        assert_eq!(shown_section(&host, cx), want, "the pages under another aren't in between");
    }
    cx.simulate_keystrokes("up up up up up up up up up");
    assert_eq!(shown_section(&host, cx), Section::Appearance, "stops at the first");
    assert!(cx.debug_bounds("menu-appearance").is_some(), "its settings are shown");
}

/// From a page under another, ↑ ↓ go to that page's neighbours; the list
/// keeps that page selected.
#[gpui::test]
fn up_and_down_from_a_page_under_another(cx: &mut TestAppContext) {
    for (from, keys, want) in [(Section::AiMore, "down", Section::Shortcuts), (Section::AiSetup, "up", Section::Editor), (Section::PrivacyWhere, "down", Section::Account)] {
        let (host, cx) = open_on(cx, Settings::default(), from);
        cx.simulate_keystrokes(keys);
        assert_eq!(shown_section(&host, cx), want, "{from:?}");
    }
}

/// Nine pages in the list, in this order (the owner, 2026-12-30, "Short list
/// with side menu"); the others are opened from one of them, and lead back.
#[gpui::test]
fn the_list_has_nine_pages_and_the_others_lead_back(cx: &mut TestAppContext) {
    let titles: Vec<&str> = super::listed().map(|(_, s)| s.title()).collect();
    assert_eq!(titles, ["Look", "Writing", "AI", "Shortcuts", "iPhone and sync", "Privacy", "Account", "Help", "About"]);
    let (host, cx) = open_on(cx, Settings::default(), Section::Appearance);
    assert!(cx.debug_bounds("settings-back").is_none());
    for s in SECTIONS {
        assert_eq!(cx.debug_bounds(s.selector()).is_some(), s.parent().is_none(), "{}", s.title());
    }
    for (from, link, to) in [
        (Section::Ai, "ai-more-link", Section::AiMore),
        (Section::Ai, "ai-setup-link", Section::AiSetup),
        (Section::Ai, "ai-told-link", Section::AiTold),
        (Section::Privacy, "privacy-where", Section::PrivacyWhere),
    ] {
        click(cx, from.selector());
        click(cx, link);
        assert_eq!(shown_section(&host, cx), to);
        click(cx, "settings-back");
        assert_eq!(shown_section(&host, cx), from, "back from {to:?}");
    }
}

#[gpui::test]
fn on_a_wide_window_the_sections_are_a_list_beside_the_settings(cx: &mut TestAppContext) {
    let (_host, cx) = open_on(cx, Settings::default(), Section::Appearance);
    assert!(cx.debug_bounds("settings-sections").is_some());
    assert!(cx.debug_bounds("settings-tabs").is_none());
    let card = cx.debug_bounds("settings-card").unwrap();
    assert_eq!((f32::from(card.size.width), f32::from(card.size.height)), (880., 620.));
    // The sheet: 8 from the top, right and bottom, touching the list; the
    // rows of the list 32 high.
    let (list, sheet) = (cx.debug_bounds("settings-sections").unwrap(), cx.debug_bounds("settings-sheet").unwrap());
    let near = |a: gpui::Pixels, b: gpui::Pixels| f32::from((a - b).abs()) <= 1.;
    assert!(near(sheet.left(), list.right()) && near(list.size.width, px(200.)), "{list:?} {sheet:?}");
    assert!(near(sheet.top() - card.top(), px(8.)) && near(card.right() - sheet.right(), px(8.)) && near(card.bottom() - sheet.bottom(), px(8.)), "{card:?} {sheet:?}");
    assert_eq!(f32::from(cx.debug_bounds("settings-section-About").unwrap().size.height), 32.);
}

#[gpui::test]
fn below_640_the_sections_are_tabs_and_the_card_keeps_24_from_the_edges(cx: &mut TestAppContext) {
    let (host, cx) = host(cx, Settings::default(), 500., 520.);
    host.update_in(cx, |h, window, cx| open_settings(h, None, window, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("settings-tabs").is_some());
    assert!(cx.debug_bounds("settings-sections").is_none());
    let card = cx.debug_bounds("settings-card").unwrap();
    assert!(f32::from(card.left()) >= 24. - 0.5, "{card:?}");
    assert!(f32::from(card.right()) <= 500. - 24. + 0.5, "{card:?}");
    assert!(f32::from(card.bottom()) <= 520. - 24. + 0.5, "{card:?}");
    // Every page is a tab, inside the card.
    for (_, sec) in super::listed() {
        let b = cx.debug_bounds(sec.selector()).unwrap_or_else(|| panic!("{} is a tab", sec.title()));
        assert!(b.left() >= card.left() && b.right() <= card.right() + px(0.5), "{} is cut off: {b:?}", sec.title());
    }
    // A tab switches the section.
    click(cx, "settings-section-Privacy");
    assert!(cx.debug_bounds("setting-web-pictures").is_some());
    // A page under AI opens and leads back here too.
    click(cx, "settings-section-AI");
    click(cx, "ai-more-link");
    assert_eq!(shown_section(&host, cx), Section::AiMore);
    host.update(cx, |h, cx| select(h, super::place(Section::AiMore), cx));
    cx.run_until_parked();
    click(cx, "settings-section-AI");
    assert_eq!(shown_section(&host, cx), Section::Ai);
}

#[gpui::test]
fn changing_the_appearance_saves_it_and_redraws_at_once(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings::default(), Section::Appearance);
    let before = host.read_with(cx, |h, _| h.renders);
    pick(cx, "appearance", "appearance-dark");
    assert_eq!(applied(&host, cx), [Change::Appearance(Appearance::Dark)]);
    assert!(host.read_with(cx, |h, _| h.renders) > before, "drawn again");
    assert_eq!(host.read_with(cx, |h, _| h.state.values.appearance), Appearance::Dark);
}

#[gpui::test]
fn a_switch_turns_its_setting_over(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings::default(), Section::Editor);
    click(cx, "setting-spelling");
    click(cx, "setting-vim");
    assert_eq!(applied(&host, cx), [Change::Spelling(false), Change::Vim(true)]);
    click(cx, "settings-section-Privacy");
    click(cx, "setting-web-pictures");
    assert_eq!(applied(&host, cx).last(), Some(&Change::WebPictures(true)));
}

/// Below the fold of the card (Settings › AI is longer than the window):
/// scrolled down to, as he would.
pub(crate) fn down_to(cx: &mut VisualTestContext, selector: &'static str) {
    for _ in 0..40 {
        let Some(card) = cx.debug_bounds("settings-card") else { return };
        // Drawn, and inside the card: a row past its edge is clipped.
        if cx.debug_bounds(selector).is_some_and(|b| b.bottom() < card.bottom() - gpui::px(8.)) {
            return;
        }
        cx.simulate_event(gpui::ScrollEvent { position: card.center(), delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(-60.))), ..Default::default() });
        cx.run_until_parked();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
}

const LOOK_ROWS: [(&str, &str); 2] = [("rings", "Rings in the accent colour"), ("steps", "Show the AI\u{2019}s steps")];

/// Both looks at their default: neither shown nor found.
#[gpui::test]
fn ais_looks_are_left_out_while_both_are_at_the_default(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings::default(), Section::AiMore);
    let rows = rows_of(&host, cx, Section::AiMore);
    for (words, label) in LOOK_ROWS {
        assert!(!rows.contains(&label.to_string()), "{label}");
        search(&host, cx, words);
        assert!(cx.debug_bounds(hit(Section::AiMore, label)).is_none(), "{words}");
        cx.simulate_keystrokes("escape");
    }
}

/// Either one changed: both rows are on More, and found.
#[gpui::test]
fn ais_looks_show_while_either_was_changed(cx: &mut TestAppContext) {
    let rings = Settings { rings_accent: true, ..Settings::default() };
    let steps = Settings { steps_look: crate::live_steps::Look::LastThree, ..Settings::default() };
    for saved in [rings, steps] {
        let (host, cx) = open_on(cx, saved, Section::AiMore);
        let rows = rows_of(&host, cx, Section::AiMore);
        assert_eq!(rows[rows.len() - 2..], LOOK_ROWS.map(|r| r.1.to_string()));
        for (words, label) in LOOK_ROWS {
            search(&host, cx, words);
            assert!(cx.debug_bounds(hit(Section::AiMore, label)).is_some(), "{words}");
            cx.simulate_keystrokes("escape");
        }
        assert!(applied(&host, cx).is_empty(), "looking writes nothing");
    }
}

/// Set back to the default, the two stay until Settings is closed; the
/// next time they're gone.
#[gpui::test]
fn ais_looks_stay_while_settings_is_open(cx: &mut TestAppContext) {
    let saved = Settings { rings_accent: true, steps_look: crate::live_steps::Look::LastThree, ..Settings::default() };
    let (host, cx) = open_on(cx, saved, Section::AiMore);
    click(cx, "setting-rings-accent");
    pick(cx, "steps-look", "setting-steps-line");
    assert_eq!(applied(&host, cx), [Change::RingsAccent(false), Change::StepsLook(crate::live_steps::Look::OneLine)]);
    assert!(rows_of(&host, cx, Section::AiMore).contains(&LOOK_ROWS[0].1.to_string()), "still there");
    host.update_in(cx, |h, window, cx| {
        super::close_settings(h, window, cx);
        open_settings(h, Some(Section::AiMore), window, cx);
    });
    cx.run_until_parked();
    assert!(!rows_of(&host, cx, Section::AiMore).contains(&LOOK_ROWS[0].1.to_string()));
}

/// "Fade menus and popovers", in Appearance.
#[gpui::test]
fn the_fades_switch_is_in_appearance(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings::default(), Section::Appearance);
    click(cx, "setting-fades");
    assert_eq!(applied(&host, cx), [Change::Fades(true)]);
}

#[gpui::test]
fn a_wrong_ollama_address_shows_an_error_under_test(cx: &mut TestAppContext) {
    let free = crate::test_ports::refused_port();
    let saved = Settings { ollama_host: format!("http://127.0.0.1:{free}"), ..Settings::default() };
    let (host, cx) = open_on(cx, saved, Section::AiMore);
    assert!(cx.debug_bounds("ollama-error").is_none());
    click(cx, "ollama-test");
    cx.run_until_parked();
    let shown = host.read_with(cx, |h, _| match &h.state.ollama {
        OllamaTest::Failed(e) => e.clone(),
        other => panic!("{other:?}"),
    });
    assert!(shown.contains("Nothing is listening"), "{shown}");
    assert!(cx.debug_bounds("ollama-error").is_some());
    assert!(applied(&host, cx).is_empty(), "testing changes nothing");
}

#[gpui::test]
fn a_typed_value_is_checked_and_saved_on_return(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings::default(), Section::Sync);
    let type_in = |host: &Entity<Host>, cx: &mut VisualTestContext, text: &str| {
        host.update_in(cx, |h, window, cx| {
            let f = h.state.port_field.clone();
            f.update(cx, |f, cx| f.set_text(text, cx));
            window.focus(&f.focus_handle(cx), cx);
        });
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
    };
    type_in(&host, cx, "80");
    assert!(applied(&host, cx).is_empty());
    assert!(cx.debug_bounds("port-error").is_some());
    type_in(&host, cx, "48123");
    assert_eq!(applied(&host, cx), [Change::Port(48123)]);
    assert!(cx.debug_bounds("port-error").is_none());
    // The same value again: nothing to save.
    type_in(&host, cx, "48123");
    assert_eq!(applied(&host, cx).len(), 1);
}

#[gpui::test]
fn a_paired_phone_can_be_removed(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings::default(), Section::Sync);
    assert!(cx.debug_bounds("setting-phone-soon").is_some(), "that the iPhone app isn't out yet");
    host.update(cx, |h, cx| {
        h.phones = vec![Phone { id: "dev-1".into(), name: "iPhone".into(), last_seen: "2 min ago".into() }];
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("setting-phone-soon").is_none(), "someone with one paired has it");
    // Asked first, with Cancel then Remove: Return presses the first
    // button and Escape the one called Cancel, so both keep it.
    let buttons = super::remove_phone_buttons();
    let labels: Vec<String> = buttons.iter().map(|b| b.label().to_string()).collect();
    assert_eq!(labels, ["Cancel", "Remove"]);
    assert!(!buttons[0].is_cancel(), "a gpui Cancel button gets Escape instead of Return");
    // Kept by the owner's choice (2026-12-23): with Full Keyboard Access
    // on, the alert's first focus is the last button that isn't
    // cancel-type, Remove, so Space removes. Said here, not fixed.
    let focus = buttons.iter().enumerate().rev().find(|(_, b)| !b.is_cancel()).map(|(i, _)| i).filter(|&i| i > 0);
    assert_eq!(focus.map(|i| labels[i].as_str()), Some("Remove"));
    for keep in [labels[0].clone(), "Cancel".into()] {
        click(cx, "phone-remove-0");
        let (q, detail) = cx.pending_prompt().expect("asked first");
        assert!(q.contains("\u{201C}iPhone\u{201D}") && detail.contains("pair it again"), "{q} / {detail}");
        cx.simulate_prompt_answer(&keep);
        cx.run_until_parked();
        assert!(host.read_with(cx, |h, _| h.removed.is_empty()), "{keep} removed it");
    }
    click(cx, "phone-remove-0");
    cx.simulate_prompt_answer("Remove");
    cx.run_until_parked();
    assert_eq!(host.read_with(cx, |h, _| h.removed.clone()), ["dev-1"]);
}

#[gpui::test]
fn the_edit_menu_works_in_a_focused_text_field(cx: &mut TestAppContext) {
    use crate::editor::{Copy, Cut, Paste, SelectAll, Undo};
    let (host, cx) = open_on(cx, Settings::default(), Section::Sync);
    let field = host.read_with(cx, |h, _| h.state.port_field.clone());
    host.update_in(cx, |_, window, cx| window.focus(&field.focus_handle(cx), cx));
    let text = |cx: &mut VisualTestContext| field.read_with(cx, |f, _| f.text().to_string());
    // The menu's items send the editor's actions, to whatever has the focus.
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("48123".into()));
    cx.dispatch_action(Paste);
    assert_eq!(text(cx), "48123");
    cx.dispatch_action(SelectAll);
    cx.dispatch_action(Copy);
    assert_eq!(cx.read_from_clipboard().and_then(|c| c.text()).as_deref(), Some("48123"));
    cx.dispatch_action(Cut);
    assert_eq!(text(cx), "");
    cx.dispatch_action(Undo);
    assert_eq!(text(cx), "48123");
}

#[gpui::test]
fn the_editor_section_has_the_notes_look_and_the_settings_moved_from_general(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings::default(), Section::Appearance);
    for moved in ["setting-spelling", "setting-vim", "menu-width"] {
        assert!(cx.debug_bounds(moved).is_none(), "{moved} isn't in Look");
    }
    click(cx, "settings-section-Editor");
    for id in ["setting-spelling", "setting-vim"] {
        assert!(cx.debug_bounds(id).is_some(), "{id} is in Writing");
    }
    for (key, id) in [
        ("text-size", "text-size-larger"),
        ("font", "font-serif"),
        ("spacing", "spacing-relaxed"),
        ("width", "width-full"),
        ("code", "code-wrap"),
        ("width", "width-reading"),
        ("code", "code-scroll"),
    ] {
        pick(cx, key, id);
    }
    assert_eq!(
        applied(&host, cx),
        [
            Change::TextSize(TextSize::Larger),
            Change::BodyFont(BodyFont::Serif),
            Change::Spacing(Spacing::Relaxed),
            Change::FullWidth(true),
            Change::CodeWrap(true),
            Change::FullWidth(false),
            Change::CodeWrap(false),
        ]
    );
    let v = host.read_with(cx, |h, _| h.state.values.look);
    assert_eq!((v.size, v.font, v.spacing, v.code_wrap), (TextSize::Larger, BodyFont::Serif, Spacing::Relaxed, false));
}

#[gpui::test]
fn the_account_section_counts_the_usage_once_and_shows_dots_until_then(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings::default(), Section::Appearance);
    assert_eq!(host.read_with(cx, |h, _| h.counted), 0, "not counted before Account is shown");
    click(cx, "settings-section-Account");
    assert_eq!(host.read_with(cx, |h, _| h.counted), 1);
    assert!(cx.debug_bounds("usage-counting").is_some(), "… while counting");
    assert!(cx.debug_bounds("usage-notes").is_none());
    host.update(cx, |h, cx| {
        h.state.usage = UsageState::Counted(crate::account::Usage { notes: 1567, library_bytes: 48_600_000, pictures: 12, picture_bytes: 3_400_000 });
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("usage-counting").is_none());
    for id in ["usage-notes", "usage-library", "usage-pictures"] {
        assert!(cx.debug_bounds(id).is_some(), "{id}");
    }
    // Away and back: not counted again while the card is open.
    click(cx, "settings-section-About");
    click(cx, "settings-section-Account");
    assert_eq!(host.read_with(cx, |h, _| h.counted), 1);
    // Opened again later: counted afresh.
    cx.simulate_keystrokes("escape");
    host.update_in(cx, |h, window, cx| open_settings(h, Some(Section::Account), window, cx));
    cx.run_until_parked();
    assert_eq!(host.read_with(cx, |h, _| h.counted), 2);
}

#[gpui::test]
fn sign_in_is_shown_but_does_nothing_until_accounts_exist(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings::default(), Section::Account);
    assert!(cx.debug_bounds("account-status").is_some());
    assert!(cx.debug_bounds("account-plan").is_some());
    assert!(cx.debug_bounds("account-ai").is_some());
    click(cx, "sign-in");
    assert!(is_open(&host, cx), "the card stays open");
    assert!(applied(&host, cx).is_empty(), "nothing happens");
}

/// One look: Settings offers light, dark and the Mac's, no theme and no
/// accent, whatever is saved, and opening it writes nothing.
#[gpui::test]
fn appearance_offers_light_dark_and_the_macs_and_no_theme(cx: &mut TestAppContext) {
    for theme in Theme::ALL {
        let (host, cx) = open_on(cx, Settings { theme, accent: crate::theme::Accent::Teal, ..Settings::default() }, Section::Appearance);
        click(cx, "menu-appearance");
        for id in ["appearance-system", "appearance-light", "appearance-dark"] {
            assert!(cx.debug_bounds(id).is_some(), "{theme:?}: {id}");
        }
        for id in ["theme-paper", "theme-ink", "theme-studio", "theme-default", "setting-row-Accent"] {
            assert!(cx.debug_bounds(id).is_none(), "{theme:?}: {id}");
        }
        assert!(applied(&host, cx).is_empty(), "{theme:?}: nothing is written");
        for word in ["accent", "Theme"] {
            search(&host, cx, word);
            assert!(cx.debug_bounds(hit(Section::Appearance, word)).is_none(), "{word}");
        }
    }
}

/// Switching the theme moves nothing in Settings (the owner, 2026-12-30):
/// each theme's controls are as big as Paper's and in the same place.
#[gpui::test]
fn switching_the_theme_moves_nothing_in_settings(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings::default(), Section::Editor);
    let mut first = None;
    for t in Theme::ALL.into_iter().chain([Theme::Floating]) {
        crate::theme::set_theme(t);
        host.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        let at = ["menu-text-size", "menu-font", "menu-spacing", "setting-vim"].map(|id| cx.debug_bounds(id).unwrap_or_else(|| panic!("{t:?}: {id} is drawn")));
        assert_eq!(*first.get_or_insert(at), at, "{t:?}");
    }
    crate::theme::set_theme(Theme::Default);
}

#[gpui::test]
fn about_shows_the_apps_version(cx: &mut TestAppContext) {
    assert_eq!(super::version_text(), env!("CARGO_PKG_VERSION"));
    assert!(!super::version_text().is_empty());
    let (_host, cx) = open_on(cx, Settings::default(), Section::About);
    assert!(cx.debug_bounds("about-version").is_some(), "the version row is drawn");
}

#[gpui::test]
fn about_offers_a_newer_version_only_when_one_was_found(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings::default(), Section::About);
    assert!(cx.debug_bounds("about-update").is_none(), "nothing found, nothing offered");
    host.update(cx, |h, cx| {
        h.offer = Some(crate::update_check::Offer::Update {
            version: "0.2.0".into(),
            url: "https://example.org/a.dmg".into(),
            notes: "Faster sync.".into(),
        });
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("about-update").is_some());
    assert!(cx.debug_bounds("about-version").is_some());
}

#[test]
fn the_update_offer_says_what_to_do_without_alarm() {
    use crate::update_check::Offer;
    let (title, detail, url) = super::update_words(Offer::Unsupported { version: "0.5.0".into(), url: "https://example.org/a.dmg".into() });
    assert_eq!(title, "Update to version 0.5.0");
    assert_eq!(detail.as_deref(), Some("This version is no longer supported. Your notes are safe on this Mac."));
    assert_eq!(url, "https://example.org/a.dmg");
    let (title, detail, _) =
        super::update_words(Offer::Update { version: "0.2.0".into(), url: "https://example.org/a.dmg".into(), notes: String::new() });
    assert_eq!((title.as_str(), detail), ("Version 0.2.0 is available", None));
    // It opens the browser and asks nothing more: no "…".
    assert_eq!(super::DOWNLOAD, "Download");
}

/// What goes where is said on the page and behind its ⓘ, with Ollama too.
/// The two stored settings are one pop-up: whether it asks is stored
/// first, so that web search never comes on without asking by itself.
#[gpui::test]
fn web_search_says_what_goes_where(cx: &mut TestAppContext) {
    use super::{WEB_ABOUT, WEB_ABOUT_OTHERS, WEB_ASK_ABOUT};
    for text in [WEB_ABOUT, WEB_ABOUT_OTHERS] {
        for part in ["go to Anthropic", "words from your notes", "from this Mac", "your internet address"] {
            assert!(text.contains(part), "{part}: {text}");
        }
    }
    assert!([WEB_ABOUT, WEB_ABOUT_OTHERS].iter().all(|t| t.contains("with Claude Code only") && t.contains("Wikimedia")));
    assert!(WEB_ASK_ABOUT.contains("only if you click Search"));
    let (host, cx) = open_on(cx, Settings::default(), Section::Ai);
    pick(cx, "web", "web-ask");
    assert_eq!(applied(&host, cx), [Change::WebSearch(true)], "it asked already, by default");
    pick(cx, "web", "web-off");
    pick(cx, "web", "web-on");
    assert_eq!(applied(&host, cx)[1..], [Change::WebSearch(false), Change::WebAsk(false), Change::WebSearch(true)]);
}

/// OpenRouter chosen: how long it thinks is on the page itself, "Cheapest
/// host" under More.
#[gpui::test]
fn openrouters_thinking_and_cheapest_host_are_chosen_in_its_row(cx: &mut TestAppContext) {
    // The key is one per process: another test's coming or going would move
    // the rows under it between the press and the release.
    let _key = crate::openrouter::tests::fresh(None);
    let saved = Settings { provider: crate::app::Provider::OpenRouter, ..Settings::default() };
    let (host, cx) = open_on(cx, saved, Section::Ai);
    pick(cx, "openrouter-thinking", "openrouter-thinking-low");
    pick(cx, "openrouter-thinking", "openrouter-thinking-own");
    // (The key looked for says so to the app too, by its model's change.)
    let chosen: Vec<Change> = applied(&host, cx).into_iter().filter(|c| matches!(c, Change::OpenRouterThinking(_))).collect();
    assert_eq!(chosen, [Change::OpenRouterThinking("low".into()), Change::OpenRouterThinking(String::new())]);
    click(cx, "ai-more-link");
    click(cx, "openrouter-cheapest");
    assert_eq!(applied(&host, cx).last(), Some(&Change::OpenRouterCheapest(true)));
}
// ---- 2m: where Ollama's text goes ----

fn models(cloud: &[(&str, bool)]) -> OllamaTest {
    OllamaTest::Found(cloud.iter().map(|(n, c)| crate::settings::OllamaModel { name: n.to_string(), cloud: *c }).collect())
}

/// Only the cloud model is marked; choosing it says where the text goes,
/// choosing the other doesn't.
#[gpui::test]
fn a_cloud_model_is_marked_and_choosing_it_says_so(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings { provider: crate::app::Provider::Ollama, ..Settings::default() }, Section::Ai);
    host.update(cx, |h, cx| {
        h.state.ollama = models(&[("qwen3:8b", false), ("gpt-oss:120b-cloud", true)]);
        cx.notify();
    });
    cx.run_until_parked();
    click(cx, "menu-ollama-model");
    assert_eq!(crate::design::menu::hint_shown("ollama-model-0"), Some(None), "the local one isn't marked");
    assert_eq!(crate::design::menu::hint_shown("ollama-model-1"), Some(Some(crate::settings::OLLAMA_CLOUD.to_string())), "the cloud one is");
    click(cx, "ollama-model-0");
    assert_eq!(host.read_with(cx, |h, _| h.told_cloud), 0);
    pick(cx, "ollama-model", "ollama-model-1");
    assert_eq!(host.read_with(cx, |h, _| h.told_cloud), 1);
    assert_eq!(applied(&host, cx).last(), Some(&Change::OllamaModel("gpt-oss:120b-cloud".into())));
    // And the page says so from then on.
    host.read_with(cx, |h, _| assert!(super::ai_page::goes(crate::app::Provider::Ollama, &h.state).contains("Ollama\u{2019}s cloud")));
}

/// A stand-in for Ollama's `/api/show`: "switch" can stop thinking,
/// "always" can't, "never" doesn't think.
fn models_that_think() -> String {
    crate::ollama_room::tests::stand_in(|_, asked| {
        let can = ["completion", "thinking"];
        match asked["model"].as_str() {
            Some("switch") => serde_json::json!({ "capabilities": can, "model_info": { "x.context_length": 131_072 } }),
            Some("always") => serde_json::json!({ "capabilities": can, "thinking": { "values": ["low", "high"] } }),
            _ => serde_json::json!({ "capabilities": ["completion"], "model_info": { "x.context_length": 8_192 } }),
        }
    })
    .0
}

/// "Think before answering" is on, right under Model, and only there for
/// a model that can switch it; another model has its own answer.
#[gpui::test]
fn thinking_can_be_switched_only_where_the_model_can(cx: &mut TestAppContext) {
    use super::{SHORT_THINK, THINK_ABOUT};
    use crate::app::Provider;
    let saved = Settings { provider: Provider::Ollama, ollama_host: models_that_think(), ollama_model: "switch".into(), ..Settings::default() };
    let (host, cx) = open_on(cx, saved, Section::Ai);
    assert_eq!(rows_of(&host, cx, Section::Ai)[1..3], ["Model", "Think before answering"]);
    assert!(host.read_with(cx, |h, _| h.state.values.ollama_think), "on by default");
    assert_eq!(info_text(cx, "think"), THINK_ABOUT);
    assert!(THINK_ABOUT.starts_with(SHORT_THINK) && cx.debug_bounds("info-short-think").is_some());
    cx.simulate_keystrokes("escape");
    click(cx, "ollama-think");
    assert_eq!(applied(&host, cx), [Change::OllamaThink(false)]);
    // Opened again, as saved.
    host.update_in(cx, |h, window, cx| {
        super::close_settings(h, window, cx);
        open_settings(h, Some(Section::Ai), window, cx);
    });
    cx.run_until_parked();
    assert!(!host.read_with(cx, |h, _| h.state.values.ollama_think));
    search(&host, cx, "think before");
    assert!(cx.debug_bounds(hit(Section::Ai, "Think before answering")).is_some(), "the search finds it");
    host.update(cx, |h, cx| h.state.search_field.clone().update(cx, |f, cx| f.set_text("", cx)));
    let choose = |model: &str, cx: &mut VisualTestContext| {
        host.update_in(cx, |h, window, cx| _ = super::change(h, Change::OllamaModel(model.into()), window, cx));
        cx.run_until_parked();
    };
    choose("always", cx);
    assert!(cx.debug_bounds("ollama-always-thinks").is_some() && cx.debug_bounds("ollama-think").is_none(), "said, no switch");
    choose("never", cx);
    assert_eq!(rows_of(&host, cx, Section::Ai)[1..3], ["Model", "May change notes"]);
    choose("switch", cx);
    assert!(cx.debug_bounds("ollama-think").is_some());
    host.update_in(cx, |h, window, cx| _ = super::change(h, Change::Provider(Provider::Claude), window, cx));
    cx.run_until_parked();
    assert_eq!(rows_of(&host, cx, Section::Ai)[1..4], ["Model", "Thinking time", "May change notes"], "only one of the two");
}

/// "Room for long notes" is under More, beside Ollama's address, only
/// with Ollama chosen: Automatic until another is chosen, and no size that
/// the model can't use.
#[gpui::test]
fn the_room_for_long_notes_is_chosen_under_more(cx: &mut TestAppContext) {
    use crate::{app::Provider, settings::OllamaRoom};
    let saved = Settings { provider: Provider::Ollama, ollama_host: models_that_think(), ollama_model: "switch".into(), ..Settings::default() };
    let (host, cx) = open_on(cx, saved, Section::AiMore);
    assert_eq!(rows_of(&host, cx, Section::AiMore)[..3], ["Ollama address", "Room for long notes", "Ollama model"]);
    assert_eq!(host.read_with(cx, |h, _| h.state.values.ollama_room), OllamaRoom::Automatic);
    pick(cx, "ollama-room", "ollama-room-large");
    assert_eq!(applied(&host, cx), [Change::OllamaRoom(OllamaRoom::Large)]);
    let heavy = crate::ollama_room::heavy(OllamaRoom::Large, crate::ollama_room::memory());
    assert_eq!(cx.debug_bounds("ollama-room-heavy").is_some(), heavy, "said, not forbidden");
    search(&host, cx, "room long");
    assert!(cx.debug_bounds(hit(Section::AiMore, "Room for long notes")).is_some(), "the search finds it");
    host.update(cx, |h, cx| h.state.search_field.clone().update(cx, |f, cx| f.set_text("", cx)));
    // Another model, which reads no more than Small: it says so.
    host.update_in(cx, |h, window, cx| _ = super::change(h, Change::OllamaModel("never".into()), window, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("ollama-room-most").is_some());
    click(cx, "menu-ollama-room");
    assert!(cx.debug_bounds("ollama-room-small").is_some() && cx.debug_bounds("ollama-room-medium").is_none());
    click(cx, "ollama-room-auto");
    assert_eq!(applied(&host, cx).last(), Some(&Change::OllamaRoom(OllamaRoom::Automatic)));
    host.update_in(cx, |h, window, cx| _ = super::change(h, Change::Provider(Provider::Claude), window, cx));
    cx.run_until_parked();
    assert!(!rows_of(&host, cx, Section::AiMore).contains(&"Room for long notes".to_string()));
}

/// "On this Mac" only for the host itself.
#[test]
fn only_this_mac_is_on_this_mac() {
    use crate::settings_overlay::ollama_where;
    for h in ["http://localhost", "http://localhost:11434", "http://127.0.0.1", "http://127.0.0.1:11434", "http://[::1]", "http://[::1]:11434", "https://LOCALHOST:11434/"] {
        assert_eq!(ollama_where(h), "Ollama, on this Mac", "{h}");
    }
    for h in ["http://localhost.example.com", "http://127.0.0.1.example.com", "http://localhost@example.com", "http://localhost:x@example.com:11434", "http://10.0.0.2:11434", "http://studio.local:11434", "http://evil.com?@localhost", "http://evil.com#@localhost", "http://evil.com\\@localhost"] {
        assert_eq!(ollama_where(h), format!("Ollama, at {h}"), "{h}");
    }
}

/// The line about plain http shows for another computer only.
#[gpui::test]
fn plain_http_to_another_computer_is_said(cx: &mut TestAppContext) {
    for (saved, shown) in [("http://10.0.0.2:11434", true), ("https://ollama.example.com", false), ("http://127.0.0.1:11434", false), ("http://localhost.example.com", true)] {
        let (_, vcx) = open_on(cx, Settings { ollama_host: saved.into(), ..Settings::default() }, Section::AiMore);
        assert_eq!(vcx.debug_bounds("ollama-plain-http").is_some(), shown, "{saved}");
    }
}

/// 2o: About has the licences; the button opens the bundle's file. Not
/// built into a bundle (a test or `cargo run`): it says they aren't here.
#[gpui::test]
fn about_opens_the_licences(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings::default(), Section::About);
    assert!(cx.debug_bounds("about-licences").is_some());
    assert!(cx.debug_bounds("show-licences").is_none(), "no file, no button");
    assert!(cx.debug_bounds("licences-missing").is_some());
    assert!(!super::LICENCES_MISSING.contains("scripts/") && !super::LICENCES_MISSING.contains(".md"), "words for a person, not a developer");
    host.update(cx, |h, cx| {
        h.licences = Some("/Applications/Limaci.app/Contents/Resources/Licences.txt".into());
        cx.notify();
    });
    cx.run_until_parked();
    click(cx, "show-licences");
    assert_eq!(host.read_with(cx, |h, _| h.opened.clone()), [std::path::PathBuf::from("/Applications/Limaci.app/Contents/Resources/Licences.txt")]);
}

/// The file is looked for next to the app's binary, in its Resources.
#[test]
fn the_licences_are_in_the_bundle_s_resources() {
    let dir = std::env::temp_dir().join(format!("lsk-licences-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let exe = dir.join("Limaci.app/Contents/MacOS/learning-skills-app");
    std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
    assert_eq!(super::bundled_licences(&exe), None, "not there: none");
    let res = dir.join("Limaci.app/Contents/Resources");
    std::fs::create_dir_all(&res).unwrap();
    std::fs::write(res.join("Licences.txt"), "x").unwrap();
    assert_eq!(super::bundled_licences(&exe), Some(res.join("Licences.txt")));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A backup that failed: what happened and what to do; the raw error only
/// behind Copy Details (brand round 3).
#[gpui::test]
fn a_failed_backup_says_what_to_do_and_keeps_the_raw_error(cx: &mut TestAppContext) {
    let failed = super::Backup::failed("backup failed: No space left on device (os error 28)");
    let super::Backup::Failed { shown, .. } = &failed else { panic!("{failed:?}") };
    assert_eq!(shown, FULL);
    let (host, cx) = open_on(cx, Settings::default(), Section::About);
    host.update(cx, |h, cx| {
        h.state.backup = failed.clone();
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("backup-error").is_some());
    click(cx, "backup-copy-details");
    let copied = cx.read_from_clipboard().and_then(|c| c.text()).unwrap_or_default();
    assert!(copied.contains("os error 28"), "{copied}");
}

const FULL: &str = "Couldn\u{2019}t back up, so nothing was copied. Check there\u{2019}s room on the disk, then try again.";
const AGAIN: &str = "Couldn\u{2019}t back up, so nothing was copied. Try again in a moment.";

/// The disk's action only for a full disk, in either of the ways it's
/// said (SQLite's, the system's); any other failure (two backups in the
/// same second, no permission) says to try again in a moment.
#[test]
fn a_failed_backup_gives_the_disk_action_only_for_a_full_disk() {
    let shown = |e: &str| match super::Backup::failed(e) {
        super::Backup::Failed { shown, details } => {
            assert!(details.contains(e), "{details}");
            shown
        }
        other => panic!("{other:?}"),
    };
    assert_eq!(shown("backup failed: No space left on device (os error 28)"), FULL);
    assert_eq!(shown("backup failed: database or disk is full"), FULL);
    assert_eq!(shown("/x/library.db.backup-20261222-1530 exists already; nothing was changed"), AGAIN);
    assert_eq!(shown("backup failed: Permission denied (os error 13)"), AGAIN);
    // The copy's time limit (backup-copy-bounded.md).
    assert_eq!(
        shown(learning_skills_store::BACKUP_KEPT_CHANGING),
        "Couldn\u{2019}t back up, because the library kept changing. Try again when nothing is syncing."
    );
}

/// "Drag Blocks to Move Them" in Editor, on by default; its switch turns
/// it off (block-drag-switch.md).
#[gpui::test]
fn the_block_drag_switch_is_in_editor_and_on_by_default(cx: &mut TestAppContext) {
    assert!(Settings::default().block_drag, "on by default");
    let (host, cx) = open_on(cx, Settings::default(), Section::Editor);
    click(cx, "setting-block-drag");
    assert_eq!(applied(&host, cx), [Change::BlockDrag(false)]);
}

/// The Space keys moved to Settings › Shortcuts (keys-page-and-q.md):
/// Editor has no list of them now, with Vim keys on or off.
#[gpui::test]
fn the_space_keys_are_listed_in_shortcuts_not_editor(cx: &mut TestAppContext) {
    let (_host, cx) = open_on(cx, Settings { vim: true, ..Settings::default() }, Section::Editor);
    assert!(cx.debug_bounds("setting-vim").is_some());
    assert!(cx.debug_bounds("leader-keys").is_none(), "moved to Shortcuts");
    assert!(cx.debug_bounds("shortcuts-group-Vim leader").is_none());
}

#[gpui::test]
fn without_vim_keys_there_is_no_list(cx: &mut TestAppContext) {
    let (_host, cx) = open_on(cx, Settings::default(), Section::Editor);
    assert!(cx.debug_bounds("setting-vim").is_some());
    assert!(cx.debug_bounds("leader-keys").is_none());
}

/// The smallest window the app allows (`main.rs`: `DOC_MIN_W` × 480).
const SMALLEST: (f32, f32) = (crate::app::DOC_MIN_W, 480.);

/// The owner, on 1019: "adding scroll to the settings page". At the
/// smallest window, every page scrolls to its end with the wheel: the end
/// comes inside the card, the sections stay put, and a page taller than
/// the card has the app's scroll bar.
#[gpui::test]
fn every_page_reaches_its_end_at_the_smallest_window(cx: &mut TestAppContext) {
    let (host, cx) = host(cx, Settings::default(), SMALLEST.0, SMALLEST.1);
    host.update_in(cx, |h, window, cx| open_settings(h, Some(Section::Appearance), window, cx));
    cx.run_until_parked();
    let mut cut = Vec::new();
    for (i, sec) in SECTIONS.iter().enumerate() {
        host.update(cx, |h, cx| select(h, i, cx));
        cx.run_until_parked();
        let sections = cx.debug_bounds("settings-sections").or_else(|| cx.debug_bounds("settings-tabs"));
        let mut at_end = false;
        for _ in 0..80 {
            let card = cx.debug_bounds("settings-card").expect("Settings is open");
            if cx.debug_bounds("settings-end").is_some_and(|b| b.bottom() <= card.bottom() && b.top() >= card.top()) {
                at_end = true;
                break;
            }
            cx.simulate_event(gpui::ScrollEvent { position: card.center(), delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-200.))), ..Default::default() });
            cx.run_until_parked();
            cx.update(|window, _| window.refresh());
            cx.run_until_parked();
        }
        if !at_end {
            cut.push(sec.title());
        }
        let after = cx.debug_bounds("settings-sections").or_else(|| cx.debug_bounds("settings-tabs"));
        assert_eq!(sections.map(|b| b.origin), after.map(|b| b.origin), "{}: the sections stay put", sec.title());
    }
    assert!(cut.is_empty(), "the end can't be reached on: {cut:?}");
}

/// Page Down, End and Home scroll the page when it has the keys; another
/// page starts at its top.
#[gpui::test]
fn the_keys_scroll_the_page(cx: &mut TestAppContext) {
    let (host, cx) = host(cx, Settings::default(), SMALLEST.0, SMALLEST.1);
    host.update_in(cx, |h, window, cx| open_settings(h, Some(Section::AiMore), window, cx));
    cx.run_until_parked();
    host.update_in(cx, |h, window, cx| window.focus(&h.settings().focus, cx));
    cx.run_until_parked();
    let top = |host: &Entity<Host>, cx: &mut VisualTestContext| host.read_with(cx, |h, _| -f32::from(h.settings().scroll.offset().y));
    let max = host.read_with(cx, |h, _| f32::from(h.settings().scroll.max_offset().y));
    assert!(max > 100., "More AI settings is taller than the smallest card ({max})");
    cx.simulate_keystrokes("pagedown");
    cx.run_until_parked();
    let one = top(&host, cx);
    assert!(one > 100. && one < max + 1., "Page Down: a page ({one})");
    cx.simulate_keystrokes("end");
    cx.run_until_parked();
    assert!((top(&host, cx) - max).abs() < 1., "End: the end");
    cx.simulate_keystrokes("home");
    cx.run_until_parked();
    assert_eq!(top(&host, cx), 0., "Home: the top");
    cx.simulate_keystrokes("end down");
    cx.run_until_parked();
    assert_eq!(top(&host, cx), 0., "the next page starts at its top");
}

// ---- Settings A, step 1: the layout (settings-page-a.md) ----

/// The rows a page draws (`row` and `block` labels), in order.
fn rows_of(host: &Entity<Host>, cx: &mut VisualTestContext, sec: Section) -> Vec<String> {
    let i = SECTIONS.iter().position(|&s| s == sec).unwrap();
    host.update(cx, |h, cx| super::select(h, i, cx));
    cx.run_until_parked();
    super::SHOWN.with(|s| s.borrow_mut().clear());
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    super::SHOWN.with(|s| s.borrow().clone())
}

/// Every setting there was before 2026-12-30 is on a page, by its name
/// now, in this order; only the theme cards went.
#[gpui::test]
fn every_page_shows_its_settings(cx: &mut TestAppContext) {
    // The app's keys, as it runs: More names push-to-talk's.
    cx.update(|cx| cx.bind_keys(crate::app::workspace_keys(cx)));
    let (host, cx) = open_on(cx, Settings::default(), Section::Appearance);
    let mut more = vec![
        "Exact model name",
        "Ollama address",
        "Ollama model",
        "Hold \u{2325}Space to",
        "Spoken quiz",
        "Speech language",
        "Speech recognition",
    ];
    more.extend(crate::ai_tools::all().iter().map(|t| t.title));
    // Claude Code is the assistant from the start; the others aren't here.
    let setup: Vec<&str> = crate::assistants::rows(Default::default()).iter().filter(|r| r.provider != crate::app::Provider::Claude).map(|r| r.name).collect();
    assert!(setup.contains(&crate::local_ai::ANY_NAME) && setup.len() == 3, "{setup:?}");
    let want: [(Section, &[&str]); 13] = [
        (Section::Appearance, &["Mode", "Colours", "Layout", "Fade menus and popovers", "Smooth glide ends"]),
        (
            Section::Editor,
            &["Text size", "Font", "Line spacing", "Width", "Long code lines", "Check spelling", "Vim keys", "Drag blocks to move them"],
        ),
        (
            Section::Ai,
            &["Assistant", "Model", "Thinking time", "May change notes", "Send what I say", "Search the web", "Use from my iPhone", "Set up another AI\u{2026}", "More AI settings", "What the AI is told"],
        ),
        (Section::AiMore, &more),
        (Section::AiSetup, &setup),
        (Section::AiTold, &["What the AI is told"]),
        (Section::Shortcuts, &["All shortcuts"]),
        (Section::Sync, &["Sync with iPhone", "This Mac is called", "Port", "Paired iPhones"]),
        (Section::Privacy, &["Load pictures from the web", "Dictation on this Mac only", "What goes where"]),
        (
            Section::PrivacyWhere,
            &["The AI\u{2019}s Undo list", "OpenRouter", "Web search", "Picture searches", "YouTube", "Interactive pages", "Claude Code", "Copying", "Time Machine", "Backups"],
        ),
        (Section::Account, &["Not signed in", "Plan", "Usage", "AI", "Account"]),
        (
            Section::Help,
            &[
                "Have a talk",
                "Say one thing",
                "Hold \u{2325}Space and say only these words",
                "Or ask in your own words, spoken or typed",
                "New note",
                "Search",
                "Go to the AI",
                "Start or stop a recording",
                "Stop the AI",
                "All shortcuts",
            ],
        ),
        (Section::About, &["Library", "Back up now", "Version", "Licences"]),
    ];
    assert_eq!(want.iter().map(|w| w.0).collect::<Vec<_>>(), SECTIONS, "every page");
    for (sec, rows) in want {
        assert_eq!(rows_of(&host, cx, sec), rows.to_vec(), "{}", sec.title());
    }
}

/// OpenRouter and the other AI app have rows of their own on the AI page.
#[gpui::test]
fn the_ai_pages_rows_follow_the_assistant(cx: &mut TestAppContext) {
    use crate::app::Provider;
    let _key = crate::openrouter::tests::fresh(None);
    let rows: [(Provider, &[&str]); 3] = [
        (Provider::OpenRouter, &["OpenRouter key", "Model", "Thinking time", "Highest price per question"]),
        (Provider::Local, &["Address", "Model"]),
        (Provider::Ollama, &["Model"]),
    ];
    for (provider, own) in rows {
        let (host, cx) = open_on(cx, Settings { provider, ..Settings::default() }, Section::Ai);
        let shown = rows_of(&host, cx, Section::Ai);
        assert_eq!(shown[1..=own.len()], own.iter().map(|r| r.to_string()).collect::<Vec<_>>(), "{provider:?}");
        assert_eq!(shown[own.len() + 1], "May change notes");
    }
}

/// At the card's smallest size, light and dark, no row is wider than the
/// page.
#[gpui::test]
fn the_groups_fit_the_page_at_the_smallest_size(cx: &mut TestAppContext) {
    for appearance in [Appearance::Light, Appearance::Dark] {
        let (host, cx) = host(cx, Settings { appearance, ..Settings::default() }, SMALLEST.0, SMALLEST.1);
        host.update_in(cx, |h, window, cx| open_settings(h, Some(Section::Appearance), window, cx));
        cx.run_until_parked();
        let mut clipped = Vec::new();
        for (i, sec) in SECTIONS.iter().enumerate() {
            if *sec == Section::Shortcuts {
                continue;
            }
            host.update(cx, |h, cx| select(h, i, cx));
            cx.run_until_parked();
            let pane = cx.debug_bounds("settings-pane").expect("the page");
            assert!(cx.debug_bounds("settings-group-0").is_some(), "{}: its rows are in a group", sec.title());
            for n in 0..8 {
                let sel: &'static str = format!("settings-group-{n}").leak();
                if let Some(b) = cx.debug_bounds(sel)
                    && (b.left() < pane.left() || b.right() > pane.right() + px(0.5))
                {
                    clipped.push(format!("{} group {n}", sec.title()));
                }
            }
        }
        assert!(clipped.is_empty(), "{appearance:?}: cut at the sides: {clipped:?}");
    }
}

// ---- Settings A, step 2: search across settings (settings-page-a.md) ----

/// The frame a clicked match asks for, delivered as the Mac would (the
/// test platform has no frame loop): one must have been asked for.
fn next_frame(cx: &mut VisualTestContext) {
    let asked = cx.update(|window, cx| window.simulate_next_frame(cx));
    assert!(asked > 0, "the page asked for the frame that scrolls it");
    cx.run_until_parked();
}

/// Types `text` into the search on top of the sections.
fn search(host: &Entity<Host>, cx: &mut VisualTestContext, text: &str) {
    let field = host.read_with(cx, |h, _| h.state.search_field.clone());
    cx.update(|window, cx| {
        let f = field.read(cx).focus_handle(cx);
        window.focus(&f, cx);
    });
    cx.simulate_input(text);
    cx.run_until_parked();
}

fn hit(section: Section, label: &str) -> &'static str {
    format!("settings-hit-{}-{label}", section.title()).leak()
}

fn shown_section(host: &Entity<Host>, cx: &mut VisualTestContext) -> Section {
    host.read_with(cx, |h, _| SECTIONS[h.state.section])
}

/// Row `label` is drawn inside the page, not past its edges.
fn row_in_view(cx: &mut VisualTestContext, label: &str) -> bool {
    let pane = cx.debug_bounds("settings-pane").expect("the page");
    let sel: &'static str = format!("setting-row-{label}").leak();
    cx.debug_bounds(sel).is_some_and(|b| b.top() >= pane.top() - px(0.5) && b.bottom() <= pane.bottom() + px(0.5))
}

/// Every word must be somewhere in the setting's name, its explanation
/// or its section's name, any case; the words are marked where they are.
#[test]
fn every_word_is_found_in_a_name_an_explanation_or_a_section() {
    let e = |section, label: &str, about: Option<&str>| super::Entry { section, label: label.into(), about: about.map(Into::into) };
    let all = [
        e(Section::Privacy, "Speech language", Some("The language you speak to the mic in.")),
        e(Section::Editor, "Vim keys", None),
        e(Section::AiMore, "Spoken quiz", Some("Asks you out loud.")),
    ];
    let labels = |q: &str| super::find(&all, q).iter().map(|h| all[h.entry].label.clone()).collect::<Vec<_>>();
    assert_eq!(labels("speech"), ["Speech language"]);
    assert_eq!(labels("SPEECH privacy"), ["Speech language"], "a section's name counts");
    assert_eq!(labels("mic"), ["Speech language"], "an explanation counts");
    assert_eq!(labels("ai loud"), ["Spoken quiz"], "AI's pages are AI's");
    assert!(labels("speech vim").is_empty(), "every word, not any");
    assert!(labels("  ").is_empty(), "nothing typed finds nothing");
    let found = super::find(&all, "lang speech");
    assert_eq!(found[0].label_marks, [0..6, 7..11], "both words marked in the name");
}

/// "speech" lists Speech language under its section, a click opens that
/// page with the row in view, and an empty search shows the sections
/// again.
#[gpui::test]
fn speech_finds_speech_language_and_a_click_opens_it(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings::default(), Section::Appearance);
    assert!(cx.debug_bounds("settings-search").is_some(), "the search on top of the sections");
    search(&host, cx, "speech");
    assert!(cx.debug_bounds("settings-sections").is_none(), "the matches instead of the sections");
    assert!(cx.debug_bounds("settings-results-More AI settings").is_some(), "grouped by section");
    click(cx, hit(Section::AiMore, "Speech language"));
    assert_eq!(shown_section(&host, cx), Section::AiMore);
    next_frame(cx);
    assert!(row_in_view(cx, "Speech language"));
    cx.simulate_keystrokes("cmd-a backspace");
    cx.run_until_parked();
    assert!(cx.debug_bounds("settings-sections").is_some(), "the sections again");
    assert!(cx.debug_bounds("settings-results").is_none());
}

/// A row far down its page is scrolled to.
#[gpui::test]
fn a_match_far_down_its_page_is_scrolled_into_view(cx: &mut TestAppContext) {
    let (host, cx) = host(cx, Settings::default(), 1000., 420.);
    host.update_in(cx, |h, window, cx| open_settings(h, Some(Section::Appearance), window, cx));
    cx.run_until_parked();
    search(&host, cx, "quiz");
    click(cx, hit(Section::AiMore, "Spoken quiz"));
    assert_eq!(shown_section(&host, cx), Section::AiMore);
    next_frame(cx);
    assert!(row_in_view(cx, "Spoken quiz"));
}

/// "key" finds Vim keys, and the Shortcuts page's own matches: a click
/// there opens Shortcuts searching for the same words.
#[gpui::test]
fn key_finds_vim_keys_and_links_into_shortcuts(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings::default(), Section::Appearance);
    search(&host, cx, "key");
    assert!(cx.debug_bounds(hit(Section::Editor, "Vim keys")).is_some());
    click(cx, "settings-hit-shortcuts");
    assert_eq!(shown_section(&host, cx), Section::Shortcuts);
    assert_eq!(host.read_with(cx, |h, cx| h.state.shortcuts_field.read(cx).text().to_string()), "key");
}

/// Nothing found says so.
#[gpui::test]
fn nothing_found_says_so(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings::default(), Section::Appearance);
    search(&host, cx, "zzqx");
    assert!(cx.debug_bounds("settings-results-none").is_some());
}

/// With OpenRouter chosen, "key" finds its key.
#[gpui::test]
fn key_finds_the_openrouter_key(cx: &mut TestAppContext) {
    // The key is one per process: no other test's meanwhile.
    let _key = crate::openrouter::tests::fresh(None);
    // Its model's name, on the Account page, is read from the library.
    let _dir = crate::persistence::TestDir::new("settings-search-openrouter");
    let saved = Settings { provider: crate::app::Provider::OpenRouter, ..Settings::default() };
    let (host, cx) = open_on(cx, saved, Section::Appearance);
    search(&host, cx, "key");
    assert!(cx.debug_bounds(hit(Section::Ai, "OpenRouter key")).is_some());
}

/// The list searched is made once for the settings as they are, not at
/// each frame (it draws every page), and again when a setting changes.
#[gpui::test]
fn the_search_list_is_made_once_per_change(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings::default(), Section::Appearance);
    search(&host, cx, "vim");
    let made = || super::INDEXED.with(|n| n.get());
    let once = made();
    assert!(once >= 1);
    for _ in 0..3 {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
    cx.simulate_input(" keys");
    cx.run_until_parked();
    assert_eq!(made(), once, "not again for frames or keys typed");
    host.update_in(cx, |h, window, cx| super::change(h, Change::Fades(true), window, cx));
    cx.run_until_parked();
    assert_eq!(made(), once + 1, "again once a setting changed");
}

// ---- Settings A, step 3: the keys (settings-page-a.md) ----

fn search_has_keys(host: &Entity<Host>, cx: &mut VisualTestContext) -> bool {
    let field = host.read_with(cx, |h, _| h.state.search_field.clone());
    cx.update(|window, cx| field.read(cx).focus_handle(cx).is_focused(window))
}

fn search_text(host: &Entity<Host>, cx: &mut VisualTestContext) -> String {
    host.read_with(cx, |h, cx| h.state.search_field.read(cx).text().to_string())
}

/// ⌘F puts the keys in the search, from the card or a field on a page.
#[gpui::test]
fn cmd_f_goes_to_the_search(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings::default(), Section::Appearance);
    assert!(!search_has_keys(&host, cx));
    cx.simulate_keystrokes("cmd-f");
    assert!(search_has_keys(&host, cx), "from the card");
    cx.simulate_input("vim");
    cx.run_until_parked();
    assert!(cx.debug_bounds("settings-results").is_some());
    // From a field on a page (Sync's port).
    host.update(cx, |h, cx| select(h, SECTIONS.iter().position(|s| *s == Section::Sync).unwrap(), cx));
    let port = host.read_with(cx, |h, _| h.state.port_field.clone());
    cx.update(|window, cx| {
        let f = port.read(cx).focus_handle(cx);
        window.focus(&f, cx);
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("cmd-f");
    assert!(search_has_keys(&host, cx), "from a field");
}

/// Esc clears the search first, and closes the card only when there's
/// nothing in it: from the search, and from the card.
#[gpui::test]
fn escape_clears_the_search_then_closes(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings::default(), Section::Appearance);
    search(&host, cx, "speech");
    cx.simulate_keystrokes("escape");
    assert!(is_open(&host, cx), "still open");
    assert_eq!(search_text(&host, cx), "", "cleared");
    assert!(cx.debug_bounds("settings-sections").is_some(), "the sections again");
    cx.simulate_keystrokes("escape");
    assert!(!is_open(&host, cx), "then closed");

    // With the keys on the card, not the search.
    host.update_in(cx, |h, window, cx| open_settings(h, Some(Section::Appearance), window, cx));
    cx.run_until_parked();
    search(&host, cx, "vim");
    let card = host.read_with(cx, |h, _| h.state.focus.clone());
    cx.update(|window, cx| window.focus(&card, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    assert!(is_open(&host, cx));
    assert_eq!(search_text(&host, cx), "");
    cx.simulate_keystrokes("escape");
    assert!(!is_open(&host, cx));
}

/// A match's scroll to a row that isn't drawn is dropped when another page
/// is chosen or the card closes, not kept for a row of that name later.
#[gpui::test]
fn a_scroll_to_a_row_not_drawn_is_dropped(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings::default(), Section::Appearance);
    let pending = || super::GO_TO.with(|g| g.borrow().is_some());
    host.update(cx, |h, cx| super::go_to(h, 0, "No such row".into(), cx));
    cx.run_until_parked();
    assert!(pending(), "not drawn, so still waiting");
    host.update(cx, |h, cx| select(h, 1, cx));
    assert!(!pending(), "another page");
    host.update(cx, |h, cx| super::go_to(h, 0, "No such row".into(), cx));
    host.update_in(cx, super::close_settings);
    assert!(!pending(), "closed");
}

// ---- Settings A, step 4: the short lines and ⓘ (settings-page-a.md) ----

/// The short lines that say where text goes, and the lines kept as they
/// were because they warn, each still hold the words that say it: a
/// reword that drops one fails here.
#[test]
fn the_short_lines_still_say_where_text_goes() {
    use super::*;
    let pinned: &[(&str, &[&str])] = &[
        (SHORT_WEB, &["Anthropic", "Wikimedia", "words from your notes", "this Mac"]),
        (SHORT_WEB_OTHERS, &["Claude Code only", "Wikimedia", "words from your notes"]),
        (SHORT_IPHONE, &["Your iPhone", "this Mac", "notes", "locks", "5 minutes"]),
        (LOCAL_ABOUT, &["this program", "can\u{2019}t see"]),
        (PICTURES_ABOUT, &["your IP address"]),
        (DICTATION_ABOUT, &["Apple"]),
        (crate::assistants::CLAUDE_TRAINING, &["training"]),
    ];
    for (line, words) in pinned {
        for w in *words {
            assert!(line.contains(w), "{w:?} is gone from {line:?}");
        }
    }
}

#[test]
fn openrouters_short_lines_still_say_where_text_goes() {
    use super::openrouter_settings::{BILLED, KEY_ABOUT, SHORT_KEY, SHORT_WORKS};
    use crate::openrouter::LIMIT_ABOUT;
    for (line, words) in [(SHORT_WORKS, &["locked note", "keep nothing"][..]), (KEY_ABOUT, &["Keychain", "never syncs"][..]), (SHORT_KEY, &["Keychain"][..]), (BILLED, &["bills you"][..]), (LIMIT_ABOUT, &["last step", "over"][..])] {
        for w in words {
            assert!(line.contains(w), "{w:?} is gone from {line:?}");
        }
    }
}

/// Opens `key`'s ⓘ (scrolled to first) and gives the text it shows.
fn info_text(cx: &mut VisualTestContext, key: &str) -> String {
    let button: &'static str = format!("info-{key}").leak();
    click(cx, button);
    let pop: &'static str = format!("info-text-{key}").leak();
    assert!(cx.debug_bounds(pop).is_some(), "{key}'s ⓘ opens");
    super::INFO_SHOWN.with(|s| s.borrow().clone()).expect("its text")
}

/// A short line where it's needed to choose, and the whole text behind the
/// ⓘ, word for word.
#[gpui::test]
fn each_info_has_the_whole_text(cx: &mut TestAppContext) {
    use super::*;
    let shorts = |cx: &mut VisualTestContext| {
        super::SHORTS.with(|s| s.borrow_mut().clear());
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        super::SHORTS.with(|s| s.borrow().clone())
    };
    let (host, cx) = open_on(cx, Settings::default(), Section::Ai);
    host.update(cx, |h, _| h.phones = vec![super::Phone { id: "p".into(), name: "SYNC TEST phone".into(), last_seen: "today".into() }]);
    let got = shorts(cx);
    assert!(got.contains(&("web", SHORT_WEB)), "{got:?}");
    assert!(got.contains(&("iphone", SHORT_IPHONE)), "{got:?}");
    assert!(cx.debug_bounds("locks-note").is_some(), "where a lock doesn't hold is on the page");
    let web = format!("{WEB_ABOUT} When it asks first: {WEB_ASK_ABOUT}");
    for (key, text) in [("web", web.as_str()), ("iphone", IPHONE_ABOUT), ("claude-model", CLAUDE_MODEL_ABOUT)] {
        assert_eq!(info_text(cx, key), text);
        cx.simulate_keystrokes("escape");
    }

    let (_host, cx) = open_on(cx, Settings { provider: crate::app::Provider::Ollama, ..Settings::default() }, Section::Ai);
    assert!(shorts(cx).contains(&("web", SHORT_WEB_OTHERS)));
    assert!(info_text(cx, "web").starts_with(WEB_ABOUT_OTHERS));

    let (_host, cx) = open_on(cx, Settings::default(), Section::AiMore);
    assert_eq!(info_text(cx, "engine"), ENGINE_ABOUT);
    cx.simulate_keystrokes("escape");

    // Where the other AI app's text goes is said on the page.
    let (_host, cx) = open_on(cx, Settings { provider: crate::app::Provider::Local, ..Settings::default() }, Section::Ai);
    assert!(cx.debug_bounds("local-about").is_some());
}

/// Without a paired phone, the iPhone row keeps its one line ("Pair your
/// iPhone first"), with no ⓘ.
#[gpui::test]
fn the_iphone_row_without_a_phone_keeps_its_line(cx: &mut TestAppContext) {
    let (_host, cx) = open_on(cx, Settings::default(), Section::Ai);
    assert!(cx.debug_bounds("info-iphone").is_none());
    assert!(cx.debug_bounds("info-web").is_some());
}

/// The ⓘ is reached with Tab, opened with Return, and Esc closes it
/// before anything else.
#[gpui::test]
fn the_info_is_reached_and_opened_by_keys(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings::default(), Section::Ai);
    for _ in 0..20 {
        if has_keys(&host, cx, "info-web") {
            break;
        }
        cx.simulate_keystrokes("tab");
    }
    assert!(has_keys(&host, cx, "info-web"), "Tab to it");
    cx.simulate_keystrokes("tab");
    assert!(has_keys(&host, cx, "menu-web"), "and its row's pop-up next");
    cx.simulate_keystrokes("shift-tab enter");
    assert!(cx.debug_bounds("info-text-web").is_some(), "Return opens it");
    cx.simulate_keystrokes("escape");
    assert!(cx.debug_bounds("info-text-web").is_none(), "Esc closes it");
    assert!(is_open(&host, cx), "and not the card");
    cx.simulate_keystrokes("space");
    assert!(cx.debug_bounds("info-text-web").is_some(), "Space opens it too");
}

/// A pop-up by the keys alone: Return opens it, ↓ and Return choose, the
/// keys are back on it; Esc closes only the menu.
#[gpui::test]
fn a_pop_up_works_by_the_keys(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings { look: crate::settings::Look { size: TextSize::Small, ..Default::default() }, ..Settings::default() }, Section::Editor);
    cx.simulate_keystrokes("tab tab");
    assert!(has_keys(&host, cx, "menu-text-size"), "the search, then the page's first control");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(menu_open(cx, "text-size"));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!menu_open(cx, "text-size") && is_open(&host, cx), "Esc: only the menu");
    assert!(has_keys(&host, cx, "menu-text-size"), "the keys are back");
    cx.simulate_keystrokes("space");
    cx.run_until_parked();
    cx.simulate_keystrokes("down down enter");
    cx.run_until_parked();
    assert!(!menu_open(cx, "text-size"));
    let got = applied(&host, cx);
    assert!(matches!(got[..], [Change::TextSize(t)] if t != TextSize::Small), "{got:?}");
}

/// A second press on an open pop-up closes it, and the next opens it again.
#[gpui::test]
fn a_press_on_an_open_pop_up_closes_it(cx: &mut TestAppContext) {
    let (_host, cx) = open_on(cx, Settings::default(), Section::Editor);
    for open in [true, false, true, false] {
        click(cx, "menu-font");
        assert_eq!(menu_open(cx, "font"), open);
    }
}

/// Tab stays in an open menu, and a control further down than the page
/// shows is scrolled to as Tab reaches it.
#[gpui::test]
fn tab_brings_its_control_into_view_and_leaves_no_menu_open(cx: &mut TestAppContext) {
    let (host, cx) = host(cx, Settings::default(), SMALLEST.0, SMALLEST.1);
    host.update_in(cx, |h, window, cx| open_settings(h, Some(Section::Editor), window, cx));
    cx.run_until_parked();
    for _ in 0..30 {
        if has_keys(&host, cx, "setting-block-drag") {
            break;
        }
        cx.simulate_keystrokes("tab");
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
    }
    assert!(has_keys(&host, cx, "setting-block-drag"));
    let (pane, b) = (cx.debug_bounds("settings-pane").unwrap(), cx.debug_bounds("setting-block-drag").unwrap());
    assert!(b.top() >= pane.top() && b.bottom() <= pane.bottom(), "{b:?} in {pane:?}");
    // Back to the search, on top of the page in a narrow window: the page
    // stays where it is.
    let search = host.read_with(cx, |h, _| h.state.search_field.clone());
    let at = host.read_with(cx, |h, _| h.state.scroll.offset().y);
    assert!(at < gpui::px(0.), "scrolled");
    cx.update(|window, cx| {
        search.focus_handle(cx).focus(window, cx);
        window.focus_next(cx);
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("shift-tab");
    cx.run_until_parked();
    assert!(cx.update(|window, cx| search.focus_handle(cx).is_focused(window)), "at the search");
    assert_eq!(host.read_with(cx, |h, _| h.state.scroll.offset().y), at);
    host.read_with(cx, |h, _| h.state.scroll.set_offset(gpui::Point::default()));
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    down_to(cx, "menu-code");
    click(cx, "menu-code");
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    assert!(menu_open(cx, "code") && !has_keys(&host, cx, "setting-spelling"), "the keys stay in the menu");
}

/// The address changed: the models found at the old one aren't offered,
/// and don't bring it back.
#[gpui::test]
fn another_address_asks_for_its_own_models(cx: &mut TestAppContext) {
    use crate::app::Provider;
    let saved = Settings { provider: Provider::Local, local_host: "http://127.0.0.1:9".into(), ..Settings::default() };
    let (host, vcx) = open_on(cx, saved, Section::Ai);
    host.update(vcx, |h, _| h.state.local = super::LocalTest::Found("http://127.0.0.1:1234".into(), vec!["old".into()]));
    click(vcx, "menu-local-model");
    assert!(vcx.debug_bounds("local-model-0").is_none(), "not the old address's");
    assert!(!host.read_with(vcx, |h, _| matches!(h.state.local, super::LocalTest::Found(..))), "asked again");
    // Taken away: the menu says what's missing, not that it's asking.
    vcx.simulate_keystrokes("escape");
    host.update(vcx, |h, cx| {
        h.state.local = super::LocalTest::Found("http://127.0.0.1:1234".into(), vec!["old".into()]);
        h.state.local_field.clone().update(cx, |f, cx| f.set_text("", cx));
    });
    vcx.run_until_parked();
    click(vcx, "menu-local-model");
    assert!(vcx.debug_bounds("local-no-address").is_some());

    let (host, cx) = open_on(cx, Settings { provider: Provider::Ollama, ..Settings::default() }, Section::Ai);
    host.update(cx, |h, _| h.state.ollama = models(&[("old", false)]));
    host.update_in(cx, |h, window, cx| {
        h.state.host_field.clone().update(cx, |f, cx| f.set_text("http://127.0.0.1:9", cx));
        super::commit(h, super::Field::OllamaHost, window, cx);
    });
    assert_eq!(host.read_with(cx, |h, _| h.state.ollama.clone()), OllamaTest::Idle);
    // Typed and not saved yet: the menu saves it, then asks there.
    host.update(cx, |h, cx| {
        h.state.ollama = models(&[("old", false)]);
        h.state.host_field.clone().update(cx, |f, cx| f.set_text("http://127.0.0.1:7", cx));
    });
    click(cx, "menu-ollama-model");
    assert_eq!(host.read_with(cx, |h, _| h.state.values.ollama_host.clone()), "http://127.0.0.1:7");
    assert!(cx.debug_bounds("ollama-model-0").is_none(), "not the old address's");
    assert!(!host.read_with(cx, |h, _| matches!(h.state.ollama, OllamaTest::Idle | OllamaTest::Found(_))), "asked there");
}

/// The corners the owner's notes ask for: 18 outside, 10 for the sheet.
#[test]
fn the_sheets_corners_follow_the_cards() {
    assert_eq!((super::CARD_R, super::SHEET_R), (18., 10.));
}

/// Every switch is reached with Tab and turned with Space.
#[gpui::test]
fn a_switch_works_by_the_keys(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings::default(), Section::Appearance);
    cx.simulate_keystrokes("tab tab tab tab tab");
    assert!(has_keys(&host, cx, "setting-fades"));
    cx.simulate_keystrokes("space");
    assert_eq!(applied(&host, cx), [Change::Fades(true)]);
    cx.simulate_keystrokes("enter");
    assert_eq!(applied(&host, cx), [Change::Fades(true), Change::Fades(false)]);
}

/// The words behind ⓘ are found by the search too.
#[gpui::test]
fn the_search_finds_words_behind_the_info(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings::default(), Section::Appearance);
    // In the whole line only: "It uses about 2 GB of memory".
    search(&host, cx, "2 GB");
    assert!(cx.debug_bounds(hit(Section::AiMore, "Speech recognition")).is_some());
}

/// Answers aren't spoken any more (the owner, 2026-12-30): neither the
/// setting's name nor its words find a row, and its group has the rest.
#[gpui::test]
fn the_search_doesnt_find_spoken_replies(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings::default(), Section::AiMore);
    assert!(cx.debug_bounds("setting-speak-replies").is_none() && cx.debug_bounds("info-speak").is_none());
    // `search` types after what's there.
    let search_only = |words: &str, cx: &mut VisualTestContext| {
        host.update(cx, |h, cx| h.state.search_field.clone().update(cx, |f, cx| f.set_text("", cx)));
        search(&host, cx, words);
        assert_eq!(search_text(&host, cx), words);
    };
    for words in ["speak replies", "spoken questions", "own voice", "answer out loud"] {
        search_only(words, cx);
        for s in SECTIONS {
            assert!(cx.debug_bounds(hit(s, "Speak replies to spoken questions")).is_none(), "{words}");
        }
    }
    search_only("spoken quiz", cx);
    assert!(cx.debug_bounds(hit(Section::AiMore, "Spoken quiz")).is_some(), "the quiz stays");
}

/// What settings and pages were called before 2026-12-30 still finds them,
/// on the page they're on now.
#[gpui::test]
fn the_search_finds_settings_by_their_old_names(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings::default(), Section::About);
    for (old, section, label) in [
        ("Appearance", Section::Appearance, "Mode"),
        ("Theme", Section::Appearance, "Mode"),
        ("colours", Section::Appearance, "Colours"),
        ("theme", Section::Appearance, "Colours"),
        ("paper", Section::Appearance, "Colours"),
        ("grey", Section::Appearance, "Colours"),
        ("warm", Section::Appearance, "Colours"),
        ("Motion", Section::Appearance, "Smooth glide ends"),
        ("Editor", Section::Editor, "Vim keys"),
        ("Sync", Section::Sync, "Port"),
        ("Default provider", Section::Ai, "Assistant"),
        ("AI on this Mac", Section::Ai, "Assistant"),
        ("AI on this Mac", Section::AiSetup, crate::local_ai::ANY_NAME),
        ("OpenRouter", Section::AiSetup, "OpenRouter"),
        ("Claude Code model", Section::Ai, "Model"),
        ("Claude Code model", Section::AiMore, "Exact model name"),
        ("Effort", Section::Ai, "Thinking time"),
        ("What the assistant may change", Section::Ai, "May change notes"),
        ("What it may do", Section::Ai, "May change notes"),
        ("Let the assistant search the web", Section::Ai, "Search the web"),
        ("Ask before each web search", Section::Ai, "Search the web"),
        ("Let my iPhone use this Mac\u{2019}s AI", Section::Ai, "Use from my iPhone"),
        ("Tools", Section::AiMore, crate::ai_tools::all()[0].title),
        ("Voice", Section::AiMore, "Speech language"),
        ("Ollama address", Section::AiMore, "Ollama address"),
        ("What goes where", Section::PrivacyWhere, "YouTube"),
    ] {
        search(&host, cx, old);
        assert!(cx.debug_bounds(hit(section, label)).is_some(), "{old:?} finds {label:?} on {section:?}");
        cx.simulate_keystrokes("escape");
    }
}

/// Return in the search opens the first match, on a page under More too.
#[gpui::test]
fn return_in_the_search_opens_the_first_match(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings::default(), Section::Appearance);
    search(&host, cx, "speech recognition");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(shown_section(&host, cx), Section::AiMore);
    next_frame(cx);
    assert!(row_in_view(cx, "Speech recognition"));
}

/// OpenRouter chosen: what's sent, the price limit and the Keychain are
/// said on the page itself, the whole texts behind ⓘ.
#[gpui::test]
fn openrouters_lines_are_on_the_page(cx: &mut TestAppContext) {
    use super::openrouter_settings::{KEY_ABOUT, SHORT_KEY, WORKS_ABOUT};
    // The key is one per process: another test's coming or going would move
    // the rows under it between the press and the release.
    let _key = crate::openrouter::tests::fresh(None);
    let saved = Settings { provider: crate::app::Provider::OpenRouter, ..Settings::default() };
    let (_host, cx) = open_on(cx, saved, Section::Ai);
    super::SHORTS.with(|s| s.borrow_mut().clear());
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let got = super::SHORTS.with(|s| s.borrow().clone());
    assert!(got.contains(&("openrouter-key", SHORT_KEY)), "{got:?}");
    for id in ["provider-openrouter-sent", "provider-openrouter-privacy", "openrouter-billed", "openrouter-limit"] {
        assert!(cx.debug_bounds(id).is_some(), "{id}");
    }
    assert_eq!(info_text(cx, "openrouter-key"), KEY_ABOUT);
    cx.simulate_keystrokes("escape");
    assert_eq!(info_text(cx, "openrouter-works"), WORKS_ABOUT);
}

// ---- who answers: the Assistant pop-up and the ones not set up yet ----

fn offered(cx: &mut VisualTestContext) -> Vec<&'static str> {
    click(cx, "menu-assistant");
    let there = ["provider-claude", "provider-ollama", "provider-local", "provider-openrouter", "provider-other"].into_iter().filter(|id| cx.debug_bounds(id).is_some()).collect();
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    there
}

/// The pop-up lists the assistants that are set up, each with where the
/// text goes, then "Set up another AI…"; the rest are on that page.
#[gpui::test]
fn the_assistant_menu_lists_the_ones_set_up(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings::default(), Section::Ai);
    assert_eq!(offered(cx), ["provider-claude", "provider-other"]);
    click(cx, "menu-assistant");
    assert!(cx.debug_bounds("provider-claude-detail").is_some(), "where its text goes");
    cx.simulate_keystrokes("escape");
    host.update(cx, |h, cx| {
        h.state.values.local_host = "http://127.0.0.1:1234".into();
        h.state.ollama = models(&[("qwen3:8b", false)]);
        h.state.openrouter_used = true;
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(offered(cx), ["provider-claude", "provider-ollama", "provider-local", "provider-openrouter", "provider-other"]);
    pick(cx, "assistant", "provider-other");
    assert_eq!(shown_section(&host, cx), Section::AiSetup);
    assert!(cx.debug_bounds("setup-none").is_some(), "all are set up");
}

/// Set up another AI: choosing one makes it the assistant and shows what
/// it needs on the AI page.
#[gpui::test]
fn an_ai_is_set_up_from_its_page(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings::default(), Section::AiSetup);
    assert!(cx.debug_bounds("setup-claude").is_none(), "in use already");
    for id in ["setup-ollama", "setup-openrouter"] {
        assert!(cx.debug_bounds(id).is_some(), "{id}");
    }
    click(cx, "setup-local");
    assert_eq!(applied(&host, cx), [Change::Provider(crate::app::Provider::Local)]);
    assert_eq!(shown_section(&host, cx), Section::Ai);
    assert!(cx.debug_bounds("local-ai").is_some(), "its address");
}

/// Where the text goes is true for how each is set: an Ollama elsewhere
/// isn't "on this Mac", nor is a cloud model.
#[gpui::test]
fn where_the_text_goes_is_true_for_ollama(cx: &mut TestAppContext) {
    use crate::app::Provider;
    for (host_at, model, words, not) in [
        ("", "qwen3:8b", "stays on this Mac", "cloud."),
        ("http://10.0.0.2:11434", "qwen3:8b", "the computer at its address", "stays"),
        ("", "gpt-oss:120b-cloud", "Ollama\u{2019}s cloud", "stays"),
    ] {
        let saved = Settings { provider: Provider::Ollama, ollama_host: host_at.into(), ollama_model: model.into(), ..Settings::default() };
        let (host, cx) = open_on(cx, saved, Section::Ai);
        let said = host.read_with(cx, |h, _| super::ai_page::goes(Provider::Ollama, &h.state));
        assert!(said.contains(words) && !said.contains(not), "{host_at} {model}: {said}");
    }
}

/// The assistant chosen, the rows under it follow.
#[gpui::test]
fn choosing_an_assistant_changes_its_rows(cx: &mut TestAppContext) {
    let saved = Settings { local_host: "http://127.0.0.1:1234".into(), ..Settings::default() };
    let (host, cx) = open_on(cx, saved, Section::Ai);
    assert!(cx.debug_bounds("provider-claude-privacy").is_some(), "Claude chosen: its privacy line");
    assert!(cx.debug_bounds("local-ai").is_none());
    pick(cx, "assistant", "provider-local");
    assert_eq!(applied(&host, cx), [Change::Provider(crate::app::Provider::Local)]);
    assert!(cx.debug_bounds("local-ai").is_some());
    assert!(cx.debug_bounds("provider-claude-privacy").is_none());
    click(cx, "ai-more-link");
    assert!(cx.debug_bounds("ollama-test").is_some(), "Ollama's address whichever is chosen (a chat can use it)");
}

// ---- Settings A, step 6: the OpenRouter key's Check (settings-page-a.md) ----
// A made-up key against a server on this Mac: never OpenRouter, never a
// real key.

mod key_check {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    const MADE_UP: &str = "sk-or-test-0000";

    /// A server answering one request with `status` and `body`, keeping
    /// its first line and its headers.
    fn stub(status: u16, body: &'static str) -> Arc<Mutex<Vec<String>>> {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/api/v1", l.local_addr().unwrap());
        let got = Arc::new(Mutex::new(Vec::new()));
        let g = got.clone();
        std::thread::spawn(move || {
            if let Some(Ok(mut c)) = l.incoming().next() {
                let mut r = BufReader::new(c.try_clone().unwrap());
                let mut asked = String::new();
                loop {
                    let mut line = String::new();
                    if r.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    asked += &line;
                }
                g.lock().unwrap().push(asked);
                let _ = write!(c, "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
            }
        });
        crate::openrouter::test_base::set(Some(base));
        got
    }

    fn opened(cx: &mut TestAppContext) -> (Entity<Host>, &mut VisualTestContext) {
        crate::openrouter::set_key(MADE_UP).unwrap();
        let saved = Settings { provider: crate::app::Provider::OpenRouter, ..Settings::default() };
        open_on(cx, saved, Section::Ai)
    }

    fn check_of(host: &Entity<Host>, cx: &mut VisualTestContext) -> super::super::openrouter_settings::KeyCheck {
        host.read_with(cx, |h, _| h.state.openrouter.check.clone())
    }

    /// No file in the test's folder holds the key.
    fn nowhere_on_disk(dir: &std::path::Path) {
        for e in walk(dir) {
            let bytes = std::fs::read(&e).unwrap_or_default();
            assert!(!String::from_utf8_lossy(&bytes).contains(MADE_UP), "the key is in {}", e.display());
        }
    }

    fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
        let mut out = Vec::new();
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() { out.extend(walk(&p)) } else { out.push(p) }
        }
        out
    }

    /// Check asks OpenRouter's free key endpoint once, and only it; then
    /// the row says "Key added ✓", with Remove, and never the key.
    #[gpui::test]
    fn check_asks_only_the_free_endpoint_and_says_added(cx: &mut TestAppContext) {
        let _one = crate::openrouter::tests::ONE_KEY.lock().unwrap_or_else(|e| e.into_inner());
        let dir = crate::persistence::TestDir::new("key-check-good");
        let got = stub(200, r#"{"data":{"label":"made up","usage":0}}"#);
        let (host, cx) = opened(cx);
        click(cx, "openrouter-key-check");
        cx.run_until_parked();
        assert_eq!(check_of(&host, cx), super::super::openrouter_settings::KeyCheck::Good);
        assert!(cx.debug_bounds("openrouter-key-checked").is_some(), "Key added ✓");
        assert!(cx.debug_bounds("openrouter-key-added").is_none(), "\u{2713} instead of the plain line");
        assert!(cx.debug_bounds("openrouter-key-remove").is_some());
        let asked = got.lock().unwrap().clone();
        assert_eq!(asked.len(), 1, "one call");
        assert!(asked[0].starts_with("GET /api/v1/key HTTP/1.1\r\n"), "{}", asked[0].lines().next().unwrap_or(""));
        assert!(asked[0].to_lowercase().contains(&format!("authorization: bearer {MADE_UP}")));
        nowhere_on_disk(&dir.0);
        crate::openrouter::test_base::set(None);
        crate::openrouter::forget_key();
    }

    /// A key OpenRouter refuses: the row says why, never with the key, and
    /// it can be checked again.
    #[gpui::test]
    fn a_refused_key_says_why(cx: &mut TestAppContext) {
        let _one = crate::openrouter::tests::ONE_KEY.lock().unwrap_or_else(|e| e.into_inner());
        let dir = crate::persistence::TestDir::new("key-check-refused");
        stub(401, r#"{"error":{"message":"No auth credentials found for sk-or-test-0000","code":401}}"#);
        let (host, cx) = opened(cx);
        click(cx, "openrouter-key-check");
        cx.run_until_parked();
        let super::super::openrouter_settings::KeyCheck::Failed(why) = check_of(&host, cx) else { panic!("{:?}", check_of(&host, cx)) };
        assert!(why.contains("didn\u{2019}t take this key"), "{why}");
        assert!(!why.contains(MADE_UP));
        assert!(cx.debug_bounds("openrouter-key-check-error").is_some());
        assert!(cx.debug_bounds("openrouter-key-check").is_some(), "Check again");
        nowhere_on_disk(&dir.0);
        crate::openrouter::test_base::set(None);
        crate::openrouter::forget_key();
    }

    /// Nothing answering: said so.
    #[gpui::test]
    fn no_answer_says_so(cx: &mut TestAppContext) {
        let _one = crate::openrouter::tests::ONE_KEY.lock().unwrap_or_else(|e| e.into_inner());
        let _dir = crate::persistence::TestDir::new("key-check-none");
        let port = crate::test_ports::refused_port();
        crate::openrouter::test_base::set(Some(format!("http://127.0.0.1:{port}/api/v1")));
        let (host, cx) = opened(cx);
        click(cx, "openrouter-key-check");
        cx.run_until_parked();
        let super::super::openrouter_settings::KeyCheck::Failed(why) = check_of(&host, cx) else { panic!("{:?}", check_of(&host, cx)) };
        assert!(why.contains("Couldn't reach OpenRouter"), "{why}");
        crate::openrouter::test_base::set(None);
        crate::openrouter::forget_key();
    }

    /// A server answering by the key asked with: `refused` gets 401 (after a
    /// while), any other 200. As many requests as come.
    fn stub_by_key(refused: &'static str) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        crate::openrouter::test_base::set(Some(format!("http://{}/api/v1", l.local_addr().unwrap())));
        std::thread::spawn(move || {
            for c in l.incoming() {
                let Ok(mut c) = c else { break };
                let mut r = BufReader::new(c.try_clone().unwrap());
                let mut asked = String::new();
                loop {
                    let mut line = String::new();
                    if r.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    asked += &line;
                }
                let (status, body) = if asked.contains(refused) {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    (401, "{}")
                } else {
                    (200, "{}")
                };
                let _ = write!(c, "HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
            }
        });
    }

    /// Check on one key, Remove, another key and Check before the first
    /// answer comes: only the second key's answer counts, whichever comes
    /// last.
    #[gpui::test(iterations = 20)]
    fn an_old_checks_answer_never_lands_on_a_new_key(cx: &mut TestAppContext) {
        use super::super::openrouter_settings::KeyCheck;
        let _one = crate::openrouter::tests::ONE_KEY.lock().unwrap_or_else(|e| e.into_inner());
        let _dir = crate::persistence::TestDir::new("key-check-race");
        stub_by_key("sk-or-test-1111");
        crate::openrouter::set_key("sk-or-test-1111").unwrap();
        let saved = Settings { provider: crate::app::Provider::OpenRouter, ..Settings::default() };
        let (host, cx) = open_on(cx, saved, Section::Ai);
        host.update(cx, |h, cx| {
            super::super::openrouter_settings::check(h, cx);
            // Remove, a new key, Check: before the first answer.
            crate::openrouter::forget_key();
            super::super::openrouter_settings::key_set(h);
            crate::openrouter::set_key(MADE_UP).unwrap();
            super::super::openrouter_settings::key_set(h);
            super::super::openrouter_settings::check(h, cx);
        });
        cx.run_until_parked();
        assert_eq!(check_of(&host, cx), KeyCheck::Good, "the new key's answer");
        crate::openrouter::test_base::set(None);
        crate::openrouter::forget_key();
    }

    /// No line of the key's row ever holds the key's last four characters:
    /// before Check, checked, refused (the owner's "shown only as Key added
    /// ✓", 2026-12-23).
    #[gpui::test]
    fn the_key_row_never_shows_the_keys_ending(cx: &mut TestAppContext) {
        use super::super::openrouter_settings::KEY_SAID;
        let _one = crate::openrouter::tests::ONE_KEY.lock().unwrap_or_else(|e| e.into_inner());
        let _dir = crate::persistence::TestDir::new("key-check-ending");
        let said = |cx: &mut VisualTestContext| {
            cx.update(|window, _| window.refresh());
            cx.run_until_parked();
            KEY_SAID.with(|k| std::mem::take(&mut *k.borrow_mut()))
        };
        let ok = |lines: &[String], state: &str| {
            assert!(!lines.is_empty(), "{state}: the row was drawn");
            for l in lines {
                assert!(!l.contains("7Q9Z"), "{state}: {l}");
            }
        };
        crate::openrouter::set_key("sk-or-test-7Q9Z").unwrap();
        let saved = Settings { provider: crate::app::Provider::OpenRouter, ..Settings::default() };
        let (_host, cx) = open_on(cx, saved, Section::Ai);
        let before = said(cx);
        ok(&before, "before Check");
        assert!(before.iter().any(|l| l == "Key added"), "{before:?}");
        stub(401, r#"{"error":{"message":"refused 7Q9Z"}}"#);
        click(cx, "openrouter-key-check");
        ok(&said(cx), "refused");
        stub(200, "{}");
        click(cx, "openrouter-key-check");
        let checked = said(cx);
        ok(&checked, "checked");
        assert!(checked.iter().any(|l| l == "Key added \u{2713}"), "{checked:?}");
        crate::openrouter::test_base::set(None);
        crate::openrouter::forget_key();
    }

    /// Settings on another assistant asks the Keychain nothing; choosing
    /// OpenRouter there reads the saved key.
    #[gpui::test]
    fn the_keychain_is_asked_only_once_openrouter_is_chosen(cx: &mut TestAppContext) {
        let key = crate::openrouter::tests::fresh(Some(MADE_UP));
        let _dir = crate::persistence::TestDir::new("key-chosen");
        let (_host, cx) = open_on(cx, Settings::default(), Section::Ai);
        assert_eq!(key.entry.0.asked(), Vec::<&str>::new());
        click(cx, "ai-setup-link");
        assert_eq!(key.entry.0.asked(), Vec::<&str>::new(), "nor for the list of the others");
        click(cx, "setup-openrouter");
        assert_eq!(key.entry.0.asked(), ["read"]);
        assert!(cx.debug_bounds("openrouter-key-added").is_some(), "the saved key is there");
    }

    /// Someone new: where to make a key and who bills; pasted, it's saved
    /// and out of the field; Remove deletes it.
    #[gpui::test]
    fn a_new_key_is_pasted_saved_and_removed(cx: &mut TestAppContext) {
        let key = crate::openrouter::tests::fresh(None);
        let dir = crate::persistence::TestDir::new("key-new");
        let saved = Settings { provider: crate::app::Provider::OpenRouter, ..Settings::default() };
        let (host, cx) = open_on(cx, saved, Section::Ai);
        assert!(cx.debug_bounds("openrouter-keys-link").is_some(), "where to make one");
        assert!(cx.debug_bounds("openrouter-billed").is_some(), "who bills");
        host.update_in(cx, |h, window, cx| {
            h.state.openrouter.key_field.clone().update(cx, |f, cx| f.set_text(MADE_UP, cx));
            super::super::commit_for_test(h, super::super::Field::OpenRouterKey, window, cx);
        });
        cx.run_until_parked();
        assert_eq!(key.entry.0.kept().as_deref(), Some(MADE_UP));
        assert!(cx.debug_bounds("openrouter-key-added").is_some());
        assert!(cx.debug_bounds("openrouter-billed").is_some(), "still said");
        assert_eq!(host.read_with(cx, |h, cx| h.state.openrouter.key_field.read(cx).text().to_string()), "");
        nowhere_on_disk(&dir.0);
        click(cx, "openrouter-key-remove");
        assert_eq!(key.entry.0.kept(), None);
        assert!(cx.debug_bounds("openrouter-keys-link").is_some());
    }

    /// The Keychain's refusals are said in the row, never with the key;
    /// Try Again asks once more.
    #[gpui::test]
    fn the_keychains_refusals_are_said(cx: &mut TestAppContext) {
        use super::super::openrouter_settings::KEY_SAID;
        let key = crate::openrouter::tests::fresh(Some(MADE_UP));
        let _dir = crate::persistence::TestDir::new("key-refused");
        let k = key.entry.0.clone();
        k.refuse(Some("the Keychain is locked"));
        let saved = Settings { provider: crate::app::Provider::OpenRouter, ..Settings::default() };
        let (host, cx) = open_on(cx, saved, Section::Ai);
        assert!(cx.debug_bounds("openrouter-keychain").is_some(), "the read refused");
        k.refuse(None);
        click(cx, "openrouter-key-again");
        assert!(cx.debug_bounds("openrouter-key-added").is_some());
        assert!(cx.debug_bounds("openrouter-keychain").is_none(), "all is well");
        k.refuse(Some("the Keychain is locked"));
        host.update_in(cx, |h, window, cx| {
            h.state.openrouter.key_field.clone().update(cx, |f, cx| f.set_text("sk-or-test-3333", cx));
            super::super::commit_for_test(h, super::super::Field::OpenRouterKey, window, cx);
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("openrouter-key-added").is_some(), "it works for this run");
        let said = KEY_SAID.with(|k| std::mem::take(&mut *k.borrow_mut()));
        assert!(said.iter().any(|l| l.contains("the Keychain is locked") && l.contains("until you quit")), "{said:?}");
        assert!(!said.iter().any(|l| l.contains("3333") || l.contains(MADE_UP)), "{said:?}");
        click(cx, "openrouter-key-remove");
        assert!(crate::openrouter::key().is_none());
        let said = KEY_SAID.with(|k| std::mem::take(&mut *k.borrow_mut()));
        assert!(said.iter().any(|l| l.contains("still in the Keychain")), "{said:?}");
        k.refuse(None);
        click(cx, "openrouter-key-remove");
        assert_eq!(k.kept(), None, "Remove again deletes it");
        assert!(cx.debug_bounds("openrouter-keychain").is_none());
    }

    /// Removed while it's checked: the answer doesn't bring "Key added ✓"
    /// back; a new key starts unchecked.
    #[gpui::test]
    fn remove_and_a_new_key_start_unchecked(cx: &mut TestAppContext) {
        let _one = crate::openrouter::tests::ONE_KEY.lock().unwrap_or_else(|e| e.into_inner());
        let _dir = crate::persistence::TestDir::new("key-check-remove");
        stub(200, r#"{"data":{}}"#);
        let (host, cx) = opened(cx);
        click(cx, "openrouter-key-check");
        cx.run_until_parked();
        click(cx, "openrouter-key-remove");
        assert_eq!(check_of(&host, cx), super::super::openrouter_settings::KeyCheck::NotYet);
        assert!(crate::openrouter::key().is_none());
        crate::openrouter::test_base::set(None);
    }
}

// ---- Settings A, step 7a: Speech language to AI › Voice ----

/// Speech language is under More AI settings now, not Privacy, and sets the same
/// stored value as before.
#[gpui::test]
fn speech_language_is_on_ai_voice(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings::default(), Section::Privacy);
    assert!(cx.debug_bounds("menu-speech-language").is_none(), "not on Privacy");
    host.update(cx, |h, cx| select(h, SECTIONS.iter().position(|s| *s == Section::AiMore).unwrap(), cx));
    cx.run_until_parked();
    pick(cx, "speech-language", "speech-language-nl");
    assert_eq!(applied(&host, cx), [Change::SpeechLanguage(crate::settings::SpeechLanguage::Nl)]);
    let saved = Settings::default().with(&Change::SpeechLanguage(crate::settings::SpeechLanguage::Nl));
    assert_eq!(saved.speech_language, crate::settings::SpeechLanguage::Nl);
}

/// The Mac's recognition or Whisper, under More AI settings. Without its
/// files Whisper is there but can't be chosen, with how to get them; once
/// they're there it can, without a restart.
#[gpui::test]
fn whisper_is_chosen_once_its_files_are_there(cx: &mut TestAppContext) {
    use crate::settings_overlay::ai_page::{WHISPER_DETECTOR_URL, WHISPER_MODEL_URL};
    use crate::settings::SpeechEngine;
    use learning_skills_speech::{WHISPER_DETECTOR, WHISPER_MODELS};
    let _dir = crate::persistence::TestDir::new("settings-whisper");
    assert_eq!(Settings::default().speech_engine, SpeechEngine::Mac);
    let (host, cx) = open_on(cx, Settings::default(), Section::AiMore);
    let folder = crate::settings::whisper_folder();
    let short = |cx: &mut VisualTestContext| {
        super::SHORTS.with(|s| s.borrow_mut().clear());
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        super::SHORTS.with(|s| s.borrow().iter().find(|(k, _)| *k == "engine").map(|s| s.1))
    };
    assert_eq!(short(cx), Some(crate::settings_overlay::NO_WHISPER));
    pick(cx, "speech-engine", "speech-engine-whisper");
    assert!(applied(&host, cx).is_empty(), "not without its files");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();

    // How to get them: shown, and put away again.
    assert!(cx.debug_bounds("whisper-steps").is_none());
    click(cx, "whisper-how");
    assert!(cx.debug_bounds("whisper-steps").is_some());
    for (id, url, file) in [("whisper-model-link", WHISPER_MODEL_URL, &WHISPER_MODELS[0]), ("whisper-detector-link", WHISPER_DETECTOR_URL, &WHISPER_DETECTOR)] {
        click(cx, id);
        assert_eq!(cx.opened_url().as_deref(), Some(url));
        assert!(url.ends_with(&format!("/{}", file.name)), "the name it's looked for by");
    }
    assert!(!folder.exists());
    click(cx, "whisper-folder");
    assert!(folder.is_dir(), "made");
    assert_eq!(host.read_with(cx, |h, _| h.opened.clone()), [folder.clone()]);
    click(cx, "whisper-how");
    assert!(cx.debug_bounds("whisper-steps").is_none());

    assert!(cx.debug_bounds("whisper-others").is_none());
    std::fs::write(folder.join("ggml-large-v3-turbo.bin.txt"), b"").unwrap();
    assert_eq!(short(cx), Some(crate::settings_overlay::NO_WHISPER));
    assert!(cx.debug_bounds("whisper-others").is_some(), "one it can't use");
    crate::mic::tests::put_whisper();
    std::fs::write(folder.join(WHISPER_DETECTOR.name), b"lmgg half").unwrap();
    assert_eq!(short(cx), Some(crate::settings_overlay::WHISPER_BROKEN));
    assert!(cx.debug_bounds("whisper-broken").is_some(), "which one");
    crate::mic::tests::put_whisper();
    assert_eq!(short(cx), Some(crate::settings_overlay::SHORT_ENGINE));
    assert!(cx.debug_bounds("whisper-how").is_none() && cx.debug_bounds("whisper-folder").is_none());
    pick(cx, "speech-engine", "speech-engine-whisper");
    assert_eq!(applied(&host, cx), [Change::SpeechEngine(SpeechEngine::Whisper)]);
    assert_eq!(Settings::default().with(&Change::SpeechEngine(SpeechEngine::Whisper)).speech_engine, SpeechEngine::Whisper);

    // Chosen, then gone: it says what's used now, and the way back is open.
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(short(cx), Some(crate::settings_overlay::WHISPER_GONE));
    pick(cx, "speech-engine", "speech-engine-mac");
    assert_eq!(applied(&host, cx).last(), Some(&Change::SpeechEngine(SpeechEngine::Mac)));
}

// ---- Settings A, step 7c: Back up now to the top of About ----

/// About opens with where the library is (Show in Finder) and Back up now;
/// then Limaci's own rows.
#[gpui::test]
fn about_starts_with_the_library_and_back_up_now(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings::default(), Section::Appearance);
    assert_eq!(rows_of(&host, cx, Section::About), ["Library", "Back up now", "Version", "Licences"]);
    for sel in ["show-library", "back-up-button"] {
        assert!(cx.debug_bounds(sel).is_some(), "{sel}");
    }
}

/// Back up now's words are as they were before the move (step 7c).
#[gpui::test]
fn back_up_nows_words_are_kept(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings::default(), Section::About);
    let mut said = |b: super::Backup| {
        host.update(cx, |h, cx| {
            h.state.backup = b;
            cx.notify();
        });
        super::BACKUP_SAID.with(|s| s.borrow_mut().clear());
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        super::BACKUP_SAID.with(|s| std::mem::take(&mut *s.borrow_mut()))
    };
    assert_eq!(said(super::Backup::Running), ["Backing up\u{2026}"]);
    assert_eq!(said(super::Backup::Done("library 2026-12-24 10.00.db".into())), ["Saved as library 2026-12-24 10.00.db"]);
    assert_eq!(said(super::Backup::failed("os error 28")), [FULL, "Copy Details"]);
    assert_eq!(said(super::Backup::failed("disk I/O error")), ["Couldn\u{2019}t back up, so nothing was copied. Try again in a moment.", "Copy Details"]);
}

// ---- scroll-views-settle (steps 2–3): the glide's end on Settings' page ----

mod glide_end {
    use super::*;
    use crate::design::pace::tests::tail::Frame;
    use crate::design::paced_scroll::tests::{assert_even, assert_raw, replay};

    /// Settings on Shortcuts, its longest page, from the top; his glide
    /// over the page.
    fn glide<'a>(cx: &'a mut TestAppContext, hz: f32, paced: bool, each: &mut dyn FnMut(&Entity<Host>, &mut VisualTestContext, f32)) -> (Entity<Host>, Vec<Frame>, &'a mut VisualTestContext) {
        let (host, cx) = host(cx, Settings::default(), 1100., 700.);
        host.update_in(cx, |h, window, cx| open_settings(h, Some(Section::Shortcuts), window, cx));
        cx.run_until_parked();
        let at = cx.debug_bounds("settings-pane").expect("the page").center();
        let h2 = host.clone();
        let top = move |cx: &mut VisualTestContext| h2.read_with(cx, |h, _| -f32::from(h.state.scroll.offset().y));
        let h3 = host.clone();
        let frames = replay(cx, at, hz, paced, &top, &mut |cx, ms| each(&h3, cx, ms));
        (host, frames, cx)
    }

    /// 1. His glide on Settings ends as evenly as a note's, at 120 and
    /// 60 Hz, exactly where the wheel stopped.
    #[gpui::test]
    fn settings_glide_ends_evenly_120(cx: &mut TestAppContext) {
        let (_, frames, _) = glide(cx, 120., true, &mut |_, _, _| {});
        assert_even(&frames, 120., "Settings");
    }

    #[gpui::test]
    fn settings_glide_ends_evenly_60(cx: &mut TestAppContext) {
        let (_, frames, _) = glide(cx, 60., true, &mut |_, _, _| {});
        assert_even(&frames, 60., "Settings");
    }

    /// 2. "Smooth glide ends" off: where the wheel put the page, every
    /// frame, as today; and that path is uneven, so test 1 tells them apart.
    #[gpui::test]
    fn settings_with_the_switch_off_is_todays_path(cx: &mut TestAppContext) {
        let (_, frames, _) = glide(cx, 120., false, &mut |_, _, _| {});
        assert_raw(&frames, "Settings, off");
        assert!(crate::design::pace::tests::tail::uneven(&frames).0 > 5, "raw is uneven");
    }

    /// 4. Another page picked during the tail wins: the follower stops,
    /// and the new page stays where it opened.
    #[gpui::test]
    fn another_page_during_the_tail_stops_it(cx: &mut TestAppContext) {
        let editor = SECTIONS.iter().position(|s| *s == Section::Editor).unwrap();
        let mut picked = None;
        let (host, frames, cx) = glide(cx, 120., true, &mut |host, cx, ms| {
            // In the tail: past the fingers and the fast part.
            if picked.is_none() && ms >= 900. {
                host.update(cx, |h, cx| select(h, editor, cx));
                picked = Some(ms);
            }
        });
        let from = picked.expect("picked in the replay");
        let after: Vec<f32> = frames.iter().filter(|f| f.ms >= from).map(|f| f.top).collect();
        assert!(after.iter().all(|t| *t == 0.), "the new page stays at its top: {after:?}");
        assert!(!host.read_with(cx, |h, _| h.state.pace.running()), "the follower stopped");
    }

    /// ↓ to the next page while a glide has barely moved this one (too
    /// little for the follower to see it as a jump): the rest of the glide
    /// doesn't move the new page.
    #[gpui::test]
    fn a_step_to_the_next_page_stops_the_glide(cx: &mut TestAppContext) {
        use crate::design::pace::TEST_PHASES;
        let (host, cx) = host(cx, Settings::default(), 1100., 700.);
        host.update_in(cx, |h, window, cx| open_settings(h, Some(Section::Appearance), window, cx));
        cx.run_until_parked();
        let at = cx.debug_bounds("settings-pane").expect("the page").center();
        crate::design::pace::set_on(true);
        cx.simulate_mouse_move(at, None, Modifiers::none());
        let event = |cx: &mut VisualTestContext, dy: f32| {
            cx.executor().advance_clock(std::time::Duration::from_millis(8));
            TEST_PHASES.set(Some((0, 4)));
            cx.simulate_event(gpui::ScrollEvent { position: at, delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(dy))), modifiers: Modifiers::none(), ..Default::default() });
            TEST_PHASES.set(None);
        };
        let frame = |cx: &mut VisualTestContext| {
            cx.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.refresh();
            });
            cx.run_until_parked();
        };
        frame(cx);
        // The glide's first small step, not drawn yet: the page is still
        // at its top as ↓ comes.
        event(cx, -0.3);
        assert!(host.read_with(cx, |h, _| h.state.pace.running()), "the glide is the follower's");
        host.update(cx, |h, cx| super::super::step(h, 1, cx));
        frame(cx);
        for _ in 0..6 {
            event(cx, -2.);
            frame(cx);
        }
        crate::design::pace::set_on(false);
        assert_eq!(host.read_with(cx, |h, _| h.state.section), SECTIONS.iter().position(|s| *s == Section::Editor).unwrap());
        assert_eq!(host.read_with(cx, |h, _| -f32::from(h.state.scroll.offset().y)), 0., "the new page stays at its top");
    }
}

// ---- Settings A, step 7b: Smooth glide ends to Appearance ----

/// "Smooth glide ends" is on Look, now that it covers Settings and the AI
/// panel too (2b); not on Writing. It sets the same
/// stored switch as before.
#[gpui::test]
fn smooth_glide_ends_is_on_appearance(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings::default(), Section::Editor);
    assert!(cx.debug_bounds("setting-paced-scroll").is_none(), "not on Editor");
    host.update(cx, |h, cx| select(h, SECTIONS.iter().position(|s| *s == Section::Appearance).unwrap(), cx));
    cx.run_until_parked();
    let on = Settings::default().paced_scroll;
    click(cx, "setting-paced-scroll");
    assert_eq!(applied(&host, cx), [Change::PacedScroll(!on)]);
}

#[test]
fn a_long_phone_name_is_cut_in_the_question() {
    assert_eq!(super::shown_name("  iPhone  "), "iPhone");
    let long = "é".repeat(200);
    let cut = super::shown_name(&long);
    assert_eq!(cut.chars().count(), 60);
    assert!(cut.ends_with('\u{2026}'));
    assert_eq!(super::shown_name(&"a".repeat(60)), "a".repeat(60));
}

/// Settings › Privacy says what the AI's Undo list keeps and where it
/// never goes (ai-undo-survives-restart.md).
#[gpui::test]
fn privacy_says_what_the_ai_undo_list_keeps(cx: &mut TestAppContext) {
    let (_host, cx) = open_on(cx, Settings::default(), Section::PrivacyWhere);
    down_to(cx, "privacy-ai-undo");
    assert!(cx.debug_bounds("privacy-ai-undo").is_some());
}

/// Privacy › What goes where: each sentence is shown.
#[gpui::test]
fn privacy_says_what_goes_where(cx: &mut TestAppContext) {
    let (_host, cx) = open_on(cx, Settings::default(), Section::Privacy);
    click(cx, "privacy-where");
    for id in ["privacy-openrouter", "privacy-web", "privacy-pictures", "privacy-youtube", "privacy-pages", "privacy-claude", "privacy-copy", "privacy-time-machine", "privacy-backups"] {
        down_to(cx, id);
        assert!(cx.debug_bounds(id).is_some(), "{id} isn't shown");
    }
}

/// Claude Code's sentence is about this Mac's copy only: it mustn't read
/// as "nothing is kept anywhere".
#[test]
fn the_claude_code_sentence_is_about_this_macs_copy() {
    assert_eq!(super::GOES_WHERE_CLAUDE, "Claude Code on this Mac keeps no copy of the app\u{2019}s chats.");
}

/// The backups sentence takes its number from the store's `KEEP`.
#[test]
fn the_backups_sentence_says_how_many_are_kept() {
    let keep = learning_skills_store::backups::KEEP;
    assert_eq!(keep, 5);
    assert_eq!(super::goes_where_backups(), format!("The app keeps its last {keep} automatic backups. Backups you make yourself stay until you remove them."));
}

/// Settings › AI, Claude chosen: "What goes where" under its privacy line
/// opens Settings › Privacy. An assistant with no such line has no link.
#[gpui::test]
fn what_goes_where_on_the_ai_page_opens_privacy(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings::default(), Section::Ai);
    let (line, link) = (cx.debug_bounds("provider-claude-privacy").expect("Claude's line"), cx.debug_bounds("provider-what-goes-where").expect("the link"));
    assert!(link.top() >= line.bottom(), "under the line");
    click(cx, "provider-what-goes-where");
    assert_eq!(shown_section(&host, cx), Section::PrivacyWhere);
    down_to(cx, "privacy-web");
    assert!(cx.debug_bounds("privacy-web").is_some(), "the page is shown");
    host.update(cx, |h, cx| select(h, SECTIONS.iter().position(|s| *s == Section::Ai).unwrap(), cx));
    cx.run_until_parked();
    click(cx, "ai-setup-link");
    click(cx, "setup-local");
    assert!(cx.debug_bounds("provider-what-goes-where").is_none(), "no line, no link");
}

/// OpenRouter chosen: its sentence where Claude's line shows for Claude,
/// and the same link under it.
#[gpui::test]
fn openrouter_chosen_shows_its_sentence_and_the_link(cx: &mut TestAppContext) {
    // The key is one per process: no other test's meanwhile.
    let _key = crate::openrouter::tests::fresh(None);
    let saved = Settings::default().with(&Change::Provider(crate::app::Provider::OpenRouter));
    let (host, cx) = open_on(cx, saved, Section::Ai);
    assert!(cx.debug_bounds("provider-claude-privacy").is_none());
    let (line, link) = (cx.debug_bounds("provider-openrouter-privacy").expect("OpenRouter's sentence"), cx.debug_bounds("provider-what-goes-where").expect("the link"));
    assert!(link.top() >= line.bottom(), "under the sentence");
    click(cx, "provider-what-goes-where");
    assert_eq!(shown_section(&host, cx), Section::PrivacyWhere);
    down_to(cx, "privacy-openrouter");
    assert!(cx.debug_bounds("privacy-openrouter").is_some());
}

/// Claude Code's model and effort: a button or a typed name, saved; a bad
/// name says so and isn't. A button takes what was typed away, so closing
/// the card doesn't bring it back.
#[gpui::test]
fn claude_code_s_model_and_effort_are_chosen(cx: &mut TestAppContext) {
    let (host, cx) = open_on(cx, Settings::default(), Section::Ai);
    pick(cx, "claude-model", "claude-model-1");
    pick(cx, "claude-effort", "claude-effort-medium");
    assert_eq!(applied(&host, cx), [Change::ClaudeModel("haiku".into()), Change::ClaudeEffort("medium")]);
    let typed = |host: &Entity<Host>, cx: &mut VisualTestContext, t: &str| {
        host.update_in(cx, |h, window, cx| {
            h.state.claude_field.clone().update(cx, |f, cx| f.set_text(t, cx));
            super::commit(h, super::Field::ClaudeModel, window, cx);
        });
        cx.run_until_parked();
    };
    typed(&host, cx, "--tools Bash");
    assert!(host.read_with(cx, |h, _| h.state.errors.contains_key(&super::Field::ClaudeModel)));
    assert_eq!(host.read_with(cx, |h, _| h.saved.claude_model.clone()), "haiku", "not saved");
    typed(&host, cx, "claude-haiku-4-5");
    assert_eq!(host.read_with(cx, |h, _| h.saved.claude_model.clone()), "claude-haiku-4-5");
    pick(cx, "claude-model", "claude-model-3");
    host.update_in(cx, |h, window, cx| super::close_settings(h, window, cx));
    assert_eq!(host.read_with(cx, |h, _| h.saved.claude_model.clone()), "opus", "closing leaves the button's choice");
}

/// They're Claude Code's alone; the first choice is "Automatic".
#[gpui::test]
fn claude_s_model_and_effort_are_there_with_claude_code_only(cx: &mut TestAppContext) {
    let (_, vcx) = open_on(cx, Settings { provider: crate::app::Provider::Ollama, ..Settings::default() }, Section::Ai);
    assert!(vcx.debug_bounds("menu-claude-model").is_none() && vcx.debug_bounds("menu-claude-effort").is_none());
    let (host, cx) = open_on(cx, Settings { claude_model: "haiku".into(), ..Settings::default() }, Section::Ai);
    pick(cx, "claude-model", "claude-model-0");
    assert_eq!(applied(&host, cx), [Change::ClaudeModel(String::new())]);
    // "Other model…" goes to the field for an exact name.
    pick(cx, "claude-model", "claude-model-other");
    assert_eq!(shown_section(&host, cx), Section::AiMore);
    assert!(cx.debug_bounds("setting-row-Exact model name").is_some());
}

/// OpenRouter's models by name; a button's choice stays when the card
/// closes with the field empty, and a typed id is saved.
#[gpui::test]
fn openrouter_s_models_are_buttons_or_typed(cx: &mut TestAppContext) {
    let _no_key = crate::openrouter::tests::fresh(None);
    let (host, cx) = open_on(cx, Settings { provider: crate::app::Provider::OpenRouter, ..Settings::default() }, Section::Ai);
    pick(cx, "openrouter-model", "openrouter-model-1");
    assert_eq!(host.read_with(cx, |h, _| h.saved.openrouter_model.clone()), crate::openrouter::MODELS[1].0);
    host.update_in(cx, |h, window, cx| super::commit(h, super::Field::OpenRouterModel, window, cx));
    assert_eq!(host.read_with(cx, |h, _| h.saved.openrouter_model.clone()), crate::openrouter::MODELS[1].0, "the empty field changes nothing");
    host.update_in(cx, |h, window, cx| {
        h.state.openrouter.model_field.clone().update(cx, |f, cx| f.set_text("x/typed", cx));
        super::commit(h, super::Field::OpenRouterModel, window, cx);
    });
    assert_eq!(host.read_with(cx, |h, _| h.saved.openrouter_model.clone()), "x/typed");
}

// ---- "No pink" (2026-12-29): the marks and the layout ----

/// The chosen value of a pop-up has the menu's check, and no other.
#[gpui::test]
fn what_is_chosen_has_a_check(cx: &mut TestAppContext) {
    let (_host, cx) = open_on(cx, Settings { appearance: Appearance::Dark, ..Settings::default() }, Section::Appearance);
    click(cx, "menu-appearance");
    assert!(cx.debug_bounds("appearance-dark-checked").is_some());
    for id in ["appearance-light-checked", "appearance-system-checked"] {
        assert!(cx.debug_bounds(id).is_none(), "{id}");
    }
}

/// Every page in the list has an icon that's in the app, and all the
/// words start at one place.
#[gpui::test]
fn the_sections_words_line_up_beside_their_icons(cx: &mut TestAppContext) {
    use gpui::AssetSource;
    let (_host, cx) = open_on(cx, Settings::default(), Section::Appearance);
    let lefts: Vec<_> = super::listed()
        .map(|(_, sec)| {
            let name = sec.icon();
            assert!(crate::design::icons::Assets.load(&format!("icons/{name}.svg")).unwrap().is_some(), "{name}");
            let id: &'static str = format!("{}-words", sec.selector()).leak();
            cx.debug_bounds(id).expect(id).left()
        })
        .collect();
    assert!(lefts.iter().all(|l| *l == lefts[0]), "{lefts:?}");
}

/// A row is 44 high, or 52 with a second line.
#[gpui::test]
fn the_rows_are_44_high_or_52_with_a_second_line(cx: &mut TestAppContext) {
    let (_host, cx) = open_on(cx, Settings::default(), Section::Appearance);
    let group = cx.debug_bounds("settings-group-0").expect("the rows");
    // Three without a second line, two with it.
    assert!((f32::from(group.size.height) - (44. * 3. + 52. * 2.)).abs() <= 3., "{group:?}");
}

/// The Floating page's Settings: the sheet, the ground and the selected
/// row from its own colours, no accent, and a hover that shows.
#[test]
fn the_floating_look_has_its_own_settings_colours() {
    use crate::design::color::settings as c;
    let hex = |v: u32| gpui::Hsla::from(gpui::rgb(v));
    let _look = crate::design::theme_tests::hold_look();
    let was = (crate::theme::theme(), crate::theme::dark());
    crate::theme::set_theme(Theme::Floating);
    for (dark, page, side, selected) in [(false, 0xffffff, 0xe9eaed, 0xffffff), (true, 0x232427, 0x141517, 0x303237)] {
        crate::theme::set_dark(dark);
        assert_eq!((c::page(), c::side(), c::selected()), (hex(page), hex(side), hex(selected)), "dark={dark}");
        assert!(c::group_hover() != c::page() && c::hover() != c::side() && c::hover() != c::selected(), "dark={dark}");
        assert_eq!(c::field().a, 1.);
    }
    crate::theme::set_theme(was.0);
    crate::theme::set_dark(was.1);
}

/// A row's control is centred against its words.
#[gpui::test]
fn a_rows_control_is_centred_against_its_words(cx: &mut TestAppContext) {
    let (_host, cx) = open_on(cx, Settings::default(), Section::Editor);
    down_to(cx, "setting-spelling");
    let (row, control) = (cx.debug_bounds("setting-row-Check spelling").unwrap(), cx.debug_bounds("setting-spelling").unwrap());
    assert!(f32::from((row.center().y - control.center().y).abs()) <= 0.5, "{row:?} {control:?}");
}

/// The focus ring is painted as a full rectangle behind its field, so a
/// field without an opaque fill of its own turns the ring's colour while
/// you type, with the text the same colour on top (seen on 2026-12-29).
#[gpui::test]
fn a_fields_fill_is_opaque_so_the_focus_ring_stays_outside_it(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let was = crate::theme::dark();
    let (host, cx) = open_on(cx, Settings::default(), Section::Ai);
    for t in Theme::ALL.into_iter().chain([Theme::Floating]) {
        for dark in [false, true] {
            crate::theme::set_theme(t);
            crate::theme::set_dark(dark);
            host.update_in(cx, |h, window, cx| {
                let field = h.state.host_field.clone();
                for focused in [false, true] {
                    let to = if focused { field.focus_handle(cx) } else { h.editor.clone() };
                    window.focus(&to, cx);
                    let mut d = super::input(&field, 280., window, cx);
                    let style = d.style();
                    let at = format!("{t:?} dark={dark} focused={focused}");
                    assert_eq!(style.box_shadow.is_some(), focused, "{at}: the ring");
                    assert_eq!(style.background, Some(crate::design::color::settings::field().into()), "{at}: the fill");
                    assert_eq!(crate::design::color::settings::field().a, 1., "{at}: opaque");
                    let edge = style.border_color.expect("an edge");
                    assert!(edge.a > 0.05, "{at}: its edge shows on any ground, {edge:?}");
                    let mut d = super::search_box(h, 160., window, cx);
                    let (search, side) = (crate::design::color::settings::group(), crate::design::color::settings::side());
                    assert_eq!(d.style().background, Some(search.into()), "{at}: the search box");
                    assert!(search.l - side.l > 0.02, "{at}: and it stands out from the side");
                }
            });
        }
    }
    crate::theme::set_theme(Theme::Default);
    crate::theme::set_dark(was);
}

/// Opened on another page than the one it was left on (the name in the
/// sidebar, a menu's line): at that page's top, not where the old one was.
#[gpui::test]
fn opened_on_another_page_it_starts_at_the_top(cx: &mut TestAppContext) {
    let (host, cx) = host(cx, Settings::default(), SMALLEST.0, SMALLEST.1);
    host.update_in(cx, |h, window, cx| open_settings(h, Some(Section::AiMore), window, cx));
    cx.run_until_parked();
    let top = |cx: &mut VisualTestContext| host.read_with(cx, |h, _| -f32::from(h.settings().scroll.offset().y));
    host.update_in(cx, |h, window, cx| {
        let end = h.settings().scroll.max_offset().y;
        h.settings().scroll.set_offset(gpui::point(px(0.), -end));
        super::close_settings(h, window, cx);
    });
    cx.run_until_parked();
    assert!(top(cx) > 100., "left at its end");
    host.update_in(cx, |h, window, cx| open_settings(h, Some(Section::Shortcuts), window, cx));
    cx.run_until_parked();
    assert_eq!(top(cx), 0.);
}

/// What sends what's said in Live is on the AI page, for an AI that can do
/// Live; its second line says what happens now; found by its old words.
#[gpui::test]
fn send_what_i_say_is_on_the_ai_page(cx: &mut TestAppContext) {
    use crate::app::Provider;
    use crate::live_pause::Pause;
    let shown = || super::SHOWN.with(|s| s.borrow().iter().any(|l| l == "Send what I say"));
    // (The one without it first: the windows before are drawn again too.)
    for (provider, there) in [(Provider::Nobody, false), (Provider::OpenRouter, true), (Provider::Claude, true), (Provider::Ollama, true), (Provider::Local, true)] {
        super::SHOWN.with(|s| s.borrow_mut().clear());
        let (_host, _cx) = open_on(cx, Settings { provider, ..Settings::default() }, Section::Ai);
        assert_eq!(shown(), there, "{provider:?}");
    }
    let (host, cx) = open_on(cx, Settings::default(), Section::Ai);
    assert_eq!(host.read_with(cx, |h, _| h.settings().values.live_pause), Pause::Secs2, "as it was");
    for (pick, pause) in [("live-pause-send", Pause::OnlyOnSend), ("live-pause-1-2", Pause::Secs1_2), ("live-pause-3", Pause::Secs3), ("live-pause-2", Pause::Secs2)] {
        let menu = cx.debug_bounds("menu-live-pause").expect("the row").center();
        cx.simulate_mouse_down(menu, gpui::MouseButton::Left, gpui::Modifiers::none());
        cx.simulate_mouse_up(menu, gpui::MouseButton::Left, gpui::Modifiers::none());
        cx.run_until_parked();
        let at = cx.debug_bounds(pick).expect("the choice").center();
        cx.simulate_click(at, gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(host.read_with(cx, |h, _| h.settings().values.live_pause), pause);
    }
}

/// With OpenRouter, which is paid for each question: when what's said goes
/// is a setting of its own, and so is what one Live session may cost.
#[gpui::test]
fn live_with_openrouter_has_its_own_rows(cx: &mut TestAppContext) {
    use crate::live_paid::Sends;
    let (host, cx) = open_on(cx, Settings { provider: crate::app::Provider::OpenRouter, ..Settings::default() }, Section::Ai);
    let now = |cx: &mut gpui::VisualTestContext| host.read_with(cx, |h, _| (h.settings().values.live_sends, h.settings().values.live_limit_cents));
    assert_eq!(now(cx), (Sends::EachPause, 50));
    for (menu, item, then) in [("live-sends", "live-sends-done", (Sends::Done, 50)), ("live-limit", "live-limit-25", (Sends::Done, 25))] {
        pick(cx, menu, item);
        assert_eq!(now(cx), then);
    }
}

/// The chat says where the text goes only until the first message, so the
/// AI page says it for each AI, with where files go.
#[gpui::test]
fn the_ai_page_says_where_the_text_goes_for_each_ai(cx: &mut TestAppContext) {
    use crate::app::Provider;
    let _key = crate::openrouter::tests::fresh(None);
    for (provider, word) in [(Provider::Claude, "Anthropic"), (Provider::OpenRouter, "OpenRouter"), (Provider::Ollama, "this Mac"), (Provider::Local, "this Mac")] {
        let (host, cx) = open_on(cx, Settings { provider, ..Settings::default() }, Section::Ai);
        let goes = host.read_with(cx, |h, _| super::ai_page::goes(provider, &h.state));
        assert!(goes.contains(word), "{provider:?}: {goes}");
        assert!(cx.debug_bounds("ai-assistant").is_some() && cx.debug_bounds("provider-files").is_some(), "{provider:?}");
        assert_eq!(cx.debug_bounds("provider-claude-privacy").is_some(), provider == Provider::Claude);
    }
}

/// The help page's words are the table's own, in the language it listens
/// in, and each is one that push-to-talk runs.
#[test]
fn the_help_pages_words_are_the_ones_that_work() {
    use crate::voice_commands::PHRASES;
    let (english, dutch) = (super::help_page::words(false), super::help_page::words(true));
    assert_eq!(english, ["new note", "next tab", "previous tab", "close tab", "go back", "stop", "search", "quiz me"]);
    assert_eq!(dutch, ["nieuwe notitie", "volgende tab", "vorige tab", "tab sluiten", "terug", "stoppen", "zoeken", "overhoor me"]);
    assert_eq!(english.len() + dutch.len(), PHRASES.len());
    let runs = |w: &str| PHRASES.iter().find(|p| p.0 == w).map(|p| p.1);
    for (e, d) in english.into_iter().zip(dutch) {
        assert_eq!(runs(e), runs(d), "{e} is {d}");
    }
}

/// Every key it names is set, the shortcuts are one click away, and the
/// search finds a word to say.
#[gpui::test]
fn the_help_page_leads_to_the_shortcuts(cx: &mut TestAppContext) {
    cx.update(|cx| cx.bind_keys(crate::app::workspace_keys(cx)));
    let (host, cx) = open_on(cx, Settings::default(), Section::Help);
    for name in ["help-words", "help-ask", "help-key-note.new", "help-key-search.open", "help-key-focus.agent", "help-key-recording.toggle", "help-key-ai.stop"] {
        assert!(cx.debug_bounds(name).is_some(), "{name}");
    }
    let found = host.update_in(cx, |h, window, cx| super::entries(h, window, cx));
    for words in ["rename this note", "microphone", "hold keys"] {
        assert!(super::find(&found, words).iter().any(|hit| found[hit.entry].section == Section::Help), "{words}");
    }
    click(cx, "help-shortcuts");
    assert_eq!(shown_section(&host, cx), Section::Shortcuts);
}
