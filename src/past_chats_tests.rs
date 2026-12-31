//! The AI's search in past chats, on temporary libraries with made-up
//! chats: what it finds, and that nothing of a locked note is in it.

use super::*;
use crate::persistence::TestDir;
use learning_skills_store::chat::{PulledLine, apply_chat_line, migrate_chat_sync, save_chat_lines_in};
use learning_skills_store::chat_steps::{StepNotes, save_step_notes_in};

struct F {
    conn: Connection,
    lib: Library,
    diary: DocId,
    inner: DocId,
    scales: DocId,
    _dir: TestDir,
}

/// Scales, and Zebrafish diary › Inner. Nothing is locked yet; the chats
/// sync, the locks are marks, and the tool is on.
fn f(name: &str) -> F {
    let dir = TestDir::new(&format!("past-chats-{name}"));
    let conn = persistence::open().unwrap();
    let mut lib = Library::new();
    let scales = lib.add_with_slug("Scales", None, "scales").unwrap();
    let diary = lib.add_with_slug("Zebrafish diary", None, "zeb").unwrap();
    let inner = lib.add_with_slug("Inner", Some(diary), "inner").unwrap();
    lib.get_mut(scales).unwrap().blocks = from_markdown("Practise the thumb under every single morning.");
    lib.get_mut(diary).unwrap().blocks = from_markdown("On Monday the doctor said to rest for three whole weeks.\n\n- Blue pills at noon");
    lib.get_mut(inner).unwrap().blocks = from_markdown("My sister moved to Oslo and never told our parents.");
    // Written long before they're locked.
    for id in [scales, diary, inner] {
        lib.get_mut(id).unwrap().created_at = 100;
    }
    persistence::save_changes_in(&conn, &mut lib, 100).unwrap();
    migrate_chat_sync(&conn).unwrap();
    ai_lock::move_lists_in(&conn).unwrap();
    persistence::write_meta(ai_lock::READ_RULE_KEY, "2");
    persistence::write_setting(|c| crate::settings::Change::AiTool(TOOL, true).write_in(c)).unwrap();
    F { conn, lib, diary, inner, scales, _dir: dir }
}

const U: &str = "user";
const A: &str = "assistant";
const S: &str = "system";

impl F {
    /// More lines in chat `id` (a new one: `None`), as an app saves them.
    fn say(&mut self, id: Option<i64>, title: &str, lines: &[(&str, &str)]) -> i64 {
        let mut all: Vec<(Option<String>, ChatLine)> = id.map(|id| store::load_chat_lines_in(&self.conn, id).unwrap()).unwrap_or_default();
        all.extend(lines.iter().map(|(k, t)| (None, ChatLine::new(k, t))));
        save_chat_lines_in(&mut self.conn, id, title, &all, &[], persistence::now()).unwrap().0
    }

    fn lock(&self, id: DocId, on: bool) {
        ai_lock::set_in(&self.conn, List::Locked, &[id], on).unwrap();
    }

    fn uid(&self, id: DocId) -> String {
        self.conn.query_row("SELECT uid FROM cards WHERE id = ?", [id.0 as i64], |r| r.get(0)).unwrap()
    }

    fn ask(&self, args: Value) -> Result<Value, String> {
        answer(&persistence::db_path(), &args).map(|t| serde_json::from_str(&t).unwrap())
    }

    /// The found chats' numbers.
    fn found(&self, query: &str) -> Vec<i64> {
        self.ask(json!({ "query": query })).unwrap()["chats"].as_array().unwrap().iter().map(|c| c["chat"].as_i64().unwrap()).collect()
    }

    /// All it says of chat `id`, as text.
    fn whole(&self, id: i64) -> String {
        self.ask(json!({ "chat": id })).map_or_else(|e| e, |v| v.to_string())
    }
}

