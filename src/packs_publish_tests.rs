//! Publish…: the details, the check of what will be public, then the
//! upload. In a whole `Workspace` on a temporary library, against a fake
//! server: never the network or the Keychain.

use crate::account_client::MemoryTokens;
use crate::app::Workspace;
use crate::packs_ui::Backend;
use gpui::{Entity, TestAppContext, VisualTestContext};
use learning_skills_core::{Block, BlockId, BlockKind, DocId, RichText};
use learning_skills_engine::account::TokenStore;
use learning_skills_net::packs::{Detail, Downloaded, Found, PackError, PacksApi, Published, Search};
use learning_skills_packs::Pack;
use std::sync::{Arc, Mutex};

const SERVER: &str = "https://api.example.test";
const ID: &str = "pk_0000000000000000000000000000000b";

/// One publish call, as the server got it.
#[derive(Debug, Clone)]
struct Sent {
    token: String,
    into: Option<String>,
    pack: Pack,
    sha256: String,
}

#[derive(Default)]
struct Fake {
    sent: Mutex<Vec<Sent>>,
    /// The next answer to Publish, if not success.
    fail: Mutex<Option<PackError>>,
    /// A publish waits for a check, and the author is mailed.
    held: Mutex<(bool, bool)>,
    /// What's online: My packs' rows, and a pack's facts.
    online: Mutex<Vec<Detail>>,
}

impl Fake {
    fn sent(&self) -> Vec<Sent> {
        self.sent.lock().unwrap().clone()
    }
}

impl PacksApi for Fake {
    fn search(&self, _: &Search) -> Result<Found, PackError> {
        Ok(Found { packs: vec![], page: 1, more: false })
    }
    fn detail(&self, id: &str, _: Option<&str>) -> Result<Detail, PackError> {
        self.online.lock().unwrap().iter().find(|d| d.id == id).cloned().ok_or(PackError::NotFound)
    }
    fn download(&self, _: &str, _: u32, _: Option<&str>) -> Result<Downloaded, PackError> {
        Err(PackError::NotFound)
    }
    fn publish(&self, token: &str, into: Option<&str>, zip: &[u8], sha256: &str) -> Result<Published, PackError> {
        let pack = Pack::from_zip(zip, &crate::svg::PackSvgs(crate::svg::pictures())).expect("the zip sent is a pack");
        self.sent.lock().unwrap().push(Sent { token: token.into(), into: into.map(str::to_string), pack, sha256: sha256.into() });
        if let Some(e) = self.fail.lock().unwrap().take() {
            return Err(e);
        }
        let (held, mailed) = *self.held.lock().unwrap();
        Ok(Published { id: ID.into(), version: if into.is_some() { 2 } else { 1 }, sha256: sha256.into(), held, mailed, up: false })
    }
    fn unpublish(&self, _: &str, _: &str) -> Result<(), PackError> {
        Err(PackError::NotFound)
    }
    fn mine(&self, _: &str) -> Result<learning_skills_net::packs::Mine, PackError> {
        Ok(learning_skills_net::packs::Mine { packs: self.online.lock().unwrap().iter().map(my_row).collect(), stopped: None })
    }
    fn report(&self, _: &str, _: &str, _: &str, _: &str) -> Result<(), PackError> {
        Err(PackError::NotFound)
    }
}

struct Opened<'a> {
    ws: Entity<Workspace>,
    fake: Arc<Fake>,
    cx: &'a mut VisualTestContext,
    /// "Algebra", with "Brackets" under it.
    root: DocId,
    brackets: DocId,
}

fn open(cx: &mut TestAppContext, online: bool, signed_in: bool) -> Opened<'_> {
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    let fake = Arc::new(Fake::default());
    let f = fake.clone();
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
        let tokens = Arc::new(MemoryTokens::default());
        if signed_in {
            let saved = serde_json::json!({ "v": 1, "server": SERVER, "email": "sam@example.org", "device_id": "d1", "token": "tok-pub" });
            tokens.set(&saved.to_string()).unwrap();
        }
        let api = Arc::new(learning_skills_net::account::HttpAccount::new("https://packs.invalid"));
        cx.set_global(Backend { server: online.then(|| SERVER.to_string()), api, tokens, packs: f });
    });
    let (ws, cx) = cx.add_window_view(|window, cx| Workspace::new_in(window, cx));
    cx.run_until_parked();
    let (root, brackets) = ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |sh, _| {
            let root = sh.library.create_note("Algebra", None).unwrap();
            let brackets = sh.library.create_note("Brackets", Some(root)).unwrap();
            sh.library.get_mut(root).unwrap().blocks = vec![text("Start with brackets.")];
            sh.library.get_mut(brackets).unwrap().blocks = vec![text("Multiply every term.")];
            (root, brackets)
        })
    });
    Opened { ws, fake, cx, root, brackets }
}

fn text(s: &str) -> Block {
    let mut b = Block::new(BlockId(learning_skills_core::block::random_block_id()), BlockKind::Text);
    b.text = RichText::plain(s);
    b
}

fn set_body(o: &mut Opened, id: DocId, s: &str) {
    o.ws.update(o.cx, |ws, cx| ws.shared.update(cx, |sh, _| sh.library.get_mut(id).unwrap().blocks = vec![text(s)]));
}

fn click(cx: &mut VisualTestContext, selector: &str) {
    let sel: &'static str = Box::leak(selector.to_string().into_boxed_str());
    let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{selector} isn't drawn"));
    cx.simulate_click(b.center(), gpui::Modifiers::none());
    cx.run_until_parked();
}

fn drawn(cx: &mut VisualTestContext, selector: &str) -> bool {
    cx.debug_bounds(Box::leak(selector.to_string().into_boxed_str())).is_some()
}

/// Every one of `selectors` is drawn inside the sheet, where it can be
/// clicked (a long line once pushed a button past the card's edge).
fn inside_the_sheet(cx: &mut VisualTestContext, selectors: &[&str]) {
    let card = cx.debug_bounds("publish-sheet").expect("the sheet");
    for s in selectors {
        let b = cx.debug_bounds(Box::leak(s.to_string().into_boxed_str())).unwrap_or_else(|| panic!("{s} isn't drawn"));
        assert!(b.left() >= card.left() && b.right() <= card.right() && b.top() >= card.top() && b.bottom() <= card.bottom(), "{s} at {b:?} is outside the sheet {card:?}");
    }
}

fn publish(o: &mut Opened) {
    let root = o.root;
    o.ws.update_in(o.cx, |ws, window, cx| ws.open_publish(root, window, cx));
    o.cx.run_until_parked();
}

fn type_in(o: &mut Opened, field: &str, s: &str) {
    let f = o.ws.read_with(o.cx, |ws, _| ws.packs.publish_field(field)).unwrap_or_else(|| panic!("no {field} field"));
    f.update(o.cx, |f, cx| f.set_text(s, cx));
    o.cx.run_until_parked();
}

fn step(o: &mut Opened) -> Option<&'static str> {
    o.ws.read_with(o.cx, |ws, _| ws.packs.publish_step())
}

fn notice(o: &mut Opened) -> Option<String> {
    o.ws.read_with(o.cx, |ws, _| ws.packs.publish_notice())
}

/// Details filled in, then to the check.
fn to_the_check(o: &mut Opened) {
    publish(o);
    type_in(o, "description", "Brackets, one idea per note.");
    if o.ws.read_with(o.cx, |ws, _| ws.packs.publish_field("author").is_some()) {
        type_in(o, "author", "Sam K.");
    }
    click(o.cx, "publish-subject-maths");
    click(o.cx, "publish-continue");
    assert_eq!(step(o), Some("check"));
}

#[gpui::test]
fn not_online_publish_isnt_offered(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-offline-build");
    let mut o = open(cx, false, false);
    publish(&mut o);
    assert_eq!(step(&mut o), None);
    assert!(!drawn(o.cx, "publish-sheet"));
}

