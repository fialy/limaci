//! A Mac's library moving from its own hub to an account (server.md §3.4).
//!
//! The order is what keeps every note safe, wherever it's cut off:
//!
//! 1. The Mac's hub closes, in the notes file (`hub::moving`). From here on
//!    no change is taken anywhere: devices keep theirs, and wait.
//! 2. Its log goes to the account at the same seqs, then the versions, the
//!    pictures and the recordings.
//! 3. The account compares counts and digests with the Mac's, and only if
//!    they're the same is it live.
//! 4. The Mac notes that it moved.
//!
//! `run` again after any stop goes on from where the account's copy ends.
//! The Mac's hub opens again only when nothing is live anywhere: on
//! `cancel`, once the server says so, or when the server refused the move
//! at its start.
//!
//! No password or token is written to the notes file. The connection is
//! the caller's own, with no lock held: every step waits on the network.

use crate::HttpTransport;
use crate::client::ImportError;
use crate::move_number::{self, Way};
use learning_skills_hub::moving::{self, State};
use learning_skills_store::{assets, log, write_meta_in};
use learning_skills_sync::{Transport, TransportError};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// The Mac's own hub files its log under this user.
const USER: &str = "local";
const ROWS: usize = 500;
/// A request's payloads, before they're quoted as JSON: well within what
/// the server reads.
const BYTES: usize = 4 << 20;
/// How often a busy server is asked again before the move waits.
const TRIES: u32 = 5;
const LONGEST_WAIT: Duration = Duration::from_secs(30);

/// Notes copied, of how many.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
}

#[derive(Debug, PartialEq)]
pub enum MoveError {
    /// The server doesn't take a library (an older one, or no accounts).
    NotSupported,
    /// The server said no, before anything was copied: this Mac syncs over
    /// Wi-Fi as before. Its word for why, and its message.
    Refused { code: String, message: String },
    /// It said no to a move already under way: the Mac's hub stays closed,
    /// as an account may have the library.
    Stuck { code: String, message: String },
    /// The library is under way to the server at this address, not the one
    /// given.
    Elsewhere(String),
    /// No room in the account.
    OverPlan(String),
    SignedOut,
    /// Offline, or the server's busy: the move goes on later.
    Later(TransportError),
    /// The caller stopped it: it goes on at the next `run`.
    Stopped,
    /// Another `run` or `cancel` of this library hasn't ended yet.
    Busy,
    /// The account has the library already: it can't be cancelled any more.
    Live,
    /// Cancel was pressed for this move before, and the server has heard it
    /// now: this Mac syncs over Wi-Fi as before.
    Cancelled,
    /// This Mac's own library couldn't be read or written.
    Local(String),
}

impl From<rusqlite::Error> for MoveError {
    fn from(e: rusqlite::Error) -> MoveError {
        MoveError::Local(e.to_string())
    }
}

impl From<TransportError> for MoveError {
    fn from(e: TransportError) -> MoveError {
        match e {
            TransportError::SignedOut | TransportError::Unauthorized => MoveError::SignedOut,
            TransportError::OverPlan(m) => MoveError::OverPlan(m),
            e => MoveError::Later(e),
        }
    }
}

impl From<ImportError> for MoveError {
    fn from(e: ImportError) -> MoveError {
        match e {
            ImportError::Refused { code, message } => MoveError::Stuck { code, message },
            ImportError::Transport(e) => e.into(),
        }
    }
}

/// What a finished move left for the normal sync.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Moved {
    /// Pictures and recordings the server didn't take, or whose file isn't
    /// as recorded here: they wait, and are said, as any upload does.
    pub files_left: Vec<String>,
    /// Cancel was pressed for it, and it had gone live already.
    pub too_late: bool,
}

/// The libraries a `run` or a `cancel` is at work on, by their file. Never
/// two at once: a cancel answered in the middle of a run would open the
/// Mac's hub while the run makes the account live.
static AT_WORK: Mutex<Option<HashSet<String>>> = Mutex::new(None);

pub(crate) struct AtWork(String);

