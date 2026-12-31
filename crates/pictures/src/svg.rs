//! SVG pictures: checking, measuring and (feature `render`) drawing them,
//! with usvg/resvg (the same 0.46 GPUI uses, so there's one copy). The
//! store and the phone only check; the Mac app and its hub draw. Nothing outside the SVG
//! is loaded: an `<image>` that points at a file or a URL is dropped (an
//! embedded `data:` picture is kept), there's no resources folder, and
//! scripts are never run. Text is drawn with the system fonts, loaded once.

#[cfg(feature = "render")]
use std::sync::{Arc, OnceLock};
#[cfg(feature = "render")]
use usvg::fontdb;

/// The largest SVG the app takes.
pub const MAX_SVG_BYTES: u64 = 2 * 1024 * 1024;

/// The system fonts, loaded the first time an SVG with text is drawn.
#[cfg(feature = "render")]
fn fonts() -> Arc<fontdb::Database> {
    static DB: OnceLock<Arc<fontdb::Database>> = OnceLock::new();
    DB.get_or_init(|| {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        // What a generic family means, as a browser on macOS has it.
        db.set_sans_serif_family("Helvetica");
        db.set_serif_family("Times");
        db.set_monospace_family("Menlo");
        Arc::new(db)
    })
    .clone()
}

#[cfg(feature = "render")]
/// Parsing options: no files or URLs; fonts only when text is to be drawn
/// (checking and measuring don't need them).
fn options(with_fonts: bool) -> usvg::Options<'static> {
    // `mut` only for the fonts, which need the `render` feature.
    #[cfg_attr(not(feature = "render"), allow(unused_mut))]
    let mut o = usvg::Options {
        resources_dir: None,
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: usvg::ImageHrefResolver::default_data_resolver(),
            resolve_string: Box::new(|_, _| None),
        },
        ..Default::default()
    };
    #[cfg(feature = "render")]
    if with_fonts {
        o.fontdb = fonts();
    }
    #[cfg(not(feature = "render"))]
    let _ = with_fonts;
    o
}

#[cfg(feature = "render")]
fn parse(bytes: &[u8], with_fonts: bool) -> Result<usvg::Tree, String> {
    if bytes.len() as u64 > MAX_SVG_BYTES {
        return Err(format!("too big ({:.1} MB; at most 2 MB)", bytes.len() as f64 / 1_048_576.));
    }
    stays_small(&text_of(bytes)?)?;
    let tree = usvg::Tree::from_data(bytes, &options(with_fonts)).map_err(|e| e.to_string())?;
    let s = tree.size();
    if !(s.width() >= 1. && s.height() >= 1.) {
        return Err("it has no size".into());
    }
    Ok(tree)
}

/// The most XML nodes an SVG may have, entities expanded: a bound on the
/// memory a check takes (about 70 MB). A 2 MB file of empty `<g/>`s has
/// half a million.
const MAX_NODES: u32 = 1 << 20;

/// The SVG's namespace: the outer element is `<svg>` in it (or in none).
const SVG_NS: &str = "http://www.w3.org/2000/svg";

fn root_attr<'a>(doc: &'a roxmltree::Document, name: &str) -> Option<&'a str> {
    doc.root_element().attribute(name)
}

/// An SVG length's number, when it's one: digits with a sign, a point and
/// an exponent, then nothing or a unit. `None` for anything else (`nan`,
/// `auto`), which isn't a size of nothing.
fn length(v: &str) -> Option<f64> {
    // Not trimmed: usvg took " 0 " (it isn't a length to it), so it's taken.
    let end = v.find(|c: char| !(c.is_ascii_digit() || matches!(c, '+' | '-' | '.' | 'e' | 'E'))).unwrap_or(v.len());
    let (num, unit) = v.split_at(end);
    // An `e` that starts a unit (`em`, `ex`) isn't an exponent.
    let (num, unit) = match num.strip_suffix(['e', 'E']) {
        Some(n) if unit.starts_with(['m', 'x']) => (n, &v[end - 1..]),
        _ => (num, unit),
    };
    let units = ["", "px", "pt", "pc", "mm", "cm", "in", "em", "ex", "%"];
    let n: f64 = num.parse().ok()?;
    (n.is_finite() && units.contains(&unit)).then_some(n)
}

/// Whether `bytes` are an SVG the app takes, without drawing or measuring
/// it (that's the SVG helper's, `helper`): at most 2 MB, also once
/// unpacked (a gzipped SVG is unpacked here, reading at most just past
/// 2 MB), UTF-8, well-formed XML, and `<svg>` as the outer element. No
/// file or URL it names is read.
pub fn check(bytes: &[u8]) -> Result<(), String> {
    let text = text_of(bytes)?;
    let doc = parse_xml(&text)?;
    let root = doc.root_element().tag_name();
    // In the SVG namespace, or in none (usvg took both, so the check does).
    if root.name() != "svg" || !matches!(root.namespace(), None | Some(SVG_NS)) {
        return Err("not an SVG".into());
    }
    // A size it gives itself of nothing: usvg refused it, so the check does
    // (only that: what usvg took, such as `100%` or a zero viewBox, is taken).
    for side in ["width", "height"] {
        if root_attr(&doc, side).and_then(length).is_some_and(|v| v <= 0.) {
            return Err(format!("its {side} is nothing"));
        }
    }
    Ok(())
}

