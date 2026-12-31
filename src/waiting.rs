//! Questions sent while the AI is busy: they wait under the running
//! answer, in the order they were sent, and the next goes by itself when
//! an answer has finished well. Otherwise all are held until Send.
//!
//! They aren't part of the chat: no history, no sync, no Copy Chat. Kept on
//! this Mac only, in `waiting/` beside the library (left out of backups):
//! `waiting.json` with each one's words, the note that was open, the notes
//! and selections it asks about and its files' names, and a copy of each
//! file. They go with their question (sent, changed, removed), with their
//! chat, and a note deleted for good takes its title and text out of them.

use crate::app::{Provider, Workspace};
use crate::ask_about::About;
use crate::attachments::{Handed, Kind};
use crate::chat::Chat;
use crate::design::{color, icon, shape};
use gpui::prelude::FluentBuilder;
use gpui::*;
use learning_skills_core::DocId;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

pub const FOLDER: &str = "waiting";
const LIST: &str = "waiting.json";
/// A chat that isn't saved yet.
const UNSAVED: i64 = -1;
/// A file whose note is gone doesn't wait, and isn't sent.
const NOTE_GONE: &str = "A file here came from a note that was deleted, so it was taken out.";
const NO_PICTURES: &str = "The AI you chose can\u{2019}t see pictures here.";
/// One is being changed in another window: the files there are the chat's.
const CHANGED_ELSEWHERE: &str = "You\u{2019}re changing a waiting question in another window. Finish that first.";
/// A list that couldn't be read is kept under this name.
const ASIDE: &str = "waiting-unreadable-";
/// What a note deleted for good is called here.
const GONE: &str = "Deleted note";

/// Why a question doesn't go by itself.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Held {
    Stopped,
    Failed,
    Limit,
    /// Another AI was chosen: its name.
    Switched(String),
    Live,
    /// A note it asks about can't be sent: which, and why.
    Note(String),
    /// From before a quit, or another chat was opened.
    Kept,
}

impl Held {
    pub fn words(&self, live: bool) -> String {
        let why = match self {
            Held::Stopped => "You stopped. ".to_string(),
            Held::Failed => "That didn\u{2019}t work. ".into(),
            Held::Limit => "Limit reached. ".into(),
            Held::Switched(name) => format!("You chose {name}. "),
            Held::Live if live => "Live is on. ".into(),
            Held::Note(why) => format!("{why} "),
            Held::Live | Held::Kept => String::new(),
        };
        format!("{why}Not sent yet.")
    }
}

/// A file that waits with its question: its copy in `waiting/`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct KeptFile {
    pub name: String,
    pub kind: Kind,
    pub size: u64,
    pub pages: Option<u32>,
    /// The uid of the note it was given from.
    pub from: Option<String>,
    file: String,
}

impl KeptFile {
    fn path(&self) -> PathBuf {
        folder().join(&self.file)
    }

