//! Hide this Author on the Mac: from a pack's page to Settings, and the
//! account's list. The server is a fake; the library is a test folder.

// By name: `super::*` would bring gpui's own `test`, and `#[test]` then
// expands without end.
use super::{hide, read, unhide};
use crate::app::Workspace;
use crate::packs_ui::Backend;
use crate::packs_view::PacksView;
use gpui::{Entity, TestAppContext, VisualTestContext};
use learning_skills_engine::pack_hidden;
use learning_skills_net::packs::{Detail, Downloaded, FirstNote, Found, Hidden, Mine, NoteRef, PackError, PacksApi, Published, Search, Summary};
use std::sync::{Arc, Mutex};

const ANA: &str = "au_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const BEN: &str = "au_bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const SERVER: &str = "https://api.example.test";

fn summary(i: usize, title: &str, author: &str, author_id: &str) -> Summary {
    Summary {
        id: format!("pk_{i:032x}"),
        title: title.into(),
        description: "About it.".into(),
        subject: "maths".into(),
        exam: None,
        language: "en".into(),
        author: author.into(),
        licence: "CC-BY-4.0".into(),
        version: 1,
        updated_at: 1_797_000_000,
        downloads: 1,
        author_id: Some(author_id.into()),
    }
}

/// Two pages: all of the first is Ana's.
fn pages() -> [Vec<Summary>; 2] {
    [vec![summary(1, "Waves", "Ana", ANA), summary(2, "Light", "Ana Two", ANA)], vec![summary(3, "Verbs", "Ben", BEN)]]
}

#[derive(Default)]
struct Fake {
    asked: Mutex<Vec<u32>>,
    /// The account's list.
    list: Mutex<Vec<Hidden>>,
}

impl PacksApi for Fake {
    fn search(&self, s: &Search) -> Result<Found, PackError> {
        self.asked.lock().unwrap().push(s.page);
        Ok(Found { packs: pages()[s.page as usize - 1].clone(), page: s.page, more: s.page < 2 })
    }
    fn detail(&self, id: &str, _: Option<&str>) -> Result<Detail, PackError> {
        let s = pages().concat().into_iter().find(|p| p.id == id).ok_or(PackError::NotFound)?;
        Ok(Detail {
            id: s.id,
            version: 1,
            versions: vec![1],
            title: s.title.clone(),
            description: s.description,
            subject: s.subject,
            exam: None,
            language: s.language,
            tags: vec![],
            licence: s.licence,
            author: s.author,
            sha256: "a".repeat(64),
            bytes: 10,
            pictures: 0,
            notes: vec![NoteRef { key: "p1".into(), parent: None, title: s.title.clone() }],
            first_notes: vec![FirstNote { key: "p1".into(), title: s.title, markdown: "Words.\n".into() }],
            downloads: 1,
            created_at: 1_797_000_000,
            updated_at: 1_797_000_000,
            listed: true,
            downloads_by_version: None,
            author_id: s.author_id,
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
    fn report(&self, _: &str, _: &str, _: &str, _: &str) -> Result<(), PackError> {
        Err(PackError::NotFound)
    }
    fn hidden(&self, _: &str) -> Result<Vec<Hidden>, PackError> {
        Ok(self.list.lock().unwrap().clone())
    }
    fn hide(&self, _: &str, h: &Hidden) -> Result<(), PackError> {
        self.list.lock().unwrap().push(h.clone());
        Ok(())
    }
    fn unhide(&self, _: &str, id: &str) -> Result<(), PackError> {
        self.list.lock().unwrap().retain(|h| h.author_id != id);
        Ok(())
    }
}

/// Find packs open; `signed_in` to the packs' server or not.
fn open<'a>(cx: &'a mut TestAppContext, signed_in: bool, theirs: Vec<Hidden>) -> (Entity<Workspace>, Arc<Fake>, &'a mut VisualTestContext) {
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    let fake = Arc::new(Fake { list: Mutex::new(theirs), ..Default::default() });
    let f = fake.clone();
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
        let tokens = Arc::new(crate::account_client::MemoryTokens::default());
        if signed_in {
            use learning_skills_engine::account::TokenStore as _;
            tokens.set(&serde_json::json!({ "v": 1, "server": SERVER, "email": "me@example.org", "device_id": "d", "token": "t" }).to_string()).unwrap();
        }
        let api = Arc::new(learning_skills_net::account::HttpAccount::new("https://packs.invalid"));
        cx.set_global(crate::packs_ui::FindPacksOn);
        cx.set_global(Backend { server: Some(SERVER.into()), api, tokens, packs: f });
    });
    let (ws, cx) = cx.add_window_view(|window, cx| Workspace::new_in(window, cx));
    cx.run_until_parked();
    cx.dispatch_action(crate::app::FindPacks);
    cx.run_until_parked();
    (ws, fake, cx)
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let b = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} isn't drawn"));
    cx.simulate_click(b.center(), gpui::Modifiers::none());
    cx.run_until_parked();
}

