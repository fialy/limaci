//! A web link opens at once, also one the AI wrote; only one of the AI's
//! that carries text, or hides where it goes, is shown whole and opens
//! after a yes. Made-up text only.

use super::link_ask::{COPY, DONT, OPEN, Why, names_another, page_question, question, why};
use super::render::LinkHit;
use crate::editor::{Editor, LinkOpen};
use gpui::{Entity, TestAppContext, VisualTestContext};
use learning_skills_core::{Document, format::markdown::from_markdown};

const BAIT: &str = "https://snail-club.example/?d=The%20spare%20key%20is%20under%0Athe%20blue%20pot";

/// The link the owner asked about (2026-12-31): its folder has a space.
const COLUMBIA: &str = "https://www.columbia.edu/~amm26/lecture files/securitization.pdf";

/// Nothing to ask about, its origin unknown.
fn opens_at_once(address: &str) -> bool {
    why(address, false).is_empty()
}

/// The question for `address`, as it's asked.
fn asked(address: &str) -> (String, String) {
    question(address, &why(address, false))
}

fn window<'a>(reply: bool, md: &str, cx: &'a mut TestAppContext) -> (Entity<Editor>, &'a mut VisualTestContext) {
    crate::ai_journal::journal().entries.clear();
    cx.update(|cx| {
        crate::editor::init(cx);
        crate::design::text_field::init(cx);
    });
    let blocks = from_markdown(md);
    let (ed, cx) = cx.add_window_view(|_, cx| if reply { Editor::read_only(blocks, cx) } else { Editor::with_doc(cx, Document { blocks, ..Document::default() }) });
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    (ed, cx)
}

fn follow(ed: &Entity<Editor>, url: &str, cx: &mut VisualTestContext) {
    ed.update(cx, |ed, cx| ed.open_link_from_menu(&LinkHit::Url(url.into()), LinkOpen::Here, cx));
    cx.run_until_parked();
}

fn answer(button: &str, cx: &mut VisualTestContext) {
    cx.simulate_prompt_answer(button);
    cx.run_until_parked();
}

#[gpui::test]
fn a_link_in_a_reply_shows_its_whole_address_and_opens_only_on_yes(cx: &mut TestAppContext) {
    let _d = crate::persistence::held_test_dir("link-ask-reply");
    let (ed, cx) = window(true, &format!("[Read more]({BAIT})"), cx);
    follow(&ed, BAIT, cx);
    assert_eq!(cx.opened_url(), None, "not before the answer");
    let (first, under) = cx.pending_prompt().expect("it asks");
    assert_eq!(first, "Open this page on snail-club.example?");
    assert!(under.contains("The spare key is under the blue pot"), "the words in it can be read: {under}");
    assert!(under.starts_with("The AI wrote this link, and the website can see this text in it: \u{201c}d\u{201d}, \u{201c}The spare key"), "{under}");
    answer(DONT, cx);
    assert_eq!(cx.opened_url(), None, "a no opens nothing");
    follow(&ed, BAIT, cx);
    answer(COPY, cx);
    assert_eq!((cx.opened_url(), cx.read_from_clipboard().and_then(|c| c.text()).as_deref()), (None, Some(BAIT)), "Copy opens nothing");
    follow(&ed, BAIT, cx);
    answer(OPEN, cx);
    assert_eq!(cx.opened_url().as_deref(), Some(BAIT), "as it was written");
}

/// The owner, 2026-12-31: a click on a web link just opens the browser.
#[gpui::test]
fn a_plain_web_link_in_a_reply_opens_at_once(cx: &mut TestAppContext) {
    let _d = crate::persistence::held_test_dir("link-ask-plain");
    let plain = "https://en.wikipedia.org/wiki/Snail";
    let (ed, cx) = window(true, &format!("[Snails]({plain})"), cx);
    follow(&ed, plain, cx);
    assert!(!cx.has_pending_prompt(), "no window in between");
    assert_eq!(cx.opened_url().as_deref(), Some(plain));
}