    fn drop_copy(&self) {
        let _ = std::fs::remove_file(self.path());
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Question {
    pub id: u64,
    pub words: String,
    /// The note open when it was written.
    pub note: Option<String>,
    pub about: Vec<About>,
    pub files: Vec<KeptFile>,
    pub held: Option<Held>,
    /// It's in a message field now, being changed.
    pub changing: bool,
}

#[derive(Default)]
struct Store {
    /// The folder it was read from (a test has its own).
    at: Option<PathBuf>,
    chats: BTreeMap<i64, Vec<Question>>,
    last: u64,
}

thread_local! {
    /// Used on the main thread alone.
    static STORE: RefCell<Store> = RefCell::default();
}

fn folder() -> PathBuf {
    crate::persistence::app_dir().join(FOLDER)
}

fn kind_word(k: Kind) -> &'static str {
    match k {
        Kind::Pdf => "pdf",
        Kind::Picture(mime) => mime,
        Kind::Svg => "svg",
        Kind::Text => "text",
    }
}

fn kind_named(s: &str) -> Option<Kind> {
    Some(match s {
        "pdf" => Kind::Pdf,
        "svg" => Kind::Svg,
        "text" => Kind::Text,
        "image/png" => Kind::Picture("image/png"),
        "image/jpeg" => Kind::Picture("image/jpeg"),
        "image/gif" => Kind::Picture("image/gif"),
        "image/webp" => Kind::Picture("image/webp"),
        _ => return None,
    })
}

fn question_json(q: &Question) -> Value {
    json!({
        "words": q.words,
        "note": q.note,
        "about": q.about.iter().map(|a| json!({ "uid": a.uid, "title": a.title, "part": a.part })).collect::<Vec<_>>(),
        "files": q.files.iter().map(|f| json!({ "name": f.name, "kind": kind_word(f.kind), "size": f.size, "pages": f.pages, "from": f.from, "file": f.file })).collect::<Vec<_>>(),
    })
}

fn question_of(v: &Value, id: u64) -> Option<Question> {
    let text = |v: &Value| v.as_str().map(str::to_string);
    let about = v["about"].as_array()?.iter().map(|a| Some(About { uid: text(&a["uid"])?, title: text(&a["title"])?, part: text(&a["part"]), links: None })).collect::<Option<_>>()?;
    let files = v["files"]
        .as_array()?
        .iter()
        .map(|f| {
            // One name of ours, never a path.
            let file = f["file"].as_str().filter(|n| uuid::Uuid::try_parse(n).is_ok())?;
            Some(KeptFile {
                name: crate::attachments::clean_name(f["name"].as_str()?),
                kind: kind_named(f["kind"].as_str()?)?,
                size: f["size"].as_u64()?,
                pages: f["pages"].as_u64().and_then(|p| p.try_into().ok()),
                from: text(&f["from"]),
                file: file.to_string(),
            })
        })
        .collect::<Option<_>>()?;
    Some(Question { id, words: text(&v["words"])?, note: text(&v["note"]), about, files, held: Some(Held::Kept), changing: false })
}

impl Store {
    /// What's kept, read once; copies nothing names any more are removed.
    fn load(at: PathBuf) -> Store {
        let mut s = Store { at: Some(at.clone()), ..Default::default() };
        let text = match std::fs::read(at.join(LIST)) {
            Ok(t) => t,
            Err(e) => {
                // (Unreadable isn't empty: its files stay.)
                let _ = std::fs::remove_file(at.join(format!("{LIST}.new")));
                if e.kind() == std::io::ErrorKind::NotFound {
                    s.sweep();
                } else {
                    let _ = std::fs::rename(at.join(LIST), at.join(format!("{ASIDE}{}.json", crate::persistence::now())));
                    eprintln!("learning-skills-app: the waiting questions couldn't be opened: {e}");
                }
                return s;
            }
        };
        // Whole, or not at all: one that can't be read is never dropped.
        let mut last = 0;
        let read = serde_json::from_slice::<Value>(&text).ok().filter(|v| v["version"] == 1).and_then(|v| {
            let mut one = |q: &Value| {
                last += 1;
                question_of(q, last)
            };
            v["chats"]
                .as_object()?
                .iter()
                .map(|(chat, list)| Some((chat.parse::<i64>().ok()?, list.as_array()?.iter().map(&mut one).collect::<Option<Vec<_>>>()?)))
                .collect::<Option<BTreeMap<_, _>>>()
        });
        s.last = last;
        if let Some(chats) = read {
            s.chats = chats;
        } else {
            // Kept aside, never written over.
            let _ = std::fs::rename(at.join(LIST), at.join(format!("{ASIDE}{}.json", crate::persistence::now())));
            eprintln!("learning-skills-app: the waiting questions couldn't be read");
            return s;
        }
        s.sweep();
        s
    }

    fn sweep(&self) {
        let Some(at) = &self.at else { return };
        // (A list kept aside names files too.)
        if !asides(at).is_empty() {
            return;
        }
        let named: HashSet<&str> = self.chats.values().flatten().flat_map(|q| &q.files).map(|f| f.file.as_str()).collect();
        for d in std::fs::read_dir(at).into_iter().flatten().flatten() {
            let name = d.file_name().to_string_lossy().into_owned();
            if uuid::Uuid::try_parse(&name).is_ok() && !named.contains(name.as_str()) {
                let _ = std::fs::remove_file(d.path());
            }
        }
    }

    fn write(&self) {
        let Some(at) = &self.at else { return };
        let chats: serde_json::Map<String, Value> =
            self.chats.iter().filter(|(id, l)| **id != UNSAVED && !l.is_empty()).map(|(id, l)| (id.to_string(), l.iter().map(question_json).collect())).collect();
        let list = at.join(LIST);
        let done = if chats.is_empty() {
            match std::fs::remove_file(&list) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            }
        } else {
            make_folder().and_then(|()| {
                let new = at.join(format!("{LIST}.new"));
                write_private(&new, json!({ "version": 1, "chats": chats }).to_string().as_bytes())?;
                std::fs::rename(&new, &list)
            })
        };
        if let Err(e) = done {
            eprintln!("learning-skills-app: the waiting questions couldn't be saved: {e}");
        }
    }
}

fn asides(at: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(at).into_iter().flatten().flatten().filter(|d| d.file_name().to_string_lossy().starts_with(ASIDE)).map(|d| d.path()).collect()
}

/// A note is deleted for good: a list kept aside may have its text, and
/// the files it names may be that note's.
pub(crate) fn forget_asides() {
    let lists = asides(&folder());
    if lists.is_empty() {
        return;
    }
    let mut old = String::new();
    for p in lists {
        old += &String::from_utf8_lossy(&std::fs::read(&p).unwrap_or_default());
        let _ = std::fs::remove_file(p);
    }
    let named: HashSet<String> = with(|s| s.chats.values().flatten().flat_map(|q| &q.files).map(|f| f.file.clone()).collect());
    for d in std::fs::read_dir(folder()).into_iter().flatten().flatten() {
        let name = d.file_name().to_string_lossy().into_owned();
        if uuid::Uuid::try_parse(&name).is_ok() && old.contains(&name) && !named.contains(&name) {
            let _ = std::fs::remove_file(d.path());
        }
    }
}