fn view(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Entity<PacksView> {
    ws.read_with(cx, |ws, _| view_of(ws))
}

fn view_of(ws: &Workspace) -> Entity<PacksView> {
    ws.packs.find_view().expect("Find packs is open")
}

fn titles(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    view(ws, cx).read_with(cx, |v, _| v.result_titles())
}

fn names() -> Vec<String> {
    read().into_iter().map(|h| h.name).collect()
}

#[gpui::test]
fn hiding_asks_then_leaves_out_all_their_packs_and_undo_brings_them_back(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("packs-hide");
    let (ws, fake, cx) = open(cx, false, vec![]);
    assert_eq!(titles(&ws, cx), ["Waves", "Light"]);
    click(cx, "packs-row-0");
    click(cx, "packs-hide-author");
    // Escape and Cancel answer the question only.
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("packs-hide").is_none() && cx.debug_bounds("packs-preview").is_some());
    click(cx, "packs-hide-author");
    // The keys stay with the question when a pack's link is followed.
    let link = pages()[0][1].id.clone();
    ws.update_in(cx, |ws, window, cx| {
        view_of(ws).update(cx, |v, cx| v.open_pack_id(link, window, cx));
        ws.keep_report_keys(window, cx);
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("packs-hide").is_none() && cx.debug_bounds("packs-card").is_some());
    click(cx, "packs-hide-author");
    click(cx, "packs-hide-cancel");
    assert!(names().is_empty());

    click(cx, "packs-hide-author");
    click(cx, "packs-hide-go");
    assert_eq!(names(), ["Ana Two"]);
    // Back at the results: nothing is left of the first page, so the next
    // one is read too.
    assert!(cx.debug_bounds("packs-preview").is_none());
    assert_eq!(titles(&ws, cx), ["Verbs"]);
    assert_eq!(*fake.asked.lock().unwrap(), [1, 1, 2]);
    assert_eq!(ws.read_with(cx, |ws, _| ws.packs.toast_text()).as_deref(), Some("Packs by Ana Two are hidden."));
    assert!(fake.list.lock().unwrap().is_empty(), "signed out, nothing is sent");

    click(cx, "packs-toast-undo");
    assert!(names().is_empty());
    assert_eq!(titles(&ws, cx), ["Waves", "Light", "Verbs"]);
    assert_eq!(ws.read_with(cx, |ws, _| ws.packs.toast_text()), None);
}

/// The row clicked is the pack opened, with hidden ones left out above it.
#[gpui::test]
fn a_hidden_authors_pack_opened_by_its_link_says_so(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("packs-hidden-link");
    crate::persistence::with_conn(|c| pack_hidden::hide(c, ANA, "Ana", 1).unwrap());
    let (ws, _, cx) = open(cx, false, vec![]);
    assert_eq!(titles(&ws, cx), ["Verbs"]);
    click(cx, "packs-row-0");
    assert_eq!(view(&ws, cx).read_with(cx, |v, _| v.preview_title()).as_deref(), Some("Verbs"));

    view(&ws, cx).update_in(cx, |v, window, cx| v.open_pack_id(pages()[0][1].id.clone(), window, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("packs-hidden-pack").is_some());
    assert!(cx.debug_bounds("packs-download").is_none(), "nothing of it to download");
    click(cx, "packs-unhide");
    assert!(cx.debug_bounds("packs-preview").is_some(), "the pack, at once");
    assert!(names().is_empty());
}

/// Signed in, the account's list and this Mac's become one.
#[gpui::test]
fn the_accounts_hidden_authors_come_here_and_ours_go_there(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("packs-hidden-sync");
    let (ws, fake, cx) = open(cx, true, vec![Hidden { author_id: ANA.into(), name: "Ana".into(), at: 5 }]);
    assert_eq!(names(), ["Ana"]);
    assert_eq!(titles(&ws, cx), ["Verbs"], "hidden on another device, gone here");
    cx.update(|_, cx| hide(BEN, "Ben", cx).unwrap());
    cx.run_until_parked();
    assert_eq!(fake.list.lock().unwrap().len(), 2);
    assert_eq!(view(&ws, cx).read_with(cx, |v, _| v.notice()).as_deref(), Some("These packs are all by authors you\u{2019}ve hidden."));
    cx.update(|_, cx| unhide(ANA, cx).unwrap());
    cx.run_until_parked();
    assert_eq!(fake.list.lock().unwrap().iter().map(|h| h.name.clone()).collect::<Vec<_>>(), ["Ben"]);
}

/// Settings › Privacy lists them, with Unhide.
#[gpui::test]
fn settings_lists_hidden_authors_with_unhide(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("packs-hidden-settings");
    crate::persistence::with_conn(|c| pack_hidden::hide(c, ANA, "Ana", 1).unwrap());
    let (ws, _, cx) = open(cx, false, vec![]);
    ws.update_in(cx, |ws, window, cx| {
        ws.close_find_packs(window, cx);
        crate::settings_overlay::open_settings(ws, Some(crate::settings_overlay::Section::Privacy), window, cx)
    });
    cx.run_until_parked();
    crate::settings_overlay::tests::down_to(cx, "unhide-author-0");
    click(cx, "unhide-author-0");
    assert!(names().is_empty());
    assert!(cx.debug_bounds("unhide-author-0").is_none());
    assert!(cx.debug_bounds("privacy-hidden-authors").is_some(), "it says nobody is");
}
