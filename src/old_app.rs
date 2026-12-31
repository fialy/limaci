//! The app under its first ID (`OLD_APP_ID`) uses the same notes:
//! two apps open at once would each hold a copy of them, and the one that
//! saves last could put old text over the other's. The old app can't look
//! for this one, so this one looks for it: it doesn't start beside it, and
//! closes when it's opened later.

/// The ID the Mac app had before `APP_ID`.
pub(crate) const OLD_APP_ID: &str = "io.github.fialy.robora";

const TITLE: &str = "Quit the old Limaci first";
const WORDS: &str = "An older Limaci is open, and it uses the same notes. Quit it, then open this one again. Nothing has been changed.";

const OPENED: &str = "The old Limaci was opened";
const CLOSES: &str = "It uses the same notes, so this one closes now. Use only one of them.";
/// How often a running app looks for the old one.
const EVERY: std::time::Duration = std::time::Duration::from_secs(2);

/// While the app runs: the old one opened after it. What's typed is saved,
/// it's said, and this one quits (a sheet keeps the keys till then).
pub(crate) fn watch(cx: &mut gpui::App) {
    if crate::sandbox::on() {
        return;
    }
    cx.spawn(async move |cx| {
        // Again after a Cancel in Quit's own question (words not saved).
        loop {
            cx.background_executor().timer(EVERY).await;
            if !refuses(false, running) {
                continue;
            }
            let asked = cx.update(|cx| {
                // The old one is in front: this has to be seen.
                cx.activate(true);
                let w = cx.windows().into_iter().find_map(|w| w.downcast::<crate::app::Workspace>())?;
                w.update(cx, |ws, window, cx| {
                    ws.save_current(cx);
                    window.activate_window();
                    window.prompt(gpui::PromptLevel::Warning, OPENED, Some(CLOSES), &[gpui::PromptButton::ok("Quit")], cx)
                })
                .ok()
            });
            if let Some(answer) = asked {
                let _ = answer.await;
            }
            cx.update(crate::save_health::quit);
        }
    })
    .detach();
}

/// Whether not to start: the old app runs, and this run uses its notes (a
/// throwaway run has its own).
fn refuses(throwaway: bool, running: impl Fn(&str) -> bool) -> bool {
    !throwaway && running(OLD_APP_ID)
}

/// At launch, before the library is opened: beside the old app, say so and
/// end the run.
pub(crate) fn stop_beside_it() {
    if refuses(crate::sandbox::on(), running) {
        eprintln!("learning-skills-app: {TITLE}: {WORDS}");
        say(TITLE, WORDS);
        std::process::exit(0);
    }
}

#[cfg(target_os = "macos")]
fn running(id: &str) -> bool {
    use objc2_app_kit::NSRunningApplication;
    use objc2_foundation::NSString;
    !NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(id)).is_empty()
}

/// `words` under `title`, in a window of macOS's own, until it's read:
/// there's no window of the app's yet.
#[cfg(target_os = "macos")]
pub(crate) fn say(title: &str, words: &str) {
    use objc2_app_kit::{NSAlert, NSApplication, NSApplicationActivationPolicy};
    use objc2_foundation::{MainThreadMarker, NSString};
    let Some(mtm) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(title));
    alert.setInformativeText(&NSString::from_str(words));
    alert.runModal();
}

#[cfg(not(target_os = "macos"))]
fn running(_: &str) -> bool {
    false
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn say(_: &str, _: &str) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_doesnt_start_beside_the_old_app_only_with_its_notes() {
        assert_ne!(OLD_APP_ID, crate::APP_ID);
        let old = |id: &str| id == "io.github.fialy.robora";
        assert!(refuses(false, old));
        assert!(!refuses(true, old), "a throwaway run has its own notes");
        assert!(!refuses(false, |id| id == crate::APP_ID), "itself isn't the old one");
        assert!(!refuses(false, |_| false));
    }

    /// macOS is really asked: the Finder always runs.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_running_app_is_found_by_its_id() {
        assert!(running("com.apple.finder"));
        assert!(!running("com.limaci.no-such-app"));
    }
}
