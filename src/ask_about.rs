//! Ask About This Note (owner, 2026-12-21): from a note's menus, a chip in
//! the AI panel's composer that says which note the next message is about.
//! Several notes make several chips. The open note, the tabs and a text he
//! had started stay as they are, and nothing is sent until he sends it.
//!
//! The notes go along in that one message's text to the model, as they are
//! then, through the AI's locks (`ai_lock::open_note_now`). In the chat the
//! message starts with a line of its own, "About: <title> · <title>"
//! (`chat_store::about_line`), which counts nowhere as his words. A
//! selection is shown as a quote (`ask_quote`).

use crate::ai_lock::OpenNote;
use crate::app::Workspace;
use crate::design::menu::MenuItem;
use crate::design::tooltip::Tipped;
use crate::design::{color, icon, shape};
use gpui::prelude::FluentBuilder;
use gpui::*;
use learning_skills_core::ai_access::{AiAccess, wiki_spans};
use learning_skills_core::links::NoteLink;
use learning_skills_core::{Block, BlockKind, DocId, Library, RichText};

/// A note on a chip: by its uid, with the title it had (for one deleted
/// since). `part`: a selection of it (Ask About Selection), its text as
/// it was when he asked; `None` for the whole note.
#[derive(Clone, Debug, PartialEq)]
pub struct About {
    pub uid: String,
    pub title: String,
    pub part: Option<String>,
    /// The notes a selection's links go to, by slug, whose words it has.
    /// In memory only. `None`: from before a restart, so the text itself is
    /// looked for in the note (`still_shown`).
    pub links: Option<Vec<String>>,
}

/// So many notes at a time: there's room for that in the panel.
pub const MAX_NOTES: usize = 10;
/// The characters of several notes together, as much as the app sends of a
/// chat's own history. One note alone always goes whole.
pub const MAX_CHARS: usize = crate::agent_panel::HISTORY_BUDGET;

pub const TOO_MANY: &str = "You can ask about 10 notes and selections at a time.";
pub const TOO_LONG: &str = "These notes and selections are too long to send together. Remove one first.";

/// A chip's height, the room between two, and the rows shown at once.
const CHIP: f32 = 28.;
const GAP: f32 = 4.;
const ROWS: f32 = 3.;
/// Shown at once with a selection among them: one quote and a half.
const QUOTES: f32 = 132.;

/// A note the message is about: `body` is left out when what's sent
/// already has it (it's the open note). `part`: only this selected text
/// of it.
pub(crate) struct Asked<'a> {
    pub id: DocId,
    pub slug: &'a str,
    pub title: &'a str,
    pub body: Option<&'a str>,
    pub part: Option<&'a str>,
}

/// What goes before his message: the notes it's about, then the
/// selections.
pub(crate) fn for_model(asked: &[Asked]) -> String {
    let notes = asked.iter().filter(|a| a.part.is_none()).count();
    let parts = asked.len() - notes;
    let (which, these) = match (notes, parts) {
        (1, 0) => ("The note".to_string(), "\"this note\" means this one"),
        (n, 0) => (format!("The {n} notes"), "\"these notes\" means these"),
        (0, 1) => ("The selected text".to_string(), "\"this\" means this selected text"),
        (0, n) => (format!("The {n} selected parts"), "\"these\" means these selected parts"),
        _ => ("The notes and selected parts".to_string(), "\"these\" means these"),
    };
    let mut out = format!("# {which} this message is about\n\nIn this message, {these}, whatever note is open.\n\n");
    for n in asked.iter().filter(|a| a.part.is_none()) {
        out.push_str(&format!("## Note id {}, slug {}, title {}\n\n", n.id.0, n.slug, n.title));
        match n.body {
            Some(body) => out.push_str(&format!("Its body (markdown):\n\n{body}\n\n(The end of note id {}.)\n\n", n.id.0)),
            None => out.push_str("(It's the open note: you have its body already.)\n\n"),
        }
    }
    for n in asked.iter().filter_map(|a| a.part.map(|p| (a, p))) {
        let (n, part) = n;
        out.push_str(&format!("## A part of note id {}, slug {}, title {}\n\nThe selected text:\n\n{part}\n\n(The end of the selected text.)\n\n", n.id.0, n.slug, n.title));
    }
    out.push_str("My message:\n");
    out
}

