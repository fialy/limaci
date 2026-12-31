//! Which web pages the assistant may open (docs/design/ai-web-tools.md
//! §3). A page's address can carry what's in his notes to any site, so
//! the model never makes one up: only an address he typed in this chat, or
//! one a web search in this chat found, exactly as it was. Claude Code asks
//! for each page (`TOOL`, its `--permission-prompt-tool`); the app answers
//! here. The prompt never decides it.

use crate::agent_panel::Line;
use crate::chat::Chat;
use serde_json::{Value, json};
use std::collections::HashSet;
use url::{Host, Url};

/// "Let the assistant search the web" (Settings, AI): "1" is on.
pub const KEY: &str = "ai.web";
/// "Ask before each web search" (Settings, AI): on unless "0".
pub const ASK_KEY: &str = "ai.web.ask";
/// The tool that answers Claude Code's permission question. Claude never
/// sees it; it's only listed while the setting is on.
pub const TOOL: &str = "approve";

/// The chat's line when a switch in Settings stops what runs.
pub const TURNED_OFF: &str = "Stopped: web search was turned off.";
pub const TOOL_TURNED_OFF: &str = "Stopped: one of the web tools was switched off. It counts from your next message.";
pub const TURNED_ASK: &str = "Stopped: \u{201C}Ask before each web search\u{201D} was turned on. It counts from your next message.";

const NOT_GIVEN: &str = "That address wasn't given by the user in this chat, or found by a web search in it, so it isn't opened. Use an address exactly as a search result has it, search for the page, or ask the user for its address.";
const NOT_NOW: &str = "The web can't be used now.";
pub const WENT_AROUND: &str = "Stopped: the assistant opened a web page the app hadn't allowed. Turn off web search in Settings \u{203A} AI, then use Send Feedback\u{2026} in the Help menu so it can be fixed.";

/// On, with at least one of its two tools left on (`ai_tools`).
pub fn on() -> bool {
    crate::persistence::read_meta(KEY).as_deref() == Some("1") && crate::ai_tools::off().is_ok_and(|off| crate::ai_tools::any_web(&off))
}

/// What a Claude that's started now may do on the web.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Web {
    #[default]
    Off,
    On,
    /// He's asked before each search.
    Ask,
}

impl Web {
    pub fn now() -> Web {
        match (on(), crate::persistence::read_meta(ASK_KEY).as_deref() != Some("0")) {
            (false, _) => Web::Off,
            (true, false) => Web::On,
            (true, true) => Web::Ask,
        }
    }

    pub fn is_on(self) -> bool {
        self != Web::Off
    }
}

/// The longest search he's asked about, in characters: he has to be able
/// to read it all.
const SEARCH_MAX: usize = 400;
const TOO_LONG: &str = "That search is too long for the user to check, so it wasn't made. Search with a few words.";
const NO_SEARCH: &str = "The user said no to this search. Go on without it; don't ask for it again in other words.";
const NO_ANSWER: &str = "The user didn't answer, so the search wasn't made. Go on without it.";

/// A search's text as he's asked about it, and as it's then sent: on one
/// line, without characters that can't be seen.
pub(crate) fn visible(q: &str) -> String {
    let hidden = |c: char| {
        matches!(c, '\u{AD}' | '\u{34F}' | '\u{61C}' | '\u{115F}' | '\u{1160}' | '\u{17B4}' | '\u{17B5}' | '\u{180B}'..='\u{180F}'
            | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{2800}' | '\u{3164}' | '\u{FE00}'..='\u{FE0F}'
            | '\u{FEFF}' | '\u{FFA0}' | '\u{FFF0}'..='\u{FFFB}' | '\u{E0000}'..='\u{E0FFF}')
    };
    let plain: String = q.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|&c| !c.is_control() && !hidden(c)).collect();
    plain.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The answer to a search that isn't made (`ai_ask::settle`).
pub fn no_search(a: crate::ai_ask::Answer) -> Vec<Value> {
    text(no(match a {
        crate::ai_ask::Answer::Keep => NO_SEARCH,
        crate::ai_ask::Answer::TimedOut => NO_ANSWER,
        _ => NOT_NOW,
    }))
}

/// What the app says to Claude Code's question: an answer, or a question
/// to him first.
pub enum Verdict {
    Say(Vec<Value>),
    /// The words on the card, and the call to make on a yes.
    Ask(String, Value),
}

fn text(v: Value) -> Vec<Value> {
    vec![json!({ "type": "text", "text": v.to_string() })]
}

