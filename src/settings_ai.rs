//! Settings › AI, on one page: who answers and where the text goes, the
//! model, how long it thinks, and what it may do. Under it, "Set up
//! another AI" (the ones not set up yet) and "More AI settings" (an exact
//! model name, Ollama's address, the voice, each tool).

use super::*;

/// Two rows' names that others open or that both assistants share.
pub(super) const EXACT: &str = "Exact model name";
pub(super) const THINKING: &str = "Thinking time";

const AUTOMATIC: &str = "Automatic";

/// Where the text goes with `p` as it's set now, in a line that fits a
/// menu's row.
pub(super) fn goes(p: Provider, s: &SettingsState) -> String {
    match p {
        Provider::Claude => "Your text goes to Anthropic.".into(),
        Provider::Ollama => {
            let host = s.env.host(&s.values);
            if ollama_in_cloud(s) {
                "With this model, your text goes to Ollama\u{2019}s cloud.".into()
            } else if crate::helper_check::is_local(&host) {
                "Your text stays on this Mac, except with cloud models.".into()
            } else {
                "Your text goes to the computer at its address.".into()
            }
        }
        Provider::Local => "Your text goes to that program, on this Mac.".into(),
        Provider::OpenRouter => "Your text goes to OpenRouter, then to the model\u{2019}s host.".into(),
        Provider::Nobody => crate::helper_check::CHOOSE_FIRST.into(),
    }
}

/// The Ollama model in use runs on Ollama's servers: as Ollama said when
/// asked for its models, or by the ending its cloud models have.
fn ollama_in_cloud(s: &SettingsState) -> bool {
    let model = s.env.model(&s.values);
    if let OllamaTest::Found(found) = &s.ollama
        && let Some(m) = found.iter().find(|m| m.name == model)
    {
        return m.cloud;
    }
    model.ends_with("-cloud") || model.ends_with(":cloud")
}

/// `p` is ready to be chosen, as far as Settings knows without asking
/// anything; the one in use always is.
pub(super) fn is_set_up(p: Provider, s: &SettingsState) -> bool {
    let v = &s.values;
    p == v.provider
        || match p {
            Provider::Claude => s.assistants_found.claude,
            Provider::Ollama => s.assistants_found.ollama || s.env.host.is_some() || !v.ollama_host.trim().is_empty() || matches!(s.ollama, OllamaTest::Found(_)),
            Provider::Local => !v.local_host.trim().is_empty(),
            Provider::OpenRouter => s.openrouter_used,
            Provider::Nobody => false,
        }
}

/// What the search finds the assistants by: every name, now and before.
fn names() -> String {
    let rows = crate::assistants::rows(Default::default());
    let all = rows.iter().map(|r| format!("{}: {}", r.name, r.goes)).collect::<Vec<_>>().join("\n");
    format!("Assistant, Default provider, AI on this Mac\n{all}")
}

pub(super) fn page<H: SettingsHost>(h: &H, window: &Window, cx: &mut Context<H>) -> Vec<AnyElement> {
    let s = h.settings();
    let v = &s.values;
    let mut rows = vec![assistant(s, window, cx)];
    match v.provider {
        Provider::Claude => {
            rows.push(claude_model(s, window, cx));
            let chosen = crate::claude_model::check_effort(&v.claude_effort);
            rows.push(
                row_found(
                    THINKING,
                    &format!("Effort. {EFFORT_ABOUT}"),
                    Some("Longer can answer better, and uses more of your plan."),
                    choice(s, "claude-effort", crate::claude_model::EFFORTS, chosen, window, cx, Change::ClaudeEffort),
                )
                .into_any_element(),
            );
        }
        Provider::OpenRouter => {
            rows.push(openrouter_settings::key_row(s, window, cx));
            rows.push(openrouter_settings::model_row(s, window, cx));
            rows.push(openrouter_settings::thinking_row(s, window, cx));
            rows.push(openrouter_settings::limit_row(s, window, cx));
        }
        Provider::Ollama => {
            rows.push(ollama_model(s, false, window, cx));
            rows.extend(ollama_think(s, window, cx));
        }
        Provider::Local => {
            rows.push(local_address(s, window, cx));
            rows.push(local_model(s, window, cx));
        }
        Provider::Nobody => {}
    }
    rows.push(may_change(s, window, cx));
    if v.provider == Provider::OpenRouter {
        rows.extend(openrouter_settings::live_rows(s, window, cx));
    } else if crate::live_button::can_do_live(v.provider) {
        rows.push(send_what_i_say(s, window, cx));
    }
    rows.push(web(s, window, cx));
    rows.push(from_iphone(h, window, cx));
    rows.push(row_to(s, "ai-setup-link", "Set up another AI\u{2026}", &format!("{}\nOpenRouter key, address", names()), None, Section::AiSetup, window, cx));
    rows.push(row_to(s, "ai-more-link", "More AI settings", "", Some("Exact model name, Ollama\u{2019}s address, voice and tools."), Section::AiMore, window, cx));
    rows.push(row_to(s, "ai-told-link", "What the AI is told", "Instructions, prompt", Some("The exact instructions that go with your questions."), Section::AiTold, window, cx));
    super::page(rows.into_iter().map(Some).collect())
}

