//! Publish…: a note and everything under it, as a pack
//! (`docs/design/packs-in-the-apps.md` §3 and §7, mocks 8, 9, 9b and 9c).
//!
//! Two steps in one sheet. The details: title, description, subject,
//! exam, language, tags, the licence, and the author's name the first
//! time. Then the check of what will be public: the notes, the pictures,
//! the links that point out of the pack, what's left out, and what the
//! scan found. A key in a link or a path on a computer must be taken out
//! (the server refuses them); an email, a phone number, a bank number or
//! a username must be taken out or kept, one by one; and the author ticks
//! that it's theirs to share. Only then does Publish turn on.
//!
//! The pack is built on the main thread, reading only. Publish builds it
//! again: if the notes, or which are locked from AI, changed since the
//! check, it's checked again and not sent, so what's sent is always what
//! was checked. The upload runs in the background.
//!
//! A note locked from AI is private by intent: one in the pack is asked
//! about, and a link to one outside it shows "a linked note" unless the
//! author says its title may show. The locks are read from the database
//! at each check, never from the badges; if they can't be read, nothing
//! is published.

use crate::account_client::AccountState;
use crate::app::Workspace;
use crate::design::text_field::{TextField, TextFieldEvent};
use crate::design::{Pointer, color, dialog, icon, shape};
use crate::packs_download::{plural, show_toast};
use crate::packs_ui::backend;
use gpui::prelude::FluentBuilder;
use gpui::*;
use learning_skills_core::{DocId, Library};
use learning_skills_net::packs::{PackError, Published};
use learning_skills_packs::{Built, FindingKind, Hidden, Meta};
use std::collections::{HashMap, HashSet};

actions!(packs_publish, [ClosePublish]);

const CONTEXT: &str = "PacksPublish";

/// `meta`: the name shown on the packs this Mac publishes.
pub const AUTHOR_KEY: &str = "packs.author";

/// The languages offered: code, name.
const LANGUAGES: &[(&str, &str)] = &[("en", "English"), ("nl", "Dutch"), ("fr", "French"), ("de", "German"), ("es", "Spanish")];

pub fn init(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", ClosePublish, Some(CONTEXT))]);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Step {
    Details,
    Check,
}

struct Fields {
    title: Entity<TextField>,
    description: Entity<TextField>,
    exam: Entity<TextField>,
    tags: Entity<TextField>,
    /// Asked only until a name is saved, and again when it may be what
    /// wasn't accepted (`publish_ask_name`).
    author: Option<Entity<TextField>>,
}

/// One thing the scan found, as shown.
struct Shown {
    /// Taken out before publishing (the server refuses it).
    block: bool,
    /// "Brackets, line 1: a path on a computer"
    label: String,
    text: String,
    /// The note to show; `None` for the pack's own details.
    doc: Option<DocId>,
    /// Which finding it is, across checks: kept stays kept.
    id: (String, usize, String),
}

struct Checked {
    hash: String,
    notes: Vec<String>,
    pictures: usize,
    /// "Factorising → Quadratic formula"
    links_out: Vec<String>,
    /// "1 recording and 2 attached files", if anything.
    not_included: Option<String>,
    findings: Vec<Shown>,
    /// The notes locked from AI that the pack links to, outside it.
    locked_links: Vec<LockedLink>,
    /// The notes in the pack that are locked from AI, each asked about.
    locked: HashSet<DocId>,
}

/// The packs on their way to the server, by number: the app's, not a
/// window's, which can close.
#[derive(Default)]
struct Uploads {
    now: HashMap<u64, Sending>,
    /// How many there have been.
    count: u64,
}

impl Global for Uploads {}

/// Whether notes under `root` are being sent as a pack now.
fn sending(root: DocId, cx: &App) -> bool {
    cx.try_global::<Uploads>().is_some_and(|u| u.now.values().any(|s| s.root == root))
}

/// Whether the try remembered under `key` is still being sent.
fn on_its_way(key: &str, cx: &App) -> bool {
    cx.try_global::<Uploads>().is_some_and(|u| u.now.values().any(|s| s.key == key))
}

/// A pack on its way to the server: what's needed once it's there, as it
/// was when it left, whatever the sheet shows by then.
struct Sending {
    /// Its entry until the server answers (`remember_unsure`).
    key: String,
    root: DocId,
    /// The notes in it.
    notes: Vec<DocId>,
    /// Those locked from AI when it left: asked about, and kept.
    locked: HashSet<DocId>,
    meta: Meta,
    update: bool,
}

/// A link out to a note locked from AI: hidden unless its title may show.
struct LockedLink {
    doc: DocId,
    title: String,
    /// The author said yes: the link shows its text.
    shown: bool,
}

impl Checked {
    /// The same pack, with the same things asked about: what was agreed
    /// to for `self` holds for `other`.
    fn same_as(&self, other: &Checked) -> bool {
        let asked = |c: &Checked| -> (Vec<_>, Vec<_>) { (c.findings.iter().map(|f| f.id.clone()).collect(), c.locked_links.iter().map(|l| (l.doc, l.shown)).collect()) };
        self.hash == other.hash && asked(self) == asked(other)
    }
}

/// What the sheet says above its footer, if anything.
struct Notice {
    text: String,
    retry: bool,
    sign_in: bool,
    /// The server's own text behind Copy Details, when it isn't shown.
    details: Option<String>,
}

impl Notice {
    fn plain(text: impl Into<String>) -> Notice {
        Notice { text: text.into(), retry: false, sign_in: false, details: None }
    }
}

pub struct PublishSheet {
    root: DocId,
    root_title: String,
    step: Step,
    f: Fields,
    subject: String,
    language: String,
    licence: String,
    check: Option<Checked>,
    /// An update of this pack (My packs' Publish an update…), not a new one.
    into: Option<String>,
    kept: HashSet<(String, usize, String)>,
    /// The notes locked from AI whose titles may show in links to them.
    titles_shown: HashSet<DocId>,
    permission: bool,
    busy: bool,
    /// The upload it waits for (`Uploads`), while busy.
    sending: Option<u64>,
    notice: Option<Notice>,
    /// The field with a word a public pack can't have (its name in `Meta`).
    bad_field: Option<String>,
    pub(crate) focus: FocusHandle,
    _events: Vec<Subscription>,
}

/// `meta` key: what was published as pack `id`, and from which notes.
fn published_key(id: &str) -> String {
    format!("packs.published.{id}")
}

/// Remember that pack `id` came from `root`, with `meta`, and which notes
/// (their slugs) were in it (this Mac only).
pub fn remember_published(id: &str, root: DocId, notes: &[String], meta: &Meta) {
    let v = serde_json::json!({
        "root": root.0, "notes": notes, "title": meta.title, "description": meta.description, "subject": meta.subject,
        "exam": meta.exam, "language": meta.language, "tags": meta.tags, "licence": meta.licence,
    });
    crate::persistence::write_meta(&published_key(id), &v.to_string());
}

/// `meta` keys: one try at sending a pack, by its note and the time, from
/// before it goes until the server answers. It stays if no answer comes
/// (the app quit, the network went), as the pack may be online, until My
/// packs shows it (`settle_unsure`) or `UNSURE_FOR` is over. Not under
/// `published_key`: an older build takes everything there for online.
const UNSURE_KEY: &str = "packs.sent-from.";

/// How long, in seconds, a pack without an answer is remembered: 30 days.
const UNSURE_FOR: i64 = 30 * 86_400;

/// Remember that the notes under `root` (their slugs) are sent as a pack
/// with this title and hash, or as an update of `into`: its key.
fn remember_unsure(root: DocId, notes: &[String], title: &str, sha256: &str, into: Option<&str>) -> String {
    let key = format!("{UNSURE_KEY}{}.{}", root.0, learning_skills_store::now_ms());
    let v = serde_json::json!({ "root": root.0, "notes": notes, "title": title, "sha256": sha256, "into": into, "at": crate::persistence::now() });
    crate::persistence::write_meta(&key, &v.to_string());
    key
}

