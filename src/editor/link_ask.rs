//! The question before a link the AI wrote goes to the browser. Its
//! author may have read the notes, and an address can carry their words
//! to whoever owns the site: the person sees where it goes, the whole
//! address in readable form, and why it's asked, in plain words. For a
//! link in the AI panel, and one the AI put into a note
//! (`ai_journal::wrote_link`), when it carries text or doesn't show plainly
//! where it goes (`why`). A plain one, and an address the AI was given by a
//! web search or by you (`web_pages::given`), opens like your own links,
//! with nothing in between (owner, 2026-12-31).

use super::Editor;
use gpui::{ClipboardItem, Context, PromptButton, PromptLevel};
use learning_skills_core::{Block, BlockKind, RichText};
use url::{Host, Url};

pub(super) const OPEN: &str = "Open";
pub(super) const COPY: &str = "Copy Address";
pub(super) const DONT: &str = "Don\u{2019}t Open";

/// So many characters of an address are shown; Copy Address has them all.
const SHOWN: usize = 1200;
/// A piece of a path longer than this, and not in words, is asked about.
const LONG_PIECE: usize = 40;

/// A site's name longer than this can carry words of its own.
const LONG_HOST: usize = 50;
/// So can many short pieces of a path.
const LONG_PATH: usize = 120;

/// Characters that show as nothing, or turn the text around them.
fn unseen(c: char) -> bool {
    c.is_control()
        || (c.is_whitespace() && c != ' ')
        || matches!(c, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}' | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e0fff}')
}

/// `s` with `%20` and the like as the characters they stand for. A line
/// break is a space; what couldn't be seen stays written as `%…`.
fn readable(s: &str) -> String {
    let b = s.as_bytes();
    let mut raw = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let byte = (b[i] == b'%').then(|| s.get(i + 1..i + 3)).flatten().filter(|h| h.bytes().all(|c| c.is_ascii_hexdigit())).and_then(|h| u8::from_str_radix(h, 16).ok());
        raw.push(byte.unwrap_or(b[i]));
        i += if byte.is_some() { 3 } else { 1 };
    }
    let percent = |out: &mut String, bytes: &[u8]| bytes.iter().for_each(|b| out.push_str(&format!("%{b:02X}")));
    let mut out = String::new();
    for chunk in raw.utf8_chunks() {
        for c in chunk.valid().chars() {
            match c {
                '\n' | '\r' | '\t' => out.push(' '),
                c if unseen(c) => percent(&mut out, c.encode_utf8(&mut [0; 4]).as_bytes()),
                c => out.push(c),
            }
        }
        percent(&mut out, chunk.invalid());
    }
    out
}

/// All that `url` asks for is which YouTube video it is, and where it
/// starts: no more than the link's own job, so no text to look at.
fn only_a_video(url: &Url) -> bool {
    let Some(video) = learning_skills_video::youtube(url.as_str()) else { return false };
    let time = |v: &str| v.len() <= 9 && v.chars().all(|c| c.is_ascii_digit() || "hms".contains(c));
    let raw = url.query().unwrap_or_default();
    // Nothing between the names that `query_pairs` passes over.
    !raw.contains('%')
        && (raw.is_empty() || raw.split('&').count() == url.query_pairs().count())
        && url.query_pairs().count() <= 2
        && url.query_pairs().all(|(k, v)| match &*k {
            "v" => v == video.id(),
            "t" | "start" => time(&v),
            _ => false,
        })
}

/// `s` of an address holds something the eye misses or can't read: a line
/// break, blanks beside each other or alone, bytes that are no text, or an
/// ordinary letter written as `%…`. The website gets each of those as it's
/// written, so they can spell out anything.
fn odd(s: &str) -> bool {
    let shown = readable(s);
    let codes: Vec<&str> = s.split('%').skip(1).filter_map(|c| c.get(..2)).collect();
    let byte = |c: &str| u8::from_str_radix(c, 16).unwrap_or_default();
    shown.contains('%')
        || shown.contains("  ")
        || (!s.is_empty() && shown.trim().is_empty())
        || codes.iter().any(|c| matches!(byte(c), 9 | 10 | 13) || byte(c).is_ascii_alphanumeric())
        || (codes.iter().any(|c| c.contains(|c: char| c.is_ascii_lowercase())) && codes.iter().any(|c| c.contains(|c: char| c.is_ascii_uppercase())))
}