/// `on`, for the second process Claude Code starts (`--mcp-server`), which
/// may not write to the library while the app has it: the one value read,
/// nothing made or changed. Off if that can't be done.
pub fn on_in_file() -> bool {
    use rusqlite::{Connection, OpenFlags};
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    Connection::open_with_flags(crate::persistence::db_path(), flags)
        .and_then(|c| c.query_row("SELECT value FROM meta WHERE key = ?", [KEY], |r| r.get::<_, String>(0)))
        .is_ok_and(|v| v == "1")
        && crate::ai_tools::off().is_ok_and(|off| crate::ai_tools::any_web(&off))
}

/// An address as it's compared: the host in lower case, without a default
/// port or a `#…`; everything else exactly as it is. `None`: never opened,
/// whoever gave it (not a web address, a user name in it, an IP address,
/// or a name on this Mac or this network).
pub fn address(s: &str) -> Option<String> {
    if s.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let mut u = Url::parse(s).ok()?;
    let web = matches!(u.scheme(), "http" | "https") && u.username().is_empty() && u.password().is_none();
    let Some(Host::Domain(host)) = u.host() else { return None };
    let public = host.contains('.') && !host.ends_with('.') && ![".local", ".localhost", ".internal"].iter().any(|e| host.ends_with(e));
    if !web || !public {
        return None;
    }
    u.set_fragment(None);
    Some(u.into())
}

/// The site of a page, for its step: "example.com". None for an address
/// that's never opened.
pub fn site(url: &str) -> Option<String> {
    address(url).and_then(|a| Url::parse(&a).ok()?.host_str().map(str::to_string))
}

/// The endings a name may have to count without `https://` ("python.org",
/// but not "main.rs").
const ENDINGS: [&str; 14] = ["org", "com", "net", "edu", "gov", "eu", "nl", "be", "de", "fr", "uk", "io", "dev", "ai"];

/// What can follow an address in a sentence.
const AFTER: [char; 15] = ['.', ',', ';', ':', '!', '?', ')', ']', '}', '\'', '*', '_', '\u{201D}', '\u{2019}', '\u{BB}'];

/// Where an address in a text ends.
fn is_edge(c: char) -> bool {
    c.is_whitespace() || matches!(c, '<' | '>' | '"' | '`' | '\u{201C}' | '\u{201D}')
}

/// A word of his that starts with a site's name: that address, as `https`.
/// Not an email address, or a name further on in the word.
fn bare(word: &str) -> Option<String> {
    let word = word.trim_start_matches(['(', '[', '{', '\'', '*', '_', '\u{2018}', '\u{AB}']);
    let end = word.find(|c: char| !(c.is_alphanumeric() || c == '-' || c == '.')).unwrap_or(word.len());
    let name = word[..end].trim_end_matches('.');
    let rest = &word[name.len()..];
    let (site, ending) = name.rsplit_once('.')?;
    if site.split('.').any(str::is_empty) || !ENDINGS.contains(&ending.to_ascii_lowercase().as_str()) {
        return None;
    }
    let port = rest.strip_prefix(':').is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()));
    let goes_on = port || rest.starts_with(['/', '?', '#']);
    (goes_on || rest.trim_end_matches(AFTER).is_empty()).then(|| format!("https://{}", if goes_on { word } else { name }))
}

/// The addresses in what he typed. One at the end of a sentence or in
/// brackets counts with and without what follows it.
fn typed_in(text: &str) -> Vec<String> {
    typed_as(text, address)
}

/// The same, each as `read` has it.
fn typed_as(text: &str, read: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let lower = text.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut both = |whole: &str| out.extend([whole, whole.trim_end_matches(AFTER)].into_iter().filter_map(&read));
    for (at, _) in lower.match_indices("http") {
        let rest = &text[at..];
        if !lower[at..].starts_with("http://") && !lower[at..].starts_with("https://") {
            continue;
        }
        both(&rest[..rest.find(is_edge).unwrap_or(rest.len())]);
    }
    text.split(is_edge).filter_map(bare).for_each(|a| both(&a));
    out
}

/// What a finished call says about the web, from its line in Claude's
/// stream (`tool_use_result`).
#[derive(Debug, Clone, PartialEq)]
pub enum Seen {
    /// A web search found these.
    Found(Vec<String>),
    /// A page was opened.
    Opened(String),
}

fn seen(line: &Value) -> Option<Seen> {
    if line["type"] != "user" {
        return None;
    }
    let r = line.get("tool_use_result")?.as_object()?;
    if let (Some(url), true) = (r.get("url").and_then(Value::as_str), r.contains_key("code")) {
        return Some(Seen::Opened(url.into()));
    }
    // A subagent's search isn't this chat's (there is none, with only our
    // tools): its pages stay closed.
    if !line["parent_tool_use_id"].is_null() || !r.get("query").is_some_and(Value::is_string) {
        return None;
    }
    let found = r.get("results")?.as_array()?.iter().filter_map(|x| x["content"].as_array()).flatten();
    Some(Seen::Found(found.filter_map(|x| x["url"].as_str().and_then(address)).collect()))
}