/// The packs sent without an answer, by key; those past `UNSURE_FOR` are
/// dropped here.
fn unsure_in(conn: &rusqlite::Connection) -> Vec<(String, serde_json::Value)> {
    let read = || -> rusqlite::Result<Vec<(String, String)>> {
        let mut stmt = conn.prepare("SELECT key, value FROM meta WHERE substr(key, 1, length(?1)) = ?1")?;
        stmt.query_map([UNSURE_KEY], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
    };
    let now = crate::persistence::now();
    let mut out = Vec::new();
    for (key, value) in read().unwrap_or_default() {
        let v = serde_json::from_str::<serde_json::Value>(&value).ok();
        match v.filter(|v| v.get("at").and_then(|a| a.as_i64()).is_some_and(|at| now.saturating_sub(at) < UNSURE_FOR)) {
            Some(v) => out.push((key, v)),
            None => {
                let _ = conn.execute("DELETE FROM meta WHERE key = ?", [&key]);
            }
        }
    }
    out
}

/// Forget the tries that `which` picks, by key and entry.
fn forget_unsure(which: impl Fn(&str, &serde_json::Value) -> bool) {
    crate::persistence::with_conn(|c| {
        for (key, _) in unsure_in(c).into_iter().filter(|(k, v)| which(k, v)) {
            let _ = c.execute("DELETE FROM meta WHERE key = ?", [&key]);
        }
    });
}

/// Which of the account's packs are one sent without an answer, by hash:
/// `settle_unsure` wants their facts.
pub(crate) fn unsure_among(mine: &[learning_skills_net::packs::MyPack]) -> Vec<String> {
    let mut shas = HashSet::new();
    crate::persistence::with_conn(|c| shas = unsure_in(c).iter().filter_map(|(_, v)| v.get("sha256")?.as_str().map(str::to_string)).collect());
    mine.iter().filter(|p| p.sha256.as_ref().is_some_and(|s| shas.contains(s))).map(|p| p.id.clone()).collect()
}

/// `notes` and those remembered as pack `id`'s: published from other notes
/// with just the same words, it's one pack, and both are in it.
fn with_recorded(id: &str, mut notes: Vec<String>) -> Vec<String> {
    let v = crate::persistence::read_meta(&published_key(id)).and_then(|v| serde_json::from_str::<serde_json::Value>(&v).ok());
    for n in v.as_ref().and_then(|v| v.get("notes")?.as_array()).into_iter().flatten().filter_map(|n| n.as_str()) {
        if !notes.iter().any(|m| m == n) {
            notes.push(n.to_string());
        }
    }
    notes
}

/// A pack that's online, sent from here without an answer: remembered as
/// published, as if the answer had come. Not one still being sent, whose
/// answer may come. The note a new pack came from.
pub(crate) fn settle_unsure(pack: &learning_skills_net::packs::Detail, cx: &App) -> Option<DocId> {
    let its = |v: &serde_json::Value| v.get("sha256").and_then(|s| s.as_str()) == Some(pack.sha256.as_str());
    let mut found = None;
    crate::persistence::with_conn(|c| found = unsure_in(c).into_iter().find(|(k, v)| its(v) && !on_its_way(k, cx)));
    let (_, v) = found?;
    let root = DocId(v.get("root")?.as_u64()?);
    let new = v.get("into").is_none_or(|i| i.is_null());
    let notes: Vec<String> = v.get("notes").and_then(|n| n.as_array()).map(|n| n.iter().filter_map(|s| s.as_str().map(str::to_string)).collect()).unwrap_or_default();
    let meta = Meta {
        title: pack.title.clone(),
        description: pack.description.clone(),
        subject: pack.subject.clone(),
        exam: pack.exam.clone(),
        language: pack.language.clone(),
        tags: pack.tags.clone(),
        licence: pack.licence.clone(),
        author: pack.author.clone(),
    };
    let notes = if new { with_recorded(&pack.id, notes) } else { notes };
    remember_published(&pack.id, root, &notes, &meta);
    if crate::persistence::read_meta(AUTHOR_KEY).is_none_or(|a| a.is_empty()) {
        crate::persistence::write_meta(AUTHOR_KEY, &meta.author);
    }
    forget_unsure(|k, v| its(v) && !on_its_way(k, cx));
    new.then_some(root)
}

/// Pack `id`'s notes in this library and what was sent last, if it was
/// published from this Mac and its notes are still here.
pub(crate) fn published_from_here(lib: &Library, id: &str) -> Option<(DocId, serde_json::Value)> {
    let v: serde_json::Value = serde_json::from_str(&crate::persistence::read_meta(&published_key(id))?).ok()?;
    let root = DocId(v.get("root")?.as_u64()?);
    lib.contains(root).then_some((root, v))
}

/// Pack `id` isn't online any more: locking its notes says nothing of it.
/// `sha256`: its latest version's, if the server said.
pub(crate) fn forget_published(id: &str, sha256: Option<&str>) {
    crate::persistence::write_meta(&published_key(id), "");
    let text = |v: &serde_json::Value, k: &str| v.get(k).and_then(|s| s.as_str()).map(str::to_string);
    forget_unsure(|_, v| text(v, "into").as_deref() == Some(id) || (sha256.is_some() && text(v, "sha256").as_deref() == sha256));
}

/// A pack published from this Mac that a note is in.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PublishedPack {
    pub id: String,
    pub title: String,
    /// It isn't the note itself that's in it, but notes under it.
    pub under: bool,
    /// Sent without an answer, under this key: it may be online. `id` is
    /// the pack it updates, or empty.
    pub unsure: Option<String>,
}

/// Without those being sent now: a lock during that is said once it's
/// over (`locked_meanwhile`).
pub(crate) fn not_on_its_way(mut packs: Vec<PublishedPack>, cx: &App) -> Vec<PublishedPack> {
    packs.retain(|p| p.unsure.as_ref().is_none_or(|k| !on_its_way(k, cx)));
    packs
}

/// The packs published from this Mac that hold note `id`, then those that
/// hold only notes under it, then those that may be online; each by title. By the notes each was sent
/// with, wherever they are now; a pack remembered before those were
/// kept goes by its root's branch today.
pub(crate) fn published_with_in(conn: &rusqlite::Connection, lib: &Library, id: DocId) -> Vec<PublishedPack> {
    let prefix = published_key("");
    let rows = || -> rusqlite::Result<Vec<(String, String)>> {
        let mut stmt = conn.prepare("SELECT key, value FROM meta WHERE substr(key, 1, length(?1)) = ?1")?;
        stmt.query_map([&prefix], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
    };
    let at_or_under = |mut n: DocId, top: DocId| loop {
        if n == top {
            return true;
        }
        match lib.parent(n) {
            Some(p) => n = p,
            None => return false,
        }
    };
    let known = rows().unwrap_or_default().into_iter().filter_map(|(key, value)| Some((key[prefix.len()..].to_string(), None, serde_json::from_str(&value).ok()?)));
    let unsure = unsure_in(conn).into_iter().map(|(key, v)| (v.get("into").and_then(|i| i.as_str()).unwrap_or_default().to_string(), Some(key), v));
    let mut out: Vec<PublishedPack> = known
        .chain(unsure)
        .filter_map(|(pack, unsure, v): (String, Option<String>, serde_json::Value)| {
            let (inside, under) = match v.get("notes").and_then(|n| n.as_array()) {
                Some(sent) => {
                    let sent: Vec<DocId> = sent.iter().filter_map(|s| lib.id_for_slug(s.as_str()?)).collect();
                    (sent.contains(&id), sent.iter().any(|&n| at_or_under(n, id)))
                }
                None => {
                    let root = DocId(v.get("root")?.as_u64()?);
                    if !lib.contains(root) {
                        return None;
                    }
                    (at_or_under(id, root), at_or_under(root, id))
                }
            };
            (inside || under).then(|| PublishedPack {
                id: pack,
                title: v.get("title").and_then(|t| t.as_str()).unwrap_or("Untitled").to_string(),
                under: !inside,
                unsure,
            })
        })
        .collect();
    out.sort_by_key(|p| (p.unsure.is_some(), p.under, p.title.to_lowercase(), p.id.clone()));
    out
}

fn title_of(lib: &Library, id: DocId) -> String {
    let t = lib.get(id).map(|d| learning_skills_core::format::markdown::strip_markdown(&d.title.text)).unwrap_or_default();
    if t.is_empty() { "Untitled".into() } else { t }
}

/// `root` and everything under it, in the pack's order (a note, then its
/// children, in order): the order of its keys `p1`, `p2`, ….
fn subtree(lib: &Library, root: DocId) -> Vec<DocId> {
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        out.push(id);
        stack.extend(lib.children(id).iter().rev().copied());
    }
    out
}

fn blocks_publish(k: FindingKind) -> bool {
    matches!(k, FindingKind::TokenLink | FindingKind::LocalPath)
}

fn looks_like_email(s: &str) -> bool {
    s.split_once('@').is_some_and(|(a, b)| !a.is_empty() && b.contains('.'))
}

fn read(f: &Entity<TextField>, cx: &App) -> String {
    f.read(cx).text().trim().to_string()
}

impl PublishSheet {
    /// The server found a word in a line everyone sees: back to the
    /// details, with that `field` marked.
    fn back_to(&mut self, field: Option<String>) {
        if field.is_some() {
            self.step = Step::Details;
            self.check = None;
            self.bad_field = field;
        }
    }

    /// The details as a pack's `Meta`, or what's wrong.
    fn meta(&self, cx: &App) -> Result<Meta, String> {
        let author = match &self.f.author {
            Some(a) => read(a, cx),
            None => crate::persistence::read_meta(AUTHOR_KEY).unwrap_or_default(),
        };
        if author.is_empty() || looks_like_email(&author) {
            return Err("Your name on packs can't be empty or an email address.".into());
        }
        let mut tags: Vec<String> = Vec::new();
        for t in read(&self.f.tags, cx).split(',').map(str::trim).filter(|t| !t.is_empty()) {
            if !tags.iter().any(|x| x.eq_ignore_ascii_case(t)) {
                tags.push(t.to_string());
            }
        }
        if tags.len() > learning_skills_packs::MAX_TAGS {
            return Err(format!("At most {} tags.", learning_skills_packs::MAX_TAGS));
        }
        let exam = read(&self.f.exam, cx);
        let meta = Meta {
            title: read(&self.f.title, cx),
            description: read(&self.f.description, cx),
            subject: self.subject.clone(),
            exam: (!exam.is_empty()).then_some(exam),
            language: self.language.clone(),
            tags,
            licence: self.licence.clone(),
            author,
        };
        if let Some(m) = detail_problem(&meta) {
            return Err(m);
        }
        meta.check().map_err(|e| format!("That can't be published yet: {e}."))?;
        Ok(meta)
    }