#[gpui::test]
fn a_branch_is_published_after_the_details_and_the_check(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-happy");
    let mut o = open(cx, true, true);
    publish(&mut o);
    assert!(drawn(o.cx, "publish-sheet"));
    assert_eq!(step(&mut o), Some("details"));
    // The title comes from the note; the name is asked the first time.
    let title = o.ws.read_with(o.cx, |ws, cx| ws.packs.publish_field("title").unwrap().read(cx).text().to_string());
    assert_eq!(title, "Algebra");
    assert!(drawn(o.cx, "publish-author"));
    inside_the_sheet(o.cx, &["publish-continue", "publish-cancel", "publish-licence-personal-use", "publish-author"]);

    // An email isn't a name: refused here, nothing built.
    type_in(&mut o, "author", "sam@example.org");
    click(o.cx, "publish-continue");
    assert_eq!(step(&mut o), Some("details"));
    assert!(notice(&mut o).is_some_and(|n| n.contains("name")), "{:?}", notice(&mut o));

    type_in(&mut o, "author", "Sam K.");
    type_in(&mut o, "description", "Brackets, one idea per note.");
    type_in(&mut o, "tags", "algebra, brackets");
    click(o.cx, "publish-subject-maths");
    click(o.cx, "publish-licence-CC-BY-SA-4.0");
    click(o.cx, "publish-continue");
    assert_eq!(step(&mut o), Some("check"));
    assert!(drawn(o.cx, "publish-notes"));
    // Not until the author says it's theirs to share.
    assert!(!o.ws.read_with(o.cx, |ws, cx| ws.packs.publish_ready(cx)));
    click(o.cx, "publish-permission");
    assert!(o.ws.read_with(o.cx, |ws, cx| ws.packs.publish_ready(cx)));
    inside_the_sheet(o.cx, &["publish-go", "publish-cancel", "publish-permission"]);
    click(o.cx, "publish-go");

    let sent = o.fake.sent();
    assert_eq!(sent.len(), 1);
    let s = &sent[0];
    assert_eq!((s.token.as_str(), s.into.as_deref()), ("tok-pub", None));
    assert_eq!(s.sha256, s.pack.manifest.sha256, "the hash checked is the pack's own");
    let m = &s.pack.manifest.meta;
    assert_eq!((m.title.as_str(), m.description.as_str(), m.subject.as_str(), m.licence.as_str(), m.author.as_str()), ("Algebra", "Brackets, one idea per note.", "maths", "CC-BY-SA-4.0", "Sam K."));
    assert_eq!(m.tags, ["algebra", "brackets"]);
    let titles: Vec<&str> = s.pack.manifest.notes.iter().map(|n| n.title.as_str()).collect();
    assert_eq!(titles, ["Algebra", "Brackets"]);

    assert!(!drawn(o.cx, "publish-sheet"), "closed");
    assert_eq!(o.ws.read_with(o.cx, |ws, _| ws.packs.toast_text()).as_deref(), Some("Published \u{201C}Algebra\u{201D}. 2 notes."));
    // The notes sent are remembered, the ones under it too, for the
    // notice after a lock.
    let mut packs = 0;
    let brackets = o.brackets;
    crate::persistence::with_conn(|c| packs = o.ws.read_with(o.cx, |ws, cx| super::published_with_in(c, ws.lib(cx), brackets).iter().filter(|p| !p.under).count()));
    assert_eq!(packs, 1);
    // The name is kept, and not asked again.
    assert_eq!(crate::persistence::read_meta(super::AUTHOR_KEY).as_deref(), Some("Sam K."));
    publish(&mut o);
    assert!(!drawn(o.cx, "publish-author"));
}

#[gpui::test]
fn a_key_in_a_link_or_a_path_blocks_until_taken_out(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-blocked");
    let mut o = open(cx, true, true);
    let b = o.brackets;
    set_body(&mut o, b, "The sheet: /Users/sam/Desktop/worksheet.pdf");
    to_the_check(&mut o);
    let (blocks, warns) = o.ws.read_with(o.cx, |ws, _| ws.packs.publish_findings());
    assert_eq!(blocks, ["Brackets, line 1: a path on a computer"]);
    assert!(warns.is_empty());
    assert!(drawn(o.cx, "publish-block-0"));
    click(o.cx, "publish-permission");
    assert!(!o.ws.read_with(o.cx, |ws, cx| ws.packs.publish_ready(cx)), "blocked");
    click(o.cx, "publish-go");
    assert!(o.fake.sent().is_empty(), "nothing sent");

    // Taken out, then checked again: it can go.
    set_body(&mut o, b, "The sheet is in class.");
    click(o.cx, "publish-check-again");
    assert_eq!(o.ws.read_with(o.cx, |ws, _| ws.packs.publish_findings()), (vec![], vec![]));
    assert!(o.ws.read_with(o.cx, |ws, cx| ws.packs.publish_ready(cx)));
}

#[gpui::test]
fn an_email_asks_to_be_kept_before_publishing(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-warn");
    let mut o = open(cx, true, true);
    let r = o.root;
    set_body(&mut o, r, "Questions to sam.k@school.example");
    to_the_check(&mut o);
    let (blocks, warns) = o.ws.read_with(o.cx, |ws, _| ws.packs.publish_findings());
    assert!(blocks.is_empty());
    assert_eq!(warns, ["Algebra, line 1: an email address"]);
    click(o.cx, "publish-permission");
    assert!(!o.ws.read_with(o.cx, |ws, cx| ws.packs.publish_ready(cx)), "not until it's kept");
    inside_the_sheet(o.cx, &["publish-keep-0", "publish-show-0"]);
    click(o.cx, "publish-keep-0");
    assert!(o.ws.read_with(o.cx, |ws, cx| ws.packs.publish_ready(cx)));
    // Undo takes it back: not ready again.
    click(o.cx, "publish-undo-0");
    assert!(!o.ws.read_with(o.cx, |ws, cx| ws.packs.publish_ready(cx)));
    click(o.cx, "publish-keep-0");
    click(o.cx, "publish-go");
    assert_eq!(o.fake.sent().len(), 1);
}

#[gpui::test]
fn show_opens_the_note_and_keeps_what_was_typed(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-show");
    let mut o = open(cx, true, true);
    let b = o.brackets;
    set_body(&mut o, b, "Call 06-12345678 after class");
    to_the_check(&mut o);
    click(o.cx, "publish-show-0");
    assert!(!drawn(o.cx, "publish-sheet"));
    assert_eq!(o.ws.read_with(o.cx, |ws, _| ws.current), Some(b));
    publish(&mut o);
    let d = o.ws.read_with(o.cx, |ws, cx| ws.packs.publish_field("description").unwrap().read(cx).text().to_string());
    assert_eq!(d, "Brackets, one idea per note.", "the draft is kept");
}

#[gpui::test]
fn notes_changed_after_the_check_are_checked_again_not_sent(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-changed");
    let mut o = open(cx, true, true);
    to_the_check(&mut o);
    click(o.cx, "publish-permission");
    let b = o.brackets;
    set_body(&mut o, b, "Multiply every term, then simplify.");
    click(o.cx, "publish-go");
    assert!(o.fake.sent().is_empty(), "not what was checked");
    assert_eq!(step(&mut o), Some("check"));
    assert!(notice(&mut o).is_some_and(|n| n.contains("changed")));
    click(o.cx, "publish-go");
    assert_eq!(o.fake.sent().len(), 1, "the new check, then it goes");
}

#[gpui::test]
fn the_servers_refusals_say_what_to_do(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-refused");
    let mut o = open(cx, true, true);
    to_the_check(&mut o);
    click(o.cx, "publish-permission");
    for (e, says, retry) in [
        (PackError::Offline, "Can't reach the server. Your notes are fine; try again when you're online.", true),
        (PackError::NoAnswer, "No clear answer came from the server, so this may or may not be published. Try again in a minute.", true),
        (PackError::Busy, "The pack server is busy. Nothing was sent. Try again in a minute.", true),
        (PackError::Limit { which: "per_day".into(), message: "3 a day".into() }, "You've published the most packs for today. You can publish again tomorrow.", false),
        (PackError::Limit { which: "packs".into(), message: "20".into() }, "You have the most packs one account can have. Unpublish one to publish another.", false),
        (PackError::PrivateData("This pack holds a path on a computer: /Users/x. Take it out and publish again.".into()), "The server didn't publish this. This pack holds a path on a computer: /Users/x. Take it out and publish again.", false),
    ] {
        *o.fake.fail.lock().unwrap() = Some(e);
        click(o.cx, "publish-go");
        assert_eq!(notice(&mut o).as_deref(), Some(says));
        assert!(drawn(o.cx, "publish-sheet"), "still open");
        assert_eq!(drawn(o.cx, "publish-retry"), retry, "{says}");
        if retry {
            inside_the_sheet(o.cx, &["publish-retry", "publish-go"]);
        }
        assert!(o.ws.read_with(o.cx, |ws, _| ws.packs.toast_text()).is_none());
    }
    click(o.cx, "publish-go");
    assert!(!drawn(o.cx, "publish-sheet"), "and then it goes");
}

#[gpui::test]
fn signed_out_the_sheet_offers_sign_in_and_sends_nothing(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-signed-out");
    let mut o = open(cx, true, false);
    to_the_check(&mut o);
    click(o.cx, "publish-permission");
    assert!(!o.ws.read_with(o.cx, |ws, cx| ws.packs.publish_ready(cx)));
    assert!(drawn(o.cx, "publish-sign-in"));
    inside_the_sheet(o.cx, &["publish-sign-in"]);
    click(o.cx, "publish-sign-in");
    assert!(drawn(o.cx, "sign-in-card"), "the sign-in sheet, over Publish");
    assert!(o.fake.sent().is_empty());
}

