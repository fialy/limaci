//! Walking a note's blocks to rewrite their links, for `build` and
//! `import`. A note link is a link mark `note:<slug>…` on the text it
//! shows; `[[…]]` written as plain text (outside code) also counts as a
//! link, by slug or by title (`links::doc_links`), so it's rewritten too.

use learning_skills_core::links::{NoteLink, parse_wiki, plain_wiki_spans};
use learning_skills_core::{Block, BlockId, BlockKind, DocId, Document, Marks, RichText};

/// What a link becomes: a note link (`None`: no link, plain text), and
/// the text it shows (`None`: as it was).
pub(crate) struct Mapped {
    pub link: Option<NoteLink>,
    pub text: Option<String>,
}

/// Web and mail links stay; any other scheme (`file:`, `javascript:`, an
/// app's own) is dropped, its text kept.
fn safe_url(url: &str) -> bool {
    let u = url.trim().to_ascii_lowercase();
    u.starts_with("https://") || u.starts_with("http://") || u.starts_with("mailto:")
}

/// `text` with each note link mark given to `mark` (with the text it
/// shows), and each `[[…]]` written as text given to `plain` (with its
/// alias). A link to the note itself (`[[#^a]]`) stays.
pub(crate) fn rewrite_text(
    text: &RichText,
    mark: &dyn Fn(&NoteLink, &str) -> Mapped,
    plain: &dyn Fn(&NoteLink, Option<&str>, &str) -> Mapped,
) -> RichText {
    let mut out = RichText::default();
    for (r, m) in text.spans() {
        let s = &text.text[r];
        match m.link.as_deref() {
            Some(url) => match NoteLink::from_url(url) {
                Some(l) if l.note.is_empty() => out.push(s, m.clone()),
                Some(l) => {
                    let to = mark(&l, s);
                    let mut m = m.clone();
                    m.link = to.link.map(|l| l.url());
                    out.push(to.text.as_deref().unwrap_or(s), m);
                }
                None => {
                    let mut m = m.clone();
                    if !safe_url(url) {
                        m.link = None;
                    }
                    out.push(s, m);
                }
            },
            None if m.code => out.push(s, m.clone()),
            None => push_plain(&mut out, s, m, plain),
        }
    }
    out.normalize_runs();
    out
}

/// The hidden note a link means.
#[derive(Clone, Copy)]
pub(crate) enum Secret {
    Note(DocId),
    /// One no longer in the library: its place in `Hidden::gone`.
    Gone(usize),
}

/// `text` with every link to a hidden note as the plain words
/// `HIDDEN_LINK`: a link mark (once, however many formatted runs it's
/// split over), and `[[…]]` typed as text, an embed's `![[…]]` and one
/// split over runs too, but not in code. `hidden`: the hidden note a
/// target (a slug or a title) means, if any; `found` is told each.
pub(crate) fn hide_links(text: &RichText, hidden: &dyn Fn(&str) -> Option<Secret>, found: &dyn Fn(Secret)) -> RichText {
    // In a table a title's own `|` may be typed escaped too.
    let hidden = &|t: &str| hidden(t).or_else(|| t.contains("\\|").then(|| hidden(&t.replace("\\|", "|"))).flatten());
    // Runs that fall short of the text would drop its end.
    let mut text = text.clone();
    text.normalize_runs();
    let mut marks = RichText::default();
    let mut spans = text.spans().peekable();
    while let Some((mut r, m)) = spans.next() {
        let to = m.link.as_deref().and_then(NoteLink::from_url).filter(|l| !l.note.is_empty()).and_then(|l| hidden(&l.note));
        let Some(id) = to else {
            marks.push(&text.text[r], m.clone());
            continue;
        };
        while let Some((next, _)) = spans.next_if(|(_, n)| n.link == m.link) {
            r.end = next.end;
        }
        let shown = &text.text[r];
        let plain = Marks { link: None, code: false, inline: None, ..m.clone() };
        // Spaces inside the link's ends stay, so words don't join.
        let core = shown.trim();
        let lead = shown.len() - shown.trim_start().len();
        marks.push(&shown[..lead], plain.clone());
        if !core.is_empty() {
            found(id);
            marks.push(crate::HIDDEN_LINK, plain.clone());
            marks.push(&shown[lead + core.len()..], plain);
        }
    }

    let mut out = RichText::default();
    let mut at = 0;
    for mut r in typed_links(&marks.text) {
        let start = r.start + marks.text[r.clone()].find("[[").map_or(0, |i| i + 2);
        // A title can end in a bracket (`[[Exam [v2]]]`), start with one
        // (`[[[Draft] Exam]]`), or both (`[[[Draft]]]`): as much as fits.
        let more = marks.text[r.end..].starts_with(']');
        let before = start > at + 2 && marks.text[at..start - 2].ends_with('[');
        let hit = (more && before)
            .then(|| hidden(&marks.text[start - 1..r.end - 1]))
            .flatten()
            .map(|id| (id, true, true))
            .or_else(|| more.then(|| hidden(&marks.text[start..r.end - 1])).flatten().map(|id| (id, false, true)))
            .or_else(|| typed_target(&marks.text[start..r.end - 2], hidden).map(|id| (id, false, false)))
            .or_else(|| before.then(|| typed_target(&marks.text[start - 1..r.end - 2], hidden)).flatten().map(|id| (id, true, false)));
        let Some((id, earlier, longer)) = hit else { continue };
        if earlier {
            r.start = start - 3;
            // An embed's `!`.
            if marks.text[at..r.start].ends_with('!') {
                r.start -= 1;
            }
        }
        if longer {
            r.end += 1;
        }
        if marks.all_marks(r.clone(), |m| m.code) {
            continue;
        }
        found(id);
        out.append(&marks.slice(at..r.start));
        let m = marks.marks_at_run(r.start);
        out.push(crate::HIDDEN_LINK, Marks { code: false, inline: None, ..m });
        at = r.end;
    }
    if at == 0 {
        return marks;
    }
    out.append(&marks.slice(at..marks.len()));
    out
}

