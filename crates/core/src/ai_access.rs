//! What the AI may see and change (`docs/design/ai-control.md` §3).
//!
//! - **Trust:** what the assistant may change without asking. A delete
//!   asks at every level.
//! - **Hands off:** the AI reads the note but doesn't change it.
//! - **Locked:** the AI can't read or change the note; to the AI it
//!   doesn't exist ("no such note"), and links to it in other notes show
//!   as `[[link not shown N]]`, as a link to a note that isn't there does
//!   (`AiAccess::unseen`), put back when the AI writes the note.
//!
//! Plain rules on `DocId`s, no storage: the app keeps the sets (by note
//! uid) and builds an [`AiAccess`] from them for each call.

use crate::{DocId, Library, RichText, links};
use std::collections::HashSet;

/// Said in place of the open note when it's locked.
pub const LOCKED_OPEN: &str = "The open note is locked from you: you can't see or change it. Don't guess what's in it.";

/// What the assistant may change (Settings › AI). Deletes always ask.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Trust {
    /// Nothing: it reads, navigates and shows.
    ReadOnly,
    /// Every change asks first.
    AskEach,
    /// Edits go ahead, deletes ask (the owner's default).
    #[default]
    EditsAllowed,
}

impl Trust {
    /// As kept in settings.
    pub fn key(self) -> &'static str {
        match self {
            Trust::ReadOnly => "read_only",
            Trust::AskEach => "ask",
            Trust::EditsAllowed => "edits",
        }
    }

    pub fn from_key(s: &str) -> Option<Trust> {
        [Trust::ReadOnly, Trust::AskEach, Trust::EditsAllowed].into_iter().find(|t| t.key() == s)
    }
}

/// What a call does, for the trust check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Read,
    Navigate,
    Show,
    Edit,
    Delete,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Allow,
    /// Ask the user first; go ahead only on their yes.
    Ask,
    Refuse(Refusal),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// A locked note: answered exactly as for a note that doesn't exist.
    NoSuchNote,
    /// This note is hands-off.
    HandsOff(DocId),
    /// The trust level lets the assistant change nothing.
    ReadOnly,
}

/// The trust level and the per-note marks, for one call.
#[derive(Clone, Debug, Default)]
pub struct AiAccess {
    pub trust: Trust,
    locked: HashSet<DocId>,
    hands_off: HashSet<DocId>,
}

impl AiAccess {
    pub fn new(trust: Trust, locked: impl IntoIterator<Item = DocId>, hands_off: impl IntoIterator<Item = DocId>) -> Self {
        AiAccess { trust, locked: locked.into_iter().collect(), hands_off: hands_off.into_iter().collect() }
    }

    pub fn is_locked(&self, id: DocId) -> bool {
        self.locked.contains(&id)
    }

    /// Whether any note is locked.
    pub fn locks_any(&self) -> bool {
        !self.locked.is_empty()
    }

    /// The same, with `ids` locked too.
    pub fn with_locked(mut self, ids: impl IntoIterator<Item = DocId>) -> Self {
        self.locked.extend(ids);
        self
    }

    pub fn is_hands_off(&self, id: DocId) -> bool {
        self.hands_off.contains(&id)
    }

    /// Whether the AI may know the note exists.
    pub fn visible(&self, id: DocId) -> bool {
        !self.is_locked(id)
    }

    /// May a call with `effect` on `notes` go ahead? For a new note, pass
    /// its parent; for a move, the note and its new parent.
    pub fn check(&self, effect: Effect, notes: &[DocId]) -> Decision {
        if notes.iter().any(|&id| self.is_locked(id)) {
            return Decision::Refuse(Refusal::NoSuchNote);
        }
        match effect {
            Effect::Read | Effect::Navigate | Effect::Show => Decision::Allow,
            Effect::Edit | Effect::Delete => {
                if let Some(&id) = notes.iter().find(|&&id| self.is_hands_off(id)) {
                    return Decision::Refuse(Refusal::HandsOff(id));
                }
                match (self.trust, effect) {
                    (Trust::ReadOnly, _) => Decision::Refuse(Refusal::ReadOnly),
                    (_, Effect::Delete) | (Trust::AskEach, _) => Decision::Ask,
                    (Trust::EditsAllowed, _) => Decision::Allow,
                }
            }
        }
    }

