//! Pairing with a Mac that has another library (library-id-check.md):
//! refused on this device, before anything here changes. A pairing
//! doesn't change the library id a device has, so going on would send
//! this library's notes into the other one.
//!
//! Unless the person says that's what they want, for a new Mac or one that
//! lost its notes: `put_notes_on_other_mac`. Then this device takes the
//! Mac's library id, reads its log from the start and sends what it lacks,
//! so the two become one library, on both. The Mac changes nothing. Its
//! answer to the code is kept in memory until then.

use crate::account::{TokenStore, saved};
use crate::{Engine, EngineError, META_HUB_NEXT_TOKEN, META_HUB_PIN, META_HUB_TLS_PORT, PairLinkResult};
use learning_skills_net::{HttpTransport, PairLink, Paired, Pin};
use learning_skills_store::{log, write_meta_in};
use learning_skills_sync::{Transport, TransportError};
use rusqlite::Connection;
use std::time::{Duration, Instant};

/// Said on the pairing screen.
pub const ANOTHER_LIBRARY: &str = "That Mac has a different library from the notes on this device, so they weren\u{2019}t paired. Nothing was sent, and nothing here changed.";

/// `answered`: the library of the Mac that took the code. A device that
/// has never synced takes any; one with a library only its own, on
/// whatever Mac it is now.
/// Whatever else the Mac says of itself (its name, its hub id) is only its
/// word, so nothing makes an exception: not even the Mac this device syncs
/// with, whose library was another one all along (paired before this
/// check) or was replaced since. Going on would mix the two.
pub(crate) fn check(conn: &Connection, answered: &str) -> Result<(), EngineError> {
    if answered.is_empty() {
        return Err(EngineError::Other { message: "That Mac didn\u{2019}t say which library it has, so it wasn\u{2019}t paired. Update Limaci on your Mac, then try again.".into() });
    }
    let ours = log::library_id(conn);
    if log::enabled(conn) && !ours.is_empty() && ours != answered {
        return Err(EngineError::Other { message: ANOTHER_LIBRARY.into() });
    }
    Ok(())
}

const SIGNED_IN: &str = "This device syncs through your account. Sign out first, then pair with your Mac.";
const MAC_MOVED: &str = "That Mac moved its notes to an account. Sign in to that account on this device instead.";

/// The answer is good for as long as the Mac keeps an older pairing of
/// this device beside it (`net::pairing::Before`).
const GOOD_FOR: Duration = Duration::from_secs(10 * 60);

/// A Mac that took the code, and whose library is another.
pub(crate) struct OtherMac {
    paired: Paired,
    /// Paired by link: its name and its key. By code: neither.
    link: Option<(String, Pin)>,
    host: String,
    port: u16,
    /// This device's library then.
    ours: String,
    pub(crate) at: Instant,
}

impl Engine {
    fn other_mac_now(&self) -> std::sync::MutexGuard<'_, Option<OtherMac>> {
        self.other_mac.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// `e`, why a pairing didn't happen: if the library was why, the Mac's
    /// answer is kept for the person's choice.
    pub(crate) fn hold_other_mac(&self, e: &EngineError, paired: &Paired, link: Option<&PairLink>, host: &str, port: u16) {
        if !matches!(e, EngineError::Other { message } if message == ANOTHER_LIBRARY) {
            return;
        }
        let Ok(ours) = self.with(|s| Ok(log::library_id(&s.conn))) else { return };
        *self.other_mac_now() = Some(OtherMac { paired: paired.clone(), link: link.map(|l| (l.name.clone(), l.pin)), host: host.into(), port, ours, at: Instant::now() });
    }

    /// Whether the last pairing stopped because that Mac has another
    /// library, and its notes and this device's can still be put together
    /// (`put_notes_on_other_mac`).
    pub fn other_mac_waits(&self) -> bool {
        self.other_mac_now().as_ref().is_some_and(|m| m.at.elapsed() < GOOD_FOR)
    }

