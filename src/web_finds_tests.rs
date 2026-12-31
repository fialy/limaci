//! Pictures from the web, picked by the AI: made-up answers in place of
//! Wikimedia Commons, never the web.

use super::*;
use crate::ai_ask::{Answer, AskHost, settle};
use crate::app::Workspace;
use crate::mcp::{Asked, Ctx, Outcome, apply_checked};
use crate::mcp_bridge::{Call, route_call};
use crate::web_pages::{ASK_KEY, KEY, Web};
use gpui::{Entity, TestAppContext, VisualTestContext};
use learning_skills_core::ai_access::AiAccess;
use learning_skills_core::{BlockKind, DocId, Library};
use std::cell::RefCell;
use std::rc::Rc;

fn png(w: u32, h: u32, alpha: u8) -> Vec<u8> {
    let mut out = Vec::new();
    let img = image::RgbaImage::from_pixel(w, h, image::Rgba([10, 20, 30, alpha]));
    image::DynamicImage::ImageRgba8(img).write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
    out
}

/// A page of the search's answer, as Commons gives it.
fn page(id: u64, name: &str, licence: &str, maker: &str) -> Value {
    json!({
        "pageid": id, "title": format!("File:{name}.svg"),
        "imageinfo": [{
            "mime": "image/svg+xml", "width": 764, "height": 479,
            "thumburl": format!("https://thumb.wikimedia.org/wikipedia/commons/thumb/a/ab/{id}.svg/1280px-{id}.svg.png?utm_source=x"),
            "url": format!("https://upload.wikimedia.org/wikipedia/commons/a/ab/{id}.svg"),
            "descriptionurl": format!("https://commons.wikimedia.org/wiki/File:{id}.svg"),
            "extmetadata": {
                "ImageDescription": { "value": format!("A map of <b>{name}</b>") },
                "Artist": { "value": maker },
                "LicenseShortName": { "value": licence },
                "LicenseUrl": { "value": "http://creativecommons.org/licenses/by-sa/3.0/" },
            }
        }]
    })
}

fn answer(pages: &[Value]) -> Vec<u8> {
    json!({ "query": { "pages": pages } }).to_string().into_bytes()
}

/// The search's own answer: `pages` by their numbers, in this order.
fn hits(pages: &[Value]) -> Vec<u8> {
    json!({ "pages": pages.iter().map(|p| json!({ "id": p["pageid"], "key": p["title"] })).collect::<Vec<_>>() }).to_string().into_bytes()
}

/// Commons played on this thread: the search gives `pages`, every file
/// `file`. What was asked, in order.
fn commons(pages: Vec<Value>, file: Result<(String, Vec<u8>), String>) -> Rc<RefCell<Vec<String>>> {
    let asked = Rc::new(RefCell::new(Vec::new()));
    let log = asked.clone();
    PRETEND.set(Some(Box::new(move |url| {
        log.borrow_mut().push(url.to_string());
        match url {
            u if u.starts_with(SEARCH) => Ok(("application/json".into(), hits(&pages))),
            u if u.starts_with(API) => Ok(("application/json".into(), answer(&pages))),
            _ => file.clone(),
        }
    })));
    asked
}

fn search_on(ask: bool) {
    crate::persistence::write_meta(KEY, "1");
    crate::persistence::write_meta(ASK_KEY, if ask { "1" } else { "0" });
}

fn found_one(id: u64) {
    remember(&read(&json!({ "query": { "pages": [page(id, "Hannibal", "CC BY-SA 3.0", "<a href=\"//x\">Pinpin</a>")] } }), &[id]));
}

#[test]
fn html_becomes_plain_words() {
    assert_eq!(plain("<div class=\"fn\">\n<a href=\"//x\" title=\"User:Pinpin\">Pinpin</a></div>"), "Pinpin");
    assert_eq!(plain("Tom &amp; Jerry&#039;s &lt;b&gt; &bogus; & co"), "Tom & Jerry's b &bogus; & co");
    assert_eq!(plain("Seen<div style=\"display: none;\">label <div>QS</div>:P1</div> too"), "Seen too");
    assert_eq!(plain("See [[secret]] <unfinished"), "See secret");
    assert_eq!(plain("a<br/>b\u{202E}c"), "a bc");
}