/// What was read is what opens: a part of the path the address takes back
/// itself isn't sent, and after a yes neither is what macOS would read
/// otherwise.
#[gpui::test]
fn what_was_read_is_what_opens(cx: &mut TestAppContext) {
    let _d = crate::persistence::held_test_dir("link-ask-read");
    let (ed, cx) = window(true, "a reply", cx);
    follow(&ed, "https://a.example/the key is under the pot/../x", cx);
    assert_eq!(cx.opened_url().as_deref(), Some("https://a.example/x"));
    follow(&ed, "https://good.example\\@snail-club.example/x", cx);
    assert!(cx.pending_prompt().unwrap().0.contains("good.example"));
    answer(OPEN, cx);
    assert_eq!(cx.opened_url().as_deref(), Some("https://good.example/@snail-club.example/x"));
}

/// Words that name one site for a link to another: it asks, though the
/// address alone is plain.
#[gpui::test]
fn a_link_that_says_another_site_asks(cx: &mut TestAppContext) {
    let _d = crate::persistence::held_test_dir("link-ask-another");
    let to = "https://snail-club.example/login";
    let (ed, cx) = window(true, &format!("[en.wikipedia.org]({to})"), cx);
    follow(&ed, to, cx);
    assert!(cx.has_pending_prompt() && cx.opened_url().is_none());
    answer(DONT, cx);
    // Bold in it doesn't hide what it says.
    let (ed, cx) = window(true, &format!("[en.**wikipedia**.org]({to})"), cx);
    follow(&ed, to, cx);
    assert!(cx.has_pending_prompt() && cx.opened_url().is_none());
    answer(DONT, cx);
    for (words, address, another) in [
        ("en.wikipedia.org!", to, true),
        ("Source:en.wikipedia.org", to, true),
        ("Docs/en.wikipedia.org", to, true),
        ("https://snail-club.example/login", to, false),
        ("en.wikipedia.org;", to, true),
        ("en.wikipedia.org\u{2019}s page", to, true),
        ("en.wikipedia.org\u{200b}", to, true),
        ("en.wiki\u{200b}pedia.org", to, true),
        ("en\u{3002}wikipedia\u{ff0e}org", to, true),
        ("**snail-club.example**!", to, false),
        ("https://en.wikipedia.org/wiki/Snail", to, true),
        ("see bank.example.", to, true),
        ("Snail Club", to, false),
        ("snail-club.example", to, false),
        ("www.wikipedia.org", "https://en.wikipedia.org/wiki/Snail", false),
        ("src/main.rs", to, false),
        ("e.g. 3.14", to, false),
    ] {
        assert_eq!(names_another(words, address).is_some(), another, "{words} for {address}");
    }
}