fn make_folder() -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    let at = folder();
    if !at.exists() {
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&at)?;
        crate::ai_undo_file::exclude_from_backups(&at);
    }
    Ok(())
}

fn write_private(p: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new().create(true).truncate(true).write(true).mode(0o600).open(p)?;
    f.write_all(bytes)?;
    f.sync_all()
}

/// `from` at `to` too: the same copy under a second name where that can be.
pub(crate) fn link(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::hard_link(from, to).or_else(|_| std::fs::copy(from, to).map(drop))
}

fn with<T>(f: impl FnOnce(&mut Store) -> T) -> T {
    let at = folder();
    STORE.with_borrow_mut(|s| {
        if s.at.as_ref() != Some(&at) {
            *s = Store::load(at);
        }
        f(s)
    })
}

/// `f` on the questions, then they're saved if it says they changed.
fn change(f: impl FnOnce(&mut BTreeMap<i64, Vec<Question>>) -> bool) -> bool {
    with(|s| {
        let changed = f(&mut s.chats);
        if changed {
            s.chats.retain(|_, l| !l.is_empty());
            s.write();
        }
        changed
    })
}

/// Tests: as after a restart.
#[cfg(test)]
pub(crate) fn forget_memory() {
    STORE.with_borrow_mut(|s| *s = Store::default());
}

pub(crate) fn of(chat: i64) -> Vec<Question> {
    with(|s| s.chats.get(&chat).cloned().unwrap_or_default())
}

fn edit(id: u64, f: impl FnOnce(&mut Question)) -> bool {
    with(|s| s.chats.values_mut().flatten().find(|q| q.id == id).map(f).is_some())
}

/// Question `at` of `list` lost its file: it says so and waits for him, and
/// those after it don't go ahead of it.
fn hold_from(list: &mut [Question], at: usize) {
    list[at].held = Some(Held::Note(NOTE_GONE.into()));
    for q in list[at + 1..].iter_mut().filter(|q| q.held.is_none()) {
        q.held = Some(Held::Kept);
    }
}

/// Question `id` goes (sent or removed), with its files.
fn remove(id: u64) {
    change(|chats| {
        chats.values_mut().any(|l| match l.iter().position(|q| q.id == id) {
            Some(i) => {
                l.remove(i).files.iter().for_each(KeptFile::drop_copy);
                true
            }
            None => false,
        })
    });
}

/// Chat `id` was deleted.
pub(crate) fn chat_deleted(id: i64) {
    change(|chats| chats.remove(&id).map(|l| l.iter().flat_map(|q| &q.files).for_each(KeptFile::drop_copy)).is_some());
}

/// Those of chats that aren't there any more (deleted on another device).
/// `open`: the one showing, which may not be listed yet.
pub(crate) fn prune(open: Option<i64>) {
    if with(|s| s.chats.is_empty()) {
        return;
    }
    let Ok(there) = crate::persistence::open().and_then(|c| learning_skills_store::chat::list_chats_in(&c)) else { return };
    let gone: Vec<i64> = with(|s| s.chats.keys().copied().filter(|&id| id != UNSAVED && Some(id) != open && !there.iter().any(|c| c.id == id)).collect());
    gone.into_iter().for_each(chat_deleted);
}

/// Notes deleted for good: their titles, their text and files given from
/// them leave the questions. His own words stay. `gone` gets a slug: a
/// question knows its notes by that, not by the uid in the library.
pub(crate) fn forget_notes(gone: impl Fn(&str) -> bool) {
    change(|chats| {
        let mut changed = false;
        for list in chats.values_mut() {
            let mut lost = Vec::new();
            for (at, q) in list.iter_mut().enumerate() {
                for a in q.about.iter_mut().filter(|a| gone(&a.uid) && (a.part.is_some() || a.title != GONE)) {
                    (a.title, a.part) = (GONE.into(), None);
                    changed = true;
                }
                if matches!(&q.held, Some(Held::Note(why)) if why != NOTE_GONE) {
                    q.held = Some(Held::Kept);
                }
                let files = q.files.len();
                q.files.retain(|f| {
                    let goes = f.from.as_deref().is_some_and(&gone);
                    if goes {
                        f.drop_copy();
                        changed = true;
                    }
                    !goes
                });
                // It doesn't go by itself without its file.
                if q.files.len() < files {
                    lost.push(at);
                }
            }
            lost.into_iter().for_each(|at| hold_from(list, at));
        }
        changed
    });
}

/// `forget_notes` for the notes with these uids. (A deleted one's slug is
/// in `note_sync`.)
pub(crate) fn forget_notes_of(uids: &[String]) {
    if uids.is_empty() || with(|s| s.chats.is_empty()) {
        return;
    }
    let mut slugs = HashSet::new();
    let mut read = Ok(());
    crate::persistence::with_conn(|c| read = slugs_of(c, uids, &mut slugs));
    if let Err(e) = read {
        eprintln!("learning-skills-app: the waiting questions couldn't drop a deleted note: {e}");
    }
    forget_notes(|slug| slugs.contains(slug));
}