/// A selection's chip: the title, then its first few words.
pub(crate) fn part_label(title: &str, part: &str) -> String {
    const WORDS: usize = 4;
    let words: Vec<&str> = part.split_whitespace().collect();
    let start = words.iter().take(WORDS).copied().collect::<Vec<_>>().join(" ");
    let more = if words.len() > WORDS { "\u{2026}" } else { "" };
    format!("{title} \u{00B7} \u{201C}{start}{more}\u{201D}")
}

pub(crate) fn shown_title(title: &str) -> String {
    let t = learning_skills_core::links::shown_title(title).split_whitespace().collect::<Vec<_>>().join(" ");
    if t.is_empty() { "Untitled".into() } else { t }
}

/// A selection's text as the AI may see it: a link to a locked note (its
/// words, or `[[…]]` typed) reads "locked note"; selected cells go as their
/// table's Markdown, links to locked notes as `[[link not shown N]]`.
pub(crate) fn picked_for_ai(lib: &learning_skills_core::Library, access: &learning_skills_core::ai_access::AiAccess, picked: &crate::editor::Picked) -> String {
    use learning_skills_core::BlockKind;
    let markdown = |b: &learning_skills_core::Block| {
        let doc = learning_skills_core::Document { blocks: vec![b.clone()], ..Default::default() };
        access.body_for_ai(lib, &doc, &mut crate::ai_lock::LINKS.lock().unwrap_or_else(|e| e.into_inner())).trim_end().to_string()
    };
    match picked {
        crate::editor::Picked::Text(parts) => parts.iter().map(|(t, r)| access.plain_text_in(lib, t, r.clone())).collect::<Vec<_>>().join("\n"),
        crate::editor::Picked::Cells(b) => markdown(b),
        // As the same blocks selected; a table goes along whole.
        crate::editor::Picked::Blocks(blocks) => {
            let one = |b: &learning_skills_core::Block| match &b.kind {
                BlockKind::Table(_) | BlockKind::Image { .. } => markdown(b),
                _ => access.plain_text_in(lib, &b.text, 0..b.text.text.len()),
            };
            blocks.iter().map(one).collect::<Vec<_>>().join("\n")
        }
    }
}

/// The links in part `range` of a text, whole or not: their targets as
/// written.
fn links_at(t: &RichText, range: &std::ops::Range<usize>) -> Vec<String> {
    let inside = |r: &std::ops::Range<usize>| r.start < range.end && range.start < r.end;
    let marks = t.spans().filter(|(r, _)| inside(r)).filter_map(|(_, m)| NoteLink::from_url(m.link.as_deref()?));
    let typed = wiki_spans(&t.text).into_iter().filter(|(r, _)| inside(r)).filter_map(|(_, inner)| Some(learning_skills_core::links::parse_wiki(inner)?.0));
    // (In a table the alias's `|` is escaped.)
    marks.chain(typed).map(|l| l.note.strip_suffix('\\').unwrap_or(&l.note).to_string()).filter(|note| !note.is_empty()).collect()
}

/// Every text in `blocks`: tables' cells and nested blocks too.
fn texts<'a>(blocks: &'a [Block], out: &mut Vec<&'a RichText>) {
    for b in blocks {
        out.push(&b.text);
        if let BlockKind::Table(t) = &b.kind {
            out.extend(t.rows.iter().flatten().map(|c| &c.text));
        }
        texts(&b.children, out);
    }
}