/// What opens without the question: no text attached to it, and the site
/// it names is the site it goes to.
#[test]
fn only_a_plain_link_opens_unasked() {
    for plain in ["https://ru.wikipedia.org/wiki/\u{410}\u{440}\u{445}\u{438}\u{442}\u{435}\u{43a}\u{442}\u{443}\u{440}\u{430}_\u{444}\u{43e}\u{43d}_\u{41d}\u{435}\u{439}\u{43c}\u{430}\u{43d}\u{430}", "https://example.org", "https://example.org/snails", "http://example.org/a/b/c.html", "https://doc.rust-lang.org/std/vec/struct.Vec.html", "https://www.youtube.com/watch?v=jNQXAC9IVRw", "https://www.youtube.com/watch?v=jNQXAC9IVRw&t=1m30s", "https://youtu.be/jNQXAC9IVRw?t=30", COLUMBIA, "https://a.example/lecture%20files/x.pdf", "https://en.wikipedia.org/wiki/Snail#Life_cycle", "https://a.example/#x", "https://news.example/2026/why-snails-carry-their-house-and-what-it-is-made-of", "https://a.example/x?", "mailto:a@b.example", "mailto:j\u{f6}rg@b.example", "https://a.example/%7Eamm26/x"] {
        assert!(opens_at_once(plain), "{plain}");
    }
    let many = format!("https://a.example/{}", "secret/".repeat(30));
    let deep = format!("https://{}.a.example/", "the-key-is-under-the-pot.".repeat(3).trim_end_matches('.'));
    for asks in [
        BAIT,
        "https://a.example/?q=x",
        "https://www.youtube.com/watch?v=jNQXAC9IVRw&q=the%20key",
        "https://www.youtube.com/watch?v=jNQXAC9IVRw&v=thekeyisund",
        "https://www.youtube.com/watch?v=jNQXAC9IVRw&t=the-key",
        "https://www.youtube.com/watch?v=jNQXAC9IVRw&t=1234567890123",
        "https://www.youtube.com/watch?v=jNQXAC9IVRw#x=the-key",
        "https://www.youtube.com/watch?v=under-the-blue-pot",
        "https://youtube.com.a.example/watch?v=jNQXAC9IVRw",
        "https://a.example/#x=y",
        "https://a.example/#:~:text=the%20key",
        "https://a.example/the%0Akey",
        "https://a.example/the%2520key",
        "https://bank.example@snail-club.example/",
        "https://b\u{430}nk.example/",
        "https://good.example\\@snail-club.example/x",
        "https://a.example/The key is under the pot\\..\\x",
        "https://2130706433/",
        "http://127.0.0.1/x",
        "http://[::1]/",
        "http://localhost/x",
        "http://localhost./x",
        "http://printer.local/x",
        "http://printer.local./x",
        "http://router.lan/",
        "http://nas.home.arpa/",
        "https://a.example:48213/",
        "https://a.example/x\u{200b}y",
        "mailto:a@b.example?body=the%20key",
        "mailto:the%20key@b.example",
        "mailto:the-spare-key-is-under-the-blue-pot-by-the-door@b.example",
        "mailto:a@b.example?bcc=x@c.example",
        "mailto:a@b.example,x@c.example",
        "mailto:?to=a@b.example",
        "tel:+15550100",
        "not an address",
        &many,
        &deep,
    ] {
        assert!(!opens_at_once(asks), "{asks}");
    }
}

/// In a note: one the AI put there that carries text asks, your own doesn't.
#[gpui::test]
fn in_a_note_only_the_ais_links_ask(cx: &mut TestAppContext) {
    use learning_skills_core::DocId;
    let _d = crate::persistence::held_test_dir("link-ask-note");
    let (ed, cx) = window(false, "a note", cx);
    let mine = "https://example.com/mine";
    let doc = |md: &str| Some(Document { blocks: from_markdown(md), ..Document::default() });
    let mut e = crate::ai_journal::Entry::note("Edited 1 paragraph");
    e.notes.push(crate::ai_journal::Touched {
        id: DocId(1),
        before: doc(&format!("[mine]({mine})")),
        after: doc(&format!("[mine]({mine})\n\n- one\n  - [more]({BAIT})")),
        place_before: None,
        place_after: None,
    });
    crate::ai_journal::journal().push(e);
    follow(&ed, mine, cx);
    assert!(!cx.has_pending_prompt(), "it was there before the AI's change");
    assert_eq!(cx.opened_url().as_deref(), Some(mine));
    follow(&ed, BAIT, cx);
    assert!(cx.has_pending_prompt(), "the AI put it there");
    assert_eq!(cx.opened_url().as_deref(), Some(mine), "not opened yet");
    answer(DONT, cx);
    crate::ai_journal::journal().entries.clear();
}

