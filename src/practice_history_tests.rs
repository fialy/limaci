//! `practice_history`: reading entries, when an idea comes back, which
//! notes are looked at, and that a locked note leaves no trace. Made-up
//! notes only; today is always given.
use super::*;
use learning_skills_core::BlockId;
use learning_skills_core::ai_access::Trust;
use learning_skills_core::format::markdown::from_markdown;

fn day(s: &str) -> i64 {
    day_of(&s.to_lowercase()).unwrap_or_else(|| panic!("{s}"))
}

/// 27 Dec 2026.
fn today() -> i64 {
    day("27 Dec 2026")
}

fn entry(line: &str) -> Entry {
    match read_line(line, today()) {
        Line::Entry(e) => e,
        other => panic!("{line}: {other:?}"),
    }
}

// ---- one line ----

#[test]
fn the_agreed_line_is_read() {
    let e = entry("On twos \u{b7} solved with help \u{b7} 26 Dec 2026 \u{b7} 12 min");
    assert_eq!(e, Entry { idea: "On twos".into(), solved: Solved::Help, slow: false, day: today() - 1, minutes: Some(12), still_open: None });
    assert_eq!(written(e.day), "26 Dec 2026");
}

#[test]
fn every_form_of_a_line_is_read() {
    let want = |line: &str, solved, slow, minutes| {
        let e = entry(line);
        assert_eq!((e.idea.as_str(), e.solved, e.slow, e.day, e.minutes), ("On twos", solved, slow, today() - 1, minutes), "{line}");
    };
    for (line, solved, slow, minutes) in [
        ("On twos · solved alone · 26 Dec 2026", Solved::Alone, false, None),
        ("On twos · alone · 26 Dec 2026 · 5 minutes", Solved::Alone, false, Some(5)),
        ("On twos · with help · 26 December 2026 · 5min", Solved::Help, false, Some(5)),
        ("On twos · Not Yet · 26 DEC 2026", Solved::NotYet, false, None),
        ("On twos · solved alone, felt slow · 26 Dec 2026 · 9 min", Solved::Alone, true, Some(9)),
        ("On twos · solved alone · felt slow · 26 Dec 2026", Solved::Alone, true, None),
        ("On twos · solved alone · 26 Dec 2026 · 9 min · Felt slow", Solved::Alone, true, Some(9)),
        ("On twos·solved alone·26 Dec 2026", Solved::Alone, false, None),
        ("  On   twos  ·  solved   alone ·  26  Dec  2026  ", Solved::Alone, false, None),
        ("On twos • solved alone • 26th December, 2026", Solved::Alone, false, None),
        ("On twos · solved alone · Dec 26, 2026", Solved::Alone, false, None),
        ("**On twos** · *solved alone* · `26 Dec 2026`", Solved::Alone, false, None),
        ("**On twos · solved alone** · 26 Dec 2026", Solved::Alone, false, None),
        ("- On twos · solved alone · 26 Dec 2026.", Solved::Alone, false, None),
        ("> - [x] On twos · solved alone · 26 Dec 2026", Solved::Alone, false, None),
        ("[!note] On twos · solved alone · 26 Dec 2026", Solved::Alone, false, None),
        ("On twos · solved alone (but felt slow) · 26 Dec 2026", Solved::Alone, true, None),
        ("On twos · solved alone; felt slow · 26 Dec 2026", Solved::Alone, true, None),
        ("On twos · solved alone - felt slow · 26 Dec 2026", Solved::Alone, true, None),
        ("On twos · solved alone but felt slow · 26 Dec 2026", Solved::Alone, true, None),
        ("3. On twos · solved alone · 26 Dec 2026", Solved::Alone, false, None),
    ] {
        want(line, solved, slow, minutes);
    }
}

#[test]
fn every_month_is_read_in_full_and_short() {
    for (i, m) in MONTHS.iter().enumerate() {
        for name in [m.to_string(), m[..3].to_string()] {
            let d = day_of(&format!("3 {name} 2025")).unwrap_or_else(|| panic!("{name}"));
            assert_eq!(crate::ai_panel_header::civil(d), (2025, i as u32 + 1, 3), "{name}");
        }
    }
    assert_eq!(day_of("3 sept 2025"), day_of("3 sep 2025"));
}

#[test]
fn a_name_may_hold_a_dot_or_a_result() {
    assert_eq!(entry("Ease · in and out · solved alone · 26 Dec 2026").idea, "Ease · in and out");
    let e = entry("Doing it alone · not yet · solved alone · 26 Dec 2026");
    assert_eq!((e.idea.as_str(), e.solved), ("Doing it alone · not yet", Solved::Alone), "the last result is the result");
    assert_eq!(entry("A* · alone · 26 Dec 2026").idea, "A*", "a mark that opens nothing is the name's");
}

#[test]
fn prose_isnt_an_entry() {
    for line in [
        "",
        "I solved it alone on 26 Dec 2026.",
        "We met on 26 Dec 2026 · it rained",
        "Bread · milk · eggs",
        "He solved that one alone · 26 Dec 2026",
        "26 Dec 2026 · Paris · 12 min",
        "On twos · solved alone / solved with help / not yet · 26 Dec 2026",
        "not yet · maybe later",
        "Homework · not yet finished · 26 Dec 2026",
        "Still open: the shop · 26 Dec 2026",
    ] {
        assert_eq!(read_line(line, today()), Line::Other, "{line}");
    }
}

