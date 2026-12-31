//! The one list of assistants (local-ai.md §4): the same rows, in the
//! same order, in the panel before one is chosen (`ai_first`), in Settings
//! › AI and in the model menu. What's on this Mac first, then what goes over the
//! internet, each in alphabetical order; each says where the
//! text goes. No "recommended"; the marks are `ai_first::Mark`, and in
//! Settings only "Installed" where it's found.

use crate::app::Provider;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    OnThisMac,
    OverTheInternet,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub provider: Provider,
    pub name: &'static str,
    pub group: Group,
    /// Where the text goes.
    pub goes: &'static str,
    pub installed: bool,
}

/// Anthropic's page for training on personal plans.
pub const CLAUDE_PRIVACY_URL: &str = "https://claude.ai/settings/data-privacy-controls";
pub const CLAUDE_TRAINING: &str = "On personal Claude plans, chats may be used for training unless you turn that off.";
/// Claude Code not signed in: above the others that are set up.
pub const OTHERS_READY: &str = "Or use an assistant that\u{2019}s set up:";
/// Claude Code not signed in, and no other set up.
pub const OTHERS_IN_SETTINGS: &str = "Other assistants are in Settings \u{2192} AI.";

/// What's found on this Mac, looked for in files only (no program run,
/// nothing asked over the network), so it's quick enough to draw.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Found {
    pub claude: bool,
    pub ollama: bool,
    pub local: bool,
}

pub fn found() -> Found {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    let path = std::env::var_os("PATH");
    Found {
        claude: crate::claude_bin::find_quick().is_some(),
        ollama: found_in(path.as_deref(), home.as_deref(), Path::new("/Applications"), &["ollama"], &["Ollama.app"]),
        local: found_in(path.as_deref(), home.as_deref(), Path::new("/Applications"), &["llama-server", "lms"], &["LM Studio.app"]),
    }
}

/// A program named one of `programs` in PATH's absolute folders or the
/// usual ones, or an app named one of `apps` in `applications` or
/// `~/Applications`.
pub(crate) fn found_in(path: Option<&std::ffi::OsStr>, home: Option<&Path>, applications: &Path, programs: &[&str], apps: &[&str]) -> bool {
    let mut dirs: Vec<std::path::PathBuf> = path.into_iter().flat_map(std::env::split_paths).filter(|d| d.is_absolute()).collect();
    dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(std::path::PathBuf::from));
    let program = dirs.iter().any(|d| programs.iter().any(|p| d.join(p).is_file()));
    let mut app_dirs = vec![applications.to_path_buf()];
    app_dirs.extend(home.map(|h| h.join("Applications")));
    program || app_dirs.iter().any(|d| apps.iter().any(|a| d.join(a).is_dir()))
}

/// The rows, in their order.
pub fn rows(found: Found) -> Vec<Row> {
    let mut rows = vec![
        Row {
            provider: Provider::Claude,
            name: "Claude Code",
            group: Group::OverTheInternet,
            goes: "The program is on this Mac; your text goes to Anthropic.",
            installed: found.claude,
        },
        Row {
            provider: Provider::Ollama,
            name: "Ollama",
            group: Group::OnThisMac,
            goes: "Your text stays on this Mac. With one of Ollama\u{2019}s cloud models, it goes to Ollama.",
            installed: found.ollama,
        },
        Row {
            provider: Provider::Local,
            name: crate::local_ai::ANY_NAME,
            group: Group::OnThisMac,
            goes: "LM Studio, llama.cpp or another program you run: your text goes to it, on this Mac.",
            installed: found.local,
        },
        // Nothing to install: the person's own key.
        Row {
            provider: Provider::OpenRouter,
            name: "OpenRouter",
            group: Group::OverTheInternet,
            goes: "Your text goes to OpenRouter, and from there to the model\u{2019}s host.",
            installed: false,
        },
        // A later assistant goes here, as one more `Row`; the order below
        // is by name. Limaci's own (paid, nothing to set up) is hidden
        // until its server says it's on: that answer belongs in `Found`,
        // and without it there's no row, in any of the lists. `others_ready`
        // and `key` don't compile until they name it too.
    ];
    rows.sort_by_key(|r| (r.group, r.name.to_lowercase()));
    rows
}