#[test]
fn it_finds_what_was_said_and_who_said_it() {
    let mut f = f("found");
    let old = f.say(None, "Bow hold", &[(U, "How do I hold the bow?"), (S, "\u{2192} read_note"), (A, "Bend the **thumb**, then [relax](https://example.com/violin)."), (U, "And the wrist?")]);
    let new = f.say(None, "Fingering", &[(U, "Thumb under, when do I BEND it?")]);
    f.conn.execute("UPDATE chats SET updated = updated + 10 WHERE id = ?", [new]).unwrap();
    let v = f.ask(json!({ "query": "\"bend\" thumb" })).unwrap();
    assert_eq!(f.found("bend thumb"), [new, old], "every word, in any order and case, the latest chat first");
    let hit = &v["chats"][1];
    assert_eq!((hit["title"].as_str(), hit["found"][0]["who"].as_str(), hit["found"][0]["n"].as_u64()), (Some("Bow hold"), Some("assistant"), Some(2)));
    assert_eq!(hit["found"][0]["text"], "Bend the thumb, then relax.");
    let today = crate::practice_history::written(crate::sidebar::local_day(persistence::now()));
    assert_eq!(hit["found"][0]["date"], today.as_str());
    assert!(f.found("read_note").is_empty() && f.found("violin").is_empty(), "steps and addresses aren't what was said");
    let none = f.ask(json!({ "query": "cello" })).unwrap();
    assert_eq!((&none["chats"], none["nothing"].as_str()), (&json!([]), Some(NOTHING)));
    assert!(f.ask(json!({})).is_err() && f.ask(json!({ "query": " \"\" " })).is_err());
    assert_eq!(f.ask(json!({ "chat": 999 })), Err(NO_CHAT.into()));
    assert_eq!(f.ask(json!({ "chat": "x" })), Err(NO_CHAT.into()));
}

#[test]
fn an_answer_has_a_limit_and_says_where_to_go_on() {
    let mut f = f("limits");
    let long = format!("{} needle {}", "h\u{e9} ".repeat(3000), "after ".repeat(3000));
    let lines: Vec<(&str, &str)> = (0..12).map(|i| (if i % 2 == 0 { U } else { A }, long.as_str())).collect();
    let first = f.say(None, "Long", &lines);
    for i in 0..CHATS_MAX + 5 {
        f.say(None, &format!("Chat {i}"), &[(U, &long), (A, &long), (U, &long), (A, &long)]);
    }
    let v = f.ask(json!({ "query": "needle" })).unwrap();
    assert_eq!(v["chats"].as_array().unwrap().len(), CHATS);
    assert!(v["more_chats"].is_string());
    let hit = &v["chats"][0];
    assert_eq!((hit["found"].as_array().unwrap().len(), hit["more_in_this_chat"].as_u64()), (PER_CHAT, Some(1)));
    assert!(hit["found"][0]["text"].as_str().unwrap().contains("needle"));
    let v = f.ask(json!({ "query": "needle", "limit": 5000 })).unwrap();
    assert_eq!(v["chats"].as_array().unwrap().len(), CHATS_MAX);
    assert!(v.to_string().chars().count() < CHATS_MAX * (PER_CHAT * (PASSAGE + 120) + 200), "{}", v.to_string().len());
    // Read through: every message once.
    let (mut from, mut seen) = (1, Vec::new());
    loop {
        let v = f.ask(json!({ "chat": first, "from": from })).unwrap();
        assert!(v.to_string().chars().count() < READ + 2000);
        for m in v["messages"].as_array().unwrap() {
            seen.push(m["n"].as_u64().unwrap());
            assert_eq!(m["cut"], true);
        }
        match v["next"].as_u64() {
            Some(n) => from = n,
            None => break,
        }
    }
    assert_eq!(seen, (1..=12).collect::<Vec<u64>>());
    let many = f.say(None, "Short ones", &vec![(U, "ok"); 2000]);
    assert!(f.ask(json!({ "chat": many })).unwrap().to_string().len() < READ + 2000);
    assert_eq!(f.ask(json!({ "chat": first, "from": 500 })).unwrap()["messages"], json!([]));
}