#[gpui::test]
fn signed_out_by_the_server_says_sign_in_again(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-expired");
    let mut o = open(cx, true, true);
    to_the_check(&mut o);
    click(o.cx, "publish-permission");
    *o.fake.fail.lock().unwrap() = Some(PackError::SignedOut);
    click(o.cx, "publish-go");
    assert_eq!(notice(&mut o).as_deref(), Some("Sign in to publish. Your sign-in on this Mac ended."));
    assert!(drawn(o.cx, "publish-sign-in"));
    // Signed out here too, so Sign in… can sign in again.
    assert_eq!(o.ws.read_with(o.cx, |_, cx| crate::packs_ui::account(cx)), crate::account_client::AccountState::SignedOut);
    click(o.cx, "publish-sign-in");
    assert!(drawn(o.cx, "sign-in-card"));
}

#[gpui::test]
fn the_row_menu_offers_publish(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-menu");
    let o = open(cx, true, true);
    let r = o.root;
    o.ws.update(o.cx, |ws, cx| {
        ws.sidebar_open = true;
        ws.row_menu = Some(crate::sidebar::RowMenu {
            row: crate::sidebar::RowKey::Doc(r, crate::sidebar::Slot::Tree),
            pos: gpui::point(gpui::px(120.), gpui::px(120.)),
            corner: gpui::Anchor::TopLeft,
        });
        cx.notify();
    });
    o.cx.run_until_parked();
    click(o.cx, "row-menu-publish");
    assert!(drawn(o.cx, "publish-sheet"));
}

#[gpui::test]
fn a_locked_note_asks_before_it_goes_public(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-locked");
    let mut o = open(cx, true, true);
    let b = o.brackets;
    o.ws.update(o.cx, |ws, cx| ws.shared.update(cx, |sh, _| crate::persistence::save_changes(&mut sh.library)));
    // Brackets is hidden from the assistant: private by intent.
    crate::persistence::with_conn(|c| {
        crate::ai_lock_ui::set_in(c, &[b], true).unwrap();
    });
    to_the_check(&mut o);
    let (blocks, warns) = o.ws.read_with(o.cx, |ws, _| ws.packs.publish_findings());
    assert!(blocks.is_empty());
    assert_eq!(warns, ["\u{201C}Brackets\u{201D} is locked from AI, so the assistant can\u{2019}t see it. Publish it anyway?"]);
    click(o.cx, "publish-permission");
    assert!(!o.ws.read_with(o.cx, |ws, cx| ws.packs.publish_ready(cx)), "not until it's kept");
    inside_the_sheet(o.cx, &["publish-keep-0", "publish-show-0"]);
    click(o.cx, "publish-keep-0");
    assert!(o.ws.read_with(o.cx, |ws, cx| ws.packs.publish_ready(cx)));
    click(o.cx, "publish-go");
    assert_eq!(o.fake.sent().len(), 1);
}

/// The Mac's SVG helper, as these tests see it: what it was asked, and
/// "bad" for the crafted drawing (anything with a clip path).
#[derive(Default)]
struct Helper {
    asked: Mutex<usize>,
}

impl learning_skills_pictures::helper::SvgPictures for Helper {
    fn size(&self, bytes: &[u8]) -> Result<(u32, u32), learning_skills_pictures::helper::HelperError> {
        *self.asked.lock().unwrap() += 1;
        if String::from_utf8_lossy(bytes).contains("clip-path") { Err(learning_skills_pictures::helper::HelperError::Bad("it crashed the helper".into())) } else { Ok((30, 10)) }
    }
    fn render(&self, _: &[u8], _: u32) -> Result<image::RgbaImage, learning_skills_pictures::helper::HelperError> {
        unreachable!("publishing draws nothing")
    }
}

/// Three clip paths in a circle: crashes usvg on any stack.
const CIRCLE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><defs><clipPath id="a0"><rect width="10" height="10" clip-path="url(#a1)"/></clipPath><clipPath id="a1"><rect width="10" height="10" clip-path="url(#a2)"/></clipPath><clipPath id="a2"><rect width="10" height="10" clip-path="url(#a0)"/></clipPath></defs><rect width="50" height="50" clip-path="url(#a0)"/></svg>"#;
const DRAWING: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 30 10"><rect width="20" height="10"/></svg>"#;

/// "Brackets" shows `svg` as `name` from the library's pictures.
fn with_drawing(o: &mut Opened, name: &str, svg: &str) {
    let dir = crate::persistence::assets_dir();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(name), svg).unwrap();
    let b = o.brackets;
    let pic = Block::new(BlockId(learning_skills_core::block::random_block_id()), BlockKind::Image { src: name.into(), alt: None, width: None });
    o.ws.update(o.cx, |ws, cx| ws.shared.update(cx, |sh, _| sh.library.get_mut(b).unwrap().blocks = vec![text("Multiply every term."), pic]));
}

/// A crafted drawing in the branch: the Mac's helper says it's bad, so
/// nothing is sent and the sheet says why; this program goes on (with
/// the old in-process check, the drawing crashes it).
#[gpui::test]
fn a_crafted_drawing_isnt_published_and_the_app_goes_on(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-crafted-svg");
    let helper = Arc::new(Helper::default());
    crate::svg::set_pictures_for_tests(Some(helper.clone()));
    let mut o = open(cx, true, true);
    with_drawing(&mut o, "loop.svg", CIRCLE);
    to_the_check(&mut o);
    click(o.cx, "publish-permission");
    click(o.cx, "publish-go");
    assert!(o.fake.sent().is_empty(), "nothing sent");
    assert!(*helper.asked.lock().unwrap() >= 1, "the helper was asked");
    assert!(notice(&mut o).is_some_and(|n| n.contains("drawings can't be shown")), "{:?}", notice(&mut o));
    assert!(drawn(o.cx, "publish-sheet"), "still open");
    crate::svg::set_pictures_for_tests(None);
}

/// An ordinary drawing: checked by the helper, then published with it.
#[gpui::test]
fn an_ordinary_drawing_is_published_as_before(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-ordinary-svg");
    let helper = Arc::new(Helper::default());
    crate::svg::set_pictures_for_tests(Some(helper.clone()));
    let mut o = open(cx, true, true);
    with_drawing(&mut o, "bar.svg", DRAWING);
    to_the_check(&mut o);
    click(o.cx, "publish-permission");
    click(o.cx, "publish-go");
    let sent = o.fake.sent();
    assert_eq!(sent.len(), 1, "{:?}", notice(&mut o));
    assert_eq!(sent[0].pack.pictures, [DRAWING.as_bytes().to_vec()]);
    assert!(*helper.asked.lock().unwrap() >= 1, "the helper was asked");
    crate::svg::set_pictures_for_tests(None);
}

/// A field the server would refuse, said by the sheet in plain words and
/// one thing to do, before the crate's own "not a pack we can take"
/// (brand round 3, packs).
#[test]
fn a_detail_out_of_bounds_says_what_to_change() {
    use learning_skills_packs::{MAX_DESCRIPTION, MAX_EXAM, MAX_TAG, MAX_TITLE, Meta};
    let ok = Meta {
        title: "Fractions".into(),
        description: "Practice.".into(),
        subject: "maths".into(),
        exam: None,
        language: "en".into(),
        tags: vec!["fractions".into()],
        licence: "CC-BY-4.0".into(),
        author: "Sam".into(),
    };
    assert_eq!(super::detail_problem(&ok), None);
    let with = |f: &dyn Fn(&mut Meta)| {
        let mut m = ok.clone();
        f(&mut m);
        assert!(m.check().is_err(), "the crate refuses it too");
        super::detail_problem(&m).unwrap()
    };
    assert_eq!(with(&|m| m.title = "  ".into()), "Give the pack a title.");
    assert_eq!(with(&|m| m.title = "x".repeat(MAX_TITLE + 1)), format!("Shorten the title to {MAX_TITLE} characters."));
    assert_eq!(with(&|m| m.title = "Two\nlines".into()), "Put the title on one line.");
    assert_eq!(with(&|m| m.description = "x".repeat(MAX_DESCRIPTION + 1)), format!("Shorten the description to {MAX_DESCRIPTION} characters."));
    assert_eq!(with(&|m| m.exam = Some("x".repeat(MAX_EXAM + 1))), format!("Shorten the exam to {MAX_EXAM} characters."));
    assert_eq!(with(&|m| m.tags = vec!["x".repeat(MAX_TAG + 1)]), format!("Shorten each tag to {MAX_TAG} characters."));
}

/// The pack can't be built: what happened and what to do, never the
/// crate's "there's no such note" or "the pack is too big: …".
#[test]
fn a_pack_that_cant_be_built_says_what_to_do() {
    use learning_skills_packs::{MAX_NOTES, PackError as Built};
    assert_eq!(super::build_failed(&Built::NoSuchNote, 3), "That note was deleted, so it can't be published.");
    let big = super::build_failed(&Built::TooBig(format!("{} notes (at most {MAX_NOTES})", MAX_NOTES + 5)), MAX_NOTES + 5);
    assert_eq!(big, format!("This branch has {} notes, more than a pack may have ({MAX_NOTES}). Publish a smaller branch.", MAX_NOTES + 5));
}