/// The notes whose links' words are in `picked` as the AI may see it now
/// (`picked_for_ai`): their slugs.
fn links_of(lib: &Library, access: &AiAccess, picked: &crate::editor::Picked) -> Vec<String> {
    let whole = |b: &Block| {
        let mut all = Vec::new();
        texts(std::slice::from_ref(b), &mut all);
        all.into_iter().flat_map(|t| links_at(t, &(0..t.text.len()))).collect::<Vec<_>>()
    };
    let links: Vec<String> = match picked {
        crate::editor::Picked::Text(parts) => parts.iter().flat_map(|(t, r)| links_at(t, r)).collect(),
        crate::editor::Picked::Cells(b) => whole(b),
        crate::editor::Picked::Blocks(blocks) => blocks
            .iter()
            .flat_map(|b| match &b.kind {
                BlockKind::Table(_) | BlockKind::Image { .. } => whole(b),
                _ => links_at(&b.text, &(0..b.text.text.len())),
            })
            .collect(),
    };
    let mut slugs: Vec<String> = links.iter().filter_map(|target| lib.slug(access.visible_target(lib, target)?).map(str::to_string)).collect();
    slugs.sort();
    slugs.dedup();
    slugs
}

/// `md` with every `[[link not shown N]]` without its number. Only that
/// whole form: digits elsewhere may be a link's words.
fn unnumbered(md: &str) -> String {
    const OPEN: &str = "[[link not shown ";
    let mut parts = md.split(OPEN);
    let mut out = parts.next().unwrap_or_default().to_string();
    for p in parts {
        let rest = p.trim_start_matches(|c: char| c.is_ascii_digit() || c == '-');
        out.push_str(OPEN);
        out.push_str(if rest.starts_with("]]") { rest } else { p });
    }
    out
}

/// Whether each line of `part` is still in what the AI may see of note `id`
/// now. For a selection from before a restart: which links it had isn't
/// known, but one to a note that's locked now is hidden in the note as well.
fn still_shown(lib: &Library, access: &AiAccess, id: DocId, part: &str) -> bool {
    let Some(doc) = lib.get(id) else { return false };
    let mut all = Vec::new();
    texts(&doc.blocks, &mut all);
    let mut shown: Vec<String> = all.into_iter().map(|t| access.plain_text(lib, t)).collect();
    // (Tables and pictures are kept as Markdown.)
    shown.push(access.body_for_ai(lib, doc, &mut crate::ai_lock::LINKS.lock().unwrap_or_else(|e| e.into_inner())));
    // (A hidden link may have had another number before the restart.)
    let shown: Vec<String> = shown.iter().map(|s| unnumbered(s)).collect();
    unnumbered(part).lines().all(|line| shown.iter().any(|s| s.contains(line)))
}

/// Why selection `about` can't go: it has the words of a link to a note
/// that's locked from AI now (or was, when it was deleted). For his own
/// screen only: it says that note's title.
pub(crate) fn locked_link(lib: &Library, about: &About) -> Option<String> {
    let part = about.part.as_deref()?;
    if about.links.as_ref().is_some_and(Vec::is_empty) {
        return None;
    }
    let from = lib.id_for_slug(&about.uid);
    let text = format!("The text from \u{201C}{}\u{201D}", from.and_then(|id| lib.get(id)).map_or_else(|| about.title.clone(), |d| shown_title(&d.title.text)));
    let unsure = Some(format!("{text} may have a link to a note that\u{2019}s locked from AI now"));
    let (mut gone, mut unseen) = (Err(String::new()), Vec::new());
    crate::persistence::with_conn(|c| {
        gone = crate::ai_lock::locked_deleted_in(c);
        // (An old slug may be another note's by now: that one isn't gone.)
        let here = |id: DocId, slug: &str| c.query_row("SELECT EXISTS (SELECT 1 FROM cards WHERE id = ? AND slug = ?)", rusqlite::params![id.0 as i64, slug], |r| r.get(0)).unwrap_or(false);
        unseen = gone.iter().flatten().filter_map(|(slug, _)| lib.id_for_slug(slug).filter(|id| !here(*id, slug))).collect();
    });
    // Locks that can't be read: all count as locked.
    let (Ok(access), Ok(gone)) = (crate::ai_lock::access(), gone) else { return unsure };
    // Deleted by a sync that isn't shown here yet: still in `lib`.
    let access = access.with_locked(unseen);
    let Some(links) = &about.links else {
        let safe = !access.locks_any() && gone.is_empty() || from.is_some_and(|id| still_shown(lib, &access, id, part));
        return if safe { None } else { unsure };
    };
    let to = links.iter().find_map(|slug| match lib.id_for_slug(slug) {
        Some(id) => access.is_locked(id).then(|| lib.get(id).map(|d| shown_title(&d.title.text)).unwrap_or_default()),
        None => gone.iter().find(|(s, _)| s == slug).map(|(_, title)| shown_title(title)),
    })?;
    Some(format!("{text} has a link to \u{201C}{to}\u{201D}, which is locked from AI now"))
}