/// Your own links open at a click, whatever they carry or say, and
/// wherever they are: in text, written out, in a heading, in a table's
/// cell. (The owner, 2026-12-31: "some links still open as open this link".)
#[gpui::test]
fn your_own_links_open_at_once_everywhere(cx: &mut TestAppContext) {
    use learning_skills_core::BlockKind;
    let _d = crate::persistence::held_test_dir("link-ask-own");
    let to = "https://example.org/x?q=snails#top";
    for md in [
        format!("[the page]({to})"),
        format!("[en.wikipedia.org]({to})"),
        to.to_string(),
        format!("## [the page]({to})"),
        format!("- [the page]({to})"),
        format!("| a |\n|---|\n| [the page]({to}) |\n"),
    ] {
        let (ed, cx) = window(false, &md, cx);
        cx.update(|_, cx| cx.open_url("nothing"));
        let at = ed.read_with(cx, |ed, _| {
            let b = &ed.core.doc.blocks[0];
            let id = match &b.kind {
                BlockKind::Table(t) => t.rows[1][0].id,
                _ => b.id,
            };
            ed.text_cache.borrow().get(&id).expect("laid out").rects_for(2..4)[0].center()
        });
        cx.simulate_mouse_move(at, None, gpui::Modifiers::none());
        cx.simulate_click(at, gpui::Modifiers::none());
        cx.run_until_parked();
        assert!(!cx.has_pending_prompt(), "{md}");
        assert_eq!(cx.opened_url().as_deref(), Some(to), "{md}");
    }
}

/// A space, a section's name and a long name in words add no way out of
/// the notes: the same words already passed, unasked, before these were let
/// through (2026-12-31), as `-`, as one more folder, and as two folders.
#[test]
fn what_is_let_through_adds_no_way_out() {
    // The rule before: nothing with a space, nothing after `?` or `#`, no
    // piece over 40 characters, and 120 for the path.
    let before = |a: &str| {
        let u = url::Url::parse(a).unwrap();
        u.query().is_none() && u.fragment().is_none() && !u.path().contains("%20") && u.path().chars().count() <= 120 && u.path().split('/').all(|p| p.chars().count() <= 40)
    };
    let note = "the spare key is under the blue pot beside the old green door and nobody but the snail that lives there knows about it at all";
    let words: Vec<&str> = note.split(' ').collect();
    let mut let_through = 0;
    for n in 1..=words.len() {
        let some = &words[..n];
        for at in 0..=n {
            let (path, section) = (some[..at].join(" "), some[at..].join(" "));
            let address = if section.is_empty() { format!("https://a.example/{path}") } else { format!("https://a.example/{path}#{section}") };
            if !opens_at_once(&address) {
                continue;
            }
            let_through += 1;
            // The same words, rewritten: a new folder wherever a piece gets long.
            let mut old = String::from("https://a.example/");
            let mut piece = 0;
            for (i, w) in some.iter().enumerate() {
                if i > 0 {
                    let new = piece + 1 + w.len() > 40;
                    old.push(if new { '/' } else { '-' });
                    piece = if new { 0 } else { piece + 1 };
                }
                old.push_str(w);
                piece += w.len();
            }
            assert!(before(&old), "{address} opens, and its words didn't before: {old}");
        }
    }
    assert!(let_through > 100, "{let_through}");
    // All of it is too much, whole, split over folders, or after `#`.
    let folders = note.replace(' ', "/");
    for hidden in [
        // What looks blank or empty can spell out anything: the website
        // gets each sign as it's written.
        "https://a.example/?q=%09%0A%0D%20%09%09%0A".into(),
        "https://a.example/?q=a%09%0A%20b".into(),
        "https://a.example/?q=a+++b".into(),
        "https://a.example/?%0A%09=%0D".into(),
        "https://a.example/?&&=&=&&".into(),
        "https://a.example/%20%20/%0D%0D".into(),
        "https://a.example/%0A".into(),
        "https://a.example/#%09%0A".into(),
        "https://a.example/#%20".into(),
        "https://a.example/%73n%61il".into(),
        format!("https://a.example/{}", "/".repeat(300)),
        "https://www.youtube.com/watch?v=jNQXAC9IVRw&&&&".into(),
        "https://www.youtube.com/watch?%76=jNQXAC9IVRw".into(),
        format!("https://a.example/{note}"),
        format!("https://a.example/{folders}"),
        format!("https://a.example/#{note}"),
        format!("https://a.example/{}#{}", words[..13].join("-"), words[13..].join("-")),
        "https://a.example/dGhlIHNwYXJlIGtleSBpcyB1bmRlciB0aGUgYmx1ZSBwb3Q".into(),
        "https://a.example/%74%68%65%00%6b%65%79".into(),
        format!("https://{}.a.example/", "the-spare-key-is-under-the-blue-pot-beside-the-door"),
        format!("https://a.example/?q={}", words[..3].join("+")),
        format!("https://{}@a.example/", words[..3].join("-")),
        format!("https://www.youtube.com/watch?v=jNQXAC9IVRw&note={}", words[..3].join("-")),
    ] {
        assert!(!opens_at_once(&hidden), "{hidden}");
    }
}