/// "What the AI is told": the real instructions, only to read.
pub fn told<H: SettingsHost>(h: &H, window: &Window, cx: &mut Context<H>) -> Vec<AnyElement> {
    let s = h.settings();
    let parts = h.ai_told();
    if parts.is_empty() {
        return super::page(vec![Some(block("What the AI is told", Some("No AI is chosen yet, so nothing is sent.")).into_any_element())]);
    }
    let all: String = parts.iter().map(|p| format!("{}\n\n{}\n", p.head, p.text)).collect();
    let copy = super::button(s, "ai-told-copy", "Copy All", window, cx, move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(all.clone())));
    let mut rows = vec![Some(row("Sent with your questions", Some(TOLD_ABOUT), copy).into_any_element())];
    for (i, p) in parts.into_iter().enumerate() {
        // Line by line: an empty line is a gap.
        let lines = p.text.lines().map(|l| if l.trim().is_empty() { div().h(px(8.)) } else { note(l.to_string()) }).collect::<Vec<_>>();
        rows.push(Some(block(&p.head, None).debug_selector(move || format!("ai-told-{i}")).children(lines).into_any_element()));
    }
    super::page(rows)
}

/// What the page says about itself.
const TOLD_ABOUT: &str = "This is the text itself, as the AI you chose gets it now; it can\u{2019}t be changed here. Your own things are in brackets. With it go the chat so far and the notes, selections and files you add. A spoken quiz adds its own rules.";

/// Who answers, and what goes to them: always on the page, not only in
/// "What goes where".
fn assistant<H: SettingsHost>(s: &SettingsState, window: &Window, cx: &mut Context<H>) -> AnyElement {
    let v = &s.values;
    let rows = crate::assistants::rows(s.assistants_found);
    let value = rows.iter().find(|r| r.provider == v.provider).map_or("Choose\u{2026}", |r| r.name);
    let mut picks: Vec<Pick<H>> = rows
        .iter()
        .filter(|r| is_set_up(r.provider, s))
        .map(|r| {
            let p = r.provider;
            Pick::new(format!("provider-{}", crate::assistants::key(p)), r.name, p == v.provider, move |h: &mut H, window: &mut Window, cx: &mut Context<H>| {
                change(h, Change::Provider(p), window, cx);
            })
            .detail(goes(p, s))
        })
        .collect();
    picks.push(Pick::new("provider-other", "Set up another AI\u{2026}", false, |h, window, cx| open_page(h, Section::AiSetup, None, window, cx)));
    let control = popup(s, "assistant", value, picks, |_, _, _| {}, window, cx);

    let quiet = |id: &'static str, text: String| note(text).id(id).debug_selector(move || id.into()).into_any_element();
    let mut said: Vec<AnyElement> = Vec::new();
    match v.provider {
        Provider::Claude => said.push(
            div()
                .debug_selector(|| "provider-claude-privacy".into())
                .flex()
                .flex_wrap()
                .gap_x(px(4.))
                .child(note(crate::assistants::CLAUDE_TRAINING))
                .child(link(s, "claude-privacy-link", "Your Claude privacy settings", window, cx, |_, _, cx| cx.open_url(crate::assistants::CLAUDE_PRIVACY_URL)))
                .into_any_element(),
        ),
        Provider::OpenRouter => {
            said.push(quiet("provider-openrouter-sent", openrouter_settings::SHORT_WORKS.into()));
            said.push(quiet("provider-openrouter-privacy", GOES_WHERE_OPENROUTER.into()));
        }
        Provider::Local => said.push(quiet("local-about", LOCAL_ABOUT.into())),
        Provider::Ollama if plain_http(&s.env.host(v)) => said.push(quiet("ollama-plain-http", PLAIN_HTTP.into())),
        Provider::Ollama | Provider::Nobody => {}
    }
    if v.provider != Provider::Nobody {
        said.push(quiet("provider-files", crate::assistants::FILES_GO.into()));
    }
    if matches!(v.provider, Provider::Claude | Provider::OpenRouter) {
        said.push(div().flex().child(link(s, "provider-what-goes-where", "What goes where", window, cx, |h, window, cx| open_page(h, Section::PrivacyWhere, None, window, cx))).into_any_element());
    }
    let about = goes(v.provider, s);
    let row = if v.provider == Provider::OpenRouter {
        let found = format!("{about}\n{}\n{}", names(), openrouter_settings::WORKS_ABOUT);
        line("Assistant", &found, Some(small(&about).into_any_element()), Some(info(s, "openrouter-works", openrouter_settings::WORKS_ABOUT, window, cx)), control)
    } else {
        row_found("Assistant", &names(), Some(&about), control)
    };
    under(row.debug_selector(|| "ai-assistant".into()), said).into_any_element()
}