impl AtWork {
    pub(crate) fn on(conn: &Connection) -> Result<AtWork, MoveError> {
        let path = conn.path().unwrap_or_default().to_string();
        let mut all = AT_WORK.lock().unwrap_or_else(|p| p.into_inner());
        if all.get_or_insert_default().insert(path.clone()) { Ok(AtWork(path)) } else { Err(MoveError::Busy) }
    }
}

impl Drop for AtWork {
    fn drop(&mut self) {
        if let Some(all) = AT_WORK.lock().unwrap_or_else(|p| p.into_inner()).as_mut() {
            all.remove(&self.0);
        }
    }
}

/// Ask again while the server is busy, a few times.
pub(crate) fn patient<T>(stop: &AtomicBool, mut ask: impl FnMut() -> Result<T, ImportError>) -> Result<T, MoveError> {
    let mut tries = 0;
    loop {
        if stop.load(Ordering::SeqCst) {
            return Err(MoveError::Stopped);
        }
        match ask() {
            Err(ImportError::Transport(TransportError::RetryLater(Some(wait)))) if tries < TRIES && wait <= LONGEST_WAIT => {
                tries += 1;
                let mut left = wait;
                while !left.is_zero() && !stop.load(Ordering::SeqCst) {
                    let nap = left.min(Duration::from_millis(200));
                    std::thread::sleep(nap);
                    left -= nap;
                }
            }
            r => return r.map_err(MoveError::from),
        }
    }
}

/// Where each note's last change is in the log, in order: a note is copied
/// once that one is.
fn last_seqs(conn: &Connection, library: &str) -> rusqlite::Result<Vec<i64>> {
    conn.prepare(
        "SELECT l.last FROM (SELECT uid, max(seq) AS last FROM hub_log WHERE user_id = ? AND library_id = ? GROUP BY uid) l
         JOIN note_sync n ON n.uid = l.uid WHERE n.deleted = 0 ORDER BY l.last",
    )?
    .query_map([USER, library], |r| r.get(0))?
    .collect()
}

