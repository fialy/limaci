//! Find packs on the phone: the server's answers as the screens get them,
//! a download checked before it's added, and an Undo that never deletes a
//! note anyone changed. No network: the server is a fake, and every
//! library here is temporary.

use super::blocks_tests::Mac;
use super::pack_server::*;
use super::*;
use learning_skills_net::packs::{Detail, Downloaded, FirstNote, Found, Mine, NoteRef, PackError, PacksApi, Published, Search, Sort, Summary};
use learning_skills_packs::{Manifest, Meta, NoteEntry, Pack, PictureEntry, picture_file};
use std::sync::{Arc, Mutex};

const ID: &str = "pk_0123456789abcdef0123456789abcdef";
const SERVER: &str = "https://packs.example.org";
const ANA: &str = "au_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn engine(name: &str) -> Engine {
    let d = std::env::temp_dir().join(format!("lsa-engine-pack-server-{name}-{}-{}", std::process::id(), learning_skills_store::now_ms()));
    std::fs::create_dir_all(&d).unwrap();
    Engine::open(d.join("library.db").to_string_lossy().into_owned(), "Test phone".into()).unwrap()
}

fn png() -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(12, 8, image::Rgb([200, 10, 10])).write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

/// "Waves" with "Sound" (and "Pitch" under it) and "Light", one picture;
/// `extra` ends the first note.
fn pack(extra: &str) -> Pack {
    let pic = png();
    let file = picture_file(&pic, "png");
    let note = |n: usize, parent: Option<&str>, title: &str| NoteEntry { file: format!("{n:04}.md"), key: format!("p{n}"), parent: parent.map(Into::into), title: title.into() };
    let mut p = Pack {
        manifest: Manifest {
            format: 1,
            meta: Meta {
                title: "Waves and sound".into(),
                description: "How sound travels.".into(),
                subject: "science".into(),
                exam: None,
                language: "en".into(),
                tags: vec![],
                licence: "CC-BY-4.0".into(),
                author: "Ana".into(),
            },
            notes: vec![note(1, None, "Waves"), note(2, Some("p1"), "Sound"), note(3, Some("p2"), "Pitch"), note(4, Some("p1"), "Light")],
            pictures: vec![PictureEntry { file: file.clone(), sha256: learning_skills_store::assets::sha256_hex(&pic), bytes: pic.len() as u64 }],
            sha256: String::new(),
        },
        notes: vec![format!("A wave carries energy.{extra}\n\nSee [[p2]].\n\n![a wave](pictures/{file})\n"), "Sound is a wave in air.\n".into(), "High or low.\n".into(), "Light needs no air.\n".into()],
        pictures: vec![pic],
    };
    p.seal();
    p
}

fn summary() -> Summary {
    Summary {
        id: ID.into(),
        title: "Waves and sound".into(),
        description: "How sound travels.".into(),
        subject: "science".into(),
        exam: None,
        language: "en".into(),
        author: "Ana".into(),
        licence: "CC-BY-4.0".into(),
        version: 3,
        updated_at: 1_797_724_800,
        downloads: 2,
        author_id: Some(ANA.into()),
    }
}

fn detail(p: &Pack) -> Detail {
    Detail {
        id: ID.into(),
        version: 3,
        versions: vec![1, 2, 3],
        title: "Waves and sound".into(),
        description: "How sound travels.".into(),
        subject: "science".into(),
        exam: Some("GCSE".into()),
        language: "en".into(),
        tags: vec![],
        licence: "CC-BY-4.0".into(),
        author: "Ana".into(),
        sha256: p.manifest.sha256.clone(),
        bytes: 1000,
        pictures: 1,
        notes: p.manifest.notes.iter().map(|n| NoteRef { key: n.key.clone(), parent: n.parent.clone(), title: n.title.clone() }).collect(),
        first_notes: vec![FirstNote {
            key: "p1".into(),
            title: "Waves".into(),
            markdown: "See [[p2]] and [[p9]].\n\n[web](https://example.org) [mail](mailto:a@example.org) [file](file:///etc/passwd) [note](note:n1) [run](javascript:x)\n\n![a wave](pictures/x.png)\n\n![far](https://example.org/x.png)\n\n![other](x.png)\n".into(),
        }],
        downloads: 2,
        created_at: 1_797_000_000,
        updated_at: 1_797_724_800,
        listed: true,
        downloads_by_version: None,
        author_id: Some(ANA.into()),
    }
}

