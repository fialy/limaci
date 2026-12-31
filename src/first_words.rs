//! A note's first line of words, as a title: what a note without a title
//! gets from its text (`app::auto_title`, and the AI's tools).

use learning_skills_core::ai_access::AiAccess;
use learning_skills_core::editor::step_forward;
use learning_skills_core::{Block, BlockId, BlockKind, Library};
use std::ops::Range;

/// About the most characters a title made here has.
pub const MAX: usize = 60;

/// The first line with words, in its block.
#[derive(Clone, Debug, PartialEq)]
pub struct FirstLine {
    pub block: BlockId,
    /// Its words as a title.
    pub title: String,
    /// Where the line ends in the block's text.
    pub end: usize,
}

/// The first line with words in `blocks`, those of a code block, a table,
/// a picture, a file or a recording aside. `without`: the parts of a
/// block's text that are left out.
pub fn first_line(blocks: &[Block], without: &dyn Fn(&Block) -> Vec<Range<usize>>) -> Option<FirstLine> {
    blocks.iter().find_map(|b| {
        let own = has_words(&b.kind).then(|| {
            let mut text = b.text.text.clone();
            for cut in without(b) {
                // As many blanks, so the line's end stays where it is.
                if text.get(cut.clone()).is_some() {
                    text.replace_range(cut.clone(), &" ".repeat(cut.len()));
                }
            }
            line_in(b, &text)
        });
        own.flatten().or_else(|| first_line(&b.children, without))
    })
}

/// The title a note with these blocks gets; `None` without any words.
pub fn title_from(lib: &Library, access: &AiAccess, blocks: &[Block]) -> Option<String> {
    first_line(blocks, &|b| unseen_links(lib, &|| Some(access.clone()), b)).map(|l| l.title)
}

/// The links in `b` the AI may not see (a locked note's, or no note's:
/// `AiAccess::unseen`). A title is words of its own, which the AI reads,
/// so a locked note's name never goes into one. `access`: read only for a
/// block with links; `None`, it can't be read, leaves every link out.
pub fn unseen_links(lib: &Library, access: &dyn Fn() -> Option<AiAccess>, b: &Block) -> Vec<Range<usize>> {
    use learning_skills_core::links::{NoteLink, parse_wiki};
    let mut to: Vec<(Range<usize>, String)> = vec![];
    for (r, m) in b.text.spans() {
        if let Some(l) = m.link.as_deref().and_then(NoteLink::from_url) {
            to.push((r, l.note));
        }
    }
    // As the AI's own reading of a text finds them.
    for (r, inner) in learning_skills_core::ai_access::wiki_spans(&b.text.text) {
        if let Some((l, _)) = parse_wiki(inner) {
            to.push((r, l.note));
        }
    }
    to.retain(|(_, note)| !note.is_empty());
    if to.is_empty() {
        return vec![];
    }
    let access = access();
    to.into_iter().filter(|(_, note)| access.as_ref().is_none_or(|a| a.unseen_target(lib, note))).map(|(r, _)| r).collect()
}

/// A block of words, not of code, a table, a picture, a file or sound.
pub fn has_words(kind: &BlockKind) -> bool {
    use BlockKind as K;
    matches!(kind, K::Text | K::Heading { .. } | K::Bullet | K::Ordered | K::Todo { .. } | K::Quote | K::Callout)
}

fn line_in(b: &Block, text: &str) -> Option<FirstLine> {
    let mut at = 0;
    for line in text.split(['\n', '\r', '\u{2028}', '\u{2029}']) {
        let end = at + line.len();
        let words = plain(line, &b.kind);
        if !words.is_empty() {
            return Some(FirstLine { block: b.id, title: shorten(&words), end });
        }
        // Past the character it ended at.
        at = end + text[end..].chars().next().map_or(0, char::len_utf8);
    }
    None
}

/// `line` without Markdown still being typed (the editor turns finished
/// Markdown into blocks and marks itself), its blanks single.
fn plain(line: &str, kind: &BlockKind) -> String {
    let mut line = line.trim();
    if matches!(kind, BlockKind::Text) {
        if line.starts_with("```") {
            return String::new();
        }
        let hashes = line.len() - line.trim_start_matches('#').len();
        let marker = match line.as_bytes() {
            [b'#', ..] if hashes <= 6 => hashes,
            [b'-' | b'*' | b'+' | b'>', ..] => 1,
            [b'1', b'.' | b')', ..] => 2,
            _ => 0,
        };
        line = after_marker(line, marker);
    }
    if matches!(kind, BlockKind::Text | BlockKind::Bullet) {
        let boxed = ["[]", "[ ]", "[x]", "[X]"].iter().find(|b| line.starts_with(**b)).map_or(0, |b| b.len());
        line = after_marker(line, boxed);
    }
    // Only signs: a rule, or a marker half typed ("[ ", "**").
    if line.chars().all(|c| c.is_whitespace() || "#-*+>_`~=[]()|".contains(c)) {
        return String::new();
    }
    // A `[` at the end begins a link.
    let line = links_as_words(line.trim_end_matches('['));
    line.split_whitespace().map(unmarked).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

/// `line` after its marker of `len` bytes, if a blank or nothing follows.
fn after_marker(line: &str, len: usize) -> &str {
    let rest = &line[len..];
    if rest.is_empty() || rest.starts_with(char::is_whitespace) { rest.trim_start() } else { line }
}

/// `[words](address)` and `[[words]]` as their words.
fn links_as_words(line: &str) -> String {
    let (mut out, mut rest) = (String::new(), line);
    while let Some(i) = rest.find('[') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        if let Some(inner) = rest.strip_prefix("[[") {
            let Some(end) = inner.find("]]") else {
                rest = inner;
                continue;
            };
            out.push_str(&inner[..end]);
            rest = &inner[end + 2..];
        } else if let Some(mid) = rest.find("](")
            && let Some(end) = rest[mid..].find(')')
        {
            out.push_str(&rest[1..mid]);
            rest = &rest[mid + end + 1..];
        } else {
            out.push('[');
            rest = &rest[1..];
        }
    }
    out + rest
}

/// `word` without a mark's signs opened before it or closed after it. A
/// sign inside a word, or alone, is his (`snake_case`, `5 * 3`, `*.rs`).
fn unmarked(word: &str) -> &str {
    let mut w = word;
    for sign in ["**", "__", "~~", "`", "*", "_"] {
        if let Some(rest) = w.strip_prefix(sign)
            && rest.starts_with(|c: char| c.is_alphanumeric() || "*_~`".contains(c))
        {
            w = rest;
        }
        if let Some(rest) = w.strip_suffix(sign)
            && rest.ends_with(|c: char| c.is_alphanumeric() || "*_~`.,!?".contains(c))
        {
            w = rest;
        }
    }
    w
}

/// `words` cut at a word's end, at about `MAX` characters as they're read
/// (an emoji of several is one). One long word is cut in itself.
fn shorten(words: &str) -> String {
    let mut cut = 0;
    for _ in 0..MAX {
        cut = step_forward(words, cut);
    }
    if cut == words.len() || words[cut..].starts_with(' ') {
        return words[..cut].to_string();
    }
    words[..cut].rfind(' ').map_or(&words[..cut], |i| &words[..i]).to_string()
}

#[cfg(test)]
#[path = "first_words_tests.rs"]
mod tests;
