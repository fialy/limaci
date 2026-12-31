//! Authors whose packs a person doesn't want to see: the Mac's and the
//! phone's one list. It's kept in the library's `meta`, which never syncs;
//! signed in, `sync` brings it and the account's list on the packs' server
//! together, so it's the same on each device. The author isn't told, and
//! copies already downloaded stay.
//!
//! The network is never waited for with the library held: `sync` reads
//! what's to send, asks the server, then writes, each on its own. What's
//! hidden or unhidden here meanwhile is kept for the next time.

use crate::pack_server::{PackServer, PackServerError};
use crate::{Engine, EngineError};
use learning_skills_net::packs::{Hidden, MAX_HIDDEN, PackError, PacksApi};
use learning_skills_packs::is_author_id;
use learning_skills_store::{read_meta_in, write_meta_in};
use rusqlite::{Connection, Transaction, TransactionBehavior};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::sync::Mutex;

const KEY: &str = "packs.hidden_authors";
/// The longest name kept, in characters.
const MAX_NAME: usize = learning_skills_net::packs::MAX_AUTHOR;

#[derive(Clone, Debug, PartialEq)]
struct Row {
    who: Hidden,
    /// The account's list had it when they were last brought together.
    sent: bool,
}

/// The list as kept.
#[derive(Clone, Debug, Default, PartialEq)]
struct Kept {
    /// Which account it was last brought together with (`account_mark`).
    account: String,
    rows: Vec<Row>,
    /// Unhidden here, when, and the account's list not told yet.
    gone: Vec<(String, i64)>,
}

/// An account in few words that say nothing of it.
pub fn account_mark(server: &str, who: &str) -> String {
    learning_skills_store::assets::sha256_hex(format!("{server}\n{who}").as_bytes())
}

fn read(conn: &Connection) -> Kept {
    let v: Value = read_meta_in(conn, KEY).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null);
    let list = |k: &str| v[k].as_array().cloned().unwrap_or_default();
    let id = |v: &Value| v.as_str().filter(|a| is_author_id(a)).map(str::to_string);
    Kept {
        account: v["account"].as_str().unwrap_or_default().to_string(),
        rows: list("authors")
            .iter()
            .filter_map(|r| {
                let who = Hidden { author_id: id(&r["id"])?, name: r["name"].as_str()?.to_string(), at: r["at"].as_i64()? };
                Some(Row { who, sent: r["sent"].as_bool().unwrap_or(false) })
            })
            .collect(),
        gone: list("gone").iter().filter_map(|g| Some((id(&g["id"])?, g["at"].as_i64()?))).collect(),
    }
}

fn write(conn: &Connection, k: &Kept) -> rusqlite::Result<()> {
    let rows: Vec<Value> = k.rows.iter().map(|r| json!({ "id": r.who.author_id, "name": r.who.name, "at": r.who.at, "sent": r.sent })).collect();
    let gone: Vec<Value> = k.gone.iter().map(|(id, at)| json!({ "id": id, "at": at })).collect();
    write_meta_in(conn, KEY, &json!({ "account": k.account, "authors": rows, "gone": gone }).to_string())
}

/// Read, change and write as one: on the Mac a round writes from the
/// background while a click writes from the front.
fn begin(conn: &Connection) -> rusqlite::Result<Transaction<'_>> {
    Transaction::new_unchecked(conn, TransactionBehavior::Immediate)
}

fn store(tx: Transaction<'_>, k: &Kept) -> rusqlite::Result<()> {
    write(&tx, k)?;
    tx.commit()
}

/// Whom this library hides, the newest first.
pub fn hidden(conn: &Connection) -> Vec<Hidden> {
    let mut all: Vec<Hidden> = read(conn).rows.into_iter().map(|r| r.who).collect();
    all.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| a.author_id.cmp(&b.author_id)));
    all
}

/// "28 December 2026": the day `h` was hidden.
pub fn since(h: &Hidden) -> String {
    learning_skills_packs::long_date(h.at)
}