    /// The note's parent as the AI may see it: none when it's locked.
    pub fn visible_parent(&self, lib: &Library, id: DocId) -> Option<DocId> {
        lib.parent(id).filter(|&p| self.visible(p))
    }

    /// A note made under `parent` starts locked when its parent is.
    pub fn child_starts_locked(&self, parent: Option<DocId>) -> bool {
        parent.is_some_and(|p| self.is_locked(p))
    }

    /// What a link's target (a slug, or a title as written) is to the AI
    /// when it may not see it: a locked note, or no note at all. Both read
    /// the same (`[[link not shown N]]`, "a link not shown"), so a guessed
    /// old slug written and read back never tells a locked note from a
    /// missing one (locked-slug-reads-as-missing.md). A locked note is
    /// passed over, as if it weren't there: a visible one with the same
    /// title is found, and nothing here says which target is a locked
    /// note's. `None`: a note it may see, or a file's name (a picture, an
    /// attachment).
    pub fn unseen(&self, lib: &Library, target: &str) -> Option<Unseen> {
        // In a table the writer escapes an alias's `|` (`[[slug\|words]]`),
        // so the Markdown's target ends in that `\`.
        let target = target.strip_suffix('\\').unwrap_or(target);
        if self.visible_target(lib, target).is_some() || names_a_file(target) {
            return None;
        }
        Some(Unseen(target.trim().to_lowercase()))
    }

    /// The visible note a link's target means: `links::resolve`'s rules (a
    /// slug, else a shown title, case ignored; the same tree walk), as if
    /// the locked notes weren't there. Kept apart from it on purpose: that
    /// one also decides which note opens when a person follows a link.
    pub fn visible_target(&self, lib: &Library, target: &str) -> Option<DocId> {
        if let Some(id) = lib.id_for_slug(target).filter(|&id| self.visible(id)) {
            return Some(id);
        }
        let t = target.trim().to_lowercase();
        if t.is_empty() {
            return None;
        }
        let mut stack: Vec<DocId> = lib.roots().to_vec();
        while let Some(id) = stack.pop() {
            stack.extend(lib.children(id).iter().copied());
            if self.visible(id) && lib.get(id).is_some_and(|d| links::shown_title(&d.title.text).to_lowercase() == t) {
                return Some(id);
            }
        }
        None
    }

    /// Whether a link's target is one the AI may not see (`unseen`).
    pub fn unseen_target(&self, lib: &Library, target: &str) -> bool {
        self.unseen(lib, target).is_some()
    }

    /// `blocks` as the AI may read them, before any Markdown is made of
    /// them: every link to a locked note (a link mark, or `[[…]]` typed as
    /// text) becomes the link `[[link not shown N]]`, in nested blocks, table
    /// cells and callouts too, `map` keeping what each stood for so a
    /// write puts it back as it was written. A copy; the note isn't
    /// changed. (Text-level redaction can't do this: the writer escapes a
    /// cell's `|` and typed brackets, and drops a callout's marks.)
    pub fn for_ai(&self, lib: &Library, blocks: &[crate::Block], map: &mut LockedLinks) -> Vec<crate::Block> {
        blocks
            .iter()
            .map(|b| {
                let mut b = b.clone();
                let raw = matches!(b.kind, crate::BlockKind::Callout | crate::BlockKind::Code { .. });
                b.text = self.text_for_ai(lib, &b.text, if raw { Where::Raw } else { Where::Run }, map);
                if let crate::BlockKind::Table(t) = &mut b.kind {
                    for c in t.rows.iter_mut().flatten() {
                        c.text = self.text_for_ai(lib, &c.text, Where::Cell, map);
                    }
                }
                b.children = self.for_ai(lib, &b.children, map);
                b
            })
            .collect()
    }