/// The pieces of `url` that could carry words from the notes and that a
/// person has to look at; none: it opens without a question.
///
/// A name in its path is let through up to `LONG_PIECE`, or longer in
/// ordinary words, and so is a section's name after `#` that isn't a code; `LONG_PATH` is the
/// most for all of them together. Spaces count as nothing special: whoever
/// wants words out of the notes can write `the-key` for `the key`,
/// `/the-key` for `#the-key`, and two short names for a long one, so asking
/// about those would only stop ordinary links. What's after `?` always
/// counts: other sites' forms and forwarding addresses take it.
/// `given`: it's exactly an address the AI was given (`web_pages::given`),
/// so only the `#…`, which isn't compared, is looked at. And whether some
/// of it can't be read (`odd`, `coded`): the words alone don't say it then.
fn carried(url: &Url, given: bool) -> (Vec<String>, bool) {
    let path: Vec<&str> = url.path().split('/').filter(|p| !p.is_empty()).collect();
    let length = |s: &str| readable(s).chars().count();
    let section = url.fragment().unwrap_or_default();
    let (mut out, mut hidden) = (Vec::<String>::new(), false);
    if !given {
        let whole = length(url.path()) > LONG_PATH;
        // Hundreds of `/`, and next to nothing else.
        hidden |= path.iter().any(|p| odd(p)) || (whole && url.path().contains("//"));
        out.extend(path.iter().filter(|p| whole || (length(p) > LONG_PIECE && coded(&readable(p))) || odd(p)).map(|p| readable(p)));
        if !only_a_video(url) {
            // One `?` or `&` with nothing after it says nothing; more could.
            let mut blank = false;
            for (k, v) in url.query().unwrap_or_default().split('&').map(|p| p.split_once('=').unwrap_or((p, ""))) {
                let [k, v] = [k, v].map(|s| s.replace('+', " "));
                hidden |= odd(&k) || odd(&v) || (k.is_empty() && v.is_empty() && std::mem::replace(&mut blank, true));
                let [k, v] = [k, v].map(|s| readable(&s));
                // A usual name says nothing (`q` in `?q=snails`); any other could.
                if !USUAL.contains(&k.as_str()) || v.is_empty() {
                    out.push(k);
                }
                out.push(v);
            }
        }
    }
    let a_name = readable(section).chars().all(|c| c.is_alphanumeric() || " -_.,()'".contains(c));
    let room = given || section.is_empty() || length(url.path()) + 1 + length(section) <= LONG_PATH;
    if !(a_name && room && length(section) <= LONG_PIECE && !odd(section) && !coded(&readable(section))) {
        out.push(readable(section));
        hidden |= odd(section);
    }
    out.retain(|p| !p.is_empty());
    hidden |= out.iter().any(|w| coded(w));
    (out, hidden)
}

/// No words: a run of letters and digits mixed, a very long one, or
/// something that can't be shown.
fn coded(w: &str) -> bool {
    let mixed = |t: &str| t.chars().any(|c| c.is_ascii_digit()) && t.chars().any(char::is_alphabetic);
    w.contains(['%', '\u{fffd}']) || w.split(|c: char| !c.is_alphanumeric()).any(|t| t.chars().count() > 24 || (t.chars().count() >= 12 && mixed(t)))
}

/// Names before a `=` that websites use all the time.
const USUAL: [&str; 14] = ["q", "query", "search", "s", "id", "p", "page", "v", "t", "lang", "hl", "tab", "sort", "list"];