/// Claude Code's model: its own choice, the short names, the one typed.
fn claude_model<H: SettingsHost>(s: &SettingsState, window: &Window, cx: &mut Context<H>) -> AnyElement {
    let used = &s.values.claude_model;
    let mut picks: Vec<Pick<H>> = [("", AUTOMATIC)]
        .iter()
        .chain(crate::claude_model::SHORT)
        .enumerate()
        .map(|(i, &(model, name))| {
            let pick = Pick::new(format!("claude-model-{i}"), name, used == model, move |h: &mut H, window: &mut Window, cx: &mut Context<H>| {
                // What was typed goes with it, or closing would save it again.
                h.settings().claude_field.clone().update(cx, |f, cx| f.set_text("", cx));
                h.settings_mut().errors.remove(&Field::ClaudeModel);
                change(h, Change::ClaudeModel(model.into()), window, cx);
            });
            if model.is_empty() { pick.detail(crate::claude_model::OWN) } else { pick }
        })
        .collect();
    let typed = typed_model(used);
    if !typed.is_empty() {
        picks.push(Pick::new("claude-model-typed", typed, true, |_, _, _| {}));
    }
    picks.push(Pick::new("claude-model-other", OTHER_MODEL, false, |h, window, cx| open_page(h, Section::AiMore, Some(EXACT), window, cx)));
    let value = if used.is_empty() { AUTOMATIC.to_string() } else { crate::claude_model::label(used) };
    let control = popup(s, "claude-model", value, picks, |_, _, _| {}, window, cx);
    row_info(s, "claude-model", "Model", "Claude Code model", "", CLAUDE_MODEL_ABOUT, control, window, cx).into_any_element()
}

/// Ollama's model: the list is asked for as the menu opens. `named`: on
/// More, where it's one of several rows.
fn ollama_model<H: SettingsHost>(s: &SettingsState, named: bool, window: &Window, cx: &mut Context<H>) -> AnyElement {
    let label = if named { "Ollama model" } else { "Model" };
    let model = s.env.model(&s.values);
    if s.env.model.is_some() {
        return row_found(label, "Ollama model", None, note(format!("{model} (set by OLLAMA_MODEL)"))).into_any_element();
    }
    let mut picks: Vec<Pick<H>> = match &s.ollama {
        OllamaTest::Idle | OllamaTest::Testing => vec![Pick::said("ollama-asking", "Asking Ollama\u{2026}")],
        OllamaTest::Failed(_) => vec![Pick::said("ollama-down", "Ollama doesn\u{2019}t answer")],
        OllamaTest::Found(m) if m.is_empty() => vec![Pick::said("ollama-none", "Ollama has no models yet")],
        OllamaTest::Found(found) => found
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let (name, cloud) = (m.name.clone(), m.cloud);
                let mut pick = Pick::new(format!("ollama-model-{i}"), m.name.clone(), m.name == model, move |h: &mut H, window: &mut Window, cx: &mut Context<H>| {
                    change(h, Change::OllamaModel(name.clone()), window, cx);
                    if cloud {
                        h.cloud_model_chosen(window, cx);
                    }
                });
                pick.hint = cloud.then_some(crate::settings::OLLAMA_CLOUD);
                pick
            })
            .collect(),
    };
    if !named {
        picks.push(Pick::new("ollama-address-link", "Ollama\u{2019}s address\u{2026}", false, |h, window, cx| open_page(h, Section::AiMore, Some(OLLAMA_ADDRESS), window, cx)));
    }
    let control = popup(s, if named { "ollama-model-more" } else { "ollama-model" }, model, picks, |h, window, cx| {
        // A typed address is saved first (its field hears of the click only
        // later), which forgets the models of the one before.
        commit(h, Field::OllamaHost, window, cx);
        if !matches!(h.settings().ollama, OllamaTest::Found(_) | OllamaTest::Testing) {
            test_ollama(h, cx)
        }
    }, window, cx);
    row_found(label, "Ollama model", None, control).into_any_element()
}

/// "Think before answering", once Ollama said that the model can switch
/// it; one that always does says so instead.
fn ollama_think<H: SettingsHost>(s: &SettingsState, window: &Window, cx: &mut Context<H>) -> Option<AnyElement> {
    use crate::ollama_room::Thinks;
    let (label, words) = ("Think before answering", "Thinking time. Effort. Ollama");
    Some(match s.ollama_model.as_ref()?.1?.thinks {
        Thinks::No => return None,
        Thinks::Switch => {
            let control = switch(s, "ollama-think", s.values.ollama_think, window, cx, Change::OllamaThink);
            row_info(s, "think", label, words, SHORT_THINK, THINK_ABOUT, control, window, cx).into_any_element()
        }
        Thinks::Always => row_found(label, words, Some(ALWAYS_THINKS), note("Always").debug_selector(|| "ollama-always-thinks".into())).into_any_element(),
    })
}

