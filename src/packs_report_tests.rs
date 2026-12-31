//! Report this Pack on the Mac: in a whole `Workspace` on a temporary
//! library, against a fake server, never the network.

use super::ReportSheet;
use crate::app::Workspace;
use crate::packs_ui::Backend;
use gpui::{Entity, TestAppContext, VisualTestContext, point, px};
use learning_skills_net::packs::{Detail, Downloaded, Found, Mine, NoteRef, PackError, PacksApi, Published, Search, Summary};
use std::sync::{Arc, Mutex};

fn id() -> String {
    format!("pk_{:032x}", 1)
}

#[derive(Default)]
struct Fake {
    reports: Mutex<Vec<[String; 4]>>,
    fail: Mutex<Option<PackError>>,
}

impl PacksApi for Fake {
    fn search(&self, _: &Search) -> Result<Found, PackError> {
        let p = Summary {
            id: id(),
            title: "Waves and sound".into(),
            description: String::new(),
            subject: "science".into(),
            exam: None,
            language: "en".into(),
            author: "Ana".into(),
            licence: "CC-BY-4.0".into(),
            version: 1,
            updated_at: 1_797_000_000,
            downloads: 0,
            author_id: None,
        };
        Ok(Found { packs: vec![p], page: 1, more: false })
    }
    fn detail(&self, _: &str, _: Option<&str>) -> Result<Detail, PackError> {
        Ok(Detail {
            id: id(),
            version: 1,
            versions: vec![1],
            title: "Waves and sound".into(),
            description: String::new(),
            subject: "science".into(),
            exam: None,
            language: "en".into(),
            tags: vec![],
            licence: "CC-BY-4.0".into(),
            author: "Ana".into(),
            sha256: "a".repeat(64),
            bytes: 1000,
            pictures: 0,
            first_notes: vec![],
            notes: vec![NoteRef { key: "p1".into(), parent: None, title: "Waves".into() }],
            downloads: 0,
            created_at: 1_790_000_000,
            updated_at: 1_797_000_000,
            listed: true,
            downloads_by_version: None,
            author_id: None,
        })
    }
    fn download(&self, _: &str, _: u32, _: Option<&str>) -> Result<Downloaded, PackError> {
        Err(PackError::NotFound)
    }
    fn publish(&self, _: &str, _: Option<&str>, _: &[u8], _: &str) -> Result<Published, PackError> {
        Err(PackError::NotFound)
    }
    fn unpublish(&self, _: &str, _: &str) -> Result<(), PackError> {
        Err(PackError::NotFound)
    }
    fn mine(&self, _: &str) -> Result<Mine, PackError> {
        Ok(Default::default())
    }
    fn report(&self, id: &str, reason: &str, email: &str, what: &str) -> Result<(), PackError> {
        self.reports.lock().unwrap().push([id, reason, email, what].map(Into::into));
        self.fail.lock().unwrap().take().map_or(Ok(()), Err)
    }
}

/// A workspace on the pack's page, its report sheet open.
fn open<'a>(cx: &'a mut TestAppContext) -> (Entity<Workspace>, Arc<Fake>, &'a mut VisualTestContext) {
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    let fake = Arc::new(Fake::default());
    let f = fake.clone();
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
        let tokens = Arc::new(crate::account_client::MemoryTokens::default());
        let api = Arc::new(learning_skills_net::account::HttpAccount::new("https://packs.invalid"));
        cx.set_global(crate::packs_ui::FindPacksOn);
        cx.set_global(Backend { server: Some("https://api.example.test".to_string()), api, tokens, packs: f });
    });
    let (ws, cx) = cx.add_window_view(|window, cx| Workspace::new_in(window, cx));
    cx.run_until_parked();
    cx.dispatch_action(crate::app::FindPacks);
    cx.run_until_parked();
    click(cx, "packs-row-0");
    click(cx, "packs-report");
    (ws, fake, cx)
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let b = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} isn't drawn"));
    cx.simulate_click(b.center(), gpui::Modifiers::none());
    cx.run_until_parked();
}

fn sheet<R>(ws: &Entity<Workspace>, cx: &mut VisualTestContext, f: impl FnOnce(&ReportSheet) -> R) -> R {
    ws.read_with(cx, |ws, _| f(ws.packs.report.as_ref().expect("the sheet is open")))
}

fn fill(ws: &Entity<Workspace>, cx: &mut VisualTestContext, text: &str, email: &str) {
    let (t, e) = sheet(ws, cx, |s| s.fields());
    t.update(cx, |f, cx| f.set_text(text, cx));
    e.update(cx, |f, cx| f.set_text(email, cx));
    ws.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
}

