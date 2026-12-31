//! A pack from a note and its subtree. Nothing is written anywhere: the
//! caller shows the pack (and what was left out) and decides.

use crate::rewrite::{Mapped, Secret, hide_links, is_web, map_parts, map_texts, no_new_pictures, picture_as_words, retain, rewrite_text};
use crate::{FORMAT, Manifest, Meta, NoteEntry, Pack, PackError, PictureEntry, note_file, note_key, picture_file};
use learning_skills_core::links::{NoteLink, first_words, resolve, shown_title};
use learning_skills_core::{Block, BlockKind, DocId, Document, Library, RichText};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// What a link out of the pack to a hidden note shows (`build_hiding`).
pub const HIDDEN_LINK: &str = "a linked note";

/// The notes a link out of the pack shows nothing of (`build_hiding`).
#[derive(Debug, Clone, Default)]
pub struct Hidden {
    pub notes: HashSet<DocId>,
    /// Notes no longer in the library, each its slug and its title: a link
    /// to one still shows its words.
    pub gone: Vec<(String, String)>,
}

impl Hidden {
    /// A note that was deleted, hidden like the others.
    pub fn add_gone(&mut self, slug: &str, title: &str) {
        self.gone.push((slug.to_string(), title.to_string()));
    }
}

/// A title as a link may be typed for it: as shown, and as written (its
/// Markdown not stripped).
fn typed_titles(title: &str) -> [String; 2] {
    [shown_title(title).to_lowercase(), title.trim().to_lowercase()]
}

/// Which links out of a pack mean a hidden note.
struct Hider<'a> {
    lib: &'a Library,
    pack: HashSet<DocId>,
    outside: HashSet<DocId>,
    /// `[[…]]` typed by title may mean any note with that title: one
    /// hidden note among them is enough to hide it, unless the pack has
    /// the title.
    titles: HashMap<String, DocId>,
    /// The deleted ones, by slug and by title.
    gone: HashMap<String, usize>,
    /// Every hidden title, the longest first ("Exam answers" before
    /// "Exam"), with the note it means.
    names: Vec<(String, Secret)>,
}

impl<'a> Hider<'a> {
    fn new(lib: &'a Library, hidden: &'a Hidden, pack: HashSet<DocId>) -> Self {
        let outside: HashSet<DocId> = hidden.notes.difference(&pack).copied().collect();
        // The oldest of several with one title, so each build names the same.
        let mut newest_first: Vec<DocId> = outside.iter().copied().collect();
        newest_first.sort_by_key(|id| std::cmp::Reverse(id.0));
        let titles = newest_first.into_iter().filter_map(|id| Some((id, lib.get(id)?))).flat_map(|(id, d)| typed_titles(&d.title.text).map(|t| (t, id))).filter(|(t, _)| !t.is_empty()).collect();
        // The first of several with one title, as above.
        let mut gone = HashMap::new();
        for (i, (slug, title)) in hidden.gone.iter().enumerate() {
            let titles = if title.trim().is_empty() { vec![] } else { typed_titles(title).to_vec() };
            for name in [slug.clone()].into_iter().chain(titles).filter(|n| !n.is_empty()) {
                gone.entry(name).or_insert(i);
            }
        }
        let mut hider = Hider { lib, pack, outside, titles, gone, names: Vec::new() };
        // Not "untitled", what a note without a title shows.
        let all: std::collections::BTreeSet<&String> = hider.titles.keys().chain(hider.gone.keys()).filter(|n| !n.is_empty() && *n != "untitled").collect();
        let mut names: Vec<(String, Secret)> = all.into_iter().filter_map(|n| Some((n.clone(), hider.hidden(n)?))).collect();
        // Typed in a table, a title's own `|` may be escaped.
        let escaped: Vec<_> = names.iter().filter(|(n, _)| n.contains('|')).map(|(n, s)| (n.replace('|', "\\|"), *s)).collect();
        names.extend(escaped);
        names.sort_by_key(|(n, _)| std::cmp::Reverse(n.len()));
        hider.names = names;
        hider
    }