/// What the fake sends for a download.
#[derive(Clone, Copy, PartialEq)]
enum Serve {
    Same,
    Changed,
    WrongHeader,
    Garbage,
    Offline,
}

#[derive(Default)]
struct Asked {
    searches: Vec<Search>,
    downloads: Vec<(String, u32, Option<String>)>,
    reports: Vec<[String; 4]>,
}

struct Fake {
    serve: Serve,
    /// The one token it knows.
    token: &'static str,
    asked: Arc<Mutex<Asked>>,
}

impl PacksApi for Fake {
    fn search(&self, s: &Search) -> Result<Found, PackError> {
        self.asked.lock().unwrap().searches.push(s.clone());
        Ok(Found { packs: vec![summary()], page: s.page, more: true })
    }
    fn detail(&self, id: &str, _: Option<&str>) -> Result<Detail, PackError> {
        if id == ID { Ok(detail(&pack(""))) } else { Err(PackError::NotFound) }
    }
    fn download(&self, id: &str, version: u32, token: Option<&str>) -> Result<Downloaded, PackError> {
        self.asked.lock().unwrap().downloads.push((id.into(), version, token.map(Into::into)));
        if token.is_some_and(|t| t != self.token) {
            return Err(PackError::SignedOut);
        }
        let p = pack("");
        let got = |p: &Pack, version| Downloaded { zip: p.to_zip().unwrap(), version, sha256: p.manifest.sha256.clone() };
        match self.serve {
            Serve::Same => Ok(got(&p, version)),
            Serve::Changed => Ok(got(&pack(" And more."), version + 1)),
            Serve::WrongHeader => Ok(Downloaded { sha256: "b".repeat(64), ..got(&p, version) }),
            Serve::Garbage => Ok(Downloaded { zip: b"PK not really".to_vec(), ..got(&p, version) }),
            Serve::Offline => Err(PackError::Offline),
        }
    }
    fn publish(&self, _: &str, _: Option<&str>, _: &[u8], _: &str) -> Result<Published, PackError> {
        Err(PackError::NotFound)
    }
    fn unpublish(&self, _: &str, _: &str) -> Result<(), PackError> {
        Err(PackError::NotFound)
    }
    fn mine(&self, _: &str) -> Result<Mine, PackError> {
        Err(PackError::NotFound)
    }
    fn report(&self, id: &str, reason: &str, email: &str, what: &str) -> Result<(), PackError> {
        self.asked.lock().unwrap().reports.push([id, reason, email, what].map(Into::into));
        Ok(())
    }
}

fn server(serve: Serve) -> (PackServer, Arc<Mutex<Asked>>) {
    let asked = Arc::new(Mutex::new(Asked::default()));
    (PackServer::with_api(SERVER.into(), Box::new(Fake { serve, token: "tok", asked: asked.clone() })), asked)
}

/// A sign-in as the Keychain holds it, or none.
struct Tokens(Option<String>);
impl account::TokenStore for Tokens {
    fn get(&self) -> Option<String> {
        self.0.clone()
    }
    fn set(&self, _: &str) -> Result<(), String> {
        panic!("a download never writes the Keychain")
    }
    fn clear(&self) -> Result<(), String> {
        panic!("a download never clears the Keychain")
    }
}

fn downloaded() -> DownloadedPack {
    let (s, _) = server(Serve::Same);
    s.download(ID.into(), 3, pack("").manifest.sha256, &Tokens(None)).ok().unwrap()
}

fn said(r: Result<DownloadedPack, PackServerError>) -> PackServerError {
    r.err().expect("refused")
}

fn words(b: &BlockView) -> String {
    b.runs.iter().map(|r| r.text.as_str()).collect()
}

// MARK: finding