/// Why a link of the AI's is asked about.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Why {
    /// Its words name this site, and it goes to another.
    OtherSite(String),
    /// A name before `@`, which isn't where it goes.
    Before(String),
    /// Signs that can't be seen, or that are read in two ways.
    Signs,
    /// Letters of the site's name that look like others.
    LooksLike,
    LongName,
    /// A number for a site's name.
    Number,
    /// This Mac, or something in the house.
    Home,
    Port(u16),
    /// Words go along, few enough to read here.
    Words(Vec<String>),
    /// Many of them.
    Long,
    /// What goes along can't be read.
    Coded,
    /// An email with something filled in.
    Email,
    /// Who gets it is filled in elsewhere than in the address itself.
    EmailTo,
    /// An address that's long, or not in the usual signs.
    EmailOdd,
    Phone,
}

/// What's asked about before the AI's link `address` opens; nothing: it
/// opens at once. `given`: `carried`.
pub(super) fn why(address: &str, given: bool) -> Vec<Why> {
    let address = address.trim();
    let signs = address.contains('\\') || address.chars().any(unseen);
    let Ok(url) = Url::parse(address) else { return vec![Why::Signs] };
    match url.scheme() {
        "http" | "https" => {}
        "mailto" => {
            let to = readable(url.path());
            let mut out = Vec::new();
            let names: Vec<String> = url.query_pairs().map(|(k, _)| k.to_lowercase()).collect();
            let people = |k: &String| matches!(k.as_str(), "to" | "cc" | "bcc");
            if names.iter().any(people) || to.contains(',') {
                out.push(Why::EmailTo);
            }
            if url.fragment().is_some() || (url.query().is_some() && !(!names.is_empty() && names.iter().all(people))) {
                out.push(Why::Email);
            }
            let usual = to.split('@').count() == 2 && to.chars().all(|c| c.is_alphanumeric() || "@.-_+',".contains(c));
            if signs || !usual || odd(url.path()) || to.chars().count() > LONG_HOST {
                out.push(Why::EmailOdd);
            }
            return out;
        }
        "tel" => return vec![Why::Phone],
        _ => return vec![Why::Signs],
    }
    let mut out = Vec::new();
    if signs {
        out.push(Why::Signs);
    }
    if !url.username().is_empty() || url.password().is_some() {
        out.push(Why::Before(readable(url.username())));
    }
    let bare = |h: &str| h.trim_end_matches('.').to_string();
    match url.host() {
        Some(Host::Domain(h)) => {
            let h = bare(h);
            if h.rsplit_once('.').is_none_or(|(_, end)| HOME.contains(&end)) {
                out.push(Why::Home);
            }
            if h.split('.').any(|l| l.starts_with("xn--")) {
                out.push(Why::LooksLike);
            }
            if h.len() > LONG_HOST {
                out.push(Why::LongName);
            }
        }
        Some(Host::Ipv4(ip)) if ip.is_loopback() || ip.is_private() || ip.is_link_local() || ip.is_unspecified() => out.push(Why::Home),
        Some(Host::Ipv6(ip)) if ip.is_loopback() || ip.is_unspecified() || ip.is_unique_local() || ip.is_unicast_link_local() => out.push(Why::Home),
        _ => out.push(Why::Number),
    }
    out.extend(url.port().map(Why::Port));
    let (words, hidden) = carried(&url, given);
    let read: Vec<String> = words.iter().filter(|w| !w.trim().is_empty()).cloned().collect();
    if hidden {
        // What can be read is said all the same.
        if !read.is_empty() && !read.iter().any(|w| coded(w)) && read.iter().map(|w| w.chars().count()).sum::<usize>() <= READ_HERE {
            out.push(Why::Words(read));
        }
        out.push(Why::Coded);
    } else if words.iter().map(|w| w.chars().count()).sum::<usize>() > READ_HERE {
        out.push(Why::Long);
    } else if !words.is_empty() {
        out.push(Why::Words(words));
    }
    out
}

