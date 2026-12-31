//! An AI reply's ```svg blocks as text (`reply_pictures` draws them): is
//! the one at the end still being written, what shape will it be, and is it
//! only lines in the text's colour. The SVG and the reply are untrusted:
//! nothing here draws, measures or loads anything, and what isn't sure is
//! answered with "no".

use learning_skills_core::{Block, BlockId, BlockKind};

/// Whether `b` is a ```svg block.
pub(crate) fn is_svg_code(b: &Block) -> bool {
    matches!(&b.kind, BlockKind::Code { lang: Some(l) } if l.trim().eq_ignore_ascii_case("svg"))
}

/// The very last block of a reply, inside others too.
fn last(blocks: &[Block]) -> Option<&Block> {
    let b = blocks.last()?;
    last(&b.children).or(Some(b))
}

/// How a reply's text ends while it's being written.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub(crate) enum End {
    /// In a ```svg block whose closing fence hasn't come: this one.
    InSvg(BlockId),
    /// After a code block's closing fence: more goes in its own paragraph.
    AfterFence,
    /// In a line that may become "```svg": from this byte on.
    HalfFence(usize),
    Text,
}

/// How `text` (with nothing blank at its end) ends; `blocks` are its own.
pub(crate) fn end_of(text: &str, blocks: &[Block]) -> End {
    let start = text.rfind('\n').map_or(0, |i| i + 1);
    let line = text[start..].trim_start_matches([' ', '\t', '>']);
    let Some(b) = last(blocks).filter(|b| matches!(b.kind, BlockKind::Code { .. })) else { return End::Text };
    let mark = line.chars().next().filter(|c| matches!(c, '`' | '~'));
    let after = mark.map(|m| line.trim_start_matches(m));
    let fence = after.is_some_and(|a| line.len() - a.len() >= 3);
    let code = b.text.text.trim_end();
    // An opening fence, "```" to "```sv", with nothing after it yet.
    if let (true, Some(info)) = (fence, after)
        && info.len() < 3
        && "svg".starts_with(&info.to_ascii_lowercase())
        && code.is_empty()
        && !closes_an_empty_block(text, start)
    {
        return End::HalfFence(start);
    }
    // The closing fence isn't in the block's own text; its last line is.
    if fence && after == Some("") && !code.ends_with(line) {
        return End::AfterFence;
    }
    let open = if code.is_empty() { fence } else { code.ends_with(line) };
    if open && is_svg_code(b) { End::InSvg(b.id) } else { End::Text }
}

/// The line before `start` opens a fence: what's at `start` closes it.
fn closes_an_empty_block(text: &str, start: usize) -> bool {
    text[..start].lines().next_back().is_some_and(|l| {
        let l = l.trim_start_matches([' ', '\t', '>', '-', '*', '+']);
        l.starts_with("```") || l.starts_with("~~~")
    })
}

/// The size the SVG `source` gives itself, in points, once its `<svg …>` is
/// whole: its width and height, else its viewBox's, as the helper measures
/// it. `None`: it says nothing the app is sure of. Only for the box it's
/// drawn in later.
pub(crate) fn shape_of(source: &str) -> Option<(f32, f32)> {
    let at = source.find("<svg")?;
    let tag = &source[at + 4..];
    let mut quote = None;
    let end = tag.char_indices().find_map(|(i, c)| {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), c) if c == q => quote = None,
            (None, '>') => return Some(i),
            _ => {}
        }
        None
    })?;
    let tag = &tag[..end];
    let view = attribute(tag, "viewBox").and_then(|v| {
        let n: Vec<f32> = v.split([' ', ',', '\n', '\t', '\r']).filter(|s| !s.is_empty()).map(|s| s.parse().ok()).collect::<Option<_>>()?;
        matches!(n[..], [_, _, w, h] if w > 0. && h > 0.).then(|| (n[2], n[3]))
    });
    let side = |name: &str, of: Option<f32>| match attribute(tag, name) {
        None => of,
        Some(v) => match v.trim().strip_suffix('%') {
            Some(part) => Some(of? * part.parse::<f32>().ok()? / 100.),
            None => v.trim().trim_end_matches("px").parse().ok(),
        },
    };
    let (w, h) = (side("width", view.map(|v| v.0))?, side("height", view.map(|v| v.1))?);
    // A strip, far taller than wide: no box as tall as it says it is.
    (w.is_finite() && h.is_finite() && w >= 1. && h >= 1. && h <= 4. * w).then_some((w, h))
}

/// What a line drawing may be made of.
const LINE_PARTS: [&str; 16] =
    ["svg", "g", "path", "rect", "circle", "ellipse", "line", "polyline", "polygon", "text", "tspan", "title", "desc", "defs", "marker", "use"];