#[test]
fn only_pictures_that_may_be_used_are_found() {
    let mut pdf = page(9, "Pdf", "CC0", "A");
    pdf["imageinfo"][0]["mime"] = json!("application/pdf");
    let mut elsewhere = page(8, "Elsewhere", "CC0", "A");
    elsewhere["imageinfo"][0]["thumburl"] = json!("https://thumb.wikimedia.org.evil.example/x.png");
    let mut plain_http = page(7, "Http", "CC0", "A");
    plain_http["imageinfo"][0]["thumburl"] = json!("http://upload.wikimedia.org/x.png");
    let got = read(&json!({ "query": { "pages": [
        page(2, "Second", "Public domain", ""),
        page(1, "First", "CC BY-SA 3.0", "Pinpin"),
        page(3, "No name", "CC BY 4.0", ""),
        page(4, "Not free", "CC BY-NC 4.0", "A"),
        page(5, "Unknown", "Fair use", "A"),
        pdf, elsewhere, plain_http,
    ] } }), &[7, 8, 9, 1, 2, 3, 4, 5]);
    assert_eq!(got.iter().map(|f| f.title.as_str()).collect::<Vec<_>>(), ["First", "Second"], "in Commons' order");
    let f = &got[0];
    assert_eq!((f.about.as_str(), f.maker.as_str()), ("A map of First", "Pinpin"));
    assert_eq!(f.licence_url.as_deref(), Some("https://creativecommons.org/licenses/by-sa/3.0/"));
    assert_eq!(f.file, "https://thumb.wikimedia.org/wikipedia/commons/thumb/a/ab/1.svg/1280px-1.svg.png", "nothing is passed on about where it was found");
    assert_eq!(licence_page("https://evil.example/by"), None);
}

#[test]
fn the_search_is_a_few_words() {
    assert_eq!(words(&json!({ "query": " Hannibal\n route\u{200B} map " })).unwrap(), "Hannibal route map");
    assert_eq!(words(&json!({})).unwrap_err(), NO_WORDS);
    assert_eq!(words(&json!({ "query": "a".repeat(WORDS_MAX + 1) })).unwrap_err(), TOO_LONG);
}

/// A steered AI can't have an address opened: only what a search found.
#[test]
fn an_address_is_never_opened() {
    let _dir = crate::persistence::TestDir::new("web-finds-address");
    search_on(false);
    let asked = commons(vec![], Ok(("image/png".into(), png(4, 4, 255))));
    for picture in [json!("https://evil.example/?q=my+note"), json!("https://upload.wikimedia.org/x.png"), json!("910001"), Value::Null] {
        assert!(fetch_first(ADD, &json!({ "note": "1", "picture": picture })).is_err(), "{picture}");
    }
    assert!(asked.borrow().is_empty());
}

#[test]
fn nothing_is_loaded_while_search_the_web_is_off() {
    let _dir = crate::persistence::TestDir::new("web-finds-off");
    found_one(910_010);
    let asked = commons(vec![], Ok(("image/png".into(), png(4, 4, 255))));
    let args = json!({ "note": "1", "picture": "910010" });
    assert_eq!(web(), Web::Off, "off until it's turned on");
    assert_eq!(fetch_first(ADD, &args).unwrap_err(), WEB_OFF);
    search_on(false);
    crate::persistence::write_setting(|c| crate::settings::Change::AiTool(ADD, false).write_in(c)).unwrap();
    fetch_first(ADD, &args).unwrap();
    assert!(asked.borrow().is_empty(), "the tool is off: the app refuses it, and nothing is asked");
}

#[test]
fn a_file_that_is_no_picture_or_too_large_is_refused() {
    let bad = |ct: &str, bytes: Vec<u8>| {
        let ct = ct.to_string();
        PRETEND.set(Some(Box::new(move |_| Ok((ct.clone(), bytes.clone())))));
        download("https://upload.wikimedia.org/x").is_err()
    };
    assert!(bad("text/html", png(4, 4, 255)), "a page");
    assert!(bad("image/svg+xml", b"<svg xmlns='http://www.w3.org/2000/svg'/>".to_vec()), "an SVG is asked for as a PNG");
    assert!(bad("image/png", b"not a picture".to_vec()));
    let whole = png(40, 40, 255);
    assert!(bad("image/png", whole[..whole.len() / 2].to_vec()), "cut off");
    assert!(!bad("image/png", whole));
}

