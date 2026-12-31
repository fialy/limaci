//! The first run: an example skill in small pieces, then a short tree of
//! notes that explains the app, put in a brand-new library once. `meta.welcome.seeded` remembers that the
//! library has been opened before (seeded or not), so a library that's
//! empty because its notes were deleted stays empty.

use learning_skills_core::format::markdown;
use learning_skills_core::{DocId, Library};
use rusqlite::Connection;

/// Set once a library has been opened: seeded, or found with notes.
pub const META_KEY: &str = "welcome.seeded";

/// A new library's first look, saved with the welcome notes: the right
/// panel ("Notes under this one") closed, since the note open first already
/// lists them, and the brand's look, Paper with Purpleheart (owner,
/// 2026-12-20). The AI panel open beside the example, so nobody has to look
/// for it (owner, 2026-12-30); after that it's as they leave it. No
/// assistant chosen (local-ai.md §4): the panel asks.
/// A library opened before keeps what it saved, and one that never saved
/// an assistant still has Claude Code.
pub const FIRST_RUN_META: [(&str, &str); 6] = [
    ("subtree.open", "0"),
    (crate::session::AGENT_OPEN, "1"),
    // The welcome screen is shown to this library, once.
    (crate::packs_ui::FIRST_RUN_KEY, "ask"),
    (crate::settings::THEME_KEY, "paper"),
    (crate::settings::ACCENT_KEY, "purpleheart"),
    (crate::settings::AI_PROVIDER_KEY, "none"),
];

/// The example skill, first in the tree and open at the first launch:
/// title, then the body in Markdown, written as [`NOTES`] are (`{n}` is
/// the n-th note here, `{welcome}` the Welcome note). Nothing in it reads
/// as a practice result: nobody has practiced yet.
const SKILL: [(&str, &str); 7] = [
    (
        "Play the guitar",
        "This is an example of a skill in small pieces. Change it, or delete it.\n\n\
         The pieces, in the order to learn them:\n\n\
         - {1}\n\
         - {2}\n\
         - {3}\n\
         - {4}\n\
         - {5}\n\
         - {6}\n\n\
         {4} is filled in, to show what a piece can hold.\n\n\
         For a skill of your own, make a new note ({key:note.new}), name it after the skill, and put a note under it for each piece. {welcome} explains the app.",
    ),
    (
        "Tuning",
        "The six strings, from the thickest to the thinnest, are tuned to E, A, D, G, B and E. A tuner shows when a string is too low or too high.\n\n\
         - [ ] Tune all six strings, then check each one again.",
    ),
    (
        "First chords",
        "A chord is a few notes played together. Em, Am and C are three to start with.\n\n\
         - [ ] Hold Em and play its strings one at a time. Listen for one that buzzes or stays silent.",
    ),
    (
        "Strumming",
        "To strum is to brush across the strings, down or up. Keep your arm moving evenly, also when you miss a string.\n\n\
         - [ ] Hold Em and strum down four times, counting to four out loud.",
    ),
    (
        "Changing chords",
        "To change chords, your fingers move from one shape to the next while the beat goes on. First look for the fingers that can stay where they are.\n\n\
         ## Practise\n\n\
         - [ ] Hold C and play strings 5 to 1, one at a time. String 1 is the thinnest.\n\
         - [ ] Go from C to Am and back, slowly, without strumming.\n\
         - [ ] Strum C four times, then Am four times, without a stop between them.\n\n\
         ## In my own words\n\n\
         Write here how you change chords, as you would explain it to a friend.\n\n\
         ## Problem\n\n\
         Change from C to Am. Which finger moves?\n\n\
         Answer: only the ring finger, from string 5, fret 3 to string 3, fret 2. The other two stay.",
    ),
    (
        "Rhythm",
        "Rhythm is when you play, not which notes you play. Counting out loud helps you keep the beat.\n\n\
         - [ ] Set a metronome to 60 beats a minute and strum down once on each beat.",
    ),
    (
        "First song",
        "Pick a song you like that needs only the chords you know. Play it slowly, and keep going when you miss a chord.\n\n\
         - [ ] Play the whole song once, slowly, from start to end.",
    ),
];