    fn open_items(&self) -> (usize, usize) {
        let Some(c) = &self.check else { return (0, 0) };
        let blocks = c.findings.iter().filter(|f| f.block).count();
        let open = c.findings.iter().filter(|f| !f.block && !self.kept.contains(&f.id)).count();
        (blocks, open)
    }
}

/// Said when the locks can't be read: nothing goes out on a guess.
const LOCKS_UNREADABLE: &str = "Couldn't read which notes are locked from AI, so nothing was published. Try again.";

/// The notes locked from AI, from the database now, never the badges'
/// cache (it can be behind). An error, never "none", if the library can't
/// open or its locks can't be read. With the locked notes that were
/// deleted: links still show their words.
fn locked_now(lib: &Library) -> Result<Hidden, String> {
    use crate::ai_lock::{List, ids_in, locked_deleted_in};
    let mut out = Err("the library isn't open".to_string());
    crate::persistence::with_conn(|c| {
        out = (|| {
            let mut locked: HashSet<DocId> = ids_in(c, List::Locked)?.into_iter().collect();
            // A lock holds everything under it, a note whose move there
            // isn't saved yet (a full disk) too.
            if learning_skills_store::ai_marks::moved_in(c).map_err(|e| e.to_string())? {
                let mut under: Vec<DocId> = locked.iter().flat_map(|&id| lib.children(id).iter().copied()).collect();
                while let Some(id) = under.pop() {
                    if locked.insert(id) {
                        under.extend(lib.children(id).iter().copied());
                    }
                }
            }
            let mut hidden = Hidden::default();
            for (slug, title) in locked_deleted_in(c)? {
                hidden.add_gone(&slug, &title);
            }
            // Deleted here, the delete not saved yet.
            for id in locked.iter().filter(|&&id| !lib.contains(id)) {
                let (slug, title): (String, String) = c.query_row("SELECT slug, title FROM cards WHERE id = ?", [id.0 as i64], |r| Ok((r.get(0)?, r.get(1)?))).map_err(|e| e.to_string())?;
                hidden.add_gone(&slug, &title);
            }
            hidden.notes = locked;
            Ok(hidden)
        })();
    });
    out
}

/// Whether `text` has `title` in it as whole words, case ignored.
fn names(text: &str, title: &str) -> bool {
    let (text, title) = (text.to_lowercase(), title.trim().to_lowercase());
    if title.is_empty() {
        return false;
    }
    let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    text.match_indices(&title).any(|(i, t)| !(word(text[..i].chars().next_back()) && word(t.chars().next())) && !(word(text[i + t.len()..].chars().next()) && word(t.chars().next_back())))
}

/// The pack built from the library as it is now, and what the check
/// shows. `titles_shown`: the locked notes outside it whose titles may
/// show in the links to them.
fn check_now(lib: &Library, root: DocId, meta: Meta, titles_shown: &HashSet<DocId>) -> Result<(Checked, Built), Notice> {
    let mut locked = locked_now(lib).map_err(|e| Notice { details: Some(crate::feedback::details("Reading the AI locks", &e)), ..Notice::plain(LOCKS_UNREADABLE) })?;
    let assets = crate::persistence::assets_dir();
    let ids = subtree(lib, root);
    let build = |hidden: &Hidden| learning_skills_packs::build_hiding(lib, root, &assets, meta.clone(), hidden).map_err(|e| Notice::plain(build_failed(&e, ids.len())));
    // With every locked note hidden first: that names the ones linked to.
    // Then without those that may show, until no more are named (one can
    // stand behind another with its title).
    let all = locked.notes.clone();
    let mut locked_links: Vec<LockedLink> = Vec::new();
    let built = loop {
        let built = build(&locked)?;
        for &doc in built.left_out.iter().flat_map(|l| &l.hidden) {
            if !locked_links.iter().any(|l| l.doc == doc) {
                locked_links.push(LockedLink { doc, title: title_of(lib, doc), shown: titles_shown.contains(&doc) });
            }
        }
        let shown = locked_links.iter().filter(|l| l.shown && locked.notes.remove(&l.doc)).count();
        if shown == 0 {
            break built;
        }
    };
    locked.notes = all;
    let m = &built.pack.manifest;
    let note_of = |key: &str| m.notes.iter().position(|n| n.key == key);
    let title_at = |key: &str| note_of(key).map(|i| m.notes[i].title.clone()).unwrap_or_else(|| "The pack's details".into());
    // A locked note (hidden from the assistant) is private by intent:
    // asked about like an email, to keep or take out.
    let locked_items: Vec<Shown> = ids
        .iter()
        .enumerate()
        .filter(|(_, id)| locked.notes.contains(id))
        .map(|(i, &id)| {
            let title = m.notes.get(i).map(|n| n.title.clone()).unwrap_or_default();
            Shown {
                block: false,
                label: format!("\u{201C}{title}\u{201D} is locked from AI, so the assistant can\u{2019}t see it. Publish it anyway?"),
                text: String::new(),
                doc: Some(id),
                // The note's own id: its key is another note's once the
                // order changes, and that one must be asked about.
                id: (format!("locked:{}", id.0), 0, String::new()),
            }
        })
        .collect();
    // The details are typed, or what an earlier version said: they can
    // name a locked note the pack hides.
    let details = [&meta.title, &meta.description].into_iter().chain(&meta.exam).chain(&meta.tags).cloned().collect::<Vec<_>>().join("\n");
    // As shown, and as written: "unit_3_answers" shows without its lines.
    let named_in = |doc: DocId| lib.get(doc).is_some_and(|d| names(&details, &title_of(lib, doc)) || names(&details, &d.title.text));
    let named = locked_links.iter().filter(|l| !l.shown && named_in(l.doc)).map(|l| Shown {
        block: false,
        label: format!("The pack\u{2019}s details name \u{201C}{}\u{201D}, a note locked from AI. Publish them anyway?", l.title),
        text: String::new(),
        doc: None,
        id: (format!("details:{}", l.doc.0), 0, details.clone()),
    });
    // The same for one deleted since.
    let mut gone: Vec<&String> = built.left_out.iter().flat_map(|l| &l.gone).collect();
    gone.sort();
    gone.dedup();
    let strip = learning_skills_core::format::markdown::strip_markdown;
    let named_gone = gone.into_iter().filter(|t| names(&details, &strip(t)) || names(&details, t)).map(|t| Shown {
        block: false,
        label: format!("The pack\u{2019}s details name \u{201C}{}\u{201D}, a deleted note locked from AI. Publish them anyway?", strip(t).trim()),
        text: String::new(),
        doc: None,
        id: (format!("details-gone:{t}"), 0, details.clone()),
    });
    let findings = locked_items
        .into_iter()
        .chain(named)
        .chain(named_gone)
        .chain(learning_skills_packs::scan(&built.pack).into_iter().map(|f| {
            let at = if f.line == 0 { "its title".to_string() } else { format!("line {}", f.line) };
            Shown {
                block: blocks_publish(f.kind),
                label: format!("{}, {at}: {}", title_at(&f.key), f.kind.label()),
                text: f.text.clone(),
                doc: note_of(&f.key).and_then(|i| ids.get(i).copied()),
                id: (f.key, f.line, f.text),
            }
        }))
        .collect();
    let mut links_out = Vec::new();
    let (mut recordings, mut files, mut web) = (0, 0, 0);
    for l in &built.left_out {
        for to in &l.links_out {
            links_out.push(format!("{} \u{2192} {to}", title_at(&l.key)));
        }
        recordings += l.recordings;
        files += l.files + l.columns + l.missing_pictures;
        web += l.web_pictures.len();
    }
    let mut left = Vec::new();
    if recordings > 0 {
        left.push(plural(recordings, "recording"));
    }
    if files > 0 {
        left.push(plural(files, "attached file"));
    }
    if web > 0 {
        left.push(format!("{} from the web (only {})", plural(web, "picture"), if web == 1 { "its link" } else { "their links" }));
    }
    let not_included = match left.as_slice() {
        [] => None,
        [one] => Some(one.clone()),
        [first @ .., last] => Some(format!("{} and {last}", first.join(", "))),
    };
    let checked = Checked {
        hash: m.sha256.clone(),
        notes: m.notes.iter().map(|n| n.title.clone()).collect(),
        pictures: m.pictures.len(),
        links_out,
        not_included,
        findings,
        locked_links,
        locked: ids.iter().copied().filter(|id| locked.notes.contains(id)).collect(),
    };
    Ok((checked, built))
}