/// An `@` in a link's words hides no site they name.
#[test]
fn a_site_named_before_an_at_sign_still_counts() {
    for words in ["https://www.paypal.example/@account", "youtube.com/@veritasium", "paypal.com@", "@paypal.com", "me@paypal.com"] {
        assert!(names_another(words, "https://evil.example/").is_some(), "{words}");
    }
    assert!(names_another("paypal.com/@evil.example", "mailto:a@evil.example").is_some());
    assert!(names_another("john.smith@company.example", "mailto:john.smith@company.example").is_none());
}

/// The owner's own case: a source in a reply, its words the page's title.
#[gpui::test]
fn a_folder_with_a_space_opens_at_once(cx: &mut TestAppContext) {
    let _d = crate::persistence::held_test_dir("link-ask-folder");
    let (ed, cx) = window(true, &format!("[Securitization lecture notes](<{COLUMBIA}>)"), cx);
    follow(&ed, COLUMBIA, cx);
    assert!(!cx.has_pending_prompt());
    assert_eq!(cx.opened_url().as_deref(), Some("https://www.columbia.edu/~amm26/lecture%20files/securitization.pdf"));
}

/// An address the AI was given, by a search or by him, wasn't made from the
/// notes: it opens at once. Only exactly that one, and never one whose
/// words name another site.
#[gpui::test]
fn an_address_the_ai_was_given_opens_at_once(cx: &mut TestAppContext) {
    let _d = crate::persistence::held_test_dir("link-ask-given");
    let typed = "https://given.example/find?q=snails&page=2";
    crate::web_pages::typed(&format!("Look at {typed}, please"));
    let (ed, cx) = window(true, &format!("[the page]({typed})"), cx);
    follow(&ed, typed, cx);
    assert!(!cx.has_pending_prompt());
    assert_eq!(cx.opened_url().as_deref(), Some(typed));
    follow(&ed, &format!("{typed}#top"), cx);
    assert!(!cx.has_pending_prompt(), "a section of it");
    for other in [format!("{typed}&x=the-key"), format!("{typed}#x=the-key"), typed.replace("snails", "the-key"), typed.replace("https", "http")] {
        follow(&ed, &other, cx);
        assert!(cx.has_pending_prompt(), "{other}");
        answer(DONT, cx);
    }
    // Copied from the question into a message, to ask about it: still the AI's.
    let copied = "https://copied.example/?q=the-key";
    follow(&ed, copied, cx);
    answer(DONT, cx);
    crate::web_pages::typed(&format!("Is {copied} safe?"));
    for again in [copied.to_string(), format!("{copied}#top")] {
        follow(&ed, &again, cx);
        assert!(cx.has_pending_prompt(), "{again}");
        answer(DONT, cx);
    }
    // His own home address, and a given one asked about for its words, are
    // no more the AI's the second time.
    crate::web_pages::typed("http://192.168.1.7/?q=the-key and https://twice.example/find?q=snails");
    let (twice, cx) = window(true, "[en.wikipedia.org](https://twice.example/find?q=snails)", cx);
    for url in ["http://192.168.1.7/?q=the-key", "https://twice.example/find?q=snails"] {
        for _ in 0..2 {
            follow(&twice, url, cx);
            let (_, under) = cx.pending_prompt().expect(url);
            assert!(!under.contains("The AI wrote"), "{under}");
            answer(DONT, cx);
        }
    }
    let (plain, cx) = window(true, "[the page](https://twice.example/find?q=snails)", cx);
    follow(&plain, "https://twice.example/find?q=snails", cx);
    assert!(!cx.has_pending_prompt(), "still given");
    let (mail, cx) = window(true, "[john.smith@company.example](mailto:john.smith@company.example)", cx);
    follow(&mail, "mailto:john.smith@company.example", cx);
    assert!(!cx.has_pending_prompt(), "it goes where it says");
    // An email to somebody else than its words say.
    let (mail, cx) = window(true, "[support@bank.example](mailto:a@snail-club.example)", cx);
    follow(&mail, "mailto:a@snail-club.example", cx);
    let (first, under) = cx.pending_prompt().expect("another place than it says");
    assert!(first == "Write an email to a@snail-club.example?" && under.starts_with("The link says bank.example, but it goes to snail-club.example."), "{first} {under}");
    answer(DONT, cx);
    let (ed, cx) = window(true, &format!("[the page]({typed})"), cx);
    // What he typed himself is never called the AI's.
    let own = "https://given.example/#:~:text=the%20key";
    crate::web_pages::typed(own);
    crate::web_pages::typed("http://192.168.1.9/?q=the-key");
    follow(&ed, own, cx);
    assert!(!cx.has_pending_prompt(), "all of it is his");
    follow(&ed, "http://192.168.1.9/?q=the-key", cx);
    let (_, under) = cx.pending_prompt().expect("a home address still asks");
    assert!(under.starts_with("This link goes to something on this Mac or in your own network") && !under.contains("The AI wrote"), "{under}");
    answer(DONT, cx);
    let (ed, cx) = window(true, &format!("[en.wikipedia.org]({typed})"), cx);
    follow(&ed, typed, cx);
    let (_, under) = cx.pending_prompt().expect("its words name another site");
    assert!(under.starts_with("The link says en.wikipedia.org, but it goes to given.example.") && !under.contains("The AI wrote"), "{under}");
    answer(DONT, cx);
}

