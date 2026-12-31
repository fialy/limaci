//! Syncing this Mac's notes through the account's server instead of over
//! Wi-Fi: the move there, the rounds, the way back, and signing out or
//! deleting the account. The screens are `account_page`.
//!
//! Which of the two it is, the notes file says (`hub::moving`), never the
//! sign-in: signed out, a Mac that moved stays shut to the Wi-Fi until the
//! person signs in again or says the account is gone.
//!
//! One of it for the app (`Shared::account_sync`). Everything that waits on
//! the network or the disk runs on the background executor, on a
//! connection of its own.

use crate::account_client::{self, AccountState};
use crate::app::Workspace;
use crate::packs_ui::{Backend, backend, set_account};
use crate::persistence;
use gpui::{App, AppContext, AsyncApp, Context, EntityId, Global, Task};
use learning_skills_hub::back::{self, Way as BackWay};
use learning_skills_hub::moving::{self, State};
use learning_skills_net::account::{DeviceInfo, Deletion};
use learning_skills_net::move_library::{self, MoveError, Progress};
use learning_skills_net::{HttpTransport, go_back};
use learning_skills_store::{assets, log};
use learning_skills_sync::{SyncError, TransportError};
use rusqlite::Connection;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// How often the Mac asks the server for changes; after a round that
/// failed, longer each time.
const EVERY: Duration = Duration::from_secs(10);
const LONGEST: Duration = Duration::from_secs(120);

/// Where this Mac's notes sync.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    /// This Mac is the hub, over Wi-Fi.
    #[default]
    Wifi,
    /// On the way to the account: no hub takes changes.
    Moving,
    /// The account's server.
    Account,
    /// On the way back here.
    Returning,
}

/// From the notes file. One that can't be read: `None`, and nothing syncs.
pub fn place_in(conn: &Connection) -> Option<Place> {
    let (state, way) = (moving::state(conn).ok()?.0, back::under_way(conn).ok()?);
    Some(match (state, way) {
        (State::Serving, _) => Place::Wifi,
        (State::Moving, _) => Place::Moving,
        (State::Moved, Some(BackWay::Copying)) => Place::Returning,
        (State::Moved, _) => Place::Account,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    There,
    Back,
}

/// A move under way, or stopped.
#[derive(Clone, Debug)]
pub struct Job {
    pub way: Way,
    pub done: usize,
    pub total: usize,
    /// Why it stopped; `None` while it runs.
    pub stopped: Option<String>,
    /// Being given up: the server is asked, and nothing else begins.
    pub cancelling: bool,
    /// Nobody pressed for it: the app opened again, or this Mac signed in
    /// again, and the move went on. How it ends is said.
    by_itself: bool,
    stop: Arc<AtomicBool>,
}

/// How a move to the account ended that went on by itself, until it's read.
/// (One that stopped is a `Job` still, and says why.)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    /// The account has the notes.
    Done,
    /// It has, though Cancel was pressed: that came too late.
    TooLate,
    /// The server takes them only with a new code from the email.
    NeedsCode,
}

#[derive(Default)]
pub struct AccountSync {
    pub place: Place,
    /// Cancel was pressed for the move there, and the server hasn't
    /// answered: it's never gone on with, only given up.
    pub cancelled: bool,
    /// The same for the way back, or it was given up as it couldn't go on:
    /// until the server has heard, the account takes nothing from any
    /// device. Asked by itself (`ask_again`) until it has.
    pub back_cancelled: bool,
    /// Why going back couldn't be done, when that's what gave it up: said
    /// still once the server has heard.
    back_why: Option<String>,
    pub job: Option<Job>,
    /// When a round last finished (Unix seconds).
    pub synced_at: Option<i64>,
    /// Why the last one didn't.
    pub error: Option<String>,
    pub devices: Vec<DeviceInfo>,
    /// Used, and allowed, in bytes.
    pub storage: Option<(u64, u64)>,
    /// Files the notes name that aren't here, and a note that names each.
    pub files_missing: Vec<(String, Option<String>)>,
    /// The notes are here again, and the server hasn't heard: every other
    /// device waits for that.
    pub untold: bool,
    /// They are, and the account isn't shut for it, so the other devices
    /// may sync with it: the server says so, once asked.
    pub open_again: bool,
    /// The server asked for a code from the email before it takes these
    /// notes again, as they went back to this Mac: the page has the field.
    pub needs_code: bool,
    /// A page of its own says it.
    pub ended: Option<Ended>,
    /// Why going back, or there again, didn't begin, for the page.
    pub said: Option<String>,
    /// The code typed for the move under way, for Try Again: it may have
    /// stopped before the server was asked. Never on the disk, nor in
    /// `Job`, which can be printed.
    code: Option<(Way, String)>,
    pub(crate) syncing: bool,
    again: bool,
    /// The wait after the last round.
    wait: Duration,
    ticker: Option<Task<()>>,
    telling: Option<Task<()>>,
    /// The next time the server is asked to give the way back up, and the
    /// wait before it.
    asking: Option<Task<()>>,
    ask_wait: Duration,
    /// How many are at it to make this Mac the hub again because the
    /// account is gone: no round beside that.
    leaving: usize,
}

impl AccountSync {
    /// Another account may be next: what was said and typed was for this one.
    fn next_account(&mut self) {
        (self.code, self.needs_code, self.said, self.back_why, self.open_again, self.ended) = (None, false, None, None, false, None);
    }

    /// A move runs, or the account is being left: no round beside it.
    /// (Stopped, the notes sync where they are.)
    pub(crate) fn busy(&self) -> bool {
        self.leaving > 0 || self.job.as_ref().is_some_and(Job::at_work)
    }

    /// The job whose `stop` this is, if it's still the one.
    fn job_of(&mut self, stop: &Arc<AtomicBool>) -> Option<&mut Job> {
        self.job.as_mut().filter(|j| Arc::ptr_eq(&j.stop, stop))
    }
}

impl crate::shared::Shared {
    /// A sync round runs, with the hub or the account.
    pub(crate) fn round_under_way(&self) -> bool {
        self.account_sync.syncing || self.phone_hub.as_ref().is_some_and(|h| h.syncing)
    }
}

impl Job {
    fn at_work(&self) -> bool {
        self.stopped.is_none() || self.cancelling
    }
}

/// The round under way ends. (No other begins while `busy`.) It writes how
/// far this Mac has read, which what comes next sets anew.
async fn rounds_end(cx: &mut AsyncApp) {
    while cx.update(|cx| crate::shared::get(cx).is_some_and(|s| s.read(cx).round_under_way())) {
        cx.background_executor().timer(Duration::from_millis(100)).await;
    }
}

/// `work`, which may make this Mac the hub again, with no round beside it.
pub(crate) async fn alone<R: Send + 'static>(cx: &mut AsyncApp, work: impl FnOnce() -> R + Send + 'static) -> R {
    cx.update(|cx| update(cx, |a| a.leaving += 1));
    rounds_end(cx).await;
    let r = cx.background_executor().spawn(async move { work() }).await;
    cx.update(|cx| update(cx, |a| a.leaving = a.leaving.saturating_sub(1)));
    r
}