/// A refusal or a failure, as the sheet says it.
/// A detail the crate's check would refuse, in the sheet's words with
/// one thing to change; `None` if the crate's check is all that's left.
pub(crate) fn detail_problem(m: &Meta) -> Option<String> {
    use learning_skills_packs::{MAX_DESCRIPTION, MAX_EXAM, MAX_TAG, MAX_TITLE};
    let long = |s: &str, max: usize| s.chars().count() > max;
    let broken = |s: &str| s.chars().any(char::is_control);
    if m.title.trim().is_empty() {
        return Some("Give the pack a title.".into());
    }
    if long(&m.title, MAX_TITLE) {
        return Some(format!("Shorten the title to {MAX_TITLE} characters."));
    }
    if broken(&m.title) {
        return Some("Put the title on one line.".into());
    }
    if long(&m.description, MAX_DESCRIPTION) {
        return Some(format!("Shorten the description to {MAX_DESCRIPTION} characters."));
    }
    if let Some(e) = &m.exam {
        if long(e, MAX_EXAM) {
            return Some(format!("Shorten the exam to {MAX_EXAM} characters."));
        }
        if broken(e) {
            return Some("Put the exam on one line.".into());
        }
    }
    if m.tags.iter().any(|t| long(t, MAX_TAG)) {
        return Some(format!("Shorten each tag to {MAX_TAG} characters."));
    }
    None
}

/// The pack couldn't be built from `notes` notes: what happened and what
/// to do; the crate's own words only for what the sheet can't foresee.
pub(crate) fn build_failed(e: &learning_skills_packs::PackError, notes: usize) -> String {
    use learning_skills_packs::{MAX_NOTES, PackError as B};
    match e {
        B::NoSuchNote => "That note was deleted, so it can't be published.".into(),
        B::TooBig(_) if notes > MAX_NOTES => format!("This branch has {notes} notes, more than a pack may have ({MAX_NOTES}). Publish a smaller branch."),
        e => format!("That can't be published: {e}."),
    }
}

/// A refusal by this Mac's own check before sending, shown as the
/// server's are (a sentence passes through; the crate's text doesn't).
fn own_refusal(message: impl Into<String>) -> PackError {
    PackError::Refused { code: "this_mac".into(), message: message.into() }
}

/// The drawings' check before sending, as what the sheet shows.
pub(crate) fn drawings_refused(e: learning_skills_packs::PackError) -> PackError {
    use learning_skills_packs::{MAX_SVGS, PackError as B};
    match e {
        B::TryLater(_) => PackError::RetryLater,
        B::BadSvg { .. } => own_refusal("One of its drawings can't be shown, so it wasn't published. Take that picture out and publish again."),
        B::TooManySvgs(n) => own_refusal(format!("This pack has {n} drawings, more than a pack may have ({MAX_SVGS}). Take some out, then publish again.")),
        B::TooSlow => own_refusal("Its drawings took too long to check, so it wasn't published. Take some drawings out, then publish again."),
        e => own_refusal(e.to_string()),
    }
}

fn notice_for(e: &PackError) -> Notice {
    let n = |text: &str, retry| Notice { text: text.to_string(), retry, sign_in: false, details: None };
    match e {
        PackError::Offline => n("Can't reach the server. Your notes are fine; try again when you're online.", true),
        PackError::Busy | PackError::RetryLater => n("The pack server is busy. Nothing was sent. Try again in a minute.", true),
        PackError::Limit { which, .. } => match which.as_str() {
            "per_day" => n("You've published the most packs for today. You can publish again tomorrow.", false),
            "packs" => n("You have the most packs one account can have. Unpublish one to publish another.", false),
            _ => n("Your packs use all the space one account has. Unpublish one to make room.", false),
        },
        // The server's own words: they name the word and where it is.
        PackError::Word { message, .. } => n(message, false),
        PackError::PrivateData(m) => n(&format!("The server didn't publish this. {m}"), false),
        PackError::SignedOut => Notice { text: "Sign in to publish. Your sign-in on this Mac ended.".into(), retry: false, sign_in: true, details: None },
        PackError::DisplayName(_) => n("Your name on packs can't be empty or an email address.", false),
        PackError::Refused { code, .. } if code == "stopped" => n("This account can't publish packs. My Packs says why.", false),
        PackError::TooBig(_) => n("This pack is too big to publish. Publish a smaller branch.", false),
        other => Notice { details: crate::packs_view::details(other), ..n(&crate::packs_view::message(other), false) },
    }
}

/// The same when it was sent and nothing says whether it was taken.
fn unsure_notice(e: &PackError, what: &str) -> Notice {
    Notice { text: format!("No clear answer came from the server, so {what} may or may not be published. Try again in a minute."), retry: true, ..notice_for(e) }
}

impl Workspace {
    /// Publish… for `root`: the details, or the draft left by Show.
    pub fn open_publish(&mut self, root: DocId, window: &mut Window, cx: &mut Context<Self>) {
        if !backend(cx).is_some_and(|b| b.server.is_some()) || !self.lib(cx).contains(root) {
            return;
        }
        self.save_current(cx);
        if let Some(mut d) = self.packs.publish_draft.take().filter(|d| d.root == root) {
            d.step = Step::Details;
            d.check = None;
            d.notice = None;
            // Put aside while it was being sent: it may still be.
            d.sending = d.sending.filter(|n| cx.try_global::<Uploads>().is_some_and(|u| u.now.contains_key(n)));
            d.busy = d.sending.is_some();
            window.focus(&d.focus, cx);
            self.packs.publish = Some(d);
            cx.notify();
            return;
        }
        let root_title = title_of(self.lib(cx), root);
        // The pack's title starts from the note's, without the locked notes
        // it names; empty if the locks can't be read.
        let first_title = locked_now(self.lib(cx)).map(|h| learning_skills_packs::shown_title_hiding(self.lib(cx), root, &h)).unwrap_or_default();
        let field = |cx: &mut Context<Self>, text: &str, lines: Option<usize>| {
            cx.new(|cx| {
                let mut f = TextField::new(cx);
                if let Some(n) = lines {
                    f = f.multi_line(n);
                }
                f.set_text(text, cx);
                f
            })
        };
        let f = Fields {
            title: field(cx, &first_title, None),
            description: field(cx, "", Some(4)),
            exam: field(cx, "", None),
            tags: field(cx, "", None),
            author: crate::persistence::read_meta(AUTHOR_KEY).filter(|a| !a.trim().is_empty()).is_none().then(|| field(cx, "", None)),
        };
        let mut events = Vec::new();
        for e in [&f.title, &f.description, &f.exam, &f.tags].into_iter().chain(f.author.as_ref()) {
            events.push(cx.subscribe_in(e, window, Self::publish_typed));
        }
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.packs.publish = Some(PublishSheet {
            root,
            root_title,
            step: Step::Details,
            f,
            subject: "other".into(),
            language: "en".into(),
            licence: learning_skills_packs::LICENCES[0].into(),
            check: None,
            into: None,
            kept: HashSet::new(),
            titles_shown: HashSet::new(),
            permission: false,
            busy: false,
            sending: None,
            notice: None,
            bad_field: None,
            focus,
            _events: events,
        });
        cx.notify();
    }

    /// One of the sheet's fields changed.
    fn publish_typed(&mut self, _: &Entity<TextField>, ev: &TextFieldEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = self.packs.publish.as_mut() {
            p.notice = None;
        }
        if *ev == TextFieldEvent::Cancel {
            self.close_publish(false, window, cx);
        }
        cx.notify();
    }