/// Move `conn`'s library to the account `t` is signed in to, at `to` (the
/// server's address, for the devices that ask this Mac); or go on with it.
/// `code`: from the email (`AccountApi::again_code`), only for a library
/// that went back from this account to this Mac before. `Refused` with
/// `bad_code` when it needs one, or another: nothing was changed, here or
/// there, and this hub is open as before. A move that Cancel was pressed for
/// (`cancel_pressed`) is given up, never gone on with: `Cancelled`; or, live
/// already, finished: `too_late`.
pub fn run(conn: &Connection, t: &HttpTransport, to: &str, code: Option<&str>, stop: &AtomicBool, progress: &dyn Fn(Progress)) -> Result<Moved, MoveError> {
    let _at_work = AtWork::on(conn)?;
    let (was, going) = moving::state(conn)?;
    match was {
        State::Moved => return Ok(Moved::default()),
        State::Moving if going != to => return Err(MoveError::Elsewhere(going)),
        _ => {}
    }
    let library = moving::library(conn).ok_or_else(|| MoveError::Local("this library has no id".into()))?;
    let mut too_late = false;
    if was == State::Moving && move_number::there_cancelled(conn) {
        match undo(conn, t, &library, stop) {
            Ok(()) => return Err(MoveError::Cancelled),
            Err(MoveError::Live) => too_late = true,
            Err(e) => return Err(e),
        }
    }
    // Another move than the one it was pressed for. (Too late, it's kept
    // until the move has ended: a run cut off says so the next time.)
    if was == State::Serving {
        move_number::not_cancelled_there(conn)?;
    }
    // It came back, and the server hasn't heard: that first, or the account
    // would stay frozen with this Mac's hub shut too.
    // An account that isn't waiting for that word doesn't stop it: the one
    // it came back from was deleted, or is another. What says so is kept
    // until this one takes the library (`other_account`: it's there still).
    // (Moving too: a start at another account that wasn't answered.)
    if learning_skills_hub::back::under_way(conn)?.is_some() {
        tell_first(conn, t, &library, stop)?;
    }
    let hello = patient(stop, || t.server_hello().map_err(ImportError::Transport))?;
    if hello.get("import").and_then(Value::as_u64) != Some(1) {
        return Err(MoveError::NotSupported);
    }
    let hub_id = hello.get("hub_id").and_then(Value::as_str).unwrap_or_default().to_string();

    // A Mac that never had a device has no log yet: made now, empty.
    if let Some(path) = conn.path().filter(|p| !p.is_empty()) {
        drop(learning_skills_hub::SqliteStorage::open(std::path::Path::new(path))?);
    }
    // Cancel was pressed, and nothing is shut yet that would keep it.
    if stop.load(Ordering::SeqCst) {
        return Err(MoveError::Stopped);
    }
    if !moving::close(conn, to)? {
        return Ok(Moved::default());
    }
    move_number::keep(conn, Way::There)?;
    let ask = |mut body: Value| {
        body["library_id"] = json!(library);
        patient(stop, || t.step("/v1/import", &body))
    };
    // Live in this very account, by another device (this Mac was set up
    // anew, or an iPhone took the library there): nothing is copied, and
    // the Mac goes on as one more device. Its hub stays shut.
    let mut joins = false;
    // Frozen for a way back that this Mac began and left ("the account is
    // gone", and it isn't): nobody else can open it again. Only this very
    // device's is given up; this hub is shut, so one hub is open still.
    let thawed = std::cell::Cell::new(false);
    let start_with = |n: String| {
        let mut body = json!({ "do": "start", "try": n });
        if let Some(code) = code {
            body["code"] = json!(code);
        }
        ask(body)
    };
    // A number that's over (this Mac's cancel arrived after all, or the
    // library went back since): a new one, and once more.
    let start_once = || match start_with(move_number::keep(conn, Way::There)?) {
        Err(MoveError::Stuck { code, .. }) if code == "spent" => start_with(move_number::renew(conn, Way::There)?),
        r => r,
    };
    let start = || match start_once() {
        Err(MoveError::Stuck { code, message }) if code == "going_back" => match thaw(conn, t, &library, stop) {
            Err(MoveError::Stuck { .. }) => Err(MoveError::Stuck { code, message }),
            Err(e) => Err(e),
            Ok(open) => {
                thawed.set(open);
                start_once()
            }
        },
        r => r,
    };
    let started = match start() {
        Ok(v) => v,
        Err(MoveError::Stuck { code, .. }) if code == "ready" => {
            joins = true;
            json!({ "state": "ready" })
        }
        // The account takes changes again, so this hub stays shut whatever
        // the answer: the move goes on later.
        Err(e) if thawed.get() => return Err(e),
        // Refused before anything was copied: as it was. (`Permanent` and
        // the like are answers too: a server that takes no library.)
        Err(e) if was == State::Serving && said_no(&e) => {
            open_again(conn)?;
            return Err(match e {
                MoveError::Stuck { code, message } => MoveError::Refused { code, message },
                e => e,
            });
        }
        // Another account has the library, and it's the one this Mac came
        // back from: this hub was the open one, and is again.
        Err(MoveError::Stuck { code, message }) if code == "other_account" && learning_skills_hub::back::under_way(conn)?.is_some() => {
            open_again(conn)?;
            return Err(MoveError::Refused { code, message });
        }
        // Refused under way. An account may have the library: then it stays
        // closed. Else the server gives up what it has first, and says so.
        Err(MoveError::Stuck { code, message }) if !matches!(code.as_str(), "other_account" | "other_mac") => {
            return match give_up(conn, t, &library, stop) {
                Ok(()) => Err(MoveError::Refused { code, message }),
                Err(MoveError::Live) => Err(MoveError::Stuck { code, message }),
                Err(e) => Err(e),
            };
        }
        Err(e) => return Err(e),
    };
    learning_skills_hub::back::end(conn)?;
    move_number::drop_it(conn, Way::Back)?;
    // A row the server can't take won't be taken later either: said, and it
    // can be given up.
    let ask = |body: Value| {
        ask(body).map_err(|e| match e {
            MoveError::Later(TransportError::Permanent(message) | TransportError::TooBig(message)) => MoveError::Stuck { code: "refused".into(), message },
            e => e,
        })
    };
    let bad = || MoveError::Later(TransportError::Permanent("the server's answer made no sense".into()));
    let ends = last_seqs(conn, &library)?;
    let show = |last: i64| progress(Progress { done: ends.partition_point(|e| *e <= last), total: ends.len() });

    let live = started.get("state").and_then(Value::as_str) == Some("ready");
    if live {
        show(i64::MAX);
    } else {
        let mut last = started.get("last").and_then(Value::as_i64).ok_or_else(bad)?;
        show(last);
        loop {
            let rows = moving::rows(conn, USER, &library, last, ROWS, BYTES)?;
            if rows.is_empty() {
                break;
            }
            let list: Vec<Value> = rows.iter().map(|r| json!([r.seq, r.change_id, r.uid, r.payload, r.created_at])).collect();
            let now = ask(json!({ "do": "rows", "after": last, "rows": list }))?.get("last").and_then(Value::as_i64).ok_or_else(bad)?;
            if now <= last {
                return Err(bad());
            }
            last = now;
            show(last);
        }
        let mut after = started.get("last_rev").and_then(Value::as_str).unwrap_or_default().to_string();
        loop {
            let revs = moving::revs(conn, USER, &library, &after, ROWS)?;
            let Some((end, _)) = revs.last() else { break };
            after = end.clone();
            ask(json!({ "do": "revs", "revs": revs }))?;
        }
    }
    let there = files(conn, t, stop)?;
    let d = moving::digest(conn, USER, &library)?;
    let finish = || if joins { Ok(false) } else { ask(json!({ "do": "finish", "count": d.count, "rows": d.rows, "revs": d.revs })).map(|_| true) };
    // Live already, but with another log than this file's (a copy put back
    // from before the move): the account is asked for everything, and what
    // it lacks goes to it, as with any hub that hasn't this device's log.
    let same = match finish() {
        Ok(same) => same,
        Err(MoveError::Stuck { code, .. }) if live && code == "mismatch" => false,
        Err(e) => return Err(e),
    };

    // Live: from here on this Mac is a device of the account.
    let mut left = Vec::new();
    let mut open = false;
    learning_skills_store::in_tx(conn, || {
        open = !moving::moved(conn)?;
        if open {
            return Ok(());
        }
        move_number::drop_it(conn, Way::There)?;
        if same {
            // The account's hub has this Mac's log: no start over with it.
            write_meta_in(conn, log::META_HUB_ID, &hub_id)?;
        } else {
            learning_skills_sync::start_over_with(conn, &hub_id)?;
        }
        // "Sent" was true of the Mac's hub. Now it's true of the account:
        // whatever isn't known to be there goes with the next sync, a file
        // that came in while the others were copied too.
        for (_, a) in assets::list_since(conn, 0, i64::MAX as usize)? {
            if a.sha256.is_some() && there.get(&a.name) == a.sha256.as_ref() {
                assets::mark_pushed(conn, &a.name)?;
            } else {
                conn.execute("UPDATE assets SET pushed = 0 WHERE name = ?", [&a.name])?;
                left.push(a.name);
            }
        }
        Ok(())
    })?;
    if open {
        return Err(MoveError::Local("the move was given up while it ended".into()));
    }
    Ok(Moved { files_left: left, too_late })
}