pub(crate) const CANT_SEE_PICTURES: &str = "The AI you chose can\u{2019}t see pictures here, so nothing was sent. Claude Code can.";
pub(crate) const PICTURE_NO_AI: &str = "Choose an AI first, in the AI panel. Claude Code can see pictures.";

impl Workspace {
    /// A chip for note `id`, added to the prompt, the panel open and the
    /// keys left where they are. If it can't be asked about now, it says
    /// why. Its chip is there already: that one is lit again.
    pub(crate) fn ask_about(&mut self, id: DocId, _window: &mut Window, cx: &mut Context<Self>) {
        if self.chat.read(cx).quiz.is_some() {
            return;
        }
        let Some((uid, title)) = self.lib(cx).slug(id).map(str::to_string).zip(self.lib(cx).get(id).map(|d| shown_title(&d.title.text))) else { return };
        let new = !self.asking_about.iter().any(|a| a.uid == uid && a.part.is_none());
        let about = About { uid, title, part: None, links: None };
        if let Some(why) = self.refused(id, new.then_some(&about), cx) {
            return self.editor.update(cx, |ed, cx| ed.show_notice(why, cx));
        }
        if new {
            self.asking_about.push(about);
            self.about_scroll.scroll_to_bottom();
        }
        let at = self.asking_about.iter().position(|a| Some(&a.uid) == self.lib(cx).slug(id).map(str::to_string).as_ref() && a.part.is_none());
        self.light_chip(at);
        self.open_agent(cx);
        cx.notify();
    }

    /// Chip `at` lit for a moment, so it's seen to arrive; with Reduce
    /// Motion it simply appears.
    fn light_chip(&mut self, at: Option<usize>) {
        let count = self.about_lit.map_or(0, |l| l.1 + 1);
        self.about_lit = at.filter(|_| !crate::design::motion::system_reduced()).map(|i| (i, count));
    }

    /// Ask About Selection: a chip for `text`, selected in note `id` (the
    /// note the editor that asked shows), taken now and added to the
    /// prompt, the keys left in the note. Refused as a note is; a locked
    /// note's text is never kept.
    pub(crate) fn ask_about_selection(&mut self, id: DocId, picked: crate::editor::Picked, _window: &mut Window, cx: &mut Context<Self>) {
        // Locks that can't be read: nothing is taken.
        let Ok(access) = crate::ai_lock::access() else { return };
        let text = picked_for_ai(self.lib(cx), &access, &picked);
        if self.chat.read(cx).quiz.is_some() || text.trim().is_empty() {
            return;
        }
        let Some((uid, title)) = self.lib(cx).slug(id).map(str::to_string).zip(self.lib(cx).get(id).map(|d| shown_title(&d.title.text))) else { return };
        let links = Some(links_of(self.lib(cx), &access, &picked));
        let about = About { uid, title, part: Some(text), links };
        if let Some(why) = self.refused(id, Some(&about), cx) {
            return self.editor.update(cx, |ed, cx| ed.show_notice(why, cx));
        }
        self.asking_about.push(about);
        self.about_scroll.scroll_to_bottom();
        self.light_chip(Some(self.asking_about.len() - 1));
        self.open_agent(cx);
        cx.notify();
    }