    /// A note's body (its title left out: given on its own) as Markdown
    /// the AI may read: through [`Self::for_ai`], then the redactor for
    /// anything left. Every channel that hands the AI a note uses this.
    pub fn body_for_ai(&self, lib: &Library, doc: &crate::Document, map: &mut LockedLinks) -> String {
        let shown = crate::Document { title: RichText::default(), blocks: self.for_ai(lib, &doc.blocks, map), ..doc.clone() };
        map.redact(&crate::format::markdown::to_markdown(&shown), &|t| self.unseen(lib, t))
    }

    /// `md` from the AI with each `[[link not shown N]]` put back
    /// ([`LockedLinks::restore`]), if none of what's hidden would show in
    /// the next read. In code, in a picture's name or after a stray `[[`
    /// a link's words would be plain text: refused.
    ///
    /// The test: the same Markdown with other words in the links put back
    /// must read the same to the AI. Then nothing it reads can depend on
    /// them, whatever else it wrote around them.
    pub fn restore(&self, lib: &Library, map: &LockedLinks, md: &str) -> Result<String, String> {
        // The targets still not to be seen, each once.
        let mut hidden: Vec<String> = Vec::new();
        let out = map.put_back(md, &mut |original| {
            if let Some(t) = target_of(original).filter(|t| self.unseen_target(lib, t))
                && !hidden.contains(&t)
            {
                hidden.push(t);
            }
            original.to_string()
        })?;
        if hidden.is_empty() {
            return Ok(out);
        }
        let read = |md: &str| {
            let doc = crate::Document { blocks: crate::format::markdown::from_markdown(md), ..Default::default() };
            without_numbers(&self.body_for_ai(lib, &doc, &mut map.clone()))
        };
        let real = read(&out);
        // Another letter for each target, so two of them stay two. Tried
        // again with others: a note may happen to be called "aaaa".
        for shift in 0..3 {
            let twin = map.put_back(md, &mut |original| match target_of(original).and_then(|t| hidden.iter().position(|h| *h == t)) {
                Some(i) => masked(original, (b'a' + ((i + shift * 9) % 26) as u8) as char),
                None => original.to_string(),
            })?;
            if read(&twin) == real {
                return Ok(out);
            }
        }
        Err("a [[link not shown N]] can't go where it was put (code, HTML, a picture's name, or after an open [[): keep it in plain text, or change only the other blocks; nothing was changed".into())
    }