/// (An old slug may be another note's by now: then it isn't this one's.)
fn slugs_of(conn: &rusqlite::Connection, uids: &[String], out: &mut HashSet<String>) -> rusqlite::Result<()> {
    let mut q = conn.prepare_cached("SELECT slug FROM cards WHERE uid = ?1 AND slug != '' UNION SELECT slug FROM note_sync n WHERE uid = ?1 AND slug != '' AND NOT EXISTS (SELECT 1 FROM cards c WHERE c.slug = n.slug AND c.uid IS NOT ?1)")?;
    for uid in uids {
        for slug in q.query_map([uid], |r| r.get(0))? {
            out.insert(slug?);
        }
    }
    Ok(())
}

/// `forget_notes` for every note the library hasn't.
pub(crate) fn forget_missing_notes() {
    if with(|s| s.chats.is_empty()) {
        return;
    }
    let mut there = None;
    let slugs = |c: &rusqlite::Connection| c.prepare_cached("SELECT slug FROM cards")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<HashSet<String>>>();
    crate::persistence::with_conn(|c| there = slugs(c).ok());
    if let Some(there) = there {
        forget_notes(|slug| !there.contains(slug));
    }
}

impl Chat {
    fn waiting_key(&self) -> i64 {
        self.current_chat.unwrap_or(UNSAVED)
    }

    /// The questions that wait in this chat, in their order.
    pub(crate) fn waiting(&self) -> Vec<Question> {
        of(self.waiting_key())
    }

    /// All of them held: the one that's next doesn't go by itself.
    pub(crate) fn hold_waiting(&self, why: Held) {
        with(|s| {
            for q in s.chats.get_mut(&self.waiting_key()).into_iter().flatten() {
                let newer = matches!((&q.held, &why), (Some(Held::Switched(_)), Held::Switched(_)));
                if q.held.is_none() || newer {
                    q.held = Some(why.clone());
                }
            }
        });
    }

    /// The chat was saved for the first time, as `id`.
    pub(crate) fn waiting_saved_as(&self, id: i64) {
        change(|chats| chats.remove(&UNSAVED).map(|l| chats.entry(id).or_default().extend(l)).is_some());
    }

    /// The files waiting for the next message, taken out of the list with
    /// their copies. None of them, if one can't be kept.
    fn take_files(&mut self, cx: &App) -> Result<Vec<KeptFile>, String> {
        let Some(list) = self.attachments.as_mut() else { return Ok(Vec::new()) };
        let files: Vec<Handed> = list.waiting().cloned().collect();
        let uid = |id| crate::shared::get(cx).and_then(|s| s.read(cx).library.slug(id).map(str::to_string));
        // Given from a note that's gone since: not kept again.
        let gone: Vec<usize> = files.iter().filter(|f| f.from_note.is_some_and(|id| uid(id).is_none())).map(|f| f.n).collect();
        if !gone.is_empty() {
            gone.into_iter().for_each(|n| list.remove(n));
            return Err(NOTE_GONE.into());
        }
        let mut kept: Vec<KeptFile> = Vec::new();
        for f in &files {
            let k = KeptFile {
                name: f.name.clone(),
                kind: f.kind,
                size: f.size,
                pages: f.pages,
                from: f.from_note.and_then(uid),
                file: uuid::Uuid::new_v4().simple().to_string(),
            };
            if make_folder().and_then(|()| link(f.copy(), &k.path())).is_err() {
                k.drop_copy();
                kept.iter().for_each(KeptFile::drop_copy);
                return Err(crate::attachments::CANT_OPEN.into());
            }
            kept.push(k);
        }
        files.iter().for_each(|f| list.remove(f.n));
        Ok(kept)
    }

    /// Kept files in the list again, for the next message: their numbers,
    /// and why, where one couldn't be (the others are).
    fn put_files(&mut self, files: &[KeptFile], cx: &mut Context<Self>) -> (Vec<usize>, Vec<String>) {
        let (mut put, mut whys) = (Vec::new(), Vec::new());
        for f in files {
            let from: Option<DocId> = f.from.as_ref().and_then(|uid| crate::shared::get(cx)?.read(cx).library.id_for_slug(uid));
            let there = match from {
                None if f.from.is_some() => Err(NOTE_GONE.to_string()),
                Some(id) if crate::quiz::locked(id) => Err(crate::chat_files::NOTE_LOCKED.to_string()),
                _ => self.files(),
            };
            match there.and_then(|l| l.adopt(&f.name, f.kind, f.size, f.pages, from, &f.path())) {
                Ok(n) => put.push(n),
                Err(e) => {
                    if !whys.contains(&e) {
                        whys.push(e);
                    }
                    continue;
                }
            }
            if f.kind == Kind::Pdf && f.pages.is_none() {
                self.count_pages(*put.last().expect("just put"), cx);
            }
        }
        (put, whys)
    }