/// The SVG's text: at most 2 MB, also once unpacked (a gzipped SVG is
/// unpacked, reading at most just past 2 MB), and UTF-8.
fn text_of(bytes: &[u8]) -> Result<std::borrow::Cow<'_, str>, String> {
    use std::io::Read as _;
    if bytes.len() as u64 > MAX_SVG_BYTES {
        return Err(format!("too big ({:.1} MB; at most 2 MB)", bytes.len() as f64 / 1_048_576.));
    }
    if !bytes.starts_with(&[0x1f, 0x8b]) {
        return std::str::from_utf8(bytes).map(Into::into).map_err(|_| "not UTF-8 text".to_string());
    }
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(bytes)
        .take(MAX_SVG_BYTES + 1)
        .read_to_end(&mut out)
        .map_err(|_| "a broken gzip file".to_string())?;
    if out.len() as u64 > MAX_SVG_BYTES {
        return Err("too big once unpacked (more than 2 MB)".into());
    }
    String::from_utf8(out).map(Into::into).map_err(|_| "not UTF-8 text".to_string())
}

// Changing what's refused here: raise `PICTURE_RULES` (the store's assets),
// so devices try a refused picture again.

/// The most entities a drawing may have: an editor's own come to a dozen.
const MAX_NAMES: usize = 100;

/// The most different `xmlns:` prefixes: an editor's own come to a dozen.
const MAX_PREFIXES: usize = 40;

/// The most attributes one element may have: a drawing's has a dozen or two.
const MAX_ATTRIBUTES: usize = 500;

/// Whether reading `text` as XML stays small, before it's read. Entities
/// may add at most `MAX_SVG_BYTES` once each `&name;` is its text: a
/// megabyte named a hundred thousand times is a small file, and the parser
/// has no limit of its own for that. It also copies every prefix into each
/// element inside that adds one, and compares an element's attributes each
/// with each, so those are counted too. What's in a comment is counted as
/// well: a drawing has none of them there. Attributes with one name are
/// told apart by their prefixes' addresses, so those are short; and no
/// entity ends inside a tag (its attributes would run on into the next's).
fn stays_small(text: &str) -> Result<(), String> {
    const TOO_MUCH: &str = "it repeats itself too much";
    if text.split('<').skip(1).any(|tag| attributes(tag).0 > MAX_ATTRIBUTES) {
        return Err(TOO_MUCH.into());
    }
    let mut prefixes = std::collections::HashSet::new();
    let mut addresses = Vec::new();
    for (i, x) in text.match_indices("xmlns:") {
        let rest = &text[i + x.len()..];
        let name = name_at(rest).ok_or(TOO_MUCH)?;
        prefixes.insert(name);
        if let Some(v) = rest[name.len()..].trim_start_matches(XML_SPACE).strip_prefix('=')
            && let v = v.trim_start_matches(XML_SPACE)
            && let Some(q) = v.bytes().next().filter(|b| matches!(b, b'"' | b'\''))
        {
            let end = v.as_bytes()[1..].iter().take(MAX_NAME + 1).position(|b| *b == q).ok_or(TOO_MUCH)?;
            addresses.push(&v[1..=end]);
        }
        if prefixes.len() > MAX_PREFIXES {
            return Err(TOO_MUCH.into());
        }
    }
    let mut entities: Vec<(&str, &str)> = Vec::new();
    for (i, x) in text.match_indices("<!ENTITY") {
        // `<!ENTITY name "text">`. The parser puts a `%` one in the text
        // too; one from outside (`SYSTEM`) it never reads.
        let rest = text[i + x.len()..].trim_start_matches(XML_SPACE);
        let rest = rest.strip_prefix('%').unwrap_or(rest).trim_start_matches(XML_SPACE);
        let name = name_at(rest).ok_or(TOO_MUCH)?;
        let rest = rest[name.len()..].trim_start_matches(XML_SPACE);
        let Some(quote) = rest.chars().next().filter(|c| matches!(c, '"' | '\'')) else { continue };
        let Some((value, _)) = rest[1..].split_once(quote) else { continue };
        let ends_in_a_tag = value.rsplit_once('<').is_some_and(|(_, tag)| !attributes(tag).1);
        if entities.len() == MAX_NAMES || ends_in_a_tag {
            return Err(TOO_MUCH.into());
        }
        entities.push((name, value));
    }
    if entities.is_empty() {
        return Ok(());
    }
    // How many times `t` names each entity.
    let named = |t: &str| {
        let mut n = vec![0u64; entities.len()];
        for (i, _) in t.match_indices('&') {
            let rest = &t.as_bytes()[i + 1..];
            let Some(end) = rest.iter().take(MAX_NAME + 1).position(|b| *b == b';') else { continue };
            for (e, (name, _)) in entities.iter().enumerate() {
                n[e] += u64::from(name.as_bytes() == &rest[..end]);
            }
        }
        n
    };
    let inside: Vec<Vec<u64>> = entities.iter().map(|(_, v)| named(v)).collect();
    let length = |sizes: &[u64], n: &[u64]| sizes.iter().zip(n).fold(0u64, |a, (s, n)| a.saturating_add(s.saturating_mul(*n)));
    // Each one's text with those in it, as deep as the parser goes (10).
    let own: Vec<u64> = entities.iter().map(|(_, v)| v.len() as u64).collect();
    let mut sizes = own.clone();
    for _ in 0..10 {
        sizes = own.iter().zip(&inside).map(|(o, n)| o.saturating_add(length(&sizes, n))).collect();
    }
    if length(&sizes, &named(text)) > MAX_SVG_BYTES || addresses.iter().any(|a| length(&sizes, &named(a)) > MAX_NAME as u64) {
        return Err(TOO_MUCH.into());
    }
    Ok(())
}