/// What a link to a part of a note becomes, given the link and its words.
type MapPart<'a> = dyn Fn(&NoteLink, &str) -> Option<(NoteLink, String)> + 'a;

/// `text` with its links to a part of a note (a heading, a block) as `part`
/// says, given the link and the words it shows (none for `[[…]]` typed
/// without an alias): `None` leaves one as it is. Link marks, and `[[…]]`
/// typed as text outside code, an embed's too. `odd`: what's inside a
/// typed one to a heading, when a title in it can't be read as a link's
/// (it has a `|` or a bracket).
pub(crate) fn map_parts(text: &RichText, part: &MapPart, odd: &dyn Fn(&str) -> Option<String>) -> RichText {
    let mut text = text.clone();
    text.normalize_runs();
    let mut marks = RichText::default();
    let mut spans = text.spans().peekable();
    while let Some((mut r, m)) = spans.next() {
        let Some(l) = m.link.as_deref().and_then(NoteLink::from_url) else {
            marks.push(&text.text[r], m.clone());
            continue;
        };
        // One link, however many formatted runs it's split over.
        let mut runs = vec![(r.clone(), m)];
        while let Some((next, nm)) = spans.next_if(|(_, n)| n.link == m.link) {
            r.end = next.end;
            runs.push((next, nm));
        }
        match part(&l, &text.text[r.clone()]) {
            Some((l, shown)) if shown != text.text[r.clone()] => marks.push(&shown, Marks { link: Some(l.url()), ..m.clone() }),
            to => {
                let url = to.map(|(l, _)| l.url()).or_else(|| m.link.clone());
                for (r, m) in runs {
                    marks.push(&text.text[r], Marks { link: url.clone(), ..m.clone() });
                }
            }
        }
    }

    let mut out = RichText::default();
    let mut at = 0;
    for r in typed_links(&marks.text) {
        let start = r.start + marks.text[r.clone()].find("[[").map_or(0, |i| i + 2);
        if marks.all_marks(r.clone(), |m| m.code) {
            continue;
        }
        let typed = &marks.text[start..r.end - 2];
        // A title at its end can end in a bracket: `[[Halves#[Draft]]]`.
        let longer = marks.text[r.end..].starts_with(']').then(|| &marks.text[start..r.end - 1]).filter(|t| t.contains('#')).and_then(odd);
        let end = if longer.is_some() { r.end - 1 } else { r.end - 2 };
        let new = longer.or_else(|| typed.contains('#').then(|| odd(typed)).flatten()).or_else(|| {
            let (l, alias) = parse_wiki(typed)?;
            let (l, shown) = part(&l, alias.as_deref().unwrap_or(""))?;
            Some(if alias.is_some() { format!("{}|{shown}", l.target()) } else { l.target() })
        });
        let Some(new) = new else { continue };
        out.append(&marks.slice(at..start));
        out.push(&new, marks.marks_at_run(start));
        at = end;
    }
    if at == 0 {
        return marks;
    }
    out.append(&marks.slice(at..marks.len()));
    out
}

/// The hidden note `[[inner]]` means: by its target, or by a title that
/// has a link's own `#` or `|` in it, which cut the target short.
fn typed_target(inner: &str, hidden: &dyn Fn(&str) -> Option<Secret>) -> Option<Secret> {
    // In a table an alias's `|` may be typed escaped (`\|`).
    let try_one = |t: &str| hidden(t.strip_suffix('\\').unwrap_or(t));
    parse_wiki(inner)
        .and_then(|(l, _)| try_one(&l.note))
        .or_else(|| inner.match_indices(['#', '|']).map(|(i, _)| &inner[..i]).chain([inner]).find_map(try_one))
}

/// Every innermost `[[…]]` in `s`, brackets included, and an embed's `!`.
fn typed_links(s: &str) -> Vec<std::ops::Range<usize>> {
    let mut out: Vec<std::ops::Range<usize>> = Vec::new();
    let mut from = 0;
    while let Some(close) = s[from..].find("]]").map(|i| i + from) {
        if let Some(open) = s[from..close].rfind("[[").map(|i| i + from) {
            let start = if s[from..open].ends_with('!') { open - 1 } else { open };
            out.push(start..close + 2);
        }
        from = close + 2;
    }
    out
}