/// The example skill's title, and its pieces' in order.
#[cfg(test)]
pub(crate) fn skill() -> (&'static str, Vec<&'static str>) {
    (SKILL[0].0, SKILL[1..].iter().map(|(title, _)| *title).collect())
}

/// The welcome notes: title, then the body in Markdown. `{n}` in a body
/// is a link to the n-th note (0 is "Welcome"); `{key:…}` is the key of
/// a command (`search.open`) or of an editor action (`editor::Undo`).
const NOTES: [(&str, &str); 5] = [
    (
        "Welcome",
        "Stop losing what you learn in long AI chats. Limaci turns a skill into a tree you can practice.\n\n\
         Everything you write is kept on this Mac, in one file. Settings ({key:app.settings}) \u{2192} About shows where it is, and **Back up now** makes a dated copy next to it.\n\n\
         Start here:\n\n\
         - {1}\n\
         - {2}\n\
         - {3}\n\
         - {4}\n\n\
         These notes are yours like any other: change them, move them, or delete them when you're done.",
    ),
    (
        "Writing and links",
        "Click anywhere in a note and type. Type / at the start of a line for headings, lists, to-dos, tables, code, pictures and audio.\n\n\
         To link to another note, type [[ and a few letters of its title, then pick it. A link opens its note; the note you linked to lists the notes that link to it. This one links back to {0}.\n\n\
         {key:search.open} searches every note. {key:editor::Undo} undoes, {key:editor::Redo} redoes.",
    ),
    (
        "The note tree",
        "Notes live in a tree in the sidebar: a note can have notes under it, like these under {0}.\n\n\
         - {key:note.new}, or the + in the tab row, makes a new note.\n\
         - Drag a note onto another to put it under that one.\n\
         - {key:panel.sidebar} shows or hides the sidebar; {key:panel.subtree} shows the notes under the open one.",
    ),
    (
        "The AI panel",
        "{key:focus.agent} opens the AI panel. Ask about the open note, or have it find, write or make notes for you.\n\n\
         It works with an assistant you set up yourself, in one of four ways:\n\n\
         On this Mac:\n\n\
         - **Other AI app**, such as LM Studio or llama.cpp: your text goes to that program, here.\n\
         - **Ollama**, from https://ollama.com, which runs a model on this Mac, and your text stays here. With one of Ollama\u{2019}s cloud models (marked \u{201C}Ollama\u{2019}s cloud\u{201D}), your text goes to Ollama.\n\n\
         Over the internet:\n\n\
         - **Claude Code**, from https://claude.com/claude-code (needs a Claude account). The program is on this Mac; your text goes to Anthropic.\n\
         - **OpenRouter**, with a key you make at https://openrouter.ai/keys. OpenRouter bills you for what you use, not Limaci. Your text goes to OpenRouter, and from there to the model\u{2019}s host.\n\n\
         None is chosen at first: the panel asks, and Settings \u{2192} AI changes it. If the one you chose isn't installed or isn't running, the panel says so and where to get it; nothing else in the app needs it.",
    ),
    (
        "Your iPhone",
        "The iPhone app isn\u{2019}t out yet. This is how it will work.\n\n\
         The iPhone app keeps its own copy of your notes, and syncs with this Mac over your Wi-Fi.\n\n\
         To pair: click the iPhone button in the title bar, choose **Turn On**, then **Pair an iPhone\u{2026}**. On your iPhone, choose **Pair with Your Mac** and type the code.",
    ),
];