/// So many characters of a link's words are said in the question itself.
const READ_HERE: usize = 120;

/// After an address that's cut off, where there's a Copy Address.
const REST: &str = " (Copy Address has the rest)";

/// `words`, shown for a link to `address`, name another site than the one
/// it goes to: "en.wikipedia.org" for a link to other.example. A part of
/// the same site ("wikipedia.org") is no other one. Which one.
pub(super) fn names_another(words: &str, address: &str) -> Option<String> {
    let bare = |h: &str| h.trim_start_matches("www.").to_lowercase();
    let mail = address.trim().get(..7).is_some_and(|s| s.eq_ignore_ascii_case("mailto:"));
    let goes = Url::parse(address.trim()).ok().and_then(|u| match u.scheme() {
        "mailto" => u.path().rsplit_once('@').map(|(_, h)| bare(&readable(h))),
        _ => u.host_str().map(bare),
    })?;
    // As it's read: what can't be seen isn't there, and other signs that
    // look like a full stop are one.
    let words: String = words.chars().filter(|c| !unseen(*c) || c.is_whitespace()).map(|c| if "\u{3002}\u{ff0e}\u{ff61}\u{2024}".contains(c) { '.' } else { c }).collect();
    let pieces = words.split(|c: char| c.is_whitespace() || "()[]<>\"\u{201c}\u{201d},".contains(c)).flat_map(|w| {
        let w = w.split_once("://").map_or(w, |(_, rest)| rest);
        // An email's own name ("john.smith") is no site. Only for a link to
        // one: "paypal.com/@account" names paypal.com.
        let w = w.rsplit_once('@').filter(|(name, site)| mail && site.contains('.') && !name.contains(['/', '?', '#'])).map_or(w, |(_, site)| site);
        w.split(|c: char| !c.is_alphanumeric() && c != '.' && c != '-')
    });
    pieces.into_iter().find_map(|w| {
        let host = bare(w.trim_matches(['.', '-']));
        let (name, end) = host.rsplit_once('.').unwrap_or_default();
        let site = !name.is_empty() && end.len() >= 2 && end.chars().all(char::is_alphabetic) && !FILES.contains(&end);
        (site && host != goes && !goes.ends_with(&format!(".{host}")) && !host.ends_with(&format!(".{goes}"))).then(|| host.clone())
    })
}

/// Endings of a file's name, which is no site ("main.rs", "notes.md").
const FILES: [&str; 16] = ["rs", "md", "py", "js", "ts", "html", "htm", "json", "txt", "pdf", "png", "jpg", "css", "sh", "toml", "swift"];

/// Endings of what's in the house, or on this Mac.
const HOME: [&str; 9] = ["local", "localhost", "lan", "home", "arpa", "internal", "intranet", "corp", "private"];

/// The words of `t`'s links to `url`, each link's whole, however many
/// pieces its bold or italic makes of it.
fn words_of_links(t: &RichText, url: &str) -> Vec<String> {
    let (mut out, mut end) = (Vec::<String>::new(), None);
    for (r, _) in t.spans().filter(|(_, m)| m.link.as_deref().is_some_and(|l| l.trim() == url)) {
        match out.last_mut().filter(|_| end == Some(r.start)) {
            Some(w) => w.push_str(&t.text[r.clone()]),
            None => out.push(t.text[r.clone()].to_string()),
        }
        end = Some(r.end);
    }
    out
}

/// Every text in `blocks`: theirs, in tables, and inside them.
fn texts<'a>(blocks: &'a [Block], out: &mut Vec<&'a RichText>) {
    for b in blocks {
        out.push(&b.text);
        if let BlockKind::Table(t) = &b.kind {
            out.extend(t.rows.iter().flatten().map(|c| &c.text));
        }
        texts(&b.children, out);
    }
}