#[test]
fn a_result_without_a_usable_date_is_unreadable_and_no_date_is_guessed() {
    for line in [
        "On twos · solved alone",
        "On twos · solved alone · 26 Dec",
        "On twos · solved alone · 26 Dec 26",
        "On twos · solved alone · 12/11/2026",
        "On twos · solved alone · yesterday",
        "On twos · solved alone · 31 Feb 2026",
        "On twos · solved alone · 29 Feb 2026",
        "On twos · solved alone · 0 Dec 2026",
        "On twos · solved alone · 26 Foo 2026",
        "On twos · 26 Dec 2026 · solved alone",
    ] {
        assert_eq!(read_line(line, today()), Line::Unreadable(NO_DATE), "{line}");
    }
    assert_eq!(read_line("On twos · solved with help, 12 min · 26 Dec 2026", today()), Line::Unreadable(NO_RESULT));
    assert!(matches!(read_line("On twos · solved alone · 29 Feb 2024", today()), Line::Entry(_)), "a leap day");
    assert_eq!(read_line("· solved alone · 26 Dec 2026", today()), Line::Unreadable(NO_NAME));
    assert_eq!(read_line("solved alone · 26 Dec 2026", today()), Line::Unreadable(NO_NAME));
    assert_eq!(read_line("On twos · solved alone · 28 Dec 2026", today()), Line::Unreadable(FUTURE), "tomorrow");
    assert!(matches!(read_line("On twos · solved alone · 27 Dec 2026", today()), Line::Entry(_)), "today");
}

#[test]
fn whats_still_open_is_read() {
    let e = entry("On twos · not yet · 1 Dec 2026 · Still open: this · and that");
    assert_eq!(e.still_open.as_deref(), Some("this · and that"), "on the entry's own line");
    for line in ["Still open: counted twice.", "still open : counted twice.", "**Still open:** counted twice.", "> *Still open*: counted twice."] {
        assert_eq!(still_open(line).as_deref(), Some("counted twice."), "{line}");
    }
    for line in ["Still open", "Still open:", "Still opening: x", "It's still open: x"] {
        assert_eq!(still_open(line), None, "{line}");
    }
}

// ---- when an idea comes back ----

/// Results as "a" (alone), "h" (help), "n" (not yet), "s" (alone, slow),
/// each on a day.
fn results(list: &[(char, i64)]) -> Vec<Entry> {
    list.iter()
        .map(|&(c, day)| Entry {
            idea: "On twos".into(),
            solved: match c {
                'n' => Solved::NotYet,
                'h' => Solved::Help,
                _ => Solved::Alone,
            },
            slow: c == 's',
            day,
            minutes: None,
            still_open: None,
        })
        .collect()
}

#[test]
fn the_score_leans_on_the_latest() {
    let s = |cs: &str| score(&results(&cs.chars().map(|c| (c, 0)).collect::<Vec<_>>()));
    let near = |a: f64, b: f64| assert!((a - b).abs() < 0.005, "{a} {b}");
    near(s("aaann"), 0.64);
    near(s("nnaaa"), 0.14);
    near(s("n"), 0.4);
    near(s("h"), 0.2);
    near(s(""), 0.);
}

#[test]
fn one_miss_is_no_pattern_two_are() {
    let p = |cs: &str| pattern(&results(&cs.chars().map(|c| (c, 0)).collect::<Vec<_>>()));
    assert!(!p("n"), "one miss, however high its score");
    assert!(!p("an"));
    assert!(p("nn") && p("hh") && p("nan"));
    assert!(!p("nnaaa"), "long since better");
}

#[test]
fn each_rule_says_its_day() {
    for (list, want, what) in [
        (&[('n', 100)][..], Next::On(107), "a miss"),
        (&[('h', 100)], Next::On(107), "with help"),
        (&[('a', 100)], Next::On(130), "alone"),
        (&[('s', 100)], Next::On(107), "alone, but slow"),
        (&[('a', 100), ('a', 110)], Next::On(130), "a month from the first solo one"),
        (&[('h', 90), ('a', 100), ('a', 126)], Next::On(130), "a day too early for the month"),
        (&[('h', 90), ('a', 100), ('a', 127)], Next::Finished, "three days early counts"),
        (&[('a', 100), ('a', 130)], Next::Finished, "a month later"),
        (&[('a', 100), ('s', 130)], Next::On(137), "a month later, slow"),
        (&[('a', 100), ('s', 130), ('a', 137)], Next::Finished, "and then not"),
        (&[('a', 100), ('a', 130), ('n', 200)], Next::On(207), "a miss opens it again"),
        (&[('a', 100), ('a', 130), ('n', 200), ('a', 207)], Next::On(237), "a new run"),
        (&[('n', 90), ('n', 95), ('a', 100)], Next::On(107), "two misses: a check first"),
        (&[('n', 90), ('n', 95), ('a', 100), ('a', 106)], Next::On(107), "too early for the check"),
        (&[('n', 90), ('n', 95), ('a', 100), ('a', 107)], Next::On(137), "the check, then a month from it"),
        (&[('n', 90), ('n', 95), ('a', 100), ('a', 107), ('a', 137)], Next::Finished, "and done"),
        (&[('n', 90), ('h', 95), ('a', 100)], Next::On(130), "only one of the two was a miss"),
        (&[('a', 80), ('n', 95), ('a', 100)], Next::On(130), "one miss"),
        (&[('n', 90), ('n', 95), ('n', 100)], Next::NoteFirst, "three in a row"),
        (&[('n', 90), ('n', 95), ('n', 96), ('n', 100)], Next::NoteFirst, "four"),
        (&[('n', 90), ('n', 95), ('h', 96), ('n', 100)], Next::On(107), "not in a row"),
        (&[('n', 90), ('n', 95), ('n', 96), ('h', 100)], Next::On(107), "three, but not at the end"),
    ] {
        assert_eq!(next(&results(list)), want, "{what}");
    }
}

