//! The AI's tools one by one, each with a switch (Settings › AI › More AI settings).
//!
//! The list is the one that's served (`mcp::TOOLS`, and the two web tools
//! Claude Code brings, `WEB`), so a tool added there is on the page too;
//! here are only its words. What's saved is what's switched OFF
//! (`OFF_KEY`): a tool that's new starts on, but for the ones he switches on
//! himself (`OPT_IN`).
//!
//! Off is kept in two places: the tool is in no list an AI is given
//! (`mcp::listed`, `mcp::tool_specs_pub`, Claude Code's `--tools`), and a
//! call to it is refused (`check`) where every call passes, so a chat
//! that was open already, or a yes to an older question, can't use it.

use rusqlite::{Connection, OpenFlags, OptionalExtension};
use std::collections::BTreeSet;

/// The tools switched off: their names, with a comma between.
pub const OFF_KEY: &str = "ai.tools.off";

/// Tools that are off until he switches them on (the owner, 2026-12-23, for
/// past chats). On is saved in `OFF_KEY` too, as the name after a `+`, which
/// a version without the tool keeps like any name it doesn't know.
pub const OPT_IN: [&str; 1] = [crate::past_chats::TOOL];

/// Claude Code's own tools the app gives it, while "Let the assistant
/// search the web" is on (`claude_bin::only_our_tools`).
pub const WEB: [&str; 2] = ["WebSearch", "WebFetch"];

/// The page's groups, in order. The last is for a tool without words here
/// (a test fails for one).
pub const GROUPS: [&str; 6] = [READING, CHANGING, DRAWING, APP, THE_WEB, OTHER];
const READING: &str = "Reading notes";
const CHANGING: &str = "Changing notes";
const DRAWING: &str = "Drawings and pages";
const APP: &str = "The app";
const THE_WEB: &str = "The web";
const OTHER: &str = "Other";

/// A tool as the page shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tool {
    pub name: &'static str,
    pub group: &'static str,
    pub title: &'static str,
    pub about: &'static str,
}

const fn t(name: &'static str, group: &'static str, title: &'static str, about: &'static str) -> Tool {
    Tool { name, group, title, about }
}

/// Each tool's words, in the page's order. A new tool (`mcp::TOOLS`) needs
/// one line here, among its group's: its name, group, title and what it does.
const WORDS: &[Tool] = &[
    t("list_notes", READING, "List notes", "Sees which notes there are and how they\u{2019}re arranged."),
    t("read_note", READING, "Read a note", "Opens a note\u{2019}s title and text."),
    t("search", READING, "Search notes", "Finds words in your notes\u{2019} titles and text."),
    t("view_image", READING, "Look at pictures", "Sees the pictures in a note. Works with Claude Code only."),
    t(crate::practice_history::TOOL, READING, "Check past practice", "Look up past practice results near a note, to bring old struggles back in new problems. Or find what\u{2019}s still open in a note and everything under it."),
    t(crate::attachments::TOOL, READING, "Read files you add", "Fetches what\u{2019}s in a PDF, picture or text file you added to the chat. The switch is for this tool only."),
    t("create_note", CHANGING, "Make a note", "Adds a new note, with or without text."),
    t("append_to_note", CHANGING, "Add to the end of a note", "Puts new text after what\u{2019}s there."),
    t("insert_after_block", CHANGING, "Add inside a note", "Puts new text between two paragraphs."),
    t("replace_block", CHANGING, "Change part of a note", "Rewords or removes one paragraph."),
    t("write_note", CHANGING, "Rewrite a whole note", "Replaces all of a note\u{2019}s text, and keeps its title."),
    t("delete_note", CHANGING, "Delete a note", "Deletes a note, after asking you."),
    t("add_svg", DRAWING, "Draw a picture", "Draws a figure or diagram into a note."),
    t("add_page", DRAWING, "Make an interactive page", "Makes a small page to try something out, linked from a note."),
    t("get_context", APP, "Look at what\u{2019}s open", "Checks which note and tabs are open, and what you\u{2019}ve selected. The AI helper also gets this in short with each message."),
    t(crate::past_chats::TOOL, APP, "Search past chats", "Finds words in your earlier chats with the assistant, and reads more of them. Off until you switch it on. What was said before you last locked a note stays out."),
    t("list_commands", APP, "See the app\u{2019}s commands", "Reads the list of commands it may use."),
    t("run_command", APP, "Use the app\u{2019}s commands", "Opens notes and tabs, renames and moves notes, and keeps score in a spoken quiz. Making notes and writing at your cursor follow their own switches above."),
    t(WEB[0], THE_WEB, "Search the web", "Looks something up on the web. Works with Claude Code only."),
    t(crate::web_finds::FIND, THE_WEB, "Find pictures", "Looks for free pictures on Wikimedia Commons. Works with every AI."),
    t(crate::web_finds::ADD, THE_WEB, "Add pictures from the web", "Puts a picture it found into a note, with its maker and licence under it."),
    t(WEB[1], THE_WEB, "Open web pages", "Reads a page you gave the address of, or one a search found. Works with Claude Code only."),
];