/// Its inside is drawn, black unless it says how.
const FILLED: [&str; 8] = ["path", "rect", "circle", "ellipse", "polyline", "polygon", "text", "use"];

/// What a `style` in one may set, besides its colours.
const LINE_STYLES: [&str; 17] = [
    "stroke-width", "stroke-linecap", "stroke-linejoin", "stroke-miterlimit", "stroke-dasharray", "stroke-dashoffset", "stroke-opacity", "fill-opacity",
    "fill-rule", "opacity", "font-size", "font-family", "font-weight", "font-style", "text-anchor", "dominant-baseline", "letter-spacing",
];

/// What a colour in a drawing says. `None` in its place: a colour of its
/// own, or something this isn't sure of.
#[derive(Clone, Copy, PartialEq)]
enum Paint {
    Text,
    Nothing,
    Above,
}

fn paint(v: &str) -> Option<Paint> {
    match v.trim() {
        "currentColor" => Some(Paint::Text),
        "none" | "transparent" => Some(Paint::Nothing),
        "inherit" => Some(Paint::Above),
        _ => None,
    }
}

/// If the SVG `source` is drawn in nothing but the text's colour
/// (`currentColor`): where a `color` goes in its `<svg …>` (`with_ink`).
/// Anything not sure is `None`: it keeps its white card.
pub(crate) fn line_only(source: &str) -> Option<usize> {
    // No document type: no entity can bring anything in.
    let doc = usvg::roxmltree::Document::parse(source).ok()?;
    let root = doc.root_element();
    let mut used = false;
    // Each element's fill as its children get it, by node: parents first,
    // so nothing is looked up twice however deep it is.
    let mut fills: std::collections::HashMap<usvg::roxmltree::NodeId, Option<Paint>> = Default::default();
    for n in doc.descendants() {
        if n.is_pi() {
            return None;
        }
        if !n.is_element() {
            continue;
        }
        let name = n.tag_name();
        if !LINE_PARTS.contains(&name.name()) || !matches!(name.namespace(), None | Some("http://www.w3.org/2000/svg")) {
            return None;
        }
        let mut fill = n.parent().and_then(|p| fills.get(&p.id()).copied()).flatten();
        let mut set = |key: &str, v: &str| -> Option<()> {
            let p = paint(v)?;
            used |= p == Paint::Text;
            if key == "fill" && p != Paint::Above {
                fill = Some(p);
            }
            Some(())
        };
        let mut style = None;
        for a in n.attributes() {
            let (key, v) = (a.name(), a.value());
            match a.namespace() {
                None => {}
                Some("http://www.w3.org/1999/xlink") if key == "href" => {}
                Some("http://www.w3.org/XML/1998/namespace") if key == "space" => continue,
                _ => return None,
            }
            match key {
                "fill" | "stroke" => set(key, v)?,
                "style" => style = Some(v),
                "href" if !v.starts_with('#') => return None,
                "marker-start" | "marker-mid" | "marker-end" if v != "none" && !v.starts_with("url(#") => return None,
                "color" | "filter" | "mask" | "clip-path" | "stop-color" | "flood-color" | "lighting-color" | "mix-blend-mode" => return None,
                _ if key.starts_with("on") => return None,
                _ => {}
            }
        }
        // Over the attributes, as SVG has it.
        for part in style.unwrap_or_default().split(';').filter(|p| !p.trim().is_empty()) {
            if part.contains(['\\', '!', '@', '(', '/']) {
                return None;
            }
            let (key, v) = part.split_once(':')?;
            match key.trim() {
                key @ ("fill" | "stroke") => set(key, v)?,
                key if LINE_STYLES.contains(&key) => {}
                _ => return None,
            }
        }
        if FILLED.contains(&name.name()) && fill.is_none() {
            return None;
        }
        fills.insert(n.id(), fill);
    }
    let start = root.range().start + 1;
    let end = source[start..].find(|c: char| c.is_whitespace() || matches!(c, '/' | '>'))?;
    used.then_some(start + end)
}

/// `source`, a line drawing, with `rrggbb` as the text's colour: put in at
/// `at` (`line_only`).
pub(crate) fn with_ink(source: &str, at: usize, rrggbb: &str) -> String {
    format!("{} color=\"#{rrggbb}\"{}", &source[..at], &source[at..])
}

/// The attribute `name` in a start tag's inside.
fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = tag;
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        let eq = rest.find('=')?;
        let key = rest[..eq].trim();
        let value = rest[eq + 1..].trim_start();
        let q = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let end = value[1..].find(q)? + 1;
        if key == name {
            return Some(&value[1..end]);
        }
        rest = &value[end + 1..];
    }
}

#[cfg(test)]
#[path = "reply_svg_text_tests.rs"]
mod tests;