#[test]
fn a_search_goes_out_in_bounds_and_comes_back_as_rows() {
    let (s, asked) = server(Serve::Same);
    let r = s.search("  waves ".into(), Some("science".into()), PackSort::Newest, 1).unwrap();
    assert_eq!((r.packs[0].title.as_str(), r.packs[0].author.as_str(), r.packs[0].subject.as_str(), r.more), ("Waves and sound", "Ana", "science", true));
    s.search("x".repeat(5000), None, PackSort::Best, 0).unwrap();
    // The last page the server gives: there's no next one to ask for.
    assert!(!s.search(String::new(), None, PackSort::Downloads, 5000).unwrap().more);
    let q = std::mem::take(&mut asked.lock().unwrap().searches);
    assert_eq!((q[0].text.as_str(), q[0].subject.as_deref(), q[0].sort, q[0].page), ("waves", Some("science"), Sort::Newest, 1));
    assert_eq!((q[1].text.chars().count(), q[1].page), (200, 1));
    assert_eq!(q[2].page, 100);
}

#[test]
fn a_packs_facts_and_its_tree() {
    let (s, _) = server(Serve::Same);
    let d = s.detail(ID.into()).unwrap();
    assert_eq!((d.updated.as_str(), d.licence.as_str(), d.pictures, d.exam.as_deref()), ("20 December 2026", "CC BY 4.0", 1, Some("GCSE")));
    assert_eq!(d.licence_line, "Others may share and change it, if they credit the author.");
    assert_eq!(d.notes.iter().map(|n| (n.title.as_str(), n.depth, n.blocks.is_some())).collect::<Vec<_>>(), [("Waves", 0, true), ("Sound", 1, false), ("Pitch", 2, false), ("Light", 1, false)]);
    assert_eq!(s.detail("pk_other".into()), Err(PackServerError::Refused { message: "This pack isn't there any more.".into() }));
}

/// The text to read is someone else's, from outside: it opens nothing here
/// and loads nothing from anywhere. A picture from the web is a link to
/// it; one that's neither the web's nor the pack's isn't there.
#[test]
fn a_preview_only_shows_text_and_web_links() {
    let (s, _) = server(Serve::Same);
    let d = s.detail(ID.into()).unwrap();
    let blocks = d.notes[0].blocks.as_ref().unwrap();
    assert_eq!(words(&blocks[0]), "See Sound and p9.");
    let links: Vec<&str> = blocks.iter().flat_map(|b| &b.runs).filter_map(|r| r.link.as_deref()).collect();
    assert_eq!(links, ["https://example.org", "mailto:a@example.org", "https://example.org/x.png"]);
    let mut pictures = 0;
    for b in blocks {
        assert!(!b.editable);
        if let BlockKindView::Image { src, local_path, .. } = &b.kind {
            pictures += 1;
            assert_eq!((src.as_str(), local_path), ("", &None));
        }
        let words = words(b);
        assert!(!words.contains("other"), "{words}");
        if words.contains("x.png") {
            assert_eq!((words.as_str(), &b.kind), ("far: https://example.org/x.png", &BlockKindView::Paragraph));
        }
    }
    assert_eq!(pictures, 1, "the pack's own");
}

/// However a web picture is written, or wherever it sits, it's never a
/// picture in the preview.
#[test]
fn no_web_picture_shows_in_a_preview() {
    for md in [
        "- a\n\n  ![x](https://example.org/x.png)\n",
        "> ![x](HTTPS://example.org/x.png)\n",
        "![x][r]\n\n[r]: https://example.org/x.png\n",
        "<!-- c -->\n![x](https://example.org/x.png)\n",
        "![x](//example.org/x.png)\n",
        "![x](file:///etc/x.png)\n",
        "[[p1]]\n",
    ] {
        let mut d = detail(&pack(""));
        d.notes[0].title = "![x](https://example.org/x.png)".into();
        d.first_notes[0].markdown = md.into();
        for b in PackDetail::from(d).notes[0].blocks.as_ref().unwrap() {
            assert!(!matches!(b.kind, BlockKindView::Image { .. }), "{md:?}: {b:?}");
        }
    }
}

/// Text made to take forever isn't read, and a deep list stays on the page.
#[test]
fn a_crafted_text_stays_in_bounds() {
    let shown = |md: String| {
        let mut d = detail(&pack(""));
        d.first_notes[0].markdown = md;
        PackDetail::from(d).notes.remove(0).blocks
    };
    assert_eq!(shown(">".repeat(20_000) + " a\n"), None);
    // 400 KB of links that stand for 30 MB of titles.
    let title = "x".repeat(600);
    let titles = std::collections::HashMap::from([("p1", title.as_str())]);
    assert_eq!(with_titles(&"[[p1]] ".repeat(57_000), &titles), None);
    assert_eq!(with_titles("a [[p1]]", &titles), Some(format!("a {title}")));
    let deep: String = (0..40).map(|i| format!("{}- a\n", "  ".repeat(i))).collect();
    let blocks = shown(deep).unwrap();
    assert!(blocks.len() >= 40);
    assert_eq!(blocks.iter().map(|b| b.depth).max(), Some(8));
}

