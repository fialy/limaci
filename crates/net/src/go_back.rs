//! An account's library going back to this Mac and its Wi-Fi hub
//! (back-to-wifi.md §1): the move (`move_library`), backwards, with the
//! same rule: at any moment exactly one hub takes changes for a library.
//!
//! 1. The files this Mac lacks come here, while every device syncs on. One
//!    the server has and can't be got stops it: nothing was changed. (Each
//!    is checked by reading it; another under its name is kept beside it.)
//! 2. The server freezes the account: it takes no change and no file, and
//!    every device keeps its own, and waits.
//! 3. Its log comes here into a table of its own (`hub::back`), and is
//!    compared with what the server said it must come to; then the files
//!    that came to the server since 1. One that can't be got: the account
//!    is opened again. (The server deletes its copy 30 days later: nothing
//!    may be left that only it has.) Then, in one transaction, the copy
//!    becomes this hub's log and the hub opens.
//! 4. The server is told; from then on it answers every device that the
//!    notes went back to the Mac.
//!
//! `run` again after any stop goes on from there. Cut off after 3, the
//! account isn't: the server stays frozen until it's told, and never opens
//! by itself. The caller's own connection, with no lock held.

use crate::HttpTransport;
use crate::client::ImportError;
use crate::move_library::{AtWork, MoveError, Progress, all_assets, patient, said_no};
use crate::move_number;
use learning_skills_hub::back::{self, Way};
use learning_skills_hub::moving::{self, Digest, Row, State};
use learning_skills_store::{assets, log, write_meta_in};
use learning_skills_sync::TransportError;
use learning_skills_sync::exact::{self, NotGot};
use learning_skills_sync::files::FileOptions;
use rusqlite::Connection;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering};

/// What's done, and what isn't.
#[derive(Debug, Default, PartialEq)]
pub struct WentBack {
    /// Files nobody has given the server, or that it lost: listed there,
    /// or named in a note here, and on neither. A device that has one
    /// brings it when it pairs with this Mac.
    pub files_missing: Vec<String>,
    /// This Mac is the hub again, and the server hasn't taken that in, and
    /// why: the account stays shut to every device until it has. `run`
    /// again, at the app's next start, tells it (signed out: after signing
    /// in to that account again).
    pub not_told: Option<MoveError>,
}

fn bad() -> MoveError {
    MoveError::Later(TransportError::Permanent("the server's answer made no sense".into()))
}

/// Take the library back from the account `t` is signed in to, at `to`; or
/// go on with it. `hub_id`: this Mac's own hub's. `code`: the one from the
/// email (`AccountApi::back_code`), to begin with; going on needs none.
/// `Refused` with `bad_code` when it needs a new one: nothing is frozen,
/// and nothing of it is left here.
pub fn run(conn: &Connection, t: &HttpTransport, to: &str, hub_id: &str, code: Option<&str>, stop: &AtomicBool, progress: &dyn Fn(Progress)) -> Result<WentBack, MoveError> {
    run_writing(conn, t, to, hub_id, code, stop, progress, &FileOptions::default())
}