/// The drawings' check before sending: plain words and one thing to do.
#[test]
fn a_drawings_refusal_says_what_to_do() {
    use learning_skills_packs::{MAX_SVGS, PackError as Built};
    let words = |e: Built| match super::drawings_refused(e) {
        PackError::Refused { message, .. } => message,
        other => panic!("{other:?}"),
    };
    assert_eq!(words(Built::TooManySvgs(MAX_SVGS + 5)), format!("This pack has {} drawings, more than a pack may have ({MAX_SVGS}). Take some out, then publish again.", MAX_SVGS + 5));
    assert_eq!(words(Built::TooSlow), "Its drawings took too long to check, so it wasn't published. Take some drawings out, then publish again.");
    assert_eq!(super::drawings_refused(Built::TryLater("busy".into())), PackError::RetryLater);
    for e in [Built::TooManySvgs(MAX_SVGS + 5), Built::TooSlow] {
        let m = words(e);
        assert!(!m.contains("SVG") && !m.contains(" we "), "{m}");
    }
}

/// A refusal in the server's technical words: the app's line, and the raw
/// text behind the notice's Copy Details.
#[gpui::test]
fn a_technical_refusal_keeps_its_words_behind_copy_details(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-technical");
    let mut o = open(cx, true, true);
    to_the_check(&mut o);
    click(o.cx, "publish-permission");
    *o.fake.fail.lock().unwrap() = Some(PackError::Refused { code: "bad_pack".into(), message: "this pack can't be read: no notes".into() });
    click(o.cx, "publish-go");
    assert_eq!(notice(&mut o).as_deref(), Some("The server didn't take this. Check for an app update, then try again."));
    click(o.cx, "publish-copy-details");
    let copied = o.cx.read_from_clipboard().and_then(|c| c.text()).unwrap_or_default();
    assert!(copied.contains("no notes"), "{copied}");
}

// ---- notes locked from AI ----

const LOCKED_WORDS: &str = "Couldn't read which notes are locked from AI, so nothing was published. Try again.";

/// The library saved, its locks as marks (as at launch).
fn saved(o: &mut Opened) {
    o.ws.update(o.cx, |ws, cx| ws.shared.update(cx, |sh, _| crate::persistence::save_changes(&mut sh.library)));
    crate::persistence::with_conn(|c| _ = crate::ai_lock::move_lists_in(c).unwrap());
}

fn set_locked(id: DocId, on: bool) {
    crate::persistence::with_conn(|c| _ = crate::ai_lock_ui::set_in(c, &[id], on).unwrap());
}

fn unreadable(on: bool) {
    crate::ai_lock::FAIL_READS.with(|f| f.set(on));
}

fn ready(o: &mut Opened) -> bool {
    o.ws.read_with(o.cx, |ws, cx| ws.packs.publish_ready(cx))
}

fn locked_links(o: &mut Opened) -> Vec<(String, bool)> {
    o.ws.read_with(o.cx, |ws, _| ws.packs.publish_locked_links())
}

/// "Exam answers", locked, outside the pack; "Brackets" links to it by
/// its title, an older title, an alias and typed `[[…]]`.
fn with_locked_link(o: &mut Opened) -> DocId {
    let b = o.brackets;
    let secret = o.ws.update(o.cx, |ws, cx| {
        ws.shared.update(cx, |sh, _| {
            let secret = sh.library.create_note("Exam answers", None).unwrap();
            let url = learning_skills_core::links::NoteLink::note(sh.library.slug(secret).unwrap()).url();
            let mut t = text("See ");
            for shown in ["Exam answers", "Stolen paper", "cheat sheet"] {
                t.text.push(shown, learning_skills_core::Marks { link: Some(url.clone()), ..Default::default() });
                t.text.push(", ", Default::default());
            }
            t.text.push("[[Exam answers]].", Default::default());
            sh.library.get_mut(b).unwrap().blocks = vec![t];
            secret
        })
    });
    saved(o);
    set_locked(secret, true);
    secret
}

fn sent_text(s: &Sent) -> String {
    format!("{}{}", serde_json::to_string(&s.pack.manifest).unwrap(), s.pack.notes.join("\n"))
}

/// The locks can't be read at the check: it stops there, says so with
/// Copy Details, and works once they can be read.
#[gpui::test]
fn unreadable_locks_stop_the_check(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-unreadable-check");
    let mut o = open(cx, true, true);
    saved(&mut o);
    let b = o.brackets;
    set_locked(b, true);
    publish(&mut o);
    type_in(&mut o, "description", "Brackets, one idea per note.");
    type_in(&mut o, "author", "Sam K.");
    unreadable(true);
    click(o.cx, "publish-continue");
    unreadable(false);
    assert_eq!(step(&mut o), Some("details"), "no check without the locks");
    assert_eq!(notice(&mut o).as_deref(), Some(LOCKED_WORDS));
    click(o.cx, "publish-copy-details");
    let copied = o.cx.read_from_clipboard().and_then(|c| c.text()).unwrap_or_default();
    assert!(copied.contains(crate::ai_lock::UNREADABLE), "{copied}");
    assert!(o.fake.sent().is_empty());
    click(o.cx, "publish-continue");
    assert_eq!(step(&mut o), Some("check"));
    assert_eq!(notice(&mut o), None);
    assert_eq!(o.ws.read_with(o.cx, |ws, _| ws.packs.publish_findings()).1.len(), 1, "and Brackets is asked about");
}

/// The locks can't be read at Publish: nothing is sent, though the check
/// before it was fine.
#[gpui::test]
fn unreadable_locks_stop_publish(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-unreadable-go");
    let mut o = open(cx, true, true);
    saved(&mut o);
    to_the_check(&mut o);
    click(o.cx, "publish-permission");
    unreadable(true);
    click(o.cx, "publish-go");
    unreadable(false);
    assert!(o.fake.sent().is_empty(), "nothing sent");
    assert_eq!(notice(&mut o).as_deref(), Some(LOCKED_WORDS));
    assert!(o.ws.read_with(o.cx, |ws, _| ws.packs.publish_details()).is_some());
    inside_the_sheet(o.cx, &["publish-copy-details", "publish-go"]);
    click(o.cx, "publish-go");
    assert_eq!(o.fake.sent().len(), 1, "readable again: it goes");
}

/// Moved under a locked note while the badges are behind: asked about,
/// as the check reads the database.
#[gpui::test]
fn a_note_under_a_locked_one_is_asked_about_with_stale_badges(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-stale-badges");
    let mut o = open(cx, true, true);
    let (root, b) = (o.root, o.brackets);
    let private = o.ws.update(o.cx, |ws, cx| ws.shared.update(cx, |sh, _| sh.library.create_note("Private", Some(root)).unwrap()));
    saved(&mut o);
    set_locked(private, true);
    let at = learning_skills_core::tree_drop::DropAt::Into(private);
    assert!(o.ws.update(o.cx, |ws, cx| ws.move_doc_to(b, at, crate::sidebar::Slot::Tree, cx)));
    o.cx.run_until_parked();
    crate::persistence::with_conn(|c| crate::ai_lock_ui::stale_for_tests(c, crate::ai_lock::List::Locked, &[]));
    to_the_check(&mut o);
    let (_, warns) = o.ws.read_with(o.cx, |ws, _| ws.packs.publish_findings());
    assert_eq!(warns.len(), 2, "{warns:?}");
    assert!(warns.iter().any(|w| w.starts_with("\u{201C}Brackets\u{201D} is locked from AI")), "{warns:?}");
}

/// Locked between the check and Publish: the pack's hash is the same,
/// but it's asked about first.
#[gpui::test]
fn a_note_locked_after_the_check_is_asked_about_not_sent(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-locked-after");
    let mut o = open(cx, true, true);
    saved(&mut o);
    to_the_check(&mut o);
    click(o.cx, "publish-permission");
    assert!(ready(&mut o));
    let b = o.brackets;
    set_locked(b, true);
    click(o.cx, "publish-go");
    assert!(o.fake.sent().is_empty(), "not unasked");
    assert_eq!(notice(&mut o).as_deref(), Some("Your notes changed since the check. Look again, then publish."));
    assert_eq!(o.ws.read_with(o.cx, |ws, _| ws.packs.publish_findings()).1.len(), 1);
    assert!(!ready(&mut o));
    click(o.cx, "publish-keep-0");
    click(o.cx, "publish-go");
    assert_eq!(o.fake.sent().len(), 1);
}