/// A tree that names itself or comes in the wrong order is still a list.
#[test]
fn a_crafted_tree_stays_in_bounds() {
    let mut d = detail(&pack(""));
    d.notes = (0..100).map(|i| NoteRef { key: format!("p{i}"), parent: (i > 0).then(|| format!("p{}", i - 1)), title: "N".into() }).collect();
    d.notes[1].parent = Some("p1".into());
    d.notes.push(NoteRef { key: "q".into(), parent: Some("nowhere".into()), title: "Q".into() });
    let d = PackDetail::from(d);
    assert_eq!((d.notes[0].depth, d.notes[1].depth, d.notes[2].depth), (0, 0, 1));
    assert_eq!(d.notes.iter().map(|n| n.depth).max(), Some(32));
    assert_eq!(d.notes.last().unwrap().depth, 0);
}

// MARK: downloading

#[test]
fn a_download_works_without_an_account_and_counts_with_one() {
    let sha = pack("").manifest.sha256;
    let signed = |server: &str, token: &str| Tokens(Some(serde_json::json!({ "v": 1, "server": server, "user_id": "u1", "library_id": "l1", "token": token }).to_string()));
    let (s, asked) = server(Serve::Same);
    let get = |t: &Tokens| s.download(ID.into(), 3, sha.clone(), t).map(|_| ());
    get(&Tokens(None)).unwrap();
    get(&signed(SERVER, "tok")).unwrap();
    // Another server's token never goes out.
    get(&signed("https://other.example.org", "tok")).unwrap();
    // A sign-in that has ended: the download works all the same.
    get(&signed(SERVER, "old")).unwrap();
    let tokens: Vec<Option<String>> = asked.lock().unwrap().downloads.iter().map(|d| d.2.clone()).collect();
    assert_eq!(tokens, [None, Some("tok".into()), None, Some("old".into()), None]);
}

#[test]
fn only_the_pack_that_was_looked_at_is_taken() {
    let sha = pack("").manifest.sha256;
    let get = |serve| said(server(serve).0.download(ID.into(), 3, sha.clone(), &Tokens(None)));
    let refused = |m: &str| PackServerError::Refused { message: m.into() };
    assert_eq!(get(Serve::Changed), refused("This pack changed while you were looking. Open it again to see the new version; nothing was added."));
    assert_eq!(get(Serve::WrongHeader), refused("The download didn't check out, so nothing was added. Try again."));
    assert_eq!(get(Serve::Garbage), refused("The download didn't check out, so nothing was added. Try again."));
    assert_eq!(get(Serve::Offline), PackServerError::Offline);
}

// MARK: reporting

#[test]
fn a_report_is_checked_before_it_goes() {
    let (s, asked) = server(Serve::Same);
    let report = |reason: &str, email: &str, text: &str| s.report(ID.into(), reason.into(), email.into(), text.into());
    for (reason, email, text) in [("", "a@example.org", ""), ("rude", "a@example.org", ""), ("spam", "", ""), ("spam", "nobody", ""), ("spam", "a@b@example.org", ""), ("spam", "a@example.org", &"x".repeat(2001) as &str)] {
        assert!(matches!(report(reason, email, text), Err(PackServerError::Refused { .. })), "{reason} {email}");
    }
    assert!(asked.lock().unwrap().reports.is_empty(), "nothing sent");
    report("copyright", " a@example.org ", "Page 4\r\nis\u{0} mine.\n").unwrap();
    assert_eq!(asked.lock().unwrap().reports, [[ID, "copyright", "a@example.org", "Page 4\nis mine."].map(String::from)]);
}