/// A key as the notes are written, before any key is bound: a command's
/// first key in the table, an editor action's in the editor's list, and
/// Settings' own.
fn key(name: &str) -> Option<&'static str> {
    if name == "app.settings" {
        return Some(crate::settings_overlay::OPEN_KEY);
    }
    crate::editor::SHOWN_KEYS.iter().find(|s| s.action == name).and_then(|s| s.keys.first().copied()).or_else(|| crate::app::commands::default_key(name))
}

/// `body` with each `{key:…}` drawn as the menu bar draws it.
fn with_keys(body: &str) -> String {
    let mut parts = body.split("{key:");
    let mut out = parts.next().unwrap_or_default().to_string();
    for part in parts {
        let (name, rest) = part.split_once('}').unwrap_or((part, ""));
        out.push_str(&key(name).map(crate::shortcuts::mac_typed).unwrap_or_default());
        out.push_str(rest);
    }
    out
}

/// A new library's notes, every one made by `Library::create_note`: the
/// example skill first, then "Welcome", each with its other notes under
/// it, linked from it.
pub fn welcome_library() -> Library {
    let mut lib = Library::new();
    let skill = plant(&mut lib, &SKILL);
    let welcome = plant(&mut lib, &NOTES);
    let names: Vec<(String, &str)> = skill.iter().zip(&SKILL).chain(welcome.iter().zip(&NOTES)).map(|(&id, (title, _))| (slug_of(&lib, id), *title)).collect();
    let top = slug_of(&lib, welcome[0]);
    write(&mut lib, &SKILL, &skill, &top, &names);
    write(&mut lib, &NOTES, &welcome, &top, &names);
    lib
}

fn slug_of(lib: &Library, id: DocId) -> String {
    lib.slug(id).unwrap_or_default().to_string()
}

/// `notes` made, still empty: the first at the top level, the others
/// under it.
fn plant(lib: &mut Library, notes: &[(&str, &str)]) -> Vec<DocId> {
    let top = lib.create_note(notes[0].0, None).expect("top level");
    let mut ids = vec![top];
    for (title, _) in &notes[1..] {
        ids.push(lib.create_note(*title, Some(top)).expect("under the first"));
    }
    ids
}

/// The bodies of `notes` into `ids`: keys drawn, links to each other and
/// to Welcome (`welcome`, its slug) showing the titles in `names`.
fn write(lib: &mut Library, notes: &[(&str, &str)], ids: &[DocId], welcome: &str, names: &[(String, &str)]) {
    for (&id, (_, body)) in ids.iter().zip(notes) {
        let mut md = with_keys(body).replace("{welcome}", &format!("[[{welcome}]]"));
        for (n, &to) in ids.iter().enumerate() {
            md = md.replace(&format!("{{{n}}}"), &format!("[[{}]]", slug_of(lib, to)));
        }
        let mut blocks = markdown::from_markdown(&md);
        let title_of = |s: &str| names.iter().find(|(slug, _)| slug == s).map(|(_, title)| title.to_string());
        learning_skills_core::links::show_titles(&mut blocks, &title_of);
        if let Some(doc) = lib.get_mut(id) {
            doc.blocks = blocks;
        }
    }
}

/// The library in `conn`. A library opened for the first time with no
/// notes gets the example skill and the welcome tree, saved at once. A library that can't be
/// read is an error: never seeded, never to be written to.
pub fn load_or_welcome_in(conn: &Connection) -> Result<Library, String> {
    let lib = learning_skills_store::read_library(conn).map_err(|e| e.to_string())?;
    let opened_before = learning_skills_store::read_meta_in(conn, META_KEY).is_some();
    if !lib.is_empty() || opened_before {
        if !opened_before {
            let _ = learning_skills_store::write_meta_in(conn, META_KEY, "1");
        }
        return Ok(lib);
    }
    let mut lib = welcome_library();
    match learning_skills_store::save_changes_in(conn, &mut lib, learning_skills_store::now()) {
        Ok(()) => {
            for (k, v) in FIRST_RUN_META {
                // An assistant already chosen stays chosen.
                if k == crate::settings::AI_PROVIDER_KEY && learning_skills_store::read_meta_in(conn, k).is_some() {
                    continue;
                }
                // Tests on a library of today (`TestDir::new`) keep Claude Code,
                // and the AI panel closed.
                #[cfg(test)]
                if [crate::settings::AI_PROVIDER_KEY, crate::session::AGENT_OPEN].contains(&k) && crate::persistence::todays_library() {
                    continue;
                }
                let _ = learning_skills_store::write_meta_in(conn, k, v);
            }
            let _ = learning_skills_store::write_meta_in(conn, META_KEY, "1");
        }
        // Still shown, and saved with the next change; offered again next
        // launch if that never happens.
        Err(e) => eprintln!("learning-skills-app: saving the welcome notes failed: {e}"),
    }
    Ok(lib)
}

