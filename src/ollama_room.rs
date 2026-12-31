//! How much Ollama reads at once (its context, `num_ctx`), and making a
//! message fit in it. Left alone, Ollama takes 4,096 tokens on most Macs
//! and drops the start of a longer message without a word: our rules, the
//! tools and the note's beginning (measured 2026-12-30, Ollama 0.20.2).
//!
//! So the app asks for a size, never less than what is set there already,
//! counts on the safe side, and leaves things out itself, saying so: the
//! chat's oldest turns first, then the ends of the longest texts. The
//! rules, the tools and the person's message always go whole.

use crate::ollama::Phase;
use crate::settings::{OllamaRoom, OllamaWish};
use learning_skills_requests::Fetch as _;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

/// Asked for on this Mac with 16 GB of memory or more, and with less (or
/// when Ollama runs on another computer, whose memory isn't known).
const ROOMY: usize = 16_384;
const TIGHT: usize = 8_192;

/// Counted on for a model in Ollama's cloud that doesn't say its size.
const CLOUD: usize = 32_768;

/// One part in this many is kept for the answer.
const ANSWER: usize = 8;

/// How a marked text ends (a file he handed over, text from notes): kept
/// when what's before it is cut.
const ENDS: [&str; 2] = ["\n[file ", "\n</from-notes-"];

/// For the AI, when the chat's oldest turns didn't go.
pub(crate) const EARLIER: &str = "(The start of this chat is left out: it didn't fit.)\n\n";

/// What each message costs beside its text.
const MESSAGE: usize = 8;

/// Where the note begins in the system message (`app::compose_ollama_prompt`).
pub(crate) const NOTE: &str = "=== Current note ===";

/// What a text that was cut ends with, for the AI.
const CUT: &str = "\n[The rest is left out here: it didn't fit. You have only the first part, so say that to the user, and don't rewrite this as a whole.]";

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Room {
    /// Sent as `num_ctx`; `None`: Ollama's cloud sets its own.
    pub ask: Option<usize>,
    /// What it reads at once, its answer included.
    pub tokens: usize,
    /// The model could read more with a larger "Room for long notes".
    pub more: bool,
    /// Sent as `think`; `None`: the model can't switch it.
    pub think: Option<bool>,
}

/// Whether a model thinks before it answers, from `/api/show`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Thinks {
    No,
    /// It can be switched off.
    Switch,
    Always,
}

/// Asked to think, Ollama refuses a model that can't (400), so `think` is
/// sent only where it says that the model can. Newer ones say how as well
/// (`thinking.values`: `false`, `true`, or levels such as "low"); of older
/// ones only gpt-oss is known not to stop
/// (https://docs.ollama.com/capabilities/thinking, read 2026-12-30).
pub(crate) fn thinks(show: &Value) -> Thinks {
    let can = show["capabilities"].as_array().is_some_and(|c| c.iter().any(|c| c == "thinking"));
    let values = show["thinking"]["values"].as_array().filter(|v| !v.is_empty());
    match values {
        _ if !can => Thinks::No,
        Some(v) if v.iter().all(|v| v == false) => Thinks::No,
        Some(v) if v.iter().any(|v| v == false) => Thinks::Switch,
        Some(_) => Thinks::Always,
        None if show["details"]["family"].as_str().is_some_and(|f| f.replace('-', "").starts_with("gptoss")) => Thinks::Always,
        None => Thinks::Switch,
    }
}

/// What's sent as `think`: as `wanted` ("Think before answering"). Tried
/// 2026-12-30 with qwen3:8b: without it a question's answer began after
/// 0.5 s and not 8, but of 20 times it was asked to change a sentence or to
/// break a note into pieces, it did none, and said of 9 changes that it had
/// made them. One that always thinks has no switch, and does it as it's set.
fn think(t: Thinks, wanted: bool) -> Option<bool> {
    (t == Thinks::Switch).then_some(wanted)
}