#[test]
fn a_pack_the_server_took_down_isnt_blamed_on_its_author() {
    assert_eq!(message(&PackError::Gone("This pack was removed by its author.".into())), "This pack was removed by its author. Copies people downloaded are theirs to keep.");
    for said in ["This pack was removed.", ""] {
        assert_eq!(message(&PackError::Gone(said.into())), "This pack was removed. Copies people downloaded are theirs to keep.", "{said}");
    }
    assert_eq!(message(&PackError::Gone("This pack isn't available.".into())), "This pack isn't available. Copies people downloaded are theirs to keep.");
}

#[test]
fn offensive_is_the_first_reason() {
    assert_eq!(pack_report_reasons()[0], PackReportReason { id: "offensive".into(), label: "It's offensive or hateful".into() });
}

#[test]
fn only_a_pack_link_opens_a_pack() {
    assert_eq!(pack_from_link(&learning_skills_packs::pack_link(ID)).as_deref(), Some(ID));
    for bad in ["", "https://example.org", "note:abc", &format!("{}/x", learning_skills_packs::pack_link(ID)) as &str] {
        assert_eq!(pack_from_link(bad), None, "{bad}");
    }
}

// MARK: adding, and Undo

fn titles(e: &Engine) -> Vec<String> {
    e.tree().unwrap().into_iter().map(|r| r.title).collect()
}

fn uid_of(e: &Engine, title: &str) -> String {
    e.tree().unwrap().into_iter().find(|r| r.title == title).unwrap().uid
}

#[test]
fn a_pack_goes_where_it_was_put_and_says_where_it_came_from() {
    let e = engine("add");
    let mine = e.create_note(None, "Science".into()).unwrap();
    let a = e.pack_add(&downloaded(), Some(mine.clone())).ok().unwrap();
    assert_eq!((a.notes, a.pictures), (4, 1));
    assert_eq!(titles(&e), ["Science", "Waves", "Sound", "Pitch", "Light"]);
    assert_eq!(e.tree().unwrap()[1].uid, a.root_uid);
    let first = e.note(a.root_uid.clone()).unwrap();
    assert!(first.blocks.iter().any(|b| words(b).contains("Ana")), "the attribution");
    assert!(first.blocks.iter().any(|b| matches!(&b.kind, BlockKindView::Image { local_path: Some(_), .. })));
    // A place that's gone meanwhile.
    e.delete(mine.clone()).unwrap();
    let r = e.pack_add(&downloaded(), Some(mine)).err();
    assert_eq!(r, Some(PackServerError::Refused { message: "That note isn't there any more. Choose another place.".into() }));
    assert!(titles(&e).is_empty());
}

#[test]
fn undo_takes_out_a_copy_nobody_changed_once() {
    let e = engine("undo");
    let mine = e.create_note(None, "Science".into()).unwrap();
    let a = e.pack_add(&downloaded(), None).ok().unwrap();
    // Reading it isn't changing it, nor is a note of one's own elsewhere.
    e.note(a.root_uid.clone()).unwrap();
    e.create_note(None, "After".into()).unwrap();
    e.rename(mine, "Science, mine".into()).unwrap();
    assert_eq!(e.pack_undo(&a.copy).unwrap(), PackUndo::Removed);
    assert_eq!(titles(&e), ["Science, mine", "After"]);
    // Deleted as any note is: it can still be put back.
    assert_eq!(e.pack_undo(&a.copy).unwrap(), PackUndo::Gone, "a second Undo does nothing");
    // The same pack downloaded again isn't the copy that was undone.
    let again = e.pack_add(&downloaded(), None).ok().unwrap();
    assert_eq!(e.pack_undo(&a.copy).unwrap(), PackUndo::Gone);
    assert!(e.tree().unwrap().iter().any(|r| r.uid == again.root_uid));
}