/// No window was there to end a round: the next one shows the notes as
/// stored.
pub(crate) fn round_unseen(cx: &mut App) {
    let Some(shared) = crate::shared::get(cx) else { return };
    shared.update(cx, |sh, _| {
        (sh.account_sync.syncing, sh.account_sync.again) = (false, false);
        if let Some(h) = sh.phone_hub.as_mut() {
            h.syncing = false;
        }
        sh.round_start = Default::default();
        if let Some(lib) = sh.library.is_clean().then(persistence::load).flatten() {
            // As a round that's seen does: locks that came in, and what's
            // deleted for good out of the AI's Undo.
            crate::ai_lock_ui::after_sync(&sh.library, &lib);
            let gone = crate::ai_journal::gone_between(&sh.library, &lib);
            sh.library = lib;
            crate::ai_journal::after_pulled_deletes(&gone);
        }
    });
}

fn update<R>(cx: &mut App, f: impl FnOnce(&mut AccountSync) -> R) -> Option<R> {
    let shared = crate::shared::get(cx)?;
    Some(shared.update(cx, |s, cx| {
        cx.notify();
        f(&mut s.account_sync)
    }))
}

pub fn place(cx: &App) -> Place {
    crate::shared::get(cx).map(|s| s.read(cx).account_sync.place).unwrap_or_default()
}

/// Every window drawn again: the page may be open in any. (After the
/// update under way, which may be one of theirs.)
pub(crate) fn redraw(cx: &mut App) {
    cx.defer(|cx| {
        for w in cx.windows() {
            let _ = cx.update_window(w, |_, window, _| window.refresh());
        }
    });
}

/// The place read again from the notes file.
fn read_place(cx: &mut App) {
    let now = persistence::open().ok().and_then(|c| Some((place_in(&c)?, back::under_way(&c).ok()? == Some(BackWay::Switched), move_library::cancelling(&c).ok()?, go_back::cancelling(&c).ok()?)));
    if let Some(now) = now {
        update(cx, |a| (a.place, a.untold, a.cancelled, a.back_cancelled) = now);
    }
    redraw(cx);
}

/// Any window's workspace: a round takes in what's typed in all of them.
pub(crate) fn with_a_window(cx: &mut App, f: impl FnOnce(&mut Workspace, &mut Context<Workspace>)) {
    let mut f = Some(f);
    for w in cx.windows() {
        let _ = cx.update_window(w, |root, _, cx| {
            if let Ok(ws) = root.downcast::<Workspace>()
                && let Some(f) = f.take()
            {
                ws.update(cx, f);
            }
        });
        if f.is_none() {
            return;
        }
    }
}

/// The server, and this Mac's token for it.
fn signed_in(b: &Backend) -> Option<account_client::Saved> {
    let server = b.server.as_deref()?;
    account_client::saved(b.tokens.as_ref()).filter(|s| s.server == server)
}

fn transport(s: &account_client::Saved) -> HttpTransport {
    HttpTransport::new(&s.server, &s.token)
}

fn local(e: impl std::fmt::Display) -> MoveError {
    MoveError::Local(e.to_string())
}

/// The first window: what was under way goes on.
pub fn launched(cx: &mut Context<Workspace>) {
    let Some(b) = backend(cx) else { return };
    let app: &mut App = cx;
    read_place(app);
    if b.server.is_none() || app.try_global::<Started>().is_some() {
        return;
    }
    app.set_global(Started);
    app.defer(move |cx| {
        settle_deletion(cx);
        match place(cx) {
            Place::Moving => go_on(Way::There, cx),
            Place::Returning => go_on(Way::Back, cx),
            Place::Account => start_ticker(cx),
            // It came back, and the server may not have heard.
            Place::Wifi => tell_server(cx),
        }
    });
}

struct Started;

impl Global for Started {}

/// The server hears that the notes are here again, if it hadn't: asked
/// until it does, as the other devices wait for it.
fn tell_server(cx: &mut App) {
    if !crate::shared::get(cx).is_some_and(|s| s.read(cx).account_sync.untold) {
        return;
    }
    let task = cx.spawn(async move |cx| {
        let mut wait = EVERY;
        loop {
            let who = cx.update(|cx| {
                let busy = crate::shared::get(cx).is_some_and(|s| s.read(cx).account_sync.busy());
                (busy, backend(cx).as_ref().and_then(signed_in).filter(|_| busy || place(cx) == Place::Wifi))
            });
            let (busy, Some(s)) = who else { return };
            // A move runs: it tells it too, or stops, and then this does.
            if busy {
                cx.background_executor().timer(EVERY).await;
                continue;
            }
            let open_again = cx
                .background_executor()
                .spawn(async move {
                    let Ok(conn) = persistence::open() else { return false };
                    if !matches!(back::under_way(&conn), Ok(Some(BackWay::Switched))) {
                        return false;
                    }
                    let r = go_back::run(&conn, &transport(&s), &s.server, &crate::phone::own_hub_id(), None, &AtomicBool::new(false), &|_| {});
                    // (`other_library`: most likely another account's sign-in, and
                    // the notes mustn't be sent there by those words.)
                    matches!(r, Ok(go_back::WentBack { not_told: Some(MoveError::Stuck { code, .. }), .. }) if code == "not_started")
                })
                .await;
            // Asking again changes nothing until the app opens again.
            if open_again {
                cx.update(|cx| {
                    update(cx, |a| a.open_again = true);
                    redraw(cx);
                });
                return;
            }
            let untold = cx.update(|cx| {
                read_place(cx);
                crate::shared::get(cx).is_some_and(|s| s.read(cx).account_sync.untold)
            });
            if !untold {
                cx.update(|cx| update(cx, |a| a.open_again = false));
                return;
            }
            cx.background_executor().timer(wait).await;
            wait = (wait * 2).min(LONGEST);
        }
    });
    update(cx, |a| a.telling = Some(task));
}

