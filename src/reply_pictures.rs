//! Pictures in an AI reply. Nothing a reply holds makes a network call by
//! being shown (docs/tasks/ai-panel-text.md, part 1): a reply, which a web
//! page or a note can steer, could otherwise send text to any address in
//! a picture's URL. So a web picture there is a box that says where it is,
//! fetched only by its own "Load This Picture" (`image::web_in_reply`),
//! whatever "Load pictures from the web" says; and only a plain file name
//! in `assets/` is drawn (`image::file_of`). Notes don't change.

use crate::editor::image;
use learning_skills_core::text::{Marks, Run};
use learning_skills_core::{Block, BlockId, BlockKind, RichText};
use std::cell::RefCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// `blocks` (a reply's) with their pictures made safe to show.
pub(crate) fn only_safe_pictures(blocks: &mut [Block]) {
    for b in blocks {
        only_safe_pictures(&mut b.children);
        let BlockKind::Image { src, alt, .. } = &mut b.kind else { continue };
        let alt = alt.clone().filter(|a| !a.trim().is_empty());
        let text = if image::is_remote(src) {
            *src = src.trim().to_string();
            if url::Url::parse(src).is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some()) {
                continue;
            }
            as_link(src, alt)
        } else if image::file_of(src).is_some() {
            continue;
        } else {
            // A path with folders, `..` or from the root: no file of ours.
            RichText::plain(alt.unwrap_or_default())
        };
        b.kind = BlockKind::Text;
        b.text = text;
    }
}

/// A web picture as its words: its alt text, or the address, as a link the
/// browser opens.
fn as_link(src: &str, alt: Option<String>) -> RichText {
    let words = alt.filter(|a| !a.trim().is_empty()).unwrap_or_else(|| src.to_string());
    let link = Marks { link: Some(src.to_string()), ..Marks::default() };
    RichText { runs: vec![Run { len: words.len(), marks: link }], text: words }
}

/// Blocks picked in a reply as the AI wrote them, for a note: a drawing is
/// its ```svg code again (never its temporary file, and once, also with its
/// source shown under it), a web picture its link; the app's own line
/// under a drawing that wasn't drawn is left out.
pub(crate) fn as_written(blocks: Vec<Block>) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::with_capacity(blocks.len());
    for mut b in blocks {
        if b.id.0 & LINE_ID != 0 && b.id.0 & !LINE_ID < SMALL_ID {
            continue;
        }
        if b.id.0 & SOURCE_ID != 0 && out.last().is_some_and(|l| l.id.0 == b.id.0 & !SOURCE_ID) {
            continue;
        }
        if let BlockKind::Image { src, alt, .. } = &b.kind {
            if let Some(hash) = drawn_hash(Path::new(src)) {
                let Some(source) = source_of(&hash) else { continue };
                b.text = RichText::plain(source);
                b.kind = BlockKind::Code { lang: Some("svg".into()) };
            } else if image::is_remote(src) {
                b.text = as_link(src, alt.clone());
                b.kind = BlockKind::Text;
            }
        }
        out.push(b);
    }
    out
}

/// The drawings among `blocks`, a reply's on their way into a note, as
/// pictures stored in `assets`: those the panel draws (whole, taken by the
/// app and by the helper, the first ten). The rest stay code.
pub(crate) fn store_drawings(assets: &Path, blocks: &mut [Block]) -> Result<(), String> {
    fn go(assets: &Path, blocks: &mut [Block], seen: &mut usize) -> Result<(), String> {
        for b in blocks {
            go(assets, &mut b.children, seen)?;
            if !crate::reply_svg::is_svg_code(b) {
                continue;
            }
            *seen += 1;
            let hash = hash_of(&b.text.text);
            if *seen > MAX_REPLY_SVGS || !is_good(&hash) {
                continue;
            }
            b.kind = BlockKind::Image { src: store(assets, &b.text.text)?, alt: None, width: None };
            b.text = RichText::default();
        }
        Ok(())
    }
    if waits(blocks, &mut 0) {
        return Err("a drawing isn't ready yet; nothing was changed".into());
    }
    go(assets, blocks, &mut 0)
}

/// The helper hasn't said yet whether it can draw one of the drawings in
/// `blocks`: a picture or code, that isn't known. (Away, it's not asked.)
fn waits(blocks: &[Block], seen: &mut usize) -> bool {
    blocks.iter().any(|b| {
        if waits(&b.children, seen) {
            return true;
        }
        if !crate::reply_svg::is_svg_code(b) {
            return false;
        }
        *seen += 1;
        let hash = hash_of(&b.text.text);
        *seen <= MAX_REPLY_SVGS && !is_good(&hash) && ASKED.with_borrow(|a| a.contains(&hash)) && !BAD.with_borrow(|b| b.contains(&hash))
    })
}