/// A finished call's line in Claude's stream: which call, how it went, and
/// what it says about the web. Calls overlap, so it's told by its id.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Answer {
    /// The call's `tool_use_id`.
    pub id: String,
    /// Not refused, failed, or a page that moved elsewhere (not followed).
    pub ok: bool,
    pub seen: Option<Seen>,
}

/// `None`: another line, or a call that went well and wasn't to the web.
pub fn answer(line: &Value) -> Option<Answer> {
    if line["type"] != "user" {
        return None;
    }
    let result = line["message"]["content"].as_array().and_then(|c| c.iter().find(|x| x["type"] == "tool_result"));
    let id = result.and_then(|r| r["tool_use_id"].as_str()).unwrap_or_default().to_string();
    let failed = result.is_some_and(|r| r["is_error"] == true);
    let seen = seen(line);
    let moved = matches!(seen, Some(Seen::Opened(_))) && !line["tool_use_result"]["code"].as_u64().is_some_and(|c| (200..300).contains(&c));
    (seen.is_some() || failed).then_some(Answer { id, ok: !failed && !moved, seen })
}

/// The addresses a web search found, or that he typed in a chat, since the
/// app started: in memory only, and only for `given`. `Chat::web_found` is
/// what the AI itself may open.
static GIVEN: std::sync::LazyLock<std::sync::Mutex<HashSet<String>>> = std::sync::LazyLock::new(Default::default);
const GIVEN_MOST: usize = 20_000;

/// Links he was asked about (`editor::link_ask`): one of them copied into a
/// message of his doesn't count as his own.
static DOUBTED: std::sync::LazyLock<std::sync::Mutex<HashSet<String>>> = std::sync::LazyLock::new(Default::default);

fn doubted(url: &str) -> bool {
    let all = DOUBTED.lock().unwrap_or_else(|e| e.into_inner());
    all.contains(url) || address(url).is_some_and(|a| all.contains(&a))
}

/// He's asked about `url`. What he typed stays his, and an address the AI
/// was given stays given: only this `#…` of it doesn't.
pub(crate) fn doubt(url: &str) {
    if typed_whole(url) {
        return;
    }
    let page = address(url).filter(|_| !given(url));
    let whole = page.is_some() || address(url).as_deref() != Some(url);
    DOUBTED.lock().unwrap_or_else(|e| e.into_inner()).extend(page.into_iter().chain(whole.then(|| url.to_string())));
}

fn give(urls: impl IntoIterator<Item = String>) {
    let mut all = GIVEN.lock().unwrap_or_else(|e| e.into_inner());
    if all.len() > GIVEN_MOST {
        all.clear();
    }
    all.extend(urls);
}

/// The addresses in a message of his, as he typed them.
pub(crate) fn typed(line: &str) {
    if let Some(t) = his(line) {
        give(typed_in(t));
        // And whole, whatever they go to: for `typed_whole`.
        give(typed_as(t, |s| Url::parse(s).ok().map(String::from)));
    }
}

/// He typed `url` himself, every sign of it.
pub(crate) fn typed_whole(url: &str) -> bool {
    !doubted(url) && Url::parse(url).is_ok_and(|u| GIVEN.lock().unwrap_or_else(|e| e.into_inner()).contains(u.as_str()))
}

/// Addresses the app itself got from Wikimedia Commons (`web_finds`).
pub(crate) fn looked_up<'a>(urls: impl IntoIterator<Item = &'a str>) {
    give(urls.into_iter().filter_map(address));
}

/// The AI didn't make `url` up: it's exactly one that a search found or
/// that he typed (`GIVEN`), but for its `#…`. The AI may open those without
/// asking him, so his own click on one tells a website nothing the AI
/// couldn't have told it.
pub(crate) fn given(url: &str) -> bool {
    !doubted(url) && address(url).is_some_and(|a| GIVEN.lock().unwrap_or_else(|e| e.into_inner()).contains(&a))
}

/// What he typed of a user line. A quiz's first line holds the note's
/// title, and so does a message about a note (`ask_about`): not his typing
/// (the assistant can make and rename notes).
fn his(line: &str) -> Option<&str> {
    (!line.starts_with(crate::quiz::SHOWN)).then(|| learning_skills_store::chat::own_words(line))
}

/// `address(url)`, if he gave it or a search found it.
fn allowed(url: &str, typed: &[Line], found: &HashSet<String>) -> Option<String> {
    let a = address(url)?;
    let typed = typed.iter().filter_map(|l| match l {
        Line::User(t) => his(t),
        _ => None,
    });
    (found.contains(&a) || typed.flat_map(typed_in).any(|t| t == a)).then_some(a)
}

/// The answer Claude Code reads.
fn no(why: &str) -> Value {
    json!({ "behavior": "deny", "message": why })
}