/// The attributes of the element `tag` starts with (what's after its `<`,
/// up to the next one: a value has none): its `=` outside quotes. And
/// whether the tag ends (its `>`). A comment, a CDATA piece or a
/// declaration has none, however many `=` are drawn in it.
fn attributes(tag: &str) -> (usize, bool) {
    if tag.starts_with(['!', '?']) {
        return (0, true);
    }
    let mut quote = None;
    let mut n = 0;
    for b in tag.bytes() {
        match (b, quote) {
            (b, Some(q)) if b == q => quote = None,
            (_, Some(_)) => {}
            (b'"' | b'\'', None) => quote = Some(b),
            (b'=', None) => n += 1,
            (b'>', None) => return (n, true),
            _ => {}
        }
    }
    (n, false)
}

/// The longest name `stays_small` reads, in bytes.
const MAX_NAME: usize = 200;

/// XML's own spaces. Rust's `is_whitespace` has more, and the parser takes
/// some of those (U+1680) as letters of a name.
const XML_SPACE: [char; 4] = [' ', '\t', '\r', '\n'];

/// The name `s` starts with, up to a character no name has; `None` when it
/// goes on past `MAX_NAME` (never read further, so many stay quick).
fn name_at(s: &str) -> Option<&str> {
    let ends = |b: &u8| matches!(b, b' ' | b'\t' | b'\r' | b'\n' | b'=' | b'"' | b'\'' | b'<' | b'>' | b'&' | b';' | b'/');
    let end = s.as_bytes().iter().take(MAX_NAME + 1).position(ends).or((s.len() <= MAX_NAME).then_some(s.len()))?;
    Some(&s[..end])
}

fn parse_xml(text: &str) -> Result<roxmltree::Document<'_>, String> {
    stays_small(text)?;
    let opt = roxmltree::ParsingOptions { allow_dtd: true, nodes_limit: MAX_NODES, ..Default::default() };
    roxmltree::Document::parse_with_options(text, opt).map_err(|e| e.to_string())
}

const XLINK_NS: &str = "http://www.w3.org/1999/xlink";
const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";
/// What drawing editors keep for themselves (Inkscape's page view, the
/// metadata's RDF): never drawn or run by anything that shows an SVG.
const EDITOR_NS: &[&str] = &[
    "http://www.inkscape.org/namespaces/inkscape",
    "http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd",
    "http://www.w3.org/1999/02/22-rdf-syntax-ns#",
    "http://creativecommons.org/ns#",
    "http://purl.org/dc/elements/1.1/",
];

/// The elements a drawing in a pack may have (in the SVG namespace, or
/// none): shapes, paths, groups and their definitions, gradients,
/// patterns, clips, masks, markers, text, `use`, and `<style>` (its CSS
/// checked as a style attribute's is). Nothing that runs, links, embeds,
/// animates, filters or loads.
const ELEMENTS: &[&str] = &[
    "svg", "g", "defs", "symbol", "use", "title", "desc", "metadata", "style", "path", "rect", "circle", "ellipse", "line", "polyline", "polygon",
    "text", "tspan", "linearGradient", "radialGradient", "stop", "pattern", "clipPath", "mask", "marker",
];

/// Attributes with no namespace that aren't styling: geometry, ids,
/// units, and `href` (checked to point inside the file).
const ATTRIBUTES: &[&str] = &[
    "id", "class", "style", "type", "transform", "viewBox", "preserveAspectRatio", "version", "baseProfile", "width", "height", "x", "y", "x1",
    "y1", "x2", "y2", "cx", "cy", "r", "rx", "ry", "fx", "fy", "fr", "d", "points", "pathLength", "dx", "dy", "rotate", "textLength",
    "lengthAdjust", "gradientUnits", "gradientTransform", "spreadMethod", "offset", "patternUnits", "patternContentUnits", "patternTransform",
    "clipPathUnits", "maskUnits", "maskContentUnits", "markerUnits", "markerWidth", "markerHeight", "refX", "refY", "orient", "href",
];

/// Styling, as an attribute or a CSS property: its value checked
/// (`css_value`).
const PRESENTATION: &[&str] = &[
    "fill", "fill-opacity", "fill-rule", "stroke", "stroke-width", "stroke-opacity", "stroke-linecap", "stroke-linejoin", "stroke-miterlimit",
    "stroke-dasharray", "stroke-dashoffset", "opacity", "color", "display", "visibility", "overflow", "clip", "clip-path", "clip-rule", "mask",
    "marker", "marker-start", "marker-mid", "marker-end", "stop-color", "stop-opacity", "solid-color", "solid-opacity", "font", "font-family",
    "font-size", "font-weight", "font-style", "font-variant", "font-variant-ligatures", "font-variant-caps", "font-variant-numeric",
    "font-variant-east-asian", "font-feature-settings", "font-variation-settings", "font-stretch", "font-size-adjust", "text-anchor",
    "text-align", "text-decoration", "text-indent", "text-transform", "text-orientation", "dominant-baseline", "alignment-baseline",
    "baseline-shift", "letter-spacing", "word-spacing", "line-height", "white-space", "writing-mode", "direction", "unicode-bidi",
    "inline-size", "shape-rendering", "text-rendering", "image-rendering", "color-rendering", "color-interpolation",
    "color-interpolation-filters", "paint-order", "vector-effect", "mix-blend-mode", "isolation", "enable-background",
];

