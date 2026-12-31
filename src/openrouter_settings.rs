//! Settings' rows for OpenRouter, while it's chosen: the key, kept in the Mac's
//! Keychain (`openrouter::Kept`), with where to make one and who bills for
//! it; the model (its id); the highest price per question; and plainly,
//! what works with it today.

use super::*;
use crate::openrouter;

pub struct Row {
    pub key_field: Entity<TextField>,
    pub model_field: Entity<TextField>,
    pub limit_field: Entity<TextField>,
    /// Whether OpenRouter took the key in memory (Check).
    pub check: KeyCheck,
    /// Bumped by each Check, Remove and new key: an answer counts only
    /// for the check it was asked for.
    check_n: u64,
}

#[cfg(test)]
thread_local! {
    /// Tests: the key row's lines as drawn.
    pub(crate) static KEY_SAID: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The key row's line, recorded for tests.
fn said(text: String) -> String {
    #[cfg(test)]
    KEY_SAID.with(|k| k.borrow_mut().push(text.clone()));
    text
}

/// The key's Check (design A, step 6).
#[derive(Clone, Debug, PartialEq)]
pub enum KeyCheck {
    NotYet,
    Checking,
    Good,
    /// Why not, never with the key.
    Failed(String),
}

impl Row {
    pub fn new(cx: &mut App) -> Self {
        Row {
            key_field: cx.new(|cx| TextField::new(cx).plain_marks().tab_stop().secret().placeholder("sk-or-v1-\u{2026}")),
            model_field: cx.new(|cx| TextField::new(cx).plain_marks().tab_stop().placeholder(openrouter::DEFAULT_MODEL)),
            limit_field: cx.new(|cx| TextField::new(cx).plain_marks().tab_stop().placeholder("0.05")),
            check: KeyCheck::NotYet,
            check_n: 0,
        }
    }
}

pub const SHORT_KEY: &str = "Kept in this Mac\u{2019}s Keychain until you remove it.";
pub const KEY_ABOUT: &str = "Kept in this Mac\u{2019}s Keychain until you remove it. It never syncs to your other devices. After an update, macOS may ask if Limaci may use it. Anyone who can use your Mac account while it\u{2019}s unlocked can use the key through Limaci.";
/// Where a key is made.
pub const KEYS_URL: &str = "https://openrouter.ai/keys";
/// Without a key: what to do, around the link.
pub const MAKE_ONE: (&str, &str, &str) = ("Make a key at ", "openrouter.ai/keys", ", then paste it here.");
/// Beside the limit, with a model dear enough (`openrouter::stops_early`).
pub const STOPS_EARLY: &str = "Answers with this model may stop early at this limit. You can raise it.";
/// Beside "Off", with a model that can't.
pub const ALWAYS_THINKS: &str = "This model always thinks: with Off it uses its own level.";
/// Where every model is listed.
pub const MODELS_URL: &str = "https://openrouter.ai/models";
/// Always there: who bills, with or without a key.
pub const BILLED: &str = "OpenRouter bills you for what you use; Limaci doesn\u{2019}t. You can set a spending limit for the key on their site.";
/// While macOS may be asking.
pub const LOOKING: &str = "Looking in the Keychain\u{2026} If macOS asks, allow Limaci to use the key.";

/// What the Keychain didn't do, in words; `None` when all is well.
pub fn keychain_trouble(kept: &openrouter::Kept) -> Option<String> {
    use openrouter::Kept::*;
    match kept {
        ThisRunOnly(why) => Some(format!("The key couldn\u{2019}t be saved: {why}. It works until you quit Limaci; then paste it again. If you saved another key before, Limaci may use that one until you do.")),
        ReadRefused(why) => Some(format!("Your saved key couldn\u{2019}t be read: {why}. Try again, or paste a key.")),
        RemoveRefused(why) => Some(format!("The key is still in the Keychain: {why}. Limaci doesn\u{2019}t use it now, but would after it\u{2019}s opened again. Choose Remove once more, or delete \u{201C}{}\u{201D} in Keychain Access.", crate::keychain::OPENROUTER_LABEL)),
        Unread | Reading | Nothing | Saving | Saved | Removing => None,
    }
}
pub const SHORT_WORKS: &str = "Each question goes with this chat and the note you have open. A locked note never goes; only hosts that keep nothing are used.";
pub const WORKS_ABOUT: &str = "Your question goes to OpenRouter with this chat so far and the whole note you have open. Your other notes go only when the assistant looks in them, or when you add them to a question. A locked note never goes, and only hosts that keep nothing are used.";

/// The Live limit's second line.
pub const LIVE_LIMIT_ABOUT: &str = "Live runs from when you turn it on until you turn it off. It turns off by itself before it would cost more than this.";

/// What works with OpenRouter today, said in the row.
pub const WORKS: &[(&str, &str)] = &[
    ("Reading, searching and changing notes", "yes; how well depends on the model"),
    ("Undo of its changes, the live steps, Ask About", "yes"),
    ("Looking at pictures", "no, as with Ollama"),
    ("Web search and opening pages", "no; only with Claude Code"),
    ("The answer appearing as it's written", "yes"),
    ("Live (speaking)", "yes; only your words go, never your voice, and each session has its own price limit"),
    ("Naming chats by the AI", "no; named from the first message"),
];

/// A rough price, from OpenRouter's list as read for the last question.
fn price_words((reads, writes): (f64, f64)) -> String {
    format!("About {} for a million tokens it reads and {} for a million it writes.", openrouter::dollars(reads * 1e6), openrouter::dollars(writes * 1e6))
}

/// What the model field shows: an id typed there, not one with a button.
fn typed_model(id: &str) -> String {
    if openrouter::MODELS.iter().any(|m| m.0 == id) { String::new() } else { id.to_string() }
}

/// The fields' texts as saved, when the card opens; the key field empty.
pub fn opened<H: SettingsHost>(h: &mut H, cx: &mut Context<H>) {
    let s = h.settings_mut();
    let (model, cents) = (s.values.openrouter_model.clone(), s.values.openrouter_limit_cents);
    let r = &s.openrouter;
    r.key_field.update(cx, |f, cx| f.forget(cx));
    r.model_field.update(cx, |f, cx| f.set_text(&typed_model(&model), cx));
    r.limit_field.update(cx, |f, cx| f.set_text(&format!("{:.2}", f64::from(cents) / 100.), cx));
}

/// OpenRouter chosen, here or as the card opens: the saved key is looked
/// for, off the main thread, and the row follows.
pub(crate) fn look<H: SettingsHost>(h: &mut H, window: &mut Window, cx: &mut Context<H>) {
    if h.settings().values.provider != Provider::OpenRouter || openrouter::kept() != openrouter::Kept::Unread {
        return;
    }
    keychain(openrouter::load_key, window, cx);
}

/// `ask` run off the main thread (it may wait for the person's answer to
/// macOS); then the row, and the AI panel's line and Send, follow.
fn keychain<H: SettingsHost>(ask: fn() -> bool, window: &mut Window, cx: &mut Context<H>) {
    cx.spawn_in(window, async move |this, cx| {
        let changed = cx.background_executor().spawn(async move { ask() }).await;
        let _ = this.update_in(cx, |h: &mut H, window, cx| {
            if changed {
                key_changed(h, window, cx);
            }
            cx.notify();
        });
    })
    .detach();
}

/// Remove: gone from memory at once, then from the Keychain.
fn remove<H: SettingsHost>(h: &mut H, window: &mut Window, cx: &mut Context<H>) {
    openrouter::forget_key();
    key_set(h);
    key_changed(h, window, cx);
    keychain(openrouter::settle_key, window, cx);
    cx.notify();
}

/// A field's Return or focus loss.
pub fn commit<H: SettingsHost>(h: &mut H, f: Field, window: &mut Window, cx: &mut Context<H>) {
    let r = &h.settings().openrouter;
    match f {
        Field::OpenRouterKey => {
            let field = r.key_field.clone();
            let typed = field.read(cx).text().to_string();
            if typed.is_empty() {
                return;
            }
            // Out of the field at once, whatever becomes of it.
            field.update(cx, |f, cx| f.forget(cx));
            match openrouter::set_key(&typed) {
                Ok(()) => {
                    h.settings_mut().errors.remove(&f);
                    key_set(h);
                    key_changed(h, window, cx);
                    keychain(openrouter::settle_key, window, cx);
                }
                Err(e) => {
                    h.settings_mut().errors.insert(f, e.into());
                }
            }
            cx.notify();
        }
        Field::OpenRouterModel => {
            let typed = r.model_field.read(cx).text().trim().to_string();
            // An empty field leaves what the buttons chose.
            if typed.is_empty() && typed_model(&h.settings().values.openrouter_model).is_empty() {
                h.settings_mut().errors.remove(&f);
                cx.notify();
                return;
            }
            match check_model(&typed) {
                Ok(m) => {
                    h.settings_mut().errors.remove(&f);
                    change(h, Change::OpenRouterModel(m), window, cx);
                }
                Err(e) => {
                    h.settings_mut().errors.insert(f, e);
                }
            }
            cx.notify();
        }
        Field::OpenRouterLimit => {
            let typed = r.limit_field.read(cx).text().to_string();
            match check_limit(&typed) {
                Ok(c) => {
                    h.settings_mut().errors.remove(&f);
                    change(h, Change::OpenRouterLimit(c), window, cx);
                }
                Err(e) => {
                    h.settings_mut().errors.insert(f, e);
                }
            }
            cx.notify();
        }
        _ => {}
    }
}

/// A key added or removed: not checked, and an answer still coming for
/// the one before doesn't count.
pub(crate) fn key_set<H: SettingsHost>(h: &mut H) {
    let r = &mut h.settings_mut().openrouter;
    r.check = KeyCheck::NotYet;
    r.check_n += 1;
}

/// Check: one free call to OpenRouter's key endpoint, off the main
/// thread. Its answer counts only for this check (no Remove, new key or
/// other Check since).
pub(crate) fn check<H: SettingsHost>(h: &mut H, cx: &mut Context<H>) {
    let Some(key) = openrouter::key() else { return };
    let url = openrouter::key_check_url();
    let r = &mut h.settings_mut().openrouter;
    r.check = KeyCheck::Checking;
    r.check_n += 1;
    let n = r.check_n;
    cx.notify();
    cx.spawn(async move |this, cx| {
        let got = cx.background_executor().spawn(async move { openrouter::check_key(&url, &key) }).await;
        let _ = this.update(cx, |h: &mut H, cx| {
            let r = &mut h.settings_mut().openrouter;
            if r.check_n == n {
                r.check = match got {
                    Ok(()) => KeyCheck::Good,
                    Err(e) => KeyCheck::Failed(e),
                };
                cx.notify();
            }
        });
    })
    .detach();
}

/// Whether a key was saved, without the key: it's read from the Keychain
/// only while OpenRouter is chosen, and the model menu lists it before.
pub(crate) const HAS_KEY: &str = "ai.openrouter_has_key";

/// OpenRouter has a key, as far as that's known without the Keychain: by
/// `HAS_KEY`, or, with a key from before it, by its model's setting.
pub(crate) fn used() -> bool {
    match crate::persistence::read_meta(HAS_KEY) {
        Some(v) => v == "1",
        None => crate::persistence::read_meta(crate::settings::AI_OPENROUTER_MODEL_KEY).is_some(),
    }
}

/// `used`, kept for the page: the library isn't read at each draw.
pub(crate) fn note_used<H: SettingsHost>(h: &mut H) {
    #[cfg(test)]
    if !crate::persistence::has_test_dir() {
        return;
    }
    h.settings_mut().openrouter_used = used();
}

/// Writes `HAS_KEY`, when it's known: a key not read yet, or that macOS
/// refused to read, may be there.
pub(crate) fn remember_key() {
    use openrouter::Kept;
    if !matches!(openrouter::kept(), Kept::Unread | Kept::Reading | Kept::ReadRefused(_)) {
        crate::persistence::write_meta(HAS_KEY, if openrouter::key().is_some() { "1" } else { "0" });
    }
}

/// Added or removed: the AI panel's line and Send follow.
fn key_changed<H: SettingsHost>(h: &mut H, window: &mut Window, cx: &mut Context<H>) {
    let v = h.settings().values.clone();
    h.apply_setting(&Change::OpenRouterModel(v.openrouter_model), window, cx);
    // Stored there (`remember_key`); the key's row is another now, for the
    // search too.
    note_used(h);
    h.settings().search_index.take();
}

/// A model id as typed: empty is the default; otherwise `maker/name`, in
/// the characters OpenRouter's ids use.
pub fn check_model(s: &str) -> Result<String, String> {
    let s = s.trim();
    if s.is_empty() {
        return Ok(String::new());
    }
    let ok = s.len() <= 120 && s.contains('/') && s.chars().all(|c| c.is_ascii_alphanumeric() || "-._:/~".contains(c));
    if ok { Ok(s.to_string()) } else { Err("A model id looks like deepseek/deepseek-v4.1-flash-1214.".into()) }
}

/// Dollars as typed ("0.05", "$1"), in cents: from 1 cent to $100.
pub fn check_limit(s: &str) -> Result<u32, String> {
    let t = s.trim().trim_start_matches('$').trim();
    let d: f64 = t.parse().map_err(|_| "Type an amount in dollars, like 0.05.".to_string())?;
    let c = (d * 100.).round();
    if !(1. ..=10_000.).contains(&c) {
        return Err("From $0.01 to $100.".into());
    }
    Ok(c as u32)
}

/// The model in use, by its id.
fn model_of(v: &Settings) -> String {
    let m = v.openrouter_model.trim();
    if m.is_empty() { openrouter::DEFAULT_MODEL.to_string() } else { m.to_string() }
}

/// The key: added (Check, Remove), or where to make one and paste it.
pub fn key_row<H: SettingsHost>(s: &SettingsState, window: &Window, cx: &mut Context<H>) -> AnyElement {
    let r = &s.openrouter;
    let kept = openrouter::kept();
    let mut more: Vec<AnyElement> = Vec::new();
    let control = div().flex().items_center().gap(px(8.)).min_w_0();
    let control = if openrouter::key().is_some() {
        // Never the key, nor any part of it (the owner, 2026-12-23).
        let good = r.check == KeyCheck::Good;
        if let KeyCheck::Failed(why) = &r.check {
            more.push(error("openrouter-key-check-error", &said(why.clone())));
        }
        control
            .child(note(said(if good { "Key added \u{2713}".into() } else { "Key added".into() })).debug_selector(move || if good { "openrouter-key-checked" } else { "openrouter-key-added" }.into()))
            .children(match r.check {
                KeyCheck::Good => None,
                KeyCheck::Checking => Some(note("Checking\u{2026}").debug_selector(|| "openrouter-key-checking".into()).into_any_element()),
                _ => Some(button(s, "openrouter-key-check", "Check", window, cx, |h: &mut H, _, cx| check(h, cx)).into_any_element()),
            })
            .child(button(s, "openrouter-key-remove", "Remove", window, cx, remove))
    } else {
        // Not read yet: `look` is on its way.
        more.push(if matches!(kept, openrouter::Kept::Unread | openrouter::Kept::Reading) {
            note(LOOKING).debug_selector(|| "openrouter-key-looking".into()).into_any_element()
        } else {
            let (before, words, after) = MAKE_ONE;
            div()
                .flex()
                .flex_wrap()
                .text_size(px(crate::design::shape::ui_small()))
                .text_color(color::muted_foreground())
                .child(before)
                .child(link(s, "openrouter-keys-link", words, window, cx, |_, _, cx| cx.open_url(KEYS_URL)))
                .child(after)
                .into_any_element()
        });
        // Pasting works in each of these: what's typed wins.
        let field = control.child(input(&r.key_field, 220., window, cx));
        match &kept {
            openrouter::Kept::ReadRefused(_) => field
                .child(button(s, "openrouter-key-again", "Try Again", window, cx, |h: &mut H, window, cx| {
                    openrouter::unread_key();
                    look(h, window, cx);
                    cx.notify();
                }))
                .child(button(s, "openrouter-key-remove", "Remove", window, cx, remove)),
            openrouter::Kept::RemoveRefused(_) => field.child(button(s, "openrouter-key-remove", "Remove", window, cx, remove)),
            _ => field,
        }
    };
    more.extend(keychain_trouble(&kept).map(|t| error("openrouter-keychain", &said(t))));
    more.push(note(BILLED).debug_selector(|| "openrouter-billed".into()).into_any_element());
    more.extend(s.errors.get(&Field::OpenRouterKey).map(|e| error("openrouter-key-error", e)));
    under(row_info(s, "openrouter-key", "OpenRouter key", "", SHORT_KEY, KEY_ABOUT, control, window, cx), more).into_any_element()
}

/// The model: the short list, or another by its id (on More).
pub fn model_row<H: SettingsHost>(s: &SettingsState, window: &Window, cx: &mut Context<H>) -> AnyElement {
    let model = model_of(&s.values);
    let mut picks: Vec<Pick<H>> = openrouter::MODELS
        .iter()
        .enumerate()
        .map(|(i, &(id, name))| Pick::new(format!("openrouter-model-{i}"), name, id == model, move |h: &mut H, window: &mut Window, cx: &mut Context<H>| choose_model(h, id, window, cx)))
        .collect();
    let typed = typed_model(&model);
    if !typed.is_empty() {
        picks.push(Pick::new("openrouter-model-typed", typed, true, |_, _, _| {}));
    }
    picks.push(Pick::new("openrouter-model-other", OTHER_MODEL, false, |h, window, cx| open_page(h, Section::AiMore, Some(ai_page::EXACT), window, cx)));
    let value = openrouter::shown_name(&model).to_string();
    under(
        row_found("Model", "OpenRouter model. From different makers. The AI panel\u{2019}s model menu has the same list.", None, popup(s, "openrouter-model", value, picks, |_, _, _| {}, window, cx)),
        openrouter::known_model(&model).map(|m| note(price_words(m.price())).debug_selector(|| "openrouter-model-price".into()).into_any_element()),
    )
    .into_any_element()
}

fn choose_model<H: SettingsHost>(h: &mut H, id: &str, window: &mut Window, cx: &mut Context<H>) {
    // What was typed goes with it, or closing would save it again.
    h.settings().openrouter.model_field.clone().update(cx, |f, cx| f.set_text("", cx));
    h.settings_mut().errors.remove(&Field::OpenRouterModel);
    change(h, Change::OpenRouterModel(id.to_string()), window, cx);
}

/// On More: any model, by its id.
pub fn exact_model<H: SettingsHost>(s: &SettingsState, window: &Window, cx: &mut Context<H>) -> AnyElement {
    let model = model_of(&s.values);
    let where_from = div()
        .flex()
        .flex_wrap()
        .text_size(px(crate::design::shape::ui_small()))
        .text_color(color::muted_foreground())
        .child("Every model is listed at ")
        .child(link(s, "openrouter-models-link", "openrouter.ai/models", window, cx, |_, _, cx| cx.open_url(MODELS_URL)))
        .child(".")
        .into_any_element();
    let used = note(format!("Using {}.", openrouter::shown_name(&model))).debug_selector(|| "openrouter-model-used".into()).into_any_element();
    under(
        row_found(ai_page::EXACT, "Another model: type its id. OpenRouter model", None, input(&s.openrouter.model_field, 300., window, cx)),
        [where_from, used].into_iter().chain(s.errors.get(&Field::OpenRouterModel).map(|e| error("openrouter-model-error", e))),
    )
    .into_any_element()
}

pub fn limit_row<H: SettingsHost>(s: &SettingsState, window: &Window, cx: &mut Context<H>) -> AnyElement {
    let (v, r) = (&s.values, &s.openrouter);
    // From the list as read for the last question, as the price.
    let early = openrouter::known_model(&model_of(v))
        .filter(|m| openrouter::stops_early(m.price(), f64::from(v.openrouter_limit_cents) / 100.))
        .map(|_| note(STOPS_EARLY).debug_selector(|| "openrouter-limit-low".into()).into_any_element());
    under(
        row("Highest price per question", Some(openrouter::LIMIT_ABOUT), div().flex().items_center().gap(px(6.)).child(note("$")).child(input(&r.limit_field, 90., window, cx)))
            .debug_selector(|| "openrouter-limit".into()),
        early.into_iter().chain(s.errors.get(&Field::OpenRouterLimit).map(|e| error("openrouter-limit-error", e))),
    )
    .into_any_element()
}

pub fn thinking_row<H: SettingsHost>(s: &SettingsState, window: &Window, cx: &mut Context<H>) -> AnyElement {
    let v = &s.values;
    // From the list as read for the last question: never asked here.
    let known = openrouter::known_model(&model_of(v));
    let control = if known.as_ref().is_some_and(|m| !m.thinks) {
        note("This model doesn't think.").debug_selector(|| "openrouter-thinking-none".into()).into_any_element()
    } else {
        let chosen: &'static str = openrouter::THINKING.iter().map(|t| t.0).find(|t| *t == v.openrouter_thinking).unwrap_or("");
        choice(s, "openrouter-thinking", openrouter::THINKING, chosen, window, cx, |t| Change::OpenRouterThinking(t.to_string()))
    };
    let always = known.is_some_and(|m| m.always_thinks) && v.openrouter_thinking == "none";
    under(
        row_found(ai_page::THINKING, "Effort. How long the model thinks before it answers. Usage, under the message field, counts it as output.", Some("Longer can answer better, and costs more."), control),
        always.then(|| note(ALWAYS_THINKS).debug_selector(|| "openrouter-always-thinks".into()).into_any_element()),
    )
    .into_any_element()
}

/// Live: when what's said goes, and what a session may cost.
pub fn live_rows<H: SettingsHost>(s: &SettingsState, window: &Window, cx: &mut Context<H>) -> Vec<AnyElement> {
    use crate::live_paid::{LIMITS, SENDS};
    let v = &s.values;
    let sends = choice(s, "live-sends", SENDS, v.live_sends, window, cx, Change::LiveSends);
    let limit = choice(s, "live-limit", LIMITS, v.live_limit_cents, window, cx, Change::LiveLimit);
    vec![
        row_found("Send what I say", "Live sends after a pause of. Live voice, pause, microphone", Some(v.live_sends.about()), sends).into_any_element(),
        row_found("Highest price per Live session", "Live voice, cost, limit, money", Some(LIVE_LIMIT_ABOUT), limit).into_any_element(),
    ]
}

/// On More: which hosts, and what works with OpenRouter.
pub fn more_rows<H: SettingsHost>(s: &SettingsState, window: &Window, cx: &mut Context<H>) -> Vec<AnyElement> {
    vec![
        row("Cheapest host", Some(openrouter::CHEAPEST_ABOUT), switch(s, "openrouter-cheapest", s.values.openrouter_cheapest, window, cx, Change::OpenRouterCheapest)).into_any_element(),
        block("What works with OpenRouter", None).children(WORKS.iter().map(|(what, how)| note(format!("{what}: {how}")))).into_any_element(),
    ]
}

#[cfg(test)]
mod checks {
    use super::{check_limit, check_model};

    #[test]
    fn a_limit_is_read_in_dollars() {
        assert_eq!(check_limit("0.05"), Ok(5));
        assert_eq!(check_limit("$1"), Ok(100));
        assert_eq!(check_limit(" 0.255 "), Ok(26));
        assert!(check_limit("0").is_err());
        assert!(check_limit("abc").is_err());
        assert!(check_limit("1000").is_err());
    }

    #[test]
    fn a_model_id_is_checked() {
        assert_eq!(check_model(""), Ok(String::new()));
        assert_eq!(check_model(" deepseek/deepseek-v4.1-flash-1214 ").as_deref(), Ok("deepseek/deepseek-v4.1-flash-1214"));
        assert!(check_model("~deepseek/deepseek-flash-latest:tee").is_ok());
        assert!(check_model("no-slash").is_err());
        assert!(check_model("a/b c").is_err());
    }
}