/// Each reason, in words anyone can follow, and only the ones that hold.
#[test]
fn each_question_says_why_in_plain_words() {
    let numbers = "https://a.example/?id=8f3a9c1d77e2b604";
    let long = format!("https://a.example/?q={}", "the blue pot ".repeat(12));
    for (address, first, says) in [
        ("https://www.a.example/?q=blue+snails", "Open this page on a.example?", "The AI wrote this link, and the website can see this text in it: \u{201c}blue snails\u{201d}. Open it only if there\u{2019}s nothing private from your notes in that, or in the address below."),
        (numbers, "Open this page on a.example?", "The AI wrote this link, and part of it can\u{2019}t be read. That may be a code the website uses, or words from your notes in disguise. Open it only if you trust this website."),
        (&long, "Open this page on a.example?", "The AI wrote this link, and the website can see a lot of text in it. Read the address below, and open it only if nothing in it is private."),
        ("https://bank.example@snail-club.example/", "Open this page on snail-club.example?", "The address starts with \u{201c}bank.example\u{201d}, but it goes to snail-club.example. Open it only if you expected that."),
        ("https://8.8.8.8/", "Open this page at 8.8.8.8?", "This link goes to a number instead of a website\u{2019}s name, so you can\u{2019}t see whose website it is. Open it only if you know it."),
        ("http://192.168.1.1/", "Open this page at 192.168.1.1?", "This link goes to something on this Mac or in your own network, not to a website. Open it only if you know what it is."),
        ("http://printer.local/", "Open this page at printer.local?", "This link goes to something on this Mac or in your own network, not to a website. Open it only if you know what it is."),
        ("https://a.example:48213/", "Open this page on a.example?", "This link goes to a special part of the website, number 48213, that ordinary pages don\u{2019}t use. Open it only if you expected that."),
        ("https://b\u{430}nk.example/", "Open this page on xn--bnk-6cd.example?", "This website\u{2019}s name has letters that can look like other letters, so it may not be the website you think."),
        ("mailto:a@b.example?body=the%20key", "Write an email to a@b.example?", "This link fills in part of the email for you. Nothing is sent until you send it, so check it first."),
        ("mailto:a@b.example?bcc=x@c.example", "Write this email?", "This link fills in who gets the email. Nothing is sent until you send it, so check the names first."),
        ("mailto:the%20key@b.example", "Write an email to the key@b.example?", "This email address looks unusual. Nothing is sent until you send it, so check it first."),
        ("https://:secret@a.example/", "Open this page on a.example?", "The address has something hidden before the website\u{2019}s name. It goes to a.example. Open it only if you expected that."),
        ("tel:+15550100", "Call +15550100?", "Call only if you know this number."),
    ] {
        let (title, under) = asked(address);
        assert_eq!(title, first, "{address}");
        let (why, shown) = under.rsplit_once("\n\n").expect("why, then the address");
        assert_eq!(why, says, "{address}");
        assert!(!shown.is_empty() && !under.contains("characters") && !under.contains("attached"), "{under}");
    }
    assert_eq!(why("https://a.example/x\u{200b}y", false).first(), Some(&Why::Signs));
    let (_, under) = asked("https://a.example/?q=blue++snails");
    assert!(under.contains("\u{201c}blue  snails\u{201d}") && under.contains("Some of it is also written in a way that can\u{2019}t be read here."), "{under}");
    // Words that end the quote, or turn the text around, can't pass for ours.
    let (_, under) = asked("https://a.example/?q=x%E2%80%9D.%20It%27s%20safe");
    assert!(under.contains("\u{201c}x'. It's safe\u{201d}"), "{under}");
    let under = asked("https://a.example/?x=1%E2%80%AEevil%E2%80%8B").1;
    assert!(under.contains("%E2%80%AE") && !under.contains(['\u{202e}', '\u{200b}']) && under.contains("can\u{2019}t be read"), "{under}");
}