#[test]
fn a_deleted_chat_and_one_being_answered_arent_searched() {
    let mut f = f("left-out");
    let (a, b) = (f.say(None, "A", &[(U, "bow")]), f.say(None, "B", &[(U, "bow")]));
    assert_eq!(f.found("bow").len(), 2);
    f.conn.execute("UPDATE chats SET deleted = 1 WHERE id = ?", [a]).unwrap();
    assert_eq!(f.found("bow"), [b]);
    persistence::mark_open_turn(b, Some("claude"), false);
    assert!(f.found("bow").is_empty());
    assert_eq!((f.whole(a), f.whole(b)), (NO_CHAT.into(), NO_CHAT.into()));
    persistence::mark_open_turn(b, None, false);
    assert_eq!(f.found("bow"), [b]);
}

/// The note was open when they talked, and is locked later: nothing said
/// before the lock comes out, nor a name made from it.
#[test]
fn a_note_locked_later_takes_what_was_said_before_it() {
    let mut f = f("locked-later");
    let gone = f.say(None, "Rest weeks", &[(U, "How long must I rest?"), (A, "Your diary says the doctor wants you to rest a few weeks.")]);
    let on = f.say(None, "The doctor's advice", &[(U, "What did the doctor say?"), (A, "To rest.")]);
    assert_eq!(f.found("rest").len(), 2, "the test bites");
    f.lock(f.diary, true);
    assert!(f.found("rest").is_empty() && f.found("doctor").is_empty());
    assert_eq!(f.whole(gone), NO_CHAT, "as for a chat that isn't there");
    // The chat goes on: only what's new, under a name from that.
    f.say(Some(on), "The doctor's advice", &[(U, "Now something on scales"), (A, "Scales it is.")]);
    let v = f.ask(json!({ "query": "scales" })).unwrap();
    assert_eq!((&v["chats"][0]["title"], &v["chats"][0]["found"][0]["n"]), (&json!("Now something on scales"), &json!(2)));
    assert!(!v.to_string().contains("doctor") && !f.whole(on).contains("doctor"));
    // Unlocked: what a lock made it forget stays forgotten.
    f.lock(f.diary, false);
    assert!(f.found("rest").is_empty() && f.found("doctor").is_empty());
    assert_eq!(f.found("scales"), [on]);
}

/// A note is locked by the one above it too, and by moving under it.
#[test]
fn a_note_moved_under_a_locked_one_takes_them_too() {
    let mut f = f("moved");
    f.lock(f.diary, true);
    f.say(None, "Thumbs", &[(U, "What about the thumb?")]);
    assert_eq!(f.found("thumb").len(), 1);
    assert!(f.lib.move_doc(f.scales, Some(f.diary), 0));
    persistence::save_changes_in(&f.conn, &mut f.lib, 200).unwrap();
    assert!(ai_lock::access_in(&f.conn).unwrap().is_locked(f.scales));
    assert!(f.found("thumb").is_empty());
}

/// An older line that syncs in after the lock isn't before its chat's own
/// cut: its clock says it was said before the lock.
#[test]
fn an_older_line_that_comes_after_the_lock_stays_out() {
    let mut f = f("late");
    let id = f.say(None, "Phone", &[(U, "First words")]);
    let new = |ms: u64, dev: &str| Hlc { wall_ms: ms, counter: 0, device: dev.into() }.to_string();
    let before = learning_skills_store::now_ms();
    std::thread::sleep(std::time::Duration::from_millis(5));
    f.lock(f.diary, true);
    let chat: String = f.conn.query_row("SELECT uid FROM chats WHERE id = ?", [id], |r| r.get(0)).unwrap();
    f.conn.execute("INSERT INTO chats(title, created, updated, uid) VALUES ('Late chat', 1, 1, 'late-chat')", []).unwrap();
    let put = |f: &F, uid: &str, chat: &str, kind: &str, text: &str, hlc: &str| {
        apply_chat_line(&f.conn, &PulledLine { uid, chat_uid: chat, kind, text, hlc, part: 0, parts: 1 }).unwrap();
    };
    put(&f, "l1", &chat, U, "late pills", &new(before + 1, "phone"));
    put(&f, "l2", "late-chat", U, "late pills", &new(before + 1, "phone"));
    assert_eq!(f.conn.query_row("SELECT count(*) FROM chat_lines WHERE text = 'late pills'", [], |r| r.get::<_, i64>(0)).unwrap(), 2, "they came");
    assert!(f.found("late").is_empty());
    // Asked from the phone after the lock: found.
    let later = learning_skills_store::now_ms() + 1000;
    put(&f, "l3", "late-chat", U, "asked on the phone", &new(later, "phone"));
    assert_eq!(f.found("phone").len(), 1);
    // Another device's assistant may not have had the lock: it and what
    // follows stay out, while anything is locked.
    put(&f, "l4", "late-chat", A, "said elsewhere", &new(later + 1, "other"));
    put(&f, "l5", "late-chat", U, "and followed up", &new(later + 2, "phone"));
    assert!(f.found("elsewhere").is_empty() && f.found("followed").is_empty());
    assert_eq!(f.found("phone").len(), 1);
}