// ---- the notes ----

struct Notes {
    lib: Library,
    anim: DocId,
    timing: DocId,
    easing: DocId,
    spacing: DocId,
    far: DocId,
    camera: DocId,
    linked: DocId,
}

/// Animation › (Timing › Spacing › Far, Easing), and at the top Camera
/// and Linked. Each has one result, its idea named after the note.
fn notes() -> Notes {
    let mut lib = Library::new();
    let mut add = |t: &str, p| lib.create_note(t, p).unwrap();
    let anim = add("Animation", None);
    let timing = add("Timing", Some(anim));
    let easing = add("Easing", Some(anim));
    let spacing = add("Spacing", Some(timing));
    let far = add("Far", Some(spacing));
    let camera = add("Camera", None);
    let linked = add("Linked", None);
    let mut n = Notes { lib, anim, timing, easing, spacing, far, camera, linked };
    for id in [anim, timing, easing, spacing, far, camera, linked] {
        let t = n.lib.get(id).unwrap().title.text.clone();
        n.set(id, &format!("{t} idea · not yet · 1 Dec 2026"));
    }
    n
}

impl Notes {
    fn set(&mut self, id: DocId, md: &str) {
        self.lib.get_mut(id).unwrap().blocks = from_markdown(md);
    }
}

fn ask_in(lib: &Library, access: &AiAccess, id: DocId, links: bool) -> Value {
    serde_json::from_str(&answer(lib, access, &json!({ "note": id.0.to_string(), "links": links }), today()).unwrap()).unwrap()
}

fn ask(lib: &Library, id: DocId) -> Value {
    ask_in(lib, &AiAccess::default(), id, false)
}

fn list<'a>(v: &'a Value, part: &str, key: &str) -> Vec<&'a str> {
    v[part].as_array().map(|a| a.iter().map(|x| x[key].as_str().unwrap()).collect()).unwrap_or_default()
}

fn names(v: &Value) -> Vec<&str> {
    v["names"].as_array().map(|a| a.iter().map(|x| x.as_str().unwrap()).collect()).unwrap_or_default()
}

#[test]
fn it_looks_one_step_around_the_note() {
    let n = notes();
    assert_eq!(names(&ask(&n.lib, n.timing)), ["Animation idea", "Easing idea", "Spacing idea", "Timing idea"], "parent, sibling, child; not the child's child");
    assert_eq!(names(&ask(&n.lib, n.spacing)), ["Far idea", "Spacing idea", "Timing idea"], "not the parent's sibling");
    let v = ask(&n.lib, n.easing);
    assert_eq!(list(&v, "looked_at", "title"), ["Animation", "Timing", "Easing"]);
}

#[test]
fn a_top_level_note_has_no_siblings() {
    let n = notes();
    assert_eq!(names(&ask(&n.lib, n.camera)), ["Camera idea"]);
    assert_eq!(names(&ask(&n.lib, n.anim)), ["Animation idea", "Easing idea", "Timing idea"], "its children, no other top-level note");
}

#[test]
fn links_are_followed_only_when_asked_and_one_step() {
    let mut n = notes();
    let (slug_linked, slug_camera, slug_far) = (n.lib.slug(n.linked).unwrap().to_string(), n.lib.slug(n.camera).unwrap().to_string(), n.lib.slug(n.far).unwrap().to_string());
    // Camera links out to Linked, Far links in to Camera, Linked on to Easing.
    n.set(n.camera, &format!("See [[{slug_linked}]].\n\nCamera idea · not yet · 1 Dec 2026"));
    n.set(n.far, &format!("From [[{slug_camera}]].\n\nFar idea · not yet · 1 Dec 2026"));
    n.set(n.linked, "On to [[Easing]].\n\nLinked idea · not yet · 1 Dec 2026");
    assert_eq!(names(&ask(&n.lib, n.camera)), ["Camera idea"], "off by default");
    let on = |id| ask_in(&n.lib, &AiAccess::default(), id, true);
    assert_eq!(names(&on(n.camera)), ["Camera idea", "Far idea", "Linked idea"], "out and in, not Linked's own link");
    assert!(names(&on(n.linked)).contains(&"Easing idea"), "a link by its title");
    // Linked both ways, and a sibling: still once.
    n.set(n.camera, &format!("[[{slug_far}]]\n\nCamera idea · not yet · 1 Dec 2026"));
    let v = ask_in(&n.lib, &AiAccess::default(), n.camera, true);
    assert_eq!(list(&v, "looked_at", "title"), ["Camera", "Far"]);
    assert_eq!(v["due"][0]["results"].as_array().unwrap().len(), 1);
}