    /// Ask AI About This Picture: the picture `file` of note `id`, called
    /// `name`, goes to the message field as a file, and the keys with it.
    /// An AI that can't see pictures, or mustn't see this note, isn't given
    /// it: that's said instead. While Live is on it waits there too, and
    /// goes with what's said next; the keys stay where they are.
    pub(crate) fn ask_about_picture(&mut self, id: DocId, file: std::path::PathBuf, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let no = if self.chat.read(cx).quiz.is_some() {
            Some("Finish the quiz first.".to_string())
        } else if crate::quiz::locked(id) {
            Some(format!("{}.", crate::quiz::LOCKED))
        } else {
            match self.chat.read(cx).provider {
                crate::app::Provider::Claude => None,
                crate::app::Provider::Nobody => Some(PICTURE_NO_AI.into()),
                _ => Some(CANT_SEE_PICTURES.into()),
            }
        };
        if let Some(why) = no {
            return self.editor.update(cx, |ed, cx| ed.show_notice(why, cx));
        }
        self.chat.update(cx, |c, cx| {
            c.file_refusals.clear();
            c.hand_over_named(vec![(file, Some(name))], Some(id), cx);
        });
        self.open_agent(cx);
        if !self.live_on {
            self.agent_keys_to_field(window, cx);
        }
    }

    /// Whether Ask About This Note would take note `id` now.
    pub(crate) fn takes_note(&self, id: DocId, cx: &App) -> bool {
        let Some((uid, title)) = self.lib(cx).slug(id).map(str::to_string).zip(self.lib(cx).get(id).map(|d| shown_title(&d.title.text))) else { return false };
        let new = !self.asking_about.iter().any(|a| a.uid == uid && a.part.is_none());
        self.chat.read(cx).quiz.is_none() && self.refused(id, new.then_some(&About { uid, title, part: None, links: None }), cx).is_none()
    }

    /// Whether Ask About Selection would take `picked` of note `id` now.
    pub(crate) fn takes_selection(&self, id: DocId, picked: &crate::editor::Picked, cx: &App) -> bool {
        let Ok(access) = crate::ai_lock::access() else { return false };
        let text = picked_for_ai(self.lib(cx), &access, picked);
        let Some((uid, title)) = self.lib(cx).slug(id).map(str::to_string).zip(self.lib(cx).get(id).map(|d| shown_title(&d.title.text))) else { return false };
        self.chat.read(cx).quiz.is_none() && !text.trim().is_empty() && self.refused(id, Some(&About { uid, title, part: Some(text), links: None }), cx).is_none()
    }

    /// Why note `id` can't be asked about now, with `adding` as a new chip.
    fn refused(&self, id: DocId, adding: Option<&About>, cx: &App) -> Option<String> {
        if self.live_on {
            Some("Stop Live first.".to_string())
        } else if crate::quiz::locked(id) {
            Some(format!("{}.", crate::quiz::LOCKED))
        } else if adding.is_some() && self.asking_about.len() >= MAX_NOTES {
            Some(TOO_MANY.into())
        } else if let Some(adding) = adding
            && {
                let all: Vec<_> = self.asking_about.iter().chain([adding]).filter_map(|a| Some((crate::app::prompt_note(&a.uid, self.lib(cx))?, a.part.clone()))).collect();
                self.too_long(&all, self.current_uid(cx).as_deref(), cx)
            }
        {
            Some(TOO_LONG.into())
        } else {
            None
        }
    }