/// The question's first line, and what's under it: why, in plain words
/// (the owner, 2026-12-31: "how do you expect users to understand
/// this?"), and the whole address.
pub(super) fn question(address: &str, why: &[Why]) -> (String, String) {
    let address = address.trim();
    let url = Url::parse(address).ok();
    // As the browser reads it: `https://bank.example@other.example` goes
    // to other.example, and letters that only look right are spelled out.
    let whole = readable(url.as_ref().map_or(address, |u| u.as_str()));
    let more = whole.chars().count() > SHOWN;
    let mut shown: String = whole.chars().take(SHOWN).collect();
    if more {
        shown.push_str(&format!("\u{2026}{REST}"));
    }
    let host = url.as_ref().and_then(|u| u.host_str()).map(|h| short(h.trim_start_matches("www.")));
    let to = url.as_ref().map(|u| short(&readable(u.path()))).unwrap_or_default();
    let mail = url.as_ref().is_some_and(|u| u.scheme() == "mailto");
    let host = host.or_else(|| to.rsplit_once('@').filter(|_| mail).map(|(_, h)| h.to_string()));
    let first = match (why.first(), &host) {
        _ if mail && (to.is_empty() || why.contains(&Why::EmailTo)) => "Write this email?".to_string(),
        _ if mail => format!("Write an email to {to}?"),
        (Some(Why::Phone), _) => format!("Call {to}?"),
        (_, Some(h)) if why.iter().any(|w| matches!(w, Why::Number | Why::Home)) => format!("Open this page at {h}?"),
        (_, Some(h)) => format!("Open this page on {h}?"),
        _ => "Open this link?".to_string(),
    };
    let host = host.unwrap_or_default();
    let mut under: Vec<String> = why
        .iter()
        .map(|w| match w {
            Why::Long if more => "The AI wrote this link, and the website can see a lot of text in it, more than fits here. Open it only if you trust this website.".into(),
            Why::Coded if why.iter().any(|w| matches!(w, Why::Words(_))) => "Some of it is also written in a way that can\u{2019}t be read here. Open it only if you trust this website.".into(),
            w => said(w, &host),
        })
        .collect();
    under.push(shown);
    (first, under.join("\n\n"))
}

/// A long name with its end, where the site's own name is.
fn short(s: &str) -> String {
    const MOST: usize = 60;
    let n = s.chars().count();
    if n <= MOST { s.to_string() } else { format!("\u{2026}{}", s.chars().skip(n - MOST).collect::<String>()) }
}

fn said(why: &Why, host: &str) -> String {
    // In quotes, so with none of its own.
    let quoted = |s: &str| format!("\u{201c}{}\u{201d}", s.replace(['\u{201c}', '\u{201d}', '"'], "'"));
    match why {
        Why::OtherSite(says) => format!("The link says {}, but it goes to {host}. Open it only if you expected that.", short(says)),
        Why::Before(name) if name.is_empty() => format!("The address has something hidden before the website\u{2019}s name. It goes to {host}. Open it only if you expected that."),
        Why::Before(name) => format!("The address starts with {}, but it goes to {host}. Open it only if you expected that.", quoted(&short(name))),
        Why::Signs => "This address has signs in it that are hidden, or that can be read in two ways. Open it only if you know this website.".into(),
        Why::LooksLike => "This website\u{2019}s name has letters that can look like other letters, so it may not be the website you think.".into(),
        Why::LongName => "This website\u{2019}s name is very long, and words from your notes could be hidden in it. Open it only if you know this website.".into(),
        Why::Number => "This link goes to a number instead of a website\u{2019}s name, so you can\u{2019}t see whose website it is. Open it only if you know it.".into(),
        Why::Home => "This link goes to something on this Mac or in your own network, not to a website. Open it only if you know what it is.".into(),
        Why::Port(n) => format!("This link goes to a special part of the website, number {n}, that ordinary pages don\u{2019}t use. Open it only if you expected that."),
        Why::Words(words) => {
            let words = words.iter().map(|w| quoted(w)).collect::<Vec<_>>().join(", ");
            format!("The AI wrote this link, and the website can see this text in it: {words}. Open it only if there\u{2019}s nothing private from your notes in that, or in the address below.")
        }
        Why::Long => "The AI wrote this link, and the website can see a lot of text in it. Read the address below, and open it only if nothing in it is private.".into(),
        Why::Coded => "The AI wrote this link, and part of it can\u{2019}t be read. That may be a code the website uses, or words from your notes in disguise. Open it only if you trust this website.".into(),
        Why::Email => "This link fills in part of the email for you. Nothing is sent until you send it, so check it first.".into(),
        Why::EmailTo => "This link fills in who gets the email. Nothing is sent until you send it, so check the names first.".into(),
        Why::EmailOdd => "This email address looks unusual. Nothing is sent until you send it, so check it first.".into(),
        Why::Phone => "Call only if you know this number.".into(),
    }
}

