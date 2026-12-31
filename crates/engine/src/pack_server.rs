//! Find packs on the phone (`docs/design/public-notes.md` §5, §9): the
//! server's packs searched, one looked into, downloaded and reported;
//! then the copy put into the library, and taken out again by Undo.
//!
//! Two halves, so that no network call can ever be made with the engine's
//! lock held: `PackServer` speaks to the server and knows no library;
//! `Engine::pack_add` and `Engine::pack_undo` know the library and speak
//! to no one. A downloaded pack goes from one to the other already
//! checked (`DownloadedPack`), never through Swift as bytes.
//!
//! The client is the Mac's (`learning_skills_net::packs`). The words and
//! the check of a download are the same as its own, in `src/packs_view.rs`
//! and `src/packs_download.rs`.

use crate::{BlockKindView, BlockView, Engine, EngineError, State, caps, guard, view_blocks};
use learning_skills_core::{Block, BlockKind, DocId};
use learning_skills_net::packs::{Detail, Downloaded, HttpPacks, PackError, PacksApi, Search, Sort, Summary};
use learning_skills_packs::{Origin, Pack, SvgCheck};
use learning_skills_store::ai_marks;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

// MARK: what is said

/// Why a call to the server, or adding a pack, didn't work, as the screen
/// tells it apart. The messages are whole sentences, shown as they are.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum PackServerError {
    /// No answer: the screen has its own words, and Try Again.
    #[error("can't reach the server")]
    Offline,
    /// The same question may work in a moment.
    #[error("{message}")]
    TryAgain { message: String },
    /// Asking again won't help.
    #[error("{message}")]
    Refused { message: String },
}

impl From<PackError> for PackServerError {
    fn from(e: PackError) -> Self {
        match e {
            PackError::Offline => PackServerError::Offline,
            PackError::Busy | PackError::RetryLater | PackError::BadAnswer(_) => PackServerError::TryAgain { message: message(&e) },
            e => PackServerError::Refused { message: message(&e) },
        }
    }
}

fn refused(message: impl Into<String>) -> PackServerError {
    PackServerError::Refused { message: message.into() }
}

/// `f`, a panic turned into a plain refusal.
fn caught<T>(f: impl FnOnce() -> Result<T, PackServerError>) -> Result<T, PackServerError> {
    guard(|| Ok(f())).unwrap_or_else(|_| Err(refused("Something went wrong, so nothing was changed. Try again.")))
}

/// What a refusal or a failure says to the person reading.
pub fn message(e: &PackError) -> String {
    match e {
        PackError::Offline => "Can't reach the server. Your notes are fine; try again when you're online.".into(),
        PackError::Busy | PackError::RetryLater => "The server is busy. Try again in a minute.".into(),
        PackError::Gone(said) => gone(said).into(),
        PackError::NotFound => "This pack isn't there any more.".into(),
        PackError::BadAnswer(_) => "The server's answer didn't look right, so it isn't shown.".into(),
        PackError::NotYours(_) => "Only the pack's author can do that. Sign in with the account that published it.".into(),
        e if technical(e) => "The server didn't take this. Check for an app update, then try again.".into(),
        other => other.to_string(),
    }
}

/// A pack that's gone, in our words: by its author only when the server
/// says so (`said`), as the server's operator takes packs down too, or
/// stops an author, whose packs may come back.
pub fn gone(said: &str) -> &'static str {
    if said.contains("by its author") {
        "This pack was removed by its author. Copies people downloaded are theirs to keep."
    } else if said.contains("isn't available") {
        "This pack isn't available. Copies people downloaded are theirs to keep."
    } else {
        "This pack was removed. Copies people downloaded are theirs to keep."
    }
}

/// A refusal not written for people: one the app checks for itself
/// before sending (so seen only when the app and the server disagree), or
/// one whose words don't start a sentence. A server sentence starts with
/// a capital and passes through.
pub fn technical(e: &PackError) -> bool {
    match e {
        PackError::Refused { code, message } => {
            matches!(code.as_str(), "bad_pack" | "too_many_svgs" | "bad_request") || !message.chars().next().is_some_and(char::is_uppercase)
        }
        _ => false,
    }
}