#[test]
fn results_are_found_in_every_kind_of_block_that_holds_words() {
    use learning_skills_core::{Block, BlockKind, RichText};
    let mut n = notes();
    n.set(
        n.camera,
        "- outer\n  - List · not yet · 1 Dec 2026\n    Still open: in a list\n\n> [!note] Results\n> Quote · with help · 1 Dec 2026\n> **Still open:** in a quote\n\n\
         **Bold** · *solved alone* · 1 Dec 2026\n\n```\nCode · not yet · 1 Dec 2026\n```\n\n| a |\n|---|\n| Cell · not yet · 1 Dec 2026 |",
    );
    // A callout as the editor makes it: its words in blocks under it.
    let text = |t: &str| Block { text: RichText::plain(t), ..Block::new(BlockId(77), BlockKind::Text) };
    let mut callout = Block::new(BlockId(76), BlockKind::Callout);
    let mut quote = Block::new(BlockId(75), BlockKind::Quote);
    quote.children = vec![text("Deep · not yet · 1 Dec 2026"), text("Still open: under a callout")];
    callout.children = vec![quote];
    n.lib.get_mut(n.camera).unwrap().blocks.push(callout);
    let v = ask(&n.lib, n.camera);
    assert_eq!(names(&v), ["Bold", "Deep", "List", "Quote"]);
    let open: Vec<(&str, &str)> = v["due"].as_array().unwrap().iter().map(|d| (d["idea"].as_str().unwrap(), d["results"][0]["still_open"].as_str().unwrap_or(""))).collect();
    for want in [("Deep", "under a callout"), ("List", "in a list"), ("Quote", "in a quote")] {
        assert!(open.contains(&want), "{open:?}");
    }
    assert!(v.to_string().contains("\"block\":\"77\""), "block ids as text: {v}");
}

#[test]
fn still_open_belongs_to_the_entry_right_before_it() {
    let mut n = notes();
    n.set(
        n.camera,
        "One · not yet · 1 Dec 2026\n\nStill open: next block\n\nTwo · not yet · 1 Dec 2026\n\nOther words.\n\nStill open: nobody's\n\nThree · not yet · 1 Dec 2026\nFour · not yet · soon\nStill open: the unreadable one's",
    );
    let v = ask(&n.lib, n.camera);
    let open = |idea: &str| v["due"].as_array().unwrap().iter().find(|d| d["idea"] == idea).unwrap()["results"][0].get("still_open").cloned();
    assert_eq!(open("One"), Some(json!("next block")));
    assert_eq!((open("Two"), open("Three")), (None, None));
    assert_eq!(list(&v, "unreadable", "text"), ["Four · not yet · soon"]);
}

#[test]
fn the_same_name_is_the_same_idea_across_notes_and_ties_keep_their_order() {
    let mut n = notes();
    n.set(n.anim, "On twos · not yet · 10 Dec 2026");
    n.set(n.timing, "on  TWOS · not yet · 1 Dec 2026\n\nTie · solved alone · 1 Dec 2026\n\nTie · not yet · 1 Dec 2026");
    n.set(n.easing, "On Twos · solved with help · 12 Dec 2026 · 8 min");
    n.set(n.spacing, "");
    let v = ask(&n.lib, n.timing);
    assert_eq!(names(&v), ["On Twos", "Tie"], "one idea, as last written");
    let twos = v["due"].as_array().unwrap().iter().find(|d| d["idea"] == "On Twos").unwrap();
    let got: Vec<(&str, &str, &str)> = twos["results"].as_array().unwrap().iter().map(|r| (r["date"].as_str().unwrap(), r["result"].as_str().unwrap(), r["note"].as_str().unwrap())).collect();
    assert_eq!(got, [("1 Dec 2026", "not yet", "Timing"), ("10 Dec 2026", "not yet", "Animation"), ("12 Dec 2026", "solved with help", "Easing")]);
    assert_eq!((&twos["results"][2]["minutes"], &twos["results"][2]["note_id"]), (&json!(8), &json!(n.easing.0)));
    assert_eq!(twos["why"], "not solved alone the last 3 times");
    let tie = v["due"].as_array().unwrap().iter().find(|d| d["idea"] == "Tie").unwrap();
    assert_eq!(tie["why"], "missed last time", "the later line is the later result");
}

#[test]
fn due_first_the_hardest_first_and_the_rest_with_their_day() {
    let mut n = notes();
    n.set(
        n.camera,
        "Twice · not yet · 1 Dec 2026\n\nTwice · not yet · 20 Dec 2026\n\n\
         Once · not yet · 20 Dec 2026\n\n\
         Fresh · with help · 21 Dec 2026\n\n\
         Slow · solved alone, felt slow · 20 Dec 2026\n\n\
         Checked · not yet · 1 Dec 2026\n\nChecked · not yet · 2 Dec 2026\n\nChecked · alone · 20 Dec 2026\n\n\
         Month · alone · 27 Nov 2026\n\n\
         Done · alone · 1 Nov 2026\n\nDone · alone · 1 Dec 2026\n\n\
         Stuck · not yet · 1 Dec 2026\n\nStuck · not yet · 2 Dec 2026\n\nStuck · not yet · 3 Dec 2026\nStill open: all of it",
    );
    let v = ask(&n.lib, n.camera);
    assert_eq!(v["today"], "27 Dec 2026");
    assert_eq!(
        v["due"].as_array().unwrap().iter().map(|d| (d["idea"].as_str().unwrap(), d["why"].as_str().unwrap(), d["keeps_coming_back"] == true)).collect::<Vec<_>>(),
        [
            ("Twice", "missed the last two", true),
            ("Once", "missed last time", false),
            ("Checked", "solved alone after two misses: a check a week later", true),
            ("Month", "solved alone about a month ago: once more to be sure", false),
            ("Slow", "solved alone last time, but it felt slow", false),
        ]
    );
    assert_eq!(
        v["others"].as_array().unwrap().iter().map(|d| (d["idea"].as_str().unwrap(), d["next"].as_str().unwrap())).collect::<Vec<_>>(),
        [("Stuck", "go back to its note first"), ("Fresh", "comes back 28 Dec 2026"), ("Done", "finished")]
    );
    assert_eq!(v["others"][0]["last"]["still_open"], "all of it");
    assert!(!v.to_string().contains("score"), "no raw score");
    assert!(v.get("left_out").is_none());
}