#[cfg(test)]
mod tests {
    use super::*;
    use learning_skills_core::links;

    /// With a model on this Mac the text stays here; with one of Ollama's
    /// cloud models it goes to Ollama (2m).
    #[test]
    fn the_welcome_says_where_ollama_s_text_goes() {
        let ai = NOTES.iter().find(|(t, _)| *t == "The AI panel").unwrap().1;
        assert!(!ai.contains("nothing sent away"), "{ai}");
        assert!(ai.contains("one of Ollama\u{2019}s cloud models"), "{ai}");
        assert!(ai.contains("goes to Ollama"), "{ai}");
    }

    /// The four ways, in the panel's order, none chosen first (§4).
    #[test]
    fn the_welcome_names_the_four_ways_in_order() {
        let ai = NOTES.iter().find(|(t, _)| *t == "The AI panel").unwrap().1;
        let at = |w: &str| ai.find(w).unwrap_or_else(|| panic!("{w}: {ai}"));
        assert!(at("On this Mac") < at("Other AI app"));
        assert!(at("Other AI app") < at("**Ollama**"));
        assert!(at("**Ollama**") < at("Over the internet") && at("Over the internet") < at("**Claude Code**"));
        assert!(at("**Claude Code**") < at("**OpenRouter**"));
        assert!(ai.contains("None is chosen at first"));
    }

    /// A temporary library file (never the real one).
    struct TempDb(std::path::PathBuf);
    impl TempDb {
        fn new(name: &str) -> Self {
            let p = std::env::temp_dir().join(format!("lsk-welcome-{}-{name}.db", std::process::id()));
            let t = Self(p);
            t.clean();
            t
        }
        fn open(&self) -> Connection {
            crate::persistence::open_at(&self.0).unwrap()
        }
        fn clean(&self) {
            for ext in ["", "-wal", "-shm"] {
                let _ = std::fs::remove_file(format!("{}{ext}", self.0.display()));
            }
        }
    }
    impl Drop for TempDb {
        fn drop(&mut self) {
            self.clean();
        }
    }

    fn all_ids(lib: &Library) -> Vec<DocId> {
        fn walk(lib: &Library, ids: &[DocId], out: &mut Vec<DocId>) {
            for &id in ids {
                out.push(id);
                walk(lib, lib.children(id), out);
            }
        }
        let mut out = Vec::new();
        walk(lib, lib.roots(), &mut out);
        out
    }

    fn titles(lib: &Library) -> Vec<String> {
        let mut out = Vec::new();
        for &r in lib.roots() {
            out.push(lib.get(r).unwrap().title.text.clone());
            for &c in lib.children(r) {
                out.push(format!("  {}", lib.get(c).unwrap().title.text));
            }
        }
        out
    }

    const TREE: [&str; 12] = [
        "Play the guitar",
        "  Tuning",
        "  First chords",
        "  Strumming",
        "  Changing chords",
        "  Rhythm",
        "  First song",
        "Welcome",
        "  Writing and links",
        "  The note tree",
        "  The AI panel",
        "  Your iPhone",
    ];

    fn titled(lib: &Library, title: &str) -> DocId {
        all_ids(lib).into_iter().find(|&id| lib.get(id).unwrap().title.text == title).expect(title)
    }