    /// `q` sent, with its own files; those in the message field stay there.
    fn start_waiting(&mut self, q: &Question, about: Vec<(crate::ai_lock::OpenNote, Option<String>)>, screen: Option<String>, cx: &mut Context<Self>) -> Result<(), ()> {
        let draft: Vec<usize> = self.attachments.as_ref().map(|l| l.waiting().map(|f| f.n).collect()).unwrap_or_default();
        let (own, whys) = self.put_files(&q.files, cx);
        // Never without one of its files.
        if !whys.is_empty() {
            own.into_iter().for_each(|n| self.remove_file(n));
            return Err(());
        }
        if let Some(l) = self.attachments.as_mut() {
            l.set_sent(&draft, true);
        }
        let started = self.start_about(about, q.words.clone(), q.note.clone(), screen, cx).map(drop).map_err(drop);
        if let Some(l) = self.attachments.as_mut() {
            l.set_sent(&draft, false);
        }
        if started.is_err() {
            own.into_iter().for_each(|n| self.remove_file(n));
        }
        started
    }

    /// How the run that ends now went: what waits is held, unless well.
    pub(crate) fn hold_unless_well(&mut self) {
        let limit = std::mem::take(&mut self.hit_limit);
        if self.live_run() {
            return self.hold_waiting(Held::Live);
        }
        use crate::agent_panel::Line;
        let since = self.agent_log.iter().rev().take_while(|l| !matches!(l, Line::User(_)));
        let (mut failed, mut answered) = (false, false);
        for l in since {
            failed |= matches!(l, Line::Error(_));
            answered |= matches!(l, Line::Assistant(t) if !t.is_empty()) || crate::live_steps::tool_of(l).is_some();
        }
        if failed || !answered {
            self.hold_waiting(if limit { Held::Limit } else { Held::Failed });
        }
    }
}

/// A waiting question in this window's message field, and what was being
/// typed there before.
pub(crate) struct Changing {
    id: u64,
    words: String,
    about: Vec<About>,
    files: Vec<KeptFile>,
    /// Its own files' numbers in the chat's list.
    own: Vec<usize>,
    /// How often the chat's files had been dropped (a lock's cut).
    dropped: u64,
}

impl Workspace {
    /// The message in the field waits for its turn; the field is empty.
    pub(crate) fn wait_in_line(&mut self, cx: &mut Context<Self>) {
        // One was locked or deleted since: it says so, as Send does.
        if self.about_now(cx).is_err() {
            return;
        }
        let live = self.any_live(cx);
        let words = self.agent_text(cx);
        let note = self.current_uid(cx);
        let about = self.asking_about.clone();
        let taken = self.chat.update(cx, |c, cx| {
            let files = c.take_files(cx)?;
            // Asked in the iPhone's chat: it stays shown.
            c.phone_chat_kept |= c.phone_turn;
            let key = c.waiting_key();
            with(|s| {
                s.last += 1;
                s.chats.entry(key).or_default().push(Question { id: s.last, words, note, about, files, held: live.then_some(Held::Live), changing: false });
                s.write();
            });
            cx.notify();
            Ok::<_, String>(())
        });
        if let Err(why) = taken {
            return self.chat.update(cx, |c, cx| {
                c.file_refusals.push(why);
                cx.notify();
            });
        }
        self.empty_the_field(cx);
        // It's seen to arrive.
        self.sent.let_go();
        self.agent_follow = true;
        self.agent_scroll.scroll_to_bottom();
        cx.notify();
    }

    fn empty_the_field(&mut self, cx: &mut Context<Self>) {
        self.set_agent_text("", cx);
        self.dictations.sent();
        self.asking_about.clear();
    }