/// Move the notes to the account, or back; or go on with it. After the
/// update under way: it saves what's typed in every window first.
pub fn go(way: Way, cx: &mut App) {
    cx.defer(move |cx| go_now(way, None, false, cx));
}

/// `go`, with nobody pressing for it.
fn go_on(way: Way, cx: &mut App) {
    cx.defer(move |cx| go_now(way, None, true, cx));
}

/// Go back to Wi-Fi: a new way back, with the code from the email.
pub fn go_back_with(code: String, cx: &mut App) {
    cx.defer(move |cx| go_now(Way::Back, Some(code), false, cx));
}

/// This account takes the notes without a code.
pub fn needs_no_code(cx: &mut App) {
    update(cx, |a| a.needs_code = false);
}

/// Move there again: with the code from the email.
pub fn go_there_with(code: String, cx: &mut App) {
    cx.defer(move |cx| go_now(Way::There, Some(code), false, cx));
}

/// What was said of the last way back has been read.
pub fn said_no_more(cx: &mut App) {
    if crate::shared::get(cx).is_some_and(|s| s.read(cx).account_sync.said.is_some()) {
        update(cx, |a| a.said = None);
    }
}

/// How the move ended has been read.
pub fn ended_read(cx: &mut App) {
    update(cx, |a| a.ended = None);
    redraw(cx);
}

/// How a move to the account that went on by itself ended, as a notice:
/// its page is in Settings, which may not be open. Nothing if it is.
fn say_ended(msg: &str, cx: &mut App) {
    let mut seen = false;
    crate::shared::for_other_windows(cx, EntityId::from(u64::MAX), |ws, _, _| seen |= ws.account_on_screen());
    if !seen {
        with_a_window(cx, |ws, cx| ws.editor.update(cx, |ed, cx| ed.queue_notice(msg.into(), cx)));
    }
}

const DONE: &str = "Your notes are in your account now. They\u{2019}re still on this Mac too.";
const NEEDS_CODE: &str = "The move to your account needs a new code. Open Settings \u{203a} Account to go on.";
const STOPPED: &str = "The move to your account stopped. All your notes are still on this Mac. Open Settings \u{203a} Account to go on.";
const CANCELLED: &str = "The move to your account was cancelled. All your notes are still on this Mac.";
const NOT_CANCELLED: &str = "The move to your account isn\u{2019}t cancelled yet. All your notes are still on this Mac. Open Settings \u{203a} Account to go on.";
const TOO_LATE: &str = "The move had already finished, so it couldn\u{2019}t be cancelled. Your notes are in your account now. They\u{2019}re still on this Mac too.";

/// Cancel was pressed for the move there (as last read).
fn cancelled(cx: &App) -> bool {
    given_up(Way::There, cx)
}

/// That way is given up, and the server hasn't said it knows.
fn given_up(way: Way, cx: &App) -> bool {
    crate::shared::get(cx).map(|s| &s.read(cx).account_sync).is_some_and(|a| if way == Way::There { a.cancelled } else { a.back_cancelled })
}

/// The way back is given up and the server doesn't know: it's asked again
/// after a while, as every device waits for that. (Signed out, the next
/// sign-in does it.)
fn ask_again(cx: &mut App) {
    if !given_up(Way::Back, cx) || backend(cx).as_ref().and_then(signed_in).is_none() {
        return;
    }
    let wait = update(cx, |a| {
        a.ask_wait = (a.ask_wait * 2).clamp(EVERY, LONGEST);
        a.ask_wait
    });
    let task = cx.spawn(async move |cx| {
        cx.background_executor().timer(wait.unwrap_or(EVERY)).await;
        cx.update(|cx| {
            if given_up(Way::Back, cx) {
                give_back_up(cx);
            }
        });
    });
    update(cx, |a| a.asking = Some(task));
}

/// The server is asked (again) to give the way back up.
fn give_back_up(cx: &mut App) {
    update(cx, |a| {
        if a.job.as_ref().is_none_or(|j| j.way != Way::Back) {
            a.job = Some(Job { way: Way::Back, done: 0, total: 0, stopped: None, cancelling: false, by_itself: true, stop: Default::default() });
        }
    });
    cancel(cx);
}

/// It went live before Cancel was heard: said, never as if it was cancelled.
fn too_late(cx: &mut App) {
    update(cx, |a| a.ended = Some(Ended::TooLate));
    say_ended(TOO_LATE, cx);
}

/// The same for the way back: this Mac is the hub again. A notice, also
/// with Settings open, as its page only shows that it is.
fn back_too_late(cx: &mut App) {
    with_a_window(cx, |ws, cx| ws.editor.update(cx, |ed, cx| ed.queue_notice(BACK_TOO_LATE.into(), cx)));
}

const BACK_TOO_LATE: &str = "Going back to Wi-Fi sync had already finished, so it couldn\u{2019}t be cancelled. Your notes sync over Wi-Fi again.";

/// No window asks any more whether to move, there or back.
fn back_over(cx: &mut App) {
    crate::shared::for_other_windows(cx, EntityId::from(u64::MAX), |ws, _, cx| ws.account_back_over(cx));
}