/// A definite answer that isn't a yes: not a lost one, nor a busy server's.
pub(crate) fn said_no(e: &MoveError) -> bool {
    match e {
        MoveError::Stuck { .. } | MoveError::SignedOut | MoveError::OverPlan(_) => true,
        MoveError::Later(e) => matches!(e, TransportError::Permanent(_) | TransportError::TooBig(_) | TransportError::UpgradeRequired),
        _ => false,
    }
}

/// The account's files, by name, with their hashes.
pub(crate) fn all_assets(t: &HttpTransport, stop: &AtomicBool) -> Result<HashMap<String, String>, MoveError> {
    let mut there: HashMap<String, String> = HashMap::new();
    let mut since = 0;
    loop {
        let page = patient(stop, || t.assets_page(since).map_err(ImportError::Transport))?;
        for a in page.get("assets").and_then(Value::as_array).into_iter().flatten() {
            if let (Some(name), Some(sha)) = (a.get("name").and_then(Value::as_str), a.get("sha256").and_then(Value::as_str)) {
                there.insert(name.into(), sha.into());
            }
        }
        let next = page.get("next_cursor").and_then(Value::as_i64).unwrap_or(since);
        if page.get("has_more").and_then(Value::as_bool) != Some(true) || next <= since {
            break;
        }
        since = next;
    }
    Ok(there)
}