#[test]
fn all_is_counted_but_only_some_is_sent_and_it_says_so() {
    let mut n = notes();
    let mut md = String::new();
    // Hard last in the note: counted before anything is cut.
    for i in 0..50 {
        md.push_str(&format!("Easy {i:02} · with help · 1 Dec 2026\n\n"));
    }
    for d in 1..=9 {
        md.push_str(&format!("Hard · {} · {d} Dec 2026\n\n", if d % 3 == 0 { "with help" } else { "not yet" }));
    }
    for i in 0..12 {
        md.push_str(&format!("Bad {i} · not yet · someday\n\n"));
    }
    for d in 1..=3 {
        md.push_str(&format!("Stuck · not yet · {d} Dec 2026\n\n"));
    }
    n.set(n.camera, &md);
    let v = ask(&n.lib, n.camera);
    let due = v["due"].as_array().unwrap();
    assert_eq!((due[0]["idea"].as_str(), due[0]["older_results_left_out"].as_u64()), (Some("Hard"), Some(3)));
    assert_eq!(due[0]["results"][5]["date"], "9 Dec 2026", "the newest");
    assert_eq!(due.iter().map(|d| d["results"].as_array().unwrap().len()).sum::<usize>(), SENT);
    assert_eq!(v["names"].as_array().unwrap().len(), 52, "every name");
    assert_eq!(list(&v, "others", "next"), ["go back to its note first"], "always sent: no new problem for it");
    assert_eq!(v["unreadable"].as_array().unwrap().len(), UNREADABLE_SENT);
    assert_eq!(v["left_out"], json!(["26 more due ideas", "2 more unreadable lines"]));
}

#[test]
fn nothing_found_says_what_to_ask() {
    let mut n = notes();
    n.set(n.camera, "Only words.\n\nTry · not yet · tomorrow");
    let v = ask(&n.lib, n.camera);
    assert!(v["found"].as_str().unwrap().contains("up to two things they found hard"), "{v}");
    assert_eq!(v["today"], "27 Dec 2026");
    assert_eq!(list(&v, "unreadable", "why"), [NO_DATE]);
    assert_eq!(list(&v, "looked_at", "title"), ["Camera"]);
}

#[test]
fn a_date_to_come_breaks_nothing_and_is_said() {
    let mut n = notes();
    n.set(n.camera, "On twos · not yet · 1 Dec 2026\n\nOn twos · solved alone · 1 Jan 2030");
    let v = ask(&n.lib, n.camera);
    assert_eq!(v["due"][0]["why"], "missed last time");
    assert_eq!(list(&v, "unreadable", "why"), [FUTURE]);
}

// ---- locked and hands-off notes ----

/// The placeholders' numbers out: the map is shared by the tests.
fn same_shape(v: &Value) -> String {
    let s = v.to_string();
    let mut parts = s.split("link not shown ");
    let mut out = parts.next().unwrap_or_default().to_string();
    for p in parts {
        out.push_str("link not shown N");
        out.push_str(p.trim_start_matches(|c: char| c.is_ascii_digit() || c == '-'));
    }
    out
}

/// The library with a locked note in it, and the one without that note,
/// answer alike from every note, with links and without.
#[test]
fn a_locked_note_reads_as_no_note_at_all() {
    // Where the locked note is: beside, under, linked to and from.
    let build = |with: bool| {
        let mut n = notes();
        let locked = with.then(|| {
            let id = n.lib.add_with_slug("Easing", Some(n.anim), "1a2").unwrap();
            let under = n.lib.add_with_slug("Under Timing", Some(n.timing), "1a3").unwrap();
            let top = n.lib.add_with_slug("Secret", None, "1a4").unwrap();
            let slug = n.lib.slug(n.timing).unwrap().to_string();
            n.set(id, "Hidden idea · not yet · 1 Dec 2026\n\nTiming idea · solved alone · 2 Dec 2026\n\nHidden · not yet · soon");
            n.set(under, "Hidden idea · not yet · 3 Dec 2026");
            n.set(top, &format!("[[{slug}]] [[Linked]]\n\nHidden idea · not yet · 3 Dec 2026"));
            vec![id, under, top]
        });
        n.set(
            n.timing,
            "See [[1a4]] and [[1a2|its words]].\n\nTiming idea · not yet · 1 Dec 2026\n\n[[1a4|Secret words]] · not yet · 1 Dec 2026\nStill open: see [[1a2]].\n\n[[1a4]] · with help · one day\n\n\
             `[[1a4|Secret words]]` in code · not yet · 1 Dec 2026\n\n> [!note] Results\n> By [[1a4|Secret words]] · not yet · 1 Dec 2026",
        );
        // Typed out in a callout's own words, and in a title.
        let mut callout = learning_skills_core::Block::new(BlockId(1), learning_skills_core::BlockKind::Callout);
        callout.text = RichText::plain("After [[1a4|Secret words]] · not yet · 1 Dec 2026");
        n.lib.get_mut(n.timing).unwrap().blocks.push(callout);
        n.lib.get_mut(n.spacing).unwrap().title = RichText::plain("Plan [[1a4|Secret words]]");
        n.set(n.linked, "To [[Easing]].\n\nLinked idea · not yet · 1 Dec 2026");
        // Block ids alike in both.
        for id in [n.anim, n.timing, n.easing, n.spacing, n.far, n.camera, n.linked] {
            for (i, b) in n.lib.get_mut(id).unwrap().blocks.iter_mut().enumerate() {
                b.id = BlockId(id.0 * 100 + i as u64);
            }
        }
        (n, AiAccess::new(Trust::EditsAllowed, locked.unwrap_or_default(), []))
    };
    let ((a, a_access), (b, b_access)) = (build(true), build(false));
    for (x, y) in [(a.anim, b.anim), (a.timing, b.timing), (a.easing, b.easing), (a.spacing, b.spacing), (a.camera, b.camera), (a.linked, b.linked)] {
        for links in [false, true] {
            let (with, without) = (same_shape(&ask_in(&a.lib, &a_access, x, links)), same_shape(&ask_in(&b.lib, &b_access, y, links)));
            assert_eq!(with, without);
            for told in ["Hidden", "Secret", "Under Timing", "1a2", "1a3", "1a4", "its words"] {
                assert!(!with.contains(told), "{told}: {with}");
            }
        }
    }
    let v = ask_in(&a.lib, &a_access, a.timing, true);
    assert!(names(&v).iter().any(|n| n.starts_with("[[link not shown ")), "a name to write back: {v}");
    for part in ["By [[link", "After [[link", "in code", "Plan link not shown"] {
        assert!(v.to_string().contains(part), "{part}: {v}");
    }
    // Unlocked, it's all there: the test bites.
    assert!(ask_in(&a.lib, &AiAccess::default(), a.timing, true).to_string().contains("Hidden idea"));
}