    /// The hidden note a link's target (a slug or a title) means, if any.
    fn hidden(&self, target: &str) -> Option<Secret> {
        if self.outside.is_empty() && self.gone.is_empty() {
            return None;
        }
        if let Some(id) = self.lib.id_for_slug(target) {
            return self.outside.contains(&id).then_some(Secret::Note(id));
        }
        let title = target.trim().to_lowercase();
        let reached = resolve(self.lib, target);
        if let Some(&id) = self.titles.get(&title) {
            return (!reached.is_some_and(|t| self.pack.contains(&t))).then_some(Secret::Note(id));
        }
        // A note that's here with that title is the one a link reaches.
        let gone = self.gone.get(target).or_else(|| self.gone.get(&title));
        gone.filter(|_| reached.is_none()).map(|&i| Secret::Gone(i))
    }

    /// `id`'s title as shown, without the hidden notes it names; `found`
    /// is told each.
    fn title(&self, id: DocId, found: &dyn Fn(Secret)) -> String {
        self.lib.get(id).map(|d| shown_title(&self.parts(id, &hide_links(&d.title, &|t| self.hidden(t), found), found).text)).unwrap_or_else(|| "Untitled".into())
    }

    /// `text`, in note `id`, with its links to a heading or a block of a
    /// note showing nothing of a hidden one those name (`part`).
    fn parts(&self, id: DocId, text: &RichText, found: &dyn Fn(Secret)) -> RichText {
        if self.outside.is_empty() && self.gone.is_empty() {
            return text.clone();
        }
        let part = |l: &NoteLink, shown: &str| {
            let to = if l.note.is_empty() { Some(id) } else { resolve(self.lib, &l.note) };
            self.part(to, l, shown, found)
        };
        let odd = |inner: &str| {
            let new = self.without_names(inner, &|name| name.contains(['|', '[', ']']), found);
            (new != inner).then_some(new)
        };
        map_parts(text, &part, &odd)
    }

    /// `link`, showing `shown`, to a heading or a block of note `id`. It
    /// carries a copy of that one's words, and they can name a hidden
    /// note: then it shows them as the heading or block reads in the pack.
    /// Words that aren't there any more (it was edited, moved or deleted
    /// since) have the hidden notes' titles taken out. `None`: as it is.
    fn part(&self, id: Option<DocId>, link: &NoteLink, shown: &str, found: &dyn Fn(Secret)) -> Option<(NoteLink, String)> {
        // A `|` typed escaped in a table leaves its backslash on the heading.
        let heading = link.heading.as_deref().map(|h| h.trim().trim_end_matches('\\').trim());
        if heading.is_none() && link.anchor.is_none() {
            return None;
        }
        let is_it = |b: &Block| match (&link.anchor, heading) {
            (Some(a), _) => b.anchor.as_ref() == Some(a),
            (None, Some(h)) => matches!(b.kind, BlockKind::Heading { .. }) && same(&b.text.text, h),
            (None, None) => false,
        };
        let block = id.and_then(|id| find(&self.lib.get(id)?.blocks, &is_it));
        let old = block.map(|b| b.text.text.as_str());
        let new = block.map(|b| hide_links(&b.text, &|t| self.hidden(t), found).text);
        let named = old != new.as_deref();
        let stale = |s: &str| self.without_names(s, &|_| true, found);

        let mut to = link.clone();
        let mut shows = None;
        match (heading.filter(|_| link.anchor.is_none()), &new) {
            // "Title › Heading", or the heading alone.
            (Some(h), Some(new)) => {
                if let Some(i) = shown.trim_end().len().checked_sub(h.len()).filter(|&i| shown.is_char_boundary(i) && same(&shown[i..], h)) {
                    // The title as it was then; one that's today's is
                    // looked at as the title it is (`as_shown`).
                    let title = shown[..i].trim_end().trim_end_matches('\u{203A}');
                    let today = id.and_then(|id| self.lib.get(id)).is_some_and(|d| same(title, &shown_title(&d.title.text)));
                    let before = if today { shown[..i].to_string() } else { stale(&shown[..i]) };
                    shows = Some(before + if named { new.trim() } else { &shown[i..] });
                }
                if named {
                    to.heading = Some(new.trim().to_string());
                }
            }
            (Some(h), None) => {
                let new = stale(h);
                if new != h {
                    to.heading = Some(new);
                }
            }
            // A block's first words.
            (None, Some(new)) => {
                let seen = shown.trim().trim_end_matches('\u{2026}').trim().to_lowercase();
                let begins = |s: &str| first_words(s, usize::MAX).to_lowercase().starts_with(&seen);
                if begins(new) {
                    shows = Some(shown.to_string());
                } else if old.is_some_and(begins) {
                    shows = Some(first_words(new, PREVIEW));
                }
            }
            (None, None) => {}
        }
        let shows = shows.unwrap_or_else(|| {
            // A cut title first: a shorter one in it would leave its rest.
            match link.anchor.as_ref().and_then(|_| self.cut_name(shown, found)) {
                Some(at) => format!("{}{HIDDEN_LINK}\u{2026}", stale(&shown[..at])),
                None => stale(shown),
            }
        });
        (to != *link || shows != shown).then_some((to, shows))
    }