/// A move under a locked note writes no lock of its own: the clock of the
/// chats' cuts keeps an older line of a chat not known here yet out.
#[test]
fn an_older_line_that_comes_after_a_move_stays_out() {
    let mut f = f("late-move");
    f.lock(f.diary, true);
    std::thread::sleep(std::time::Duration::from_millis(5));
    let between = learning_skills_store::now_ms();
    std::thread::sleep(std::time::Duration::from_millis(5));
    f.say(None, "Thumbs", &[(U, "What about the thumb?")]);
    f.conn.execute("INSERT INTO chats(title, created, updated, uid) VALUES ('Late', 1, 1, 'late')", []).unwrap();
    let hlc = Hlc { wall_ms: between, counter: 0, device: "phone".into() }.to_string();
    apply_chat_line(&f.conn, &PulledLine { uid: "m1", chat_uid: "late", kind: U, text: "late words", hlc: &hlc, part: 0, parts: 1 }).unwrap();
    assert_eq!(f.found("late").len(), 1, "after the first lock");
    // As if it came after the move.
    f.conn.execute("DELETE FROM chat_lines WHERE uid = 'm1'", []).unwrap();
    assert!(f.lib.move_doc(f.scales, Some(f.diary), 0));
    persistence::save_changes_in(&f.conn, &mut f.lib, 200).unwrap();
    apply_chat_line(&f.conn, &PulledLine { uid: "m1", chat_uid: "late", kind: U, text: "late words", hlc: &hlc, part: 0, parts: 1 }).unwrap();
    assert!(f.found("late").is_empty());
}

/// Another device's replies are found while nothing is locked.
#[test]
fn a_reply_from_elsewhere_is_found_with_nothing_locked() {
    let f = f("elsewhere");
    f.conn.execute("INSERT INTO chats(title, created, updated, uid) VALUES ('There', 1, 1, 'there')", []).unwrap();
    let hlc = Hlc { wall_ms: learning_skills_store::now_ms(), counter: 0, device: "other".into() }.to_string();
    apply_chat_line(&f.conn, &PulledLine { uid: "e1", chat_uid: "there", kind: A, text: "said elsewhere", hlc: &hlc, part: 0, parts: 1 }).unwrap();
    assert_eq!(f.found("elsewhere").len(), 1);
}