/// The pictures, recordings and files the account hasn't got go up; what
/// it has then comes back, by name and hash. Those it won't take don't
/// hold up the notes.
fn files(conn: &Connection, t: &HttpTransport, stop: &AtomicBool) -> Result<HashMap<String, String>, MoveError> {
    let mut there = all_assets(t, stop)?;
    let mut full = false;
    let (mut from, mut page) = (0, assets::list_since(conn, 0, ROWS)?);
    while let Some((end, _)) = page.last() {
        let end = *end;
        for (_, a) in page {
            if a.sha256.is_some() && there.get(&a.name) == a.sha256.as_ref() {
                continue;
            }
            // Only as it was recorded: the normal sync judges any other.
            let path = assets::file_in(conn, &a.name).filter(|p| p.is_file());
            let same = path.as_ref().and_then(|p| assets::sha256_file(p).ok()).map(|(sha, _)| sha).filter(|sha| a.sha256.as_ref() == Some(sha));
            let (Some(path), Some(sha), false) = (path, same, full) else { continue };
            match patient(stop, || t.put_file(&a.name, &path, &sha).map_err(ImportError::Transport)) {
                Ok(()) => {
                    there.insert(a.name, sha);
                }
                Err(MoveError::OverPlan(_)) => full = true,
                Err(MoveError::Later(TransportError::Permanent(_) | TransportError::TooBig(_))) => {}
                Err(e) => return Err(e),
            }
        }
        from = end.max(from);
        page = assets::list_since(conn, from, ROWS)?;
    }
    Ok(there)
}

/// Give the move up: what was copied is deleted from the account, and only
/// then does this Mac's hub open again. `Live` once the account has it.
/// Without an answer nothing changes here: the account may be live. `to`
/// is the address `t` is signed in at: only the server the library is
/// under way to can say. Asked also when this Mac isn't moving: a start
/// that reached the server late leaves a copy there, closed to everyone.
/// Kept first (`cancel_pressed`), so it's still cancelled if no answer comes.
pub fn cancel(conn: &Connection, t: &HttpTransport, to: &str, stop: &AtomicBool) -> Result<(), MoveError> {
    let _at_work = AtWork::on(conn)?;
    let (was, going) = moving::state(conn)?;
    match was {
        State::Moved => return Err(MoveError::Live),
        State::Moving if going != to => return Err(MoveError::Elsewhere(going)),
        _ => {}
    }
    let library = moving::library(conn).ok_or_else(|| MoveError::Local("this library has no id".into()))?;
    if cancel_pressed(conn)? { undo(conn, t, &library, stop) } else { give_up(conn, t, &library, stop) }
}

/// Cancel was pressed: kept with the move's number while this Mac's hub is
/// shut for it, so the next `run` gives it up, whatever becomes of the app.
/// `false`: it isn't shut, and there's nothing to keep.
pub fn cancel_pressed(conn: &Connection) -> rusqlite::Result<bool> {
    let mut moving = false;
    learning_skills_store::in_tx(conn, || {
        moving = moving::state(conn)?.0 == State::Moving;
        if moving { move_number::cancel_there(conn) } else { Ok(()) }
    })?;
    Ok(moving)
}

/// Cancel was pressed for the move under way, and the server hasn't said
/// what came of it.
pub fn cancelling(conn: &Connection) -> rusqlite::Result<bool> {
    Ok(moving::state(conn)?.0 == State::Moving && move_number::there_cancelled(conn))
}