/// `room` is more than a Mac with this much memory (0: not known) does
/// well beside its other apps, with a model of 5 GB such as qwen3:8b. The
/// room itself takes about 1, 2.5 and 5 GB there (reckoned from its size,
/// not measured).
pub(crate) fn heavy(room: OllamaRoom, memory: u64) -> bool {
    let needs = match room {
        OllamaRoom::Automatic | OllamaRoom::Small => 0,
        OllamaRoom::Medium => 16,
        OllamaRoom::Large => 32,
    };
    memory > 0 && memory < needs << 30
}

/// What Settings says of a model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Knows {
    pub thinks: Thinks,
    /// The most it reads at once, in tokens.
    pub most: Option<usize>,
}

/// `model`, as Ollama at `host` describes it; `None`: it isn't there.
/// Blocking, a few seconds at most.
pub(crate) fn about(host: &str, model: &str) -> Option<Knows> {
    let show = shown(&quick(), host, model);
    (!show.is_null()).then(|| Knows { thinks: thinks(&show), most: of_model(&show).1 })
}

/// For the short questions.
fn quick() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(2)).timeout(Duration::from_secs(5)).build()
}

/// `/api/show`; null: no answer.
fn shown(quick: &ureq::Agent, host: &str, model: &str) -> Value {
    let show: Value = quick.post(&format!("{host}/api/show")).fetch_json(json!({ "model": model })).ok().and_then(|r| r.into_json().ok()).unwrap_or(Value::Null);
    if !show.is_null() {
        crate::ollama_where::said(host, &[crate::settings::OllamaModel { name: model.into(), cloud: in_cloud(&show) }]);
    }
    show
}

/// It runs on Ollama's servers.
fn in_cloud(show: &Value) -> bool {
    show["remote_host"].as_str().is_some_and(|h| !h.trim().is_empty())
}

/// This Mac's memory, in bytes.
pub(crate) fn memory() -> u64 {
    let (mut v, mut len) = (0u64, std::mem::size_of::<u64>());
    // SAFETY: the name is a C string, `v` and `len` are ours and of the
    // size said; nothing is written to the system.
    let ok = unsafe { libc::sysctlbyname(c"hw.memsize".as_ptr(), (&raw mut v).cast(), &raw mut len, std::ptr::null_mut(), 0) };
    if ok == 0 { v } else { 0 }
}

/// What's asked for, by the memory there is; 0: not known.
pub(crate) fn wanted(memory: u64) -> usize {
    if memory >= 16 << 30 { ROOMY } else { TIGHT }
}

/// Ollama at `host` runs on this Mac.
fn here(host: &str) -> bool {
    let h = host.split_once("://").map_or(host, |(_, h)| h);
    ["localhost", "127.", "[::1]"].iter().any(|l| h.starts_with(l))
}

/// The model's own `num_ctx` and the most it can read, from `/api/show`.
fn of_model(show: &Value) -> (Option<usize>, Option<usize>) {
    let own = show["parameters"].as_str().and_then(|p| p.lines().find_map(|l| l.trim().strip_prefix("num_ctx")?.trim().trim_matches('"').parse().ok()));
    let most = show["model_info"].as_object().and_then(|m| m.iter().find(|(k, _)| k.ends_with(".context_length"))?.1.as_u64());
    (own, most.map(|n| n as usize).filter(|&n| n > 0))
}

/// The size `model` is loaded with now, from `/api/ps`; `None`: it isn't.
pub(crate) fn loaded(ps: &Value, model: &str) -> Option<usize> {
    let latest = format!("{model}:latest");
    let is = |v: &Value| v == model || *v == latest;
    ps["models"].as_array()?.iter().find(|m| is(&m["name"]) || is(&m["model"])).map(|m| m["context_length"].as_u64().unwrap_or(0) as usize)
}

/// What Ollama takes by itself for a host's model, looked up once while
/// the app runs.
static ITS_OWN: Mutex<Option<HashMap<(String, String), usize>>> = Mutex::new(None);

