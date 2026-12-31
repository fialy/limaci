//! One Limaci at a time on a library. The app keeps every note in memory
//! and writes a changed one whole, so a second copy on the same notes (one
//! from the disk image beside the one in Applications, `open -n`) could put
//! old text over the first one's, or its new note over another. macOS only
//! stops a second start from the same place.
//!
//! What counts is the library, not the app's ID: the system's lock beside
//! it (`persistence::hold_app_lock`), so a test copy with its own notes
//! runs next to the real one. An app from before 1.0 opens without the
//! lock: this one doesn't start beside it, but can't stop it from being
//! opened later (`old_app::watch` looks for the one with the old ID).

use crate::persistence::NoLock;
use std::path::Path;
use std::time::Duration;

const TITLE: &str = "Limaci is already open";
const WORDS: &str = "Another Limaci, or an AI tool, is using your notes, so this one closes. Nothing has been changed. If you see no other Limaci, try again in a moment.";

/// For a copy that is quitting (a restart), or an AI tool call made while
/// the app was closed.
const WAIT: Duration = Duration::from_secs(5);

/// The library's lock, to hold as long as the app runs. With another copy
/// on the library: said, that one brought to the front, and the run ends.
/// `None`: the lock can't be made here, and macOS knows of no other copy;
/// the person still gets to their notes.
pub(crate) fn stop_beside_another(db: &Path) -> Option<std::fs::File> {
    match lock_or_refuse(db, WAIT, || !others().is_empty()) {
        Ok(lock) => lock,
        Err(()) => {
            eprintln!("learning-skills-app: {TITLE}: {WORDS}");
            if !crate::no_activate(std::env::var("LSKILLS_NO_ACTIVATE").ok().as_deref(), cfg!(debug_assertions), crate::sandbox::on()) {
                crate::old_app::say(TITLE, WORDS);
                show(&others());
            }
            std::process::exit(0);
        }
    }
}

/// `Err`: don't open. `other_copy` is asked only if there can be no lock.
fn lock_or_refuse(db: &Path, wait: Duration, other_copy: impl Fn() -> bool) -> Result<Option<std::fs::File>, ()> {
    match crate::mcp_bridge::hold_app_lock_waiting(db, wait) {
        Ok(f) => Ok(Some(f)),
        Err(NoLock::Held) => Err(()),
        Err(NoLock::Cant(e)) => {
            eprintln!("learning-skills-app: no lock for the library: {e}");
            if other_copy() { Err(()) } else { Ok(None) }
        }
    }
}

#[cfg(target_os = "macos")]
type App = objc2::rc::Retained<objc2_app_kit::NSRunningApplication>;

/// The other running apps with this one's ID (a plain binary has none).
#[cfg(target_os = "macos")]
fn others() -> Vec<App> {
    use objc2_app_kit::NSRunningApplication;
    let Some(id) = objc2_foundation::NSBundle::mainBundle().bundleIdentifier() else { return Vec::new() };
    let me = NSRunningApplication::currentApplication();
    NSRunningApplication::runningApplicationsWithBundleIdentifier(&id).to_vec().into_iter().filter(|a| *a != me).collect()
}

#[cfg(target_os = "macos")]
fn show(apps: &[App]) {
    if let Some(a) = apps.first() {
        a.activateWithOptions(objc2_app_kit::NSApplicationActivationOptions::ActivateAllWindows);
    }
}

#[cfg(not(target_os = "macos"))]
fn others() -> Vec<()> {
    Vec::new()
}

#[cfg(not(target_os = "macos"))]
fn show(_: &[()]) {}

#[cfg(test)]
#[path = "one_limaci_tests.rs"]
mod tests;