    /// `s` with each hidden note's title in it (those `which` takes), as
    /// whole words and in any case, as `HIDDEN_LINK`.
    fn without_names(&self, s: &str, which: &dyn Fn(&str) -> bool, found: &dyn Fn(Secret)) -> String {
        let mut out = s.to_string();
        for (name, secret) in self.names.iter().filter(|(n, _)| which(n)) {
            let mut from = 0;
            while let Some(r) = whole_words(&out, name, from) {
                found(*secret);
                out.replace_range(r.clone(), HIDDEN_LINK);
                from = r.start + HIDDEN_LINK.len();
            }
        }
        out
    }

    /// Where a hidden note's title starts at the end of `s`, a preview cut
    /// short in the middle of it ("Page 2 of Exam…"). A block's first words
    /// are cut between words, or in one with no space before it.
    fn cut_name(&self, s: &str, found: &dyn Fn(Secret)) -> Option<usize> {
        let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        let body = s.trim_end().strip_suffix('\u{2026}')?.trim_end();
        // From the left: the most of a title that fits.
        for (i, c) in body.char_indices() {
            if word(Some(c)) && word(body[..i].chars().next_back()) {
                continue;
            }
            let end = body[i..].to_lowercase();
            if end.chars().filter(|c| c.is_alphanumeric()).count() < CUT_LEN {
                return None;
            }
            let starts = |name: &str| name.len() > end.len() && name.starts_with(&end);
            if let Some((_, secret)) = self.names.iter().find(|(n, _)| starts(n)) {
                found(*secret);
                return Some(i);
            }
        }
        None
    }
}

/// How many letters of a cut title it takes to know it by: "I told my…"
/// isn't "My diary".
const CUT_LEN: usize = 4;

/// Where `name` (in lower case) next is in `s` from `from`, whatever its
/// case there, not inside a longer word.
fn whole_words(s: &str, name: &str, from: usize) -> Option<std::ops::Range<usize>> {
    let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    let (first, last) = (name.chars().next(), name.chars().next_back());
    s[from..].char_indices().map(|(i, _)| i + from).find_map(|i| {
        let mut left = name;
        let mut end = i;
        for c in s[i..].chars() {
            if left.is_empty() {
                break;
            }
            for l in c.to_lowercase() {
                left = left.strip_prefix(l)?;
            }
            end += c.len_utf8();
        }
        let inside = (word(first) && word(s[..i].chars().next_back())) || (word(last) && word(s[end..].chars().next()));
        (left.is_empty() && !inside).then_some(i..end)
    })
}