/// The room for a turn: the largest of what's wanted, what the model has
/// set, and what Ollama takes by itself (its app's setting, or
/// `OLLAMA_CONTEXT_LENGTH`), up to the model's most. Ollama only says the
/// last once the model is loaded, so the first turn loads it as Ollama
/// would. Blocking; `over`: the turn was stopped.
pub(crate) fn find(host: &str, model: &str, wanted: usize, wish: OllamaWish, over: &dyn Fn() -> bool, tell: &dyn Fn(Phase)) -> Room {
    let quick = quick();
    let show = shown(&quick, host, model);
    let (own, most) = of_model(&show);
    let think = think(thinks(&show), wish.think);
    if in_cloud(&show) {
        return Room { ask: None, tokens: most.unwrap_or(CLOUD), more: false, think };
    }
    let more = |n: usize| OllamaRoom::Large.tokens().is_some_and(|l| n < l) && most.is_none_or(|m| n < m);
    // Chosen in Settings: that size, also when Ollama would take more.
    if let Some(n) = wish.room.tokens() {
        let n = n.min(most.unwrap_or(n));
        return Room { ask: Some(n), tokens: n, more: more(n), think };
    }
    let ps = || -> Option<usize> { loaded(&quick.get(&format!("{host}/api/ps")).fetch().ok()?.into_json::<Value>().ok()?, model) };
    let key = (host.to_string(), model.to_string());
    let known = ITS_OWN.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(&key).copied());
    let its = match ps() {
        Some(n) => n.max(known.unwrap_or(0)),
        // Nothing to look for: the model isn't there, or no Ollama.
        None if show.is_null() => 0,
        None if known.is_some() => known.unwrap_or(0),
        None if over() => 0,
        None => {
            load(host, model, None, over, tell);
            let n = ps().unwrap_or(0);
            if n > 0 {
                ITS_OWN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().insert(key, n);
            }
            n
        }
    };
    let n = wanted.max(own.unwrap_or(0)).max(its).min(most.unwrap_or(usize::MAX));
    Room { ask: Some(n), tokens: n, more: more(n), think }
}

/// The model into memory, with `size` or what Ollama takes. What goes
/// wrong is said by the question that follows.
fn load(host: &str, model: &str, size: Option<usize>, over: &dyn Fn() -> bool, tell: &dyn Fn(Phase)) {
    tell(Phase::Loading);
    // No messages: Ollama only loads it.
    let mut body = json!({ "model": model, "messages": [], "stream": false });
    if let Some(n) = size {
        body["options"] = json!({ "num_ctx": n });
    }
    let _ = crate::ollama_stream::post(host, model, &body, over, Default::default(), &mut |_| ());
}

/// Loads the model with `room` when it isn't there with that size, which
/// the question would do itself, but then nobody could say which of the
/// two takes so long.
fn ready(host: &str, model: &str, room: Room, over: &dyn Fn() -> bool, tell: &dyn Fn(Phase)) {
    let Some(n) = room.ask.filter(|_| !over()) else { return };
    let Ok(ps) = quick().get(&format!("{host}/api/ps")).fetch() else { return };
    let now = ps.into_json::<Value>().ok().and_then(|v| loaded(&v, model));
    // 0: it doesn't say with which size.
    if now != Some(n) && now != Some(0) {
        load(host, model, Some(n), over, tell);
    }
}

/// Something didn't fit, and he may give Ollama more now: its own size is
/// looked at again the next time it has to load the model.
pub(crate) fn look_again(host: &str, model: &str) {
    if let Some(m) = ITS_OWN.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        m.remove(&(host.to_string(), model.to_string()));
    }
}

/// `find`, for this Mac.
// Tests fake the turn (`Chat::fake_ollama`): never called there.
#[cfg_attr(test, allow(dead_code))]
pub(crate) fn for_turn(host: &str, model: &str, wish: OllamaWish, over: &dyn Fn() -> bool, tell: &dyn Fn(Phase)) -> Room {
    let room = find(host, model, if here(host) { wanted(memory()) } else { TIGHT }, wish, over, tell);
    ready(host, model, room, over, tell);
    room
}