/// Why an author couldn't be hidden, to say.
pub const TOO_MANY: &str = "You've hidden as many authors as you can. Unhide one in Settings first.";
const NOT_SAVED: &str = "That couldn't be saved. Try again.";

/// Hide `author_id`, shown as `name`, from `now` (Unix seconds). Again
/// changes nothing.
pub fn hide(conn: &Connection, author_id: &str, name: &str, now: i64) -> Result<(), String> {
    if !is_author_id(author_id) {
        return Err("This pack doesn't say who made it, so its author can't be hidden.".into());
    }
    let tx = begin(conn).map_err(|_| NOT_SAVED)?;
    let mut k = read(&tx);
    k.gone.retain(|(g, _)| g != author_id);
    if !k.rows.iter().any(|r| r.who.author_id == author_id) {
        if k.rows.len() >= MAX_HIDDEN {
            return Err(TOO_MANY.into());
        }
        let name = name.chars().filter(|c| !c.is_control()).take(MAX_NAME).collect();
        k.rows.push(Row { who: Hidden { author_id: author_id.into(), name, at: now }, sent: false });
    }
    store(tx, &k).map_err(|_| NOT_SAVED.into())
}

/// Show `author_id`'s packs again, from `now` (Unix seconds).
pub fn unhide(conn: &Connection, author_id: &str, now: i64) -> Result<(), String> {
    let tx = begin(conn).map_err(|_| NOT_SAVED)?;
    let mut k = read(&tx);
    let before = k.rows.len();
    k.rows.retain(|r| r.who.author_id != author_id);
    if k.rows.len() == before {
        return Ok(());
    }
    // Even one never sent: another device may have hidden them too.
    k.gone.retain(|(g, _)| g != author_id);
    k.gone.push((author_id.into(), now));
    if k.gone.len() > MAX_HIDDEN {
        k.gone.remove(0);
    }
    store(tx, &k).map_err(|_| NOT_SAVED.into())
}

/// What the account's list isn't told yet.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToSend {
    add: Vec<Hidden>,
    remove: Vec<(String, i64)>,
}

/// The list as it stands for `account`: with another account than last
/// time, all of it is new to that one, and what was unhidden was the
/// other's.
fn kept_for(conn: &Connection, account: &str) -> Kept {
    let mut k = read(conn);
    if !k.account.is_empty() && k.account != account {
        k.rows.iter_mut().for_each(|r| r.sent = false);
        k.gone.clear();
    }
    k.account = account.into();
    k
}

/// What's to send to `account`, which the list is from now on: what's
/// unhidden after this is for that one.
pub fn to_send(conn: &Connection, account: &str) -> rusqlite::Result<ToSend> {
    let tx = begin(conn)?;
    let k = kept_for(&tx, account);
    store(tx, &k)?;
    Ok(ToSend { add: k.rows.into_iter().filter(|r| !r.sent).map(|r| r.who).collect(), remove: k.gone })
}

/// What came of a round with the server.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Round {
    added: HashSet<String>,
    /// As sent: unhidden again since is a new one to send.
    removed: HashSet<(String, i64)>,
    /// The account's list after them; `None`: the round was cut off.
    list: Option<Vec<Hidden>>,
}

/// Fills `round` as it goes: what the server took counts, even if it then
/// asks for a pause.
fn talk(api: &dyn PacksApi, token: &str, send: &ToSend, round: &mut Round) -> Result<(), PackError> {
    // First, so there's room. One hidden on another device since stays: the
    // later of the two counts. (The server keeps the first time someone was
    // hidden, so hiding them again there doesn't make it later.)
    let there = if send.remove.is_empty() { vec![] } else { api.hidden(token)? };
    for (id, at) in &send.remove {
        if there.iter().any(|h| h.author_id == *id && h.at <= *at) {
            api.unhide(token, id)?;
        }
        round.removed.insert((id.clone(), *at));
    }
    for h in &send.add {
        match api.hide(token, h) {
            Ok(()) => {
                round.added.insert(h.author_id.clone());
            }
            // The account's list is full, or won't have this one: it stays
            // hidden here.
            Err(PackError::Refused { .. }) => {}
            Err(e) => return Err(e),
        }
    }
    round.list = Some(api.hidden(token)?);
    Ok(())
}