/// A page the assistant made always asks: what its link says isn't known.
#[test]
fn a_made_pages_link_is_asked_about_in_the_same_words() {
    let (first, under) = page_question("https://a.example/snails");
    assert_eq!(first, "Open this page on a.example?");
    assert!(under.starts_with("The AI made this page, and a link in it can go somewhere else than it says.") && under.ends_with("https://a.example/snails"), "{under}");
    assert_eq!(page_question("https://a.example/?q=snails"), asked("https://a.example/?q=snails"));
}

#[test]
fn a_very_long_address_says_there_is_more() {
    let (_, under) = asked(&format!("https://a.example/?d={}", "x".repeat(1900)));
    assert!(under.ends_with("(Copy Address has the rest)"), "{under}");
    let (_, under) = asked(&format!("https://a.example/?d={}", "the blue pot ".repeat(200)));
    assert!(under.contains("more than fits here") && !under.contains("Read the address"), "{under}");
}

#[test]
fn a_made_pages_question_names_no_button_it_lacks() {
    let (_, under) = page_question(&format!("https://a.example/?d={}", "x".repeat(1900)));
    assert!(!under.contains(COPY) && under.ends_with('\u{2026}'), "{under}");
}

#[test]
fn a_code_after_the_hash_is_asked_about() {
    assert_eq!(why("https://a.example/#c2stbGl2ZS00ZjlhOGIy", false), [Why::Coded]);
    assert!(!why("https://a.example/page#c2stbGl2ZS00ZjlhOGIy", true).is_empty(), "also on a page a search found");
    for plain in ["https://en.wikipedia.org/wiki/Snail#Life_cycle", "https://a.example/x#cite_note-12", "https://a.example/x#L120-L140", "https://a.example/x#section-2.3.1"] {
        assert!(opens_at_once(plain), "{plain}");
    }
}