/// "Room for long notes": how much the model reads at once.
fn ollama_room<H: SettingsHost>(s: &SettingsState, window: &Window, cx: &mut Context<H>) -> AnyElement {
    use crate::settings::OllamaRoom::{self, Automatic, Large, Medium, Small};
    let (label, about) = ("Room for long notes", "More room reads longer notes, but uses more memory.");
    let words = "Context length. Context size. Ollama";
    if ollama_in_cloud(s) {
        return row_found(label, words, Some(about), note("Set by Ollama\u{2019}s cloud").debug_selector(|| "ollama-room-cloud".into())).into_any_element();
    }
    let used = s.values.ollama_room;
    let most = s.ollama_model.as_ref().and_then(|(_, k)| k.as_ref()?.most);
    // Once a size is all that the model reads, a larger one is the same.
    let too_big = |r: OllamaRoom| {
        let smaller = [Small, Medium].into_iter().filter(|o| o.tokens() < r.tokens()).filter_map(OllamaRoom::tokens).max();
        most.zip(smaller).is_some_and(|(most, smaller)| most <= smaller)
    };
    let name = |r| match r {
        Automatic => AUTOMATIC,
        Small => "Small",
        Medium => "Medium",
        Large => "Large",
    };
    let picks = [
        (Automatic, "Limaci chooses by this Mac\u{2019}s memory."),
        (Small, "Notes of about 1,000 words. Adds roughly 1 GB of memory."),
        (Medium, "Notes of about 5,000 words. Adds roughly 2.5 GB."),
        (Large, "Notes of about 12,000 words. Adds roughly 5 GB."),
    ]
    .into_iter()
    .filter(|(r, _)| !too_big(*r))
    .map(|(r, what)| {
        Pick::new(format!("ollama-room-{}", r.to_meta()), name(r), r == used, move |h: &mut H, window: &mut Window, cx: &mut Context<H>| {
            change(h, Change::OllamaRoom(r), window, cx);
        })
        .detail(what)
    })
    .collect();
    let control = popup(s, "ollama-room", name(used), picks, |_, _, _| {}, window, cx);
    let here = crate::helper_check::is_local(&s.env.host(&s.values));
    let said = if too_big(used) {
        Some(("ollama-room-most", "This model reads less than that at once, so it gets all it can use."))
    } else if here && crate::ollama_room::heavy(used, crate::ollama_room::memory()) {
        Some(("ollama-room-heavy", "This may make your Mac slow: with an AI model in memory, it leaves little for your other apps."))
    } else {
        None
    };
    under(row_found(label, words, Some(about), control), said.map(|(id, t)| note(t).debug_selector(move || id.into()).into_any_element())).into_any_element()
}

const ALWAYS_THINKS: &str = "This model always thinks first, so it can\u{2019}t be switched off.";

const OLLAMA_ADDRESS: &str = "Ollama address";

fn ollama_address<H: SettingsHost>(s: &SettingsState, window: &Window, cx: &mut Context<H>) -> AnyElement {
    let set = s.env.host.clone();
    let asked = set.clone().unwrap_or_else(|| s.host_field.read(cx).text().to_string());
    let field = match &set {
        Some(e) => note(format!("{e} (set by OLLAMA_HOST)")).into_any_element(),
        None => input(&s.host_field, 220., window, cx).into_any_element(),
    };
    let control = div().flex().items_center().gap(px(8.)).min_w_0().child(field).child(button(s, "ollama-test", "Test", window, cx, |h, _, cx| test_ollama(h, cx)));
    let answer = match &s.ollama {
        OllamaTest::Idle => None,
        OllamaTest::Testing => Some(note("Testing\u{2026}").into_any_element()),
        OllamaTest::Failed(e) => Some(error("ollama-error", e)),
        OllamaTest::Found(m) if m.is_empty() => Some(note("Ollama answered, but has no models yet (ollama pull \u{2026}).").into_any_element()),
        OllamaTest::Found(m) => Some(note(format!("Ollama answered: {} model{}.", m.len(), if m.len() == 1 { "" } else { "s" })).into_any_element()),
    };
    let error_line = s.errors.get(&Field::OllamaHost).map(|e| error("ollama-host-error", e));
    let plain = plain_http(&asked).then(|| note(PLAIN_HTTP).debug_selector(|| "ollama-plain-http".into()).into_any_element());
    under(row(OLLAMA_ADDRESS, Some("Where Ollama runs: this Mac, or another computer on your network."), control), error_line.into_iter().chain(plain).chain(answer)).into_any_element()
}

/// The other AI app: its address, Test, Look on This Mac, how to start it.
fn local_address<H: SettingsHost>(s: &SettingsState, window: &Window, cx: &mut Context<H>) -> AnyElement {
    let control = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .min_w_0()
        .child(input(&s.local_field, 200., window, cx))
        .child(button(s, "local-test", "Test", window, cx, test_local));
    let look = div().flex().child(button(s, "local-look", "Look on This Mac", window, cx, |h, _, cx| look_on_this_mac(h, cx))).into_any_element();
    let answer = match &s.local {
        LocalTest::Idle => None,
        LocalTest::Looking => Some(note("Asking\u{2026}").into_any_element()),
        LocalTest::Failed(e) => Some(error("local-error", e)),
        LocalTest::Found(base, m) if m.is_empty() => Some(note(format!("{} answered, but has no model that can chat.", crate::local_ai::named(base))).into_any_element()),
        LocalTest::Found(base, m) => {
            Some(note(format!("{} answered: {} model{}. Choose one under Model.", crate::local_ai::named(base), m.len(), if m.len() == 1 { "" } else { "s" })).into_any_element())
        }
    };
    let error_line = s.errors.get(&Field::LocalHost).map(|e| error("local-host-error", e));
    let start = note(LOCAL_START).debug_selector(|| "local-start".into()).into_any_element();
    let room = note(LOCAL_ROOM).debug_selector(|| "local-room".into()).into_any_element();
    under(
        row_found("Address", crate::local_ai::ANY_NAME, Some("LM Studio, llama.cpp\u{2019}s server and the like, at an address on this Mac."), control),
        [look].into_iter().chain(error_line).chain(answer).chain([start, room]),
    )
    .debug_selector(|| "local-ai".into())
    .into_any_element()
}

/// The models found are the typed address's, not another's from before.
fn found_there(s: &SettingsState, cx: &App) -> bool {
    matches!(&s.local, LocalTest::Found(base, _) if crate::local_ai::check_address(s.local_field.read(cx).text()).as_ref() == Ok(base))
}