    fn text_for_ai(&self, lib: &Library, t: &RichText, at: Where, map: &mut LockedLinks) -> RichText {
        // Neighbouring runs of one note link are one link, as the writer
        // merges them (a web link's runs keep their own marks).
        let mut spans: Vec<(std::ops::Range<usize>, crate::Marks)> = Vec::new();
        for (r, m) in t.spans() {
            if let Some(last) = spans.last_mut()
                && m.link.as_deref().and_then(links::NoteLink::from_url).is_some()
                && last.1.link == m.link
            {
                last.0.end = r.end;
                continue;
            }
            spans.push((r, m.clone()));
        }
        if !spans.iter().any(|(r, m)| self.span_is_locked(lib, &t.text[r.clone()], m)) {
            return t.clone();
        }
        let mut out = RichText::default();
        let placeholder = |out: &mut RichText, p: String, marks: &crate::Marks| match at {
            Where::Raw => out.push(&format!("[[{p}]]"), crate::Marks::default()),
            _ => {
                let mut m = marks.clone();
                m.link = Some(links::NoteLink::parse_target(&p).url());
                out.push(&p, m)
            }
        };
        let in_cell = |s: String| if matches!(at, Where::Cell) { s.replace('|', r"\|") } else { s };
        for (r, marks) in spans {
            let seg = &t.text[r];
            let note = marks.link.as_deref().and_then(links::NoteLink::from_url);
            if let Some(link) = note {
                match (!link.note.is_empty()).then(|| self.unseen(lib, &link.note)).flatten() {
                    Some(id) => {
                        let core = seg.trim();
                        let lead = &seg[..seg.len() - seg.trim_start().len()];
                        let tail = &seg[seg.trim_end().len()..];
                        let mut plain = marks.clone();
                        plain.link = None;
                        out.push(lead, plain.clone());
                        let words = core.replace('[', "(").replace(']', ")").replace('\n', " ");
                        let original = in_cell(links::wiki_markdown(&link, &words));
                        placeholder(&mut out, map.placeholder(id, &original), &marks);
                        out.push(tail, plain);
                    }
                    None => out.push(seg, marks),
                }
                continue;
            }
            if marks.code {
                out.push(seg, marks);
                continue;
            }
            // Typed inside a web link's words: still hidden, the web link
            // kept around it.
            let in_web = marks.link.is_some();
            let mut last = 0;
            for (wr, inner) in wiki_spans(seg) {
                let Some(id) = links::parse_wiki(inner).and_then(|(l, _)| (!l.note.is_empty()).then(|| self.unseen(lib, &l.note)).flatten()) else { continue };
                out.push(&seg[last..wr.start], marks.clone());
                let typed = &seg[wr.clone()];
                let original = match at {
                    Where::Raw => typed.to_string(),
                    _ => {
                        let md = crate::format::markdown::plain_markdown(typed);
                        // As the writer has it there: a plain `]` would end
                        // the web link early.
                        in_cell(match md.strip_suffix("]]") {
                            Some(m) if in_web => format!(r"{m}\]\]"),
                            _ => md,
                        })
                    }
                };
                let p = map.placeholder(id, &original);
                if in_web {
                    out.push(&format!("[[{p}]]"), marks.clone());
                } else {
                    placeholder(&mut out, p, &marks);
                }
                last = wr.end;
            }
            out.push(&seg[last..], marks);
        }
        out
    }

    fn span_is_locked(&self, lib: &Library, seg: &str, m: &crate::Marks) -> bool {
        match m.link.as_deref().and_then(links::NoteLink::from_url) {
            Some(l) => !l.note.is_empty() && self.unseen_target(lib, &l.note),
            None if m.code => false,
            None => wiki_spans(seg).iter().any(|(_, i)| links::parse_wiki(i).is_some_and(|(l, _)| !l.note.is_empty() && self.unseen_target(lib, &l.note))),
        }
    }

    /// The part `range` of a block's text as the AI may see it (a
    /// selection): as [`Self::plain_text`], and a `[[…]]` typed out to a
    /// locked note only partly inside `range` reads "locked note" too, so
    /// no part of its words or slug goes.
    pub fn plain_text_in(&self, lib: &Library, text: &RichText, range: std::ops::Range<usize>) -> String {
        let r = range.start.min(text.text.len())..range.end.min(text.text.len());
        let locked = |t: &str| self.unseen_target(lib, t);
        let typed: Vec<std::ops::Range<usize>> = wiki_spans(&text.text)
            .into_iter()
            .filter(|(_, inner)| links::parse_wiki(inner).is_some_and(|(l, _)| !l.note.is_empty() && locked(&l.note)))
            .map(|(w, _)| w)
            .collect();
        let mut said = vec![false; typed.len()];
        let mut out = String::new();
        for (sr, m) in text.spans() {
            let (s, e) = (sr.start.max(r.start), sr.end.min(r.end));
            if s >= e {
                continue;
            }
            if m.link.as_deref().and_then(links::NoteLink::from_url).is_some_and(|l| !l.note.is_empty() && locked(&l.note)) {
                out.push_str(UNSEEN_WORDS);
                continue;
            }
            let mut i = s;
            while i < e {
                if let Some(k) = typed.iter().position(|t| t.start <= i && i < t.end) {
                    if !said[k] {
                        said[k] = true;
                        out.push_str(UNSEEN_WORDS);
                    }
                    i = typed[k].end.min(e);
                } else {
                    let next = typed.iter().map(|t| t.start).filter(|&x| x > i).min().unwrap_or(e).min(e);
                    out.push_str(&text.text[i..next]);
                    i = next;
                }
            }
        }
        out
    }