/// The account's list, with what was hidden and unhidden here since.
pub fn merge(conn: &Connection, account: &str, round: &Round) -> rusqlite::Result<()> {
    let tx = begin(conn)?;
    let mut k = kept_for(&tx, account);
    k.gone.retain(|g| !round.removed.contains(g));
    let Some(list) = &round.list else {
        k.rows.iter_mut().filter(|r| round.added.contains(&r.who.author_id)).for_each(|r| r.sent = true);
        return store(tx, &k);
    };
    let theirs: HashSet<&str> = list.iter().map(|h| h.author_id.as_str()).collect();
    let own = std::mem::take(&mut k.rows);
    k.rows = list.iter().filter(|h| !k.gone.iter().any(|(g, _)| *g == h.author_id)).map(|h| Row { who: h.clone(), sent: true }).collect();
    // One the account had, or was just given, and has no more was unhidden
    // on another device.
    k.rows.extend(own.into_iter().filter(|r| !r.sent && !theirs.contains(r.who.author_id.as_str()) && !round.added.contains(&r.who.author_id)));
    store(tx, &k)
}

/// One round at a time: an older answer written after a newer one would
/// bring back whom it hadn't heard of.
static ROUND: Mutex<()> = Mutex::new(());

/// Bring this library's list and the account's together: `read` gives
/// what's to send, `write` takes what came back, and nothing is held
/// between them. On an error the list here stays as it is, and only what
/// the server didn't take is sent the next time. Blocks on the network.
pub fn sync<E: From<PackError>>(api: &dyn PacksApi, token: &str, read: impl FnOnce() -> Result<ToSend, E>, write: impl FnOnce(&Round) -> Result<(), E>) -> Result<(), E> {
    let _one = ROUND.lock().unwrap_or_else(|e| e.into_inner());
    let send = read()?;
    let mut round = Round::default();
    let said = talk(api, token, &send, &mut round);
    if said.is_ok() || !round.added.is_empty() || !round.removed.is_empty() {
        write(&round)?;
    }
    Ok(said?)
}

fn said(message: String) -> EngineError {
    EngineError::Other { message }
}

impl Engine {
    /// Whom this library hides, the newest first.
    pub fn pack_hidden(&self) -> Result<Vec<Hidden>, EngineError> {
        self.with(|s| Ok(hidden(&s.conn)))
    }

    pub fn pack_hide(&self, author_id: String, name: String) -> Result<(), EngineError> {
        self.with(|s| hide(&s.conn, &author_id, &name, learning_skills_store::now()).map_err(said))
    }

    pub fn pack_unhide(&self, author_id: String) -> Result<(), EngineError> {
        self.with(|s| unhide(&s.conn, &author_id, learning_skills_store::now()).map_err(said))
    }

    /// `sync` with the account signed in to `server`; signed out, or with a
    /// server that keeps no such list, nothing.
    pub fn pack_hidden_sync(&self, server: &PackServer, tokens: &dyn crate::account::TokenStore) -> Result<(), PackServerError> {
        let Some((token, account)) = server.account(tokens) else { return Ok(()) };
        let r = sync(
            server.api(),
            &token,
            || self.with(|s| Ok(to_send(&s.conn, &account)?)).map_err(Failed::Here),
            |round| self.with(|s| Ok(merge(&s.conn, &account, round)?)).map_err(Failed::Here),
        );
        match r {
            Ok(()) | Err(Failed::There(PackError::NotFound)) => Ok(()),
            Err(Failed::There(e)) => Err(e.into()),
            Err(Failed::Here(e)) => Err(PackServerError::Refused { message: e.to_string() }),
        }
    }
}

enum Failed {
    Here(EngineError),
    There(PackError),
}

impl From<PackError> for Failed {
    fn from(e: PackError) -> Self {
        Failed::There(e)
    }
}