    #[test]
    fn a_new_library_gets_the_welcome_tree_once_with_uuid_slugs() {
        let db = TempDb::new("fresh");
        let lib = load_or_welcome_in(&db.open()).unwrap();
        assert_eq!(titles(&lib), TREE);
        for id in all_ids(&lib) {
            let slug = lib.slug(id).unwrap();
            assert!(uuid::Uuid::parse_str(slug).is_ok(), "not a UUID slug: {slug}");
        }
        // Saved: a second launch reads the same ones, and seeds nothing more.
        let again = load_or_welcome_in(&db.open()).unwrap();
        assert_eq!(titles(&again), TREE);
        assert_eq!(again.len(), TREE.len());
        let mut a: Vec<_> = all_ids(&lib).into_iter().map(|i| lib.slug(i).unwrap().to_string()).collect();
        let mut b: Vec<_> = all_ids(&again).into_iter().map(|i| again.slug(i).unwrap().to_string()).collect();
        a.sort();
        b.sort();
        assert_eq!(a, b);
    }

    /// It says what the iPhone card says, until the app is out.
    #[test]
    fn the_iphone_note_says_that_the_app_isnt_out_yet() {
        let body = NOTES.iter().find(|n| n.0 == "Your iPhone").unwrap().1;
        assert!(body.starts_with(crate::phone::IPHONE_SOON), "{body}");
    }

    #[test]
    fn the_welcome_notes_are_written_and_link_to_each_other() {
        let lib = welcome_library();
        let slugs = |ids: &[DocId]| ids.iter().map(|&c| lib.slug(c).unwrap().to_string()).collect::<Vec<_>>();
        let linked = |id: DocId| lib.get(id).unwrap().blocks.iter().flat_map(|b| links::links_in(&b.text)).map(|l| l.note).collect::<Vec<_>>();
        let (skill, welcome) = (titled(&lib, "Play the guitar"), titled(&lib, "Welcome"));
        assert_eq!(linked(welcome), slugs(lib.children(welcome)), "Welcome links to each note under it");
        // The skill too, then to its filled note again and to Welcome.
        let mut from_skill = slugs(lib.children(skill));
        from_skill.extend(slugs(&[titled(&lib, "Changing chords"), welcome]));
        assert_eq!(linked(skill), from_skill);
        for id in all_ids(&lib) {
            let d = lib.get(id).unwrap();
            let text: String = d.blocks.iter().map(|b| b.text.text.as_str()).collect::<Vec<_>>().join("\n");
            assert!(text.len() > 80, "{} is written", d.title.text);
            assert!(!text.contains('{'), "no placeholder left in {}", d.title.text);
            // Links show the note's title, not its UUID.
            for b in &d.blocks {
                for (r, m) in b.text.spans() {
                    if m.link.is_some() {
                        assert!(uuid::Uuid::parse_str(&b.text.text[r]).is_err(), "a link shows a UUID in {}", d.title.text);
                    }
                }
            }
        }
    }

    #[test]
    fn a_new_library_starts_with_the_right_panel_closed_and_an_old_one_keeps_its_own() {
        let meta = |c: &Connection| learning_skills_store::read_meta_in(c, "subtree.open");
        let fresh = TempDb::new("first-look");
        let conn = fresh.open();
        load_or_welcome_in(&conn).unwrap();
        assert_eq!(meta(&conn).as_deref(), Some("0"), "closed in a new library");
        // Opened by its owner since: the panel's state is theirs.
        learning_skills_store::write_meta_in(&conn, "subtree.open", "1").unwrap();
        load_or_welcome_in(&conn).unwrap();
        assert_eq!(meta(&conn).as_deref(), Some("1"));
        // A library with notes, never toggled: nothing written, so it keeps
        // the app's default (open).
        let old = TempDb::new("old-look");
        let conn = old.open();
        let mut lib = Library::new();
        lib.create_note("Mine", None);
        learning_skills_store::save_changes_in(&conn, &mut lib, 1).unwrap();
        load_or_welcome_in(&conn).unwrap();
        assert_eq!(meta(&conn), None);
    }