/// The move that shut this hub is given up.
fn undo(conn: &Connection, t: &HttpTransport, library: &str, stop: &AtomicBool) -> Result<(), MoveError> {
    // It came back from this very account, which hears that now: nothing
    // was copied there since, as it takes nothing before.
    if learning_skills_hub::back::under_way(conn)?.is_some() && tell_first(conn, t, library, stop)? {
        return open_again(conn);
    }
    give_up(conn, t, library, stop)
}

/// The account this Mac's library moved to was deleted: the Mac is the hub
/// again, over Wi-Fi, and `hub_id` its own hub's id. Its log stops where
/// the move happened, so the Mac, like every device that pairs with it,
/// starts over with it: what the log lacks goes to it again.
///
/// Only when the account is known to be gone: this Mac deleted it
/// (`engine::account_again`), or the person said so when asked. Never on a
/// refused token alone, which a signed-out Mac gets too. `false`: the hub
/// was open already.
pub fn account_gone(conn: &Connection, hub_id: &str) -> Result<bool, MoveError> {
    let _at_work = AtWork::on(conn)?;
    let mut opened = false;
    learning_skills_store::in_tx(conn, || {
        opened = moving::open_after_account(conn)?;
        // (An older app may begin the next one with the same number.)
        move_number::not_cancelled_there(conn)?;
        // A copy under way from that account is nothing now.
        learning_skills_hub::back::end(conn)?;
        if opened { learning_skills_sync::start_over_with(conn, hub_id) } else { Ok(()) }
    })?;
    Ok(opened)
}

/// The account `t` is signed in to hears that its library came back to this
/// Mac. `false`: it isn't the one that waits for that word. (`importing`:
/// it took the library since, and this Mac didn't hear it.)
fn tell_first(conn: &Connection, t: &HttpTransport, library: &str, stop: &AtomicBool) -> Result<bool, MoveError> {
    match crate::go_back::tell(conn, t, library, stop) {
        Err(MoveError::Stuck { code, .. }) if matches!(code.as_str(), "other_library" | "not_started" | "importing" | "newer") => Ok(false),
        r => r.map(|()| true),
    }
}

/// This Mac's hub takes changes again, and the move's number is over.
fn open_again(conn: &Connection) -> Result<(), MoveError> {
    learning_skills_store::in_tx(conn, || {
        moving::open_again(conn)?;
        move_number::drop_it(conn, Way::There)
    })?;
    Ok(())
}

/// The way back this Mac began is given up, by its number: the account is
/// open again (`false`: it had heard that the notes left, and stays shut).
/// Without one, it isn't this Mac's to open.
fn thaw(conn: &Connection, t: &HttpTransport, library: &str, stop: &AtomicBool) -> Result<bool, MoveError> {
    let Some(n) = move_number::kept(conn, Way::Back) else {
        return Err(MoveError::Stuck { code: "not_started".into(), message: "this Mac didn't start going back".into() });
    };
    move_number::cancelling(conn)?;
    match patient(stop, || t.step("/v1/back", &json!({ "do": "cancel", "library_id": library, "try": n }))) {
        // Open to this Mac's move only.
        Err(MoveError::Stuck { code, .. }) if code == "left" => Ok(false),
        r => r.map(|_| true),
    }
}

fn give_up(conn: &Connection, t: &HttpTransport, library: &str, stop: &AtomicBool) -> Result<(), MoveError> {
    let n = move_number::keep(conn, Way::There)?;
    match patient(stop, || t.step("/v1/import", &json!({ "do": "cancel", "library_id": library, "try": n }))) {
        Ok(v) if v.get("cancelled").and_then(Value::as_bool) == Some(true) => open_again(conn),
        Ok(_) => Err(MoveError::Later(TransportError::Permanent("the server's answer made no sense".into()))),
        Err(MoveError::Stuck { code, .. }) if code == "ready" => Err(MoveError::Live),
        // As in `run`: this account never had it, and this hub was open.
        Err(MoveError::Stuck { code, .. }) if code == "other_account" && learning_skills_hub::back::under_way(conn)?.is_some() => open_again(conn),
        Err(e) => Err(e),
    }
}