/// `run`, writing files as `write` does (tests: as on a full disk).
#[doc(hidden)]
#[allow(clippy::too_many_arguments)]
pub fn run_writing(conn: &Connection, t: &HttpTransport, to: &str, hub_id: &str, code: Option<&str>, stop: &AtomicBool, progress: &dyn Fn(Progress), write: &FileOptions) -> Result<WentBack, MoveError> {
    let _at_work = AtWork::on(conn)?;
    let library = moving::library(conn).ok_or_else(|| MoveError::Local("this library has no id".into()))?;
    let ask = |mut body: Value| {
        body["library_id"] = json!(library);
        patient(stop, || t.step("/v1/back", &body))
    };
    let before = back::under_way(conn)?;
    if before == Some(Way::Switched) {
        let files_missing = assets::missing(conn)?.into_iter().map(|a| a.name).collect();
        return Ok(WentBack { files_missing, not_told: tell(conn, t, &library, stop).err() });
    }
    match moving::state(conn)? {
        // On its way there: that's finished or cancelled first.
        (State::Moving, _) => return Err(MoveError::Busy),
        (State::Moved, going) if going != to => return Err(MoveError::Elsewhere(going)),
        (State::Moved, _) => {}
        // This Mac is the hub: it came back already, or never went. Its log
        // is the one in use, and never replaced by an old copy. (Signed in
        // without a move, `move_library::run` joins the account first.)
        (State::Serving, _) => return Err(MoveError::Refused { code: "not_moved".into(), message: "this Mac's notes sync over Wi-Fi already".into() }),
    }
    // A cancel whose answer was lost may still arrive: this Mac never goes
    // on with that number. It's asked once more, and then begun anew.
    let before = if before.is_some() && move_number::cancelled(conn) {
        match give_up(conn, &ask) {
            Ok(()) | Err(MoveError::Stuck { .. } | MoveError::Live) => None,
            Err(e) => return Err(e),
        }
    } else {
        before
    };
    if before.is_none() {
        if code.is_none() {
            return Err(MoveError::Refused { code: "bad_code".into(), message: "it takes a code from the email".into() });
        }
        match files(conn, t, write, stop) {
            // Gone back already (this is an older file of this Mac's, and
            // the server's copy is deleted), or a server that knows none of
            // this: `start` says which.
            Ok(_) | Err(MoveError::Later(TransportError::WentBack | TransportError::Permanent(_))) => {}
            Err(e) => return Err(e),
        }
        // Given up during the last file: nothing was begun.
        if stop.load(Ordering::SeqCst) {
            return Err(MoveError::Stopped);
        }
    }
    let n = begin(conn, before.is_some())?;
    let started = match ask(json!({ "do": "start", "try": n, "code": code })) {
        Ok(v) => v,
        // The server never took this number: it's given up before anything
        // else, so that no start still on its way counts.
        Err(MoveError::Stuck { code, message }) if code == "bad_code" => {
            return match give_up(conn, &ask) {
                Err(e @ (MoveError::Later(_) | MoveError::Stopped | MoveError::SignedOut | MoveError::Local(_))) => Err(e),
                _ => Err(MoveError::Refused { code, message }),
            };
        }
        // Given up from elsewhere, or over: nothing is frozen for it.
        Err(MoveError::Stuck { code, message }) if code == "spent" => {
            end(conn)?;
            return Err(MoveError::Refused { code, message });
        }
        Err(e) if before.is_none() && said_no(&e) => {
            // Refused, and nothing was frozen: as it was.
            end(conn)?;
            return Err(match e {
                MoveError::Stuck { code, message } => MoveError::Refused { code, message },
                // An older server.
                MoveError::Later(TransportError::Permanent(_)) => MoveError::NotSupported,
                e => e,
            });
        }
        Err(e) => return Err(e),
    };
    let text = |k: &str| started.get(k).and_then(Value::as_str).map(str::to_string);
    let theirs = match (started.get("count").and_then(Value::as_i64), text("rows"), text("revs")) {
        (Some(count), Some(rows), Some(revs)) => Digest { count, rows, revs },
        _ => return Err(bad()),
    };

    // It had gone back, and this is an older file of this Mac's (put back
    // from a backup). The server's copy is what it lacks, for 30 days; after
    // that its own log is all there is.
    if theirs.count == 0 && started.get("state").and_then(Value::as_str) == Some("left") {
        learning_skills_store::in_tx(conn, || {
            back::end(conn)?;
            move_number::drop_it(conn, move_number::Way::Back)?;
            moving::open_after_account(conn)?;
            learning_skills_sync::start_over_with(conn, hub_id)
        })?;
        return Ok(WentBack { files_missing: vec![], not_told: None });
    }

    match copy_and_switch(conn, t, &library, hub_id, &ask, &theirs, progress, write, stop) {
        Ok(files_missing) => Ok(WentBack { files_missing, not_told: tell(conn, t, &library, stop).err() }),
        // What waiting doesn't cure (a file that can't be got, a full disk
        // here, a list that isn't right): the account is opened again, so
        // the other devices don't wait for it to be put right. Never once
        // this hub is open. (Not heard: it's still frozen, and `run` or
        // `cancel` goes on. Offline, busy or signed out, `run` does.)
        Err(e) => {
            let lasts = match &e {
                MoveError::Stuck { .. } | MoveError::Local(_) => true,
                MoveError::Later(e) => matches!(e, TransportError::Permanent(_) | TransportError::TooBig(_)),
                _ => false,
            };
            let left = started.get("state").and_then(Value::as_str) == Some("left");
            if lasts && !left && moving::state(conn)?.0 == State::Moved {
                // On a full disk this may fail: the next `run` asks again.
                let _ = give_up(conn, &ask);
            }
            Err(e)
        }
    }
}