/// "Keep it" is for the note it was said of: with the order changed,
/// another locked note in its place is still asked about.
#[gpui::test]
fn keeping_a_locked_note_doesnt_keep_the_one_that_takes_its_place(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-kept-order");
    let mut o = open(cx, true, true);
    let root = o.root;
    saved(&mut o);
    let b = o.brackets;
    set_locked(b, true);
    to_the_check(&mut o);
    click(o.cx, "publish-keep-0");
    click(o.cx, "publish-permission");
    assert!(ready(&mut o));
    // "Areas" goes before Brackets (p2 now), and is locked too.
    let areas = o.ws.update(o.cx, |ws, cx| {
        ws.shared.update(cx, |sh, _| {
            let id = sh.library.create_note("Areas", Some(root)).unwrap();
            assert!(sh.library.move_doc(id, Some(root), 0));
            id
        })
    });
    saved(&mut o);
    set_locked(areas, true);
    click(o.cx, "publish-go");
    assert!(o.fake.sent().is_empty());
    assert!(!ready(&mut o), "Areas isn't kept");
    click(o.cx, "publish-keep-0");
    assert!(ready(&mut o), "Brackets still is");
}

/// A link out to a locked note: its title, an older title and an alias
/// are nowhere in what's sent, and leaving the question unanswered
/// doesn't hold up publishing.
#[gpui::test]
fn a_link_to_a_locked_note_is_sent_without_its_title(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-locked-link");
    let mut o = open(cx, true, true);
    with_locked_link(&mut o);
    to_the_check(&mut o);
    let words = "A link to \u{201C}Exam answers\u{201D}, a note locked from AI. Show its title in the pack?";
    assert_eq!(locked_links(&mut o), [(words.to_string(), false)], "asked once");
    let out = o.ws.read_with(o.cx, |ws, _| ws.packs.publish_links_out());
    assert!(out.iter().all(|l| l == "Brackets \u{2192} a linked note"), "{out:?}");
    click(o.cx, "publish-permission");
    inside_the_sheet(o.cx, &["publish-show-title-0"]);
    assert!(ready(&mut o), "hidden is the safe answer");
    click(o.cx, "publish-go");
    let sent = o.fake.sent();
    assert_eq!(sent.len(), 1);
    let all = sent_text(&sent[0]);
    for private in ["Exam answers", "Stolen paper", "cheat sheet"] {
        assert!(!all.contains(private), "{private}: {all}");
    }
    assert!(all.contains("See a linked note, a linked note, a linked note, a linked note."), "{all}");
}

/// A yes brings the link's text back, Undo hides it again, and the
/// answer is kept while Show looks at a note.
#[gpui::test]
fn a_yes_shows_the_locked_notes_title_and_can_be_undone(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-locked-link-yes");
    let mut o = open(cx, true, true);
    with_locked_link(&mut o);
    to_the_check(&mut o);
    click(o.cx, "publish-show-title-0");
    assert!(locked_links(&mut o)[0].1);
    inside_the_sheet(o.cx, &["publish-hide-title-0"]);
    click(o.cx, "publish-hide-title-0");
    assert!(!locked_links(&mut o)[0].1, "undone");
    click(o.cx, "publish-show-title-0");
    // The sheet put aside and opened again: the answer is still there.
    o.ws.update_in(o.cx, |ws, window, cx| ws.close_publish(true, window, cx));
    publish(&mut o);
    click(o.cx, "publish-continue");
    assert!(locked_links(&mut o)[0].1, "remembered");
    click(o.cx, "publish-permission");
    click(o.cx, "publish-go");
    let sent = o.fake.sent();
    assert_eq!(sent.len(), 1);
    let all = sent_text(&sent[0]);
    assert!(all.contains("See Exam answers, Stolen paper, cheat sheet, Exam answers."), "{all}");
}

/// The linked note is locked between the check and Publish: its title
/// isn't sent.
#[gpui::test]
fn a_linked_note_locked_after_the_check_isnt_named(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-link-locked-after");
    let mut o = open(cx, true, true);
    let secret = with_locked_link(&mut o);
    set_locked(secret, false);
    to_the_check(&mut o);
    assert!(locked_links(&mut o).is_empty());
    click(o.cx, "publish-permission");
    set_locked(secret, true);
    click(o.cx, "publish-go");
    assert!(o.fake.sent().is_empty());
    assert_eq!(locked_links(&mut o).len(), 1);
    click(o.cx, "publish-go");
    assert!(!sent_text(&o.fake.sent()[0]).contains("Exam answers"));
}

/// In the app itself: a lock with a chat open says both things, one
/// after the other, and the pack's has its page.
#[gpui::test]
fn a_lock_says_the_chats_words_then_the_packs(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-lock-notices");
    let mut o = open(cx, true, true);
    saved(&mut o);
    let r = o.root;
    crate::persistence::write_meta(&super::published_key(ID), &serde_json::json!({ "root": r.0, "title": "Algebra notes" }).to_string());
    o.ws.update(o.cx, |ws, cx| {
        ws.chat.update(cx, |c, _| c.agent_log.push(crate::agent_panel::Line::User("Explain brackets".into())));
        ws.sidebar_open = true;
        ws.row_menu = Some(crate::sidebar::RowMenu {
            row: crate::sidebar::RowKey::Doc(r, crate::sidebar::Slot::Tree),
            pos: gpui::point(gpui::px(120.), gpui::px(120.)),
            corner: gpui::Anchor::TopLeft,
        });
        cx.notify();
    });
    o.cx.run_until_parked();
    click(o.cx, "row-menu-ai-lock");
    let shown = |o: &mut Opened| o.ws.read_with(o.cx, |ws, cx| (ws.editor.read(cx).notice.clone(), ws.editor.read(cx).notice_page.clone()));
    assert_eq!(shown(&mut o), (Some(crate::ai_lock_ui::CHAT_NOTICE.to_string()), None));
    let words = "This note is in your pack \u{201C}Algebra notes\u{201D}; locking doesn\u{2019}t take it out of the pack.";
    assert_eq!(o.ws.read_with(o.cx, |ws, cx| ws.editor.read(cx).waiting_texts()), [words]);
    o.cx.executor().advance_clock(std::time::Duration::from_secs(7));
    o.cx.run_until_parked();
    assert_eq!(shown(&mut o), (Some(words.to_string()), Some(format!("{SERVER}/p/{ID}"))));
}

/// A locked note, or one under it, deleted since: the links to it still
/// show its words in the note, not in what's sent. Nothing is asked.
#[gpui::test]
fn a_link_to_a_deleted_locked_note_is_sent_without_its_words(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-locked-deleted");
    let mut o = open(cx, true, true);
    let secret = with_locked_link(&mut o);
    let b = o.brackets;
    // "Paper two", locked only by the note above it; "Open one", never locked.
    o.ws.update(o.cx, |ws, cx| {
        ws.shared.update(cx, |sh, _| {
            let under = sh.library.create_note("Paper two", Some(secret)).unwrap();
            let plain = sh.library.create_note("Open one", None).unwrap();
            let mut t = text("Also ");
            for id in [under, plain] {
                let url = learning_skills_core::links::NoteLink::note(sh.library.slug(id).unwrap()).url();
                t.text.push(&sh.library.get(id).unwrap().title.text.clone(), learning_skills_core::Marks { link: Some(url), ..Default::default() });
                t.text.push(" and ", Default::default());
            }
            sh.library.get_mut(b).unwrap().blocks.push(t);
            crate::persistence::save_changes(&mut sh.library);
            sh.library.remove(secret);
            sh.library.remove(plain);
            crate::persistence::save_changes(&mut sh.library);
        })
    });
    to_the_check(&mut o);
    assert!(locked_links(&mut o).is_empty(), "not offered");
    click(o.cx, "publish-permission");
    click(o.cx, "publish-go");
    let sent = o.fake.sent();
    assert_eq!(sent.len(), 1);
    let all = sent_text(&sent[0]);
    for private in ["Exam answers", "Stolen paper", "cheat sheet", "Paper two"] {
        assert!(!all.contains(private), "{private}: {all}");
    }
    assert!(all.contains("Also a linked note and Open one and"), "{all}");
}

fn field_text(o: &mut Opened, name: &str) -> String {
    o.ws.read_with(o.cx, |ws, cx| ws.packs.publish_field(name).unwrap().read(cx).text().to_string())
}

/// The pack's title starts from the note's, without the locked note it
/// names; empty, never the raw one, if the locks can't be read.
#[gpui::test]
fn the_packs_title_doesnt_start_with_a_locked_notes(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-locked-title");
    let mut o = open(cx, true, true);
    with_locked_link(&mut o);
    let root = o.root;
    o.ws.update(o.cx, |ws, cx| ws.shared.update(cx, |sh, _| {
        sh.library.get_mut(root).unwrap().title = learning_skills_core::RichText::plain("Revision for [[Exam answers]]");
        sh.library.mark_dirty(root);
        crate::persistence::save_changes(&mut sh.library);
    }));
    unreadable(true);
    publish(&mut o);
    unreadable(false);
    assert_eq!(field_text(&mut o, "title"), "");
    o.ws.update_in(o.cx, |ws, window, cx| ws.close_publish(false, window, cx));
    to_the_check(&mut o);
    assert_eq!(field_text(&mut o, "title"), "Revision for a linked note");
    click(o.cx, "publish-permission");
    click(o.cx, "publish-go");
    let all = sent_text(&o.fake.sent()[0]);
    assert!(!all.contains("Exam answers"), "{all}");
}