    /// Several bodies and selections that are more than `MAX_CHARS`
    /// together, asked with the note `open`. A body that isn't sent again
    /// doesn't count.
    pub(crate) fn too_long(&self, asked: &[(OpenNote, Option<String>)], open: Option<&str>, cx: &App) -> bool {
        let chat = self.chat.read(cx);
        let sent: Vec<usize> = asked.iter().filter_map(|(n, part)| match (n, part) {
            (OpenNote::Shown { .. }, Some(part)) => Some(part.chars().count()),
            (OpenNote::Shown { slug, markdown, .. }, None) if !chat.has_body(open, slug) => Some(markdown.chars().count()),
            _ => None,
        }).collect();
        sent.len() > 1 && sent.iter().sum::<usize>() > MAX_CHARS
    }

    /// The notes on the chips, as they may be sent now. If one was locked
    /// or deleted since, or a selection has a link to one that was locked,
    /// its chip goes, nothing is sent, and it says which:
    /// he may want another question without it. If they grew too long,
    /// everything stays.
    pub(crate) fn about_now(&mut self, cx: &mut Context<Self>) -> Result<Vec<(OpenNote, Option<String>)>, ()> {
        let (mut notes, mut gone, mut links) = (Vec::new(), Vec::new(), false);
        for (at, about) in self.asking_about.iter().enumerate() {
            let what = match crate::app::prompt_note(&about.uid, self.lib(cx)) {
                Some(note @ OpenNote::Shown { .. }) => match locked_link(self.lib(cx), about) {
                    Some(why) => {
                        links = true;
                        why
                    }
                    None => {
                        notes.push((note, about.part.clone()));
                        continue;
                    }
                },
                Some(OpenNote::Locked) => format!("\u{201C}{}\u{201D} is locked from AI now", self.title_now(about, cx)),
                Some(OpenNote::None) | None => format!("\u{201C}{}\u{201D} was deleted", about.title),
            };
            gone.push((at, what));
        }
        // His own screen only: a locked note's title goes nowhere else.
        let why = match gone.as_slice() {
            [] if self.too_long(&notes, self.current_uid(cx).as_deref(), cx) => TOO_LONG.to_string(),
            [] => return Ok(notes),
            [(_, what)] => {
                let next = match links {
                    _ if notes.is_empty() => "",
                    true => " Press Return to send without that text.",
                    false => " Press Return to send without it.",
                };
                format!("{what}, so nothing was sent.{next}")
            }
            more => {
                let next = if notes.is_empty() { "" } else { " Press Return to send without them." };
                let what = if links { "are locked or deleted now, or have a link to a note that\u{2019}s locked from AI now" } else { "notes are locked or deleted now" };
                format!("{} of these {what}, so nothing was sent.{next}", more.len())
            }
        };
        let mut at = 0..;
        self.asking_about.retain(|_| at.next().is_some_and(|at| gone.iter().all(|(g, _)| *g != at)));
        self.editor.update(cx, |ed, cx| ed.show_notice(why, cx));
        cx.notify();
        Err(())
    }

    /// The title of a chip's note: as it is now, if it was renamed since.
    pub(crate) fn title_now(&self, about: &About, cx: &App) -> String {
        let lib = self.lib(cx);
        lib.id_for_slug(&about.uid).and_then(|id| lib.get(id)).map_or_else(|| about.title.clone(), |d| shown_title(&d.title.text))
    }
}

/// "Ask About This Note", above Quiz Me Out Loud in the same three menus:
/// off for a locked note and while a quiz runs. `close` closes the menu.
pub(crate) fn menu_item(
    ws: &Workspace,
    elem: &'static str,
    id: DocId,
    close: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
    cx: &mut Context<Workspace>,
) -> MenuItem {
    let off = crate::quiz::locked(id) || ws.chat.read(cx).quiz.is_some();
    MenuItem::new(elem, "Ask About This Note").icon("message-circle").disabled(off).on_click(cx.listener(move |ws, _, window, cx| {
        close(ws, window, cx);
        ws.ask_about(id, window, cx);
    }))
}