/// A character's weight, in sixths of a token, on the safe side: digits
/// are often a token each, capitals (codes, keys) take more than words do,
/// other scripts up to more than one a letter.
fn weight(c: char) -> usize {
    match c {
        '0'..='9' => 6,
        'A'..='Z' => 4,
        c if c.is_ascii_alphabetic() || c.is_ascii_whitespace() => 2,
        c if c.is_ascii() => 3,
        c => 3 * c.len_utf8(),
    }
}

/// Tokens in someone's text, at most (roughly).
pub(crate) fn tokens(s: &str) -> usize {
    s.chars().map(weight).sum::<usize>().div_ceil(6)
}

/// Tokens in our own English and the tools' JSON, which are known to take
/// fewer: about one for four characters.
pub(crate) fn ours(s: &str) -> usize {
    (s.len() * 2).div_ceil(7)
}

fn text(m: &Value) -> &str {
    m["content"].as_str().unwrap_or_default()
}

fn cost(m: &Value) -> usize {
    MESSAGE + tokens(text(m)) + tokens(m["thinking"].as_str().unwrap_or_default()) + if m["tool_calls"].is_null() { 0 } else { tokens(&m["tool_calls"].to_string()) }
}

/// The start of `s` in at most `cap` tokens with `CUT` after it, ended at
/// a line (or a word) where there is one; its end mark stays (`ENDS`).
fn cut(s: &str, cap: usize) -> String {
    let all = s;
    let (s, mark) = s.split_at(ENDS.iter().filter_map(|e| s.rfind(e)).max().filter(|&i| s.len() - i < 600).unwrap_or(s.len()));
    let mut left = cap.saturating_sub(tokens(CUT) + tokens(mark)) * 6;
    let end = s.char_indices().find(|&(_, c)| {
        let w = weight(c);
        let full = w > left;
        left = left.saturating_sub(w);
        full
    });
    let Some((end, _)) = end else { return all.to_string() };
    let part = &s[..end];
    let at = part.rfind('\n').filter(|&i| i > end / 2).or_else(|| part.rfind(' ').filter(|&i| i > end / 2)).unwrap_or(end);
    format!("{}{mark}{CUT}", &part[..at])
}

/// What a request had to leave out.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Left {
    pub note: bool,
    pub looked_up: bool,
    pub turns: bool,
    /// What the tools answered was in those turns.
    pub answers: bool,
    /// Ollama read no more than its size, for all our counting.
    pub by_ollama: bool,
}

impl Left {
    pub(crate) fn or(self, o: Left) -> Left {
        Left { note: self.note || o.note, looked_up: self.looked_up || o.looked_up, turns: self.turns || o.turns, answers: self.answers || o.answers, by_ollama: self.by_ollama || o.by_ollama }
    }

    /// Part of a text didn't go: a whole note can't be written from it.
    pub(crate) fn of_a_text(self) -> bool {
        self.note || self.looked_up || self.by_ollama
    }

    /// Said under the answer; `None`: everything went.
    pub(crate) fn words(self, room: Room) -> Option<String> {
        let what = [
            (self.note, "the end of the open note"),
            (self.looked_up, "the end of what the assistant looked up"),
            (self.turns, "the start of this chat"),
            (self.by_ollama, "perhaps the start of what was sent"),
        ];
        let what: Vec<&str> = what.iter().filter(|(l, _)| *l).map(|(_, w)| *w).collect();
        let (last, rest) = what.split_last()?;
        let what = if rest.is_empty() { last.to_string() } else { format!("{} and {last}", rest.join(", ")) };
        let more = if room.more { "\u{201C}Room for long notes\u{201D} in Settings \u{2192} AI \u{2192} More AI settings gives it more." } else { "Another model may read more at once." };
        Some(format!("This was too long for the model to read at once. Left out: {what}. {more}"))
    }
}