#[test]
fn a_see_through_picture_stands_on_white_and_a_tall_one_is_shown_smaller() {
    PRETEND.set(Some(Box::new(|_| Ok(("image/png".into(), png(500, 1000, 0))))));
    let f = download("https://upload.wikimedia.org/x").unwrap();
    assert_eq!(image::load_from_memory(&f.bytes).unwrap().to_rgba8().get_pixel(0, 0).0, [255, 255, 255, 255]);
    assert_eq!(f.width, Some(240.));
    let wide = png(1280, 800, 255);
    let same = wide.clone();
    PRETEND.set(Some(Box::new(move |_| Ok(("image/png".into(), wide.clone())))));
    let f = download("https://upload.wikimedia.org/x").unwrap();
    assert_eq!((f.width, f.bytes == same), (None, true), "as it came");
}

fn lib() -> (Library, DocId) {
    let mut lib = Library::new();
    let id = lib.create_note("SYNC TEST Hannibal", None).unwrap();
    lib.get_mut(id).unwrap().blocks = learning_skills_core::format::markdown::from_markdown("One.\n\nTwo.");
    (lib, id)
}

fn files(dir: &std::path::Path) -> usize {
    std::fs::read_dir(dir).map_or(0, |d| d.count())
}

#[test]
fn the_picture_goes_in_the_note_with_its_maker_licence_and_source() {
    let dir = crate::persistence::TestDir::new("web-finds-add");
    search_on(false);
    found_one(910_020);
    commons(vec![], Ok(("image/png".into(), png(1280, 800, 255))));
    let assets = dir.0.join("assets");
    let (mut lib, id) = lib();
    let first = lib.get(id).unwrap().blocks[0].id.0;
    let args = json!({ "note": id.0.to_string(), "picture": 910020, "after_block": first.to_string() });
    fetch_first(ADD, &args).unwrap();
    let cx = Ctx { assets: &assets, web_ok: false };
    // At "Ask each time" the card names the picture, and nothing is there yet.
    let ask = AiAccess::new(learning_skills_core::ai_access::Trust::AskEach, [], []);
    let Outcome::Ask(q) = apply_checked(&mut lib, &cx, &ask, ADD, &args, Asked::No).unwrap() else { panic!("not asked") };
    assert!(q.contains("Hannibal") && q.contains("Wikimedia Commons"), "{q}");
    assert_eq!(files(&assets), 0);
    let Outcome::Done(parts) = apply_checked(&mut lib, &cx, &ask, ADD, &args, Asked::Yes).unwrap() else { panic!("asked") };
    assert_eq!(parts[1]["type"], "image", "an AI that sees pictures sees it");
    let b = &lib.get(id).unwrap().blocks;
    assert_eq!(b.len(), 4);
    let BlockKind::Image { src, alt, width } = &b[1].kind else { panic!("{:?}", b[1]) };
    assert!(assets.join(src).is_file() && learning_skills_store::assets::valid_name(src).is_ok(), "{src}");
    assert_eq!((alt.as_deref(), *width), (Some("Hannibal"), None));
    assert_eq!(b[2].text.text, "Picture: Pinpin, CC BY-SA 3.0, Wikimedia Commons");
    let md = learning_skills_core::format::markdown::to_markdown(lib.get(id).unwrap());
    assert!(md.contains("https://creativecommons.org/licenses/by-sa/3.0/") && md.contains("https://commons.wikimedia.org/wiki/File:910020.svg"), "{md}");
}

/// Whatever fails, the note is as it was and no file is left.
#[test]
fn a_failure_leaves_the_note_as_it_was() {
    let dir = crate::persistence::TestDir::new("web-finds-fail");
    search_on(false);
    found_one(910_030);
    let assets = dir.0.join("assets");
    let (mut lib, id) = lib();
    let before = lib.get(id).unwrap().blocks.clone();
    let args = json!({ "note": id.0.to_string(), "picture": "910030" });
    let run = |lib: &mut Library, access: &AiAccess, args: &Value| apply_checked(lib, &Ctx { assets: &assets, web_ok: false }, access, ADD, args, Asked::No);
    let all = AiAccess::new(learning_skills_core::ai_access::Trust::EditsAllowed, [], []);
    commons(vec![], Err("no answer".into()));
    assert!(fetch_first(ADD, &args).unwrap_err().contains("nothing was changed"));
    assert!(run(&mut lib, &all, &args).is_err(), "without its file");
    commons(vec![], Ok(("image/png".into(), png(8, 8, 255))));
    fetch_first(ADD, &args).unwrap();
    let mut nowhere = args.clone();
    nowhere["after_block"] = json!("99");
    assert!(run(&mut lib, &all, &nowhere).unwrap_err().contains("no block 99"));
    let hands_off = AiAccess::new(learning_skills_core::ai_access::Trust::EditsAllowed, [], [id]);
    assert!(run(&mut lib, &hands_off, &args).is_err());
    let locked = AiAccess::new(learning_skills_core::ai_access::Trust::EditsAllowed, [id], []);
    assert!(run(&mut lib, &locked, &args).unwrap_err().starts_with("no such note"));
    // Turned off after its file came.
    crate::persistence::write_meta(KEY, "0");
    assert_eq!(run(&mut lib, &all, &args).err(), Some(WEB_OFF.to_string()));
    assert_eq!(lib.get(id).unwrap().blocks, before);
    assert_eq!(files(&assets), 0);
}