    /// A block's text as the AI may see it (to search in, or to quote):
    /// a link to a locked note shows "locked note" in place of what it
    /// shows (its title, or an alias), and so does `[[…]]` written out.
    pub fn plain_text(&self, lib: &Library, text: &RichText) -> String {
        let locked = |t: &str| self.unseen_target(lib, t);
        let mut out = String::with_capacity(text.text.len());
        for (r, m) in text.spans() {
            let to_locked = m.link.as_deref().and_then(links::NoteLink::from_url).is_some_and(|l| !l.note.is_empty() && locked(&l.note));
            out.push_str(if to_locked { UNSEEN_WORDS } else { &text.text[r] });
        }
        let mut res = String::with_capacity(out.len());
        let mut last = 0;
        for (r, inner) in wiki_spans(&out) {
            if links::parse_wiki(inner).is_some_and(|(l, _)| !l.note.is_empty() && locked(&l.note)) {
                res.push_str(&out[last..r.start]);
                res.push_str(UNSEEN_WORDS);
                last = r.end;
            }
        }
        res.push_str(&out[last..]);
        res
    }
}

/// A link's target the AI may not see, a locked note's or no note's: the
/// words only, as `resolve` compares them (trimmed, lower case). Never
/// the note: a slug and a title counted as one would say it's there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unseen(String);

/// A target that names a file rather than a note (`![[photo.png]]`,
/// `[[paper.pdf]]`): never a note, so never a link not shown.
fn names_a_file(target: &str) -> bool {
    const FILES: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "svg", "heic", "pdf", "m4a", "mp3", "wav", "mp4", "mov"];
    let name = target.split(['#', '|']).next().unwrap_or("").trim();
    name.rsplit_once('.').is_some_and(|(stem, ext)| !stem.is_empty() && FILES.contains(&ext.to_ascii_lowercase().as_str()))
}

/// The words a link not shown reads as in plain text (search, selections).
pub const UNSEEN_WORDS: &str = "a link not shown";

/// `id` and every note under it ("Lock this and everything under it").
pub fn with_descendants(lib: &Library, id: DocId) -> Vec<DocId> {
    let mut out = Vec::new();
    let mut stack = vec![id];
    while let Some(d) = stack.pop() {
        if !lib.contains(d) {
            continue;
        }
        out.push(d);
        stack.extend(lib.children(d).iter().rev().copied());
    }
    out
}

/// Links not shown (to locked notes, or to none) in the Markdown a chat has
/// been shown, by number: one number per target (`notes[0]` is
/// `[[link not shown 1]]`), and each other form of a link to it (an alias,
/// a heading) a second number under it: `[[link not shown 1-2]]`, so a
/// write gives each back as it was.
/// One per chat, so the numbers hold while it lasts.
#[derive(Clone, Debug, Default)]
pub struct LockedLinks {
    /// Per target: its words, and each form of link to it, as written, in
    /// the order shown.
    notes: Vec<(Unseen, Vec<String>)>,
}

const PLACEHOLDER: &str = "link not shown ";
/// The placeholder's words before links to missing notes read the same:
/// one sent back now is refused, as any this chat wasn't shown.
const OLD_PLACEHOLDER: &str = "locked note ";

impl LockedLinks {
    pub const fn new() -> Self {
        LockedLinks { notes: Vec::new() }
    }