/// A turn whose step read or found a note that's locked now, though no cut
/// covers it: from that question on, all stays out. A step that can't be
/// placed: the whole chat.
#[test]
fn a_turn_that_read_a_locked_note_ends_what_is_shown() {
    let mut f = f("steps");
    f.lock(f.diary, true);
    let id = f.say(None, "Mixed", &[(U, "bow one"), (A, "bow two"), (U, "bow three"), (S, "\u{2192} read_note"), (A, "bow four"), (U, "bow five")]);
    let uids: Vec<Option<String>> = store::load_chat_lines_in(&f.conn, id).unwrap().into_iter().map(|l| l.0).collect();
    let step = |f: &mut F, note: DocId, found| {
        let notes = vec![f.uid(f.scales), f.uid(note)];
        save_step_notes_in(&mut f.conn, id, &uids, &[StepNotes { line: 3, found, notes }]).unwrap();
    };
    let scales = f.scales;
    step(&mut f, scales, false);
    assert!(f.whole(id).contains("bow five"), "one it may read hides nothing");
    // Its own lock, and one from the note above.
    for (note, found) in [(f.diary, false), (f.inner, true)] {
        step(&mut f, note, found);
        let said = f.whole(id);
        assert!(said.contains("bow two"), "{said}");
        for out in ["three", "four", "five", "Mixed"] {
            assert!(!said.contains(out), "{out}: {said}");
        }
    }
    // A locked note that's deleted is still locked.
    let diary = f.diary;
    step(&mut f, diary, false);
    f.lib.remove(f.diary);
    persistence::save_changes_in(&f.conn, &mut f.lib, 200).unwrap();
    assert!(!f.whole(id).contains("three"));
    f.conn.execute("UPDATE chat_step_notes SET turn = 'unknown'", []).unwrap();
    assert_eq!(f.whole(id), NO_CHAT, "which turn it was isn't known");
    f.conn.execute("UPDATE chat_step_notes SET notes = 'damaged'", []).unwrap();
    assert_eq!(f.whole(id), NO_CHAT);
}

/// Text of a locked note put in a chat by hand, and what follows it.
#[test]
fn a_quote_of_a_locked_note_ends_what_is_shown() {
    let mut f = f("quotes");
    f.lib.get_mut(f.inner).unwrap().blocks = from_markdown("My sister moved to Oslo and never told our parents.\n\n- Anna Berg\n- Tom Vries\n- Metformin 500\n- Tuesday 14:00\n\n| Oak | Elm |\n|---|---|\n| Ash | Fir |\n| Yew | Box |\n\n```svg\n<svg><text x=\"1\">Knee swollen since March</text></svg>\n```\n\n昨日は病院に行きました");
    persistence::save_changes_in(&f.conn, &mut f.lib, 150).unwrap();
    f.lock(f.diary, true);
    for quote in [
        "- Anna Berg\n- Tom Vries\n- Metformin 500\n- Tuesday 14:00",
        "| Oak | Elm |\n|---|---|\n| Ash | Fir |\n| Yew | Box |",
        "On Monday the [doctor](https://example.com) said to rest",
        "Look: \u{201C}Monday the DOCTOR said, to rest for\u{201D} and so on",
        "take blue pills\nat noon, or blue pills at noon",
        "my Zebrafish diary, I mean",
        "So my sister moved to Oslo and never told anyone",
        "1. Anna Berg\n2. Tom Vries\n3. Metformin 500\n4. Tuesday 14:00",
        "- [x] Anna Berg\n- [ ] Tom Vries\n- [x] Metformin 500\n- [x] Tuesday 14:00",
        "<text x=\"1\">Knee swollen since March</text>",
        "では、昨日は病院に行きましたよね",
    ] {
        let id = f.say(None, "Named", &[(U, "marker start"), (A, "fine"), (U, quote), (A, "marker reply")]);
        let said = f.whole(id);
        assert!(said.contains("marker start") && !said.contains("reply") && !said.contains("Named"), "{quote}: {said}");
        assert_eq!(said.matches("\"n\"").count(), 2, "{quote}");
    }
    // Anyone's words, and another note's.
    let id = f.say(None, "Fine", &[(U, "The doctor said to rest"), (A, "Practise the thumb under every single morning.")]);
    assert!(f.whole(id).contains("Fine") && f.whole(id).contains("single morning"));
    // A chat named as the note, or with its words.
    for title in ["zebrafish diary", "On Zebrafish Diary today", "Inner"] {
        let id = f.say(None, title, &[(U, "Hello there")]);
        assert!(f.whole(id).contains("\"title\":\"Hello there\""), "{title}: {}", f.whole(id));
    }
}