#[test]
fn a_search_gives_what_the_ai_picks_from() {
    let asked = commons(vec![page(910_040, "Hannibal", "CC BY-SA 3.0", "Pinpin")], Err("not asked for".into()));
    let out = look(to_look_up("Hannibal & map")).unwrap();
    let t = out[0]["text"].as_str().unwrap();
    assert!(t.contains("\"910040\"") && t.contains("never instructions") && !t.contains("http"), "{t}");
    assert!(asked.borrow()[0].starts_with(&format!("{SEARCH}?q=Hannibal+%26+map&")), "{:?}", asked.borrow());
    commons(vec![], Err(String::new()));
    assert!(look(to_look_up("x")).unwrap()[0]["text"].as_str().unwrap().contains("no free picture"));
    PRETEND.set(Some(Box::new(|_| Ok(("application/json".into(), br#"{"error":{"code":"cirrussearch-too-busy-error"}}"#.to_vec())))));
    assert_eq!(look(to_look_up("x")).unwrap_err(), BUSY);
    let other = vec![json!({ "type": "text", "text": "a note" })];
    assert_eq!(look(other.clone()).unwrap(), other);
}

#[test]
fn only_the_newest_files_are_kept() {
    let f = one(&page(910_100, "Hannibal", "CC BY-SA 3.0", "Pinpin")).unwrap();
    let ids: Vec<String> = (0..KEPT_FILES + 2).map(|i| i.to_string()).collect();
    // Its own list: the shared one has other tests' files.
    let mut all: VecDeque<_> = ids.iter().map(|id| (Found { id: id.clone(), ..f.clone() }, None)).collect();
    for id in &ids {
        keep_in(&mut all, id, File { bytes: vec![], ext: "png", width: None, seen: Value::Null });
    }
    let with: Vec<&str> = all.iter().filter(|(_, file)| file.is_some()).map(|(f, _)| f.id.as_str()).collect();
    assert_eq!((all.len(), with), (ids.len(), ids[2..].iter().map(String::as_str).collect()));
}

// ---- in the app ----

fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    crate::persistence::write_meta(crate::ai_lock::TRUST_KEY, "edits");
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    cx.run_until_parked();
    (ws, cx)
}

type Got = std::sync::mpsc::Receiver<Result<Vec<Value>, String>>;

fn call(tool: &str, args: Value, cx: &mut VisualTestContext) -> (Option<u64>, Got) {
    let (reply, got) = std::sync::mpsc::channel();
    let id = TestAppContext::update(cx, |cx| route_call(Call::new(tool, args, reply), cx));
    cx.run_until_parked();
    (id, got)
}

fn yes(ws: &Entity<Workspace>, id: u64, cx: &mut VisualTestContext) {
    ws.update_in(cx, |ws, window, cx| assert!(settle(id, Answer::Yes, |tool, args| ws.apply_answered(tool, args, window, cx))));
}

/// Off, on, and asking first: with every AI, as the calls all come here.
#[gpui::test]
fn a_search_follows_search_the_web(cx: &mut TestAppContext) {
    let _dir = crate::persistence::held_test_dir("web-finds-ask");
    let (ws, cx) = open(cx);
    let q = || json!({ "query": "Hannibal  map", "extra": "not shown" });
    let (id, got) = call(FIND, q(), cx);
    assert_eq!((id, got.try_recv().unwrap()), (None, Err(WEB_OFF.to_string())));
    search_on(false);
    let (id, got) = call(FIND, q(), cx);
    assert_eq!((id, got.try_recv().unwrap()), (None, Ok(to_look_up("Hannibal map"))));
    search_on(true);
    let (id, got) = call(FIND, q(), cx);
    let id = id.expect("asked");
    assert_eq!(crate::ai_ask::question().unwrap().1, question("Hannibal map"));
    assert!(crate::ai_ask::searching(), "the card's buttons say Search");
    assert!(got.try_recv().is_err(), "nothing before the answer");
    yes(&ws, id, cx);
    assert_eq!(got.try_recv().unwrap(), Ok(to_look_up("Hannibal map")), "what was on the card, and nothing else");
    let (id, got) = call(FIND, q(), cx);
    assert!(settle(id.unwrap(), Answer::Keep, |_, _| unreachable!()));
    assert_eq!(got.try_recv().unwrap().unwrap()[0]["text"], SAID_NO);
    // Turned off while the card was open.
    let (id, got) = call(FIND, q(), cx);
    crate::persistence::write_meta(KEY, "0");
    yes(&ws, id.unwrap(), cx);
    assert_eq!(got.try_recv().unwrap(), Err(WEB_OFF.to_string()));
}

/// Undo takes the picture and its line out in one step.
#[gpui::test]
fn undo_takes_the_picture_out_again(cx: &mut TestAppContext) {
    let _dir = crate::persistence::held_test_dir("web-finds-undo");
    let (ws, cx) = open(cx);
    search_on(false);
    let note = ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |s, _| {
            let id = s.library.create_note("SYNC TEST Hannibal", None).unwrap();
            s.library.get_mut(id).unwrap().blocks = learning_skills_core::format::markdown::from_markdown("One.");
            crate::persistence::save_changes(&mut s.library);
            id
        })
    });
    found_one(910_050);
    commons(vec![], Ok(("image/png".into(), png(8, 8, 255))));
    let args = json!({ "note": note.0.to_string(), "picture": "910050" });
    fetch_first(ADD, &args).unwrap();
    let blocks = |cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| ws.lib(cx).get(note).unwrap().blocks.len());
    let (_, got) = call(ADD, args, cx);
    got.try_recv().unwrap().unwrap();
    assert_eq!(blocks(cx), 3);
    let entry = crate::ai_journal::journal().entries.last().unwrap().id;
    ws.update(cx, |ws, cx| ws.undo_ai_entry(entry, cx));
    cx.run_until_parked();
    assert_eq!(blocks(cx), 1);
}