    /// A new library starts with no assistant; one of today, which never
    /// saved one, still has Claude Code, and nothing is written to it.
    #[test]
    fn a_new_library_starts_with_no_assistant_and_one_of_today_keeps_claude_code() {
        use crate::app::Provider;
        use crate::settings::Settings;
        let fresh = TempDb::new("no-assistant");
        let conn = fresh.open();
        load_or_welcome_in(&conn).unwrap();
        assert_eq!(Settings::load_in(&conn).provider, Provider::Nobody);
        // One chosen before the first look (none in the app today): kept.
        let chosen = TempDb::new("chosen-assistant");
        let c = chosen.open();
        learning_skills_store::write_meta_in(&c, crate::settings::AI_PROVIDER_KEY, "local").unwrap();
        load_or_welcome_in(&c).unwrap();
        assert_eq!(Settings::load_in(&c).provider, Provider::Local);
        // Chosen since: his.
        learning_skills_store::write_meta_in(&conn, crate::settings::AI_PROVIDER_KEY, "ollama").unwrap();
        load_or_welcome_in(&conn).unwrap();
        assert_eq!(Settings::load_in(&conn).provider, Provider::Ollama);
        let old = TempDb::new("old-assistant");
        let conn = old.open();
        let mut lib = Library::new();
        lib.create_note("Mine", None);
        learning_skills_store::save_changes_in(&conn, &mut lib, 1).unwrap();
        load_or_welcome_in(&conn).unwrap();
        assert_eq!(Settings::load_in(&conn).provider, Provider::Claude);
        assert_eq!(learning_skills_store::read_meta_in(&conn, crate::settings::AI_PROVIDER_KEY), None, "nothing written to it");
    }

    /// A new library starts in Paper with Purpleheart
    /// (owner, 2026-12-20); one opened before keeps what it saved, and one
    /// that never saved a look reads as Classic and Purple.
    #[test]
    fn a_new_library_starts_in_paper_and_purpleheart_and_an_old_one_keeps_its_look() {
        use crate::settings::theme_in;
        use crate::theme::{Accent, Theme};
        let fresh = TempDb::new("brand-look");
        let conn = fresh.open();
        load_or_welcome_in(&conn).unwrap();
        assert_eq!(theme_in(&conn), (Theme::Paper, Accent::Purpleheart));
        let old = TempDb::new("brand-old");
        let conn = old.open();
        let mut lib = Library::new();
        lib.create_note("Mine", None);
        learning_skills_store::save_changes_in(&conn, &mut lib, 1).unwrap();
        load_or_welcome_in(&conn).unwrap();
        assert_eq!(theme_in(&conn), (Theme::Default, Accent::Purple), "nothing saved: today's look");
    }

    /// What a fresh launch shows is the first note, the example skill;
    /// Get Help still finds "Welcome".
    #[test]
    fn the_example_skill_is_shown_first_and_get_help_still_finds_welcome() {
        let lib = welcome_library();
        assert_eq!(lib.get(lib.roots()[0]).unwrap().title.text, "Play the guitar");
        assert_eq!(crate::sidebar::welcome_note(&lib), Some(titled(&lib, "Welcome")));
    }

