//! The app's side of storage: where the database lives (`db_path`), the
//! app's long-lived connection, saved agent chats, and thin wrappers over
//! `learning_skills_store`, which holds the library's SQLite code (notes,
//! blocks, study sessions, the change log) for every platform.

use crate::agent_panel::Line;
use learning_skills_core::{DocId, Library};
use rusqlite::{Connection, params};
use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

pub use learning_skills_store::{now, orphan_blocks, read_library, save_note_in};

/// What made the last cut of the chats (`ai_lock::cut_by_in`).
pub fn cut_by() -> crate::ai_lock::CutBy {
    open().map(|c| crate::ai_lock::cut_by_in(&c)).unwrap_or_default()
}

/// The store's `save_changes_in`, and if it left a note the AI could read
/// reading locked (moved under a locked note, by any path), the chats cut
/// in the same transaction, as a lock cuts them
/// (`ai_lock::cut_if_newly_locked_in`). Every save of the app's goes here.
pub fn save_changes_in(conn: &Connection, lib: &mut Library, now: i64) -> rusqlite::Result<()> {
    save_changes_cutting_in(conn, lib, now, |_| Ok(()))
}

fn save_changes_cutting_in(conn: &Connection, lib: &mut Library, now: i64, after: impl FnOnce(&Connection) -> rusqlite::Result<()>) -> rusqlite::Result<()> {
    // Read just before the save's transaction opens, on the same one
    // connection, which nothing else writes in between.
    let before = crate::ai_lock::before_in(conn);
    let writing = lib.dirty_ids();
    // The check reads `dirty_ids()`, while the store's `write_tree` also
    // writes a clean note with no saved card. Safe today: only the loader
    // and these checked saves make a note clean, so a clean note's links
    // are the stored ones, which the check never changes.
    let saved = unlink_new_unsafe(conn, lib, &lib.dirty_ids()).and_then(|()| {
        learning_skills_store::save_changes_then_in(conn, lib, now, |c| {
            // First, so `after` (a duplicate's lock) reads them.
            crate::ai_lock::mark_held_in_tx(c).map_err(|e| rusqlite::Error::ToSqlConversionFailure(e.into()))?;
            after(c)?;
            crate::ai_lock::cut_if_newly_locked_in(c, &before, &[])?;
            Ok(())
        })
    });
    if saved.is_ok() {
        crate::ai_lock::held_are_marked(conn);
        note_saved(lib, &writing);
    }
    crate::ai_lock::settle_after_save(saved.is_ok());
    saved
}

/// How many links kept as words wait with their targets, at most.
const MAX_UNLINKED_SAID: usize = 20;

/// How many more wait as a mark only (16 bytes each), so the views
/// showing their note can still take them off; past this they are counted.
const MAX_UNLINKED_MARKED: usize = 4096;

/// The links saves kept as words, waiting to be said: a link is a target
/// in a note, said once however often the note has it.
#[derive(Default)]
pub struct Unlinked {
    /// The first of them, in order: each one's note and target.
    pub said: Vec<(DocId, String)>,
    /// The next ones: the note, and `link_mark` of the target.
    marked: Vec<(DocId, u64)>,
    /// How many came after `said`, the marked ones among them.
    more: usize,
}

impl Unlinked {
    /// How many links were kept as words: every one, also those whose
    /// targets weren't kept.
    pub fn count(&self) -> usize {
        self.said.len().saturating_add(self.more)
    }

    /// Whether the link to `target` in note `id` is one of them. One past
    /// the marks isn't known: its note's next save finds it again.
    pub fn has(&self, id: DocId, target: &str) -> bool {
        self.said.iter().any(|(d, t)| *d == id && t == target) || (!self.marked.is_empty() && self.marked.contains(&(id, link_mark(target))))
    }

    /// The notes they are in, each once, in order; `None` if some were
    /// only counted, so their notes aren't known.
    pub fn notes(&self) -> Option<Vec<DocId>> {
        if self.more > self.marked.len() {
            return None;
        }
        let mut out = Vec::new();
        for id in self.said.iter().map(|(d, _)| *d).chain(self.marked.iter().map(|(d, _)| *d)) {
            if !out.contains(&id) {
                out.push(id);
            }
        }
        Some(out)
    }

    fn add(&mut self, id: DocId, target: String) {
        if self.has(id, &target) {
            return;
        }
        if self.said.len() < MAX_UNLINKED_SAID {
            self.said.push((id, target));
            return;
        }
        if self.marked.len() < MAX_UNLINKED_MARKED {
            self.marked.push((id, link_mark(&target)));
        }
        self.more = self.more.saturating_add(1);
    }
}

/// A target as a mark: enough to know it again in its note.
fn link_mark(target: &str) -> u64 {
    use std::hash::{Hash as _, Hasher as _};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    target.hash(&mut h);
    h.finish()
}

thread_local! {
    /// The links saves kept as words, waiting to be said (`take_unlinked_all`).
    static UNLINKED: RefCell<Unlinked> = RefCell::new(Unlinked::default());
}

/// Before a save writes the notes `ids`: a link new to its note, to a
/// plainly dangerous target, becomes its words (link-schemes.md part 5),
/// by the engine's own check, so the Mac stores what the phone and Neovim
/// would. A link the note already has, as stored, is never changed. Both
/// of the app's saves come through here, and so every way a note is
/// written: typing, a paste, the AI's tools, an import, a pack, an undo.
/// What a sync round brings is written by the round, not here.
fn unlink_new_unsafe(conn: &Connection, lib: &mut Library, ids: &[DocId]) -> rusqlite::Result<()> {
    // The files folder is beside this library. One in memory has none:
    // nothing is under /dev/null, so no `file:` link is an attachment there.
    let assets = conn.path().filter(|p| !p.is_empty()).map_or_else(|| PathBuf::from("/dev/null"), |p| Path::new(p).with_file_name("assets"));
    let gone = learning_skills_engine::unlink_new_unsafe_in(conn, lib, &assets, ids)?;
    UNLINKED.with(|u| {
        let mut u = u.borrow_mut();
        // No more wait by name than a person would read; the rest are
        // marked or counted, so the number said is the number kept as words.
        for (id, targets) in gone {
            // The same target twice in one save of a note is one link said.
            let mut seen = std::collections::HashSet::new();
            for t in targets {
                if seen.insert(link_mark(&t)) {
                    u.add(id, t);
                }
            }
        }
    });
    Ok(())
}

/// The links saves kept as words since the last call, for the notice
/// (`Workspace::say_unlinked`) or the tool's reply (`mcp::direct_in`).
pub fn take_unlinked_all() -> Unlinked {
    UNLINKED.with(|u| std::mem::take(&mut *u.borrow_mut()))
}

/// `take_unlinked_all`'s first ones: each one's note and target.
#[cfg(test)]
pub fn take_unlinked() -> Vec<(DocId, String)> {
    take_unlinked_all().said
}

thread_local! {
    /// Cached connection for the app's writes (`save_note`, `save_changes`).
    /// Opened lazily on first use; schema setup pays its cost once per
    /// thread instead of once per character.
    static HOT_CONN: RefCell<Option<Connection>> = const { RefCell::new(None) };
}

/// The folder that holds the library, `assets/`, `mcp.json` and the rest.
pub fn app_dir() -> PathBuf {
    #[cfg(test)]
    let dir = TEST_DIR.with(|d| d.borrow().clone()).expect(
        "a test reached the app's data folder without `use_test_dir`: tests never open the real library",
    );
    #[cfg(not(test))]
    let dir = match crate::sandbox::folder() {
        // A throwaway run (`sandbox.rs`): its own folder.
        Some(dir) => dir.to_path_buf(),
        None => real_app_dir(),
    };
    // Everything the app keeps (the library, assets/, the MCP files) is
    // under this folder: in a throwaway run, it must be the run's own.
    crate::sandbox::guard(&dir);
    dir
}

/// The owner's real data folder, whatever the run.
pub fn real_app_dir() -> PathBuf {
    dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("learning-skills-app")
}