    /// The next one goes, if nothing runs and it isn't held. Asked by every
    /// window when the chat changed: the first sends it.
    /// `pressed`: by Send just now, so it's shown as a message sent from the
    /// field is; one that goes by itself moves nothing.
    pub(crate) fn send_waiting(&mut self, pressed: bool, cx: &mut Context<Self>) {
        let c = self.chat.read(cx);
        let Some(q) = c.waiting().into_iter().find(|q| q.held.is_none()) else { return };
        // The one being changed keeps its place: later ones wait for it.
        if q.changing || c.busy() || c.phone_turn || c.quiz.is_some() || c.provider == Provider::Nobody {
            return;
        }
        if self.any_live(cx) {
            return self.hold_waiting(Held::Live, cx);
        }
        // About a note that can't be sent now: never without it.
        let mut about = Vec::new();
        let asked = q.about.iter().map(|a| (&a.uid, &a.title, Some(a.part.clone())));
        let given = q.files.iter().filter_map(|f| Some((f.from.as_ref()?, &f.name, None)));
        for (uid, title, part) in asked.chain(given) {
            let why = match crate::app::prompt_note(uid, self.lib(cx)) {
                Some(n @ crate::ai_lock::OpenNote::Shown { .. }) => {
                    about.extend(part.map(|p| (n, p)));
                    continue;
                }
                Some(crate::ai_lock::OpenNote::Locked) => "is locked from AI now",
                _ => "was deleted",
            };
            return self.hold_waiting(Held::Note(format!("\u{201C}{title}\u{201D} {why}.")), cx);
        }
        // Nor a picture to an AI that can't see it.
        if self.chat.read(cx).provider != Provider::Claude && q.files.iter().any(|f| matches!(f.kind, Kind::Picture(_) | Kind::Svg)) {
            return self.hold_waiting(Held::Note(NO_PICTURES.into()), cx);
        }
        // Nor with the words of a link to a note that's locked since.
        if let Some(why) = q.about.iter().find_map(|a| crate::ask_about::locked_link(self.lib(cx), a)) {
            return self.hold_waiting(Held::Note(format!("{why}.")), cx);
        }
        // Nor without the note that was open. (Locked since: it goes as Send
        // has it, and the AI hears only that it's locked.)
        let open_gone = q.note.as_ref().is_some_and(|uid| matches!(crate::app::prompt_note(uid, self.lib(cx)), None | Some(crate::ai_lock::OpenNote::None)));
        if open_gone {
            return self.hold_waiting(Held::Note("The note that was open was deleted.".into()), cx);
        }
        // They may have grown since.
        if self.too_long(&about, q.note.as_deref(), cx) {
            return self.hold_waiting(Held::Note("Its notes are too long now.".into()), cx);
        }
        // What's on screen is his question's only while its note is open.
        let screen = self.on_screen(cx).filter(|_| self.current_uid(cx) == q.note);
        if self.chat.update(cx, |c, cx| c.start_waiting(&q, about, screen, cx)).is_err() {
            return self.hold_waiting(Held::Failed, cx);
        }
        remove(q.id);
        if pressed { self.message_went(None, cx) } else { self.waiting_went(cx) }
        let me = cx.entity_id();
        crate::shared::for_other_windows(cx, me, |ws, _, cx| ws.waiting_went(cx));
    }

    fn hold_waiting(&mut self, why: Held, cx: &mut Context<Self>) {
        self.chat.update(cx, |c, cx| {
            c.hold_waiting(why);
            cx.notify();
        });
    }

    /// Send, under the held ones: they go in their order, the first now or
    /// after the answer that runs.
    pub(crate) fn release_waiting(&mut self, cx: &mut Context<Self>) {
        if self.chat.read(cx).provider == Provider::Nobody {
            return self.choose_first(cx);
        }
        self.chat.update(cx, |c, cx| {
            with(|s| s.chats.get_mut(&c.waiting_key()).into_iter().flatten().for_each(|q| q.held = None));
            cx.notify();
        });
        self.send_waiting(true, cx);
    }

    pub(crate) fn remove_waiting(&mut self, id: u64, cx: &mut Context<Self>) {
        remove(id);
        self.chat.update(cx, |_, cx| cx.notify());
    }