/// As `add_svg` stores a drawing: checked, named by its content.
fn store(assets: &Path, source: &str) -> Result<String, String> {
    image::store_svg_in(assets, source.as_bytes()).map_err(|e| format!("the drawing wasn't taken: {e}; nothing was changed"))
}

/// The drawing `hash` for a note: its ```svg code, which `store_drawings`
/// makes a picture. Only one the helper has drawn.
pub(crate) fn drawing_block(hash: &str) -> Result<Block, String> {
    let source = source_of(hash).filter(|_| is_good(hash)).ok_or("the drawing isn't ready yet; nothing was changed")?;
    let id = learning_skills_core::BlockId(learning_skills_core::block::random_block_id());
    let mut b = Block::new(id, BlockKind::Code { lang: Some("svg".into()) });
    b.text = RichText::plain(source);
    Ok(b)
}

/// `text`, copied in a reply made of `blocks`, for the clipboard: a web
/// picture is a link, so a paste in a note never makes a picture that
/// "Load pictures from the web" would fetch; a drawing is its source.
pub(crate) fn copied(mut text: String, blocks: &[Block]) -> String {
    fn go(text: &mut String, blocks: &[Block]) {
        for b in blocks {
            go(text, &b.children);
            let BlockKind::Image { src, alt, .. } = &b.kind else { continue };
            let alt = alt.as_deref().unwrap_or("");
            // As the editor copies a picture.
            let picture = format!("![{alt}]({src})");
            if !image::is_remote(src) || !text.contains(&picture) {
                continue;
            }
            // Nothing in the words or the address may end the link early
            // and begin a picture of its own.
            let address: String = src.chars().map(|c| match c { '(' => "%28".into(), ')' => "%29".into(), '<' => "%3C".into(), '>' => "%3E".into(), c if c.is_whitespace() => "%20".into(), c => c.to_string() }).collect();
            let words = if alt.trim().is_empty() { address.clone() } else { alt.to_string() };
            let words = words.replace(['[', ']', '\\', '`', '\n'], " ");
            *text = text.replace(&picture, &format!("[{}]({address})", words.trim()));
        }
    }
    go(&mut text, blocks);
    for_copy(text)
}

/// The helper could draw it: it was asked, or it's shown.
fn is_good(hash: &str) -> bool {
    GOOD.with_borrow(|g| g.contains(hash)) || file_now(hash).and_then(|f| image::known(&f)).is_some_and(|(_, size)| size.is_some())
}

/// The drawing `hash` as the AI wrote it.
pub(crate) fn source_of(hash: &str) -> Option<String> {
    DRAWN.with_borrow(|d| d.get(hash).map(|d| d.source.clone()))
}

/// SHA-256, whole: no crafted SVG can share another's file, its bad mark
/// or its Show Source.
fn hash_of(source: &str) -> String {
    learning_skills_store::assets::sha256_hex(source.as_bytes())
}

// ---- SVGs drawn in a reply (part 3) ----

/// At most this many SVGs are drawn in one reply; the rest stay code.
pub(crate) const MAX_REPLY_SVGS: usize = 10;

/// Where a reply's SVGs are kept to be drawn: this user's temporary
/// folder, outside the library, one folder per running app (by process
/// id, so two apps never empty each other's); those of apps that are gone
/// are removed at start. Never a picture
/// of the library's (`file_of` takes only a plain name in `assets/`),
/// never synced, and a reply can't name it: its own pictures are made safe
/// (`only_safe_pictures`) before these are added. Tests: inside their own
/// test folder.
pub(crate) fn reply_svgs_dir() -> PathBuf {
    // Resolved (macOS's temporary folder is reached through a link), so a
    // drawing's path is the one `drawn_file` resolves it to.
    let parent = parent_dir();
    let _ = std::fs::create_dir_all(&parent);
    parent.canonicalize().unwrap_or(parent).join(format!("{REPLY_SVGS}{}", std::process::id()))
}

/// `src` if it's an SVG this app drew for a reply: a `<name>.svg` file
/// directly in `reply_svgs_dir`, resolved (a link there can't lead out),
/// as that resolved path.
/// Anything else is no drawing of ours (`image::resolve`).
pub(crate) fn drawn_file(src: &str) -> Option<PathBuf> {
    let p = Path::new(src);
    if p.extension().and_then(|e| e.to_str()) != Some("svg") {
        return None;
    }
    let dir = reply_svgs_dir().canonicalize().ok()?;
    let real = p.canonicalize().ok()?;
    // The resolved path: the file checked is the file read.
    (real.parent() == Some(dir.as_path()) && real.is_file()).then_some(real)
}