#[cfg(test)]
thread_local! {
    static TEST_DIR: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

/// Tests only: this test set a data folder (`use_test_dir`). What the app
/// keeps beside the library on its own (`ai-undo.db`) is written only then.
#[cfg(test)]
pub fn has_test_dir() -> bool {
    TEST_DIR.with(|d| d.borrow().is_some())
}

/// Tests only: this thread's app data lives in `dir` (a temporary folder),
/// and its cached connection is dropped so the next write opens there.
#[cfg(test)]
pub fn use_test_dir(dir: &std::path::Path) {
    TEST_DIR.with(|d| *d.borrow_mut() = Some(dir.to_path_buf()));
    HOT_CONN.with(|c| *c.borrow_mut() = None);
}

/// Tests only: a temporary app data folder for this thread, removed when
/// dropped.
#[cfg(test)]
pub struct TestDir(pub PathBuf);

#[cfg(test)]
impl TestDir {
    pub fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("lsk-app-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        use_test_dir(&dir);
        // A library of today: the welcome notes still come, but no
        // assistant is unchosen, so it has Claude Code as before "Choose an
        // assistant" (local-ai.md §4). Nothing is written for it here.
        TODAYS.with(|t| t.set(true));
        TestDir(dir)
    }

    /// A brand-new library, as the app makes one today: no assistant chosen.
    pub fn new_library(name: &str) -> Self {
        let d = Self::new(name);
        TODAYS.with(|t| t.set(false));
        d
    }
}

#[cfg(test)]
thread_local! {
    static TODAYS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Tests: this thread's `TestDir` stands for a library of today.
#[cfg(test)]
pub fn todays_library() -> bool {
    TODAYS.with(|t| t.get())
}

/// Tests only: what a window test holds, the look and the AI's turn, and
/// a temporary folder named `name`. The locks are taken first and let go
/// last (a tuple drops in order), so the folder is removed while they're
/// held: a test after it with the same name never has its library deleted
/// under it.
#[cfg(test)]
pub fn held_test_dir(name: &str) -> impl Sized + use<> {
    let (look, turn) = (crate::design::theme_tests::hold_look(), crate::ai_ask::tests::turn());
    (TestDir::new(name), turn, look)
}

#[cfg(test)]
impl Drop for TestDir {
    fn drop(&mut self) {
        HOT_CONN.with(|c| *c.borrow_mut() = None);
        TODAYS.with(|t| t.set(false));
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn db_path() -> PathBuf {
    app_dir().join("library.db")
}

/// Pictures in notes: `assets/` next to the database. Image blocks store
/// their file's name relative to it, so the library can move.
pub fn assets_dir() -> PathBuf {
    db_path().with_file_name("assets")
}

pub fn mcp_config_path() -> PathBuf {
    app_dir().join("mcp.json")
}

/// Write out the MCP config pointing Claude Code at this exact binary in
/// `--mcp-server` mode. Overwritten every launch so an updated build path
/// supersedes an old one.
pub fn write_mcp_config() {
    let Ok(exe) = std::env::current_exe() else { return };
    let path = mcp_config_path();
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let body = format!(
        "{{\n  \"mcpServers\": {{\n    \"learning-skills-app\": {{\n      \"command\": \"{}\",\n      \"args\": [\"--mcp-server\"]\n    }}\n  }}\n}}\n",
        exe.display().to_string().replace('\\', "\\\\").replace('"', "\\\"")
    );
    let _ = fs::write(path, body);
}

/// Why the library couldn't be opened or read at launch. While it's set,
/// `open()` refuses, so nothing in this process writes to the library
/// (notes, settings, the session, chats, pairing).
static LIBRARY_ERROR: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// The reason the library is shut, if it is.
pub fn library_error() -> Option<String> {
    LIBRARY_ERROR.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn set_library_error(e: Option<String>) {
    *LIBRARY_ERROR.lock().unwrap_or_else(|e| e.into_inner()) = e;
    drop_cached_conn();
}

/// At launch: the library, or why it couldn't be opened or read. On an
/// error the library is shut for this process (`library_error`): a
/// library that can't be read must never be written over.
pub fn open_library() -> Result<Library, String> {
    set_library_error(None);
    let got = open_unchecked().map_err(|e| e.to_string()).and_then(|c| crate::welcome::load_or_welcome_in(&c));
    if let Err(e) = &got {
        eprintln!("learning-skills-app: the library couldn't be opened: {e}");
        set_library_error(Some(e.clone()));
    }
    got
}

/// Open the DB (creating it if needed) and apply the schema. The app's
/// own library records its changes for sync (`pending_changes`); the
/// first time, every note is recorded once, parents first. Refused while
/// the library is shut (`library_error`).
pub fn open() -> rusqlite::Result<Connection> {
    if let Some(e) = library_error() {
        return Err(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CANTOPEN),
            Some(format!("the library couldn't be opened ({e}); nothing is written")),
        ));
    }
    open_unchecked()
}

fn open_unchecked() -> rusqlite::Result<Connection> {
    let conn = open_at(&db_path())?;
    if !learning_skills_store::log::enabled(&conn) {
        if let Some(name) = computer_name() {
            learning_skills_store::write_meta_in(&conn, learning_skills_store::log::META_DEVICE_NAME, &name)?;
        }
        learning_skills_store::log::enable_sync(&conn, None)?;
    }
    Ok(conn)
}

/// This Mac's name, as other devices show it ("also edited on …").
fn computer_name() -> Option<String> {
    let out = std::process::Command::new("scutil").args(["--get", "ComputerName"]).output().ok()?;
    let name = String::from_utf8(out.stdout).ok()?.trim().to_string();
    (!name.is_empty()).then_some(name)
}

/// `open()` on the database at `path` (tests use a temporary one): the
/// store's schema, then the app's own tables (chats).
pub fn open_at(path: &Path) -> rusqlite::Result<Connection> {
    let conn = learning_skills_store::open_at(path)?;
    chat_schema(&conn)?;
    learning_skills_store::quiz::quiz_schema(&conn)?;
    Ok(conn)
}

/// Keep a spoken-quiz answer's grade, on this Mac only (`quiz`).
pub fn record_quiz_result(note: &str, question: &str, grade: learning_skills_store::quiz::Grade) -> rusqlite::Result<()> {
    learning_skills_store::quiz::record_result_in(&open()?, now(), note, question, grade)
}

/// Chat sync's switch (8a phase 3): the owner's answer to "send the N
/// chats you already have", `send` or `only_new` (`chat::OldChats`), in
/// `meta`. Off by default: without it nothing is converted, so a build
/// that opens a library never converts it by accident. Written only by
/// `--sync-chats`, after his yes.
pub const SYNC_CHATS_KEY: &str = "chats.convert";

/// The value `--sync-chats <answer>` stores: "send" or "only-new".
pub fn sync_chats_answer(arg: &str) -> Option<chat_store::OldChats> {
    match arg {
        "send" => Some(chat_store::OldChats::Send),
        "only-new" => Some(chat_store::OldChats::OnlyNew),
        _ => None,
    }
}

/// At startup: if chat sync was switched on, convert the chats (a dated
/// backup that checks out first, `migrate_chat_sync`) and release the
/// old ones as answered, once. Off: nothing. Says what it did, never a
/// chat's text. Returns how many old chats went.
pub fn sync_chats_at_start_in(conn: &Connection) -> Result<Option<usize>, String> {
    let Some(choice) = learning_skills_store::read_meta_in(conn, SYNC_CHATS_KEY).and_then(|s| chat_store::OldChats::from_key(&s)) else {
        return Ok(None);
    };
    if let Some(backup) = chat_store::migrate_chat_sync(conn)? {
        eprintln!("learning-skills-app: chats converted for sync; the library was backed up to {}", backup.display());
    }
    chat_store::release_held_in(conn, choice).map(Some).map_err(|e| format!("the old chats weren't released: {e}; nothing changed"))
}

/// Meta keys of chats whose last turn is still open, by chat id; the
/// value is who answers (as `Sending` names it), after `FIRST` if it's
/// the chat's first turn.
pub(crate) const OPEN_TURN: &str = "chat.open_turn.";
const FIRST: &str = "first:";

thread_local! {
    /// The new chats this run is answering the first turn of, which
    /// `list_chats` leaves out. Kept in memory, never read from the file:
    /// a mark left by an earlier run (a write that failed, a full disk)
    /// never hides a chat.
    static ANSWERING: std::cell::RefCell<std::collections::HashSet<i64>> = Default::default();
    /// `CUT_NOT_CLOSED`, waiting for the first window: in memory, so a
    /// full disk can't keep it from being said.
    static CUT_NOT_CLOSED_WAITING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Chat `id`'s last turn, as just saved: still open (`Some(provider)`),
/// and whether it's the chat's first; or ended (`None`).
pub fn mark_open_turn(id: i64, provider: Option<&str>, first: bool) {
    ANSWERING.with(|a| {
        let mut a = a.borrow_mut();
        if provider.is_some() && first {
            a.insert(id);
        } else {
            a.remove(&id);
        }
    });
    let key = format!("{OPEN_TURN}{id}");
    match provider {
        Some(p) => write_meta(&key, &format!("{}{p}", if first { FIRST } else { "" })),
        None => {
            if let Ok(conn) = open() {
                let _ = conn.execute("DELETE FROM meta WHERE key = ?", [key]);
            }
        }
    }
}

/// `<this><chat id>` = the AI that last got the chat, by kind alone
/// ("claude", "openrouter", "local", and for Ollama also whether it
/// answered on this Mac, "ollama here", or not, "ollama away"): for the
/// notice above the message field (`chat_lines`). This Mac's own: never
/// synced. Anything else reads as not known.
const LAST_AI: &str = "chat.last_ai.";

pub(crate) fn chat_last_ai(id: i64) -> Option<String> {
    read_meta(&format!("{LAST_AI}{id}"))
}

pub(crate) fn set_chat_last_ai(id: i64, ai: &str) {
    write_meta(&format!("{LAST_AI}{id}"), ai);
}

pub(crate) fn forget_chat_last_ai(id: i64) {
    let Ok(conn) = open() else { return };
    let _ = conn.execute("DELETE FROM meta WHERE key = ?", [format!("{LAST_AI}{id}")]);
}

/// `LAST_AI` of the chats that are gone, deleted here or by a sync: a
/// chat's number may go to another.
pub(crate) fn forget_last_ai_of_deleted() {
    let Ok(conn) = open() else { return };
    let gone = |live: &str| {
        let sql = format!("DELETE FROM meta WHERE substr(key, 1, ?1) = ?2 AND CAST(substr(key, ?1 + 1) AS INTEGER) NOT IN (SELECT id FROM chats{live})");
        conn.execute(&sql, params![LAST_AI.len() as i64, LAST_AI])
    };
    // (`deleted` came with synced chats.)
    let done = if chat_store::chats_synced(&conn) { gone(" WHERE deleted = 0") } else { gone("") };
    if let Err(e) = done {
        eprintln!("which AI had a deleted chat wasn't forgotten: {e}");
    }
}

/// At launch, before any window: each chat whose last turn never ended
/// (the app crashed or was killed while it answered; `mark_open_turn`)
/// gets `chat::CUT_OFF` under what was saved of it, stored as the turn's
/// end: said once, and the turn goes to the other devices as it stands.
/// The reply's empty start, if no word came, becomes the line. How many.
pub fn close_cut_turns() -> usize {
    forget_last_ai_of_deleted();
    let Ok(conn) = open() else { return 0 };
    let open_turns: Vec<(String, String)> = conn
        .prepare("SELECT key, value FROM meta WHERE substr(key, 1, ?) = ?")
        .and_then(|mut q| q.query_map(params![OPEN_TURN.len() as i64, OPEN_TURN], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
        .unwrap_or_default();
    let mut closed = 0;
    for (key, provider) in open_turns {
        let Some(id) = key.strip_prefix(OPEN_TURN).and_then(|s| s.parse::<i64>().ok()) else { continue };
        let title: Option<String> = conn.query_row("SELECT title FROM chats WHERE id = ?", [id], |r| r.get(0)).ok();
        let (mut lines, uids) = load_chat_with_uids(id);
        let steps = load_step_notes(id, &lines, &uids);
        let Some(title) = title.filter(|_| !lines.is_empty()) else {
            mark_open_turn(id, None, false);
            continue;
        };
        let cut = Line::System(crate::chat::CUT_OFF.into());
        match lines.last_mut() {
            Some(Line::Assistant(t)) if t.is_empty() => *lines.last_mut().unwrap() = cut,
            _ => lines.push(cut),
        }
        let provider = provider.strip_prefix(FIRST).unwrap_or(&provider);
        let asked = lines.iter().rposition(|l| matches!(l, Line::User(_))).unwrap_or(0);
        let providers: Vec<&str> = (0..lines.len()).map(|i| if i >= asked { provider } else { "claude" }).collect();
        match save_chat_lines(Some(id), &title, &lines, &uids, None, &providers) {
            Ok((_, uids)) => {
                // Its steps open what they did: the turn's words changed.
                if let Some(steps) = &steps {
                    save_step_notes(id, &uids, steps);
                }
                mark_open_turn(id, None, false);
                closed += 1;
            }
            // Kept as it is, and listed (only this run's own new chats are
            // hidden). Its mark stays: tried again at the next launch.
            Err(e) => {
                eprintln!("learning-skills-app: a chat cut off by a quit wasn't closed: {e}");
                CUT_NOT_CLOSED_WAITING.with(|w| w.set(true));
            }
        }
    }
    closed
}

/// Said once, in the first window, when `close_cut_turns` couldn't close
/// a chat.
pub const CUT_NOT_CLOSED: &str = "A chat cut off by a quit couldn\u{2019}t be closed; it\u{2019}s kept as it is.";

/// Tests: a new run, whose memory has none of the last run's new chats.
#[cfg(test)]
pub fn forget_answering_for_tests() {
    ANSWERING.with(|a| a.borrow_mut().clear());
}

/// Tests: this launch has `CUT_NOT_CLOSED` to say.
#[cfg(test)]
pub fn cut_not_closed_for_tests() {
    CUT_NOT_CLOSED_WAITING.with(|w| w.set(true));
}

/// `CUT_NOT_CLOSED`, if this launch has it to say, taken.
pub fn take_cut_not_closed() -> Option<String> {
    CUT_NOT_CLOSED_WAITING.with(|w| w.replace(false)).then(|| CUT_NOT_CLOSED.to_string())
}

/// `sync_chats_at_start_in` on the library at `db`.
pub fn sync_chats_at_start(db: &Path) {
    let Ok(conn) = open_at(db) else { return };
    match sync_chats_at_start_in(&conn) {
        Ok(Some(n)) if n > 0 => eprintln!(
            "learning-skills-app: {n} chat{} from before queued for the other devices; the first sync sends them 100 changes at a time, so it may take a while",
            if n == 1 { "" } else { "s" }
        ),
        Ok(_) => {}
        Err(e) => eprintln!("learning-skills-app: chat sync: {e}"),
    }
}

/// At startup: say if there are blocks of notes that no longer exist.
pub fn report_orphans(db: &Path) {
    let Ok(conn) = open_at(db) else { return };
    if let Ok((n, ids)) = orphan_blocks(&conn) {
        if n > 0 {
            let ids: Vec<String> = ids.iter().map(|i| i.to_string()).collect();
            eprintln!(
                "learning-skills-app: {n} block{} belong to no note (note id{} {}); left as they are",
                if n == 1 { "" } else { "s" },
                if ids.len() == 1 { "" } else { "s" },
                ids.join(", ")
            );
        }
    }
}

/// Load the library from disk (the SQLite file). Returns `None` if there's nothing to load (empty fresh
/// install) so the caller can seed a starter library.
pub fn load() -> Option<Library> {
    #[cfg(test)]
    LOADS.with(|n| n.set(n.get() + 1));
    load_at(&db_path())
}

#[cfg(test)]
thread_local! {
    /// Tests: how many times this thread read the whole library from disk.
    pub static LOADS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

pub fn load_at(path: &Path) -> Option<Library> {
    learning_skills_store::load_at(path)
}

/// `save_changes`, with `after` in the same transaction: if either fails,
/// nothing is saved and the library still holds what's unsaved.
pub fn save_changes_then(lib: &mut Library, after: impl FnOnce(&Connection) -> rusqlite::Result<()>) -> Result<(), String> {
    let mut out = Err("the library isn\u{2019}t open".to_string());
    with_hot_conn(|conn| out = save_changes_cutting_in(conn, lib, now(), after).map_err(|e| e.to_string()));
    out
}

/// After a structural change (add, delete, move, reorder, rename): write
/// the rows that changed and the notes marked dirty, nothing else.
pub fn save_changes(lib: &mut Library) {
    let _ = save_changes_result(lib);
}

/// `save_changes`, with its error for the caller too (the AI's tools).
pub fn save_changes_result(lib: &mut Library) -> Result<(), String> {
    if test_failed_save() {
        return Err(save_failure().map_or_else(String::new, |f| f.raw));
    }
    let mut out = Err("the library isn\u{2019}t open".to_string());
    with_hot_conn(|conn| match save_changes_in(conn, lib, now()) {
        Ok(()) => out = Ok(()),
        Err(e) => {
            eprintln!("learning-skills-app: save failed: {e}");
            save_failed(&e.to_string());
            out = Err(e.to_string());
        }
    });
    if out.is_ok() {
        saved_ok(lib);
    }
    out
}

/// Why changes aren't saved: what `save_health` says to him.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveFail {
    /// SQLite's `FULL`, or the system's for ENOSPC.
    DiskFull,
    /// The library couldn't be opened.
    NotOpened,
    Other,
}

/// The last save that failed, while nothing has been saved since: its
/// kind, and the raw error (for "Copy details" only).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveFailure {
    pub kind: SaveFail,
    pub raw: String,
}

thread_local! {
    static SAVE_FAILURE: RefCell<Option<SaveFailure>> = const { RefCell::new(None) };
    /// Bumped whenever `SAVE_FAILURE` changes, so a window notices.
    static SAVE_STATE: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

thread_local! {
    /// While a sync round is under way: the notes saved here since it
    /// began, as last saved.
    static SAVED_SINCE: RefCell<Option<std::collections::HashMap<DocId, learning_skills_core::Document>>> = const { RefCell::new(None) };
}

/// Keep what's saved from now (a round begins), or stop and let it go.
pub fn keep_saved(on: bool) {
    SAVED_SINCE.with(|s| *s.borrow_mut() = on.then(Default::default));
}

/// What `keep_saved` kept so far.
pub fn saved_since() -> std::collections::HashMap<DocId, learning_skills_core::Document> {
    SAVED_SINCE.with(|s| s.borrow().clone().unwrap_or_default())
}

fn note_saved(lib: &Library, ids: &[DocId]) {
    SAVED_SINCE.with(|s| {
        if let Some(kept) = s.borrow_mut().as_mut() {
            kept.extend(ids.iter().filter(|&&d| !lib.is_dirty(d)).filter_map(|&d| Some((d, lib.get(d)?.clone()))));
        }
    });
}

/// The failure his changes are waiting behind, if any.
pub fn save_failure() -> Option<SaveFailure> {
    SAVE_FAILURE.with(|f| f.borrow().clone())
}

/// Changes whenever `save_failure` does.
pub fn save_state() -> u64 {
    SAVE_STATE.with(|c| c.get())
}

fn set_failure(f: Option<SaveFailure>) {
    SAVE_FAILURE.with(|cell| {
        if *cell.borrow() != f {
            *cell.borrow_mut() = f;
            SAVE_STATE.with(|c| c.set(c.get() + 1));
        }
    });
}

/// A save, or the library's opening, failed with `raw`.
pub fn save_failed(raw: &str) {
    set_failure(Some(failure_of(raw)));
}

/// What `raw`, a failed write's error, means.
pub fn failure_of(raw: &str) -> SaveFailure {
    let full = raw.contains("database or disk is full") || raw.contains("No space left on device") || raw.contains("os error 28");
    SaveFailure { kind: if full { SaveFail::DiskFull } else { SaveFail::Other }, raw: raw.to_string() }
}

/// A setting's write (`settings::Change::write_in`), its failure for the
/// caller: a setting isn't kept unsaved, so it's not `save_failure`'s.
pub fn write_setting(f: impl FnOnce(&Connection) -> rusqlite::Result<()>) -> Result<(), SaveFailure> {
    test_write_result()?;
    let conn = open().map_err(|e| SaveFailure { kind: SaveFail::NotOpened, raw: e.to_string() })?;
    f(&conn).map_err(|e| failure_of(&e.to_string()))
}

/// Tests: the failure a write is made to have (`fail_saves_for_test`),
/// nothing recorded; outside tests, none.
pub fn test_write_result() -> Result<(), SaveFailure> {
    #[cfg(test)]
    match TEST_FAIL.with(|t| t.borrow().clone()) {
        Some(TestFail::Save(e)) => return Err(failure_of(&e)),
        Some(TestFail::Open(e)) => return Err(SaveFailure { kind: SaveFail::NotOpened, raw: e }),
        None => {}
    }
    Ok(())
}

/// A save worked: once nothing waits in `lib`, nothing is unsaved.
pub fn saved_ok(lib: &Library) {
    if lib.is_clean() {
        set_failure(None);
        crate::ai_journal::notes_saved();
    }
}

/// Tests: how saves fail (`None`: they work).
#[cfg(test)]
#[derive(Clone, Debug)]
pub enum TestFail {
    /// Every save fails with this error, nothing written.
    Save(String),
    /// The library can't be opened, with this error.
    Open(String),
}

#[cfg(test)]
thread_local! {
    static TEST_FAIL: RefCell<Option<TestFail>> = const { RefCell::new(None) };
}

#[cfg(test)]
pub fn fail_saves_for_test(f: Option<TestFail>) {
    TEST_FAIL.with(|t| *t.borrow_mut() = f);
}

/// Tests: a save made to fail is recorded as failed, and nothing written.
fn test_failed_save() -> bool {
    #[cfg(test)]
    {
        match TEST_FAIL.with(|t| t.borrow().clone()) {
            Some(TestFail::Save(e)) => {
                save_failed(&e);
                return true;
            }
            Some(TestFail::Open(e)) => {
                set_failure(Some(SaveFailure { kind: SaveFail::NotOpened, raw: e }));
                return true;
            }
            None => {}
        }
    }
    false
}

/// One note, if it's marked dirty: its title and blocks (`modified_at`
/// only if either really differs from what's stored). Then it's clean.
/// A note that has no row yet stays dirty for the next `save_changes`.
pub fn save_note(lib: &mut Library, id: DocId) {
    // A clean note needs no connection, not even opened.
    if !lib.is_dirty(id) {
        return;
    }
    if test_failed_save() {
        return;
    }
    let mut done = false;
    with_hot_conn(|conn| match unlink_new_unsafe(conn, lib, &[id]).and_then(|()| save_note_in(conn, lib, id, now())) {
        Ok(()) => done = true,
        Err(e) => {
            eprintln!("learning-skills-app: save_note failed: {e}");
            save_failed(&e.to_string());
        }
    });
    if done {
        // Its place isn't written here; its title is.
        if let (false, Some(mut card), Some(doc)) = (lib.is_dirty(id), lib.saved_card(id).cloned(), lib.get(id)) {
            card.title = doc.title.text.clone();
            lib.set_saved_card(id, card);
        }
        note_saved(lib, &[id]);
        saved_ok(lib);
    }
}

/// `f` with the app's long-lived connection (the session's meta values
/// are written through it: no new connection per write).
pub fn with_conn(f: impl FnOnce(&Connection)) {
    with_hot_conn(f)
}

/// `f` with the app's long-lived connection, opened on first use.
fn with_hot_conn(f: impl FnOnce(&Connection)) {
    HOT_CONN.with(|cell| {
        let mut maybe = cell.borrow_mut();
        if maybe.is_none() {
            match open() {
                Ok(c) => *maybe = Some(c),
                Err(e) => {
                    eprintln!("learning-skills-app: open failed: {e}");
                    set_failure(Some(SaveFailure { kind: SaveFail::NotOpened, raw: e.to_string() }));
                    return;
                }
            }
        }
        if let Some(conn) = maybe.as_ref() {
            f(conn);
        }
    });
}

/// Drop the cached connection — call before a path that rewrites the DB
/// (imports) to avoid holding a stale handle, and call at
/// shutdown to flush.
pub fn drop_cached_conn() {
    HOT_CONN.with(|c| *c.borrow_mut() = None);
}


/// Read one row from the `meta` key/value table. `None` if absent or the
/// DB can't be opened — callers fall back to defaults.
pub fn read_meta(key: &str) -> Option<String> {
    let conn = open().ok()?;
    conn.query_row(
        "SELECT value FROM meta WHERE key = ?",
        params![key],
        |r| r.get::<_, String>(0),
    )
    .ok()
}

/// Upsert one row in `meta`. Swallows errors so a dropped pref doesn't
/// take the app with it.
pub fn write_meta(key: &str, value: &str) {
    let Ok(conn) = open() else { return };
    let _ = conn.execute(
        "INSERT INTO meta(key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    );
}

/// Titles dropped as the app quit, for the next launch to say: each
/// note's slug and the words. On this Mac only, gone once they're said.
pub(crate) const TITLES_DROPPED: &str = "titles.dropped";

thread_local! {
    /// The same, for an app that stays after all: the library may take no
    /// save just then.
    static TITLES_DROPPED_NOW: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
}

fn titles_dropped() -> Vec<(String, String)> {
    read_meta(TITLES_DROPPED).and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default()
}

pub fn title_dropped(slug: String, msg: String) {
    let mut all = titles_dropped();
    all.push((slug.clone(), msg.clone()));
    if let Ok(v) = serde_json::to_string(&all) {
        write_meta(TITLES_DROPPED, &v);
    }
    TITLES_DROPPED_NOW.with_borrow_mut(|now| now.push((slug, msg)));
}

pub fn take_titles_dropped() -> Vec<(String, String)> {
    let mut all = titles_dropped();
    if !all.is_empty()
        && let Ok(c) = open()
    {
        let _ = c.execute("DELETE FROM meta WHERE key = ?", [TITLES_DROPPED]);
    }
    for one in TITLES_DROPPED_NOW.take() {
        if !all.contains(&one) {
            all.push(one);
        }
    }
    all
}

/// Whether the library takes a save now: a row is added and removed in one
/// step, which writes to the disk and leaves nothing. (Rolled back, it
/// would never reach the disk, and a full one wouldn't be noticed.) `meta`
/// doesn't sync. If it fails, it counts as any failed save; if somebody
/// else is writing, it isn't waited for, and is no failure.
pub fn takes_a_save() -> bool {
    if test_failed_save() {
        return false;
    }
    let mut done = false;
    with_hot_conn(|c| {
        let waits = c.query_row("PRAGMA busy_timeout", [], |r| r.get::<_, u32>(0)).map_or(5000, u64::from);
        let _ = c.busy_timeout(std::time::Duration::from_millis(200));
        match c.execute_batch("BEGIN IMMEDIATE; INSERT OR REPLACE INTO meta(key, value) VALUES('quit.try', ''); DELETE FROM meta WHERE key = 'quit.try'; COMMIT;") {
            Ok(()) => done = true,
            Err(e) => {
                let _ = c.execute_batch("ROLLBACK;");
                if e.sqlite_error_code() != Some(rusqlite::ErrorCode::DatabaseBusy) {
                    save_failed(&e.to_string());
                }
            }
        }
        let _ = c.busy_timeout(std::time::Duration::from_millis(waits));
    });
    done
}

// ---- saved agent chats ----
//
// Two tables of their own, created only if missing (`chat_schema`): the
// library's tables are never touched by this code.

// The tables and their SQL live in the store (`learning_skills_store::chat`,
// step 8a0), so the phone and Neovim can keep chats too. Here: the app's
// `Line` turned into the store's line and back, with the same names and
// behaviour as before.

/// A saved chat, as the sidebar lists it.
pub use learning_skills_store::chat::ChatSummary;
use crate::live_steps::{Opens, Step, Uid};
use learning_skills_store::chat::{self as chat_store, ChatLine};
use learning_skills_store::chat_steps::{self, StepNotes};

/// Create the chat tables if they don't exist yet. Called from `open()`.
fn chat_schema(conn: &Connection) -> rusqlite::Result<()> {
    chat_store::chat_schema(conn)
}

/// How many of chat `id`'s first lines are never sent to an AI again
/// (`chat_store::chat_cut_in`); all if the library can't be read.
pub fn chat_cut(id: i64) -> usize {
    open().map(|c| chat_store::chat_cut_in(&c, id)).unwrap_or(usize::MAX)
}

/// Chat `id` is cut after `lines` lines.
pub fn set_chat_cut(id: i64, lines: usize) {
    if let Err(e) = open().and_then(|c| chat_store::set_chat_cut_in(&c, id, lines)) {
        eprintln!("save chat cut: {e}");
    }
}

/// A chat's title: its first user message on one line, at most 60
/// characters. Empty if there's no user message.
pub fn chat_title(lines: &[Line]) -> String {
    chat_store::chat_title(&to_store(lines))
}

fn line_kind(l: &Line) -> (&'static str, &str) {
    match l {
        Line::User(t) => ("user", t),
        Line::Assistant(t) => ("assistant", t),
        Line::System(t) => ("system", t),
        Line::Error(t) => ("error", t),
    }
}

pub(crate) fn line_from(kind: &str, text: String) -> Line {
    match kind {
        "user" => Line::User(text),
        "assistant" => Line::Assistant(text),
        "error" => Line::Error(text),
        _ => Line::System(text),
    }
}

fn to_store(lines: &[Line]) -> Vec<ChatLine> {
    lines.iter().map(|l| {
        let (kind, text) = line_kind(l);
        ChatLine::new(kind, text)
    }).collect()
}

/// Every saved chat, most recently updated first. Empty if the database
/// can't be read.
/// Every chat but a new one whose first turn this run is answering (it's
/// listed once its first reply ends; `mark_open_turn`).
pub fn list_chats() -> Vec<ChatSummary> {
    let chats = open().and_then(|c| list_chats_in(&c)).unwrap_or_default();
    ANSWERING.with(|a| {
        let a = a.borrow();
        chats.into_iter().filter(|c| !a.contains(&c.id)).collect()
    })
}

/// `list_chats`, or `None` when the database couldn't be read: for a
/// caller that must not take a failed read for "no chats"
/// (`after_phone_sync`, which would empty the list, and the open chat's
/// own title would be lost at its next save).
pub fn list_chats_checked() -> Option<Vec<ChatSummary>> {
    #[cfg(test)]
    if matches!(TEST_FAIL.with(|t| t.borrow().clone()), Some(TestFail::Open(_))) {
        return None;
    }
    let chats = open().and_then(|c| list_chats_in(&c)).ok()?;
    Some(ANSWERING.with(|a| {
        let a = a.borrow();
        chats.into_iter().filter(|c| !a.contains(&c.id)).collect()
    }))
}

#[cfg(test)] // the app loads and saves with uids (`load_chat_with_uids`, `save_chat_lines`)
/// A chat's lines, in order. Empty if it doesn't exist or can't be read.
pub fn load_chat(id: i64) -> Vec<Line> {
    open().and_then(|c| load_chat_in(&c, id)).unwrap_or_default()
}

/// A chat's lines with their uids (`None` before 8a's migration), in the
/// order shown.
pub fn load_chat_with_uids(id: i64) -> (Vec<Line>, Vec<Option<String>>) {
    open()
        .and_then(|c| chat_store::load_chat_lines_in(&c, id))
        .map(|v| v.into_iter().map(|(u, l)| (line_from(&l.kind, l.text), u)).unzip())
        .unwrap_or_default()
}

/// Chat `id`'s lines on `conn`, to search them (`chat_search`). Empty if
/// they can't be read.
pub fn chat_lines_in(conn: &Connection, id: i64) -> Vec<Line> {
    chat_store::load_chat_lines_in(conn, id).unwrap_or_default().into_iter().map(|(_, l)| line_from(&l.kind, l.text)).collect()
}

/// Save the chat open here (8a): by its lines' uids, `known[i]` for
/// `lines[i]` (as loaded or last saved), so a line pulled from another
/// device meanwhile is never overwritten or trimmed; uids past the end
/// are lines this device dropped. Before the migration, as `save_chat`.
/// Returns its id and the lines' uids (none before the migration).
pub fn save_chat_lines(
    id: Option<i64>,
    title: &str,
    lines: &[Line],
    known: &[Option<String>],
    open_from: Option<usize>,
    providers: &[&str],
) -> rusqlite::Result<(i64, Vec<Option<String>>)> {
    let mut conn = open()?;
    if !chat_store::chats_synced(&conn) {
        return Ok((save_chat_in(&mut conn, id, title, lines, now())?, Vec::new()));
    }
    let with: Vec<(Option<String>, ChatLine)> = to_store(lines).into_iter().enumerate().map(|(i, l)| (known.get(i).cloned().flatten(), l)).collect();
    let dropped: Vec<String> = known.iter().skip(lines.len()).flatten().cloned().collect();
    // What's done goes to the other devices, once (8a): `open_from` on is
    // still being written.
    let sending = chat_store::Sending { open_from, providers };
    let (id, uids) = chat_store::save_and_send_chat_in(&mut conn, id, title, &with, &dropped, now(), &sending)?;
    Ok((id, uids.into_iter().map(Some).collect()))
}

/// Keep what the steps of saved chat `id` open (`chat_steps`), right after
/// `save_chat_lines` gave its lines' `uids`. Apart from the chat's own
/// save: if this fails, the chat is kept all the same.
pub fn save_step_notes(id: i64, uids: &[Option<String>], steps: &HashMap<usize, Step>) {
    let mut open_these: Vec<StepNotes> = steps
        .iter()
        .filter_map(|(&line, s)| {
            let own = |uids: &[Uid]| -> Vec<String> { uids.iter().map(|u| u.to_string()).collect() };
            Some(match &s.opens {
                Opens::Nothing => return None,
                Opens::Note(uid) => StepNotes { line, found: false, notes: own(std::slice::from_ref(uid)) },
                Opens::Found(uids) => StepNotes { line, found: true, notes: own(uids) },
            })
        })
        .collect();
    open_these.sort_by_key(|s| s.line);
    if let Err(e) = open().and_then(|mut c| chat_steps::save_step_notes_in(&mut c, id, uids, &open_these)) {
        eprintln!("save what the steps open: {e}");
    }
    let made: Vec<(usize, u64)> = steps.iter().filter_map(|(&line, s)| Some((line, s.journal?))).collect();
    if !made.is_empty()
        && crate::ai_journal::file_on()
        && let Err(e) = save_step_entries(id, uids, &made)
    {
        eprintln!("save which changes the steps made: {e}");
    }
}

/// Which of the AI's changes (`ai_journal`) each step made, into its Undo
/// file, not the library (`ai_undo_file::save_steps_in`). By the lines as
/// they're stored: another device's may stand between by now.
fn save_step_entries(id: i64, uids: &[Option<String>], made: &[(usize, u64)]) -> Result<(), String> {
    let conn = open().map_err(|e| e.to_string())?;
    let lines = chat_store::load_chat_lines_in(&conn, id).map_err(|e| e.to_string())?;
    let places = chat_steps::step_places_in(&conn, id, &lines).map_err(|e| e.to_string())?;
    let at = |line: usize| match uids.get(line).and_then(|u| u.as_ref()) {
        Some(uid) => lines.iter().position(|l| l.0.as_ref() == Some(uid)),
        None => Some(line),
    };
    let made: Vec<(usize, u64)> = made.iter().filter_map(|&(line, entry)| Some((at(line)?, entry))).collect();
    let mut file = crate::ai_undo_file::open_at(&crate::ai_undo_file::path())?;
    crate::ai_undo_file::save_steps_in(&mut file, id, &places, &made)
}

/// The changes the steps of chat `id` made, by their line; none when
/// they can't be read (what's kept stays: a save only adds to it).
fn load_step_entries(id: i64, lines: &[(Option<String>, ChatLine)]) -> HashMap<usize, u64> {
    let p = crate::ai_undo_file::path();
    if !crate::ai_journal::file_on() || !p.exists() || !lines.iter().any(|l| l.1.text.starts_with(crate::live_steps::TOOL_PREFIX)) {
        return HashMap::new();
    }
    let read = || {
        let places = open().and_then(|c| chat_steps::step_places_in(&c, id, lines)).map_err(|e| e.to_string())?;
        crate::ai_undo_file::steps_in(&crate::ai_undo_file::open_at(&p)?, id, &places)
    };
    read().inspect_err(|e| eprintln!("which changes the steps made couldn't be read: {e}")).unwrap_or_default()
}

/// The changes the steps of all kept chats made. A deleted chat has none,
/// nor has a step that can't be surely told (`ai_undo_file::steps_in`).
pub fn kept_step_entries() -> Result<std::collections::HashSet<u64>, String> {
    let p = crate::ai_undo_file::path();
    let mut out = std::collections::HashSet::new();
    if !crate::ai_journal::file_on() || !p.exists() {
        return Ok(out);
    }
    let file = crate::ai_undo_file::open_at(&p)?;
    let with_steps = crate::ai_undo_file::chats_in(&file)?;
    if with_steps.is_empty() {
        return Ok(out);
    }
    let lib = open().map_err(|e| e.to_string())?;
    for c in list_chats_in(&lib).map_err(|e| e.to_string())?.into_iter().filter(|c| with_steps.contains(&c.id)) {
        let lines = chat_store::load_chat_lines_in(&lib, c.id).map_err(|e| e.to_string())?;
        let places = chat_steps::step_places_in(&lib, c.id, &lines).map_err(|e| e.to_string())?;
        out.extend(crate::ai_undo_file::steps_in(&file, c.id, &places)?.into_values());
    }
    Ok(out)
}

/// The steps of chat `id` that open something or made a change, by their place in `lines`
/// (as `load_chat_with_uids` gave them). `None`: they couldn't be read,
/// so what's kept must stay (`save_step_notes` would put these in place).
pub fn load_step_notes(id: i64, lines: &[Line], uids: &[Option<String>]) -> Option<HashMap<usize, Step>> {
    let with: Vec<(Option<String>, ChatLine)> = to_store(lines).into_iter().enumerate().map(|(i, l)| (uids.get(i).cloned().flatten(), l)).collect();
    let kept = open().and_then(|c| chat_steps::step_notes_in(&c, id, &with)).inspect_err(|e| eprintln!("what the steps open couldn't be read: {e}")).ok()?;
    let mut steps: HashMap<usize, Step> = kept
        .into_iter()
        .filter_map(|k| {
            let tool = crate::live_steps::tool_of(lines.get(k.line)?)?;
            let mut notes = k.notes.iter().map(|u| Uid::from(u.as_str()));
            let opens = if k.found { Opens::Found(notes.collect()) } else { Opens::Note(notes.next()?) };
            Some((k.line, Step::stored(tool, opens)))
        })
        .collect();
    for (line, entry) in load_step_entries(id, &with) {
        let Some(tool) = lines.get(line).and_then(crate::live_steps::tool_of) else { continue };
        steps.entry(line).or_insert_with(|| Step::stored(tool, Opens::Nothing)).journal = Some(entry);
    }
    Some(steps)
}

/// The uids of the notes `ids` of `lib`, in their order, but for any not
/// saved yet. By number and link name: a number alone could be another
/// note's in the file by now.
pub fn note_uids(lib: &Library, ids: &[DocId]) -> Vec<Uid> {
    let mut out = Vec::new();
    with_conn(|c| {
        let Ok(mut q) = c.prepare_cached("SELECT uid FROM cards WHERE id = ?1 AND (slug = ?2 OR slug = '') AND uid != ''") else { return };
        out = ids.iter().filter_map(|&id| q.query_row(params![id.0 as i64, lib.slug(id)?], |r| r.get::<_, String>(0)).ok()).map(Uid::from).collect();
    });
    out
}

/// Every note's number now, by its uid.
pub fn notes_by_uid_in(conn: &Connection) -> rusqlite::Result<HashMap<String, DocId>> {
    conn.prepare_cached("SELECT uid, id FROM cards WHERE uid != ''")?.query_map([], |r| Ok((r.get(0)?, DocId(r.get::<_, i64>(1)? as u64))))?.collect()
}

#[cfg(test)] // the app loads and saves with uids (`load_chat_with_uids`, `save_chat_lines`)
/// Save a chat: a new one (`id` None) or over an existing one, its lines
/// replaced, in one transaction; `updated` becomes now. Returns its id.
pub fn save_chat(id: Option<i64>, title: &str, lines: &[Line]) -> rusqlite::Result<i64> {
    let mut conn = open()?;
    save_chat_in(&mut conn, id, title, lines, now())
}

/// A phone's line from the relay (2b), taken into its chat under the
/// phone's uid and clock time (`take_relay_line_in`): the chat's id.
pub fn take_relay_line(chat: &str, line: &str, text: &str, hlc: &str) -> rusqlite::Result<Result<i64, chat_store::RelayRefusal>> {
    chat_store::take_relay_line_in(&mut open()?, chat, line, text, hlc, learning_skills_store::now_ms())
}

/// Rename a chat (its `updated` is left alone, so it keeps its place).
pub fn rename_chat(id: i64, title: &str) -> rusqlite::Result<()> {
    rename_chat_in(&open()?, id, title)
}

/// Delete a chat and its lines.
pub fn delete_chat(id: i64) -> rusqlite::Result<()> {
    let mut conn = open()?;
    delete_chat_in(&mut conn, id)?;
    forget_last_ai_of_deleted();
    Ok(())
}

fn list_chats_in(conn: &Connection) -> rusqlite::Result<Vec<ChatSummary>> {
    chat_store::list_chats_in(conn)
}

#[cfg(test)]
fn load_chat_in(conn: &Connection, id: i64) -> rusqlite::Result<Vec<Line>> {
    Ok(chat_store::load_chat_in(conn, id)?.into_iter().map(|l| line_from(&l.kind, l.text)).collect())
}

fn save_chat_in(
    conn: &mut Connection,
    id: Option<i64>,
    title: &str,
    lines: &[Line],
    now: i64,
) -> rusqlite::Result<i64> {
    chat_store::save_chat_in(conn, id, title, &to_store(lines), now)
}

fn rename_chat_in(conn: &Connection, id: i64, title: &str) -> rusqlite::Result<()> {
    chat_store::rename_chat_in(conn, id, title)
}

fn delete_chat_in(conn: &mut Connection, id: i64) -> rusqlite::Result<()> {
    chat_store::delete_chat_in(conn, id)
}

#[cfg(test)]
mod chat_tests {
    use super::*;

    /// A fresh database in the system temp directory (never the real
    /// library), removed when dropped.
    struct TempDb {
        path: PathBuf,
        conn: Connection,
    }

    impl TempDb {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "learning-skills-chat-test-{}-{name}.db",
                std::process::id()
            ));
            let _ = fs::remove_file(&path);
            let conn = Connection::open(&path).unwrap();
            chat_schema(&conn).unwrap();
            TempDb { path, conn }
        }
    }

    impl Drop for TempDb {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.path);
            // And any copy the chats migration made of it.
            let name = self.path.file_name().unwrap().to_string_lossy().to_string();
            if let Ok(dir) = fs::read_dir(self.path.parent().unwrap()) {
                for e in dir.flatten() {
                    if e.file_name().to_string_lossy().starts_with(&format!("{name}.pre-chat-session-")) {
                        let _ = fs::remove_file(e.path());
                    }
                }
            }
        }
    }

    #[test]
    fn migration_adds_the_session_column_once_with_a_backup() {
        let path = std::env::temp_dir().join(format!("learning-skills-chat-test-{}-migrate.db", std::process::id()));
        let _ = fs::remove_file(&path);
        let dir = path.parent().unwrap().to_path_buf();
        let stem = path.file_name().unwrap().to_str().unwrap().to_string();
        let backups = || -> Vec<PathBuf> {
            fs::read_dir(&dir)
                .unwrap()
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.file_name().unwrap().to_str().unwrap().starts_with(&format!("{stem}.pre-chat-session-")))
                .collect()
        };
        for b in backups() {
            let _ = fs::remove_file(b);
        }
        // An old chats table, without the column, holding a chat.
        {
            let c = Connection::open(&path).unwrap();
            c.execute_batch(
                "CREATE TABLE chats (id INTEGER PRIMARY KEY, title TEXT NOT NULL, created INTEGER NOT NULL, updated INTEGER NOT NULL);
                 INSERT INTO chats(id, title, created, updated) VALUES (7, 'old', 1, 1);",
            )
            .unwrap();
        }
        let c = Connection::open(&path).unwrap();
        chat_schema(&c).unwrap();
        assert_eq!(backups().len(), 1, "backed up before migrating");
        // The backup is the old table, as it was.
        let old = Connection::open(&backups()[0]).unwrap();
        let cols: i64 = old
            .query_row("SELECT count(*) FROM pragma_table_info('chats') WHERE name = 'claude_session'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(cols, 0);
        // The chat is kept, with no session yet; one can be set and read.
        assert_eq!(chat_store::chat_session_in(&c, 7), None);
        chat_store::set_chat_session_in(&c, 7, Some("abc")).unwrap();
        assert_eq!(chat_store::chat_session_in(&c, 7).as_deref(), Some("abc"));
        assert_eq!(list_chats_in(&c).unwrap()[0].title, "old");
        // Again: nothing more to do, no second backup.
        chat_schema(&c).unwrap();
        assert_eq!(backups().len(), 1);
        for b in backups() {
            let _ = fs::remove_file(b);
        }
        drop(c);
        let _ = fs::remove_file(&path);
    }

    fn lines() -> Vec<Line> {
        vec![
            Line::User("What is a B-tree?".into()),
            Line::System("→ search".into()),
            Line::Assistant("A balanced search tree…".into()),
        ]
    }

    fn kinds(ls: &[Line]) -> Vec<(&'static str, String)> {
        ls.iter().map(|l| { let (k, t) = line_kind(l); (k, t.to_string()) }).collect()
    }

    #[test]
    fn save_new_then_load_round_trips() {
        let mut db = TempDb::new("roundtrip");
        let id = save_chat_in(&mut db.conn, None, "What is a B-tree?", &lines(), 100).unwrap();
        assert_eq!(kinds(&load_chat_in(&db.conn, id).unwrap()), kinds(&lines()));
        let list = list_chats_in(&db.conn).unwrap();
        assert_eq!(
            list,
            vec![ChatSummary { id, title: "What is a B-tree?".into(), created: 100, updated: 100 }]
        );
    }

    #[test]
    fn save_existing_replaces_lines_and_bumps_updated() {
        let mut db = TempDb::new("replace");
        let id = save_chat_in(&mut db.conn, None, "t", &lines(), 100).unwrap();
        let shorter = vec![Line::User("only".into())];
        let again = save_chat_in(&mut db.conn, Some(id), "t2", &shorter, 200).unwrap();
        assert_eq!(again, id);
        assert_eq!(kinds(&load_chat_in(&db.conn, id).unwrap()), kinds(&shorter));
        let c = &list_chats_in(&db.conn).unwrap()[0];
        assert_eq!((c.title.as_str(), c.created, c.updated), ("t2", 100, 200));
    }

    #[test]
    fn saving_a_deleted_id_makes_a_new_chat() {
        let mut db = TempDb::new("gone");
        let id = save_chat_in(&mut db.conn, None, "t", &lines(), 100).unwrap();
        delete_chat_in(&mut db.conn, id).unwrap();
        let new_id = save_chat_in(&mut db.conn, Some(id), "t", &lines(), 300).unwrap();
        assert_eq!(list_chats_in(&db.conn).unwrap().len(), 1);
        assert_eq!(load_chat_in(&db.conn, new_id).unwrap().len(), 3);
    }

    #[test]
    fn list_is_newest_updated_first() {
        let mut db = TempDb::new("order");
        let a = save_chat_in(&mut db.conn, None, "a", &lines(), 100).unwrap();
        let b = save_chat_in(&mut db.conn, None, "b", &lines(), 200).unwrap();
        save_chat_in(&mut db.conn, Some(a), "a", &lines(), 300).unwrap();
        let ids: Vec<i64> = list_chats_in(&db.conn).unwrap().iter().map(|c| c.id).collect();
        assert_eq!(ids, vec![a, b]);
    }

    #[test]
    fn delete_removes_chat_and_its_lines_only() {
        let mut db = TempDb::new("delete");
        let a = save_chat_in(&mut db.conn, None, "a", &lines(), 100).unwrap();
        let b = save_chat_in(&mut db.conn, None, "b", &lines(), 200).unwrap();
        delete_chat_in(&mut db.conn, a).unwrap();
        assert!(load_chat_in(&db.conn, a).unwrap().is_empty());
        assert_eq!(load_chat_in(&db.conn, b).unwrap().len(), 3);
        assert_eq!(list_chats_in(&db.conn).unwrap().len(), 1);
    }

    #[test]
    fn rename_keeps_updated() {
        let mut db = TempDb::new("rename");
        let id = save_chat_in(&mut db.conn, None, "old", &lines(), 100).unwrap();
        rename_chat_in(&db.conn, id, "new").unwrap();
        let c = &list_chats_in(&db.conn).unwrap()[0];
        assert_eq!((c.title.as_str(), c.updated), ("new", 100));
    }

    #[test]
    fn schema_is_idempotent() {
        let db = TempDb::new("schema");
        chat_schema(&db.conn).unwrap();
        chat_schema(&db.conn).unwrap();
    }

    #[test]
    fn a_shut_library_is_never_opened_for_writing() {
        // Refused before any file is touched (this never reaches the real
        // library: `open` returns at the gate).
        set_library_error(Some("test: unreadable".into()));
        let got = open();
        set_library_error(None);
        let e = got.err().expect("open() refused while the library is shut").to_string();
        assert!(e.contains("nothing is written") && e.contains("test: unreadable"), "{e}");
    }

    /// Every row of the chat tables, as text: what's stored, column by
    /// column.
    fn dump(c: &Connection) -> String {
        let mut out = String::new();
        let mut q = c.prepare("SELECT id, title, created, updated, claude_session FROM chats ORDER BY id").unwrap();
        let rows = q
            .query_map([], |r| Ok(format!("chat {}|{}|{}|{}|{:?}\n", r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?, r.get::<_, Option<String>>(4)?)))
            .unwrap();
        for r in rows {
            out.push_str(&r.unwrap());
        }
        let mut q = c.prepare("SELECT chat_id, seq, kind, text FROM chat_lines ORDER BY chat_id, seq").unwrap();
        let rows = q
            .query_map([], |r| Ok(format!("line {}|{}|{}|{}\n", r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?)))
            .unwrap();
        for r in rows {
            out.push_str(&r.unwrap());
        }
        let schema: Vec<String> = c
            .prepare("SELECT sql FROM sqlite_master WHERE name IN ('chats', 'chat_lines') ORDER BY name")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        out.push_str(&schema.join("\n"));
        out
    }

    /// What's stored, row by row and in the tables' own SQL, is exactly
    /// what the code wrote before the chat tables moved into the store
    /// (step 8a0): the text below was taken from that code.
    #[test]
    fn the_stored_rows_are_exactly_as_before() {
        let mut db = TempDb::new("golden");
        let a = save_chat_in(&mut db.conn, None, "What is a B-tree?", &lines(), 100).unwrap();
        let b = save_chat_in(&mut db.conn, None, "", &[Line::Error("boom".into()), Line::User("你好 🙂\n  two".into())], 200).unwrap();
        let c = save_chat_in(&mut db.conn, None, "gone", &lines(), 300).unwrap();
        save_chat_in(&mut db.conn, Some(a), "What is a B-tree?", &[Line::User("again".into())], 400).unwrap();
        rename_chat_in(&db.conn, b, "Renamed").unwrap();
        chat_store::set_chat_session_in(&db.conn, a, Some("sess-1")).unwrap();
        delete_chat_in(&mut db.conn, c).unwrap();
        assert_eq!(dump(&db.conn), GOLDEN, "{}", dump(&db.conn));
    }

    const GOLDEN: &str = "chat 1|What is a B-tree?|100|400|Some(\"sess-1\")\nchat 2|Renamed|200|200|None\nline 1|0|user|again\nline 2|0|error|boom\nline 2|1|user|你好 🙂\n  two\nCREATE TABLE chat_lines (\n          chat_id INTEGER NOT NULL,\n          seq     INTEGER NOT NULL,\n          kind    TEXT NOT NULL,\n          text    TEXT NOT NULL,\n          PRIMARY KEY (chat_id, seq)\n        )\nCREATE TABLE chats (\n          id      INTEGER PRIMARY KEY,\n          title   TEXT NOT NULL,\n          created INTEGER NOT NULL,\n          updated INTEGER NOT NULL\n        , claude_session TEXT)";

    #[test]
    fn title_is_first_user_message_on_one_line_max_60_chars() {
        let long = "x".repeat(80);
        let ls = vec![
            Line::System("hi".into()),
            Line::User(format!("  first\n  line {long}")),
            Line::User("second".into()),
        ];
        let t = chat_title(&ls);
        assert!(t.starts_with("first line xxx"));
        assert_eq!(t.chars().count(), 60);
        assert_eq!(chat_title(&[Line::User("你好 🙂".into())]), "你好 🙂");
        assert_eq!(chat_title(&[Line::Assistant("no user".into())]), "");
    }
}

/// `<db>.lock`, next to the database.
pub(crate) fn lock_path(db: &Path) -> PathBuf {
    let mut name = db.file_name().unwrap_or_default().to_os_string();
    name.push(".lock");
    db.with_file_name(name)
}

/// Why the library's lock couldn't be had.
#[derive(Debug)]
pub enum NoLock {
    /// Someone has it: another copy of the app, or an AI tool call made
    /// while the app was closed.
    Held,
    /// The lock file can't be made or locked here (a folder that can't be
    /// written, a disk without locks).
    Cant(std::io::Error),
}

/// The library's lock, for its one writer: the app while it runs, or the
/// MCP server for one call. The system's own lock on the lock file, held
/// while the returned file lives and gone with its process, however that
/// ends. Alone: an app from before 1.0 has it shared, which keeps this out
/// too.
pub fn hold_app_lock(db: &Path) -> Result<std::fs::File, NoLock> {
    if let Some(dir) = db.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(lock_path(db)).map_err(NoLock::Cant)?;
    match f.try_lock() {
        Ok(()) => Ok(f),
        Err(std::fs::TryLockError::WouldBlock) => Err(NoLock::Held),
        Err(std::fs::TryLockError::Error(e)) if e.kind() == std::io::ErrorKind::Interrupted => Err(NoLock::Held),
        Err(std::fs::TryLockError::Error(e)) => Err(NoLock::Cant(e)),
    }
}