    /// "Change": question `id` in the message field, what was being typed
    /// there put aside.
    pub(crate) fn change_waiting(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        // One at a time, in whichever window: the files are the chat's.
        if self.changed_elsewhere(cx) {
            return;
        }
        self.settle_change(cx);
        // Words still to come would land in it.
        if self.dictation.is_some() || self.dictations.waiting() {
            return self.stop_dictation(cx);
        }
        let c = self.chat.read(cx);
        let (quiz, dropped) = (c.quiz.is_some(), c.files_dropped);
        let Some(q) = c.waiting().into_iter().find(|q| q.id == id && !q.changing).filter(|_| !quiz) else { return };
        // (In another window too: what's said there would take its files.)
        if self.any_live(cx) {
            return self.editor.update(cx, |ed, cx| ed.show_notice("Stop Live first.".into(), cx));
        }
        let files = self.chat.update(cx, |c, cx| {
            let aside = c.take_files(cx)?;
            // One that can't be there is said; the rest can be changed.
            let (own, whys) = c.put_files(&q.files, cx);
            c.file_refusals = whys;
            Ok((aside, own))
        });
        let (files, own) = match files {
            Ok(f) => f,
            Err(why) => {
                return self.chat.update(cx, |c, cx| {
                    c.file_refusals.push(why);
                    cx.notify();
                });
            }
        };
        self.changing = Some(Changing {
            id,
            words: self.agent_text(cx),
            about: std::mem::replace(&mut self.asking_about, q.about),
            files,
            own,
            dropped,
        });
        edit(id, |q| q.changing = true);
        self.set_agent_text(&q.words, cx);
        self.focus_agent(window, cx);
        self.chat.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    /// Send while one is being changed: it's back in its place, as it is in
    /// the field now.
    pub(crate) fn put_change_back(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.changing.as_ref().map(|c| c.id) else { return };
        if self.about_now(cx).is_err() {
            return;
        }
        let files = match self.chat.update(cx, |c, cx| c.take_files(cx)) {
            Ok(f) => f,
            Err(why) => {
                return self.chat.update(cx, |c, cx| {
                    c.file_refusals.push(why);
                    cx.notify();
                });
            }
        };
        self.save_change(id, Some(files), cx);
        self.end_change(cx);
    }

    /// A question is being changed in another window, and this one says so:
    /// a message from here would take its files, or those put aside there.
    pub(crate) fn changed_elsewhere(&mut self, cx: &mut Context<Self>) -> bool {
        let (me, mut there) = (cx.entity_id(), false);
        crate::shared::for_other_windows(cx, me, |ws, _, _| there |= ws.changing.is_some());
        if there {
            self.editor.update(cx, |ed, cx| ed.show_notice(CHANGED_ELSEWHERE.into(), cx));
        }
        there
    }

    /// The change under way in this window is kept and over: something else
    /// is about to use the field.
    pub(crate) fn settle_change(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.changing.as_ref().map(|c| c.id) else { return };
        // (Another chat's by now: its files aren't in the list any more.)
        let own = self.changing.as_ref().map(|c| c.own.clone()).unwrap_or_default();
        let mut lost = false;
        let files = if self.changing_here(cx) {
            self.chat.update(cx, |c, cx| {
                // (Again: one whose note is gone is out of the list then.)
                let took = c.take_files(cx).or_else(|why| {
                    lost = why == NOTE_GONE;
                    c.take_files(cx)
                });
                let took = took.ok();
                if took.is_none() {
                    // It keeps those it had: they go with nothing else.
                    own.iter().for_each(|&n| c.remove_file(n));
                }
                took
            })
        } else {
            None
        };
        self.save_change(id, files, cx);
        if lost {
            with(|s| {
                for list in s.chats.values_mut() {
                    if let Some(at) = list.iter().position(|q| q.id == id) {
                        hold_from(list, at);
                    }
                }
            });
        }
        self.end_change(cx);
    }

    /// The question being changed is in the chat that's shown.
    fn changing_here(&self, cx: &App) -> bool {
        self.changing.as_ref().is_some_and(|was| self.chat.read(cx).waiting().iter().any(|q| q.id == was.id))
    }

    /// Question `id` as the field has it now. `files`: none, and it keeps
    /// those it had.
    fn save_change(&mut self, id: u64, files: Option<Vec<KeptFile>>, cx: &mut Context<Self>) {
        // A lock's cut emptied the list: that took nothing out of it.
        let cut = self.changing.as_ref().is_some_and(|was| was.dropped != self.chat.read(cx).files_dropped);
        let (words, mut about) = (self.agent_text(cx), self.asking_about.clone());
        // The note open now, if the one it was asked with is gone.
        let now = self.current_uid(cx);
        let there = |uid: &String| self.lib(cx).id_for_slug(uid).is_some();
        change(|chats| match chats.values_mut().flatten().find(|q| q.id == id) {
            Some(q) => {
                match files {
                    Some(files) if cut => q.files.extend(files),
                    Some(files) => std::mem::replace(&mut q.files, files).iter().for_each(KeptFile::drop_copy),
                    None => {}
                }
                if !words.trim().is_empty() {
                    q.words = words;
                }
                if q.note.as_ref().is_some_and(|uid| !there(uid)) {
                    q.note = now;
                }
                // Deleted since: as it's kept, which has nothing of a note
                // that was deleted for good (`forget_notes`).
                for a in about.iter_mut().filter(|a| !there(&a.uid)) {
                    match q.about.iter().find(|k| k.uid == a.uid && (k.part == a.part || k.part.is_none())) {
                        Some(k) => *a = k.clone(),
                        None => (a.title, a.part) = (GONE.into(), None),
                    }
                }
                q.about = about;
                true
            }
            None => {
                files.iter().flatten().for_each(KeptFile::drop_copy);
                false
            }
        });
    }

    /// Esc: it stays as it was.
    pub(crate) fn cancel_change(&mut self, cx: &mut Context<Self>) {
        let Some(was) = &self.changing else { return };
        // (Handed over since: those stay, for the next message.)
        let own = was.own.clone();
        self.chat.update(cx, |c, _| own.into_iter().for_each(|n| c.remove_file(n)));
        self.end_change(cx);
    }

    /// The field as it was before the change.
    fn end_change(&mut self, cx: &mut Context<Self>) {
        let here = self.changing_here(cx);
        let Some(was) = self.changing.take() else { return };
        edit(was.id, |q| q.changing = false);
        // A Send that waited for its last words isn't the draft's.
        self.dictations.send = false;
        self.set_agent_text(&was.words, cx);
        self.asking_about = was.about;
        self.chat.update(cx, |c, cx| {
            // (Another chat now, or a lock's cut: they went with the rest.)
            if here && c.files_dropped == was.dropped {
                let (_, whys) = c.put_files(&was.files, cx);
                c.file_refusals.extend(whys);
            }
            cx.notify();
        });
        was.files.iter().for_each(KeptFile::drop_copy);
        cx.notify();
    }

    /// Another chat is shown: a change under way there is kept and over.
    /// (The same one again, as a question from the iPhone does: it goes on.)
    pub(crate) fn change_left_behind(&mut self, cx: &mut Context<Self>) {
        if !self.changing_here(cx) {
            self.settle_change(cx);
        }
    }

    /// The window closes: the question stays as it was, and the files put
    /// aside are the chat's again.
    pub(crate) fn drop_change(&mut self, cx: &mut App) {
        let here = self.changing_here(cx);
        let Some(was) = self.changing.take() else { return };
        edit(was.id, |q| q.changing = false);
        self.chat.update(cx, |c, cx| {
            if here && c.files_dropped == was.dropped {
                was.own.iter().for_each(|&n| c.remove_file(n));
                let (_, whys) = c.put_files(&was.files, cx);
                c.file_refusals.extend(whys);
            }
            cx.notify();
        });
        was.files.iter().for_each(KeptFile::drop_copy);
    }
}

/// The questions that wait, for the transcript's end.
pub(crate) fn rows(ws: &Workspace, cx: &mut Context<Workspace>) -> Vec<AnyElement> {
    let c = ws.chat.read(cx);
    let list = c.waiting();
    let (quiz, provider) = (c.quiz.is_some(), c.provider);
    let last_held = list.iter().rposition(|q| q.held.is_some());
    let mut out = Vec::new();
    for (i, q) in list.iter().enumerate() {
        out.push(row(ws, i, q, quiz, cx));
        if let Some(why) = q.held.as_ref().filter(|_| Some(i) == last_held) {
            // While Live is on nothing here is sent.
            let live = *why == Held::Live && ws.live_somewhere(cx);
            let blocked = crate::helper_check::shown(&ws.helper, provider).send_blocked();
            out.push(
                div()
                    .debug_selector(|| "waiting-held".into())
                    .pt(px(8.))
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_end()
                    .gap(px(8.))
                    .text_size(px(shape::ui_small()))
                    .text_color(color::muted_foreground())
                    .child(div().min_w_0().child(why.words(live)))
                    .when(!live && !quiz, |d| {
                        let send = crate::design::button::button("waiting-send", "Send", crate::design::button::Kind::Primary, blocked.is_none())
                            .when(blocked.is_none(), |b| b.on_click(cx.listener(|ws, _, _, cx| ws.release_waiting(cx))));
                        d.child(crate::agent_click::control(send, cx))
                    })
                    .into_any_element(),
            );
        }
    }
    out
}

fn row(ws: &Workspace, i: usize, q: &Question, quiz: bool, cx: &mut Context<Workspace>) -> AnyElement {
    let id = q.id;
    let mine = |name: &'static str, words: String| {
        div()
            .max_w_full()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(4.))
            .text_size(px(shape::ui_small()))
            .child(div().flex_none().child(icon(name, 12., color::muted_foreground())))
            .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(words))
    };
    let files = q.files.iter().map(|f| mine(if matches!(f.kind, Kind::Picture(_) | Kind::Svg) { "image" } else { "file-text" }, f.name.clone()));
    let notes = q.about.iter().map(|a| {
        let title = ws.title_now(a, cx);
        mine(if a.part.is_some() { "message-circle" } else { "file-text" }, a.part.as_deref().map_or_else(|| title.clone(), |p| crate::ask_about::part_label(&title, p)))
    });
    let with: Vec<_> = files.chain(notes).collect();
    let under = div().debug_selector(move || format!("waiting-under-{i}")).pt(px(2.)).flex().items_center().text_size(px(shape::ui_small())).text_color(color::muted_foreground());
    let under = if q.changing {
        under.child(div().px(px(6.)).child("You\u{2019}re changing this one"))
    } else {
        under
            .child(div().px(px(6.)).child("Waiting"))
            .when(!quiz, |d| {
                d.child(crate::agent_panel::word_button("Change", ("waiting-change", id as usize), "Change this question".into(), cx, move |ws, window, cx| ws.change_waiting(id, window, cx)).debug_selector(move || format!("waiting-change-{i}")))
            })
            .child(crate::agent_panel::word_button("Remove", ("waiting-remove", id as usize), "Remove this question".into(), cx, move |ws, _, cx| ws.remove_waiting(id, cx)).debug_selector(move || format!("waiting-remove-{i}")))
    };
    div()
        .pt(px(16.))
        .w_full()
        .flex()
        .flex_col()
        .items_end()
        .child(
            div()
                .debug_selector(move || format!("waiting-{i}"))
                .max_w(relative(0.85))
                .min_w_0()
                // The sent one's room round the words, less the border: it
                // doesn't jump when it's sent.
                .px(px(crate::sent_prompt::PAD_X - 1.))
                .py(px(crate::sent_prompt::PAD_Y + crate::editor::render::plain_margin() - 1.))
                .rounded(px(12.))
                .border_1()
                .border_color(color::waiting_edge())
                .text_size(px(crate::editor::text::COMPACT_SIZE))
                .line_height(px(crate::editor::text::COMPACT_LINE))
                .text_color(color::muted_foreground())
                .flex()
                .flex_col()
                .child(div().min_w_0().child(q.words.clone()))
                .when(!with.is_empty(), |d| d.child(div().pt(px(4.)).flex().flex_col().children(with))),
        )
        .child(under)
        .into_any_element()
}

#[cfg(test)]
#[path = "waiting_tests.rs"]
mod tests;
