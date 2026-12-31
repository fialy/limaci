//! Where the text goes, said once for each AI (the owner, 2026-12-31):
//! above the message field until the first message has gone to that AI, and
//! again when it would go somewhere else with the same one (Ollama here, in
//! its cloud, at another address). Settings › AI says it all the time.
//!
//! Kept per AI in `meta`, on this Mac only: the place it was said of. What
//! can't be read counts as not said yet.

use crate::app::Provider;
use crate::ollama_where::Goes;

/// Then the AI's key (`assistants::key`).
const KEY: &str = "ai.where_said.";
const HERE: &str = "here";
const CLOUD: &str = "cloud";
const UNTOLD: &str = "untold";

/// A place in a word or an address, and Ollama's model with it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Place {
    place: String,
    model: String,
}

impl Place {
    /// `p`'s as it's set now.
    fn now(p: Provider) -> Place {
        let of = |place: &str| Place { place: place.into(), model: String::new() };
        match p {
            Provider::Claude => of("anthropic"),
            Provider::OpenRouter => of("openrouter"),
            Provider::Local | Provider::Nobody => of(HERE),
            Provider::Ollama => {
                let (host, model) = crate::ollama_where::target();
                let place = match crate::ollama_where::goes() {
                    Goes::Here => HERE.into(),
                    Goes::Cloud => CLOUD.into(),
                    Goes::Untold => UNTOLD.into(),
                    Goes::Address => format!("at {host}"),
                };
                Place { place, model }
            }
        }
    }

    fn saved(p: Provider) -> Option<Place> {
        let mut v = None;
        crate::persistence::with_conn(|c| v = learning_skills_store::read_meta_in(c, &key(p)));
        let v = v?;
        let (place, model) = v.split_once('\t').unwrap_or((&v, ""));
        Some(Place { place: place.into(), model: model.into() })
    }

    /// Whether what was said of this place still holds for `now`.
    fn covers(&self, now: &Place) -> bool {
        match (self.place.as_str(), now.place.as_str()) {
            (a, b) if a == b => true,
            // "Stays on this Mac, except with cloud models" was said.
            (UNTOLD, HERE) => true,
            // Ollama hasn't answered yet, since the app began: the same
            // model is where it was.
            (HERE | CLOUD, UNTOLD) => self.model == now.model,
            _ => false,
        }
    }
}

fn key(p: Provider) -> String {
    format!("{KEY}{}", crate::assistants::key(p))
}

/// Not said yet of where `p` would send it now.
pub fn to_say(p: Provider) -> bool {
    p != Provider::Nobody && !Place::saved(p).is_some_and(|s| s.covers(&Place::now(p)))
}

/// A message is on its way to `p`: it was said above the field till now.
pub fn sent_to(p: Provider) {
    // (A test without a folder of its own keeps nothing.)
    #[cfg(test)]
    if !crate::persistence::has_test_dir() {
        return;
    }
    let (now, saved) = (Place::now(p), Place::saved(p));
    // Before Ollama has answered: what's kept says it better.
    if now.place == UNTOLD && saved.as_ref().is_some_and(|s| s.covers(&now)) {
        return;
    }
    if p != Provider::Nobody && saved.as_ref() != Some(&now) {
        crate::persistence::write_meta(&key(p), &format!("{}\t{}", now.place, now.model));
    }
}

#[cfg(test)]
#[path = "where_goes_tests.rs"]
mod tests;