    /// Ask for the name on packs in the open sheet, with the saved one in
    /// it: once saved it isn't asked, and it may have to change.
    pub(crate) fn publish_ask_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.packs.publish.as_ref().is_none_or(|p| p.f.author.is_some()) {
            return;
        }
        let name = crate::persistence::read_meta(AUTHOR_KEY).unwrap_or_default();
        let f = cx.new(|cx| {
            let mut f = TextField::new(cx);
            f.set_text(&name, cx);
            f
        });
        let typed = cx.subscribe_in(&f, window, Self::publish_typed);
        if let Some(p) = self.packs.publish.as_mut() {
            p.f.author = Some(f);
            p._events.push(typed);
        }
        cx.notify();
    }

    /// Publish an update to pack `id`: Publish… for the notes it came from,
    /// with what was sent last.
    pub fn open_publish_update(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((root, v)) = published_from_here(self.lib(cx), id) else { return };
        // A draft for a new pack isn't this update's.
        if self.packs.publish_draft.as_ref().is_some_and(|d| d.root == root && d.into.as_deref() != Some(id)) {
            self.packs.publish_draft = None;
        }
        let resumed = self.packs.publish_draft.as_ref().is_some_and(|d| d.root == root);
        self.open_publish(root, window, cx);
        let Some(p) = self.packs.publish.as_mut().filter(|p| p.root == root) else { return };
        if !resumed {
            let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_string();
            let tags = v.get("tags").and_then(|t| t.as_array()).map(|a| a.iter().filter_map(|t| t.as_str()).collect::<Vec<_>>().join(", ")).unwrap_or_default();
            // The note's own title, sent as it was: as it starts today.
            let title = if s("title") == p.root_title { p.f.title.read(cx).text().to_string() } else { s("title") };
            for (f, text) in [(&p.f.title, title), (&p.f.description, s("description")), (&p.f.exam, s("exam")), (&p.f.tags, tags)] {
                f.update(cx, |f, cx| f.set_text(&text, cx));
            }
            if learning_skills_packs::SUBJECTS.contains(&s("subject").as_str()) {
                p.subject = s("subject");
            }
            if LANGUAGES.iter().any(|(c, _)| *c == s("language")) {
                p.language = s("language");
            }
            if learning_skills_packs::LICENCES.contains(&s("licence").as_str()) {
                p.licence = s("licence");
            }
        }
        if let Some(p) = self.packs.publish.as_mut() {
            p.into = Some(id.to_string());
        }
        cx.notify();
    }

    /// Close the sheet; `keep` keeps what was typed for next time.
    pub fn close_publish(&mut self, keep: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = self.packs.publish.take() {
            if keep {
                self.packs.publish_draft = Some(p);
            }
            self.refocus_editor(window, cx);
        }
        cx.notify();
    }

    /// The check on the notes and the locks as they are now.
    fn publish_check(&mut self, cx: &mut Context<Self>) -> Option<Result<(Checked, Built), Notice>> {
        self.save_current(cx);
        let p = self.packs.publish.as_ref()?;
        Some(p.meta(cx).map_err(Notice::plain).and_then(|meta| check_now(self.lib(cx), p.root, meta, &p.titles_shown)))
    }

    /// Details → the check: built and scanned, nothing sent.
    fn publish_continue(&mut self, cx: &mut Context<Self>) {
        self.publish_recheck(cx);
        if let Some(p) = self.packs.publish.as_mut().filter(|p| p.notice.is_none()) {
            p.step = Step::Check;
        }
    }

    /// Check again, after taking something out or an answer changed.
    fn publish_recheck(&mut self, cx: &mut Context<Self>) {
        let Some(r) = self.publish_check(cx) else { return };
        if let Some(p) = self.packs.publish.as_mut() {
            match r {
                Ok((c, _)) => {
                    p.check = Some(c);
                    p.notice = None;
                    p.bad_field = None;
                }
                Err(n) => p.notice = Some(n),
            }
        }
        cx.notify();
    }

    /// The title of `doc`, locked from AI and outside the pack, may show
    /// in the links to it, or not after all: the pack is built again.
    fn publish_show_title(&mut self, doc: DocId, show: bool, cx: &mut Context<Self>) {
        let Some(p) = self.packs.publish.as_mut().filter(|p| !p.busy) else { return };
        if show {
            p.titles_shown.insert(doc);
        } else {
            p.titles_shown.remove(&doc);
        }
        self.publish_recheck(cx);
    }

    /// Show: the note, the sheet put aside with what was typed.
    fn publish_show(&mut self, doc: Option<DocId>, window: &mut Window, cx: &mut Context<Self>) {
        self.close_publish(true, window, cx);
        if let Some(d) = doc {
            self.sidebar_highlight = Some(d);
            self.open(d, window, cx);
        }
    }

    /// Publish: built again and compared with the check, then sent.
    fn publish_go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ready = self.packs.publish_ready(cx);
        let Some(b) = backend(cx) else { return };
        let Some(server) = b.server.clone() else { return };
        if !ready {
            return;
        }
        let Some(r) = self.publish_check(cx) else { return };
        let Some(p) = self.packs.publish.as_mut() else { return };
        // Its sheet was closed while it was sent, and opened again: a
        // second one would be another pack, or race the first.
        if sending(p.root, cx) {
            p.notice = Some(Notice { retry: true, ..Notice::plain("These notes are still being published. Wait for that to finish, then try again.") });
            cx.notify();
            return;
        }
        let (built, locked) = match r {
            Ok((now, built)) => {
                let same = p.check.as_ref().is_some_and(|c| c.same_as(&now));
                let locked = now.locked.clone();
                p.check = Some(now);
                if !same {
                    p.notice = Some(Notice::plain("Your notes changed since the check. Look again, then publish."));
                    cx.notify();
                    return;
                }
                (built, locked)
            }
            Err(n) => {
                p.notice = Some(n);
                cx.notify();
                return;
            }
        };
        let zip = match built.pack.to_zip() {
            Ok(z) => z,
            Err(e) => {
                p.notice = Some(Notice::plain(format!("That can't be published: {e}.")));
                cx.notify();
                return;
            }
        };
        let sha = built.pack.manifest.sha256.clone();
        // Which notes went: they may move, or be locked, while it's sent.
        let root = p.root;
        let into = p.into.clone();
        let named = p.f.author.is_some();
        let uploads = cx.default_global::<Uploads>();
        uploads.count += 1;
        let n = uploads.count;
        p.sending = Some(n);
        p.busy = true;
        p.notice = None;
        cx.notify();
        // Its SVGs by the helper (2c), here off the main thread, before
        // anything is sent; the server checks them again.
        let lib = self.lib(cx);
        let notes = subtree(lib, root);
        let slugs: Vec<String> = notes.iter().filter_map(|&id| lib.slug(id).map(str::to_string)).collect();
        let meta = built.pack.manifest.meta.clone();
        // Before it goes: the app may quit first, with the pack online all
        // the same.
        let key = remember_unsure(root, &slugs, &meta.title, &sha, into.as_deref());
        let update = into.is_some();
        cx.default_global::<Uploads>().now.insert(n, Sending { key: key.clone(), root, notes, locked, meta: meta.clone(), update });
        let (pack, svgs) = (built.pack, crate::svg::PackSvgs(crate::svg::pictures()));
        cx.spawn_in(window, async move |this, cx| {
            let r = cx
                .background_executor()
                .spawn(async move {
                    pack.check_svgs(&svgs).map_err(drawings_refused)?;
                    let token = crate::account_client::token(b.tokens.as_ref(), &server).ok_or(PackError::SignedOut)?;
                    b.packs.publish(&token, into.as_deref(), &zip, &sha)
                })
                .await;
            let unsure = matches!(r, Err(PackError::NoAnswer | PackError::BadAnswer(_)));
            if !unsure {
                // Taken, every try at the same pack was this one, and an
                // earlier update of it isn't its latest version.
                forget_unsure(|k, v| {
                    let is = |field: &str, what: &str| v.get(field).and_then(|s| s.as_str()) == Some(what);
                    k == key || r.as_ref().is_ok_and(|p| is("sha256", &p.sha256) || is("into", &p.id))
                });
            }
            // Which notes it came from, and what was sent, whether or not
            // its sheet, or the window, is still open: for the notice after
            // a lock, and My packs' Publish an update….
            if let Ok(published) = &r {
                let notes = if update { slugs } else { with_recorded(&published.id, slugs) };
                remember_published(&published.id, root, &notes, &meta);
                if named {
                    crate::persistence::write_meta(AUTHOR_KEY, &meta.author);
                }
            }
            let mut r = Some(r);
            let here = this.update_in(cx, |ws, window, cx| {
                if let Some(r) = r.take() {
                    ws.publish_done(n, r, unsure, window, cx);
                }
            });
            // Its window was closed: another one says it.
            if here.is_err() {
                AsyncApp::update(cx, |cx| {
                    crate::shared::for_other_windows(cx, this.entity_id(), |ws, window, cx| {
                        if let Some(r) = r.take() {
                            ws.publish_done(n, r, unsure, window, cx);
                        }
                    });
                    cx.default_global::<Uploads>().now.remove(&n);
                });
            }
        })
        .detach();
    }

    /// Upload `n` is over. Its own sheet closes, or says why not; closed
    /// by then, or put aside, it's said without it. `unsure`: sent, and
    /// nothing says whether it was taken.
    fn publish_done(&mut self, n: u64, r: Result<Published, PackError>, unsure: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sent) = cx.default_global::<Uploads>().now.remove(&n) else { return };
        let its = |p: &Option<PublishSheet>| p.as_ref().is_some_and(|p| p.sending == Some(n));
        let title = sent.meta.title.trim().to_string();
        match r {
            Ok(published) => {
                // Said on the card in its sheet's place; the counts as the
                // sheet had them.
                let card = self.packs.publish.as_ref().filter(|p| published.held && p.sending == Some(n)).map(|p| {
                    p.check.as_ref().map(|c| format!("{} \u{b7} {}", plural(c.notes.len(), "note"), plural(c.pictures, "picture"))).unwrap_or_default()
                });
                if its(&self.packs.publish_draft) {
                    self.packs.publish_draft = None;
                }
                if its(&self.packs.publish) {
                    self.close_publish(false, window, cx);
                }
                if let Some(counts) = card {
                    self.open_held(title.clone(), counts, published.up, published.mailed, window, cx);
                } else if published.held {
                    show_toast(self, String::new(), format!("\u{201C}{title}\u{201D}"), " is waiting for a check.".into(), cx);
                } else if sent.update {
                    show_toast(self, format!("Published version {} of ", published.version), format!("\u{201C}{title}\u{201D}"), ".".into(), cx);
                } else {
                    show_toast(self, "Published ".into(), format!("\u{201C}{title}\u{201D}"), format!(". {}.", plural(sent.notes.len(), "note")), cx);
                }
                if !sent.update {
                    // Another sheet for the same notes, in any window, would
                    // make them a second pack.
                    let (root, id) = (sent.root, published.id.clone());
                    self.publish_becomes_update(root, &id, &title, cx);
                    let me = cx.entity_id();
                    crate::shared::for_other_windows(cx, me, |ws, _, cx| ws.publish_becomes_update(root, &id, &title, cx));
                }
                if let Some(words) = locked_meanwhile(self.lib(cx), &sent, &title, false) {
                    let page = backend(cx).and_then(|b| b.server).map(|s| crate::packs_mine::page_url(&s, &published.id));
                    self.editor.update(cx, |ed, cx| ed.queue_notice_with_page(words, page, cx));
                }
            }
            Err(e) => {
                if e == PackError::SignedOut {
                    // The token was refused: forget it here, so Sign in… works.
                    crate::account_sync::forget_sign_in(cx);
                }
                let notice = if unsure { unsure_notice(&e, "this") } else { notice_for(&e) };
                let word = match &e {
                    PackError::Word { field, .. } => Some(field.clone()),
                    _ => None,
                };
                if let Some(d) = self.packs.publish_draft.as_mut().filter(|d| d.sending == Some(n)) {
                    d.sending = None;
                    d.busy = false;
                    d.back_to(word.clone());
                }
                if word.as_deref() == Some("author") && its(&self.packs.publish) {
                    self.publish_ask_name(window, cx);
                }
                match self.packs.publish.as_mut().filter(|p| p.sending == Some(n)) {
                    Some(p) => {
                        p.sending = None;
                        p.busy = false;
                        p.back_to(word);
                        p.notice = Some(notice);
                    }
                    None => {
                        let words = if unsure {
                            unsure_notice(&e, &format!("\u{201C}{title}\u{201D}")).text
                        } else {
                            format!("\u{201C}{title}\u{201D} wasn\u{2019}t published. {}", notice.text)
                        };
                        self.editor.update(cx, |ed, cx| match notice.details {
                            Some(d) => ed.show_notice_with_details(words, d, cx),
                            None => ed.queue_notice_with_page(words, None, cx),
                        });
                    }
                }
                if let Some(words) = locked_meanwhile(self.lib(cx), &sent, &title, true).filter(|_| unsure) {
                    self.editor.update(cx, |ed, cx| ed.queue_notice_with_page(words, None, cx));
                }
                cx.notify();
            }
        }
    }
}