#[test]
fn a_locked_parent_is_no_parent() {
    let n = notes();
    let access = AiAccess::new(Trust::EditsAllowed, [n.anim], []);
    let v = ask_in(&n.lib, &access, n.timing, false);
    assert_eq!(names(&v), ["Spacing idea", "Timing idea"], "no siblings, which would say there is one");
    assert_eq!(list(&v, "looked_at", "title"), ["Timing", "Spacing"]);
}

#[test]
fn a_locked_note_asked_for_is_no_such_note() {
    let n = notes();
    let access = AiAccess::new(Trust::EditsAllowed, [n.timing], []);
    let e = |s: String| answer(&n.lib, &access, &json!({ "note": s }), today()).unwrap_err().replace(&s, "X");
    assert_eq!(e(n.timing.0.to_string()), e("999999".into()));
    assert_eq!(e(n.lib.slug(n.timing).unwrap().to_string()), "no such note: X");
    assert!(answer(&n.lib, &access, &json!({}), today()).is_err());
}

// ---- what's still open under a note ----

fn ask_under(lib: &Library, access: &AiAccess, id: DocId) -> Value {
    serde_json::from_str(&answer(lib, access, &json!({ "note": id.0.to_string(), "under": true }), today()).unwrap()).unwrap()
}

#[test]
fn under_a_note_every_depth_is_looked_at_and_nothing_beside_it() {
    let n = notes();
    let a = AiAccess::default();
    let v = ask_under(&n.lib, &a, n.anim);
    assert_eq!(list(&v, "open", "idea"), ["Animation idea", "Timing idea", "Spacing idea", "Far idea", "Easing idea"], "four levels, not Camera or Linked");
    assert_eq!(v["notes_looked_at"], 5);
    assert_eq!(v["open"][3]["note"], "Far");
    assert_eq!(v["open"][3]["note_id"], n.far.0);
    assert_eq!(list(&ask_under(&n.lib, &a, n.spacing), "open", "idea"), ["Spacing idea", "Far idea"], "not its parent");
    for part in ["due", "others", "names", "looked_at", "found"] {
        assert!(v.get(part).is_none(), "{part}: {v}");
    }
}

#[test]
fn only_what_the_latest_entry_leaves_open_is_given_newest_first() {
    let mut n = notes();
    n.set(n.anim, "Solved since · not yet · 1 Dec 2026\nStill open: the first half.\n\nHelped · with help · 2 Dec 2026\n\nWords about it.");
    n.set(n.timing, "Alone but · solved alone · 9 Dec 2026\nStill open: why it works.\n\nMissed · not yet · 20 Dec 2026 · 8 min");
    n.set(n.far, "Nothing here.");
    n.set(n.spacing, "Bad · not yet · someday");
    n.set(n.easing, "Open again · solved alone · 1 Dec 2026\n\nOpen again · with help · 12 Dec 2026\nStill open: the end.\n\nsolved SINCE · solved alone · 3 Dec 2026");
    let v = ask_under(&n.lib, &AiAccess::default(), n.anim);
    assert_eq!(list(&v, "open", "idea"), ["Missed", "Open again", "Alone but"], "{v}");
    assert_eq!((v["open"][1]["still_open"].as_str(), v["open"][1]["date"].as_str()), (Some("the end."), Some("12 Dec 2026")));
    assert_eq!((v["open"][0]["result"].as_str(), v["open"][0]["minutes"].as_u64()), (Some("not yet"), Some(8)));
    assert_eq!(list(&v, "unreadable", "text"), ["Bad · not yet · someday"], "maybe open: said, not passed over");
}

#[test]
fn nothing_open_is_an_empty_list() {
    let mut n = notes();
    n.set(n.camera, "Fine · solved alone · 1 Dec 2026");
    let v = ask_under(&n.lib, &AiAccess::default(), n.camera);
    assert_eq!(v["open"], json!([]));
    assert!(v.get("left_out").is_none() && v.get("found").is_none());
    n.set(n.camera, "Only words.");
    let v = ask_under(&n.lib, &AiAccess::default(), n.camera);
    assert!(v["found"].as_str().unwrap().contains("none that could be read"), "{v}");
}

