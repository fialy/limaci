//! Which model Claude Code answers with, and how much it thinks: chosen in
//! the AI panel's model menu (the model) and in Settings › AI (both).
//! Nothing chosen is Claude Code's own choice, and then the app says
//! nothing about either, as before there was a choice.
//!
//! The names are Claude Code's own (code.claude.com/docs/en/model-config
//! and cli-reference, read 2026-12-29): `--model` takes the short names
//! `haiku`, `sonnet` and `opus`, each its newest, or a model's full name;
//! `--effort` takes `low`, `medium` and `high`. Both count for one run.
//! A level a model doesn't have is lowered by Claude Code itself.

use std::process::Command;

/// The short names offered, and how they're shown.
pub const SHORT: &[(&str, &str)] = &[("haiku", "Haiku"), ("sonnet", "Sonnet"), ("opus", "Opus")];
/// Nothing chosen, in the menu and in Settings.
pub const OWN: &str = "Claude Code\u{2019}s own choice";
/// The efforts offered: as saved, as shown, and the button's id.
pub const EFFORTS: &[(&str, &str, &str)] = &[
    ("", "Default", "claude-effort-default"),
    ("low", "Low", "claude-effort-low"),
    ("medium", "Medium", "claude-effort-medium"),
    ("high", "High", "claude-effort-high"),
];

/// What's chosen; empty: Claude Code's own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choice {
    pub model: String,
    pub effort: String,
}

impl Choice {
    pub fn is_own(&self) -> bool {
        self.model.is_empty() && self.effort.is_empty()
    }
}

/// As saved now. (The settings are checked as they're read.)
pub fn now() -> Choice {
    let s = crate::persistence::open().map(|c| crate::settings::Settings::load_in(&c)).unwrap_or_default();
    Choice { model: s.claude_model, effort: s.claude_effort }
}

/// Says `c` to a run of Claude Code; nothing for what isn't chosen.
pub fn add(cmd: &mut Command, c: &Choice) {
    if !c.model.is_empty() {
        cmd.args(["--model", &c.model]);
    }
    if !c.effort.is_empty() {
        cmd.args(["--effort", &c.effort]);
    }
}

/// A model's name as typed: a short name or a full one, also a cloud
/// provider's (`us.anthropic.claude-…-v1:0`) or one with `[1m]`. It's one
/// argument of a command, so it starts with a letter or a digit: never an
/// option. Empty is Claude Code's own choice.
pub fn check(s: &str) -> Result<String, String> {
    let s = s.trim();
    let ok = s.len() <= 200
        && s.chars().next().is_none_or(|c| c.is_ascii_alphanumeric())
        && s.chars().all(|c| c.is_ascii_alphanumeric() || "-._:/@[]".contains(c));
    if ok { Ok(s.to_string()) } else { Err("A model name looks like claude-haiku-5-5: letters, digits and dashes, no spaces.".into()) }
}

/// The effort as saved, if it's one offered.
pub fn check_effort(s: &str) -> &'static str {
    EFFORTS.iter().map(|e| e.0).find(|e| *e == s).unwrap_or("")
}

/// A chosen model's name to show: "Haiku", or for a full name what
/// `answered` makes of it.
pub fn label(model: &str) -> String {
    SHORT.iter().find(|m| m.0 == model).map_or_else(|| answered(model), |m| m.1.to_string())
}

/// A full name as the stream gives it, for people: `claude-haiku-5-5` and
/// `us.anthropic.claude-haiku-5-5-20261007-v1:0` are "Haiku 5.5". One it
/// can't read stays as it is.
pub fn answered(id: &str) -> String {
    let read = || {
        let rest = id.split("claude-").nth(1)?.split(['[', '@', ':']).next()?;
        let mut parts = rest.split('-');
        let family = parts.next().filter(|f| !f.is_empty() && f.chars().all(|c| c.is_ascii_lowercase()))?;
        let version: Vec<&str> = parts.take_while(|p| p.len() <= 2 && p.chars().all(|c| c.is_ascii_digit())).collect();
        if version.is_empty() {
            return None;
        }
        let (first, more) = family.split_at(1);
        Some(format!("{}{more} {}", first.to_uppercase(), version.join(".")))
    };
    read().unwrap_or_else(|| id.to_string())
}

/// The model that wrote an `assistant` line of the stream. Not a subagent's,
/// and not Claude Code's own words (`<synthetic>`, an error).
pub fn of_line(v: &serde_json::Value) -> Option<&str> {
    if v.get("type")?.as_str()? != "assistant" || v.get("parent_tool_use_id").is_some_and(|p| !p.is_null()) {
        return None;
    }
    v.get("message")?.get("model")?.as_str().filter(|m| !m.is_empty() && !m.starts_with('<'))
}

/// Another model wrote the answer than the one chosen: Claude Code does
/// that when an account hasn't got it, or its limit is reached. Only said
/// when both names can be read (a cloud provider's own can hide it).
fn another(answered_by: &str, chosen: &str) -> bool {
    let chosen = chosen.split('[').next().unwrap_or_default();
    if chosen.is_empty() || !answered_by.contains("claude") {
        return false;
    }
    // Its family is enough: a short name is the newest of its kind.
    if SHORT.iter().any(|m| m.0 == chosen) {
        return !answered_by.contains(chosen);
    }
    let (a, c) = (answered(answered_by), answered(chosen));
    // `claude-opus-4-0` is Opus 4.
    let plain = |s: &str| s.strip_suffix(".0").unwrap_or(s).to_string();
    a != answered_by && c != chosen && plain(&a) != plain(&c)
}

/// Under an answer, only when it wasn't the chosen model that wrote it: the
/// name alone is on the button beside the message field already (owner,
/// 2026-12-30).
pub fn under(answered_by: &str, c: &Choice) -> Option<String> {
    another(answered_by, &c.model).then(|| format!("You chose {}, but {} answered", label(&c.model), answered(answered_by)))
}

#[cfg(test)]
#[path = "claude_model_tests.rs"]
mod tests;