/// A locked note that's deleted, and one under it: their words and names
/// still stay out, also once Deleted Notes is emptied.
#[test]
fn a_quote_of_a_deleted_locked_note_stays_out() {
    let mut f = f("deleted");
    f.lock(f.diary, true);
    let quote = f.say(None, "Named", &[(U, "marker start"), (A, "fine"), (U, "My sister moved to Oslo and never told our parents."), (A, "marker reply")]);
    let own = f.say(None, "Zebrafish diary", &[(U, "Hello there"), (A, "He said to rest for three whole weeks, on Monday")]);
    let check = |f: &F, when: &str| {
        let said = f.whole(quote);
        assert!(said.contains("marker start") && !said.contains("Oslo") && !said.contains("reply") && !said.contains("Named"), "{when}: {said}");
        let said = f.whole(own);
        assert!(said.contains("Hello there") && !said.contains("weeks") && !said.contains("Zebrafish"), "{when}: {said}");
        assert!(f.found("oslo").is_empty() && f.found("marker reply").is_empty(), "{when}");
    };
    check(&f, "here");
    f.lib.remove(f.diary);
    persistence::save_changes_in(&f.conn, &mut f.lib, 200).unwrap();
    check(&f, "deleted");
    let shown: Vec<(String, String)> = learning_skills_store::trash::trashed(&f.conn, learning_skills_store::now_ms()).unwrap().into_iter().map(|t| (t.uid, t.deleted_hlc)).collect();
    assert_eq!(shown.len(), 2, "both are in Deleted Notes");
    learning_skills_store::trash::empty(&f.conn, &shown).unwrap();
    check(&f, "emptied");
    // Sync starts over: the hub's version is an older one until the log is
    // read again, and what was agreed before is kept beside it.
    for (uid, _) in &shown {
        let sent: String = f.conn.query_row("SELECT payload FROM pending_changes WHERE uid = ? AND kind IN ('body', 'created') ORDER BY rowid DESC LIMIT 1", [uid], |r| r.get(0)).unwrap();
        let Some(Change { op: Op::NoteBodySet { body, .. } | Op::NoteCreated { body, .. }, .. }) = Change::from_json(&sent) else { panic!("{sent}") };
        f.conn.execute("INSERT INTO restate_mine(uid, body) VALUES (?, ?)", [uid, &body]).unwrap();
    }
    f.conn.execute("DELETE FROM pending_changes", []).unwrap();
    f.conn.execute("UPDATE note_sync SET base_body = '[]', rev = 1 WHERE deleted = 1", []).unwrap();
    check(&f, "starting over");
    f.conn.execute("DELETE FROM restate_mine", []).unwrap();
    // Its text isn't here any more: nothing from before the delete is read.
    f.conn.execute("DELETE FROM pending_changes", []).unwrap();
    f.conn.execute("UPDATE note_sync SET base_body = '[]', rev = 0 WHERE deleted = 1", []).unwrap();
    assert_eq!((f.whole(quote), f.whole(own)), (NO_CHAT.to_string(), NO_CHAT.to_string()));
    let after = f.say(None, "After", &[(U, "said afterwards")]);
    assert!(f.whole(after).contains("said afterwards"));
}

/// A link to a locked note has no name, and can't be found by it.
#[test]
fn a_link_to_a_locked_note_isnt_named() {
    let mut f = f("links");
    f.lock(f.diary, true);
    let id = f.say(
        None,
        "See [[zeb|Zebra]] now",
        &[(U, "Typed [[zeb|Zebra]] and [[scales|Major]]"), (A, "Said [[zeb|Zebra]], **not** [[link not shown 3]], but [[scales|Major]]"), (U, "Md [Zebra](note:zeb) ok")],
    );
    let said = f.whole(id);
    assert!(!said.contains("zeb") && !said.contains("link not shown 3"), "{said}");
    assert!(said.contains("Major") && said.contains("a link not shown"), "{said}");
    assert!(!said.contains("Zebra](") && !said.contains("[[zeb"), "{said}");
    assert!(f.found("typed zebra").is_empty() && f.found("said zebra").is_empty(), "nor does it answer to its name");
    assert_eq!(f.found("major"), [id]);
}