/// The question about a link in a page the assistant made. It's always
/// asked: the app can't compare the link's words there with where it goes.
pub(crate) fn page_question(address: &str) -> (String, String) {
    let (first, mut under) = question(address, &why(address, false));
    // Its sheet has only the two buttons.
    if let Some(cut) = under.strip_suffix(REST) {
        under.truncate(cut.len());
    }
    if why(address, false).is_empty() {
        return (first, format!("The AI made this page, and a link in it can go somewhere else than it says. Check the address first.\n\n{under}"));
    }
    (first, under)
}

impl Editor {
    /// The other site that words of a link to `url` here name.
    fn misnamed(&self, url: &str) -> Option<String> {
        let mut all = Vec::new();
        texts(&self.core.doc.blocks, &mut all);
        all.iter().flat_map(|t| words_of_links(t, url)).find_map(|w| names_another(&w, url))
    }

    /// `url` to the browser or the mail app; one the AI wrote only after a
    /// yes when there's a reason to ask (`why`). With no window to ask in
    /// it isn't opened, and says so.
    pub(super) fn open_outside(&mut self, url: &str, cx: &mut Context<Self>) {
        let url = url.trim().to_string();
        // A reply or a message in the AI panel, or the AI's link in a note.
        let theirs = self.inline() || crate::ai_journal::wrote_link(&url);
        if !theirs {
            return cx.open_url(&url);
        }
        let goes = Url::parse(&url).map_or_else(|_| url.clone(), String::from);
        let mut why = why(&url, crate::web_pages::given(&goes));
        // Words he typed himself, in his own message, weren't the AI's.
        if crate::web_pages::typed_whole(&goes) {
            why.retain(|w| !matches!(w, Why::Words(_) | Why::Long | Why::Coded));
        }
        if let Some(says) = self.misnamed(&url) {
            why.insert(0, Why::OtherSite(says));
        }
        if why.is_empty() {
            return cx.open_url(&goes);
        }
        // Pasted into a message to ask about it, it's still the AI's.
        crate::web_pages::doubt(&goes);
        let Some(window) = cx.active_window() else {
            return self.show_notice_with_copy("This link wasn\u{2019}t opened: there was no window to ask in.".into(), url, cx);
        };
        // What was read is what opens, and what's copied: macOS reads some
        // addresses another way than the browser does.
        let url = goes;
        // After this click is handled: the window is busy with it now.
        cx.defer(move |cx| {
            let (first, under) = question(&url, &why);
            // On a Mac the first button would have Return; as the one that
            // cancels it has Escape, so Return opens nothing.
            let buttons = [PromptButton::cancel(DONT), PromptButton::new(OPEN), PromptButton::new(COPY)];
            let Ok(answer) = window.update(cx, |_, window, cx| window.prompt(PromptLevel::Info, &first, Some(&under), &buttons, cx)) else { return };
            cx.spawn(async move |cx| match answer.await {
                Ok(1) => cx.update(|cx| cx.open_url(&url)),
                Ok(2) => cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(url))),
                _ => {}
            })
            .detach();
        });
    }
}