#[test]
fn one_name_far_apart_is_two_ideas_and_one_day_closes_nothing() {
    let mut n = notes();
    for id in [n.anim, n.timing, n.easing, n.spacing] {
        n.set(id, "Nothing here.");
    }
    n.set(n.far, "Signs · not yet · 1 Dec 2026");
    n.set(n.easing, "Signs · solved alone · 20 Dec 2026");
    let a = AiAccess::default();
    assert_eq!(list(&ask_under(&n.lib, &a, n.anim), "open", "note"), ["Far"], "solved in another part: still open here");
    n.set(n.spacing, "Signs · solved alone · 20 Dec 2026");
    assert_eq!(ask_under(&n.lib, &a, n.anim)["open"], json!([]), "one step away: the same idea");
    n.set(n.spacing, "Signs · solved alone · 1 Dec 2026");
    assert_eq!(list(&ask_under(&n.lib, &a, n.anim), "open", "note"), ["Far"], "the same day in two notes: which was later isn't known");
}

#[test]
fn three_misses_say_the_note_comes_first() {
    let mut n = notes();
    n.set(n.camera, "Hard · not yet · 1 Dec 2026\n\nHard · not yet · 2 Dec 2026\n\nHard · not yet · 3 Dec 2026\n\nNew · not yet · 1 Dec 2026");
    let v = ask_under(&n.lib, &AiAccess::default(), n.camera);
    assert_eq!(list(&v, "open", "idea"), ["Hard", "New"]);
    assert_eq!((v["open"][0]["next"].as_str(), v["open"][1].get("next")), (Some(NOTE_FIRST), None));
}

#[test]
fn many_open_are_cut_and_it_says_how_many() {
    let mut n = notes();
    let md: Vec<String> = (0..OPEN_SENT + 5).map(|i| format!("Idea {i} · not yet · 1 Dec 2026")).collect();
    n.set(n.camera, &md.join("\n\n"));
    n.set(n.linked, "x");
    let v = ask_under(&n.lib, &AiAccess::default(), n.camera);
    assert_eq!(v["open"].as_array().unwrap().len(), OPEN_SENT);
    assert!(v["left_out"][0].as_str().unwrap().starts_with("5 more open, "), "{v}");
}

/// A locked note, and what's under it, leaves nothing: the answer is the
/// one of a library where they aren't there, the count too.
#[test]
fn a_locked_note_under_it_leaves_no_trace() {
    let build = |with: bool| {
        let mut n = notes();
        let mut locked = Vec::new();
        if with {
            let l = n.lib.add_with_slug("Secret", Some(n.timing), "1a4").unwrap();
            let seen = n.lib.add_with_slug("Seen", Some(l), "1a5").unwrap();
            n.set(l, "Hidden idea · not yet · 1 Dec 2026\n\nTiming idea · solved alone · 9 Dec 2026\n\nHidden · not yet · soon");
            n.set(seen, "Seen idea · not yet · 1 Dec 2026");
            locked.push(l);
        }
        n.set(n.timing, "Timing idea · not yet · 1 Dec 2026\nStill open: see [[1a4|Secret words]].");
        for id in [n.anim, n.timing, n.easing, n.spacing, n.far] {
            for (i, b) in n.lib.get_mut(id).unwrap().blocks.iter_mut().enumerate() {
                b.id = BlockId(id.0 * 100 + i as u64);
            }
        }
        (n, AiAccess::new(Trust::EditsAllowed, locked, []))
    };
    let ((a, a_access), (b, b_access)) = (build(true), build(false));
    let with = ask_under(&a.lib, &a_access, a.anim);
    assert_eq!(same_shape(&with), same_shape(&ask_under(&b.lib, &b_access, b.anim)));
    assert!(list(&with, "open", "idea").contains(&"Timing idea"), "a locked note's entry closes nothing: {with}");
    for told in ["Hidden", "Secret", "Seen", "1a4", "1a5"] {
        assert!(!with.to_string().contains(told), "{told}: {with}");
    }
    let unlocked = ask_under(&a.lib, &AiAccess::default(), a.anim).to_string();
    assert!(unlocked.contains("Hidden idea") && unlocked.contains("Seen idea"), "the test bites: {unlocked}");
    let e = |id: String| answer(&a.lib, &a_access, &json!({ "note": id, "under": true }), today()).unwrap_err().replace(&id, "X");
    assert_eq!(e("1a4".into()), e("9z9".into()), "asked for itself: no such note");
}

/// A made-up library of 10,000 notes, 40 blocks each, an entry in every
/// tenth; with `missing`, one entry in ten links to no note. For the time:
/// `cargo test --profile quick --bin learning-skills-app -- --ignored under_a_large_library --nocapture`.
#[test]
#[ignore = "a measurement"]
fn under_a_large_library() {
    for missing in [false, true] {
        let mut lib = Library::new();
        let root = lib.create_note("Root", None).unwrap();
        let mut all = vec![root];
        for i in 1..10_000usize {
            let id = lib.create_note(format!("Note {i}"), Some(all[(i - 1) / 8])).unwrap();
            let mut md = "Some words of a note, with a dot \u{b7} now and then, and more words after it.\n\n".repeat(39);
            if i % 10 == 0 {
                let to = if missing && i % 100 == 0 { "Not there".into() } else { lib.slug(all[i / 2]).unwrap().to_string() };
                md.push_str(&format!("Idea {i} \u{b7} {} \u{b7} 1 Dec 2026\nStill open: see [[{to}]].", if i % 20 == 0 { "not yet" } else { "solved alone" }));
            }
            lib.get_mut(id).unwrap().blocks = from_markdown(&md);
            all.push(id);
        }
        let access = AiAccess::new(Trust::EditsAllowed, [all[5000]], []);
        for _ in 0..3 {
            let t = std::time::Instant::now();
            let s = answer(&lib, &access, &json!({ "note": root.0.to_string(), "under": true }), today()).unwrap();
            let v: Value = serde_json::from_str(&s).unwrap();
            println!("missing {missing}: {:?}, {} notes, {} bytes, {}", t.elapsed(), v["notes_looked_at"], s.len(), v["left_out"]);
        }
    }
}