/// The words for `name`; for a tool that has none, its bare name.
fn words(name: &'static str) -> Tool {
    WORDS.iter().copied().find(|w| w.name == name).unwrap_or(t(name, OTHER, name, "A tool the assistant has."))
}

/// Every tool an AI can be given, from the lists they're served from.
fn served() -> impl Iterator<Item = &'static str> {
    crate::mcp::TOOLS.iter().copied().chain(WEB)
}

/// The page's rows: every tool served, by group, in the page's order.
pub fn all() -> Vec<Tool> {
    let place = |w: &Tool| WORDS.iter().position(|x| x.name == w.name).unwrap_or(WORDS.len());
    let mut all: Vec<Tool> = served().map(words).collect();
    all.sort_by_key(place);
    all
}

/// The refusal when the switches can't be read: never "nothing is off".
pub const UNREADABLE: &str = "the AI's tool switches couldn't be read; nothing was done";

fn names(s: &str) -> BTreeSet<String> {
    s.split(',').map(str::trim).filter(|n| !n.is_empty()).map(str::to_string).collect()
}

fn on_name(name: &str) -> String {
    format!("+{name}")
}

/// What's off by `saved`, `OFF_KEY`'s value: with the `OPT_IN` tools that
/// aren't switched on.
fn off_by(saved: Option<&str>) -> BTreeSet<String> {
    let saved = saved.map(names).unwrap_or_default();
    let never_on = OPT_IN.iter().filter(|t| !saved.contains(&on_name(t))).map(|t| t.to_string());
    saved.iter().filter(|n| !n.starts_with('+')).cloned().chain(never_on).collect()
}

/// What's off before anything is switched: the `OPT_IN` tools.
pub fn off_at_first() -> BTreeSet<String> {
    off_by(None)
}

/// The tools switched off in the library in `conn`.
pub fn off_in(conn: &Connection) -> Result<BTreeSet<String>, String> {
    let saved: Option<String> = conn.query_row("SELECT value FROM meta WHERE key = ?", [OFF_KEY], |r| r.get(0)).optional().map_err(|_| UNREADABLE.to_string())?;
    Ok(off_by(saved.as_deref()))
}

/// `OFF_KEY`'s value with `name` switched `on` or off, the others as saved
/// (a name this version doesn't know too).
pub fn changed_in(conn: &Connection, name: &str, on: bool) -> rusqlite::Result<String> {
    let saved: Option<String> = conn.query_row("SELECT value FROM meta WHERE key = ?", [OFF_KEY], |r| r.get(0)).optional()?;
    let mut off = saved.as_deref().map(names).unwrap_or_default();
    if OPT_IN.contains(&name) {
        off.remove(name);
        if on { off.insert(on_name(name)) } else { off.remove(&on_name(name)) };
    } else if on {
        off.remove(name);
    } else {
        off.insert(name.to_string());
    }
    Ok(off.into_iter().collect::<Vec<_>>().join(","))
}

/// The tools switched off now. Only read, nothing made or changed: the
/// tool server (`--mcp-server`) asks too, while the app has the library.
/// No library yet: only the `OPT_IN` ones.
pub fn off() -> Result<BTreeSet<String>, String> {
    // A test without a folder of its own has no switches.
    #[cfg(test)]
    if !crate::persistence::has_test_dir() {
        return Ok(off_at_first());
    }
    let db = crate::persistence::db_path();
    if !db.exists() {
        return Ok(off_at_first());
    }
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    off_in(&Connection::open_with_flags(db, flags).map_err(|_| UNREADABLE.to_string())?)
}