/// How much of a block a link to it shows (the app's `wikilink::PREVIEW`).
const PREVIEW: usize = 60;

fn same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// The first block `is_it`, children included.
fn find<'b>(blocks: &'b [Block], is_it: &dyn Fn(&Block) -> bool) -> Option<&'b Block> {
    blocks.iter().find_map(|b| if is_it(b) { Some(b) } else { find(&b.children, is_it) })
}

/// `root`'s title as shown, a link in it to one of the `hidden` notes
/// outside its subtree as `HIDDEN_LINK`: what a pack's own title starts
/// from.
pub fn shown_title_hiding(lib: &Library, root: DocId, hidden: &Hidden) -> String {
    Hider::new(lib, hidden, subtree(lib, root).into_iter().collect()).title(root, &|_| ())
}

/// What one note lost on the way into the pack, for the preview.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LeftOut {
    /// The note's key (`p3`).
    pub key: String,
    pub recordings: usize,
    pub columns: usize,
    pub files: usize,
    /// Pictures whose file isn't in the assets folder, or isn't a picture
    /// we take.
    pub missing_pictures: usize,
    /// Links to notes outside the pack: now plain text. Each: the title
    /// the link showed (`HIDDEN_LINK` for a hidden note's).
    pub links_out: Vec<String>,
    /// The hidden notes it links to (`build_hiding`), each once.
    pub hidden: Vec<DocId>,
    /// The titles, as written, of the deleted ones, each once.
    pub gone: Vec<String>,
    /// Pictures loaded from the web: their addresses, now ordinary links.
    pub web_pictures: Vec<String>,
}

impl LeftOut {
    pub fn is_empty(&self) -> bool {
        self.recordings + self.columns + self.files + self.missing_pictures == 0 && self.links_out.is_empty() && self.hidden.is_empty() && self.gone.is_empty() && self.web_pictures.is_empty()
    }
}

#[derive(Debug, Clone)]
pub struct Built {
    pub pack: Pack,
    /// One per note that lost something, in the pack's order.
    pub left_out: Vec<LeftOut>,
}

/// `root` and every note under it, in tree order (a note, then its
/// children, in order).
fn subtree(lib: &Library, root: DocId) -> Vec<DocId> {
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        out.push(id);
        stack.extend(lib.children(id).iter().rev().copied());
    }
    out
}

/// A note's title as one plain line, within the limit.
fn title_line(title: &str) -> String {
    let t: String = title.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    t.trim().chars().take(crate::MAX_TITLE).collect()
}


/// The pack of `root` and its subtree: each note's body as Markdown, its
/// links to notes in the pack as `[[pN]]`, links out as plain text, its
/// pictures from `assets` named by their hash. Recordings, columns and
/// attached files are left out (they're counted in `left_out`).
pub fn build(lib: &Library, root: DocId, assets: &Path, meta: Meta) -> Result<Built, PackError> {
    build_hiding(lib, root, assets, meta, &Hidden::default())
}