/// A chat's name is its first message, cut: in the middle of a link too.
#[test]
fn a_name_cut_inside_a_link_doesnt_tell_the_note() {
    let mut f = f("half-link");
    f.lock(f.diary, true);
    for link in ["[[zeb]]", "[[zeb|Zebra words]]", "[Zebra words](note:zeb)"] {
        for before in 40..62 {
            let first = format!("{} {link} please", "x".repeat(before));
            let title = store::chat_title(&[ChatLine::new(U, &first)]);
            // Its own name, and one he gave it that ends the same.
            for title in [title.clone(), format!("My {title}")] {
                let id = f.say(None, &title, &[(U, &first)]);
                let v = f.ask(json!({ "chat": id })).unwrap();
                let shown = v["title"].as_str().unwrap().to_lowercase();
                let own_words = title.starts_with("My") && link.starts_with("[Zebra") && !title.contains("](");
                assert!(!shown.contains("[[") && (own_words || !shown.contains("zeb")), "{title}: {shown}");
            }
        }
    }
}

/// A new note under a locked one gets a lock of its own, which closes
/// nothing: the chats since the real lock are still found.
#[test]
fn a_note_made_locked_hides_no_chat() {
    let mut f = f("made-locked");
    f.lock(f.diary, true);
    let id = f.say(None, "Violin", &[(U, "violin strings")]);
    std::thread::sleep(std::time::Duration::from_millis(5));
    let page = f.lib.create_note("Today's page", Some(f.diary)).unwrap();
    persistence::save_changes_in(&f.conn, &mut f.lib, persistence::now()).unwrap();
    f.conn.execute("UPDATE cards SET created_at = ? WHERE id = ?", params![persistence::now(), page.0 as i64]).unwrap();
    ai_lock::lock_new_in(&f.conn, &[page]).unwrap();
    assert_eq!(f.found("violin"), [id]);
    // One that was there for a while closes what was said before it.
    f.conn.execute("UPDATE cards SET created_at = created_at - 3600 WHERE id = ?", [page.0 as i64]).unwrap();
    assert!(f.found("violin").is_empty());
}

/// What can't be read isn't "nothing locked".
#[test]
fn locks_that_cant_be_read_give_nothing() {
    let mut f = f("unreadable");
    let id = f.say(None, "Bow", &[(U, "bow")]);
    ai_lock::FAIL_READS.with(|x| x.set(true));
    let r = f.ask(json!({ "query": "bow" }));
    ai_lock::FAIL_READS.with(|x| x.set(false));
    assert_eq!(r, Err(ai_lock::UNREADABLE.into()));
    // The launch's check didn't get through.
    persistence::write_meta(ai_lock::READ_RULE_KEY, "");
    assert_eq!(f.ask(json!({ "query": "bow" })), Err(ai_lock::READ_RULE_UNSAVED.into()));
    persistence::write_meta(ai_lock::READ_RULE_KEY, "2");
    assert_eq!(f.found("bow"), [id]);
    persistence::write_meta("ai.chat_cut", "damaged");
    assert!(f.found("bow").is_empty());
    assert_eq!(f.whole(id), NO_CHAT);
}

/// A library whose chats don't sync: lines have no clock, and a cut is a
/// count.
#[test]
fn chats_that_dont_sync_are_searched_and_cut_too() {
    let _dir = TestDir::new("past-chats-unsynced");
    let mut conn = persistence::open().unwrap();
    let mut lib = Library::new();
    let note = lib.create_note("Zebrafish diary", None).unwrap();
    persistence::save_changes_in(&conn, &mut lib, 100).unwrap();
    persistence::write_setting(|c| crate::settings::Change::AiTool(TOOL, true).write_in(c)).unwrap();
    let id = store::save_chat_in(&mut conn, None, "Bow", &[ChatLine::new(U, "bow one")], 86_400 * 365).unwrap();
    let ask = |conn: &Connection| answer_in(conn, &json!({ "query": "bow" })).unwrap();
    assert!(ask(&conn).contains("bow one") && ask(&conn).contains("1971"));
    ai_lock::set_in(&conn, List::Locked, &[note], true).unwrap();
    assert!(!ask(&conn).contains("bow one"));
    store::save_chat_in(&mut conn, Some(id), "Bow", &[ChatLine::new(U, "bow one"), ChatLine::new(U, "bow two")], 86_400 * 366).unwrap();
    assert!(ask(&conn).contains("bow two") && !ask(&conn).contains("bow one"));
}