    /// The person chose another way: the Mac's answer is forgotten. Nothing
    /// was sent, and nothing here changed.
    pub fn leave_other_mac(&self) {
        *self.other_mac_now() = None;
    }

    /// Put this device's notes on the Mac that has another library, and its
    /// notes here. Only after the person was asked: it can't be undone in
    /// one step. Keep the token, and sync with it as after any pairing; the
    /// notes go with the next syncs. Stopped before it returns, the device
    /// pairs again, with the same Mac, and goes on.
    /// `tokens`: where the account is kept, if this device is signed in to
    /// one (then it's refused).
    /// The app starts no round meanwhile, and asks `sync_place` before each:
    /// stopped before it kept the new pairing, the old one is never synced
    /// with again.
    pub fn put_notes_on_other_mac(&self, tokens: &dyn TokenStore) -> Result<PairLinkResult, EngineError> {
        // No round with the old Mac is under way while the library changes.
        let _round = self.round()?;
        if saved(tokens).is_some_and(|a| a.token.is_some()) {
            return Err(EngineError::Other { message: SIGNED_IN.into() });
        }
        let (paired, link, host, port, ours) = match &*self.other_mac_now() {
            Some(m) if m.at.elapsed() < GOOD_FOR => (m.paired.clone(), m.link.clone(), m.host.clone(), m.port, m.ours.clone()),
            _ => return Err(EngineError::CodeExpired),
        };
        // From the network: kept only if they look like what they should be.
        let id = |s: &str| !s.is_empty() && s.len() <= 128 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if !id(&paired.hub_id) || !id(&paired.library_id) || paired.token.is_empty() || paired.token.len() > crate::caps::TOKEN {
            return Err(EngineError::Other { message: "That Mac\u{2019}s answer made no sense, so it wasn\u{2019}t paired.".into() });
        }
        // A Mac whose notes are in an account takes none: asked before
        // anything here changes. (A read; nothing of this device's goes.)
        let addr = format!("{host}:{port}");
        let t = match &link {
            Some((_, pin)) => HttpTransport::pinned(&addr, &paired.token, pin),
            None => HttpTransport::new(&addr, &paired.token),
        };
        crate::guard(|| {
            t.pull(None, 1).map(drop).map_err(|e| match e {
                TransportError::Moved(_) => EngineError::Other { message: MAC_MOVED.into() },
                e => e.into(),
            })
        })?;
        self.with(|s| {
            // Still the Mac that was asked about: the person may have turned
            // back, or paired once more, meanwhile.
            let mut held = self.other_mac_now();
            if log::library_id(&s.conn) != ours || held.as_ref().is_none_or(|m| m.paired.token != paired.token) {
                return Err(EngineError::CodeExpired);
            }
            // All or nothing: never the Mac's id with the old Mac's place
            // in the log, nor the other way round.
            learning_skills_store::in_tx(&s.conn, || {
                write_meta_in(&s.conn, log::META_LIBRARY_ID, &paired.library_id)?;
                learning_skills_sync::start_afresh_with(&s.conn, &paired.hub_id)?;
                match &link {
                    Some((_, pin)) => {
                        write_meta_in(&s.conn, META_HUB_PIN, &pin.to_text())?;
                        write_meta_in(&s.conn, META_HUB_TLS_PORT, &port.to_string())?;
                    }
                    None => {
                        for key in [META_HUB_PIN, META_HUB_TLS_PORT] {
                            s.conn.execute("DELETE FROM meta WHERE key = ?", [key])?;
                        }
                    }
                }
                write_meta_in(&s.conn, META_HUB_NEXT_TOKEN, "")
            })?;
            *held = None;
            Ok(())
        })?;
        Ok(PairLinkResult { token: paired.token, hub_id: paired.hub_id, hub_name: link.map(|l| l.0).unwrap_or_default(), host, port })
    }
}