/// A licence in a line, for its card.
pub fn licence_line(id: &str) -> &'static str {
    match id {
        "CC-BY-4.0" => "Others may share and change it, if they credit the author.",
        "CC-BY-SA-4.0" => "Others may share and change it, if they credit the author and share their changes the same way.",
        "CC-BY-NC-4.0" => "Others may share and change it, if they credit the author and don't sell it.",
        "personal-use" => "For your own study. Don't share it on.",
        _ => "",
    }
}

/// What a downloaded pack's own check says, for the sheet.
pub fn unpacked(e: learning_skills_packs::PackError) -> String {
    use learning_skills_packs::PackError as P;
    match e {
        P::TryLater(_) => "Its drawings can't be checked just now, so nothing was added. Try again in a moment.".into(),
        P::TooManySvgs(n) => format!("This pack has {n} drawings, more than a pack may have, so nothing was added."),
        P::BadSvg { .. } => "This pack has a drawing that can't be shown, so nothing was added.".into(),
        // Trying again takes as long.
        P::TooSlow => "Its drawings take too long to check, so nothing was added.".into(),
        _ => "The download didn't check out, so nothing was added. Try again.".into(),
    }
}

/// `got`, read and checked: the zip against the hash sent with it, that
/// hash against the one of the pack the person was looking at (`want`),
/// its drawings by `svgs`. What's added is only ever what was previewed.
pub fn checked(got: &Downloaded, want: &str, svgs: &dyn SvgCheck) -> Result<Pack, String> {
    let pack = Pack::from_zip(&got.zip, svgs).map_err(unpacked)?;
    if pack.manifest.sha256 != got.sha256 {
        return Err("The download didn't check out, so nothing was added. Try again.".into());
    }
    if got.sha256 != want {
        return Err("This pack changed while you were looking. Open it again to see the new version; nothing was added.".into());
    }
    Ok(pack)
}

/// The pack id in an "Open in …" link, or `None` for any other link.
pub fn pack_from_link(link: &str) -> Option<String> {
    learning_skills_packs::pack_from_link(link)
}

// MARK: reporting

/// The longest report text the server takes, in characters.
pub const MAX_REPORT_TEXT: usize = 2000;

/// Why a pack is reported.
#[derive(Debug, Clone, PartialEq)]
pub struct PackReportReason {
    pub id: String,
    pub label: String,
}

/// The reasons to choose from, in the website's words and order (a test
/// in the server crate holds the two together).
pub fn pack_report_reasons() -> Vec<PackReportReason> {
    [
        ("offensive", "It's offensive or hateful"),
        ("copyright", "It copies someone else's work"),
        ("exam_paper", "It copies an exam paper or a book"),
        ("illegal", "It's illegal content"),
        ("personal_data", "It holds someone's personal data"),
        ("spam", "It's spam"),
        ("other", "Something else"),
    ]
    .iter()
    .map(|(id, label)| PackReportReason { id: id.to_string(), label: label.to_string() })
    .collect()
}

/// A report as it's sent (its address and text, tidied), or what's wrong
/// with it, to say: the phone's and the Mac's one check.
pub fn check_report(reason: &str, email: &str, text: &str) -> Result<(String, String), String> {
    let email = email.trim();
    if !pack_report_reasons().iter().any(|r| r.id == reason) {
        return Err("Choose what's wrong with this pack.".into());
    }
    if !looks_like_an_address(email) {
        return Err("That doesn't look like an email address.".into());
    }
    if text.chars().count() > MAX_REPORT_TEXT {
        return Err(format!("That's too long. A report is at most {MAX_REPORT_TEXT} characters."));
    }
    // Pasted text can hold characters the server doesn't take.
    let text: String = text.replace("\r\n", "\n").chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect();
    Ok((email.to_string(), text.trim().to_string()))
}

/// An address the server will take (its own rule, `packs::valid_email`).
fn looks_like_an_address(s: &str) -> bool {
    let Some((local, domain)) = s.split_once('@') else { return false };
    s.len() <= caps::EMAIL
        && !local.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !domain.contains('@')
        && !s.chars().any(|c| c.is_whitespace() || c.is_control())
}

// MARK: what is shown

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum PackSort {
    #[default]
    Best,
    Downloads,
    Newest,
}

/// A pack in the results.
#[derive(Debug, Clone, PartialEq)]
pub struct PackSummary {
    pub id: String,
    pub title: String,
    pub description: String,
    pub author: String,
    /// As the server files it ("maths").
    pub subject: String,
    /// For `Engine::pack_hide`; `None`: the server doesn't say.
    pub author_id: Option<String>,
}