/// The frozen account's log, then the files that came to it since; checked,
/// and this Mac's hub opens on them. The files the server hasn't got.
#[allow(clippy::too_many_arguments)]
fn copy_and_switch(
    conn: &Connection,
    t: &HttpTransport,
    library: &str,
    hub_id: &str,
    ask: &dyn Fn(Value) -> Result<Value, MoveError>,
    theirs: &Digest,
    progress: &dyn Fn(Progress),
    write: &FileOptions,
    stop: &AtomicBool,
) -> Result<Vec<String>, MoveError> {
    let total = usize::try_from(theirs.count).unwrap_or(0);
    let done = |conn: &Connection| conn.query_row("SELECT count(*) FROM hub_back", [], |r| r.get::<_, i64>(0)).map(|n| usize::try_from(n).unwrap_or(0));
    progress(Progress { done: done(conn)?, total });
    loop {
        let last = back::last(conn)?;
        let page = ask(json!({ "do": "rows", "after": last }))?;
        let rows: Vec<Row> = page.get("rows").cloned().and_then(|r| serde_json::from_value::<Vec<(i64, String, String, String, i64)>>(r).ok()).ok_or_else(bad)?.into_iter().map(|(seq, change_id, uid, payload, created_at)| Row { seq, change_id, uid, payload, created_at }).collect();
        if rows.is_empty() {
            break;
        }
        let mut at = last;
        for r in &rows {
            if r.seq <= at || !moving::sound(r) {
                return Err(MoveError::Stuck { code: "unreadable".into(), message: "the account's list has a change that can't be read; nothing was switched".into() });
            }
            at = r.seq;
        }
        back::add(conn, &rows)?;
        let now = done(conn)?;
        progress(Progress { done: now, total });
        // More than there are: not the list the server spoke of.
        if now > total {
            break;
        }
    }
    let mut revs: Vec<(String, i64)> = vec![];
    loop {
        let after = revs.last().map_or("", |r| r.0.as_str());
        let page = ask(json!({ "do": "revs", "after": after }))?;
        let more = page.get("revs").cloned().and_then(|r| serde_json::from_value::<Vec<(String, i64)>>(r).ok()).ok_or_else(bad)?;
        if more.is_empty() {
            break;
        }
        let mut at = after.to_string();
        for (uid, rev) in &more {
            if *uid <= at || !moving::sound_rev(uid, *rev) {
                return Err(bad());
            }
            at = uid.clone();
        }
        revs.extend(more);
    }
    if back::digest(conn, &revs)? != *theirs {
        back::again(conn)?;
        return Err(MoveError::Stuck { code: "mismatch".into(), message: "the copy isn't the same as the account's notes; nothing was switched".into() });
    }
    // None comes any more.
    let files_missing = files(conn, t, write, stop)?;

    // Cancelled during the last file: with the mark read as the switch is
    // written, it's either given up or was too late, never both.
    let mut given_up = false;
    learning_skills_store::in_tx(conn, || {
        given_up = stop.load(Ordering::SeqCst) || move_number::cancelled(conn);
        if given_up {
            return Ok(());
        }
        if back::switch(conn, library, &revs)? {
            // The hub has the log this Mac read, at the same places.
            write_meta_in(conn, log::META_HUB_ID, hub_id)
        } else {
            learning_skills_sync::start_over_with(conn, hub_id)
        }
    })?;
    if given_up {
        return Err(MoveError::Stopped);
    }
    Ok(files_missing)
}

/// This Mac's hub is open: the server may say so. Not taken in, the account
/// stays frozen. (`not_started`: it isn't frozen, as when the server was
/// restored from a backup.)
pub(crate) fn tell(conn: &Connection, t: &HttpTransport, library: &str, stop: &AtomicBool) -> Result<(), MoveError> {
    let n = move_number::keep(conn, move_number::Way::Back)?;
    let v = patient(stop, || t.step("/v1/back", &json!({ "do": "left", "library_id": library, "try": n })))?;
    if v.get("state").and_then(Value::as_str) != Some("left") {
        return Err(bad());
    }
    end(conn)
}