    /// "Changing chords" shows what a piece can hold; the others have one
    /// thing to practise.
    #[test]
    fn the_example_s_filled_note_has_to_dos_own_words_and_a_problem() {
        use learning_skills_core::BlockKind;
        let lib = welcome_library();
        let to_dos = |id: DocId| lib.get(id).unwrap().blocks.iter().filter(|b| matches!(b.kind, BlockKind::Todo { done: false })).count();
        let filled = titled(&lib, "Changing chords");
        let headings: Vec<&str> = lib.get(filled).unwrap().blocks.iter().filter(|b| matches!(b.kind, BlockKind::Heading { .. })).map(|b| b.text.text.as_str()).collect();
        assert_eq!(headings, ["Practise", "In my own words", "Problem"]);
        let text = shown(&lib, "Changing chords");
        assert!(text.contains("Change from C to Am. Which finger moves?"), "{text}");
        assert!(text.contains("only the ring finger, from string 5, fret 3 to string 3, fret 2"), "{text}");
        for &id in lib.children(lib.roots()[0]) {
            assert_eq!(to_dos(id), if id == filled { 3 } else { 1 }, "{}", lib.get(id).unwrap().title.text);
        }
    }

    /// Nobody has practiced yet: the AI finds no result, nor a line that
    /// looks like one, under either tree.
    #[test]
    fn the_first_notes_hold_no_practice_results() {
        let lib = welcome_library();
        let access = learning_skills_core::ai_access::AiAccess::default();
        for &top in lib.roots() {
            let args = serde_json::json!({ "note": lib.slug(top).unwrap(), "under": true });
            let said: serde_json::Value = serde_json::from_str(&crate::practice_history::answer(&lib, &access, &args, 20_000).unwrap()).unwrap();
            assert_eq!(said["notes_looked_at"], lib.children(top).len() + 1, "{said}");
            assert_eq!(said["open"], serde_json::json!([]), "{said}");
            assert!(said["found"].as_str().unwrap().starts_with("No practice results"), "{said}");
            assert!(said.get("unreadable").is_none(), "{said}");
        }
    }

    /// "Welcome" has the notes that link back to it (the editor gets them
    /// from `show_doc` and at launch, through `shown_backlinks`).
    #[test]
    fn the_welcome_note_has_its_backlinks() {
        let lib = welcome_library();
        let top = titled(&lib, "Welcome");
        let mut from: Vec<String> = crate::app::shown_backlinks(&lib, Some(top)).into_iter().map(|b| b.title).collect();
        from.sort();
        assert_eq!(from, ["Play the guitar", "The note tree", "Writing and links"]);
        assert!(crate::app::shown_backlinks(&lib, None).is_empty(), "no note, no backlinks");
    }

    #[test]
    fn a_library_with_notes_is_never_seeded() {
        let db = TempDb::new("existing");
        {
            let conn = db.open();
            let mut lib = Library::new();
            lib.create_note("Mine", None);
            learning_skills_store::save_changes_in(&conn, &mut lib, 1).unwrap();
        }
        let lib = load_or_welcome_in(&db.open()).unwrap();
        assert_eq!(titles(&lib), ["Mine"]);
    }

    #[test]
    fn a_library_emptied_by_its_owner_stays_empty() {
        let db = TempDb::new("emptied");
        let conn = db.open();
        let mut lib = Library::new();
        let id = lib.create_note("Mine", None).unwrap();
        learning_skills_store::save_changes_in(&conn, &mut lib, 1).unwrap();
        // Opened once with its note, then the note is deleted.
        assert_eq!(load_or_welcome_in(&conn).unwrap().len(), 1);
        lib.remove(id);
        learning_skills_store::save_changes_in(&conn, &mut lib, 2).unwrap();
        assert!(learning_skills_store::read_library(&conn).unwrap().is_empty());
        assert!(load_or_welcome_in(&conn).unwrap().is_empty(), "no welcome notes in a library that had notes");
    }