/// Anything at all changed in the copy, and all of it stays.
#[test]
fn undo_deletes_nothing_once_anything_changed() {
    type Change = fn(&Engine, &PackAdded);
    let changes: [(&str, Change); 14] = [
        ("a word", |e, _| {
            let uid = uid_of(e, "Pitch");
            let b = e.note(uid.clone()).unwrap().blocks[0].id;
            e.set_block_markdown(uid, b, "High or lower.".into(), None).unwrap();
        }),
        ("a word's bold", |e, _| {
            let uid = uid_of(e, "Pitch");
            let b = e.note(uid.clone()).unwrap().blocks[0].id;
            e.set_block_markdown(uid, b, "**High** or low.".into(), None).unwrap();
        }),
        ("a title", |e, _| e.rename(uid_of(e, "Light"), "Light waves".into()).unwrap()),
        ("a block more", |e, _| e.set_markdown(uid_of(e, "Sound"), "Sound is a wave in air.\n\nMine.\n".into()).map(|_| ()).unwrap()),
        ("a picture", |e, _| {
            e.add_picture(uid_of(e, "Sound"), None, png(), "png".into(), None).unwrap();
        }),
        ("a note under it", |e, _| {
            e.create_note(Some(uid_of(e, "Pitch")), "Mine".into()).unwrap();
        }),
        ("a note moved into it", |e, _| e.move_note(uid_of(e, "Science"), Some(uid_of(e, "Light")), None).unwrap()),
        ("a note moved out", |e, _| e.move_note(uid_of(e, "Pitch"), None, None).unwrap()),
        ("a note deleted", |e, _| e.delete(uid_of(e, "Pitch")).unwrap()),
        ("the order inside", |e, _| e.move_note(uid_of(e, "Light"), Some(uid_of(e, "Waves")), Some(uid_of(e, "Sound"))).unwrap()),
        ("its place in the list", |e, a| e.move_note(a.root_uid.clone(), None, Some(uid_of(e, "Science"))).unwrap()),
        ("its place in the tree", |e, a| e.move_note(a.root_uid.clone(), Some(uid_of(e, "Science")), None).unwrap()),
        ("a lock", |e, _| {
            e.set_ai_level(uid_of(e, "Sound"), ai_levels::AiLevelChoice::Locked).unwrap();
        }),
        ("a pin", |e, _| e.pin(uid_of(e, "Sound"), None).unwrap()),
    ];
    for (i, (what, change)) in changes.into_iter().enumerate() {
        let e = engine(&format!("kept-{i}"));
        e.create_note(None, "Science".into()).unwrap();
        let a = e.pack_add(&downloaded(), None).ok().unwrap();
        change(&e, &a);
        let before: Vec<_> = e.tree().unwrap().into_iter().map(|r| (r.uid, r.title)).collect();
        assert_eq!(e.pack_undo(&a.copy).unwrap(), PackUndo::Kept, "{what}");
        assert_eq!(e.tree().unwrap().into_iter().map(|r| (r.uid, r.title)).collect::<Vec<_>>(), before, "{what}: nothing deleted");
    }
}

/// The same through sync: a copy that only went out and came back is as it
/// was made; one edited on another device isn't.
#[test]
fn undo_keeps_a_copy_edited_on_another_device() {
    for edited in [false, true] {
        let hub = learning_skills_hub::testing::fake_hub("lib-u");
        let e = engine(&format!("synced-{edited}"));
        e.with(|s| Ok(learning_skills_store::log::enable_sync(&s.conn, Some("lib-u"))?)).unwrap();
        let t = learning_skills_hub::testing::FakeTransport::new(hub.clone());
        let mac = Mac::new(&hub, "lib-u");
        let a = e.pack_add(&downloaded(), None).ok().unwrap();
        e.sync_via(&t, true, 800).unwrap();
        mac.sync();
        if edited {
            mac.edit(&uid_of(&e, "Pitch"), 0, "High, low, or between.");
            mac.sync();
        }
        e.sync_via(&t, true, 800).unwrap();
        assert_eq!(e.pack_undo(&a.copy).unwrap(), if edited { PackUndo::Kept } else { PackUndo::Removed });
        assert_eq!(titles(&e).len(), if edited { 4 } else { 0 });
    }
}

/// Refused before the save (the picture's row) or in it: said to be not
/// added, and nothing of it is there, now or after the next save.
#[test]
fn a_pack_that_couldnt_be_saved_isnt_there_after_the_next_save() {
    for (what, table) in [("the picture's row", "assets"), ("the notes", "cards")] {
        let e = engine(&format!("full-{table}"));
        let sql = |q: String| e.with(|s| Ok(s.conn.execute_batch(&q)?)).unwrap();
        e.create_note(None, "Science".into()).unwrap();
        sql(format!("CREATE TRIGGER full BEFORE INSERT ON {table} BEGIN SELECT RAISE(ABORT, 'full'); END;"));
        assert!(e.pack_add(&downloaded(), None).is_err(), "{what}: said to be added");
        assert_eq!(titles(&e), ["Science"], "{what}: in memory, not stored");
        sql("DROP TRIGGER full;".into());
        e.create_note(None, "After".into()).unwrap();
        assert_eq!(titles(&e), ["Science", "After"], "{what}: brought in by the next save");
        let a = e.pack_add(&downloaded(), None).ok().unwrap();
        assert_eq!(e.pack_undo(&a.copy).unwrap(), PackUndo::Removed, "{what}");
    }
}