/// This app's own temporary folder, for more than the drawings: gone at
/// quit (`remove_ours`), or at the next start after a crash.
pub(crate) fn temporary_dir() -> PathBuf {
    reply_svgs_dir()
}

fn parent_dir() -> PathBuf {
    #[cfg(test)]
    return crate::persistence::assets_dir();
    #[cfg(not(test))]
    std::env::temp_dir()
}

/// The folders' names, before the process id: how a drawn reply SVG is
/// told apart (`drawn_hash`).
const REPLY_SVGS: &str = "robora-reply-svgs-";

/// The folders in `parent` of apps no longer running (their process id
/// answers no signal), removed; this app's and other running apps' stay.
fn remove_gone(parent: &Path) {
    let Ok(entries) = std::fs::read_dir(parent) else { return };
    for e in entries.flatten() {
        let name = e.file_name();
        let Some(pid) = name.to_str().and_then(|n| n.strip_prefix(REPLY_SVGS)).and_then(|p| p.parse::<i32>().ok()) else { continue };
        // SAFETY: signal 0 only asks whether the process exists.
        let alive = pid > 0 && (unsafe { libc::kill(pid, 0) } == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM));
        if !alive {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

static CLEARED: std::sync::Once = std::sync::Once::new();

/// At launch: the folders of apps that are gone (a crash leaves its own)
/// removed, once a run, also when this run never draws a reply.
pub(crate) fn sweep_at_launch() {
    CLEARED.call_once(|| remove_gone(&parent_dir()));
}

/// At quit: this app's own folder goes; other running apps' stay.
pub(crate) fn remove_ours() {
    let _ = std::fs::remove_dir_all(reply_svgs_dir());
}

/// This app's folder, the gone apps' removed once a run, before the first
/// reply is drawn.
fn fresh_dir() -> PathBuf {
    sweep_at_launch();
    reply_svgs_dir()
}

thread_local! {
    /// The SVGs the helper called bad (by hash), until the app quits: shown
    /// as code. And those already asked, so each is asked once.
    static BAD: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    static ASKED: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    /// Those the helper could draw: they can go in a note.
    static GOOD: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    /// The drawings by hash, as their source has them.
    static DRAWN: RefCell<std::collections::HashMap<String, Source>> = RefCell::new(Default::default());
    /// The drawings (by hash) whose code is shown under them ("Show Source").
    static SOURCES: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    /// Bumped when one is found bad or its source shown or hidden, so the
    /// replies are drawn again.
    static GENERATION: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// A drawing's source, looked at once.
struct Source {
    source: String,
    /// Only in the text's colour: where that goes in it
    /// (`reply_svg::line_only`).
    line: Option<usize>,
}

/// The panel's text colour now, as a line drawing's file is named and
/// filled in with it.
pub(crate) fn ink() -> String {
    let c = crate::design::color::page_text().to_rgb();
    let b = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
    format!("{:02x}{:02x}{:02x}", b(c.r), b(c.g), b(c.b))
}

/// The file the drawing `hash` is drawn from now, written if it isn't
/// there: a line drawing has one for each colour of the text.
fn file_now(hash: &str) -> Option<PathBuf> {
    let ink = ink();
    DRAWN.with_borrow(|d| {
        let s = d.get(hash)?;
        let dir = fresh_dir();
        let (name, text) = match s.line {
            Some(at) => (format!("{hash}-{ink}.svg"), std::borrow::Cow::Owned(crate::reply_svg::with_ink(&s.source, at, &ink))),
            None => (format!("{hash}.svg"), std::borrow::Cow::Borrowed(s.source.as_str())),
        };
        let file = dir.join(name);
        let there = file.is_file() || (std::fs::create_dir_all(&dir).is_ok() && std::fs::write(&file, text.as_bytes()).is_ok());
        there.then_some(file)
    })
}

/// A reply's picture `src` in the colours of now (the large view stays
/// open while they change).
pub(crate) fn src_now(src: &str) -> String {
    let now = drawn_hash(Path::new(src)).and_then(|h| file_now(&h));
    now.map_or_else(|| src.to_string(), |f| f.to_string_lossy().into_owned())
}

/// Whether the drawn file `path` is a line drawing: straight on the panel,
/// with no white card.
pub(crate) fn is_line(path: &Path) -> bool {
    drawn_hash(path).is_some() && path.file_stem().and_then(|s| s.to_str()).is_some_and(|s| s.contains('-'))
}

/// Changes when what a reply's SVGs look like may have changed.
pub(crate) fn generation() -> u64 {
    GENERATION.get()
}

/// Whether the code of the drawing `hash` is shown under it.
pub(crate) fn source_shown(hash: &str) -> bool {
    SOURCES.with_borrow(|s| s.contains(hash))
}

/// "Show Source" / "Hide Source" under the drawing `hash`.
pub(crate) fn toggle_source(hash: &str) {
    SOURCES.with_borrow_mut(|s| {
        if !s.remove(hash) {
            s.insert(hash.to_string());
        }
    });
    GENERATION.set(GENERATION.get() + 1);
}

/// `text` on its way to the clipboard, with each drawn reply SVG's
/// picture (`![](…/robora-reply-svgs-<pid>/<hash>.svg)`) as its ```svg
/// source: a copy never gives the temporary file's path, which names the
/// user's folder. Anything else is as it was.
pub(crate) fn for_copy(text: String) -> String {
    if !text.contains(REPLY_SVGS) {
        return text;
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some(at) = rest.find("![") {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        // Only `![alt](path)` as one piece: the alt holds no `[`, `]` or
        // line end, `](` comes straight after it, and the path holds no
        // `)` or line end. Anything else is the user's text, kept.
        let picture = (|| {
            let open = tail.find(']')?;
            let path_at = open + 2;
            if tail.get(open..path_at)? != "](" || tail[2..open].contains(['\n', '[']) {
                return None;
            }
            let close = tail[path_at..].find([')', '\n'])? + path_at;
            if tail.as_bytes()[close] != b')' {
                return None;
            }
            let hash = drawn_hash(std::path::Path::new(&tail[path_at..close]))?;
            Some((close + 1, hash))
        })();
        match picture {
            Some((len, hash)) => {
                // Its source; a file this run didn't draw: nothing of it.
                if let Some(src) = source_of(&hash) {
                    let fence = fence_for(&src);
                    out.push_str(&format!("{fence}svg\n{src}\n{fence}"));
                }
                rest = &tail[len..];
            }
            None => {
                out.push_str("![");
                rest = &tail[2..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// A fence longer than any in `code`: what's in it can't close it.
fn fence_for(code: &str) -> String {
    let most = code.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    "`".repeat(3.max(most + 1))
}

/// The hash a drawn reply SVG's file is named by (without its colour's
/// part), if `path` is one (by its folder's name: asked for every picture
/// a reply view draws, so it reads nothing).
pub(crate) fn drawn_hash(path: &Path) -> Option<String> {
    let folder = path.parent()?.file_name()?.to_str()?;
    let named = path.is_absolute() && folder.strip_prefix(REPLY_SVGS).is_some_and(|p| p.parse::<u32>().is_ok()) && path.extension()? == "svg";
    named.then(|| path.file_stem()?.to_str()?.split('-').next().map(str::to_string)).flatten()
}

/// What a reply's blocks became (`draw_svgs`).
#[derive(Default)]
pub(crate) struct Drawn {
    /// The drawn files the helper hasn't been asked about yet
    /// (`check_drawn`).
    pub ask: Vec<PathBuf>,
    /// The ```svg block still being written: "Drawing…" is shown for it, in
    /// a box of its shape once that's known.
    pub drawing: Option<Drawing>,
}

/// A drawing still being written: its block and its size.
pub(crate) type Drawing = (BlockId, Option<(f32, f32)>);

/// A reply's ```svg blocks drawn as pictures, each as soon as its closing
/// fence is there; `open` is the one still being written, if any. At most `MAX_REPLY_SVGS`, each at most 2 MB and an SVG the app takes;
/// the rest, and those the helper called bad, stay code with a short line
/// under them. One whose source is shown has its code under the picture
/// too ("Show Source").
pub(crate) fn draw_svgs(blocks: &mut Vec<Block>, open: Option<BlockId>) -> Drawn {
    let mut drawn = Drawn::default();
    draw_in(blocks, open, &mut 0, &mut drawn);
    drawn
}

/// The ids of the blocks added to a reply: the same each time it's read
/// again, so a click on one stays its own. A reply's own ids are small
/// numbers in a row.
const SOURCE_ID: u64 = 1 << 61;
const LINE_ID: u64 = 1 << 60;
/// A reply's own ids are under this.
const SMALL_ID: u64 = 1 << 40;

fn draw_in(blocks: &mut Vec<Block>, open: Option<BlockId>, seen: &mut usize, drawn: &mut Drawn) {
    let mut i = 0;
    while i < blocks.len() {
        draw_in(&mut blocks[i].children, open, seen, drawn);
        if !crate::reply_svg::is_svg_code(&blocks[i]) {
            i += 1;
            continue;
        }
        *seen += 1;
        let source = blocks[i].text.text.clone();
        if Some(blocks[i].id) == open {
            // One that won't be drawn anyway is code from the start.
            if *seen <= MAX_REPLY_SVGS && source.len() as u64 <= learning_skills_pictures::svg::MAX_SVG_BYTES {
                drawn.drawing = Some((blocks[i].id, crate::reply_svg::shape_of(&source)));
            }
            i += 1;
            continue;
        }
        let hash = hash_of(&source);
        let known = DRAWN.with_borrow(|d| d.contains_key(&hash));
        let why = if *seen > MAX_REPLY_SVGS {
            Some(format!("Not drawn: more than {MAX_REPLY_SVGS} drawings in one reply."))
        } else if source.len() as u64 > learning_skills_pictures::svg::MAX_SVG_BYTES {
            Some("Not drawn: it's over 2 MB.".into())
        } else if !known && learning_skills_pictures::svg::check(source.as_bytes()).is_err() {
            Some("Not drawn: this isn't an SVG the app takes.".into())
        } else if BAD.with_borrow(|b| b.contains(&hash)) {
            Some("Not drawn: this drawing couldn't be drawn.".into())
        } else {
            None
        };
        if let Some(why) = why {
            let mut line = Block::new(BlockId(blocks[i].id.0 | LINE_ID), BlockKind::Text);
            line.text = RichText::plain(why);
            blocks.insert(i + 1, line);
            i += 2;
            continue;
        }
        if !known {
            let line = crate::reply_svg::line_only(&source);
            DRAWN.with_borrow_mut(|d| d.insert(hash.clone(), Source { source, line }));
        }
        let Some(file) = file_now(&hash) else {
            // Not written: shown as code, as before.
            i += 1;
            continue;
        };
        if !ASKED.with_borrow(|a| a.contains(&hash)) {
            drawn.ask.push(file.clone());
        }
        let code = blocks[i].clone();
        // The same id each time it's drawn, so a click on it stays its own.
        blocks[i].kind = BlockKind::Image { src: file.to_string_lossy().into_owned(), alt: None, width: None };
        blocks[i].text = RichText::default();
        if source_shown(&hash) {
            let mut code = code;
            code.id = BlockId(code.id.0 | SOURCE_ID);
            blocks.insert(i + 1, code);
            i += 1;
        }
        i += 1;
    }
}

/// The size the drawing `hash` gives itself, for its box until the helper
/// has measured it.
pub(crate) fn shape_of(hash: &str) -> Option<(f32, f32)> {
    DRAWN.with_borrow(|d| d.get(hash).and_then(|s| crate::reply_svg::shape_of(&s.source)))
}

/// Asks the helper, off the main thread, whether each newly drawn SVG is
/// one it can draw; a bad one is remembered and the replies drawn again,
/// with it as code. The helper away says nothing: it's drawn when back.
pub(crate) fn check_drawn(files: Vec<PathBuf>, cx: &mut gpui::App) {
    let files: Vec<PathBuf> = files
        .into_iter()
        .filter(|f| drawn_hash(f).is_some_and(|h| ASKED.with_borrow_mut(|a| a.insert(h))))
        .collect();
    if files.is_empty() {
        return;
    }
    cx.spawn(async move |cx| {
        let sizes = cx.background_executor().spawn(async move { files.into_iter().map(|f| (image::read_size(&f), f)).collect::<Vec<_>>() }).await;
        let (mut good, mut bad) = (Vec::new(), Vec::new());
        for (size, f) in sizes {
            match size {
                Some(Some(_)) => good.extend(drawn_hash(&f)),
                Some(None) => bad.push(f),
                // The helper away: asked again when it's read again.
                None => {
                    ASKED.with_borrow_mut(|a| drawn_hash(&f).is_some_and(|h| a.remove(&h)));
                }
            }
        }
        GOOD.with_borrow_mut(|g| g.extend(good));
        if bad.is_empty() {
            return;
        }
        BAD.with_borrow_mut(|b| b.extend(bad.iter().filter_map(|f| drawn_hash(f))));
        GENERATION.set(GENERATION.get() + 1);
        cx.update(|cx| cx.refresh_windows());
    })
    .detach();
}

#[cfg(test)]
#[path = "reply_pictures_tests.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "reply_svg_tests.rs"]
mod svg_tests;

#[cfg(test)]
#[path = "reply_look_tests.rs"]
mod look_tests;