#[gpui::test]
fn a_report_goes_once_a_reason_and_an_email_are_in(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("packs-report");
    let (ws, fake, cx) = open(cx);
    fill(&ws, cx, "Page 4.\n", " a@example.org ");
    click(cx, "report-send");
    assert!(fake.reports.lock().unwrap().is_empty(), "no reason is chosen for them");

    click(cx, "report-reason-offensive");
    click(cx, "report-send");
    assert_eq!(*fake.reports.lock().unwrap(), [[id(), "offensive".into(), "a@example.org".into(), "Page 4.".into()]]);
    assert!(sheet(&ws, cx, |s| s.sent()));
    assert!(cx.debug_bounds("report-sent").is_some());

    click(cx, "report-done");
    assert!(cx.debug_bounds("report-sheet").is_none());
    assert!(cx.debug_bounds("packs-preview").is_some(), "back on the pack's page");
}

#[gpui::test]
fn what_cant_be_sent_stays_with_the_reason_why(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("packs-report-fails");
    let (ws, fake, cx) = open(cx);
    click(cx, "report-reason-spam");
    fill(&ws, cx, "Adverts.", "nobody");
    click(cx, "report-send");
    assert_eq!(sheet(&ws, cx, |s| s.error.clone()).as_deref(), Some("That doesn't look like an email address."));
    assert!(fake.reports.lock().unwrap().is_empty());

    fill(&ws, cx, "Adverts.", "a@example.org");
    *fake.fail.lock().unwrap() = Some(PackError::Offline);
    click(cx, "report-send");
    assert_eq!(sheet(&ws, cx, |s| s.error.clone()).as_deref(), Some(super::CANT_REACH));
    let (t, _) = sheet(&ws, cx, |s| s.fields());
    assert_eq!(t.read_with(cx, |f, _| f.text().to_string()), "Adverts.");
    click(cx, "report-send");
    assert!(sheet(&ws, cx, |s| s.sent()), "sent the second time");
}

/// A click beside the sheet closes it only while nothing is typed, and
/// never reaches Find packs under it. Escape closes the sheet alone.
#[gpui::test]
fn a_click_beside_it_never_loses_what_was_typed(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("packs-report-beside");
    let (ws, _, cx) = open(cx);
    let beside = point(px(4.), px(4.));
    fill(&ws, cx, "Half a sentence", "");
    cx.simulate_click(beside, gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("report-sheet").is_some());
    assert!(cx.debug_bounds("packs-card").is_some());

    fill(&ws, cx, "", "");
    cx.simulate_click(beside, gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("report-sheet").is_none());
    assert!(cx.debug_bounds("packs-card").is_some(), "Find packs stays");

    click(cx, "packs-report");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("report-sheet").is_none());
    assert!(cx.debug_bounds("packs-preview").is_some());
}

/// Sent with Enter, the email field goes with the keys in it: Escape
/// still closes the sheet, and only the sheet.
#[gpui::test]
fn escape_closes_it_after_enter_sent_it(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("packs-report-enter");
    let (ws, fake, cx) = open(cx);
    click(cx, "report-reason-spam");
    fill(&ws, cx, "", "a@example.org");
    click(cx, "report-email");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(fake.reports.lock().unwrap().len(), 1);
    assert!(sheet(&ws, cx, |s| s.sent()));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("report-sheet").is_none());
    assert!(cx.debug_bounds("packs-preview").is_some());
}

/// A pack's link from the browser, or Find Packs again, while the sheet
/// is open: the keys stay with the sheet.
#[gpui::test]
fn the_keys_stay_with_the_sheet_when_something_opens_under_it(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("packs-report-under");
    let (ws, _, cx) = open(cx);
    ws.update_in(cx, |ws, window, cx| {
        assert!(crate::packs_open::open_link(ws, &format!("robora://pack/{}", id()), window, cx));
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("report-sheet").is_none());
    assert!(cx.debug_bounds("packs-card").is_some(), "Find packs stays");

    click(cx, "packs-report");
    ws.update_in(cx, |ws, window, cx| ws.open_find_packs(window, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("report-sheet").is_none());
    assert!(cx.debug_bounds("packs-card").is_some());
}

/// An answer that comes after the sheet was closed and opened again is
/// not the new sheet's.
#[gpui::test]
fn a_late_answer_isnt_the_next_sheets(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("packs-report-late");
    let (ws, fake, cx) = open(cx);
    click(cx, "report-reason-spam");
    fill(&ws, cx, "", "a@example.org");
    // Sent, closed and opened again before the answer is in.
    ws.update_in(cx, |ws, window, cx| {
        ws.send_report(window, cx);
        ws.close_report(window, cx);
        ws.open_report(id(), "Waves and sound", "Ana", window, cx);
    });
    cx.run_until_parked();
    assert_eq!(fake.reports.lock().unwrap().len(), 1, "it went");
    assert!(!sheet(&ws, cx, |s| s.sent()), "but says nothing here");
}