/// `history` as it's sent, with `tools`, in `room` tokens, and what was
/// left out of it. The error: what must go doesn't fit by itself; so many
/// tokens are there for his message.
pub(crate) fn fit(history: &[Value], tools: &[Value], room: usize) -> Result<(Vec<Value>, Left), usize> {
    let budget = room - room / ANSWER;
    let mut sent = history.to_vec();
    let mut left = Left::default();
    let is = |m: &Value, role: &str| m["role"] == role;
    // The rules, and the note after them.
    let system = sent.first().is_some_and(|m| is(m, "system"));
    let (rules, note) = match system.then(|| text(&sent[0]).to_string()) {
        Some(s) => {
            let at = s.find(NOTE).unwrap_or(s.len());
            (s[..at].to_string(), s[at..].to_string())
        }
        None => Default::default(),
    };
    let tools: usize = tools.iter().map(|t| ours(&t.to_string())).sum();
    let first = usize::from(system);
    let question = sent.iter().rposition(|m| is(m, "user")).unwrap_or(first);
    // What it thought for earlier answers doesn't go again: a model such as
    // qwen3 would read it all each time. In this turn it goes on from it.
    for m in &mut sent[first..question] {
        if let Some(m) = m.as_object_mut() {
            m.remove("thinking");
        }
    }
    // What goes whole: the rules, the tools, his message, and in this turn
    // the AI's own words and calls.
    let whole = tools + ours(&rules) + MESSAGE + sent[question..].iter().map(|m| if is(m, "tool") { MESSAGE } else { cost(m) }).sum::<usize>();
    // What can be cut: the note, and what the tools answered.
    let mut long: Vec<(Option<usize>, usize)> = vec![(None, tokens(&note))];
    long.extend(sent.iter().enumerate().skip(question).filter(|(_, m)| is(m, "tool")).map(|(i, m)| (Some(i), tokens(text(m)))));
    let least: usize = long.iter().map(|(_, n)| (*n).min(tokens(CUT))).sum();
    let Some(free) = budget.checked_sub(whole).filter(|&f| f >= least) else {
        return Err(budget.saturating_sub(tools + ours(&rules) + 2 * MESSAGE + least));
    };
    let texts: usize = long.iter().map(|(_, n)| n).sum();
    // The oldest turns go first, each to the next of his messages.
    let mut from = first;
    let mut earlier: usize = sent[first..question].iter().map(cost).sum();
    while from < question && earlier + texts > free {
        loop {
            earlier -= cost(&sent[from]);
            left.answers |= is(&sent[from], "tool");
            from += 1;
            if from >= question || is(&sent[from], "user") {
                break;
            }
        }
        left.turns = true;
    }
    if texts > free {
        // The longest are cut to one length, the shorter go whole.
        let mut by_size: Vec<usize> = long.iter().map(|(_, n)| *n).collect();
        by_size.sort_unstable();
        let (mut rest, mut cap) = (free, 0);
        for (i, n) in by_size.iter().enumerate() {
            cap = rest / (by_size.len() - i);
            if *n > cap {
                break;
            }
            rest -= n;
        }
        for (i, n) in long {
            if n <= cap {
                continue;
            }
            match i {
                None => {
                    sent[0]["content"] = json!(format!("{rules}{}", cut(&note, cap)));
                    left.note = true;
                }
                Some(i) => {
                    sent[i]["content"] = json!(cut(text(&sent[i]), cap));
                    left.looked_up = true;
                }
            }
        }
    }
    if left.turns && system {
        let s = text(&sent[0]);
        let at = s.find(NOTE).unwrap_or(s.len());
        sent[0]["content"] = json!(format!("{}{EARLIER}{}", &s[..at], &s[at..]));
    }
    sent.drain(first..from);
    Ok((sent, left))
}

#[cfg(test)]
#[path = "ollama_room_tests.rs"]
pub(crate) mod tests;