    /// `md` with every `[[…]]` (embeds too) whose target is locked
    /// replaced by `[[link not shown N]]`: the same target the same N, a second
    /// form of link to it `N-2`, and so on.
    pub fn redact(&mut self, md: &str, locked: &dyn Fn(&str) -> Option<Unseen>) -> String {
        let md = &unescaped_placeholders(md);
        let mut out = String::with_capacity(md.len());
        let mut last = 0;
        for (r, inner) in wiki_spans(md) {
            let Some((link, _)) = links::parse_wiki(inner) else { continue };
            if link.note.is_empty() || inner.starts_with(PLACEHOLDER) || inner.starts_with(OLD_PLACEHOLDER) {
                continue;
            }
            let Some(id) = locked(&link.note) else { continue };
            let p = self.placeholder(id, &md[r.clone()]);
            out.push_str(&md[last..r.start]);
            out.push_str(&format!("[[{p}]]"));
            last = r.end;
        }
        out.push_str(&md[last..]);
        out
    }

    /// `md` from the AI with each `[[link not shown N]]` put back as the link
    /// it stood for. One this chat wasn't shown is refused: the write would
    /// break or invent a link.
    /// The AI's writes go through [`AiAccess::restore`], which also looks at
    /// where each one lands.
    pub fn restore(&self, md: &str) -> Result<String, String> {
        self.put_back(md, &mut |original| original.to_string())
    }

    /// `restore`, with `write` giving what to put for each link.
    fn put_back(&self, md: &str, write: &mut dyn FnMut(&str) -> String) -> Result<String, String> {
        let mut out = String::with_capacity(md.len());
        let mut last = 0;
        for (r, inner) in wiki_spans(md) {
            if inner.starts_with(OLD_PLACEHOLDER) {
                return Err(format!("[[{inner}]] isn't a link this chat was shown; nothing was changed"));
            }
            let Some(n) = inner.strip_prefix(PLACEHOLDER) else { continue };
            let original = self.original(n.trim());
            let Some(original) = original else {
                return Err(format!("[[{inner}]] isn't a link this chat was shown; nothing was changed"));
            };
            out.push_str(&md[last..r.start]);
            out.push_str(&write(original));
            last = r.end;
        }
        out.push_str(&md[last..]);
        Ok(out)
    }
}

impl LockedLinks {
    /// The link `N` or `N-F` stood for: note N's first form, or its F-th.
    /// `N-1` isn't one (it's written `N`).
    fn original(&self, n: &str) -> Option<&String> {
        let num = |s: &str| s.parse::<usize>().ok().filter(|_| s.bytes().all(|b| b.is_ascii_digit()));
        let (note, form) = match n.split_once('-') {
            Some((a, b)) => (num(a)?, num(b).filter(|&f| f >= 2)?),
            None => (num(n)?, 1),
        };
        self.notes.get(note.checked_sub(1)?)?.1.get(form - 1)
    }
}

/// The note a link as `LockedLinks` keeps it names (`[[slug|words]]`, or
/// typed out with its brackets escaped).
fn target_of(original: &str) -> Option<String> {
    let inner = original.strip_prefix("[[").or_else(|| original.strip_prefix(r"\[\["))?;
    let mut target = String::new();
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek().is_some_and(char::is_ascii_punctuation) => {
                // `\|` in a table cell is still the `|` before an alias.
                match chars.next() {
                    Some('|' | ']') | None => break,
                    Some(e) => target.push(e),
                }
            }
            '|' | ']' => break,
            c => target.push(c),
        }
    }
    Some(links::NoteLink::parse_target(&target).note).filter(|n| !n.is_empty())
}

/// `original` with every letter and digit as `with`: the same Markdown,
/// other words.
fn masked(original: &str, with: char) -> String {
    original.chars().map(|c| if c.is_alphanumeric() || !c.is_ascii() { with } else { c }).collect()
}