impl Workspace {
    /// A sheet for the notes under `root`, open or put aside, as a new
    /// pack: they were just published as pack `id`, so it updates that.
    pub(crate) fn publish_becomes_update(&mut self, root: DocId, id: &str, title: &str, cx: &mut Context<Self>) {
        for p in [&mut self.packs.publish, &mut self.packs.publish_draft].into_iter().flatten().filter(|p| p.root == root && p.into.is_none()) {
            p.into = Some(id.to_string());
            p.notice = Some(Notice::plain(format!("These notes were just published as \u{201C}{title}\u{201D}. Publishing now updates that pack.")));
        }
        cx.notify();
    }
}

/// What to say of the notes in `sent` that were locked from AI, here or
/// by a sync, while it was being sent: too late to keep them out.
/// `unsure`: it may not be online.
fn locked_meanwhile(lib: &Library, sent: &Sending, title: &str, unsure: bool) -> Option<String> {
    let Ok(locked) = locked_now(lib) else {
        return Some(format!("Couldn\u{2019}t check whether a note in \u{201C}{title}\u{201D} was locked from AI while it was being published."));
    };
    let late: Vec<DocId> = sent.notes.iter().copied().filter(|id| locked.notes.contains(id) && !sent.locked.contains(id) && lib.contains(*id)).collect();
    let first = title_of(lib, *late.first()?);
    let (who, them) = match late.len() - 1 {
        0 => (format!("\u{201C}{first}\u{201D} was locked"), "it"),
        n => (format!("\u{201C}{first}\u{201D} and {} were locked", if n == 1 { "another note".into() } else { format!("{n} more notes") }), "them"),
    };
    if unsure && sent.update {
        return Some(format!("{who} while \u{201C}{title}\u{201D} was being updated. The new version may be online with {them} in it."));
    }
    if unsure {
        return Some(format!("{who} while \u{201C}{title}\u{201D} was being published. The pack may be online with {them} in it: My Packs shows whether it is."));
    }
    Some(format!("{who} while \u{201C}{title}\u{201D} was being published; locking doesn\u{2019}t take {them} out of the pack."))
}

impl crate::packs_ui::PacksState {
    /// Every item checked, the tick, signed in, and not already sending.
    pub fn publish_ready(&self, cx: &App) -> bool {
        let Some(p) = &self.publish else { return false };
        p.step == Step::Check && p.check.is_some() && p.open_items() == (0, 0) && p.permission && !p.busy && matches!(crate::packs_ui::account(cx), AccountState::SignedIn { .. })
    }
}

#[cfg(test)]
impl crate::packs_ui::PacksState {
    pub fn publish_field(&self, name: &str) -> Option<Entity<TextField>> {
        let f = &self.publish.as_ref()?.f;
        match name {
            "title" => Some(f.title.clone()),
            "description" => Some(f.description.clone()),
            "exam" => Some(f.exam.clone()),
            "tags" => Some(f.tags.clone()),
            "author" => f.author.clone(),
            _ => None,
        }
    }
    pub fn publish_step(&self) -> Option<&'static str> {
        self.publish.as_ref().map(|p| match p.step {
            Step::Details => "details",
            Step::Check => "check",
        })
    }
    pub fn publish_subject(&self) -> Option<String> {
        Some(self.publish.as_ref()?.subject.clone())
    }
    pub fn publish_update_of(&self) -> Option<String> {
        self.publish.as_ref()?.into.clone()
    }
    pub fn publish_bad_field(&self) -> Option<String> {
        self.publish.as_ref()?.bad_field.clone()
    }
    pub fn publish_notice(&self) -> Option<String> {
        self.publish.as_ref()?.notice.as_ref().map(|n| n.text.clone())
    }
    /// The findings' labels: what blocks, and what's to keep or take out.
    pub fn publish_findings(&self) -> (Vec<String>, Vec<String>) {
        let Some(c) = self.publish.as_ref().and_then(|p| p.check.as_ref()) else { return (vec![], vec![]) };
        let pick = |b: bool| c.findings.iter().filter(|f| f.block == b).map(|f| f.label.clone()).collect();
        (pick(true), pick(false))
    }
    /// The links to locked notes asked about, and whether each shows.
    pub fn publish_locked_links(&self) -> Vec<(String, bool)> {
        self.publish.as_ref().and_then(|p| p.check.as_ref()).map(|c| c.locked_links.iter().map(|l| (locked_link_words(l), l.shown)).collect()).unwrap_or_default()
    }
    pub fn publish_links_out(&self) -> Vec<String> {
        self.publish.as_ref().and_then(|p| p.check.as_ref()).map(|c| c.links_out.clone()).unwrap_or_default()
    }
    pub fn publish_not_included(&self) -> Option<String> {
        self.publish.as_ref()?.check.as_ref()?.not_included.clone()
    }
    pub fn publish_details(&self) -> Option<String> {
        self.publish.as_ref()?.notice.as_ref()?.details.clone()
    }
}

/// The row menu's Publish…: off, with the reason, until packs are online.
pub fn row_menu_item(id: DocId, close: fn(&mut Workspace, &mut Window, &mut Context<Workspace>), cx: &mut Context<Workspace>) -> AnyElement {
    use crate::design::menu::MenuItem;
    if !backend(cx).is_some_and(|b| b.server.is_some()) {
        return MenuItem::new("row-menu-publish", "Publish\u{2026}").icon("cloud-upload").hint("Packs aren\u{2019}t online yet").disabled(true).into_any_element();
    }
    MenuItem::new("row-menu-publish", "Publish\u{2026}")
        .icon("cloud-upload")
        .on_click(cx.listener(move |ws, _, window, cx| {
            close(ws, window, cx);
            ws.open_publish(id, window, cx);
        }))
        .into_any_element()
}

// ---- drawing ----

fn label(s: impl Into<SharedString>) -> Div {
    div().text_size(px(shape::ui_caption())).text_color(color::muted_foreground()).child(s.into())
}

fn heading(s: impl Into<SharedString>) -> Div {
    div().text_size(px(shape::ui_text())).font_weight(FontWeight::SEMIBOLD).child(s.into())
}

/// `bad`: marked, with the notice saying why.
fn boxed(id: &'static str, f: &Entity<TextField>, bad: bool) -> Stateful<Div> {
    div()
        .id(id)
        .debug_selector(move || id.into())
        .px(px(10.))
        .py(px(6.))
        .rounded(px(shape::radius()))
        .bg(color::field())
        .border_1()
        .border_color(if bad { color::destructive() } else { color::field_edge(color::border()) })
        .text_size(px(shape::ui_text()))
        .flex()
        .child(f.clone())
}

fn chip(id: String, text: String, on: bool) -> Stateful<Div> {
    let sel = id.clone();
    div()
        .id(SharedString::from(id))
        .debug_selector(move || sel.clone())
        .px(px(10.))
        .py(px(3.))
        .rounded(px(shape::radius()))
        .text_size(px(shape::ui_caption()))
        .cursor_control()
        .map(|d| if on { d.bg(color::primary()).text_color(color::primary_foreground()) } else { d.bg(color::secondary()).text_color(color::secondary_foreground()).hover(|s| s.bg(color::secondary_hover())) })
        .child(text)
}