/// `specs` without the tools switched off. All of them when that can't be
/// read: every call is refused then (`check`), and says why.
pub fn offered(specs: Vec<serde_json::Value>) -> Vec<serde_json::Value> {
    let off = off().unwrap_or_else(|_| off_at_first());
    specs.into_iter().filter(|t| t["name"].as_str().is_none_or(|n| !off.contains(n))).collect()
}

/// Claude Code's `--tools` with web search on: the web tools not switched
/// off. None when that can't be read.
pub fn web_offered() -> String {
    off().map(|off| WEB.into_iter().filter(|w| !off.contains(*w)).collect::<Vec<_>>().join(",")).unwrap_or_default()
}

/// Whether a web tool is left, by the switches in `off`.
pub fn any_web(off: &BTreeSet<String>) -> bool {
    WEB.iter().any(|w| !off.contains(*w))
}

/// How every refusal of a tool that's off ends.
const IS_OFF: &str = " is switched off in Settings \u{203A} AI \u{203A} More AI settings; nothing was done. Don't do it another way: tell the user it's switched off.";

/// May the AI use `name`: an error for the AI when it's off, by the
/// switches in `off`.
fn check_with(off: &BTreeSet<String>, name: &str) -> Result<(), String> {
    if !off.contains(name) {
        return Ok(());
    }
    let title = served().find(|n| *n == name).map_or(name, |n| words(n).title);
    Err(format!("\u{201C}{title}\u{201D}{IS_OFF}"))
}

/// May the AI use `name` now?
pub fn check(name: &str) -> Result<(), String> {
    check_with(&off()?, name)
}

/// The tool that does what the app's command `id` does, for the AI's
/// `run_command`: with that tool off, the command is too. `None`: only the
/// command does it (moving around, renaming, moving a note).
pub fn same_as(id: &str) -> Option<&'static str> {
    match id {
        "note.new" => Some("create_note"),
        "edit.insert_at_cursor" | "edit.add_after" => Some("insert_after_block"),
        "edit.replace_selection" => Some("replace_block"),
        _ => None,
    }
}

/// May the AI make this call now? `check`, and for `run_command` the
/// command's own tool too (`same_as`).
pub fn check_call(name: &str, args: &serde_json::Value) -> Result<(), String> {
    let off = off()?;
    check_with(&off, name)?;
    match args["id"].as_str().filter(|_| name == "run_command").and_then(same_as) {
        Some(tool) => check_with(&off, tool),
        None => Ok(()),
    }
}

/// Whether `list_commands` names command `id`: not one `check_call`
/// refuses.
pub fn command_offered(off: &BTreeSet<String>, id: &str) -> bool {
    same_as(id).is_none_or(|t| !off.contains(t))
}

/// `check`, by the library in `conn` (the app closed: `mcp::direct_in`).
pub fn check_in(conn: &Connection, name: &str) -> Result<(), String> {
    check_with(&off_in(conn)?, name)
}

/// The title in a refusal of `check`; `None` for any other error.
pub fn refused(error: &str) -> Option<&str> {
    error.strip_suffix(IS_OFF)
}

/// For a prompt: what's switched off, as the prompt's own words name the
/// tools whatever the switches say. Nothing when all are on. An `OPT_IN`
/// tool isn't named: the prompt doesn't either while it's off.
pub fn prompt_line() -> String {
    let off = off().unwrap_or_default();
    let off: Vec<&str> = served().filter(|n| off.contains(*n) && !OPT_IN.contains(n)).collect();
    if off.is_empty() {
        return String::new();
    }
    format!(
        "# Switched off\n\n\
         The user switched these tools off in Settings: {}. You don't have them, whatever else is said here. \
         Don't get the same done another way: tell the user it's switched off (Settings \u{203A} AI \u{203A} More AI settings).\n\n",
        off.join(", ")
    )
}

#[cfg(test)]
#[path = "ai_tools_tests.rs"]
mod tests;