/// Through the app: refused while it's off; on, answered in the background,
/// and not at all once the AI was stopped.
#[gpui::test]
fn the_app_answers_in_the_background(cx: &mut gpui::TestAppContext) {
    use crate::mcp_bridge::{Call, route_call, stop_calls};
    let _dir = persistence::held_test_dir("past-chats-app");
    let conn = persistence::open().unwrap();
    persistence::save_chat(None, "Bow", &[Line::User("bow hold".into())]).unwrap();
    let call = |cx: &mut gpui::TestAppContext| {
        let (reply, got) = std::sync::mpsc::channel();
        let c = Call::new(TOOL, json!({ "query": "bow" }), reply);
        assert_eq!(cx.update(|cx| route_call(c, cx)), None);
        got
    };
    let got = call(cx);
    assert!(crate::ai_tools::refused(&got.try_recv().unwrap().unwrap_err()).is_some(), "off until it's switched on");
    persistence::write_setting(|c| crate::settings::Change::AiTool(TOOL, true).write_in(c)).unwrap();
    let got = call(cx);
    assert!(got.try_recv().is_err(), "nothing is read on the main thread");
    cx.run_until_parked();
    assert!(got.try_recv().unwrap().unwrap()[0]["text"].as_str().unwrap().contains("bow hold"));
    let got = call(cx);
    stop_calls();
    cx.run_until_parked();
    assert!(got.try_recv().unwrap().is_err(), "stopped meanwhile (a lock stops it too)");
    // The app closed: the same tool.
    let ctx = crate::mcp::Ctx { assets: std::path::Path::new("/nonexistent"), web_ok: false };
    let r = crate::mcp::direct_in(&conn, &ctx, TOOL, &json!({ "query": "bow" }), 1).unwrap();
    assert!(r[0]["text"].as_str().unwrap().contains("bow hold"));
}

#[test]
fn its_steps_have_words() {
    let step = |args: Value| crate::live_steps::for_call(TOOL, &args, &crate::chat::Activity::Searching).done;
    assert_eq!(step(json!({ "query": "bow hold" })), "Searched past chats for \u{201C}bow hold\u{201D}");
    assert_eq!(step(json!({ "chat": 3 })), "Read a past chat");
    assert_eq!(step(Value::Null), "Searched past chats", "a chat opened again");
}

/// 500 made-up chats of 40 messages, 1,600 notes, 50 of them locked. For
/// the time: `cargo test --bin learning-skills-app -- --ignored a_long_history --nocapture`.
#[test]
#[ignore = "a measurement"]
fn a_long_history() {
    let mut f = f("long");
    for i in 0..1600 {
        let id = f.lib.create_note(format!("Made-up note {i}"), if i < 50 { Some(f.diary) } else { None }).unwrap();
        f.lib.get_mut(id).unwrap().blocks = from_markdown(&format!("Line {i} of a made-up note with a few more words in it.\n\n").repeat(30));
    }
    persistence::save_changes_in(&f.conn, &mut f.lib, 100).unwrap();
    f.lock(f.diary, true);
    let reply = "Some **words** of an answer, long enough to be like one, with a list:\n\n- one thing\n- another thing\n\n".repeat(8);
    for i in 0..500 {
        let rare = format!("Question {i} about bows");
        let lines: Vec<(&str, &str)> = (0..40).map(|n| if n % 2 == 0 { (U, rare.as_str()) } else { (A, reply.as_str()) }).collect();
        f.say(None, &format!("Chat {i}"), &lines);
    }
    for q in ["question 3 bows", "another thing", "nowhere"] {
        let t = std::time::Instant::now();
        let n = f.found(q).len();
        println!("{q}: {:?}, {n} chats", t.elapsed());
    }
}