fn link(id: String, text: &'static str) -> Stateful<Div> {
    let sel = id.clone();
    div()
        .id(SharedString::from(id))
        .debug_selector(move || sel.clone())
        .text_size(px(shape::ui_caption()))
        .text_color(color::primary())
        .cursor_control()
        .hover(|s| s.underline())
        .child(text)
}

fn small_button(id: String, text: &'static str) -> Stateful<Div> {
    crate::design::button::button(SharedString::from(id), text, crate::design::button::Kind::Secondary, true)
}

fn subject_name(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

fn render_details(p: &PublishSheet, cx: &mut Context<Workspace>) -> Div {
    let subjects = learning_skills_engine::pack_subjects();
    let licences = learning_skills_engine::pack_licences();
    let bad = |field: &str| p.bad_field.as_deref() == Some(field);
    let count = p.f.description.read(cx).text().chars().count();
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(div().flex().flex_col().gap(px(4.)).child(label("Title")).child(boxed("publish-title", &p.f.title, bad("title"))))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(label("Description"))
                .child(boxed("publish-description", &p.f.description, bad("description")))
                .child(label(format!("{count} / {}", learning_skills_packs::MAX_DESCRIPTION)).text_right()),
        )
        .child(
            div().flex().flex_col().gap(px(4.)).child(label("Subject")).child(div().flex().flex_wrap().gap(px(6.)).children(subjects.into_iter().map(|s| {
                let on = p.subject == s;
                let pick = s.clone();
                chip(format!("publish-subject-{s}"), subject_name(&s), on).on_click(cx.listener(move |ws, _, _, cx| {
                    if let Some(p) = ws.packs.publish.as_mut() {
                        p.subject = pick.clone();
                    }
                    cx.notify();
                }))
            }))),
        )
        .child(
            div()
                .flex()
                .gap(px(12.))
                .child(div().flex_1().flex().flex_col().gap(px(4.)).child(label("Exam (if any)")).child(boxed("publish-exam", &p.f.exam, bad("exam"))))
                .child(div().flex_1().flex().flex_col().gap(px(4.)).child(label("Tags, with commas (up to 5)")).child(boxed("publish-tags", &p.f.tags, bad("tags")))),
        )
        .child(
            div().flex().flex_col().gap(px(4.)).child(label("Language")).child(div().flex().flex_wrap().gap(px(6.)).children(LANGUAGES.iter().map(|&(code, name)| {
                chip(format!("publish-language-{code}"), name.to_string(), p.language == code).on_click(cx.listener(move |ws, _, _, cx| {
                    if let Some(p) = ws.packs.publish.as_mut() {
                        p.language = code.to_string();
                    }
                    cx.notify();
                }))
            }))),
        )
        .child(
            div().flex().flex_col().gap(px(6.)).child(label("Licence")).children(licences.into_iter().map(|l| {
                let on = p.licence == l.id;
                let id = l.id.clone();
                let sel = format!("publish-licence-{}", l.id);
                let sel2 = sel.clone();
                div()
                    .id(SharedString::from(sel))
                    .debug_selector(move || sel2.clone())
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .cursor_control()
                    .on_click(cx.listener(move |ws, _, _, cx| {
                        if let Some(p) = ws.packs.publish.as_mut() {
                            p.licence = id.clone();
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .size(px(14.))
                            .rounded_full()
                            .border_1()
                            .border_color(if on { color::primary() } else { color::border() })
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(on, |d| d.child(div().size(px(7.)).rounded_full().bg(color::primary()))),
                    )
                    .child(div().text_size(px(shape::ui_text())).font_weight(FontWeight::MEDIUM).child(l.name.clone()))
                    .child(div().text_size(px(shape::ui_caption())).text_color(color::muted_foreground()).child(crate::packs_view::licence_line(&l.id)))
            })),
        )
        .when_some(p.f.author.as_ref(), |d, a| {
            d.child(
                div()
                    .pt(px(8.))
                    .border_t_1()
                    .border_color(color::border())
                    .flex()
                    .gap(px(12.))
                    .child(div().w(px(240.)).flex().flex_col().gap(px(4.)).child(label(if p.into.is_some() { "Your name on packs" } else { "Your name on packs (first time only)" })).child(boxed("publish-author", a, bad("author"))))
                    .child(label("Shown on every pack you publish. Your email never is.").pt(px(18.))),
            )
        })
        .child(label("People can see which packs come from the same author.").debug_selector(|| "publish-same-author".into()))
}

/// What the check asks about a link to a locked note outside the pack.
fn locked_link_words(l: &LockedLink) -> String {
    format!("A link to \u{201C}{}\u{201D}, a note locked from AI. Show its title in the pack?", l.title)
}

/// A locked note linked to from the pack: hidden until the author says
/// its title may show, and hidden again with Undo.
fn render_locked_link(i: usize, l: &LockedLink, cx: &mut Context<Workspace>) -> Div {
    let doc = l.doc;
    let row = div().flex().items_start().gap(px(8.)).child(
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(div().text_size(px(shape::ui_text())).when(l.shown, |d| d.text_color(color::muted_foreground())).child(locked_link_words(l)))
            .when(!l.shown, |d| d.child(label(format!("It shows as \u{201C}{}\u{201D}.", learning_skills_packs::HIDDEN_LINK)))),
    );
    if l.shown {
        row.child(div().text_size(px(shape::ui_caption())).child("\u{2713} Shown"))
            .child(link(format!("publish-hide-title-{i}"), "Undo").on_click(cx.listener(move |ws, _, _, cx| ws.publish_show_title(doc, false, cx))))
    } else {
        row.child(small_button(format!("publish-show-title-{i}"), "Show title").on_click(cx.listener(move |ws, _, _, cx| ws.publish_show_title(doc, true, cx))))
    }
}

fn render_check(p: &PublishSheet, c: &Checked, cx: &mut Context<Workspace>) -> Div {
    let shown_notes = if c.notes.len() > 3 { format!("{} and {} more", c.notes[..3].join(", "), c.notes.len() - 3) } else { c.notes.join(", ") };
    let finding = |i: usize, f: &Shown, kept: bool, cx: &mut Context<Workspace>| {
        let doc = f.doc;
        let id = f.id.clone();
        let id2 = f.id.clone();
        let sel = if f.block { format!("publish-block-{i}") } else { format!("publish-warn-{i}") };
        let sel2 = sel.clone();
        div()
            .id(SharedString::from(sel))
            .debug_selector(move || sel2.clone())
            .flex()
            .items_start()
            .gap(px(8.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().text_size(px(shape::ui_text())).when(kept, |d| d.text_color(color::muted_foreground())).child(f.label.clone()))
                    .when(!f.text.is_empty(), |d| {
                        d.child(div().pl(px(12.)).font_family("monospace").text_size(px(shape::ui_caption())).text_color(color::muted_foreground()).overflow_hidden().whitespace_nowrap().text_ellipsis().child(f.text.clone()))
                    }),
            )
            .when(kept, |d| {
                d.child(div().text_size(px(shape::ui_caption())).child("\u{2713} Kept")).child(link(format!("publish-undo-{i}"), "Undo").on_click(cx.listener(move |ws, _, _, cx| {
                    if let Some(p) = ws.packs.publish.as_mut() {
                        p.kept.remove(&id2);
                    }
                    cx.notify();
                })))
            })
            .when(!kept, |d| {
                d.child(link(format!("publish-show-{i}"), "Show").on_click(cx.listener(move |ws, _, window, cx| ws.publish_show(doc, window, cx))))
                    .when(!f.block, |d| {
                        d.child(small_button(format!("publish-keep-{i}"), "Keep it").on_click(cx.listener(move |ws, _, _, cx| {
                            if let Some(p) = ws.packs.publish.as_mut() {
                                p.kept.insert(id.clone());
                            }
                            cx.notify();
                        })))
                    })
            })
    };
    let blocks: Vec<(usize, &Shown)> = c.findings.iter().filter(|f| f.block).enumerate().collect();
    let warns: Vec<(usize, &Shown)> = c.findings.iter().filter(|f| !f.block).enumerate().collect();
    let block_els: Vec<Stateful<Div>> = blocks.iter().map(|(i, f)| finding(*i, f, false, cx)).collect();
    let warn_els: Vec<Stateful<Div>> = warns.iter().map(|(i, f)| finding(*i, f, p.kept.contains(&f.id), cx)).collect();
    let locked_links: Vec<Div> = c.locked_links.iter().enumerate().map(|(i, l)| render_locked_link(i, l, cx)).collect();
    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(
            div()
                .id("publish-notes")
                .debug_selector(|| "publish-notes".into())
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(heading(format!("These {} will be public.", plural(c.notes.len(), "note"))))
                .child(div().text_size(px(shape::ui_text())).child(shown_notes)),
        )
        .when(c.pictures > 0, |d| {
            d.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(heading(format!("These {} will be public.", plural(c.pictures, "picture"))))
                    .child(div().flex().gap(px(8.)).children((0..c.pictures.min(6)).map(|_| div().w(px(56.)).h(px(40.)).rounded(px(shape::radius())).bg(color::secondary())))),
            )
        })
        .when(!c.links_out.is_empty(), |d| {
            d.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(heading(format!("{} point outside this pack. They\u{2019}ll show as plain text.", plural(c.links_out.len(), "link"))))
                    .child(div().text_size(px(shape::ui_text())).child(c.links_out.join(" \u{b7} "))),
            )
        })
        .when(!locked_links.is_empty(), |d| {
            d.child(div().p(px(10.)).rounded(px(shape::radius())).bg(color::muted()).flex().flex_col().gap(px(8.)).children(locked_links))
        })
        .when(!block_els.is_empty(), |d| {
            d.child(
                div()
                    .p(px(10.))
                    .rounded(px(shape::radius()))
                    .bg(color::warning_soft())
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex()
                            .child(heading("Take these out before publishing.").flex_1().text_color(color::warning_foreground()))
                            .child(link("publish-check-again".into(), "Check Again").on_click(cx.listener(|ws, _, _, cx| ws.publish_recheck(cx)))),
                    )
                    .child(label("Publishing waits until they\u{2019}re gone."))
                    .children(block_els),
            )
        })
        .when(!warn_els.is_empty(), |d| {
            d.child(
                div()
                    .p(px(10.))
                    .rounded(px(shape::radius()))
                    .bg(color::muted())
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex()
                            .child(heading("Check these before publishing.").flex_1())
                            .when(block_els_empty_check(c), |d| d.child(link("publish-check-again".into(), "Check Again").on_click(cx.listener(|ws, _, _, cx| ws.publish_recheck(cx))))),
                    )
                    .child(label("They may be meant. Keep each one, or take it out of the note."))
                    .children(warn_els),
            )
        })
        .when(c.findings.is_empty(), |d| {
            d.child(
                div()
                    .p(px(10.))
                    .rounded(px(shape::radius()))
                    .bg(color::muted())
                    .text_size(px(shape::ui_text()))
                    .child("\u{2713} Nothing private found: no emails, phone numbers, keys or paths."),
            )
        })
        .child(div().text_size(px(shape::ui_text())).child("We can\u{2019}t find names for you. Read the notes once more."))
        .when_some(c.not_included.clone(), |d, n| d.child(label(format!("Not included: {n}."))))
        .child(
            div()
                .id("publish-permission")
                .debug_selector(|| "publish-permission".into())
                .flex()
                .items_center()
                .gap(px(8.))
                .cursor_control()
                .on_click(cx.listener(|ws, _, _, cx| {
                    if let Some(p) = ws.packs.publish.as_mut() {
                        p.permission = !p.permission;
                    }
                    cx.notify();
                }))
                .child(
                    div()
                        .size(px(16.))
                        .flex_none()
                        .rounded(px(4.))
                        .border_1()
                        .border_color(if p.permission { color::primary() } else { color::border() })
                        .when(p.permission, |d| d.bg(color::primary()).flex().items_center().justify_center().child(icon("check", 11., color::primary_foreground()))),
                )
                .child(div().text_size(px(shape::ui_text())).child("I wrote this, or I have permission to share it. It isn\u{2019}t a copy of an exam paper or a book.")),
        )
}