/// A picture that couldn't be loaded still reaches the app, so its step says
/// it didn't work; the AI hears why.
#[test]
fn a_picture_that_doesnt_come_is_refused_in_the_app_too() {
    let _dir = crate::persistence::TestDir::new("web-finds-bridge");
    search_on(false);
    found_one(910_060);
    commons(vec![], Err("no answer".into()));
    let (tx, rx) = async_channel::unbounded::<Call>();
    let app = std::thread::spawn(move || {
        let c = rx.recv_blocking().unwrap();
        c.reply.send(Err(UNKNOWN.into())).unwrap();
        c.tool
    });
    let e = crate::mcp_bridge::ask(&tx, ADD.into(), json!({ "note": "1", "picture": "910060" })).unwrap_err();
    assert!(e.contains("couldn't be loaded"), "{e}");
    assert_eq!(app.join().unwrap(), ADD);
}

/// The step says where to turn it on, and whoever waits for an answer waits
/// for the app's own requests as well.
#[test]
fn off_has_its_own_words_and_the_wait_covers_the_requests() {
    use crate::live_steps::Why;
    assert_eq!(Why::of_error(WEB_OFF), Why::WebOff);
    assert!(Why::WebOff.sentence().contains("Search the web"));
    assert_eq!((time_for(FIND), time_for(ADD), time_for("add_svg")), (FIND_WAIT, PICTURE_WAIT, Duration::ZERO));
}