fn go_now(way: Way, code: Option<String>, by_itself: bool, cx: &mut App) {
    let Some(s) = backend(cx).as_ref().and_then(signed_in) else {
        stopped(way, signed_out_words(way, place(cx), given_up(way, cx)), cx);
        if by_itself && way == Way::There {
            say_ended(if cancelled(cx) { NOT_CANCELLED } else { STOPPED }, cx);
        }
        return;
    };
    if crate::shared::get(cx).is_none_or(|sh| sh.read(cx).account_sync.job.as_ref().is_some_and(Job::at_work)) {
        return;
    }
    // Given up: never gone on with. (With a new code it's begun anew, and
    // the old one given up first: `go_back::run`.)
    if way == Way::Back && code.is_none() && given_up(way, cx) {
        return give_back_up(cx);
    }
    // What's typed goes with it.
    with_a_window(cx, |ws, cx| {
        ws.flush_current(cx);
        let me = cx.entity_id();
        crate::shared::for_other_windows(cx, me, |ws, _, cx| ws.flush_current(cx));
    });
    let stop = Arc::new(AtomicBool::new(false));
    let asked = code.is_some();
    let code = update(cx, |a| {
        a.code = code.map(|c| (way, c)).or(a.code.take()).filter(|(w, _)| *w == way);
        // Try Again, after it had stopped, is still that move.
        let (done, total, by_itself) = a.job.as_ref().filter(|j| j.way == way).map_or((0, 0, by_itself), |j| (j.done, j.total, by_itself || j.by_itself));
        a.job = Some(Job { way, done, total, stopped: None, cancelling: false, by_itself, stop: stop.clone() });
        (a.ticker, a.said, a.back_why, a.open_again, a.ended) = (None, None, None, false, None);
        a.code.clone().map(|(_, c)| c)
    })
    .flatten();
    redraw(cx);
    let (tx, rx) = async_channel::unbounded::<Progress>();
    let (clock, mine) = (cx.background_executor().clone(), stop.clone());
    let work = async move {
        let conn = persistence::open().map_err(local)?;
        let progress = |p: Progress| {
            let _ = tx.try_send(p);
        };
        // What tells the server, or a run that was stopped, takes a moment
        // to end.
        for _ in 0..300 {
            let r = match way {
                Way::There => move_there(&conn, &s, code.as_deref(), &stop, &progress),
                Way::Back => go_back::run(&conn, &transport(&s), &s.server, &crate::phone::own_hub_id(), code.as_deref(), &stop, &progress).map(|_| false),
            };
            if r != Err(MoveError::Busy) {
                return r;
            }
            clock.timer(Duration::from_millis(200)).await;
        }
        Err(MoveError::Busy)
    };
    cx.spawn(async move |cx| {
        rounds_end(cx).await;
        let work = cx.background_executor().spawn(work);
        while let Ok(p) = rx.recv().await {
            cx.update(|cx| {
                update(cx, |a| {
                    if let Some(j) = a.job_of(&mine) {
                        let cancelling = j.cancelling;
                        (j.done, j.total) = (p.done, p.total);
                        // Cancel was asked first, and came too late: it's
                        // being finished.
                        a.cancelled &= cancelling;
                    }
                });
                redraw(cx);
            });
        }
        let r = work.await;
        cx.update(|cx| ended(way, &mine, asked, r, cx));
    })
    .detach();
}

/// The library goes to the account `s`. A Mac that never synced with
/// anything takes the account's library for its own, as a new iPhone does:
/// its notes join those there. `true`: Cancel was pressed, too late.
fn move_there(conn: &Connection, s: &account_client::Saved, code: Option<&str>, stop: &AtomicBool, progress: &dyn Fn(Progress)) -> Result<bool, MoveError> {
    let t = transport(s);
    let run = || move_library::run(conn, &t, &s.server, code, stop, progress).map(|m| m.too_late);
    match run() {
        Err(MoveError::Refused { code, .. }) if code == "not_empty" && !s.library_id.is_empty() && never_synced(conn).map_err(local)? => {
            learning_skills_store::write_meta_in(conn, log::META_LIBRARY_ID, &s.library_id).map_err(local)?;
            run()
        }
        r => r,
    }
}

/// No device was ever paired, and its hub never ran.
fn never_synced(conn: &Connection) -> rusqlite::Result<bool> {
    let table: bool = conn.query_row("SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'hub_log')", [], |r| r.get(0))?;
    let rows = table && conn.query_row("SELECT EXISTS (SELECT 1 FROM hub_log)", [], |r| r.get(0))?;
    Ok(!rows && learning_skills_net::pairing::list(conn)?.is_empty())
}

fn stopped(way: Way, why: String, cx: &mut App) {
    update(cx, |a| match a.job.as_mut().filter(|j| j.way == way) {
        Some(j) => (j.stopped, j.cancelling) = (Some(why), false),
        None => a.job = Some(Job { way, done: 0, total: 0, stopped: Some(why), cancelling: false, by_itself: false, stop: Default::default() }),
    });
    redraw(cx);
}