fn local_model<H: SettingsHost>(s: &SettingsState, window: &Window, cx: &mut Context<H>) -> AnyElement {
    let used = &s.values.local_model;
    let there = found_there(s, cx);
    let picks: Vec<Pick<H>> = match &s.local {
        _ if s.local_field.read(cx).text().trim().is_empty() => vec![Pick::said("local-no-address", "First give its address")],
        LocalTest::Found(..) if !there => vec![Pick::said("local-asking", "Asking\u{2026}")],
        LocalTest::Looking => vec![Pick::said("local-asking", "Asking\u{2026}")],
        LocalTest::Found(_, m) if m.is_empty() => vec![Pick::said("local-none", "No model there can chat")],
        LocalTest::Found(base, found) => found
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let (name, base) = (m.clone(), base.clone());
                Pick::new(format!("local-model-{i}"), m.clone(), m == used, move |h: &mut H, window: &mut Window, cx: &mut Context<H>| {
                    if change(h, Change::LocalHost(base.clone()), window, cx) {
                        change(h, Change::LocalModel(name.clone()), window, cx);
                    }
                })
            })
            .collect(),
        _ => vec![Pick::said("local-down", "Nothing answers at its address")],
    };
    let value = if used.is_empty() { "Choose\u{2026}".to_string() } else { used.clone() };
    let control = popup(s, "local-model", value, picks, |h, window, cx| {
        let typed = !h.settings().local_field.read(cx).text().trim().is_empty();
        if typed && !found_there(h.settings(), cx) && h.settings().local != LocalTest::Looking {
            test_local(h, window, cx)
        }
    }, window, cx);
    row_found("Model", crate::local_ai::ANY_NAME, None, control).into_any_element()
}

fn may_change<H: SettingsHost>(s: &SettingsState, window: &Window, cx: &mut Context<H>) -> AnyElement {
    use crate::settings::Trust;
    let control = choice(
        s,
        "trust",
        &[(Trust::ReadOnly, "Nothing", "trust-read-only"), (Trust::AskEach, "Ask each time", "trust-ask"), (Trust::EditsAllowed, "Edits", "trust-edits")],
        s.values.trust,
        window,
        cx,
        Change::Trust,
    );
    // Where a lock doesn't hold is a warning: on the page, not behind an ⓘ.
    under(
        row_found(
            "May change notes",
            &format!("What it may do. What the assistant may change\n{}", crate::ai_lock_ui::SETTINGS_NOTE),
            Some("It always asks before it deletes a note."),
            control,
        ),
        [note(crate::ai_lock_ui::SETTINGS_NOTE).debug_selector(|| "locks-note".into()).into_any_element()],
    )
    .into_any_element()
}

/// What sends what's said in Live: a pause, or his own press.
fn send_what_i_say<H: SettingsHost>(s: &SettingsState, window: &Window, cx: &mut Context<H>) -> AnyElement {
    use crate::live_pause::Pause;
    let now = s.values.live_pause;
    let pick = |id: &'static str, label: &'static str, p: Pause| {
        Pick::new(id, label, p == now, move |h: &mut H, window: &mut Window, cx: &mut Context<H>| {
            change(h, Change::LivePause(p), window, cx);
        })
    };
    let (by_hand, short, two, three) = ("When I press Send", "After 1.2 seconds of quiet", "After 2 seconds of quiet", "After 3 seconds of quiet");
    let picks = vec![
        pick("live-pause-send", by_hand, Pause::OnlyOnSend),
        Pick::rule(),
        pick("live-pause-1-2", short, Pause::Secs1_2),
        pick("live-pause-2", two, Pause::Secs2),
        pick("live-pause-3", three, Pause::Secs3),
    ];
    let value = match now {
        Pause::OnlyOnSend => by_hand,
        Pause::Secs1_2 => short,
        // (`WhenDone` is never this setting's.)
        Pause::Secs2 | Pause::WhenDone => two,
        Pause::Secs3 => three,
    };
    let about = if now == Pause::OnlyOnSend { SENDS_BY_HAND } else { SENDS_BY_ITSELF };
    let control = popup(s, "live-pause", value, picks, |_, _, _| {}, window, cx);
    // Found by its old name too, and by what it's about.
    row_found("Send what I say", "Live sends after a pause of. Live voice, pause, microphone", Some(about), control).into_any_element()
}

/// The web's two settings as one: off, asking first, or without asking.
fn web<H: SettingsHost>(s: &SettingsState, window: &Window, cx: &mut Context<H>) -> AnyElement {
    let v = &s.values;
    let full = if v.provider == Provider::Claude { WEB_ABOUT } else { WEB_ABOUT_OTHERS };
    let short = if v.provider == Provider::Claude { SHORT_WEB } else { SHORT_WEB_OTHERS };
    let on = |ask: bool| {
        move |h: &mut H, window: &mut Window, cx: &mut Context<H>| {
            // Whether it asks is stored first: web search never comes on
            // without asking when that wasn't what was chosen.
            if change(h, Change::WebAsk(ask), window, cx) {
                change(h, Change::WebSearch(true), window, cx);
            }
        }
    };
    let picks = vec![
        Pick::new("web-off", "Off", !v.web_search, |h, window, cx| {
            change(h, Change::WebSearch(false), window, cx);
        }),
        Pick::new("web-ask", "Ask before each search", v.web_search && v.web_ask, on(true)).detail("You see a search\u{2019}s exact words before it\u{2019}s sent."),
        Pick::new("web-on", "On, without asking", v.web_search && !v.web_ask, on(false)),
    ];
    let value = match (v.web_search, v.web_ask) {
        (false, _) => "Off",
        (true, true) => "Ask before each search",
        (true, false) => "On, without asking",
    };
    let control = popup(s, "web", value, picks, |_, _, _| {}, window, cx);
    row_info(s, "web", "Search the web", "Let the assistant search the web. Ask before each web search.", short, format!("{full} When it asks first: {WEB_ASK_ABOUT}"), control, window, cx).into_any_element()
}