/// The details typed (or sent before the lock) name a locked note the
/// pack links to: asked about, not sent unasked.
#[gpui::test]
fn details_that_name_a_locked_note_are_asked_about(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-locked-details");
    let mut o = open(cx, true, true);
    with_locked_link(&mut o);
    publish(&mut o);
    type_in(&mut o, "title", "Practice for exam answers");
    type_in(&mut o, "description", "Brackets.");
    type_in(&mut o, "author", "Sam K.");
    click(o.cx, "publish-subject-maths");
    click(o.cx, "publish-continue");
    let asked = o.ws.read_with(o.cx, |ws, _| ws.packs.publish_findings()).1;
    assert_eq!(asked, ["The pack\u{2019}s details name \u{201C}Exam answers\u{201D}, a note locked from AI. Publish them anyway?"]);
    click(o.cx, "publish-permission");
    click(o.cx, "publish-go");
    assert!(o.fake.sent().is_empty(), "not before an answer");
    click(o.cx, "publish-keep-0");
    click(o.cx, "publish-go");
    assert_eq!(o.fake.sent().len(), 1);
}

/// The same for a locked title shown without what Markdown takes for
/// marks, typed as it's written.
#[gpui::test]
fn details_that_name_a_locked_note_as_its_written_are_asked_about(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-locked-details-raw");
    let mut o = open(cx, true, true);
    let secret = with_locked_link(&mut o);
    o.ws.update(o.cx, |ws, cx| ws.shared.update(cx, |sh, _| {
        sh.library.get_mut(secret).unwrap().title = learning_skills_core::RichText::plain("unit_3_answers ");
        sh.library.mark_dirty(secret);
        crate::persistence::save_changes(&mut sh.library);
    }));
    publish(&mut o);
    type_in(&mut o, "description", "Goes with unit_3_answers.");
    type_in(&mut o, "author", "Sam K.");
    click(o.cx, "publish-subject-maths");
    click(o.cx, "publish-continue");
    assert_eq!(o.ws.read_with(o.cx, |ws, _| ws.packs.publish_findings()).1.len(), 1);
}

/// Two locked notes share a title: a yes to one leaves the other's
/// question, as its link stays hidden.
#[gpui::test]
fn a_yes_to_one_of_two_locked_notes_with_one_title_asks_about_the_other(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-locked-twins");
    let mut o = open(cx, true, true);
    with_locked_link(&mut o);
    let twin = o.ws.update(o.cx, |ws, cx| ws.shared.update(cx, |sh, _| {
        let id = sh.library.create_note("Exam answers", None).unwrap();
        crate::persistence::save_changes(&mut sh.library);
        id
    }));
    set_locked(twin, true);
    to_the_check(&mut o);
    assert_eq!(locked_links(&mut o).len(), 1);
    click(o.cx, "publish-show-title-0");
    assert_eq!(locked_links(&mut o).iter().map(|l| l.1).collect::<Vec<_>>(), [true, false]);
    click(o.cx, "publish-show-title-1");
    assert_eq!(locked_links(&mut o).iter().map(|l| l.1).collect::<Vec<_>>(), [true, true]);
}

/// Ready to go; then, before the upload is over, `then` in one go.
fn publish_and(o: &mut Opened, then: impl FnOnce(&mut Workspace, &mut gpui::Window, &mut gpui::Context<Workspace>)) {
    to_the_check(o);
    click(o.cx, "publish-permission");
    assert!(ready(o));
    o.ws.update_in(o.cx, |ws, window, cx| {
        ws.publish_go(window, cx);
        then(ws, window, cx);
    });
    o.cx.run_until_parked();
}

fn in_packs(o: &mut Opened, id: DocId) -> Vec<String> {
    let mut packs = vec![];
    crate::persistence::with_conn(|c| packs = o.ws.read_with(o.cx, |ws, cx| super::published_with_in(c, ws.lib(cx), id).into_iter().filter(|p| !p.under).map(|p| p.title).collect()));
    packs
}

fn toast(o: &mut Opened) -> Option<String> {
    o.ws.read_with(o.cx, |ws, _| ws.packs.toast_text())
}

fn app_notice(o: &mut Opened) -> Option<String> {
    o.ws.read_with(o.cx, |ws, cx| ws.editor.read(cx).notice.clone())
}

/// The sheet closed during "Publishing…": the pack is remembered all the
/// same, so a lock later says it's in it, and it's said to be published.
#[gpui::test]
fn a_sheet_closed_while_publishing_still_records_the_pack(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-closed");
    let mut o = open(cx, true, true);
    saved(&mut o);
    publish_and(&mut o, |ws, window, cx| ws.close_publish(false, window, cx));
    assert_eq!(o.fake.sent().len(), 1);
    let b = o.brackets;
    assert_eq!(in_packs(&mut o, b), ["Algebra"]);
    assert_eq!(toast(&mut o).as_deref(), Some("Published \u{201C}Algebra\u{201D}. 2 notes."));
    assert_eq!(crate::persistence::read_meta(super::AUTHOR_KEY).as_deref(), Some("Sam K."));
    assert_eq!(app_notice(&mut o), None, "nothing was locked");
}

/// Another note's sheet opened meanwhile, "Geometry": it stays as it is.
fn publish_then_another(o: &mut Opened) -> DocId {
    let other = o.ws.update(o.cx, |ws, cx| ws.shared.update(cx, |sh, _| sh.library.create_note("Geometry", None).unwrap()));
    saved(o);
    publish_and(o, |ws, window, cx| {
        ws.close_publish(false, window, cx);
        ws.open_publish(other, window, cx);
    });
    assert_eq!(o.fake.sent().len(), 1);
    assert_eq!(field_text(o, "title"), "Geometry", "its own sheet, still open");
    assert_eq!(notice(o), None);
    assert!(o.ws.read_with(o.cx, |ws, _| ws.packs.publish.as_ref().is_some_and(|p| !p.busy)));
    assert!(in_packs(o, other).is_empty());
    other
}

#[gpui::test]
fn a_sheet_opened_while_another_is_published_isnt_taken_for_it(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-two");
    let mut o = open(cx, true, true);
    publish_then_another(&mut o);
    let r = o.root;
    assert_eq!(in_packs(&mut o, r), ["Algebra"]);
}

#[gpui::test]
fn a_pack_that_fails_after_its_sheet_was_closed_is_said(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-two-fail");
    let mut o = open(cx, true, true);
    *o.fake.fail.lock().unwrap() = Some(PackError::NoAnswer);
    publish_then_another(&mut o);
    let r = o.root;
    assert!(o.ws.read_with(o.cx, |ws, cx| super::published_from_here(ws.lib(cx), ID).is_none()));
    assert_eq!(in_packs(&mut o, r), ["Algebra"], "it may be online");
    assert_eq!(toast(&mut o), None);
    let said = app_notice(&mut o).expect("said without its sheet");
    assert_eq!(said, "No clear answer came from the server, so \u{201C}Algebra\u{201D} may or may not be published. Try again in a minute.");
}

/// Its own sheet opened again before it's sent: no second pack.
#[gpui::test]
fn the_same_notes_arent_published_twice_at_once(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-twice");
    let mut o = open(cx, true, true);
    let root = o.root;
    // Put aside by Show, and back: still being sent.
    publish_and(&mut o, |ws, window, cx| {
        ws.close_publish(true, window, cx);
        ws.open_publish(root, window, cx);
        assert!(ws.packs.publish.as_ref().unwrap().busy);
        ws.publish_continue(cx);
        ws.publish_go(window, cx);
        // A new sheet for the same notes: told to wait.
        ws.close_publish(false, window, cx);
        ws.open_publish(root, window, cx);
        ws.packs.publish_field("author").unwrap().update(cx, |f, cx| f.set_text("Sam K.", cx));
        ws.publish_continue(cx);
        ws.packs.publish.as_mut().unwrap().permission = true;
        ws.publish_go(window, cx);
        assert!(ws.packs.publish_notice().is_some_and(|n| n.contains("still being published")), "{:?}", ws.packs.publish_notice());
    });
    assert_eq!(o.fake.sent().len(), 1);
    assert_eq!(step(&mut o), Some("check"), "the new sheet stays");
    // Now it would be a second pack: it updates the first instead.
    assert_eq!(o.ws.read_with(o.cx, |ws, _| ws.packs.publish_update_of()).as_deref(), Some(ID));
    assert!(notice(&mut o).is_some_and(|n| n.contains("just published")), "{:?}", notice(&mut o));
    click(o.cx, "publish-go");
    assert_eq!(o.fake.sent().iter().map(|s| s.into.clone()).collect::<Vec<_>>(), [None, Some(ID.to_string())]);
}