/// `run`: the job's own `stop`. One that isn't the job any more says
/// nothing of the one that is. `asked`: with a code typed just now.
/// `Ok(true)`: Cancel was pressed, too late.
fn ended(way: Way, run: &Arc<AtomicBool>, asked: bool, r: Result<bool, MoveError>, cx: &mut App) {
    read_place(cx);
    let (cancelling, by_itself) = match update(cx, |a| a.job_of(run).map(|j| (j.cancelling, j.by_itself))).flatten() {
        None => return,
        // `cancel` says what comes of it.
        Some((true, _)) if r.is_err() => return,
        // The way back was switched as Cancel was pressed: `cancel` finds no
        // job any more, so it's said here.
        Some((true, _)) if way == Way::Back => {
            back_too_late(cx);
            (false, false)
        }
        Some((cancelling, by_itself)) => (cancelling && way == Way::There, by_itself && way == Way::There),
    };
    // It takes a new code, or that one typed right: nothing is under way.
    if let (Way::Back, Err(MoveError::Refused { code, .. })) = (way, &r)
        && matches!(code.as_str(), "bad_code" | "spent")
    {
        let wrong = asked && code == "bad_code";
        if !wrong {
            back_over(cx);
        }
        update(cx, |a| (a.job, a.code, a.said) = (None, None, Some(if wrong { WRONG_CODE } else { NOT_BEGUN }.into())));
        return as_before(cx);
    }
    // There again takes a code: the page that asked has the field now, and
    // the code is on its way; or that one wasn't right.
    if let (Way::There, Err(MoveError::Refused { code, .. })) = (way, &r)
        && code == "bad_code"
    {
        update(cx, |a| (a.job, a.code, a.needs_code, a.said) = (None, None, true, asked.then(|| WRONG_AGAIN.into())));
        if !asked {
            // Mailed once, however many windows ask.
            let mut sent = false;
            crate::shared::for_other_windows(cx, EntityId::from(u64::MAX), |ws, window, cx| sent = ws.account_needs_code(!sent, window, cx) || sent);
            // No page asked: it went on by itself, or its window closed.
            if !sent {
                update(cx, |a| a.ended = Some(Ended::NeedsCode));
            }
            // (One may ask, with Settings closed after Try Again.)
            if !sent || by_itself {
                say_ended(NEEDS_CODE, cx);
            }
        }
        as_before(cx);
        return redraw(cx);
    }
    back_over(cx);
    match r {
        Ok(late) => {
            update(cx, |a| (a.job, a.error, a.code, a.needs_code) = (None, None, None, false));
            // Or pressed while the last answer was on its way.
            if late || cancelling {
                too_late(cx);
            } else if by_itself {
                update(cx, |a| a.ended = Some(Ended::Done));
                say_ended(DONE, cx);
            }
            match way {
                Way::There => start_ticker(cx),
                Way::Back => {
                    on_wifi_again(cx);
                    tell_server(cx);
                }
            }
        }
        // Signed out meanwhile: said already.
        Err(MoveError::Stopped) => {}
        // Pressed before the app closed, or before the server answered.
        Err(MoveError::Cancelled) => {
            update(cx, |a| (a.job, a.code) = (None, None));
            if by_itself {
                say_ended(CANCELLED, cx);
            }
            as_before(cx);
        }
        Err(e) => {
            if e == MoveError::SignedOut {
                forget_sign_in(cx);
            }
            let why = if e == MoveError::SignedOut { signed_out_words(way, place(cx), given_up(way, cx)) } else { words(&e, way, given_up(way, cx)) };
            stopped(way, why, cx);
            if by_itself {
                say_ended(if cancelled(cx) { NOT_CANCELLED } else { STOPPED }, cx);
            }
            let lasts = matches!(e, MoveError::Stuck { .. } | MoveError::Local(_) | MoveError::Later(TransportError::Permanent(_) | TransportError::TooBig(_)));
            if lasts && given_up(Way::Back, cx) {
                update(cx, |a| a.back_why = Some(words(&e, Way::Back, false)));
            }
            ask_again(cx);
            // Nothing switched, and it may be open where it was.
            as_before(cx);
        }
    }
    redraw(cx);
}

/// This Mac is the hub again: on, so the iPhone can pair with it.
fn on_wifi_again(cx: &mut App) {
    with_a_window(cx, |ws, cx| ws.set_phone_hub(true, cx));
}

const WRONG_CODE: &str = "That code isn\u{2019}t right, or it\u{2019}s more than 10 minutes old. Choose Cancel, then Go Back\u{2026} to get a new one.";
const WRONG_AGAIN: &str = "That code isn\u{2019}t right, or it\u{2019}s more than 10 minutes old. Choose Cancel, then Move Notes\u{2026} to get a new one.";
/// It was closed, or cut off, before the server heard of it.
const NOT_BEGUN: &str = "Going back to Wi-Fi sync didn\u{2019}t start. Choose Go Back\u{2026} to get a new code.";

/// Why it stopped, and that nothing is lost: page 4's words. `cancelled`:
/// what stopped is giving it up.
fn words(e: &MoveError, way: Way, cancelled: bool) -> String {
    let why = match e {
        MoveError::Later(TransportError::Offline) => "Limaci can\u{2019}t reach the server. Check your internet connection.".to_string(),
        MoveError::Later(TransportError::RetryLater(_)) => "The server is busy. Try again in a few minutes.".into(),
        MoveError::Later(TransportError::HubDiskFull(_)) => "The server is out of space for now. Try again later.".into(),
        MoveError::Later(TransportError::UpgradeRequired) => "Update Limaci to go on.".into(),
        MoveError::SignedOut => account_client::SIGN_IN_TO_GO_ON.into(),
        MoveError::OverPlan(_) => "Your notes don\u{2019}t fit in this account\u{2019}s storage.".into(),
        MoveError::NotSupported => "The server doesn\u{2019}t take notes from a Mac yet.".into(),
        MoveError::Refused { message, .. } | MoveError::Stuck { message, .. } | MoveError::Local(message) | MoveError::Later(TransportError::Permanent(message)) => {
            let m: String = message.chars().take(300).collect();
            let mut c = m.trim_end_matches('.').chars();
            c.next().map_or_else(String::new, |f| format!("{}{}.", f.to_uppercase(), c.as_str()))
        }
        _ => "Something went wrong.".into(),
    };
    match (e, way) {
        // Nothing was changed: there's nothing to go on with.
        (MoveError::Refused { .. } | MoveError::NotSupported, Way::There) => format!("{why} All your notes are still on this Mac."),
        (_, Way::There) if cancelled => format!("{why} All your notes are still on this Mac, and the move isn\u{2019}t cancelled until the server answers."),
        (_, Way::There) => format!("{why} All your notes are still on this Mac, and the move continues from where it stopped."),
        (MoveError::SignedOut, Way::Back) if cancelled => format!("{why} {CLOSED} {KEEP_WRITING}"),
        (_, Way::Back) if cancelled => format!("{why} {CLOSED} {KEEP_WRITING} Limaci keeps asking the server while it\u{2019}s open."),
        (_, Way::Back) => format!("{why} Nothing was switched, and your notes are still in your account."),
    }
}

/// Going back is given up and the server hasn't heard: said on the page, as
/// no device can sync until it has.
pub(crate) const CLOSED: &str = "Until the server knows that you\u{2019}re not going back to Wi-Fi sync, your account takes no changes from any of your devices.";
pub(crate) const KEEP_WRITING: &str = "You can keep writing: each device keeps its changes and syncs them after that.";