/// The reply of `TOOL`, whatever happened on the way: an error is a no.
pub fn reply(res: Result<Vec<Value>, String>) -> Vec<Value> {
    match res {
        Ok(parts) => parts,
        Err(e) => text(no(&e)),
    }
}

impl Chat {
    /// May Claude make this call? It's only asked: nothing is kept, so a
    /// yes never holds for a later call.
    pub(crate) fn may_call(&self, args: &Value) -> Verdict {
        let input = &args["input"];
        let answer = if !self.may_use_web() {
            no(NOT_NOW)
        } else if let Some(Err(off)) = args["tool_name"].as_str().map(crate::ai_tools::check) {
            no(&off)
        } else if args["tool_name"] == "WebSearch" {
            let q = visible(input["query"].as_str().unwrap_or_default());
            if q.is_empty() {
                no(NOT_NOW)
            } else if q.chars().count() > SEARCH_MAX {
                no(TOO_LONG)
            } else {
                return Verdict::Ask(format!("Search the web for \u{201C}{q}\u{201D}?"), json!({ "query": q }));
            }
        } else if args["tool_name"] != "WebFetch" {
            no(NOT_NOW)
        } else {
            match input["url"].as_str().and_then(|u| allowed(u, self.since_the_cut(), &self.web_found)) {
                // The address as it was checked, and nothing else he
                // hasn't seen.
                Some(url) => json!({ "behavior": "allow", "updatedInput": { "url": url, "prompt": input["prompt"].as_str().unwrap_or_default() } }),
                None => no(NOT_GIVEN),
            }
        };
        Verdict::Say(text(answer))
    }

    fn may_use_web(&self) -> bool {
        on() && self.agent_streaming && self.provider == crate::app::Provider::Claude
    }

    /// He said yes to the search `call` (`Verdict::Ask`): that text and
    /// nothing else (a list of sites, say, wasn't on the card).
    pub(crate) fn search_allowed(&self, call: &Value) -> Vec<Value> {
        text(match crate::ai_tools::check("WebSearch") {
            Err(off) => no(&off),
            Ok(()) if self.may_use_web() => json!({ "behavior": "allow", "updatedInput": call }),
            Ok(()) => no(NOT_NOW),
        })
    }

    /// What Claude's web tools gave. True: a page was opened that the app
    /// didn't allow (its permission question was got around): stop.
    pub(crate) fn web_seen(&mut self, a: Answer) -> bool {
        if let Some(s) = self.steps.values_mut().find(|s| s.call.as_ref() == Some(&a.id)) {
            s.ended(a.ok);
        }
        match a.seen {
            None => false,
            Some(Seen::Found(urls)) => {
                give(urls.iter().cloned());
                self.web_found.extend(urls);
                false
            }
            Some(Seen::Opened(url)) => {
                let may = |u: &str| allowed(u, self.since_the_cut(), &self.web_found).is_some();
                // Claude Code opens an `http` address as `https`.
                let given = may(&url) || address(&url).and_then(|a| a.strip_prefix("https").map(|rest| may(&format!("http{rest}")))) == Some(true);
                !(self.web_run.is_on() && given)
            }
        }
    }
}

impl crate::app::Workspace {
    /// A web switch was changed in Settings. Claude Code keeps what it was
    /// started with, so a reply or a Live that has more than he allows now
    /// stops. One that would get more has it from the next message (in Live
    /// too: `LiveSession::is_old`). `tool_off`: one of the two web tools was
    /// switched off (`ai_tools`); what runs may have it, so it stops.
    pub(crate) fn web_changed(&mut self, tool_off: bool, cx: &mut gpui::Context<Self>) {
        // The last turn's web, and what each running Live was started with.
        let mut held = vec![self.chat.read(cx).web_run];
        held.extend(self.live_session.as_ref().map(|s| s.web));
        let me = cx.entity_id();
        crate::shared::for_other_windows(cx, me, |ws, _, _| held.extend(ws.live_session.as_ref().map(|s| s.web)));
        let held = [Web::On, Web::Ask].into_iter().find(|w| held.contains(w)).unwrap_or(Web::Off);
        let why = match (held, Web::now()) {
            (Web::On | Web::Ask, _) if tool_off => TOOL_TURNED_OFF,
            (Web::On | Web::Ask, Web::Off) => TURNED_OFF,
            (Web::On, Web::Ask) => TURNED_ASK,
            _ => return,
        };
        let replying = self.chat.read(cx).agent_streaming;
        if !replying && !self.any_live(cx) {
            return;
        }
        self.stop_ai_saying(Line::System(why.into()), cx);
        if !replying {
            self.chat_line(Line::System(why.into()), cx); // Live, between two utterances
        }
    }
}

#[cfg(test)]
#[path = "web_pages_tests.rs"]
mod tests;