/// The chips, above the message in the composer's card: as many rows as
/// they need up to `ROWS`, then they scroll.
pub(crate) fn chips(ws: &Workspace, cx: &mut Context<Workspace>) -> Option<AnyElement> {
    // A quiz's answers don't take them: they wait.
    if ws.asking_about.is_empty() || ws.chat.read(cx).quiz.is_some() {
        return None;
    }
    let chips: Vec<_> = ws
        .asking_about
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let title = ws.title_now(a, cx);
            let label = a.part.as_deref().map_or_else(|| title.clone(), |p| part_label(&title, p));
            let lit = ws.about_lit.filter(|l| l.0 == i).map(|l| l.1);
            chip(i, a.part.as_deref().map(|p| crate::ask_quote::Quote::new(title, p)), label, lit, cx)
        })
        .collect();
    let quotes = ws.asking_about.iter().any(|a| a.part.is_some());
    let bar = if quotes { chips.len() > 1 } else { chips.len() as f32 > ROWS };
    Some(
        div()
            .relative()
            .child(
                div()
                    .id("agent-about")
                    .debug_selector(|| "agent-about".into())
                    .max_h(px(if quotes { QUOTES } else { ROWS * CHIP + (ROWS - 1.) * GAP }))
                    .overflow_y_scroll()
                    .track_scroll(&ws.about_scroll)
                    .flex()
                    .flex_wrap()
                    .gap(px(GAP))
                    // The scrollbar's room, so it never covers an ✕.
                    .when(bar, |d| d.pr(px(12.)))
                    .children(chips),
            )
            .child(crate::design::scroll::bar("agent-about-bar", ws.about_scroll.clone()))
            .into_any_element(),
    )
}

/// How long a chip that just came stays lit, fading to its own colour.
const LIT: std::time::Duration = std::time::Duration::from_millis(900);

/// A whole note's chip, or a selection's `quote`. `title`: its name.
fn chip(i: usize, quote: Option<crate::ask_quote::Quote>, title: String, lit: Option<u64>, cx: &mut Context<Workspace>) -> AnyElement {
    let remove = crate::design::button::icon_inline(("agent-about-remove", i), "x", color::muted_foreground(), color::on_ai_chip())
        .debug_selector(move || format!("agent-about-remove-{i}"))
        .aria_label(format!("Remove \u{201C}{title}\u{201D}"))
        .tip_keeping_name("Remove", None)
        .on_click(cx.listener(move |ws, _, _, cx| {
            if i < ws.asking_about.len() {
                ws.asking_about.remove(i);
            }
            cx.notify();
        }));
    let el = div()
        .id(("agent-about-chip", i))
        .debug_selector(move || format!("agent-about-{i}"))
        .aria_label(format!("About \u{201C}{title}\u{201D}"))
        .max_w_full()
        .min_w_0()
        .flex_none()
        .rounded(px(8.))
        .bg(color::on_ai_box())
        .text_size(px(shape::ui_small()))
        .text_color(color::foreground())
        .map(|d| match quote {
            Some(q) => d.w_full().pl(px(8.)).pr(px(4.)).py(px(6.)).child(crate::ask_quote::view(&q, Some(remove.into_any_element()))),
            None => d
                .h(px(CHIP))
                .pl(px(8.))
                .pr(px(4.))
                .flex()
                .items_center()
                .gap(px(4.))
                .child(div().flex_none().child(icon("file-text", 14., color::muted_foreground())))
                .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(title.clone()))
                .child(remove),
        });
    match lit {
        // From the selection's colour back to its own, once per arrival.
        Some(n) => el
            .with_animation(("agent-about-lit", n as usize), Animation::new(LIT).with_easing(crate::design::motion::ease_out), |d, t| {
                d.bg(crate::design::mix(color::selection_strong(), color::on_ai_box(), t))
            })
            .into_any_element(),
        None => el.into_any_element(),
    }
}

#[cfg(test)]
#[path = "ask_about_tests.rs"]
mod tests;