/// `build`, where a link out to one of the `hidden` notes shows
/// `HIDDEN_LINK`, whatever it showed: the note's title, an older one, an
/// alias or its slug; and so does one to a hidden note that's `gone`
/// (`LeftOut::gone` names it). A hidden note in the pack itself is linked as any
/// other: whether it's published is the caller's question.
pub fn build_hiding(lib: &Library, root: DocId, assets: &Path, meta: Meta, hidden: &Hidden) -> Result<Built, PackError> {
    if lib.get(root).is_none() {
        return Err(PackError::NoSuchNote);
    }
    meta.check()?;
    let ids = subtree(lib, root);
    if ids.len() > crate::MAX_NOTES {
        return Err(PackError::TooBig(format!("{} notes (at most {})", ids.len(), crate::MAX_NOTES)));
    }
    let key_of: HashMap<DocId, String> = ids.iter().enumerate().map(|(i, &id)| (id, note_key(i))).collect();
    let key_for_slug = |slug: &str| lib.id_for_slug(slug).and_then(|id| key_of.get(&id).cloned());
    let hider = Hider::new(lib, hidden, key_of.keys().copied().collect());
    let hidden_note = |target: &str| hider.hidden(target);

    let mut entries = Vec::new();
    let mut notes = Vec::new();
    let mut pictures: Vec<(PictureEntry, Vec<u8>)> = Vec::new();
    let mut left_out = Vec::new();
    for (i, &id) in ids.iter().enumerate() {
        let doc = lib.get(id).ok_or(PackError::NoSuchNote)?;
        let mut lost = LeftOut { key: note_key(i), ..Default::default() };
        let mut blocks = doc.blocks.clone();

        // Blocks a pack doesn't carry, and pictures: from the assets
        // folder by hash, one from the web as a link to it (shown, it would
        // tell that website who opened the note), anything else (a path on
        // this Mac) left out.
        retain(&mut blocks, &mut |b| match &mut b.kind {
            BlockKind::Audio { .. } => {
                lost.recordings += 1;
                false
            }
            BlockKind::Columns => {
                lost.columns += 1;
                false
            }
            BlockKind::File { .. } => {
                lost.files += 1;
                false
            }
            BlockKind::Image { src, alt, .. } => {
                if is_web(src) {
                    let text = picture_as_words(src, alt.as_deref());
                    lost.web_pictures.push(std::mem::take(src));
                    b.text = text;
                    b.kind = BlockKind::Text;
                    return true;
                }
                let Some(path) = learning_skills_store::assets::path_in(assets, src) else {
                    lost.missing_pictures += 1;
                    return false;
                };
                let ext = src.rsplit_once('.').map_or("", |(_, e)| e).to_ascii_lowercase();
                // An SVG isn't read here (it could crash this program): it's
                // checked by whoever reads the pack, the server too.
                let ok = std::fs::read(&path).ok().filter(|bytes| {
                    bytes.len() as u64 <= learning_skills_store::assets::max_bytes(&ext) && (learning_skills_store::assets::is_svg_ext(&ext) || learning_skills_store::assets::check_picture_as(bytes, &ext).is_ok())
                });
                let Some(bytes) = ok else {
                    lost.missing_pictures += 1;
                    return false;
                };
                let file = picture_file(&bytes, &ext);
                if !pictures.iter().any(|(p, _)| p.file == file) {
                    let sha256 = learning_skills_store::assets::sha256_hex(&bytes);
                    pictures.push((PictureEntry { file: file.clone(), sha256, bytes: bytes.len() as u64 }, bytes));
                }
                *src = format!("pictures/{file}");
                true
            }
            _ => true,
        });

        // Links: into the pack by key; out of it as plain text showing the
        // linked note's title (never its slug).
        let links_out = std::cell::RefCell::new(Vec::new());
        let hidden_here = std::cell::RefCell::new(Vec::new());
        let gone_here = std::cell::RefCell::new(Vec::<String>::new());
        let found = |secret: Secret| {
            let id = match secret {
                Secret::Note(id) => id,
                Secret::Gone(i) => {
                    let (title, mut g) = (&hidden.gone[i].1, gone_here.borrow_mut());
                    if !g.contains(title) {
                        g.push(title.clone());
                    }
                    return;
                }
            };
            let mut h = hidden_here.borrow_mut();
            if !h.contains(&id) {
                h.push(id);
            }
        };
        let hide = |t: &RichText| {
            let t = hide_links(t, &hidden_note, &|secret| {
                links_out.borrow_mut().push(HIDDEN_LINK.to_string());
                found(secret);
            });
            // The heading or the block a link goes to can name one too.
            hider.parts(id, &t, &found)
        };
        // A linked note's title can name a hidden one in turn; so can the
        // words of a link made from that title.
        let title_of = |id: DocId| hider.title(id, &found);
        let as_shown = |target: Option<DocId>, shown: &str| -> String {
            let Some((t, d)) = target.and_then(|t| Some((t, lib.get(t)?))) else { return shown.to_string() };
            let title = shown_title(&d.title.text).to_lowercase();
            // The title, or "Title › Heading".
            let ends = shown.match_indices(" \u{203A} ").map(|(i, _)| i).chain([shown.len()]);
            let Some(end) = ends.into_iter().find(|&i| shown[..i].trim().to_lowercase() == title) else { return shown.to_string() };
            let named = std::cell::Cell::new(false);
            let title = hider.title(t, &|s| {
                named.set(true);
                found(s);
            });
            if named.get() { title + &shown[end..] } else { shown.to_string() }
        };
        let mark = |l: &NoteLink, shown: &str| -> Mapped {
            let target = lib.id_for_slug(&l.note);
            let text = if shown == l.note {
                Some(target.map(title_of).unwrap_or_else(|| "a note".into()))
            } else {
                Some(as_shown(target, shown)).filter(|t| t != shown)
            };
            match key_for_slug(&l.note) {
                Some(k) => Mapped { link: Some(NoteLink { note: k, ..l.clone() }), text },
                None => {
                    links_out.borrow_mut().push(text.clone().unwrap_or_else(|| shown.to_string()));
                    Mapped { link: None, text }
                }
            }
        };
        let plain = |l: &NoteLink, alias: Option<&str>, _inner: &str| -> Mapped {
            let target = resolve(lib, &l.note);
            let shown = match target {
                Some(t) if alias.is_none() && lib.id_for_slug(&l.note).is_some() => title_of(t),
                _ => as_shown(target, alias.unwrap_or(&l.note)),
            };
            match target.and_then(|t| key_of.get(&t).cloned()) {
                Some(k) => Mapped { link: Some(NoteLink { note: k, ..l.clone() }), text: Some(shown) },
                None => {
                    links_out.borrow_mut().push(shown.clone());
                    Mapped { link: None, text: Some(shown) }
                }
            }
        };
        map_texts(&mut blocks, &|t: &RichText| rewrite_text(&hide(t), &mark, &plain));
        // `[[…]]` typed in a picture's description or in the title isn't a
        // link, but it can name a hidden note all the same.
        retain(&mut blocks, &mut |b| {
            if let BlockKind::Image { alt: Some(alt), .. } = &mut b.kind {
                *alt = hide(&RichText::plain(alt.clone())).text;
            }
            true
        });
        let title = title_line(&hide(&doc.title).text);
        lost.links_out = links_out.into_inner();
        lost.hidden = hidden_here.into_inner();
        lost.gone = gone_here.into_inner();

        let own = |src: &str| src.strip_prefix("pictures/").is_some_and(|f| pictures.iter().any(|(p, _)| p.file == f));
        let blocks = no_new_pictures(blocks, &own, &mut |src| {
            if is_web(src) {
                lost.web_pictures.push(src.to_string());
            }
        });
        let body = Document { blocks, ..Default::default() };
        notes.push(learning_skills_core::format::markdown::to_markdown(&body));
        let parent = (i > 0).then(|| lib.parent(id).and_then(|p| key_of.get(&p).cloned())).flatten();
        entries.push(NoteEntry { file: note_file(i), key: note_key(i), parent, title });
        if !lost.is_empty() {
            left_out.push(lost);
        }
    }
    let (pics, bytes): (Vec<_>, Vec<_>) = pictures.into_iter().unzip();
    let mut pack = Pack {
        manifest: Manifest { format: FORMAT, meta, notes: entries, pictures: pics, sha256: String::new() },
        notes,
        pictures: bytes,
    };
    pack.seal();
    pack.check()?;
    Ok(Built { pack, left_out })
}