fn from_iphone<H: SettingsHost>(h: &H, window: &Window, cx: &mut Context<H>) -> AnyElement {
    let s = h.settings();
    let label = "Use from my iPhone";
    let old = "Let my iPhone use this Mac\u{2019}s AI";
    if h.paired_phones().is_empty() {
        // Off, and greyed, until a phone is paired.
        return row_found(label, old, Some("Pair your iPhone first, in \u{201C}iPhone and sync\u{201D}."), switch_greyed("setting-relay", false)).into_any_element();
    }
    let control = switch(s, "setting-relay", crate::ai_relay::relay_shown_on(&s.values, true), window, cx, Change::Relay);
    row_info(s, "iphone", label, old, SHORT_IPHONE, IPHONE_ABOUT, control, window, cx).into_any_element()
}

/// The assistants that aren't set up yet, each with where the text goes.
/// Choosing one makes it the assistant; its own rows on the AI page are
/// where it's set up.
pub(super) fn setup<H: SettingsHost>(h: &H, window: &Window, cx: &mut Context<H>) -> Vec<AnyElement> {
    let s = h.settings();
    let left: Vec<_> = crate::assistants::rows(s.assistants_found).into_iter().filter(|r| !is_set_up(r.provider, s)).collect();
    if left.is_empty() {
        return vec![note("Every AI that Limaci can use is set up. Choose one under Assistant.").debug_selector(|| "setup-none".into()).into_any_element()];
    }
    let mut out = vec![note("Choose one to use it for your questions. What it needs, such as an address or a key, then shows on the AI page.").into_any_element()];
    let rows = left
        .into_iter()
        .map(|r| {
            let (p, key) = (r.provider, crate::assistants::key(r.provider));
            let choose = button(s, format!("setup-{key}"), "Choose", window, cx, move |h, window, cx| {
                if change(h, Change::Provider(p), window, cx) {
                    open_page(h, Section::Ai, None, window, cx);
                }
            });
            let words = if p == Provider::Local { "AI on this Mac" } else { "" };
            Some(row_found(r.name, words, Some(r.goes), choose).into_any_element())
        })
        .collect();
    out.extend(super::page(rows));
    out
}

pub(super) fn more<H: SettingsHost>(h: &H, window: &Window, cx: &mut Context<H>) -> Vec<AnyElement> {
    let s = h.settings();
    let v = &s.values;
    let mut rows: Vec<AnyElement> = Vec::new();
    let mut groups: Vec<(&'static str, usize)> = Vec::new();
    let mut add = |heading: &'static str, more: Vec<AnyElement>| {
        if !more.is_empty() {
            groups.push((heading, more.len()));
            rows.extend(more);
        }
    };
    add(
        "",
        match v.provider {
            Provider::Claude => vec![
                under(
                    row_found(EXACT, "Claude Code model", Some("Instead of one from the list, such as claude-haiku-5-5."), input(&s.claude_field, 260., window, cx)),
                    s.errors.get(&Field::ClaudeModel).map(|e| error("claude-model-error", e)),
                )
                .into_any_element(),
            ],
            Provider::OpenRouter => std::iter::once(openrouter_settings::exact_model(s, window, cx)).chain(openrouter_settings::more_rows(s, window, cx)).collect(),
            _ => vec![],
        },
    );
    let mut ollama = vec![ollama_address(s, window, cx)];
    ollama.extend((v.provider == Provider::Ollama).then(|| ollama_room(s, window, cx)));
    ollama.push(ollama_model(s, true, window, cx));
    add("Ollama", ollama);
    add("Voice", voice(s, window, cx));

    // Every tool, by its group; what a switch does over the first.
    let mut note_first = Some(note(TOOLS_NOTE).into_any_element());
    let tools = crate::ai_tools::all();
    for &g in crate::ai_tools::GROUPS.iter() {
        let mine: Vec<AnyElement> = tools
            .iter()
            .filter(|t| t.group == g)
            .map(|t| {
                let (name, on) = (t.name, !v.ai_tools_off.contains(t.name));
                let id = format!("setting-tool-{name}");
                // The web's come only with web search on.
                let waits = (crate::ai_tools::WEB.contains(&name) || [crate::web_finds::FIND, crate::web_finds::ADD].contains(&name)) && !v.web_search;
                let about = if waits { format!("{} {TOOLS_WEB_OFF}", t.about) } else { t.about.to_string() };
                let control = if waits { switch_greyed(id, on) } else { switch(s, id, on, window, cx, move |on| Change::AiTool(name, on)) };
                row_found(t.title, "Tools", Some(&about), control).when(waits, |d| d.text_color(color::muted_foreground())).into_any_element()
            })
            .collect();
        if !mine.is_empty() {
            add(tool_heading(g), note_first.take().into_iter().chain(mine).collect());
        }
    }
    if s.ai_look {
        add("While it works", look(s, window, cx));
    }
    // Last, and only when there are any.
    if let Some(list) = h.other_ai_changes(cx) {
        add(crate::ai_activity::HEADING, vec![list]);
    }
    regroup(rows.into_iter().map(Some).collect(), &groups)
}