impl From<Summary> for PackSummary {
    fn from(s: Summary) -> Self {
        PackSummary { id: s.id, title: s.title, description: s.description, author: s.author, subject: s.subject, author_id: s.author_id }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PackResults {
    pub packs: Vec<PackSummary>,
    /// There's a next page.
    pub more: bool,
}

/// A note in a pack, for the look inside.
#[derive(Debug, Clone, PartialEq)]
pub struct PackPage {
    pub key: String,
    pub title: String,
    /// How deep it sits in the pack's tree: 0 for the top.
    pub depth: u32,
    /// Its text to read, or `None`: the server sends only the first notes'.
    pub blocks: Option<Vec<BlockView>>,
}

/// A pack's facts, before any download.
#[derive(Debug, Clone, PartialEq)]
pub struct PackDetail {
    pub id: String,
    pub version: u32,
    /// The pack's own hash: `PackServer::download` is given it back.
    pub sha256: String,
    pub title: String,
    pub description: String,
    pub author: String,
    pub subject: String,
    pub exam: Option<String>,
    /// "20 December 2026".
    pub updated: String,
    pub pictures: u32,
    pub notes: Vec<PackPage>,
    /// "CC BY 4.0", and what it lets people do.
    pub licence: String,
    pub licence_line: String,
    /// As in `PackSummary`.
    pub author_id: Option<String>,
}

/// The deepest a pack's note is said to be: the tree comes from outside.
const MAX_DEPTH: u32 = 32;
/// How long the first notes' text may take to read, all together.
const READ_TIME: Duration = Duration::from_secs(3);
/// A first note's text with its links' titles in it, at most, in bytes.
const MAX_PAGE_TEXT: usize = 4 * 1024 * 1024;
/// How far in a preview's line goes: past this it would leave the page.
const MAX_INDENT: u32 = 8;

impl From<Detail> for PackDetail {
    fn from(d: Detail) -> Self {
        let titles: HashMap<&str, &str> = d.notes.iter().map(|n| (n.key.as_str(), n.title.as_str())).collect();
        let texts: HashMap<&str, &str> = d.first_notes.iter().map(|n| (n.key.as_str(), n.markdown.as_str())).collect();
        // A parent always comes before its notes; one that doesn't isn't followed.
        let mut depths: HashMap<&str, u32> = HashMap::new();
        let until = Instant::now() + READ_TIME;
        let mut notes = Vec::with_capacity(d.notes.len());
        for n in &d.notes {
            let depth = n.parent.as_deref().and_then(|p| depths.get(p)).map_or(0, |p| (p + 1).min(MAX_DEPTH));
            depths.insert(&n.key, depth);
            let blocks = texts.get(n.key.as_str()).and_then(|md| page_blocks(&with_titles(md, &titles)?, until));
            notes.push(PackPage { key: n.key.clone(), title: n.title.clone(), depth, blocks });
        }
        PackDetail {
            notes,
            updated: learning_skills_packs::long_date(d.updated_at),
            licence: learning_skills_packs::licence_name(&d.licence).to_string(),
            licence_line: licence_line(&d.licence).to_string(),
            id: d.id,
            version: d.version,
            sha256: d.sha256,
            title: d.title,
            description: d.description,
            author: d.author,
            subject: d.subject,
            exam: d.exam,
            pictures: d.pictures,
            author_id: d.author_id,
        }
    }
}

/// `[[p2]]` as the title of the pack's note `p2`. Each link is looked at
/// once, however many notes there are. `None` past `MAX_PAGE_TEXT`: a short
/// link repeated can stand for a long title.
pub(crate) fn with_titles(md: &str, titles: &HashMap<&str, &str>) -> Option<String> {
    let mut out = String::with_capacity(md.len());
    let mut rest = md;
    while let Some(at) = rest.find("[[") {
        if out.len() > MAX_PAGE_TEXT {
            return None;
        }
        let (before, link) = rest.split_at(at);
        out.push_str(before);
        // A pack's own keys are short: a link that isn't one stays as it is.
        let inside = &link[2..];
        let key = inside.char_indices().take(64).find(|&(i, _)| inside[i..].starts_with("]]")).map(|(i, _)| &inside[..i]);
        match key.and_then(|k| titles.get(k).map(|t| (k, t))) {
            Some((k, t)) => {
                out.push_str(t);
                rest = &inside[k.len() + 2..];
            }
            None => {
                out.push_str("[[");
                rest = inside;
            }
        }
    }
    out.push_str(rest);
    Some(out)
}

/// A pack's note to read before downloading it, or `None` if its text
/// can't be read in bounds (`from_markdown_within`). It's someone else's
/// text from outside: nothing in it names a file or a note here, and only
/// web and mail links stay links. Nothing loads from the web, or its
/// website would learn who looked: the pack's own picture is its place
/// and description, one from the web is a link (as when a pack is built),
/// and any other is left out.
fn page_blocks(md: &str, until: Instant) -> Option<Vec<BlockView>> {
    fn keep(blocks: &mut Vec<Block>) {
        blocks.retain_mut(|b| match &mut b.kind {
            // What an import leaves out isn't shown either.
            BlockKind::Audio { .. } | BlockKind::Columns | BlockKind::File { .. } => false,
            BlockKind::Image { src, alt, .. } if learning_skills_packs::is_web(src) => {
                b.text = learning_skills_packs::picture_as_words(src, alt.as_deref());
                b.kind = BlockKind::Text;
                true
            }
            BlockKind::Image { src, .. } => {
                let own = src.starts_with("pictures/");
                src.clear();
                own
            }
            _ => true,
        });
        for b in blocks {
            keep(&mut b.children);
        }
    }
    let mut blocks = learning_skills_core::format::markdown::from_markdown_within(md, until)?;
    keep(&mut blocks);
    let mut shown = view_blocks(&blocks, std::path::Path::new(""), false);
    for b in &mut shown {
        b.editable = false;
        b.depth = b.depth.min(MAX_INDENT);
        if let BlockKindView::Image { local_path, .. } = &mut b.kind {
            *local_path = None;
        }
        for r in &mut b.runs {
            let opens = |l: &String| ["https://", "http://", "mailto:"].iter().any(|s| l.get(..s.len()).is_some_and(|p| p.eq_ignore_ascii_case(s)));
            r.link = r.link.take().filter(opens);
        }
    }
    Some(shown)
}

// MARK: the server

/// A pack downloaded and checked, on its way into the library. The bytes
/// stay here.
pub struct DownloadedPack {
    pack: Pack,
    origin: Origin,
}

impl DownloadedPack {
    /// Pack `id`'s version `version`, from its zip: read and checked.
    pub fn from_zip(zip: &[u8], id: String, version: u32) -> Result<DownloadedPack, PackServerError> {
        caught(|| {
            if !learning_skills_packs::is_pack_id(&id) {
                return Err(PackError::NotFound.into());
            }
            let pack = Pack::from_zip(zip, &crate::packs::OwnCheck).map_err(|e| refused(unpacked(e)))?;
            Ok(DownloadedPack { pack, origin: Origin { id, version } })
        })
    }
}

/// The packs on the server at one address. It has no library and takes no
/// lock; every call blocks on the network.
pub struct PackServer {
    server: String,
    api: Box<dyn PacksApi>,
}

/// The last page the server gives.
const MAX_PAGE: u32 = 100;
/// The longest search it takes, in characters.
const MAX_QUERY: usize = 200;

impl PackServer {
    pub fn new(server: String) -> PackServer {
        // Longer than any address: it's refused as one that can't be used.
        let api = HttpPacks::new(if server.len() > caps::ADDRESS { "" } else { &server });
        PackServer { server, api: Box::new(api) }
    }

    /// The same over any client (the tests' own).
    pub fn with_api(server: String, api: Box<dyn PacksApi>) -> PackServer {
        PackServer { server, api }
    }

    /// Packs matching `text` in `subject` (`None`: all), 50 a page, from
    /// page 1. No account needed.
    pub fn search(&self, text: String, subject: Option<String>, sort: PackSort, page: u32) -> Result<PackResults, PackServerError> {
        caught(|| {
            let sort = match sort {
                PackSort::Best => Sort::Best,
                PackSort::Downloads => Sort::Downloads,
                PackSort::Newest => Sort::Newest,
            };
            let page = page.clamp(1, MAX_PAGE);
            let q = Search { text: text.trim().chars().take(MAX_QUERY).collect(), subject, sort, page };
            let f = self.api.search(&q)?;
            Ok(PackResults { packs: f.packs.into_iter().map(PackSummary::from).collect(), more: f.more && page < MAX_PAGE })
        })
    }

    /// Pack `id`'s facts and its first notes to read. No account needed.
    pub fn detail(&self, id: String) -> Result<PackDetail, PackServerError> {
        caught(|| Ok(self.api.detail(&id, None)?.into()))
    }

    /// Version `version` of pack `id`, downloaded and checked: `sha256` is
    /// the hash `detail` gave, of the pack the person looked at. Signed in
    /// to this server, it counts as that account's download; without an
    /// account, or with a sign-in that has ended, it works the same.
    pub fn download(&self, id: String, version: u32, sha256: String, tokens: &dyn crate::account::TokenStore) -> Result<DownloadedPack, PackServerError> {
        caught(|| {
            let token = crate::account::saved(tokens).filter(|s| s.server == self.server).and_then(|s| s.token);
            let got = match self.api.download(&id, version, token.as_deref()) {
                Err(PackError::SignedOut) if token.is_some() => self.api.download(&id, version, None),
                r => r,
            }?;
            let pack = checked(&got, &sha256, &crate::packs::OwnCheck).map_err(refused)?;
            Ok(DownloadedPack { pack, origin: Origin { id, version: got.version } })
        })
    }

    /// Report pack `id`: why (one of `pack_report_reasons`), an address
    /// for the answer, and what's wrong. Neither is kept or written down
    /// here.
    pub fn report(&self, id: String, reason: String, email: String, text: String) -> Result<(), PackServerError> {
        caught(|| {
            let (email, text) = check_report(&reason, &email, &text).map_err(refused)?;
            Ok(self.api.report(&id, &reason, &email, &text)?)
        })
    }

    pub(crate) fn api(&self) -> &dyn PacksApi {
        self.api.as_ref()
    }

    /// The account signed in to this server: its token, and its mark for
    /// `pack_hidden::sync`.
    pub(crate) fn account(&self, tokens: &dyn crate::account::TokenStore) -> Option<(String, String)> {
        let s = crate::account::saved(tokens).filter(|s| s.server == self.server)?;
        Some((s.token?, crate::pack_hidden::account_mark(&s.server, &s.user_id)))
    }
}

// MARK: the copy, and Undo

/// A pack's copy in the library.
pub struct PackAdded {
    pub root_uid: String,
    pub notes: u32,
    pub pictures: u32,
    /// The copy as it was made, for Undo.
    pub copy: PackCopy,
}

/// What an import made, so Undo can tell whether anything changed since.
/// Kept only as long as the notice that offers Undo.
pub struct PackCopy {
    /// The copy's top note, and the notes that were above it in its list.
    above_root: Vec<String>,
    notes: Vec<MadeNote>,
    undone: AtomicBool,
}

/// One of the copy's notes, as stored.
#[derive(Debug, PartialEq)]
struct MadeNote {
    uid: String,
    parent: Option<String>,
    /// The notes right under it, in order.
    children: Vec<String>,
    title: String,
    icon: Option<String>,
    cover: Option<String>,
    blocks: Vec<Block>,
    /// Its own AI lock, whatever is above it.
    level: ai_marks::AiLevel,
    pinned: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PackUndo {
    /// The copy is deleted, as any note is.
    Removed,
    /// Something in it changed since: nothing was deleted.
    Kept,
    /// Undone already, or none of it is here any more.
    Gone,
}

/// Note `id` as it's stored now.
fn made_note(s: &State, id: DocId, pins: &HashSet<DocId>) -> Result<MadeNote, EngineError> {
    let uid = s.uid(id);
    let doc = s.lib.get(id);
    Ok(MadeNote {
        parent: s.lib.parent(id).map(|p| s.uid(p)),
        children: s.lib.children(id).iter().map(|&c| s.uid(c)).collect(),
        title: doc.map(|d| d.title.text.clone()).unwrap_or_default(),
        icon: doc.and_then(|d| d.icon.clone()),
        cover: doc.and_then(|d| d.cover.clone()),
        blocks: learning_skills_store::read_doc_blocks(&s.conn, id.0 as i64)?,
        level: ai_marks::own_level_in(&s.conn, &uid)?,
        pinned: pins.contains(&id),
        uid,
    })
}

/// The notes in `id`'s own list, and where it is among them.
fn siblings(s: &State, id: DocId) -> (Vec<String>, usize) {
    let list = match s.lib.parent(id) {
        Some(p) => s.lib.children(p),
        None => s.lib.roots(),
    };
    (list.iter().map(|&d| s.uid(d)).collect(), list.iter().position(|&d| d == id).unwrap_or(0))
}

/// A checked pack that couldn't be added.
fn not_added(e: &str) -> PackServerError {
    let full = e.contains("No space left on device") || e.contains("os error 28") || e.contains("database or disk is full");
    refused(if full {
        "The pack couldn't be added, so nothing was changed. Check there's room on this device, then try again."
    } else {
        "The pack couldn't be added, so nothing was changed. Try again."
    })
}

impl Engine {
    /// `pack` put into the library as a copy, under note `under_uid` (or at
    /// the top), as `pack_import` does, with where it came from in its
    /// attribution. Nothing changes if it can't be.
    pub fn pack_add(&self, pack: &DownloadedPack, under_uid: Option<String>) -> Result<PackAdded, PackServerError> {
        self.with(|s| {
            let got = crate::packs::add_copy(s, &pack.pack, under_uid.as_deref(), Some(&pack.origin))?;
            Ok(added(s, &got))
        })
        .map_err(|e| match e {
            EngineError::NotFound => refused("That note isn't there any more. Choose another place."),
            e => not_added(&e.to_string()),
        })
    }

    /// Undo for `copy`: its notes deleted, the way any note is, but only
    /// if they're exactly as the import made them. Anything changed since,
    /// here or by a sync (a word, a title, a place, a picture, a lock, a
    /// pin, a note added, moved or deleted), and nothing is deleted.
    /// Compared and deleted under one hold of the lock.
    pub fn pack_undo(&self, copy: &PackCopy) -> Result<PackUndo, EngineError> {
        self.with(|s| {
            s.writable()?;
            // What was made couldn't be read back: nothing to compare with.
            if copy.notes.is_empty() {
                return Ok(PackUndo::Kept);
            }
            if copy.undone.load(Ordering::Relaxed) || !copy.notes.iter().any(|n| s.id(&n.uid).is_ok()) {
                return Ok(PackUndo::Gone);
            }
            let root = match unchanged(s, copy)? {
                Some(root) => root,
                None => return Ok(PackUndo::Kept),
            };
            s.lib.remove(root);
            s.save()?;
            copy.undone.store(true, Ordering::Relaxed);
            Ok(PackUndo::Removed)
        })
    }
}

/// What an import made, once it's stored. So nothing here may say it
/// wasn't: if it can't be read back for Undo, Undo keeps the copy.
fn added(s: &State, got: &learning_skills_packs::Imported) -> PackAdded {
    let pins = s.pins();
    let notes = got.notes.iter().map(|&id| made_note(s, id, &pins)).collect::<Result<Vec<_>, _>>().unwrap_or_default();
    let (mut list, at) = siblings(s, got.root);
    list.truncate(at);
    PackAdded {
        root_uid: s.uid(got.root),
        notes: got.notes.len() as u32,
        pictures: got.pictures.len() as u32,
        copy: PackCopy { above_root: list, notes, undone: AtomicBool::new(false) },
    }
}

/// The copy's top note, if the whole copy is as it was made.
fn unchanged(s: &State, copy: &PackCopy) -> Result<Option<DocId>, EngineError> {
    let pins = s.pins();
    let unsaved: HashSet<DocId> = s.lib.dirty_ids().into_iter().collect();
    let mut root = None;
    for made in &copy.notes {
        // One deleted, or with an edit that couldn't be saved.
        let Ok(id) = s.id(&made.uid) else { return Ok(None) };
        if unsaved.contains(&id) || made_note(s, id, &pins)? != *made {
            return Ok(None);
        }
        root = root.or(Some(id));
    }
    let Some(root) = root else { return Ok(None) };
    // Moved among the notes beside it: every note that was above it and is
    // still in the list has to be above it now. (An import puts the copy
    // last, so none were below. One of those above moved below it reads
    // the same, and the copy is kept: the safe side.)
    let (list, at) = siblings(s, root);
    let was: HashSet<&String> = copy.above_root.iter().collect();
    let moved = list.iter().enumerate().any(|(i, u)| was.contains(u) && i > at);
    Ok((!moved).then_some(root))
}