    #[test]
    fn a_library_that_cant_be_read_is_never_written_over() {
        let db = TempDb::new("unreadable");
        let conn = db.open();
        let mut mine = Library::new();
        let first = mine.create_note("First", None).unwrap();
        mine.create_note("Second", None).unwrap();
        if let Some(d) = mine.get_mut(first) {
            d.blocks = markdown::from_markdown("My real text.");
        }
        learning_skills_store::save_changes_in(&conn, &mut mine, 1).unwrap();
        // A row the reader can't take: the library can't be read.
        conn.execute("UPDATE cards SET created_at = 'not a time' WHERE id = 2", []).unwrap();
        assert!(learning_skills_store::read_library(&conn).is_err());
        let snapshot = |c: &Connection| -> Vec<String> {
            let mut s = c.prepare("SELECT id || '|' || slug || '|' || quote(title) FROM cards UNION ALL SELECT doc_id || '|' || id || '|' || text FROM blocks ORDER BY 1").unwrap();
            s.query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap()
        };
        let before = snapshot(&conn);
        // The app's start, then the user makes a note and it's saved.
        let loaded = load_or_welcome_in(&conn);
        assert!(loaded.is_err(), "a read error is an error, not an empty library");
        if let Ok(mut lib) = loaded {
            lib.create_note("New", None);
            let _ = learning_skills_store::save_changes_in(&conn, &mut lib, 2);
        }
        assert_eq!(snapshot(&conn), before, "the unreadable library was written over");
    }

    /// The text of the welcome note titled `title`, as shown.
    fn shown(lib: &Library, title: &str) -> String {
        lib.get(titled(lib, title)).unwrap().blocks.iter().map(|b| b.text.text.clone()).collect::<Vec<_>>().join("\n")
    }

    /// The + lives in the tab row now (desktop-polish-1.md #4).
    #[test]
    fn the_welcome_text_says_where_things_are() {
        let lib = welcome_library();
        let tree = shown(&lib, "The note tree");
        assert!(!tree.contains("beside Search"), "{tree}");
        assert!(tree.contains("+ in the tab row"), "{tree}");
    }

    /// The keys are filled in from the tables, and the text is what it
    /// was with the keys typed by hand, character for character.
    #[test]
    fn the_welcome_keys_read_as_they_did_typed_by_hand() {
        let filled: Vec<String> = NOTES.iter().map(|(_, body)| with_keys(body)).collect();
        let today = [
            (0, "in one file. Settings (\u{2318},) \u{2192} About shows where it is"),
            (1, "\u{2318}K searches every note. \u{2318}Z undoes, \u{21E7}\u{2318}Z redoes."),
            (2, "- \u{2318}N, or the + in the tab row, makes a new note.\n"),
            (2, "- \u{21E7}\u{2318}L shows or hides the sidebar; \u{21E7}\u{2318}R shows the notes under the open one."),
            (3, "\u{2318}J opens the AI panel. Ask about the open note, or have it find, write or make notes for you.\n\n"),
        ];
        for (note, line) in today {
            assert!(filled[note].contains(line), "{line}\nnot in\n{}", filled[note]);
        }
        let keys: usize = NOTES.iter().map(|(_, body)| body.matches("{key:").count()).sum();
        assert_eq!(keys, 8, "eight keys, each read");
        for (i, (_, body)) in NOTES.iter().enumerate() {
            assert!(!filled[i].contains("{key:"), "{}", filled[i]);
        }
        assert_eq!(with_keys("a {key:no.such} b"), "a  b", "an unknown name draws nothing");
        assert_eq!(key("editor::Undo"), Some("cmd-z"));
        assert_eq!(key("app.settings"), Some("cmd-,"));
    }

    /// On an untouched library the welcome notes' links are links, never
    /// a raw `[[…]]` (desktop-polish-1.md #5's recheck).
    #[test]
    fn the_welcome_links_are_links_not_raw_brackets() {
        let lib = welcome_library();
        for id in all_ids(&lib) {
            let doc = lib.get(id).unwrap();
            for b in &doc.blocks {
                // "type [[ and…" is meant; a whole `[[…]]` never is.
                assert!(learning_skills_core::links::plain_wiki_spans(&b.text.text).is_empty(), "{}: {}", doc.title.text, b.text.text);
            }
        }
        let writing = shown(&lib, "Writing and links");
        assert!(writing.contains("links back to Welcome"), "{writing}");
    }
}