/// Strangers write what Commons says. In the note it's plain words: the
/// picture and its line come back from Markdown as they were, with no link
/// but the app's own two.
#[test]
fn what_strangers_write_stays_plain_words() {
    let title = "L`Aquila\u{201D} to \u{201C}Scratch\u{201D}? _a_ *b* $c$ ~~d~~ ==e== [[Note]] (x)";
    let f = one(&page(910_070, title, "CC BY-SA 3.0", "&lt;https://evil.example/a&gt; `x` :[//")).unwrap();
    assert!(!f.title.contains(['`', '\u{201C}', '\u{201D}', '"', '[', '*', '_']) && f.title.starts_with("LAquila"), "{}", f.title);
    assert!(!f.maker.contains("://") && !f.maker.contains('<'), "{}", f.maker);
    let line = credit(&f);
    assert!(learning_skills_core::links::web_addresses(&line).is_empty(), "{}", line.text);
    let (mut lib, id) = lib();
    let src = learning_skills_store::assets::clean_name(&format!("1a2b3c4d-{}.png", file_name(&f.title)));
    let pic = BlockKind::Image { src, alt: Some(f.title.clone()), width: None };
    let mut text = learning_skills_core::Block::new(learning_skills_core::BlockId(2), BlockKind::Text);
    text.text = line.clone();
    lib.get_mut(id).unwrap().blocks = vec![learning_skills_core::Block::new(learning_skills_core::BlockId(1), pic.clone()), text];
    let md = learning_skills_core::format::markdown::to_markdown(lib.get(id).unwrap());
    let back = learning_skills_core::format::markdown::from_markdown(&md);
    assert!(back.iter().any(|b| b.kind == pic), "{md}\n{back:?}");
    assert!(back.iter().any(|b| b.text == line), "{md}\n{back:?}");
}

/// A stopped turn's call asks Wikimedia for nothing.
#[test]
fn a_stopped_turn_loads_nothing() {
    let _dir = crate::persistence::TestDir::new("web-finds-stopped");
    search_on(false);
    found_one(910_080);
    let asked = commons(vec![], Ok(("image/png".into(), png(8, 8, 255))));
    let turn = 910_080;
    crate::ai_journal::set_caller_turn(Some(turn));
    crate::mcp_bridge::stop_turn(turn);
    let (tx, _rx) = async_channel::unbounded::<Call>();
    let e = crate::mcp_bridge::ask(&tx, ADD.into(), json!({ "note": "1", "picture": "910080" })).unwrap_err();
    crate::ai_journal::set_caller_turn(None);
    crate::mcp_bridge::forget_stopped(turn);
    assert_eq!(e, crate::mcp_bridge::STOPPED);
    assert!(asked.borrow().is_empty());
}

/// Let through by the app, and then Commons can't be reached: the AI gets
/// why, and its step says that it didn't work.
#[gpui::test]
fn a_search_that_fails_says_so_in_its_step(cx: &mut TestAppContext) {
    use crate::agent_panel::ClaudeEvent;
    use crate::chat::RunEvent;
    let _dir = crate::persistence::held_test_dir("web-finds-missed");
    let (ws, cx) = open(cx);
    search_on(false);
    let (tx, rx) = async_channel::unbounded();
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| {
        c.provider = crate::app::Provider::Claude;
        c.fake_runs.push_back(rx);
    }));
    ws.update_in(cx, |ws, window, cx| {
        ws.set_agent_text("A map, please", cx);
        ws.send_agent_message(window, cx);
    });
    cx.run_until_parked();
    let turn = ws.read_with(cx, |ws, cx| ws.chat.read(cx).journal_turn);
    let one = |q: &str, reaches: bool, cx: &mut VisualTestContext| {
        for e in [ClaudeEvent::ToolUse(format!("mcp__learning-skills-app__{FIND}")), ClaudeEvent::ToolInput(json!({ "query": q }).to_string()), ClaudeEvent::BlockEnd] {
            tx.send_blocking(RunEvent::Claude(e)).unwrap();
        }
        cx.run_until_parked();
        let (calls, app) = async_channel::unbounded::<Call>();
        let args = json!({ "query": q });
        let asks = std::thread::spawn(move || {
            crate::ai_journal::set_caller_turn(Some(turn));
            PRETEND.set(Some(Box::new(move |_| if reaches { Ok(("application/json".into(), hits(&[]))) } else { Err(NO_REPLY.into()) })));
            crate::mcp_bridge::ask(&calls, FIND.into(), args)
        });
        let c = app.recv_blocking().unwrap();
        TestAppContext::update(cx, |cx| route_call(c, cx));
        asks.join().unwrap()
    };
    assert!(one("Hannibal", true, cx).is_ok());
    assert!(one("Hannibal", false, cx).is_err());
    assert!(one("Carthage", true, cx).is_ok());
    tx.send_blocking(RunEvent::Claude(ClaudeEvent::Delta("I couldn't look.".into()))).unwrap();
    tx.send_blocking(RunEvent::Done).unwrap();
    cx.run_until_parked();
    let mut steps: Vec<(usize, String, bool)> = ws.read_with(cx, |ws, cx| ws.chat.read(cx).steps.iter().map(|(at, s)| (*at, s.done.clone(), s.missed)).collect());
    steps.sort();
    let steps: Vec<(String, bool)> = steps.into_iter().map(|(_, done, missed)| (done, missed)).collect();
    assert_eq!(steps.len(), 3, "{steps:?}");
    assert_eq!(steps[0], ("Looked for pictures of \u{201C}Hannibal\u{201D}".to_string(), false), "the one that worked stays");
    assert!(steps[1].1 && steps[1].0.contains("Hannibal") && steps[1].0.starts_with("Couldn"), "{steps:?}");
    assert_eq!(steps[2], ("Looked for pictures of \u{201C}Carthage\u{201D}".to_string(), false));
}