/// Its window closed during "Publishing…", another still open: that one
/// says it, the late lock too. The same notes can't go from it meanwhile.
#[gpui::test]
fn a_window_closed_while_publishing_leaves_it_to_the_other(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-window-closed");
    let mut second = cx.clone();
    let mut o = open(cx, true, true);
    saved(&mut o);
    let (b, bcx) = second.add_window_view(Workspace::new_in);
    bcx.run_until_parked();
    let (root, brackets) = (o.root, o.brackets);
    publish_and(&mut o, |_, window, cx| {
        assert!(super::sending(root, cx), "known to every window");
        set_locked(brackets, true);
        window.remove_window();
    });
    bcx.run_until_parked();
    assert_eq!(o.fake.sent().len(), 1);
    b.read_with(bcx, |ws, cx| {
        assert_eq!(ws.packs.toast_text().as_deref(), Some("Published \u{201C}Algebra\u{201D}. 2 notes."));
        assert!(ws.editor.read(cx).notice.as_deref().is_some_and(|n| n.starts_with("\u{201C}Brackets\u{201D} was locked while")), "{:?}", ws.editor.read(cx).notice);
        assert!(!super::sending(root, cx), "over");
    });
}

/// A note locked while its pack is sent: it's in the pack, and that's
/// said. One asked about and kept isn't said again.
#[gpui::test]
fn a_note_locked_while_its_pack_is_sent_is_said(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-locked-meanwhile");
    let mut o = open(cx, true, true);
    saved(&mut o);
    let b = o.brackets;
    publish_and(&mut o, |_, _, _| set_locked(b, true));
    assert_eq!(o.fake.sent().len(), 1);
    assert_eq!(app_notice(&mut o).as_deref(), Some("\u{201C}Brackets\u{201D} was locked while \u{201C}Algebra\u{201D} was being published; locking doesn\u{2019}t take it out of the pack."));
    assert_eq!(o.ws.read_with(o.cx, |ws, cx| ws.editor.read(cx).notice_page.clone()), Some(format!("{SERVER}/p/{ID}")));
}

#[gpui::test]
fn a_locked_note_kept_in_the_pack_isnt_said_again(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-locked-kept");
    let mut o = open(cx, true, true);
    saved(&mut o);
    set_locked(o.brackets, true);
    to_the_check(&mut o);
    click(o.cx, "publish-keep-0");
    click(o.cx, "publish-permission");
    click(o.cx, "publish-go");
    assert_eq!(o.fake.sent().len(), 1);
    assert_eq!(app_notice(&mut o), None);
}

/// The details name a locked note that was deleted, which the pack still
/// links to: asked about, as one that's here is.
#[gpui::test]
fn details_that_name_a_deleted_locked_note_are_asked_about(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-deleted-details");
    let mut o = open(cx, true, true);
    let secret = with_locked_link(&mut o);
    o.ws.update(o.cx, |ws, cx| ws.shared.update(cx, |sh, _| {
        sh.library.remove(secret);
        crate::persistence::save_changes(&mut sh.library);
    }));
    publish(&mut o);
    type_in(&mut o, "title", "Practice for exam answers");
    type_in(&mut o, "description", "Brackets.");
    type_in(&mut o, "author", "Sam K.");
    click(o.cx, "publish-continue");
    let asked = o.ws.read_with(o.cx, |ws, _| ws.packs.publish_findings()).1;
    assert_eq!(asked, ["The pack\u{2019}s details name \u{201C}Exam answers\u{201D}, a deleted note locked from AI. Publish them anyway?"]);
    click(o.cx, "publish-permission");
    assert!(!ready(&mut o));
    click(o.cx, "publish-keep-0");
    assert!(ready(&mut o));
}

fn my_row(d: &Detail) -> learning_skills_net::packs::MyPack {
    learning_skills_net::packs::MyPack {
        id: d.id.clone(),
        title: d.title.clone(),
        version: d.version,
        created_at: 1,
        updated_at: 1,
        listed: true,
        listed_from: 1,
        downloads: 0,
        downloads_latest: 0,
        sha256: Some(d.sha256.clone()),
        state: Default::default(),
        waiting: None,
        refused: None,
    }
}

/// What was sent as `sent`, online as pack `id`.
fn put_online(o: &Opened, id: &str, sent: usize) {
    let s = &o.fake.sent()[sent];
    let m = s.pack.manifest.meta.clone();
    o.fake.online.lock().unwrap().push(Detail {
        id: id.into(),
        version: 1,
        versions: vec![1],
        title: m.title,
        description: m.description,
        subject: m.subject,
        exam: m.exam,
        language: m.language,
        tags: m.tags,
        licence: m.licence,
        author: m.author,
        sha256: s.sha256.clone(),
        bytes: 1,
        pictures: 0,
        first_notes: vec![],
        notes: vec![],
        downloads: 0,
        created_at: 1,
        updated_at: 1,
        listed: true,
        downloads_by_version: None,
        author_id: None,
    });
}

fn my_packs(o: &mut Opened) {
    o.ws.update_in(o.cx, |ws, window, cx| ws.open_my_packs(window, cx));
    o.cx.run_until_parked();
    o.ws.update_in(o.cx, |ws, window, cx| ws.close_my_packs(window, cx));
}

/// The tries kept until the server answers.
fn unsure() -> Vec<serde_json::Value> {
    let mut rows: Vec<String> = vec![];
    crate::persistence::with_conn(|c| {
        let mut q = c.prepare("SELECT value FROM meta WHERE key LIKE 'packs.sent-from.%'").unwrap();
        rows = q.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
    });
    rows.iter().map(|v| serde_json::from_str(v).unwrap()).collect()
}

fn recorded(o: &mut Opened, id: &str) -> Option<serde_json::Value> {
    o.ws.read_with(o.cx, |ws, cx| super::published_from_here(ws.lib(cx), id).map(|(_, v)| v))
}

/// Sent, and no answer (the app quit, or the network went): remembered
/// from before it goes, until My packs shows it's online.
#[gpui::test]
fn a_pack_sent_without_an_answer_is_remembered_until_my_packs_shows_it(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-unsure");
    let mut o = open(cx, true, true);
    saved(&mut o);
    let b = o.brackets;
    *o.fake.fail.lock().unwrap() = Some(PackError::NoAnswer);
    publish_and(&mut o, |ws, _, cx| {
        assert_eq!(unsure().len(), 1, "before it goes");
        let mut packs = vec![];
        crate::persistence::with_conn(|c| packs = super::published_with_in(c, ws.lib(cx), b));
        assert_eq!(packs.len(), 1);
        assert!(super::not_on_its_way(packs, cx).is_empty(), "a lock now is said when it's over");
    });
    assert!(notice(&mut o).is_some_and(|n| n.contains("may or may not be published")), "{:?}", notice(&mut o));
    let kept = unsure();
    let mut keys: Vec<&str> = kept[0].as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort();
    assert_eq!(keys, ["at", "into", "notes", "root", "sha256", "title"], "nothing else of the pack or the account");
    // An older build takes everything under that key for a pack online.
    let mut old = 1;
    crate::persistence::with_conn(|c| old = c.query_row("SELECT count(*) FROM meta WHERE key LIKE 'packs.published.%'", [], |r| r.get(0)).unwrap());
    assert_eq!(old, 0);

    // Not in My packs, or only one with its title: still not known.
    put_online(&o, "pk_0000000000000000000000000000000c", 0);
    o.fake.online.lock().unwrap()[0].sha256 = "c".repeat(64);
    my_packs(&mut o);
    assert_eq!(unsure().len(), 1);
    assert!(recorded(&mut o, "pk_0000000000000000000000000000000c").is_none());
    // There it is: as if the answer had come.
    put_online(&o, ID, 0);
    my_packs(&mut o);
    assert!(unsure().is_empty());
    let v = recorded(&mut o, ID).expect("remembered");
    assert_eq!((v["title"].as_str(), v["subject"].as_str(), v["notes"].as_array().map(Vec::len)), (Some("Algebra"), Some("maths"), Some(2)));
    assert_eq!(in_packs(&mut o, b), ["Algebra"]);
    assert_eq!(o.fake.sent().len(), 1, "nothing was sent again");
}

/// Tried again, and taken: the server answers with the first one if it
/// had it, so nothing is left unclear.
#[gpui::test]
fn a_try_that_is_taken_settles_the_one_before(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-unsure-again");
    let mut o = open(cx, true, true);
    saved(&mut o);
    *o.fake.fail.lock().unwrap() = Some(PackError::NoAnswer);
    publish_and(&mut o, |_, _, _| ());
    assert_eq!(unsure().len(), 1);
    click(o.cx, "publish-retry");
    let sent = o.fake.sent();
    assert_eq!((sent.len(), sent[0].sha256 == sent[1].sha256), (2, true), "the same pack, which the server knows by its hash");
    assert!(unsure().is_empty());
    assert!(recorded(&mut o, ID).is_some());
}

