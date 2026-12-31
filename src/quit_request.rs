//! macOS asks the app to quit: Quit in the Dock's menu, logging out, a
//! restart. GPUI gives no answer (`applicationShouldTerminate:`), so macOS
//! would end the app without the question about notes that couldn't be
//! saved (`save_health`). This adds the answer to GPUI's own class: "now"
//! unless a save has failed (tried first, with a title half typed); then "not now", and Quit goes ⌘Q's way. A
//! logout stops there, as with any app that asks; it's made again after.

use gpui::App;
use std::cell::{Cell, RefCell};
use std::time::Duration;

thread_local! {
    /// To `listen`'s task: Quit was asked for.
    static ASK: RefCell<Option<async_channel::Sender<()>>> = const { RefCell::new(None) };
    /// The app itself quits: everything's asked.
    static LEAVING: Cell<bool> = const { Cell::new(false) };
    /// A note's title is half typed: it's saved only as the app ends.
    static TITLE_TYPED: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn title_typed(on: bool) {
    TITLE_TYPED.set(on);
}

/// How long the app's own quit may take to reach `may_quit`.
const LEAVES_IN: Duration = Duration::from_secs(1);

/// Quits, with nothing left to ask. macOS drops it while a window has a
/// question open (`terminate:` with a sheet): the app goes on, and the next
/// quit is asked about again.
pub(crate) fn leave(cx: &mut App) {
    LEAVING.set(true);
    cx.quit();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(LEAVES_IN).await;
        LEAVING.set(false);
    })
    .detach();
}

/// Whether macOS may end the app now. Never "no" without somebody to ask.
fn may_quit() -> bool {
    if LEAVING.get() {
        return true;
    }
    // The title's own save may be the first to fail: tried while it can
    // still be asked about.
    if TITLE_TYPED.get() {
        crate::persistence::takes_a_save();
    }
    if crate::persistence::save_failure().is_none() {
        return true;
    }
    // Full: it's being asked already.
    ASK.with_borrow(|a| a.as_ref().is_none_or(|a| matches!(a.try_send(()), Err(async_channel::TrySendError::Closed(_)))))
}

/// While the app runs. `quiet`: a test run stays behind.
pub(crate) fn listen(quiet: bool, cx: &mut App) {
    let (tx, asked) = async_channel::bounded(1);
    ASK.set(Some(tx));
    LEAVING.set(false);
    cx.spawn(async move |cx| {
        while asked.recv().await.is_ok() {
            cx.update(|cx| {
                // It's asked from outside the app: the question has to be seen.
                if !quiet {
                    cx.activate(true);
                    if let Some(w) = cx.windows().into_iter().find_map(|w| w.downcast::<crate::app::Workspace>()) {
                        let _ = w.update(cx, |_, window, _| window.activate_window());
                    }
                }
                crate::save_health::quit(cx);
            });
        }
    })
    .detach();
}

/// Adds the answer. Before the app runs: AppKit may look only then at what
/// its delegate can do. Where the class is missing or has an answer of its
/// own, all stays as it was.
#[cfg(target_os = "macos")]
pub(crate) fn install() {
    use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
    use objc2_app_kit::NSApplicationTerminateReply as Reply;

    extern "C-unwind" fn should_terminate(_: &AnyObject, _: Sel, _: *mut AnyObject) -> Reply {
        if may_quit() { Reply::TerminateNow } else { Reply::TerminateCancel }
    }
    let Some(class) = AnyClass::get(c"GPUIApplicationDelegate") else { return };
    let answer: extern "C-unwind" fn(&'static AnyObject, Sel, *mut AnyObject) -> Reply = should_terminate;
    // SAFETY: a registered class, and a function with the method's own
    // signature: NSUInteger (Q) from self, the selector and an object.
    // `class_addMethod` never replaces one that's there.
    unsafe {
        let imp = std::mem::transmute::<extern "C-unwind" fn(&'static AnyObject, Sel, *mut AnyObject) -> Reply, Imp>(answer);
        objc2::ffi::class_addMethod(std::ptr::from_ref(class).cast_mut(), objc2::sel!(applicationShouldTerminate:), imp, c"Q@:@".as_ptr());
    }
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn install() {}

/// Tests: macOS's question, put to GPUI's class as AppKit does.
#[cfg(all(test, target_os = "macos"))]
pub(crate) fn macos_asks() -> bool {
    use objc2::{msg_send, rc::Retained, runtime::{AnyClass, AnyObject}};
    use objc2_app_kit::NSApplicationTerminateReply as Reply;
    let class = AnyClass::get(c"GPUIApplicationDelegate").expect("GPUI's delegate");
    // SAFETY: an NSResponder of GPUI's; the answer doesn't touch it.
    let r: Reply = unsafe {
        let d: Retained<AnyObject> = msg_send![class, new];
        msg_send![&*d, applicationShouldTerminate: std::ptr::null_mut::<AnyObject>()]
    };
    r == Reply::TerminateNow
}