#[test]
fn a_hands_off_note_is_read() {
    let n = notes();
    let access = AiAccess::new(Trust::ReadOnly, [], [n.anim, n.timing]);
    assert_eq!(names(&ask_in(&n.lib, &access, n.timing, false)).len(), 4);
}

// ---- as the tool ----

fn tool(lib: &mut Library, name: &str, args: Value) -> String {
    let assets = std::env::temp_dir().join("lsk-practice-assets");
    let parts = crate::mcp::apply(lib, &crate::mcp::Ctx { assets: &assets, web_ok: false }, &AiAccess::default(), name, &args).unwrap();
    parts[0]["text"].as_str().unwrap().to_string()
}

/// The two lines the assistant writes, through its own tools, are read
/// back whole: one block of two lines, at the top and in a list.
#[test]
fn what_the_assistant_writes_is_read_back() {
    let mut n = notes();
    let now = written(crate::sidebar::local_day(crate::persistence::now()));
    n.set(n.camera, "Work\n\n- item\n  - inner");
    let s = n.camera.0.to_string();
    let block = |lib: &Library, i: usize| lib.get(n.camera).unwrap().blocks[i].id.0.to_string();
    let md = |idea: &str| format!("{idea} · solved with help · {now} · 12 min\nStill open: counted each drawing twice. One drawing fills two frames.");
    let inner = block(&n.lib, 2);
    tool(&mut n.lib, "insert_after_block", json!({ "id_or_slug": s, "block": inner, "markdown": md("In a list") }));
    let first = block(&n.lib, 0);
    tool(&mut n.lib, "insert_after_block", json!({ "id_or_slug": s, "block": first, "markdown": md("On twos") }));
    tool(&mut n.lib, "append_to_note", json!({ "id_or_slug": s, "markdown": format!("**Bold** · not yet · {now}\n\nStill open: as a block of its own.") }));
    assert_eq!(n.lib.get(n.camera).unwrap().blocks[1].text.text, md("On twos"), "one block, two lines");

    // And once saved as Markdown and read again.
    for again in [false, true] {
        if again {
            let text = learning_skills_core::format::markdown::to_markdown(&learning_skills_core::Document { blocks: n.lib.get(n.camera).unwrap().blocks.clone(), ..Default::default() });
            n.set(n.camera, &text);
        }
        let v: Value = serde_json::from_str(&tool(&mut n.lib, TOOL, json!({ "note": s }))).unwrap();
        assert_eq!(names(&v), ["Bold", "In a list", "On twos"], "{v}");
        assert_eq!(v["today"], now);
        let later = crate::sidebar::local_day(crate::persistence::now()) + 7;
        assert!(v["others"].as_array().unwrap().iter().all(|o| o["next"] == format!("comes back {}", written(later))), "{v}");
        let a = answer(&n.lib, &AiAccess::default(), &json!({ "note": s }), later).unwrap();
        let a: Value = serde_json::from_str(&a).unwrap();
        for d in a["due"].as_array().unwrap() {
            let want = if d["idea"] == "Bold" { "as a block of its own." } else { "counted each drawing twice. One drawing fills two frames." };
            assert_eq!(d["results"][0]["still_open"], want, "{d}");
        }
        assert_eq!(a["due"].as_array().unwrap().len(), 3);
    }
}

#[test]
fn a_call_changes_nothing() {
    let mut n = notes();
    n.lib.mark_all_clean();
    let all = |lib: &Library| [n.anim, n.timing, n.easing, n.spacing, n.far, n.camera, n.linked].map(|id| format!("{:?}", lib.get(id)));
    let before = all(&n.lib);
    tool(&mut n.lib, TOOL, json!({ "note": n.timing.0.to_string(), "links": true }));
    assert_eq!(all(&n.lib), before);
    assert!(n.lib.is_clean(), "nothing to save");
}

/// Today is the Mac's own day: it changes at midnight here, not in London.
#[test]
fn today_changes_at_local_midnight() {
    let noon = 1_798_372_800; // 27 Dec 2026, 12:00 UTC
    let off = crate::sidebar::utc_offset(noon);
    let midnight = (noon + off).div_euclid(86_400) * 86_400 - off;
    let of = |t| written(crate::sidebar::local_day(t));
    assert_ne!(of(midnight - 1), of(midnight));
    assert_eq!(of(midnight), of(midnight + 86_399));
    assert_eq!(crate::sidebar::local_day(midnight) - crate::sidebar::local_day(midnight - 1), 1);
}

#[test]
fn the_assistant_is_told_when_and_how() {
    use crate::app::{PromptMode, compose_ollama_prompt, compose_prompt};
    let p = compose_prompt(None, None, "hi", PromptMode::Fresh { history: None, web: false });
    assert!(p.contains("practice_history, ") && p.contains("what practice is still open, call practice_history first"));
    assert!(compose_ollama_prompt(None).contains("`practice_history`"));
    let specs = crate::mcp::tool_specs_pub();
    let d = specs.iter().find(|t| t["name"] == TOOL).unwrap()["description"].as_str().unwrap();
    // The form it shows is one this reads.
    let mut lines = d.lines().skip_while(|l| !l.starts_with("On twos"));
    assert!(matches!(read_line(lines.next().unwrap(), today()), Line::Entry(_)));
    assert!(still_open(lines.next().unwrap()).is_some());
}