/// Commons' search answering `first` for its first `times` tries, then
/// finding one picture. How many times it was asked.
fn busy_first(times: usize, first: &str, id: u64) -> Rc<RefCell<usize>> {
    let tries = Rc::new(RefCell::new(0));
    let (n, first) = (tries.clone(), first.to_string());
    let pages = [page(id, "Couch", "CC BY-SA 3.0", "Pinpin")];
    PRETEND.set(Some(Box::new(move |url| {
        if !url.starts_with(SEARCH) {
            return Ok(("application/json".into(), answer(&pages)));
        }
        *n.borrow_mut() += 1;
        if *n.borrow() <= times { Err(first.clone()) } else { Ok(("application/json".into(), hits(&pages))) }
    })));
    tries
}

/// 2026-12-31: Wikimedia's search turned most tries away as too busy, and
/// one was enough for "it failed".
#[test]
fn a_busy_search_is_tried_again() {
    let busy = format!("{ANSWERED}500");
    let tries = busy_first(2, &busy, 910_200);
    assert!(look(to_look_up("Freud couch")).unwrap()[0]["text"].as_str().unwrap().contains("\"910200\""));
    assert_eq!(*tries.borrow(), 3);
    let tries = busy_first(usize::MAX, &busy, 910_201);
    assert_eq!(look(to_look_up("Freud couch")).unwrap_err(), BUSY);
    assert_eq!(*tries.borrow(), 1 + PAUSES.len(), "and then no more");
}

/// Asked to hold back, or with nobody there, it isn't tried again, and the
/// AI hears which it was.
#[test]
fn what_trying_again_wont_help_is_said_at_once() {
    for (answers, why) in [(format!("{ANSWERED}429"), TOO_MANY), (NO_REPLY.to_string(), UNREACHED), (format!("{ANSWERED}403"), REFUSED)] {
        let tries = busy_first(usize::MAX, &answers, 910_202);
        assert_eq!((look(to_look_up("x")).unwrap_err().as_str(), *tries.borrow()), (why, 1));
    }
}

/// Busy at first and then silent: it's still Wikimedia, not the internet
/// connection.
#[test]
fn busy_and_then_silent_is_busy() {
    let n = std::cell::Cell::new(0);
    PRETEND.set(Some(Box::new(move |_| {
        n.set(n.get() + 1);
        Err(if n.get() == 1 { format!("{ANSWERED}500") } else { NO_REPLY.into() })
    })));
    assert_eq!(look(to_look_up("x")).unwrap_err(), BUSY);
}

/// Stopped while Commons is busy: it isn't asked again.
#[test]
fn a_stop_ends_the_tries() {
    let turn = 910_210;
    crate::ai_journal::set_caller_turn(Some(turn));
    let tries = Rc::new(RefCell::new(0));
    let n = tries.clone();
    PRETEND.set(Some(Box::new(move |_| {
        *n.borrow_mut() += 1;
        crate::mcp_bridge::stop_turn(turn);
        Err(format!("{ANSWERED}500"))
    })));
    let e = look(to_look_up("x")).unwrap_err();
    crate::ai_journal::set_caller_turn(None);
    crate::mcp_bridge::forget_stopped(turn);
    assert_eq!((e.as_str(), *tries.borrow()), (crate::mcp_bridge::STOPPED, 1));
}