/// Every file the account has comes here, unless its very bytes are here
/// already: read and checked by its hash, never taken from a record, as
/// the server deletes its copy. One that can't is an error (`file`). Another
/// file under the same name (damaged, or changed) is kept beside it
/// (`exact`). Returned: those the server names and hasn't got itself. (What
/// this Mac has and the account hasn't stays waiting, for this Mac's own
/// hub.)
fn files(conn: &Connection, t: &HttpTransport, write: &FileOptions, stop: &AtomicBool) -> Result<Vec<String>, MoveError> {
    let mut there: Vec<(String, String)> = all_assets(t, stop)?.into_iter().collect();
    there.sort();
    let mut absent = vec![];
    for (name, sha) in there {
        // The server slows a device that asks fast: waited for.
        let got = patient(stop, || match exact::fetch(conn, t, &name, &sha, write) {
            // The server has it and can't read it.
            Err(NotGot::Hub(TransportError::RetryLater(None))) => Ok(Err(NotGot::Bad("the server can't read it now".into()))),
            Err(NotGot::Hub(e)) => Err(ImportError::Transport(e)),
            got => Ok(got),
        })?;
        match got {
            Ok(true) => {}
            Ok(false) => {
                // Nor is it here, whatever the record says: a missing one,
                // which the Account page lists and a device may bring.
                if assets::file_in(conn, &name).is_none_or(|p| !p.is_file()) {
                    conn.execute("UPDATE assets SET have = 0 WHERE name = ?", [&name])?;
                }
                absent.push(name);
            }
            Err(NotGot::Full) => return Err(MoveError::Local("this Mac's disk is full".into())),
            Err(NotGot::Store(e)) => return Err(e.into()),
            Err(NotGot::Hub(e)) => return Err(e.into()),
            Err(NotGot::Bad(why)) => {
                return Err(MoveError::Stuck { code: "file".into(), message: format!("the file {name} couldn't be copied from the server ({why}); nothing was switched") });
            }
        }
    }
    Ok(absent)
}

/// Begin with a new number, or go on with the one that's kept.
fn begin(conn: &Connection, goes_on: bool) -> rusqlite::Result<String> {
    let mut n = String::new();
    learning_skills_store::in_tx(conn, || {
        back::begin(conn)?;
        n = if goes_on { move_number::keep(conn, move_number::Way::Back)? } else { move_number::renew(conn, move_number::Way::Back)? };
        Ok(())
    })?;
    Ok(n)
}

/// Nothing of the way back is left here.
fn end(conn: &Connection) -> Result<(), MoveError> {
    learning_skills_store::in_tx(conn, || {
        back::end(conn)?;
        move_number::drop_it(conn, move_number::Way::Back)
    })?;
    Ok(())
}

/// The account takes changes again, and its start does nothing if it's
/// still on its way. Marked here before it's sent (`cancelled`): not heard,
/// the next `run` or `cancel` asks again, and never goes on. `Live`: the
/// server has it that the notes are on this Mac.
fn give_up(conn: &Connection, ask: &dyn Fn(Value) -> Result<Value, MoveError>) -> Result<(), MoveError> {
    let n = move_number::keep(conn, move_number::Way::Back)?;
    move_number::cancelling(conn)?;
    match ask(json!({ "do": "cancel", "try": n })) {
        Ok(v) if v.get("cancelled").and_then(Value::as_bool) == Some(true) => end(conn),
        Ok(_) => Err(bad()),
        Err(MoveError::Stuck { code, .. }) if code == "left" => {
            end(conn)?;
            Err(MoveError::Live)
        }
        // It's frozen for another, or isn't this Mac's: not by this number.
        Err(e @ MoveError::Stuck { .. }) => {
            end(conn)?;
            Err(e)
        }
        Err(e) => Err(e),
    }
}

/// Cancel was pressed for the way back under way: kept at once, so that
/// it's never gone on with, whatever is heard of it.
pub fn cancel_pressed(conn: &Connection) -> rusqlite::Result<()> {
    learning_skills_store::in_tx(conn, || if back::under_way(conn)? == Some(Way::Copying) { move_number::cancelling(conn) } else { Ok(()) })
}

/// It's given up, and the server hasn't said it knows: until then the
/// account takes no changes from any device.
pub fn cancelling(conn: &Connection) -> rusqlite::Result<bool> {
    Ok(back::under_way(conn)? == Some(Way::Copying) && move_number::cancelled(conn))
}

/// Give it up: the account takes changes again. Never once this Mac's hub
/// is open (`Live`).
pub fn cancel(conn: &Connection, t: &HttpTransport, to: &str, stop: &AtomicBool) -> Result<(), MoveError> {
    let _at_work = AtWork::on(conn)?;
    if back::under_way(conn)? == Some(Way::Switched) {
        return Err(MoveError::Live);
    }
    match moving::state(conn)? {
        (State::Moving, _) => return Err(MoveError::Busy),
        (State::Moved, going) if going != to => return Err(MoveError::Elsewhere(going)),
        (State::Moved, _) => {}
        (State::Serving, _) => return Err(MoveError::Live),
    }
    // Only its files were on their way: the server was never asked to start.
    if back::under_way(conn)?.is_none() {
        return Ok(());
    }
    let library = moving::library(conn).ok_or_else(|| MoveError::Local("this library has no id".into()))?;
    let ask = |mut body: Value| {
        body["library_id"] = json!(library);
        patient(stop, || t.step("/v1/back", &body))
    };
    give_up(conn, &ask)
}