/// `check`, and then what a drawing in a pack may hold, for SVGs from
/// other people (a pack published or imported): an allow-list, so only
/// what draws gets through. Elements in `ELEMENTS`, attributes in
/// `ATTRIBUTES` and `PRESENTATION` (names matched exactly, case and
/// namespace too), an editor's own (`EDITOR_NS`, never drawn), `xml:space`
/// and `xml:lang`. Every `href` points inside the file (`#id`). CSS, in
/// `<style>` or a `style` attribute, has only presentation properties,
/// no escapes, `@` rules or functions other than colours and `url(#id)`.
/// No processing instruction. Entities are read as their text first, so
/// none hides a name or a link, and the start of the file (`prolog`) and
/// the prefixes (`own_prefixes`) mean the same to XML and to a web page's
/// HTML parser. Pictures and sync keep `check`.
pub fn check_shared(bytes: &[u8]) -> Result<(), String> {
    check(bytes)?;
    let text = text_of(bytes)?;
    let doc = parse_xml(&text)?;
    prolog(&text)?;
    for node in doc.descendants() {
        match node.node_type() {
            roxmltree::NodeType::PI => return Err("a processing instruction".into()),
            roxmltree::NodeType::Element => element(&node)?,
            // Nothing that reads as markup once a drawing is put inside a
            // web page (`<!-->`, or a `<` at a `<title>`).
            roxmltree::NodeType::Comment if node.text().is_some_and(|t| t.contains(['<', '>'])) => return Err("a comment with markup in it".into()),
            roxmltree::NodeType::Text if node.text().is_some_and(|t| t.contains('<')) => return Err("text with markup in it".into()),
            roxmltree::NodeType::Text => {
                if let Some(p) = node.parent_element()
                    && p.tag_name().name() == "style"
                    && matches!(p.tag_name().namespace(), None | Some(SVG_NS))
                {
                    stylesheet(node.text().unwrap_or_default())?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// What comes before the drawing, which isn't in the tree `check_shared`
/// walks: the XML line and the DOCTYPE. A web page's HTML parser ends each
/// at its first `>`, even inside quotes, and reads the rest as markup. So
/// neither holds a `<` or `>` of its own, and between a DOCTYPE's brackets
/// there's only what Illustrator writes: `<!ENTITY ns_svg "http://…">`,
/// names for addresses, each used as a whole `xmlns` value and nowhere
/// else (HTML knows no such names, so anywhere else the two would read
/// different things).
fn prolog(text: &str) -> Result<(), String> {
    let odd = || "a DOCTYPE or XML line a drawing in a pack can't have".to_string();
    let mut s = text.trim_start_matches('\u{feff}');
    loop {
        s = s.trim_start();
        // A comment is in the tree, and checked there.
        if let Some(r) = s.strip_prefix("<!--") {
            s = r.split_once("-->").ok_or_else(odd)?.1;
        } else if let Some(r) = s.strip_prefix("<?") {
            let (line, after) = r.split_once("?>").ok_or_else(odd)?;
            if line.contains(['<', '>']) {
                return Err(odd());
            }
            s = after;
        } else {
            break;
        }
    }
    let Some(r) = s.strip_prefix("<!DOCTYPE") else { return Ok(()) };
    let at = r.find(['[', '>']).ok_or_else(odd)?;
    let (outside, r) = r.split_at(at);
    // An odd quote: the bracket found is inside one.
    if outside.contains(['<', '\'']) || outside.matches('"').count() % 2 == 1 {
        return Err(odd());
    }
    let Some(mut r) = r.strip_prefix('[') else { return Ok(()) };
    let body = loop {
        r = r.trim_start();
        if let Some(end) = r.strip_prefix(']') {
            break end.trim_start().strip_prefix('>').ok_or_else(odd)?;
        }
        let (name, rest) = r.strip_prefix("<!ENTITY").and_then(|d| d.trim_start().split_once(char::is_whitespace)).ok_or_else(odd)?;
        let (address, rest) = rest.trim_start().strip_prefix('"').and_then(|v| v.split_once('"')).ok_or_else(odd)?;
        let plain_address = address.starts_with("http://") && address.chars().all(|c| c.is_ascii_alphanumeric() || ":/.#_-".contains(c));
        if !is_entity_name(name) || !plain_address {
            return Err(odd());
        }
        r = rest.trim_start().strip_prefix('>').ok_or_else(odd)?;
    };
    for (i, _) in body.match_indices("&ns_") {
        let attribute = body[..i].strip_suffix("=\"").and_then(|b| b.rsplit(char::is_whitespace).next());
        let of_xmlns = attribute.is_some_and(|a| a == "xmlns" || a.strip_prefix("xmlns:").is_some_and(|p| p.chars().all(|c| c.is_ascii_alphanumeric())));
        let whole = body[i + 1..].split_once(';').is_some_and(|(name, after)| is_entity_name(name) && after.starts_with('"'));
        if !of_xmlns || !whole {
            return Err(odd());
        }
    }
    Ok(())
}

/// `ns_…`: no name HTML knows has a `_`.
fn is_entity_name(name: &str) -> bool {
    name.starts_with("ns_") && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// `xlink`, `xml` and `xmlns` stand for what they always do: an HTML
/// parser takes `xlink:href` for a link by its prefix alone, in any case,
/// whatever namespace the file gives that prefix.
fn own_prefixes(node: &roxmltree::Node) -> Result<(), String> {
    for n in node.namespaces() {
        let Some(prefix) = n.name() else { continue };
        // Asked for every element: nothing is copied.
        let is = |own: &str| prefix.eq_ignore_ascii_case(own);
        let own = if is("xlink") {
            prefix == "xlink" && n.uri() == XLINK_NS
        } else if is("xml") {
            prefix == "xml" && n.uri() == XML_NS
        } else {
            !is("xmlns")
        };
        if !own {
            return Err(format!("a prefix that isn't what it says ({prefix:?})"));
        }
    }
    Ok(())
}

fn element(node: &roxmltree::Node) -> Result<(), String> {
    own_prefixes(node)?;
    let tag = node.tag_name();
    // A web page's HTML parser ignores `xmlns`: under a default namespace
    // that isn't SVG's, an XML `<x:script>` is still `<script>` there.
    if node.namespaces().any(|n| n.name().is_none() && n.uri() != SVG_NS) {
        return Err("a default namespace a drawing in a pack can't have".into());
    }
    match tag.namespace() {
        None | Some(SVG_NS) if ELEMENTS.contains(&tag.name()) => {}
        // Never drawn, but inside a web page any element in an SVG is an
        // SVG element, its attributes' names in any case: no handler, a
        // link only inside the file, and its styling checked.
        // Only written with its prefix (`inkscape:page`), which an HTML
        // parser keeps as an odd name of its own. This backs up the
        // default-namespace refusal above: loosening that mustn't let an
        // unprefixed `<script>` in.
        Some(ns) if EDITOR_NS.contains(&ns) => {
            if !written_with_prefix(node) {
                return Err(format!("an element a drawing in a pack can't have ({:?})", tag.name()));
            }
            for a in node.attributes() {
                let name = a.name().to_ascii_lowercase();
                match a.namespace() {
                    None if name.starts_with("on") || name == "src" => return Err(format!("an attribute a drawing in a pack can't have ({:?})", a.name())),
                    None if name == "style" => declarations(a.value())?,
                    None if PRESENTATION.contains(&name.as_str()) => css_value(a.value())?,
                    None if name == "href" => local_href(a.value())?,
                    Some(XLINK_NS) if name == "href" => local_href(a.value())?,
                    _ => {}
                }
            }
            return Ok(());
        }
        _ => return Err(format!("an element a drawing in a pack can't have ({:?})", tag.name())),
    }
    // Inside a web page these two hold HTML, where a `<style>` is read by
    // other rules (`&#42;` stays as written): only text in them.
    if matches!(tag.name(), "title" | "desc") && node.children().any(|c| c.is_element()) {
        return Err(format!("an element inside its {:?}", tag.name()));
    }
    for a in node.attributes() {
        let (name, value) = (a.name(), a.value());
        match a.namespace() {
            None if name == "href" => local_href(value)?,
            None if name == "style" => declarations(value)?,
            None if PRESENTATION.contains(&name) => css_value(value)?,
            None if ATTRIBUTES.contains(&name) => {}
            // Illustrator's layer names: never read by anything that draws.
            None if name.strip_prefix("data-").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')) => {}
            Some(XLINK_NS) if name == "href" => local_href(value)?,
            Some(XML_NS) if name == "space" || name == "lang" => {}
            Some(ns) if EDITOR_NS.contains(&ns) => {}
            _ => return Err(format!("an attribute a drawing in a pack can't have ({name:?})")),
        }
    }
    Ok(())
}

/// Whether the element's name in the source has a prefix (`p:name`).
fn written_with_prefix(node: &roxmltree::Node) -> bool {
    let src = &node.document().input_text()[node.range()];
    let name = src.trim_start_matches('<').split(|c: char| c.is_whitespace() || c == '>' || c == '/').next().unwrap_or_default();
    name.contains(':')
}

/// A link inside the file: `#` and an id.
fn local_href(v: &str) -> Result<(), String> {
    match v.trim().strip_prefix('#') {
        Some(id) if is_id(id) => Ok(()),
        _ => Err("a link to outside the drawing".into()),
    }
}

fn is_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
}

/// A `<style>` element's text: rules of plain selectors and checked
/// declarations, and comments.
fn stylesheet(css: &str) -> Result<(), String> {
    let css = no_comments(css)?;
    let mut rest = css.as_str();
    while let Some(open) = rest.find('{') {
        let selector = &rest[..open];
        if !selector.chars().all(|c| c.is_alphanumeric() || " \t\r\n.#_-,>+~*:".contains(c)) {
            return Err("a style rule a drawing in a pack can't have".into());
        }
        let close = rest[open..].find('}').ok_or("a style rule that isn't closed")? + open;
        declarations(&rest[open + 1..close])?;
        rest = &rest[close + 1..];
    }
    if !rest.trim().is_empty() {
        return Err("a style rule a drawing in a pack can't have".into());
    }
    Ok(())
}

/// `name: value; …`, each name a presentation property (or Inkscape's
/// own, `-inkscape-…`), each value checked.
fn declarations(css: &str) -> Result<(), String> {
    let css = no_comments(css)?;
    for decl in css.split(';') {
        if decl.trim().is_empty() {
            continue;
        }
        let (name, value) = decl.split_once(':').ok_or("a style that isn't name: value")?;
        let name = name.trim().to_ascii_lowercase();
        if !PRESENTATION.contains(&name.as_str()) && !name.strip_prefix("-inkscape-").is_some_and(|n| n.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')) {
            return Err(format!("a style a drawing in a pack can't have ({name:?})"));
        }
        css_value(value)?;
    }
    Ok(())
}

/// CSS with its comments taken out; one left open is refused. So is a
/// `/*` between quotes or brackets, where it needn't start a comment
/// (`url(/*)` is an address), quotes left open at the end of a line, and
/// brackets left open.
fn no_comments(css: &str) -> Result<String, String> {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    let mut quote = None;
    let mut open = 0usize;
    while let Some(i) = rest.find(['"', '\'', '/', '(', ')', '\n', '\r', '\u{c}']) {
        let c = rest[i..].chars().next().unwrap_or_default();
        if c == '/' && rest[i..].starts_with("/*") {
            if quote.is_some() || open > 0 {
                return Err("a style comment between quotes or brackets".into());
            }
            out.push_str(&rest[..i]);
            out.push(' ');
            let end = rest[i + 2..].find("*/").ok_or("a style comment that isn't closed")?;
            rest = &rest[i + 2 + end + 2..];
            continue;
        }
        match (c, quote) {
            ('"' | '\'', None) => quote = Some(c),
            (c, Some(q)) if c == q => quote = None,
            ('\n' | '\r' | '\u{c}', Some(_)) => return Err("a style with quotes left open".into()),
            ('(', None) => open += 1,
            (')', None) => open = open.saturating_sub(1),
            _ => {}
        }
        out.push_str(&rest[..=i]);
        rest = &rest[i + 1..];
    }
    if quote.is_some() || open > 0 {
        return Err("a style with quotes or brackets left open".into());
    }
    out.push_str(rest);
    Ok(out)
}

/// A styling value: no escapes, no `@`, no `<`, and no function but the
/// colours' and `url(#id)`.
fn css_value(v: &str) -> Result<(), String> {
    if v.contains(['\\', '@', '<']) {
        return Err("a style value a drawing in a pack can't have".into());
    }
    let lower = v.to_ascii_lowercase();
    let mut rest = lower.as_str();
    while let Some(i) = rest.find('(') {
        let name = rest[..i].rsplit(|c: char| !(c.is_ascii_alphanumeric() || c == '-')).next().unwrap_or_default();
        let close = rest[i..].find(')').ok_or("a style value that isn't closed")? + i;
        let inside = rest[i + 1..close].trim();
        // Quotes only as a pair: `url(#a")` is a broken address, and the
        // quote in it opens nothing.
        let inside = ['"', '\''].iter().find_map(|&q| inside.strip_prefix(q)?.strip_suffix(q)).unwrap_or(inside);
        let fine = match name {
            "rgb" | "rgba" | "hsl" | "hsla" => !inside.contains('('),
            "url" => inside.strip_prefix('#').is_some_and(is_id),
            _ => false,
        };
        if !fine {
            return Err("a style value a drawing in a pack can't have".into());
        }
        rest = &rest[close + 1..];
    }
    Ok(())
}

#[cfg(feature = "render")]
/// The natural size in points, from `width`/`height` or else the
/// `viewBox` (rounded up).
pub(crate) fn size(bytes: &[u8]) -> Option<(u32, u32)> {
    let s = parse(bytes, false).ok()?.size();
    Some((s.width().ceil() as u32, s.height().ceil() as u32))
}

#[cfg(feature = "render")]
/// Draw the SVG `width` pixels wide (its height in proportion): RGBA,
/// not premultiplied, transparent where the SVG draws nothing.
pub(crate) fn render(bytes: &[u8], width: u32) -> Result<image::RgbaImage, String> {
    let tree = parse(bytes, true)?;
    let s = tree.size();
    let width = width.clamp(1, 8192);
    let scale = width as f32 / s.width();
    let height = ((s.height() * scale).round() as u32).clamp(1, 8192);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height).ok_or("too big to draw")?;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    let mut out = image::RgbaImage::new(width, height);
    for (o, p) in out.pixels_mut().zip(pixmap.pixels()) {
        let c = p.demultiply();
        *o = image::Rgba([c.red(), c.green(), c.blue(), c.alpha()]);
    }
    Ok(out)
}

#[cfg(feature = "render")]
/// RGBA, not premultiplied, over white.
pub fn on_white(rgba: &image::RgbaImage) -> image::RgbImage {
    let mut out = image::RgbImage::new(rgba.width(), rgba.height());
    for (o, p) in out.pixels_mut().zip(rgba.pixels()) {
        let a = p[3] as u32;
        let mix = |c: u8| ((c as u32 * a + 255 * (255 - a)) / 255) as u8;
        *o = image::Rgb([mix(p[0]), mix(p[1]), mix(p[2])]);
    }
    out
}

/// The first hex digits of a hash of `bytes` (FNV-1a, 64 bits): the same
/// drawing gets the same name, so it's stored once.
pub fn short_hash(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")[..12].to_string()
}

/// Tests only (feature `in-process`, never in a build that ships): the
/// helper's measuring and drawing, here in the test's own process, for
/// stand-ins and to compare the helper with. Everywhere else `size` and
/// `render` are reachable only through the helper (`helper::serve`).
#[cfg(feature = "in-process")]
pub mod in_process {
    use crate::helper::{HelperError, SvgPictures};

    pub fn size(bytes: &[u8]) -> Option<(u32, u32)> {
        super::size(bytes)
    }

    pub fn render(bytes: &[u8], width: u32) -> Result<image::RgbaImage, String> {
        super::render(bytes, width)
    }

    /// The SVG helper's stand-in: the drawing done here.
    pub struct InProcess;

    impl SvgPictures for InProcess {
        fn size(&self, bytes: &[u8]) -> Result<(u32, u32), HelperError> {
            size(bytes).ok_or_else(|| HelperError::Bad("no size".into()))
        }
        fn render(&self, bytes: &[u8], width: u32) -> Result<image::RgbaImage, HelperError> {
            render(bytes, width).map_err(HelperError::Bad)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub const SQUARES: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 300 100">
  <rect x="10" y="10" width="80" height="80" fill="none" stroke="black" stroke-width="3"/>
  <circle cx="150" cy="50" r="40" fill="black"/>
  <text x="250" y="60" font-size="30" text-anchor="middle" font-family="sans-serif">?</text>
</svg>"#;

    #[cfg(feature = "render")]
    #[test]
    fn size_comes_from_the_view_box_or_width_and_height() {
        assert_eq!(size(SQUARES.as_bytes()), Some((300, 100)));
        let sized = r#"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="40.5" viewBox="0 0 10 10"/>"#;
        assert_eq!(size(sized.as_bytes()), Some((120, 41)));
    }

    #[test]
    fn broken_svg_is_rejected() {
        assert!(check(b"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 10 10\"><rect").is_err());
        assert!(check(b"not svg at all").is_err());
        assert!(check(b"\x89PNG\r\n\x1a\n").is_err());
        assert!(check(SQUARES.as_bytes()).is_ok());
    }

    #[test]
    fn an_svg_over_2_mb_is_rejected() {
        let mut big = String::from(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><!--"#);
        big.push_str(&"x".repeat(MAX_SVG_BYTES as usize));
        big.push_str("--></svg>");
        let e = check(big.as_bytes()).unwrap_err();
        assert!(e.contains("too big"), "{e}");
    }

    fn gzip(b: &[u8]) -> Vec<u8> {
        use std::io::Write as _;
        let mut z = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        z.write_all(b).unwrap();
        z.finish().unwrap()
    }

    /// A gzipped SVG is unpacked by the check itself, and one that unpacks
    /// past 2 MB is refused without reading the rest.
    #[test]
    fn a_gzipped_svg_is_unpacked_here_and_stops_past_2_mb() {
        assert!(check(&gzip(SQUARES.as_bytes())).is_ok());
        let mut big = String::from(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><!--"#);
        big.push_str(&"x".repeat(64 * 1024 * 1024));
        big.push_str("--></svg>");
        let z = gzip(big.as_bytes());
        assert!(z.len() < 1024 * 1024, "small packed: {}", z.len());
        let t = std::time::Instant::now();
        let e = check(&z).unwrap_err();
        assert!(e.contains("too big"), "{e}");
        // Unpacking all 64 MB takes several times this.
        assert!(t.elapsed() < std::time::Duration::from_millis(150), "{:?}", t.elapsed());
        assert!(check(&z[..z.len() / 2]).is_err(), "a broken gzip file");
    }

    #[test]
    fn only_well_formed_xml_with_an_svg_outside_is_taken() {
        for bad in [
            "<!DOCTYPE html><html><body><svg xmlns=\"http://www.w3.org/2000/svg\"/></body></html>",
            "<html xmlns=\"http://www.w3.org/1999/xhtml\"><svg xmlns=\"http://www.w3.org/2000/svg\"/></html>",
            "<svg xmlns=\"http://example.org/x\" viewBox=\"0 0 10 10\"><rect/></svg>",
            "<svg xmlns=\"http://www.w3.org/2000/svg\"><g></svg>",
            "<svg xmlns=\"http://www.w3.org/2000/svg\"/><svg xmlns=\"http://www.w3.org/2000/svg\"/>",
            "just some text",
            "",
        ] {
            assert!(check(bad.as_bytes()).is_err(), "{bad}");
        }
        assert!(check(b"\xff\xfe<\x00s\x00").is_err(), "not UTF-8");
        // A size of nothing, as usvg refused; what it took is taken.
        let svg = |a: &str| format!("<svg xmlns=\"http://www.w3.org/2000/svg\" {a}><rect width=\"5\" height=\"5\"/></svg>");
        for nothing in [r#"width="0" height="0""#, r#"width="0""#, r#"width="-1" height="10""#, r#"height="0px""#, r#"width="0%""#, r#"width="-1e1em""#, r#"width="0" viewBox="0 0 10 10""#] {
            assert!(check(svg(nothing).as_bytes()).is_err(), "{nothing}");
        }
        for taken in ["", r#"width="100%" height="10""#, r#"width="10em""#, r#"width="1e1" height="2E-1""#, r#"width="nan""#, r#"width="auto""#, r#"viewBox="0 0 0 10""#, r#"viewBox="0 0 10 -1""#, r#"width=" 0 ""#] {
            assert!(check(svg(taken).as_bytes()).is_ok(), "{taken}");
        }
        for good in [
            "<?xml version=\"1.0\"?>\n<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\">\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\"/>",
            "<s:svg xmlns:s=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 1 1\"/>",
            "<svg viewBox=\"0 0 10 10\"><rect/></svg>",
        ] {
            assert!(check(good.as_bytes()).is_ok(), "{good}");
        }
    }

    /// Entities that grow a billion times are refused at once, and so is a
    /// file of more nodes than a check may hold.
    #[test]
    fn entities_and_nodes_dont_grow_without_end() {
        let mut lol = String::from("<?xml version=\"1.0\"?><!DOCTYPE svg [<!ENTITY l0 \"<g/>\">");
        for i in 1..10 {
            let prev = format!("&l{};", i - 1).repeat(10);
            lol += &format!("<!ENTITY l{i} \"{prev}\">");
        }
        lol += "]><svg xmlns=\"http://www.w3.org/2000/svg\">&l9;</svg>";
        let t = std::time::Instant::now();
        assert!(check(lol.as_bytes()).is_err());
        assert!(t.elapsed() < std::time::Duration::from_millis(500), "{:?}", t.elapsed());
        let many = format!("<svg xmlns=\"http://www.w3.org/2000/svg\">{}</svg>", "<g/>".repeat(500_000));
        assert!(many.len() as u64 <= MAX_SVG_BYTES);
        assert!(check(many.as_bytes()).is_ok(), "half a million nodes: taken");
        let wide = format!("<!DOCTYPE svg [<!ENTITY g \"<g/><g/><g/><g/>\">]><svg xmlns=\"http://www.w3.org/2000/svg\">{}</svg>", "&g;".repeat(MAX_NODES as usize / 4 + 10));
        assert!(wide.len() as u64 <= MAX_SVG_BYTES);
        assert!(check(wide.as_bytes()).is_err(), "past MAX_NODES: refused");
    }

    /// A small file that says a long text over and over, by an entity or
    /// through others, is refused before it's read; so is one with prefixes
    /// without end. The parser's own limits stop none of these.
    #[test]
    fn a_small_file_that_grows_when_read_is_refused() {
        let svg = |dtd: &str, attrs: &str, body: &str| format!("<!DOCTYPE svg [{dtd}]><svg xmlns=\"http://www.w3.org/2000/svg\" {attrs}>{body}</svg>");
        let long = "A".repeat(100_000);
        let one = format!("<!ENTITY a \"{long}\">");
        let through = format!("<!ENTITY a '{long}'><!ENTITY b \"{}\"><!ENTITY c '&b;&b;'>", "&a;".repeat(20));
        let nested: String = (0..300).map(|i| format!("<g xmlns:p{i}=\"urn:x\">")).collect::<String>() + &"</g>".repeat(300);
        let names: String = (0..300).map(|i| format!("<!ENTITY n{i} \"x\">")).collect();
        for (name, f) in [
            ("in an attribute", svg(&one, &format!("d=\"{}\"", "&a;".repeat(100)), "")),
            ("in text", svg(&one, "", &format!("<text>{}</text>", "&a;".repeat(100)))),
            ("through others", svg(&through, "", "<text>&c;</text>")),
            ("prefixes", svg("", "", &nested)),
            ("entities", svg(&names, "", "")),
            // U+1680 is a space to Rust and a letter to the parser.
            ("an odd letter in a name", svg(&format!("<!ENTITY a\u{1680}b \"{long}\">"), "", &format!("<text>{}</text>", "&a\u{1680}b;".repeat(100)))),
            ("an odd first letter", svg(&format!("<!ENTITY \u{1680}a \"{long}\">"), "", &format!("<text>{}</text>", "&\u{1680}a;".repeat(100)))),
            ("a % one", svg(&format!("<!ENTITY % a \"{long}\">"), "", &format!("<text>{}</text>", "&a;".repeat(100)))),
            ("odd letters in prefixes", svg("", "", &nested.replace("xmlns:p", "xmlns:p\u{1680}"))),
            ("attributes", svg("", &(0..600).map(|i| format!("a{i}='=>' ")).collect::<String>(), "")),
            ("attributes after an odd quote", svg("", "", &format!("<!-- ' <x \" --><g {}/>", (0..600).map(|i| format!("a{i}=\"\" ")).collect::<String>()))),
            ("open tags in entities", {
                let open: String = (0..20).map(|e| format!("<!ENTITY e{e} \"<g {}\">", (0..400).map(|i| format!("a{e}x{i}='' ")).collect::<String>())).collect();
                svg(&open, "", &(0..20).map(|e| format!("&e{e};")).collect::<String>())
            }),
            ("long addresses", svg("", &(0..30).map(|i| format!("xmlns:p{i}=\"{}{i}\" ", "u".repeat(1000))).collect::<String>(), "")),
            ("long addresses by entity", svg(&format!("<!ENTITY u \"{}\">", "u".repeat(1000)), &(0..30).map(|i| format!("xmlns:p{i} = '&u;{i}' ")).collect::<String>(), "")),
            ("a long prefix", svg("", &format!("xmlns:{}=\"urn:x\"", "p".repeat(300)), "")),
        ] {
            assert!((f.len() as u64) < MAX_SVG_BYTES);
            let t = std::time::Instant::now();
            assert_eq!(check(f.as_bytes()), Err("it repeats itself too much".into()), "{name}");
            assert!(check_shared(f.as_bytes()).is_err(), "{name}");
            assert!(t.elapsed() < std::time::Duration::from_millis(500), "{name}: {:?}", t.elapsed());
        }
        // A comment full of the word: harmless, and read as quickly.
        for filler in ["<!ENTITY".repeat(200_000), "<!ENTITY a ".repeat(150_000), "xmlns:".repeat(300_000)] {
            let t = std::time::Instant::now();
            let _ = check(svg("", "", &format!("<!--{filler}-->")).as_bytes());
            assert!(t.elapsed() < std::time::Duration::from_secs(2), "{:?}: {:?}", &filler[..12], t.elapsed());
        }
        // A banner drawn with `=` is no attribute.
        assert!(check(svg("", "", &format!("<!-- {} --><g/>", "=".repeat(2000))).as_bytes()).is_ok());
        // As it is once unpacked: 2 MB may still be added, and used.
        assert!(check(svg(&one, "", &format!("<text>{}</text>", "&a;".repeat(20))).as_bytes()).is_ok());
        assert!(check(svg("<!ENTITY ns_svg \"http://www.w3.org/2000/svg\">", "xmlns:s=\"&ns_svg;\"", &"<g xmlns:s=\"&ns_svg;\"/>".repeat(1000)).as_bytes()).is_ok());
    }

    #[cfg(feature = "render")]
    #[test]
    fn rendering_gives_a_non_empty_rgba_image_at_the_width_asked() {
        let img = render(SQUARES.as_bytes(), 600).unwrap();
        assert_eq!((img.width(), img.height()), (600, 200));
        let drawn = img.pixels().filter(|p| p[3] > 0).count();
        assert!(drawn > 1000, "{drawn} pixels drawn");
        // The circle's middle is black and opaque; a corner is empty.
        assert_eq!(img.get_pixel(300, 100).0, [0, 0, 0, 255]);
        assert_eq!(img.get_pixel(599, 0)[3], 0);
    }

    #[cfg(feature = "render")]
    #[test]
    fn files_and_urls_in_an_svg_are_not_loaded() {
        let dir = std::env::temp_dir().join(format!("lsa-svg-href-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let png = dir.join("red.png");
        image::RgbImage::from_pixel(10, 10, image::Rgb([255, 0, 0])).save(&png).unwrap();
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 10 10">
  <image width="10" height="10" xlink:href="{}"/><image width="10" height="10" href="https://example.org/x.png"/></svg>"#,
            png.display()
        );
        let img = render(svg.as_bytes(), 10).unwrap();
        assert!(img.pixels().all(|p| p[3] == 0), "nothing from outside is drawn");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_same_drawing_gets_the_same_name() {
        assert_eq!(short_hash(b"abc"), short_hash(b"abc"));
        assert_ne!(short_hash(b"abc"), short_hash(b"abd"));
        assert_eq!(short_hash(b"abc").len(), 12);
    }
}