/// Signed out, a move goes on after the next sign-in only if it had begun.
fn signed_out_words(way: Way, place: Place, cancelled: bool) -> String {
    match (way, place) {
        (Way::There, Place::Wifi) => format!("{} All your notes are still on this Mac.", account_client::SIGN_IN_TO_GO_ON),
        _ => words(&MoveError::SignedOut, way, cancelled),
    }
}

/// Where the notes are now, they sync; and the server hears it, if it
/// hadn't.
fn as_before(cx: &mut App) {
    start_ticker(cx);
    tell_server(cx);
}

/// Cancel Move: give it up, if the copy isn't live yet; if it is, it's
/// finished instead.
pub fn cancel(cx: &mut App) {
    let Some(job) = crate::shared::get(cx).and_then(|s| s.read(cx).account_sync.job.clone()) else { return };
    if job.cancelling {
        return;
    }
    let (way, mine) = (job.way, job.stop.clone());
    job.stop.store(true, Ordering::SeqCst);
    // Kept at once: it stays cancelled if the app closes, or no answer comes.
    let kept = persistence::open().and_then(|c| match way {
        Way::There => move_library::cancel_pressed(&c).map(|_| ()),
        Way::Back => go_back::cancel_pressed(&c),
    });
    if let Err(e) = kept {
        eprintln!("the cancelled move couldn't be kept: {e}");
    }
    let Some(s) = backend(cx).as_ref().and_then(signed_in) else {
        read_place(cx);
        return stopped(way, signed_out_words(way, place(cx), given_up(way, cx)), cx);
    };
    update(cx, |a| {
        a.code = None;
        if let Some(j) = a.job_of(&mine) {
            j.cancelling = true;
        }
    });
    read_place(cx);
    let clock = cx.background_executor().clone();
    let work = cx.background_executor().spawn(async move {
        let conn = persistence::open().map_err(local)?;
        let (t, go_on) = (transport(&s), AtomicBool::new(false));
        // The run it stops ends first: at once, or after the file it's at.
        loop {
            let r = match way {
                Way::There => move_library::cancel(&conn, &t, &s.server, &go_on),
                Way::Back => go_back::cancel(&conn, &t, &s.server, &go_on),
            };
            if r != Err(MoveError::Busy) {
                return r;
            }
            clock.timer(Duration::from_millis(200)).await;
        }
    });
    cx.spawn(async move |cx| {
        let r = work.await;
        cx.update(|cx| {
            read_place(cx);
            back_over(cx);
            // It ended well just before, or the account is gone.
            if update(cx, |a| a.job_of(&mine).is_some()) != Some(true) {
                return;
            }
            match r {
                Ok(()) => {
                    update(cx, |a| {
                        (a.job, a.ask_wait) = (None, Duration::ZERO);
                        a.said = a.back_why.take().or(a.said.take());
                    });
                    as_before(cx);
                }
                Err(MoveError::Live) => {
                    update(cx, |a| a.job = None);
                    match (way, place(cx)) {
                        // It ended just before.
                        (Way::There, Place::Account) => {
                            too_late(cx);
                            start_ticker(cx)
                        }
                        (Way::Back, Place::Wifi) => {
                            back_too_late(cx);
                            on_wifi_again(cx);
                            tell_server(cx);
                        }
                        _ => go(way, cx),
                    }
                }
                // Nothing had changed here: there's nothing to undo.
                Err(_) if place(cx) == (if way == Way::There { Place::Wifi } else { Place::Account }) => {
                    update(cx, |a| {
                        a.job = None;
                        a.said = a.back_why.take().or(a.said.take());
                    });
                    as_before(cx);
                }
                Err(e) => {
                    if e == MoveError::SignedOut {
                        forget_sign_in(cx);
                    }
                    stopped(way, words(&e, way, given_up(way, cx)), cx);
                    ask_again(cx);
                }
            }
            redraw(cx);
        });
    })
    .detach();
}

// ----- the rounds ---------------------------------------------------------

/// A round now, and then every `EVERY` while the notes are in the account.
fn start_ticker(cx: &mut App) {
    if place(cx) != Place::Account || backend(cx).as_ref().and_then(signed_in).is_none() {
        return;
    }
    let task = cx.spawn(async move |cx| {
        loop {
            let wait = cx.update(|cx| {
                round_now(cx);
                crate::shared::get(cx).map_or(EVERY, |s| s.read(cx).account_sync.wait.max(EVERY))
            });
            cx.background_executor().timer(wait).await;
        }
    });
    update(cx, |a| {
        a.wait = EVERY;
        a.ticker = Some(task);
    });
}

pub fn round_now(cx: &mut App) {
    // One that takes longer than the clock isn't followed by another at once.
    let ready = crate::shared::get(cx).is_some_and(|s| !s.read(cx).round_under_way());
    if ready && place(cx) == Place::Account {
        with_a_window(cx, |ws, cx| ws.sync_with_account(cx));
    }
}

/// What a round that failed says.
pub(crate) enum Failed {
    SignedOut,
    Said(String),
}

impl Workspace {
    /// One round with the server, as `sync_with_phones` with the hub.
    pub(crate) fn sync_with_account(&mut self, cx: &mut Context<Self>) {
        let Some(s) = backend(cx).as_ref().and_then(signed_in) else { return };
        let start = self.shared.update(cx, |sh, _| {
            // One from before the move, with the hub, ends first.
            let hub = sh.phone_hub.as_ref().is_some_and(|h| h.syncing);
            let a = &mut sh.account_sync;
            if a.place != Place::Account || a.busy() || hub {
                return false;
            }
            a.again = a.syncing;
            !std::mem::replace(&mut a.syncing, true)
        });
        if !start {
            return;
        }
        if let Err(e) = self.begin_round(cx) {
            self.shared.update(cx, |sh, cx| {
                cx.notify();
                let a = &mut sh.account_sync;
                (a.syncing, a.again, a.error) = (false, false, Some(e));
            });
            return;
        }
        let cuts_before = persistence::read_meta(crate::phone::CHAT_CUT_KEY);
        let job = cx.background_executor().spawn(async move { crate::phone::run_account_round(&transport(&s)) });
        cx.spawn(async move |this, cx| {
            let mut done = Some((job.await, cuts_before));
            let mut end = |ws: &mut Workspace, cx: &mut Context<Workspace>| {
                if let Some((result, cuts)) = done.take() {
                    ws.after_account_round(result, cuts, cx);
                }
            };
            if this.update(cx, &mut end).is_ok() {
                return;
            }
            // Its window closed meanwhile: another ends it.
            cx.update(|cx| with_a_window(cx, &mut end));
            if done.is_some() {
                cx.update(round_unseen);
            }
        })
        .detach();
    }