/// `md` with every "link not shown N" as "link not shown ", to compare two
/// reads that number their links differently.
fn without_numbers(md: &str) -> String {
    let mut parts = md.split(PLACEHOLDER);
    let mut out = parts.next().unwrap_or_default().to_string();
    for p in parts {
        out.push_str(PLACEHOLDER);
        out.push_str(p.trim_start_matches(|c: char| c.is_ascii_digit() || c == '-'));
    }
    out
}

/// Where a text is written: a block's runs, a table cell (its `|`
/// escaped), or the raw text (no marks) of a callout or a code block. A
/// link mark there is kept with its brackets: its bare words would show at
/// the next read.
#[derive(Clone, Copy)]
enum Where {
    Run,
    Cell,
    Raw,
}

impl LockedLinks {
    /// The placeholder (without brackets) for `original`, a link to `note`
    /// as written: the target's number, and a second one for each other
    /// form of link to it.
    fn placeholder(&mut self, note: Unseen, original: &str) -> String {
        let n = match self.notes.iter().position(|(k, _)| *k == note) {
            Some(i) => i,
            None => {
                self.notes.push((note, Vec::new()));
                self.notes.len() - 1
            }
        };
        let forms = &mut self.notes[n].1;
        let f = match forms.iter().position(|o| o == original) {
            Some(f) => f,
            None => {
                forms.push(original.to_string());
                forms.len() - 1
            }
        };
        match f {
            0 => format!("{PLACEHOLDER}{}", n + 1),
            f => format!("{PLACEHOLDER}{}-{}", n + 1, f + 1),
        }
    }
}

/// `md` with each placeholder (`[[link not shown N]]`, an embed's `!`
/// too) as the plain words "a link not shown": a reply he puts into a
/// note never holds placeholder text, nor a link (insert-selection).
pub fn placeholders_as_words(md: &str) -> String {
    let mut out = String::with_capacity(md.len());
    let mut last = 0;
    for (r, inner) in wiki_spans(md) {
        if !inner.starts_with(PLACEHOLDER) {
            continue;
        }
        let start = if r.start > last && md[..r.start].ends_with('!') { r.start - 1 } else { r.start };
        out.push_str(&md[last..start]);
        out.push_str(UNSEEN_WORDS);
        last = r.end;
    }
    out.push_str(&md[last..]);
    out
}

/// `md` with a placeholder inside a web link's words, which the writer
/// escapes (`\[\[link not shown 1\]\]`), as everywhere else, so it's put
/// back when it's written back.
fn unescaped_placeholders(md: &str) -> String {
    let open = format!(r"\[\[{PLACEHOLDER}");
    let mut out = String::with_capacity(md.len());
    let mut rest = md;
    while let Some(i) = rest.find(&open) {
        let after = &rest[i + open.len()..];
        let n = after.len() - after.trim_start_matches(|c: char| c.is_ascii_digit() || c == '-').len();
        out.push_str(&rest[..i]);
        match after[n..].strip_prefix(r"\]\]").filter(|_| n > 0) {
            Some(tail) => {
                out.push_str(&format!("[[{PLACEHOLDER}{}]]", &after[..n]));
                rest = tail;
            }
            None => {
                out.push_str(&open);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Every `[[…]]` in `s` (embeds' too, without their `!`): where it is,
/// brackets included, and what's inside. Of `[[[a]]]`, the inner `[[a]]`.
pub fn wiki_spans(s: &str) -> Vec<(std::ops::Range<usize>, &str)> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = s[from..].find("[[").map(|i| i + from) {
        let Some(len) = s[i + 2..].find("]]") else { break };
        let inner = &s[i + 2..i + 2 + len];
        if inner.starts_with('[') {
            from = i + 1;
            continue;
        }
        if inner.contains("[[") || inner.contains('\n') {
            from = i + 2;
            continue;
        }
        let end = i + 2 + len + 2;
        out.push((i..end, inner));
        from = end;
    }
    out
}

#[cfg(test)]
mod tests;