/// A refusal is an answer, and signed out it never went.
#[gpui::test]
fn a_pack_that_was_refused_or_never_left_isnt_remembered(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-refused-unsure");
    let mut o = open(cx, true, true);
    saved(&mut o);
    for (i, no) in [PackError::Offline, PackError::Busy, PackError::RetryLater, PackError::TooBig("too big".into())].into_iter().enumerate() {
        *o.fake.fail.lock().unwrap() = Some(no);
        publish_and(&mut o, |ws, window, cx| ws.close_publish(false, window, cx));
        assert_eq!(o.fake.sent().len(), i + 1);
        assert!(unsure().is_empty());
    }
    publish_and(&mut o, |_, _, cx| crate::packs_ui::backend(cx).unwrap().tokens.clear().unwrap());
    assert_eq!(o.fake.sent().len(), 4);
    assert!(unsure().is_empty());
}

#[gpui::test]
fn a_pack_without_an_answer_is_forgotten_after_30_days_or_with_its_pack(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-unsure-end");
    let mut o = open(cx, true, true);
    saved(&mut o);
    let r = o.root;
    let slug = o.ws.read_with(o.cx, |ws, cx| ws.lib(cx).slug(r).unwrap().to_string());
    let keep = |ago: i64, into: Option<&str>| {
        let v = serde_json::json!({ "root": r.0, "notes": [slug], "title": "Algebra", "sha256": "abc", "into": into, "at": crate::persistence::now() - ago });
        crate::persistence::write_meta(&format!("packs.sent-from.{}.1", r.0), &v.to_string());
    };
    keep(super::UNSURE_FOR - 60, None);
    assert_eq!(in_packs(&mut o, r), ["Algebra"]);
    keep(super::UNSURE_FOR + 1, None);
    assert!(in_packs(&mut o, r).is_empty());
    assert!(unsure().is_empty(), "gone, not left empty");
    // An update of a pack that's unpublished since.
    keep(5, Some(ID));
    super::forget_published("pk_1", None);
    assert_eq!(unsure().len(), 1);
    super::forget_published(ID, None);
    assert!(unsure().is_empty());
    // A new one, unpublished in My packs before it was settled.
    keep(5, None);
    super::forget_published(ID, Some("abc"));
    assert!(unsure().is_empty());
}

/// The same words from other notes are the same pack to the server: the
/// notes of both are in it.
#[gpui::test]
fn one_pack_from_two_notes_remembers_both(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-same-words");
    let mut o = open(cx, true, true);
    saved(&mut o);
    let r = o.root;
    crate::persistence::write_meta(&super::published_key(ID), &serde_json::json!({ "root": r.0, "notes": ["another-note"], "title": "Algebra" }).to_string());
    publish_and(&mut o, |_, _, _| ());
    let v = recorded(&mut o, ID).unwrap();
    assert_eq!(v["notes"].as_array().unwrap().len(), 3, "{v}");
}

/// Locked while it was sent, and no answer: said, as what's known.
#[gpui::test]
fn a_late_lock_is_said_without_an_answer_too(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-unsure-lock");
    let mut o = open(cx, true, true);
    saved(&mut o);
    *o.fake.fail.lock().unwrap() = Some(PackError::NoAnswer);
    let b = o.brackets;
    publish_and(&mut o, |_, _, _| set_locked(b, true));
    let said = app_notice(&mut o).expect("said");
    assert!(said.starts_with("\u{201C}Brackets\u{201D} was locked while \u{201C}Algebra\u{201D} was being published. The pack may be online"), "{said}");
}

/// A picture from a website isn't in the pack, and the check says so
/// before anything is sent; the author's note keeps it.
#[gpui::test]
fn a_web_picture_is_said_to_be_left_out(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-web-picture");
    let mut o = open(cx, true, true);
    let b = o.brackets;
    let web = |n: u64, src: &str| Block::new(BlockId(n), BlockKind::Image { src: src.into(), alt: None, width: None });
    let blocks = vec![text("Multiply every term."), web(901, "https://example.org/a.png"), web(902, "https://example.org/b.png"), web(903, "/Users/sam/c.png")];
    o.ws.update(o.cx, |ws, cx| ws.shared.update(cx, |sh, _| sh.library.get_mut(b).unwrap().blocks = blocks.clone()));
    to_the_check(&mut o);
    assert_eq!(
        o.ws.read_with(o.cx, |ws, _| ws.packs.publish_not_included()).as_deref(),
        Some("1 attached file and 2 pictures from the web (only their links)")
    );
    let after = o.ws.read_with(o.cx, |ws, cx| ws.shared.read(cx).library.get(b).unwrap().blocks.clone());
    assert_eq!(after, blocks);
}

// ---- the word filter and the check (docs/design/deploy.md, "When a pack waits for a check") ----

/// A pack that waits for a check says so on a card in the sheet's place,
/// and promises an email only when there's an address for it.
#[gpui::test]
fn a_pack_that_waits_says_so_in_place_of_published(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-held");
    let mut o = open(cx, true, true);
    *o.fake.held.lock().unwrap() = (true, true);
    to_the_check(&mut o);
    click(o.cx, "publish-permission");
    click(o.cx, "publish-go");
    assert!(!drawn(o.cx, "publish-sheet") && drawn(o.cx, "pack-held"));
    let words = |o: &mut Opened| o.ws.read_with(o.cx, |ws, _| ws.packs.held_words()).unwrap();
    assert_eq!(
        words(&mut o),
        [
            "\u{201C}Algebra\u{201D} is waiting for a check",
            "2 notes \u{b7} 0 pictures",
            "A person looks at your pack before others can see it. We\u{2019}ll email you when that\u{2019}s done.",
            "You can keep working on your notes. To take the pack back, open My Packs.",
        ]
    );
    assert!(o.ws.read_with(o.cx, |ws, _| ws.packs.toast.is_none()), "nothing says it's published");
    o.cx.simulate_keystrokes("escape");
    o.cx.run_until_parked();
    assert!(!drawn(o.cx, "pack-held"));

    // No address: no email promised. And My Packs opens from it.
    o.ws.update_in(o.cx, |ws, window, cx| ws.open_held("Algebra".into(), String::new(), true, false, window, cx));
    o.cx.run_until_parked();
    let w = words(&mut o);
    assert!(w[2].contains("The version before it stays up") && w[2].contains("It will show in My Packs") && !w.join(" ").contains("email"), "{w:?}");
    click(o.cx, "pack-held-mine");
    assert!(!drawn(o.cx, "pack-held") && drawn(o.cx, "my-packs-card"));
}

/// An update of a pack that isn't up itself (refused, or waiting): the
/// card promises no version that stays up.
#[gpui::test]
fn an_update_of_a_pack_that_isnt_up_says_nothing_stays_up(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-held-again");
    let mut o = open(cx, true, true);
    *o.fake.held.lock().unwrap() = (true, true);
    to_the_check(&mut o);
    let root = o.ws.read_with(o.cx, |ws, _| ws.packs.publish.as_ref().unwrap().root);
    o.ws.update(o.cx, |ws, cx| ws.publish_becomes_update(root, ID, "Algebra", cx));
    click(o.cx, "publish-permission");
    click(o.cx, "publish-go");
    assert_eq!(o.fake.sent().last().unwrap().into.as_deref(), Some(ID));
    let w = o.ws.read_with(o.cx, |ws, _| ws.packs.held_words()).unwrap().join(" ");
    assert!(!w.contains("stays up") && w.contains("take the pack back"), "{w}");
}

/// A listed word in a line everyone sees: back to the details, that
/// field marked, the server's words above the buttons; then as before.
#[gpui::test]
fn a_word_in_the_title_goes_back_to_the_title(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("publish-word");
    let mut o = open(cx, true, true);
    to_the_check(&mut o);
    click(o.cx, "publish-permission");
    let said = "The title has a word that can't be in a public pack: \u{201C}example\u{201D}. Change it and publish again.";
    *o.fake.fail.lock().unwrap() = Some(PackError::Word { field: "title".into(), message: said.into() });
    click(o.cx, "publish-go");
    assert_eq!((step(&mut o), notice(&mut o).as_deref()), (Some("details"), Some(said)));
    let marked = |o: &mut Opened| o.ws.read_with(o.cx, |ws, _| ws.packs.publish_bad_field());
    assert_eq!(marked(&mut o).as_deref(), Some("title"));

    type_in(&mut o, "title", "Brackets and more");
    click(o.cx, "publish-continue");
    assert_eq!((step(&mut o), marked(&mut o), notice(&mut o)), (Some("check"), None, None));
    click(o.cx, "publish-go");
    assert_eq!(o.fake.sent().last().unwrap().pack.manifest.meta.title, "Brackets and more");
    assert!(!drawn(o.cx, "publish-sheet"));
}