    pub(crate) fn after_account_round(&mut self, result: Result<crate::phone::Round, Failed>, cuts_before: Option<String>, cx: &mut Context<Self>) {
        self.after_failed_cut(result.is_err(), cuts_before, cx);
        let out = matches!(result, Err(Failed::SignedOut));
        let again = self.shared.update(cx, |sh, cx| {
            cx.notify();
            let a = &mut sh.account_sync;
            a.syncing = false;
            match &result {
                Ok(r) => {
                    a.error = crate::phone::said_after(r);
                    a.synced_at = Some(persistence::now());
                    a.wait = EVERY;
                }
                Err(Failed::Said(e)) => {
                    a.error = Some(e.clone());
                    a.wait = (a.wait * 2).clamp(EVERY, LONGEST);
                }
                Err(Failed::SignedOut) => a.error = None,
            }
            std::mem::take(&mut a.again)
        });
        let merged = self.end_round(result.ok(), cx);
        if out {
            cx.defer(|cx| {
                settle_deletion(cx);
                forget_sign_in(cx);
            });
            return;
        }
        if again || merged {
            self.sync_with_account(cx);
        }
    }
}

/// A round's error as the page says it; the changes are kept either way.
pub(crate) fn round_failed(e: SyncError) -> Failed {
    match e {
        SyncError::Transport(TransportError::SignedOut | TransportError::Unauthorized) => Failed::SignedOut,
        SyncError::Transport(TransportError::Offline) => Failed::Said("The server can\u{2019}t be reached. Your changes are kept on this Mac.".into()),
        SyncError::Transport(TransportError::RetryLater(_)) => Failed::Said("The server is busy. Your changes are kept on this Mac.".into()),
        SyncError::Transport(TransportError::UpgradeRequired) | SyncError::UpdateNeeded(_) => Failed::Said("Update Limaci to keep syncing. Your changes are kept on this Mac.".into()),
        SyncError::Transport(TransportError::OverPlan(_)) => Failed::Said(no_room(true)),
        SyncError::Transport(TransportError::HubDiskFull(_)) => Failed::Said(learning_skills_engine::account_sync::SERVER_DISK_FULL.into()),
        e => Failed::Said(crate::phone::round_error(&e)),
    }
}

/// The account has no room: for any change (`all`), or only for new
/// pictures and files.
pub(crate) fn no_room(all: bool) -> String {
    learning_skills_engine::account_sync::no_room("this Mac", all)
}

// ----- the account --------------------------------------------------------

/// The token is no good any more: this Mac is signed out. While a deletion's
/// answer is awaited, it's kept: it's the only way to find out.
pub(crate) fn forget_sign_in(cx: &mut App) {
    let Some(b) = backend(cx) else { return };
    if account_client::saved(b.tokens.as_ref()).is_some_and(|s| s.deleting) {
        return;
    }
    let _ = b.tokens.clear();
    update(cx, |a| {
        a.ticker = None;
        a.next_account();
        a.devices.clear();
        a.storage = None;
    });
    set_account(AccountState::SignedOut, cx);
    redraw(cx);
}

/// Signed in: what was under way goes on.
pub fn signed_in_again(cx: &mut App) {
    read_place(cx);
    match place(cx) {
        Place::Account => start_ticker(cx),
        Place::Moving => go_on(Way::There, cx),
        Place::Returning => go_on(Way::Back, cx),
        Place::Wifi => tell_server(cx),
    }
    refresh(cx);
}

/// This Mac, as it signs in: the library's own device, so the server knows
/// it as the notes do.
pub fn this_mac() -> Result<account_client::ThisMac, String> {
    let conn = persistence::open().map_err(|e| e.to_string())?;
    let library = match place_in(&conn) {
        // On the way there, no account may have the library yet; which one
        // it goes to, the server says when the move goes on.
        Some(Place::Wifi | Place::Moving) => None,
        Some(_) => Some(log::library_id(&conn)),
        None => return Err("This Mac\u{2019}s library couldn\u{2019}t be read.".into()),
    };
    Ok(account_client::ThisMac { device_id: log::device_id(&conn), name: log::device_name(&conn), library })
}

/// The devices, the storage and the files that aren't here, for the page.
pub fn refresh(cx: &mut App) {
    let Some(b) = backend(cx).filter(|b| b.server.is_some()) else { return };
    let files = cx.background_executor().spawn(async { files_missing() });
    cx.spawn(async move |cx| {
        let files = files.await;
        cx.update(|cx| {
            let Some(shared) = crate::shared::get(cx) else { return };
            shared.update(cx, |s, cx| {
                cx.notify();
                s.account_sync.files_missing = files.into_iter().map(|f| (f.clone(), names(&s.library, &f))).collect();
            });
            redraw(cx);
        });
    })
    .detach();
    let Some(s) = signed_in(&b) else { return };
    let work = cx.background_executor().spawn(async move { (b.api.devices(&s.token), b.api.about(&s.token)) });
    cx.spawn(async move |cx| {
        let (devices, about) = work.await;
        cx.update(|cx| {
            update(cx, |a| {
                if let Ok(d) = devices {
                    a.devices = d;
                }
                if let Ok(about) = about {
                    a.storage = about.storage;
                }
            });
            redraw(cx);
        });
    })
    .detach();
}

/// Sign out another of the account's devices.
pub fn sign_out_device(device_id: String, cx: &mut App) {
    let Some(b) = backend(cx) else { return };
    let Some(s) = signed_in(&b) else { return };
    let work = cx.background_executor().spawn(async move { b.api.remove_device(&s.token, &device_id) });
    cx.spawn(async move |cx| {
        let r = work.await;
        cx.update(|cx| {
            if let Err(e) = r {
                update(cx, |a| a.error = Some(account_client::message(&e)));
            }
            refresh(cx);
        });
    })
    .detach();
}