/// The groups' names, said to be tools: they stand among other settings.
fn tool_heading(g: &'static str) -> &'static str {
    match g {
        "Reading notes" => "Tools: reading notes",
        "Changing notes" => "Tools: changing notes",
        "Drawings and pages" => "Tools: drawings and pages",
        "The app" => "Tools: the app",
        "The web" => "Tools: the web",
        "Other" => "Tools: other",
        g => g,
    }
}

fn voice<H: SettingsHost>(s: &SettingsState, window: &Window, cx: &mut Context<H>) -> Vec<AnyElement> {
    use crate::settings::{QuizLength, SpeechEngine, SpeechLanguage};
    use crate::voice_commands::Target;
    use learning_skills_speech::WhisperState;
    let v = &s.values;
    // Push-to-talk's key, as bound.
    let talk_key = crate::shortcuts::key_of_command("voice.push_to_talk", None, cx);
    let quiz = match crate::shortcuts::key_of(&crate::app::StopAi, cx) {
        Some(key) => format!("How many questions \u{201C}Quiz Me Out Loud\u{201D} asks. Say \u{201C}stop\u{201D} or press {key} to end it sooner."),
        None => "How many questions \u{201C}Quiz Me Out Loud\u{201D} asks. Say \u{201C}stop\u{201D} to end it sooner.".to_string(),
    };
    let language = match &talk_key {
        Some(key) => format!("The language the mic listens in: the dictation button, Live, the spoken quiz and {key}."),
        None => "The language the mic listens in: the dictation button, Live and the spoken quiz.".to_string(),
    };
    let talk = talk_key.map_or_else(|| "Push-to-talk".to_string(), |key| format!("Hold {key} to"));
    let whisper = crate::settings::whisper_state();
    let engine = match whisper {
        WhisperState::Ready => SHORT_ENGINE,
        WhisperState::Broken(_) => WHISPER_BROKEN,
        WhisperState::Missing if v.speech_engine == SpeechEngine::Whisper => WHISPER_GONE,
        WhisperState::Missing => NO_WHISPER,
    };
    let target = choice(s, "ptt-target", &[(Target::Ai, "Talk to the assistant", "ptt-target-ai"), (Target::Note, "Dictate into the note", "ptt-target-note")], v.ptt_target, window, cx, Change::PttTarget);
    let length = choice(
        s,
        "quiz-length",
        &[(QuizLength::Five, "5 questions", "quiz-length-5"), (QuizLength::Ten, "10 questions", "quiz-length-10"), (QuizLength::UntilStopped, "Until I stop", "quiz-length-until")],
        v.quiz_length,
        window,
        cx,
        Change::QuizLength,
    );
    let speech = choice(
        s,
        "speech-language",
        &[
            (SpeechLanguage::System, "Same as this Mac", "speech-language-system"),
            (SpeechLanguage::EnUs, "English (US)", "speech-language-en-us"),
            (SpeechLanguage::EnGb, "English (UK)", "speech-language-en-gb"),
            (SpeechLanguage::Nl, "Nederlands", "speech-language-nl"),
        ],
        v.speech_language,
        window,
        cx,
        Change::SpeechLanguage,
    );
    let picks = [(SpeechEngine::Mac, "The Mac\u{2019}s", "speech-engine-mac"), (SpeechEngine::Whisper, "Whisper", "speech-engine-whisper")].map(|(e, label, id)| {
        let on = v.speech_engine == e;
        if e == SpeechEngine::Whisper && whisper != WhisperState::Ready {
            return Pick { on, ..Pick::said(id, label) };
        }
        Pick::new(id, label, on, move |h: &mut H, window: &mut Window, cx: &mut Context<H>| {
            change(h, Change::SpeechEngine(e), window, cx);
        })
    });
    let chosen = if v.speech_engine == SpeechEngine::Whisper { "Whisper" } else { "The Mac\u{2019}s" };
    let recognition = popup(s, "speech-engine", chosen, picks.into(), |_, _, _| {}, window, cx);
    vec![
        row_found(&talk, "Voice, push-to-talk. Hold the keys while you speak. Dictated words go in the note at the cursor.", None, target).into_any_element(),
        row_found("Spoken quiz", &format!("Voice. {quiz}"), None, length).into_any_element(),
        row_found("Speech language", &format!("Voice. {language}"), None, speech).into_any_element(),
        under(
            row_info(s, "engine", "Speech recognition", "Voice", engine, ENGINE_ABOUT, recognition, window, cx),
            how_to_add_whisper(s, whisper, window, cx),
        )
        .into_any_element(),
    ]
}

/// Whisper's two files, to download in the browser: always this version
/// (`learning_skills_speech::WHISPER_MODELS`' sizes and sums are its own).
pub(crate) const WHISPER_MODEL_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-large-v3-turbo.bin";
pub(crate) const WHISPER_DETECTOR_URL: &str = "https://huggingface.co/ggml-org/whisper-vad/resolve/9ffd54a1e1ee413ddf265af9913beaf518d1639b/ggml-silero-v6.2.0.bin";

fn with_commas(n: u64) -> String {
    let digits = n.to_string();
    let first = digits.len() % 3;
    digits.char_indices().flat_map(|(i, c)| (i > 0 && i % 3 == first).then_some(',').into_iter().chain([c])).collect()
}

/// Under "Speech recognition" while Whisper's files aren't there (or not
/// whole): how to get them, and the folder they go in. The app downloads
/// nothing itself.
fn how_to_add_whisper<H: SettingsHost>(s: &SettingsState, whisper: learning_skills_speech::WhisperState, window: &Window, cx: &mut Context<H>) -> Vec<AnyElement> {
    use learning_skills_speech::{WHISPER_DETECTOR, WHISPER_MODELS, WhisperState};
    if whisper == WhisperState::Ready {
        return Vec::new();
    }
    let mut out = Vec::new();
    if let WhisperState::Broken(name) = whisper {
        let bytes = WHISPER_MODELS.iter().chain([&WHISPER_DETECTOR]).find(|f| f.name == name).map_or(0, |f| f.bytes);
        let words = format!("{name} is half downloaded, damaged or another kind of file (the right one has {} bytes). Download it again and put that in its place.", with_commas(bytes));
        out.push(note(words).debug_selector(|| "whisper-broken".into()).into_any_element());
    }
    let others = crate::settings::whisper_others();
    if let Some(first) = others.first() {
        let more = if others.len() > 1 { format!(" and {} more", others.len() - 1) } else { String::new() };
        let words = format!("Limaci can\u{2019}t use {first}{more} in that folder. It looks for {} and {}.", WHISPER_MODELS[0].name, WHISPER_DETECTOR.name);
        out.push(note(words).debug_selector(|| "whisper-others".into()).into_any_element());
    }
    let how = link(s, "whisper-how", "How to Add Whisper", window, cx, |h: &mut H, _, cx| {
        let s = h.settings_mut();
        s.whisper_steps = !s.whisper_steps;
        cx.notify();
    });
    let folder = link(s, "whisper-folder", "Open Folder", window, cx, |h: &mut H, _, cx| {
        let folder = crate::settings::whisper_folder();
        let made = std::fs::create_dir_all(&folder).is_ok();
        h.settings_mut().whisper_no_folder = !made;
        if made {
            h.open_file(&folder, cx);
        }
        cx.notify();
    });
    out.push(div().flex().gap(px(16.)).child(how).child(folder).into_any_element());
    if s.whisper_no_folder {
        out.push(error("whisper-no-folder", "Limaci couldn\u{2019}t make that folder. Is the disk full?"));
    }
    if s.whisper_steps {
        let step = |n: usize, words: &'static str, file: Option<AnyElement>| div().flex().flex_wrap().gap(px(4.)).child(note(format!("{n}. {words}"))).children(file);
        let model = link(s, "whisper-model-link", WHISPER_MODELS[0].name, window, cx, |_, _, cx| cx.open_url(WHISPER_MODEL_URL)).into_any_element();
        let detector = link(s, "whisper-detector-link", WHISPER_DETECTOR.name, window, cx, |_, _, cx| cx.open_url(WHISPER_DETECTOR_URL)).into_any_element();
        out.push(
            div()
                .debug_selector(|| "whisper-steps".into())
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(note("Do you have these two files already? Then copy them into the folder with Open Folder; you don\u{2019}t have to download anything. Other apps often use another kind of Whisper file, and those don\u{2019}t work in Limaci: the names must be exactly these."))
                .child(step(1, "Download the speech file (1.6 GB):", Some(model)))
                .child(step(2, "Download the small file that finds the speech (0.9 MB):", Some(detector)))
                .child(step(3, "Press Open Folder, and move both files into that folder.", None))
                .child(step(4, "Their names must be exactly as they are here. If your browser added something, such as \u{201C} 1\u{201D} or \u{201C}.txt\u{201D}, take it off.", None))
                .child(step(5, "Come back here and choose Whisper.", None))
                .child(note("The files come from the website Hugging Face. Like any website, it sees your internet address."))
                .into_any_element(),
        );
    }
    out
}

/// How its work looks: shown only to someone who changed one of these
/// before, so that they can change it back (`look_changed`).
fn look<H: SettingsHost>(s: &SettingsState, window: &Window, cx: &mut Context<H>) -> Vec<AnyElement> {
    use crate::live_steps::Look;
    let v = &s.values;
    let steps = choice(s, "steps-look", &[(Look::OneLine, "One line", "setting-steps-line"), (Look::LastThree, "Last three", "setting-steps-three")], v.steps_look, window, cx, Change::StepsLook);
    vec![
        row_found("Rings in the accent colour", "Look", Some("The rings beside Live, in your accent instead of their own colours."), switch(s, "setting-rings-accent", v.rings_accent, window, cx, Change::RingsAccent)).into_any_element(),
        row_found(
            "Show the AI\u{2019}s steps",
            "Look. One line under your message that says what it does now and ends as a short summary, or what it does now and its last two steps.",
            None,
            steps,
        )
        .into_any_element(),
    ]
}