/// An Undo that can't be saved leaves the copy as it was, and works on
/// the next try.
#[test]
fn an_undo_that_couldnt_be_saved_deletes_nothing() {
    let e = engine("undo-full");
    let a = e.pack_add(&downloaded(), None).ok().unwrap();
    let sql = |q: &str| e.with(|s| Ok(s.conn.execute_batch(q)?)).unwrap();
    sql("CREATE TRIGGER full BEFORE DELETE ON cards BEGIN SELECT RAISE(ABORT, 'full'); END;");
    assert!(e.pack_undo(&a.copy).is_err());
    assert_eq!(titles(&e), ["Waves", "Sound", "Pitch", "Light"]);
    sql("DROP TRIGGER full;");
    assert_eq!(titles(&e).len(), 4);
    assert_eq!(e.pack_undo(&a.copy).unwrap(), PackUndo::Removed);
    assert!(titles(&e).is_empty());
}

/// While the library can't be read again after a write that failed,
/// nothing is added or undone; afterwards both work.
#[test]
fn nothing_is_added_or_undone_while_the_library_cant_be_read() {
    let e = engine("stale");
    let a = e.pack_add(&downloaded(), None).ok().unwrap();
    let sql = |q: &str| e.with(|s| Ok(s.conn.execute_batch(q)?)).unwrap();
    sql("CREATE TRIGGER full BEFORE INSERT ON cards BEGIN SELECT RAISE(ABORT, 'full'); END;");
    FAIL_REREADS.with(|f| f.set(true));
    assert!(e.pack_add(&downloaded(), None).is_err());
    sql("DROP TRIGGER full;");
    assert!(e.pack_add(&downloaded(), None).is_err());
    assert!(e.pack_undo(&a.copy).is_err());
    let cards: i64 = e.with(|s| Ok(s.conn.query_row("SELECT count(*) FROM cards", [], |r| r.get(0))?)).unwrap();
    assert_eq!(cards, 4);
    FAIL_REREADS.with(|f| f.set(false));
    assert_eq!(titles(&e).len(), 4);
    assert_eq!(e.pack_undo(&a.copy).unwrap(), PackUndo::Removed);
    assert_eq!(e.pack_add(&downloaded(), None).ok().unwrap().notes, 4);
}

/// Put under a locked note, every note of the copy is locked itself: moved
/// out later, it's still not the AI's to read. From a file as from the
/// server.
#[test]
fn a_copy_under_a_locked_note_stays_locked_when_its_moved_out() {
    let e = engine("locked");
    let level = |uid: &str| e.with(|s| Ok(learning_skills_store::ai_marks::ai_level_in(&s.conn, uid)?)).unwrap();
    use learning_skills_store::ai_marks::AiLevel;
    let mine = e.create_note(None, "Private".into()).unwrap();
    e.set_ai_level(mine.clone(), ai_levels::AiLevelChoice::Locked).unwrap();
    e.pack_add(&downloaded(), Some(mine.clone())).ok().unwrap();
    let pitch = uid_of(&e, "Pitch");
    e.move_note(pitch.clone(), None, None).unwrap();
    assert_eq!(level(&pitch), AiLevel::Locked);
    let root = e.pack_import(pack("").to_zip().unwrap(), Some(mine.clone())).unwrap().root_uid;
    e.move_note(root.clone(), None, None).unwrap();
    assert_eq!(level(&root), AiLevel::Locked);
    // An untouched one is still taken out by Undo, and one put anywhere
    // else isn't locked.
    let a = e.pack_add(&downloaded(), Some(mine)).ok().unwrap();
    assert_eq!(e.pack_undo(&a.copy).unwrap(), PackUndo::Removed);
    let free = e.pack_add(&downloaded(), None).ok().unwrap();
    assert_eq!(level(&free.root_uid), AiLevel::None);
}