/// Plain text `s`, its `[[…]]` spans rewritten by `plain`.
fn push_plain(out: &mut RichText, s: &str, m: &Marks, plain: &dyn Fn(&NoteLink, Option<&str>, &str) -> Mapped) {
    let mut at = 0;
    for (r, inner) in plain_wiki_spans(s) {
        let Some((l, alias)) = parse_wiki(inner) else { continue };
        if l.note.is_empty() {
            continue;
        }
        out.push(&s[at..r.start], m.clone());
        let to = plain(&l, alias.as_deref(), inner);
        let shown = to.text.unwrap_or_else(|| alias.clone().unwrap_or_else(|| l.note.clone()));
        let mut lm = m.clone();
        lm.link = to.link.map(|l| l.url());
        out.push(&shown, lm);
        at = r.end;
    }
    out.push(&s[at..], m.clone());
}

/// `f` on every text in `blocks` that can hold links: blocks' text (not
/// code blocks') and table cells, children included.
pub(crate) fn map_texts(blocks: &mut [Block], f: &dyn Fn(&RichText) -> RichText) {
    for b in blocks {
        match &mut b.kind {
            BlockKind::Code { .. } => {}
            BlockKind::Table(t) => {
                for row in &mut t.rows {
                    for cell in row {
                        cell.text = f(&cell.text);
                    }
                }
                b.text = f(&b.text);
            }
            _ => b.text = f(&b.text),
        }
        map_texts(&mut b.children, f);
    }
}

/// `keep` on every block, children included (a block dropped takes its
/// children with it).
pub(crate) fn retain(blocks: &mut Vec<Block>, keep: &mut dyn FnMut(&mut Block) -> bool) {
    blocks.retain_mut(|b| keep(b));
    for b in blocks {
        retain(&mut b.children, keep);
    }
}

/// Whether a picture's address is on the web.
pub fn is_web(src: &str) -> bool {
    let s = src.to_ascii_lowercase();
    s.starts_with("https://") || s.starts_with("http://")
}

/// A picture a pack doesn't hold, as words: its description, and its
/// address as an ordinary link when it's on the web.
pub fn picture_as_words(src: &str, alt: Option<&str>) -> RichText {
    let mut text = RichText::default();
    if let Some(alt) = alt.map(str::trim).filter(|a| !a.is_empty()) {
        text.push(&format!("{alt}: "), Marks::default());
    }
    text.push(src, Marks { link: is_web(src).then(|| src.to_string()), ..Marks::default() });
    text
}

/// A note's words can read as a picture once it's written as Markdown and
/// read back, as an edit on another device does (`!` before a link, or
/// `![a](https://…)` typed under a `<!-- comment -->`). `blocks`, with
/// each such picture that isn't one of the pack's `own` as words that
/// stay words; `found` is told its address. Should words made for it still
/// read as one after a few rounds, the note loses its `!`s.
pub(crate) fn no_new_pictures(mut blocks: Vec<Block>, own: &dyn Fn(&str) -> bool, found: &mut dyn FnMut(&str)) -> Vec<Block> {
    use learning_skills_core::format::markdown::{from_markdown, to_markdown};
    for _ in 0..4 {
        let doc = Document { blocks, ..Default::default() };
        let md = to_markdown(&doc);
        blocks = doc.blocks;
        if !md.contains(['!', '&']) {
            return blocks;
        }
        let mut back = from_markdown(&md);
        let mut new = false;
        retain(&mut back, &mut |b| {
            if let BlockKind::Image { src, alt, .. } = &b.kind
                && !own(src)
            {
                found(src);
                new = true;
                b.text = picture_as_words(src, alt.as_deref());
                b.kind = BlockKind::Text;
            }
            true
        });
        if !new {
            return blocks;
        }
        blocks = back;
    }
    map_texts(&mut blocks, &|t: &RichText| {
        let mut out = RichText::default();
        for (r, m) in t.spans() {
            out.push(&t.text[r].replace('!', ""), m.clone());
        }
        out
    });
    blocks
}

/// New random 63-bit ids for every block and table cell, all different:
/// what `keep_ids` gives blocks that match no old one.
pub(crate) fn fresh_ids(blocks: &mut [Block]) {
    let mut used = std::collections::HashSet::new();
    let mut fresh = || loop {
        let id = learning_skills_core::block::random_block_id();
        if used.insert(id) {
            return BlockId(id);
        }
    };
    fn walk(blocks: &mut [Block], fresh: &mut dyn FnMut() -> BlockId) {
        for b in blocks {
            b.id = fresh();
            if let BlockKind::Table(t) = &mut b.kind {
                for row in &mut t.rows {
                    for cell in row {
                        cell.id = fresh();
                    }
                }
            }
            walk(&mut b.children, fresh);
        }
    }
    walk(blocks, &mut fresh);
}