/// The assistants other than Claude Code that are set up, in the list's
/// order: Ollama and the AI on this Mac when found, OpenRouter with a key.
pub fn others_ready(found: Found, openrouter_key: bool) -> Vec<Row> {
    rows(found)
        .into_iter()
        .filter(|r| match r.provider {
            Provider::Ollama | Provider::Local => r.installed,
            Provider::OpenRouter => openrouter_key,
            Provider::Claude | Provider::Nobody => false,
        })
        .collect()
}

/// The key a row's selector ends in, as it's saved.
pub fn key(p: Provider) -> &'static str {
    match p {
        Provider::Claude => "claude",
        Provider::Ollama => "ollama",
        Provider::Local => "local",
        Provider::Nobody => "none",
        Provider::OpenRouter => "openrouter",
    }
}

/// Where a file he hands the assistant goes (`ai_first`).
pub const FILES_GO: &str = "Files you hand the assistant stay on this Mac; what it reads from them goes where your text goes.";

#[cfg(test)]
#[path = "assistants_tests.rs"]
pub(crate) mod app_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// On this Mac first, then over the internet; alphabetical in each.
    /// The ones that are set up, in the list's order: Ollama and the AI
    /// on this Mac when found, OpenRouter with a key; never Claude Code.
    #[test]
    fn the_others_are_the_ones_set_up() {
        let names = |f: Found, key: bool| others_ready(f, key).iter().map(|r| r.provider).collect::<Vec<_>>();
        assert_eq!(names(Found { claude: true, ollama: false, local: false }, false), vec![]);
        assert_eq!(names(Found { claude: true, ollama: true, local: false }, false), vec![Provider::Ollama]);
        assert_eq!(names(Found { claude: true, ollama: true, local: true }, false), vec![Provider::Ollama, Provider::Local]);
        assert_eq!(names(Found { claude: true, ollama: true, local: false }, true), vec![Provider::Ollama, Provider::OpenRouter]);
    }

    /// The not-signed-in card promises nothing not built: no own key.
    #[test]
    fn the_signed_out_words_offer_no_key() {
        for w in [OTHERS_READY, OTHERS_IN_SETTINGS] {
            assert!(!w.to_lowercase().contains("key"), "{w}");
        }
    }

    #[test]
    fn the_order_favours_nobody() {
        let r = rows(Found::default());
        let order: Vec<_> = r.iter().map(|r| (r.group, r.name)).collect();
        // OpenRouter is never "installed".
        let want = [(Group::OnThisMac, "Ollama"), (Group::OnThisMac, "Other AI app"), (Group::OverTheInternet, "Claude Code"), (Group::OverTheInternet, "OpenRouter")];
        assert_eq!(order, want);
        assert!(r.iter().all(|r| !r.installed && !r.goes.is_empty()));
        // Installed changes nothing in the order.
        let all = rows(Found { claude: true, ollama: true, local: true });
        assert_eq!(all.iter().map(|r| r.provider).collect::<Vec<_>>(), r.iter().map(|r| r.provider).collect::<Vec<_>>());
        assert!(all.iter().all(|r| r.installed || r.name == "OpenRouter"));
    }

    #[test]
    fn found_looks_in_the_path_and_the_applications() {
        let dir = std::env::temp_dir().join(format!("lsk-assistants-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        struct Gone(std::path::PathBuf);
        impl Drop for Gone {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let t = Gone(dir);
        let t = &t;
        let bin = t.0.join("bin");
        let apps = t.0.as_path().join("Apps");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&apps).unwrap();
        let path = std::ffi::OsString::from(format!("{}:relative", bin.display()));
        let f = |progs: &[&str], a: &[&str]| found_in(Some(&path), Some(t.0.as_path()), &apps, progs, a);
        assert!(!f(&["zz-none"], &["Zz None.app"]));
        std::fs::write(bin.join("zz-prog"), "").unwrap();
        assert!(f(&["zz-prog"], &[]));
        std::fs::create_dir(apps.join("Zz.app")).unwrap();
        assert!(f(&[], &["Zz.app"]));
        std::fs::create_dir_all(t.0.as_path().join("Applications/Mine.app")).unwrap();
        assert!(f(&[], &["Mine.app"]), "~/Applications too");
    }
}