/// Signed out here (`account_client::sign_out` did it). A move under way
/// waits for the next sign-in.
pub fn signed_out(cx: &mut App) {
    // Where the move is now, not where it was when it started.
    read_place(cx);
    update(cx, |a| {
        let (place, there, back) = (a.place, a.cancelled, a.back_cancelled);
        if let Some(j) = a.job.as_mut() {
            let cancelled = if j.way == Way::There { there } else { back };
            j.stop.store(true, Ordering::SeqCst);
            j.stopped = Some(signed_out_words(j.way, place, cancelled));
        }
        (a.ticker, a.telling, a.error, a.storage) = (None, None, None, None);
        a.next_account();
        a.devices.clear();
    });
    redraw(cx);
}

/// "Use Wi-Fi sync": the person says the account is gone. Only on that word,
/// or once the server said so itself.
pub fn account_gone(cx: &mut App) {
    cx.spawn(async move |cx| {
        let r = alone(cx, || persistence::open().map_err(local).and_then(|c| leave(&c))).await;
        cx.update(|cx| {
            read_place(cx);
            match r {
                Ok(()) => {
                    update(cx, |a| (a.job, a.error) = (None, None));
                    signed_out(cx);
                    on_wifi_again(cx);
                }
                Err(e) => {
                    update(cx, |a| a.error = Some(words(&e, Way::Back, false)));
                }
            }
            redraw(cx);
        });
    })
    .detach();
}

/// Delete the account with `code`. `Ok(true)`: it's gone. A lost answer is
/// found out later (`settle_deletion`), so that it's being asked is written
/// down first.
pub fn delete_blocking(b: &Backend, code: &str) -> Result<(), String> {
    let mut s = signed_in(b).ok_or(account_client::SIGN_IN_TO_GO_ON)?;
    s.deleting = true;
    account_client::keep(b.tokens.as_ref(), &s)?;
    let undo = |s: &mut account_client::Saved| {
        s.deleting = false;
        let _ = account_client::keep(b.tokens.as_ref(), s);
    };
    match b.api.delete(&s.token, code) {
        // (Unauthorized: gone already, an earlier yes that never arrived.)
        Ok(Deletion::Done { .. }) | Err(TransportError::Unauthorized) => gone(b),
        Ok(Deletion::WrongCode) => {
            undo(&mut s);
            Err("That code isn\u{2019}t right, or it\u{2019}s more than 10 minutes old. Send a new one.".into())
        }
        Err(TransportError::SignedOut) => {
            undo(&mut s);
            Err(account_client::SIGN_IN_TO_GO_ON.into())
        }
        Err(e) => Err(account_client::message(&e)),
    }
}

/// The account is gone, by the server's word: the Mac is the hub again,
/// and only then the sign-in is forgotten (cut off between, it's asked
/// again).
fn gone(b: &Backend) -> Result<(), String> {
    let conn = persistence::open().map_err(|e| e.to_string())?;
    // On Wi-Fi too: nobody is left to be told that the notes came back.
    leave(&conn).map_err(|e| words(&e, Way::Back, false))?;
    b.tokens.clear()
}

/// This Mac is the hub, whatever it was. A run that was stopped, or what
/// tells the server, takes a moment to end.
fn leave(conn: &Connection) -> Result<(), MoveError> {
    let mut tries = 0;
    loop {
        match move_library::account_gone(conn, &crate::phone::own_hub_id()) {
            Err(MoveError::Busy) if tries < 300 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(200));
            }
            r => return r.map(drop),
        }
    }
}

/// The account is deleted, and this Mac knows: every window shows it. The
/// hub goes on only where the account had the notes.
pub fn deleted(cx: &mut App) {
    let moved = place(cx) != Place::Wifi;
    read_place(cx);
    signed_out(cx);
    update(cx, |a| a.job = None);
    set_account(AccountState::SignedOut, cx);
    if moved {
        on_wifi_again(cx);
    }
}

/// A deletion whose answer was lost: asked whether the account is there.
fn settle_deletion(cx: &mut App) {
    let Some(b) = backend(cx) else { return };
    let Some(mut s) = signed_in(&b).filter(|s| s.deleting) else { return };
    let ask = move || {
        match b.api.devices(&s.token) {
            Err(TransportError::Unauthorized) => gone(&b).is_ok(),
            // The account is there, and this Mac was only signed out.
            Err(TransportError::SignedOut) => {
                s.deleting = false;
                let _ = account_client::keep(b.tokens.as_ref(), &s);
                false
            }
            // There still, perhaps with the deletion on its way; or no
            // answer: asked again next time.
            _ => false,
        }
    };
    cx.spawn(async move |cx| {
        if alone(cx, ask).await {
            cx.update(deleted);
        }
    })
    .detach();
}

/// The title of a note that names `file`.
fn names(lib: &learning_skills_core::Library, file: &str) -> Option<String> {
    use learning_skills_core::{Block, BlockKind};
    fn any(blocks: &[Block], file: &str) -> bool {
        blocks.iter().any(|b| {
            let src = match &b.kind {
                BlockKind::Image { src, .. } | BlockKind::Audio { src, .. } => src,
                BlockKind::File { path, .. } => path,
                _ => return any(&b.children, file),
            };
            src.rsplit('/').next() == file.rsplit('/').next() || any(&b.children, file)
        })
    }
    let mut todo = lib.roots().to_vec();
    while let Some(id) = todo.pop() {
        if let Some(d) = lib.get(id).filter(|d| any(&d.blocks, file)) {
            return Some(d.title.text.clone());
        }
        todo.extend(lib.children(id));
    }
    None
}

/// Files notes name and this Mac lacks.
fn files_missing() -> Vec<String> {
    persistence::open().and_then(|c| assets::missing(&c)).unwrap_or_default().into_iter().map(|a| a.name).collect()
}

// (`accounts_server`: the server's crate is here; `build.rs`.)
#[cfg(all(test, accounts_server))]
#[path = "account_sync_tests.rs"]
mod tests;
