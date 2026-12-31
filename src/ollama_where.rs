//! Whether Ollama, as it's set now, answers on this Mac: its address is
//! this Mac's, and the model isn't one of Ollama's cloud models. For the
//! notice above the message field (`chat_lines`).

use crate::settings::{AI_OLLAMA_HOST_KEY, AI_OLLAMA_MODEL_KEY, OllamaEnv, OllamaModel, Settings};
use learning_skills_store::read_meta_in;
use std::collections::HashMap;
use std::sync::Mutex;

/// What Ollama has said of its models while the app runs: by address and
/// name, whether it's a cloud model. In memory only.
static SAID: Mutex<Option<HashMap<(String, String), bool>>> = Mutex::new(None);

fn key(host: &str, model: &str) -> (String, String) {
    // (To Ollama, capitals make no other name.)
    let model = model.trim().to_ascii_lowercase();
    let full = if model.contains(':') { model } else { format!("{model}:latest") };
    (host.trim_end_matches('/').to_string(), full)
}

/// Ollama at `host` said this of its models.
pub(crate) fn said(host: &str, models: &[OllamaModel]) {
    let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
    said.get_or_insert_default().extend(models.iter().map(|m| (key(host, &m.name), m.cloud)));
}

/// Where a question goes with Ollama as it's set now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Goes {
    /// It stays on this Mac.
    Here,
    /// To Ollama: one of its cloud models.
    Cloud,
    /// To another computer, by the address.
    Address,
    /// Ollama hasn't said what the model is.
    Untold,
}

/// For words on the screen. The model it starts with is one that's
/// downloaded, so for that one nothing needs asking.
pub(crate) fn goes() -> Goes {
    let (host, model) = target();
    if !crate::helper_check::is_local(&host) {
        return Goes::Address;
    }
    match of(&host, &model) {
        Some(true) => Goes::Here,
        Some(false) => Goes::Cloud,
        None if model.trim() == crate::ollama::DEFAULT_MODEL => Goes::Here,
        None => Goes::Untold,
    }
}

/// The address and the model, as set.
pub(crate) fn target() -> (String, String) {
    let mut s = Settings::default();
    // (Asked as the panel is drawn: the open connection, two short reads.)
    crate::persistence::with_conn(|c| {
        s.ollama_host = read_meta_in(c, AI_OLLAMA_HOST_KEY).unwrap_or_default();
        s.ollama_model = read_meta_in(c, AI_OLLAMA_MODEL_KEY).unwrap_or_default();
    });
    let env = OllamaEnv::read();
    (env.host(&s), env.model(&s))
}

/// `None`: it can't be told (Ollama hasn't been asked, or hasn't answered).
pub(crate) fn on_this_mac() -> Option<bool> {
    let (host, model) = target();
    of(&host, &model)
}

fn of(host: &str, model: &str) -> Option<bool> {
    if !crate::helper_check::is_local(host) || ["-cloud", ":cloud"].iter().any(|end| model.trim().to_ascii_lowercase().ends_with(end)) {
        return Some(false);
    }
    let said = SAID.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(&key(host, model)).copied());
    // Tests have no Ollama to ask: here, unless one is about not knowing.
    #[cfg(test)]
    let said = said.or_else(|| (!UNTOLD.with(|u| u.get())).then_some(false));
    said.map(|cloud| !cloud)
}

#[cfg(test)]
thread_local! {
    pub(crate) static UNTOLD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