/// "Check again" sits on the first block shown.
fn block_els_empty_check(c: &Checked) -> bool {
    !c.findings.iter().any(|f| f.block)
}

/// The sheet, while open.
pub fn render_sheet(ws: &Workspace, window: &mut Window, cx: &mut Context<Workspace>) -> Option<AnyElement> {
    let p = ws.packs.publish.as_ref()?;
    let view = window.viewport_size();
    let (vw, vh) = (f32::from(view.width), f32::from(view.height));
    let ready = ws.packs.publish_ready(cx);
    let signed_in = matches!(crate::packs_ui::account(cx), AccountState::SignedIn { .. });
    let body = match (p.step, p.check.as_ref()) {
        (Step::Check, Some(c)) => render_check(p, c, cx),
        _ => render_details(p, cx),
    };
    // What's left before Publish, beside it.
    let hint = match (p.step, p.open_items()) {
        (Step::Check, (b, _)) if b > 0 => Some(format!("Take out {} first", plural(b, "thing"))),
        (Step::Check, (_, w)) if w > 0 => Some(format!("Keep or take out {w} more")),
        _ => None,
    };
    let counts = p.check.as_ref().map(|c| format!("{} \u{b7} {}", plural(c.notes.len(), "note"), plural(c.pictures, "picture")));
    let fingerprint = p.check.as_ref().map(|c| format!("Fingerprint  {}", c.hash.chars().take(16).collect::<Vec<_>>().chunks(4).map(|g| g.iter().collect::<String>()).collect::<Vec<_>>().join(" ")));
    let notice = p.notice.as_ref().map(|n| (n.text.clone(), n.retry, n.sign_in, n.details.clone())).or_else(|| {
        let more = if crate::packs_ui::find_packs_on(cx) { " Finding and downloading packs works without an account." } else { "" };
        (p.step == Step::Check && !signed_in).then(|| (format!("Sign in to publish.{more}"), false, true, None))
    });
    let go_label = match (&p.check, p.busy) {
        (_, true) => "Publishing\u{2026}".to_string(),
        (Some(c), _) => format!("Publish {}", plural(c.notes.len(), "note")),
        (None, _) => "Continue".to_string(),
    };
    let on_details = p.step == Step::Details;
    Some(
        dialog::backdrop()
            .pt(px(32.))
            .on_mouse_down(MouseButton::Left, cx.listener(|ws, _, window, cx| ws.close_publish(false, window, cx)))
            .child(
                dialog::card("publish-sheet", view)
                    .w(px(580f32.min(vw - 48.).max(0.)))
                    .h(px((vh - 64.).max(0.)))
                    .max_h(px((vh - 64.).max(0.)))
                    .key_context(CONTEXT)
                    .track_focus(&p.focus)
                    .on_action(cx.listener(|ws, _: &ClosePublish, window, cx| ws.close_publish(false, window, cx)))
                    .child(
                        div()
                            .px(px(24.))
                            .pt(px(20.))
                            .pb(px(12.))
                            .border_b_1()
                            .border_color(color::border())
                            .child(div().text_size(px(crate::design::shape::dialog_title())).font_weight(FontWeight::SEMIBOLD).child(if p.into.is_some() {
                                format!("Publish an update to \u{201C}{}\u{201D}", p.root_title)
                            } else {
                                format!("Publish \u{201C}{}\u{201D}", p.root_title)
                            }))
                            .child(label("Nothing has left this Mac yet. Check what will be public, then publish.")),
                    )
                    .child(div().id("publish-body").flex_1().min_h_0().overflow_y_scroll().px(px(24.)).py(px(16.)).child(body))
                    .when_some(notice, |d, (text, retry, sign_in, details)| {
                        d.child(
                            div()
                                .mx(px(24.))
                                .mb(px(8.))
                                .p(px(10.))
                                .rounded(px(shape::radius()))
                                .bg(color::warning_soft())
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .child(div().id("publish-notice").debug_selector(|| "publish-notice".into()).flex_1().min_w_0().whitespace_normal().text_size(px(shape::ui_text())).child(text))
                                .when_some(details, |d, details| {
                                    d.child(
                                        div()
                                            .id("publish-copy-details")
                                            .debug_selector(|| "publish-copy-details".into())
                                            .text_size(px(shape::ui_small()))
                                            .text_color(color::link())
                                            .cursor_pointer()
                                            .child("Copy Details")
                                            .on_click(move |_, _, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(details.clone()))),
                                    )
                                })
                                .when(retry, |d| d.child(small_button("publish-retry".into(), "Try Again").on_click(cx.listener(|ws, _, window, cx| ws.publish_go(window, cx)))))
                                .when(sign_in, |d| d.child(small_button("publish-sign-in".into(), "Sign In\u{2026}").on_click(cx.listener(|ws, _, window, cx| ws.open_sign_in(window, cx))))),
                        )
                    })
                    .child(
                        div()
                            .px(px(24.))
                            .py(px(14.))
                            .border_t_1()
                            .border_color(color::border())
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .children(counts.map(label))
                                    .children(fingerprint.map(|f| label(f).font_family("monospace"))),
                            )
                            .children(hint.map(label))
                            .child(
                                small_button("publish-cancel".into(), "Cancel").on_click(cx.listener(|ws, _, window, cx| ws.close_publish(false, window, cx))),
                            )
                            .child({
                                let enabled = on_details || ready;
                                let id = if on_details { "publish-continue" } else { "publish-go" };
                                div()
                                    .id(id)
                                    .debug_selector(move || id.into())
                                    .px(px(14.))
                                    .py(px(5.))
                                    .rounded(px(shape::radius()))
                                    .bg(color::button_primary())
                                    .text_color(color::button_primary_foreground())
                                    .text_size(px(shape::ui_text()))
                                    .when(!enabled, |d| d.opacity(0.4))
                                    .when(enabled, |d| d.cursor_control())
                                    // Clicked while off: nothing (the hint says why).
                                    .on_click(cx.listener(move |ws, _, window, cx| {
                                        if on_details {
                                            ws.publish_continue(cx);
                                        } else {
                                            ws.publish_go(window, cx);
                                        }
                                    }))
                                    .child(go_label)
                            }),
                    ),
            )
            .into_any_element(),
    )
}

#[cfg(test)]
#[path = "packs_publish_tests.rs"]
mod tests;
