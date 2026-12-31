//! A sync round with the account's server (design §9 step 4): the same
//! round as with the Mac (`Engine::sync_round`), over the same transport,
//! with the address and token kept at sign-in.
//!
//! It never goes anywhere else: the caller gives no address, a paired
//! Mac's address, token and pinned key are never read, and the transport
//! follows no redirect.

use crate::account::{TokenStore, saved};
use crate::{Engine, EngineError, RoundWith, SyncReport};
use learning_skills_net::HttpTransport;
use learning_skills_store::log;
use learning_skills_sync::Transport;

/// The server's full disk, as `MAC_DISK_FULL` for the Mac's.
pub const SERVER_DISK_FULL: &str = "The server is out of space, so syncing stopped. Nothing was lost: your changes are kept here, and syncing goes on once it has space.";

/// What's said when the account has no room for new files, which stay on
/// `here` (“this Mac”, “this device”), or, with `all`, for any change: every
/// device is refused then, so no new change of another one arrives either.
/// True whatever else goes on: when only a file was refused, it isn't known
/// here whether a change to a note would still be taken. (Deleting isn't
/// suggested: it gives no room back yet.)
pub fn no_room(here: &str, all: bool) -> String {
    let what = if all {
        "Your account is full. For now, new changes stay on the device where you make them. You can keep writing.".to_string()
    } else {
        format!("Your account has no room for new pictures, recordings and files. They stay on {here} for now. Notes need much less room, so you can keep writing.")
    };
    format!("{what} Need more room? Write to feedback@limaci.com.")
}

/// A round that finished.
#[derive(Clone, Debug, PartialEq)]
pub struct AccountRound {
    pub report: SyncReport,
    /// The account has no room (`no_room`): what's waiting here stays until
    /// there is. What other devices changed still came.
    pub full: Option<String>,
}

/// Why a round with the account didn't finish. Whatever it is, what's
/// waiting stays on this device.
#[derive(Debug, thiserror::Error)]
pub enum AccountSyncError {
    /// Never signed in, signed out here, or this device was removed from
    /// the account (or the account deleted): sign in to go on.
    #[error("You\u{2019}re signed out. Your notes and changes are kept on this device; sign in to sync them.")]
    SignedOut,
    #[error("The server can\u{2019}t be reached. Your changes are kept on this device.")]
    Offline,
    /// The server is newer than this app.
    #[error("Update Limaci to keep syncing. Your changes are kept on this device.")]
    UpdateNeeded,
    /// The notes went back to the Mac: pair with it.
    #[error("{}", learning_skills_sync::WENT_BACK)]
    WentBack,
    #[error(transparent)]
    Other(EngineError),
}

impl Engine {
    /// One round with the account in `tokens`. The network runs with the
    /// engine's lock released, as in every round.
    pub fn sync_with_account(&self, tokens: &dyn TokenStore, on_wifi: bool, svg_width: u32) -> Result<AccountRound, AccountSyncError> {
        let r = self.sync_with_account_via(&|server, token| Box::new(HttpTransport::new(server, token)), tokens, on_wifi, svg_width);
        // Turned away after a deletion whose answer was lost: that's how
        // it's known to be done. Not known, it's asked again next time.
        if matches!(r, Err(AccountSyncError::SignedOut)) {
            let _ = crate::account_again::settle_deletion(tokens);
        }
        r
    }

    /// The same, over the transport `to` makes for the saved server and
    /// token.
    pub fn sync_with_account_via(&self, to: &dyn Fn(&str, &str) -> Box<dyn Transport>, tokens: &dyn TokenStore, on_wifi: bool, svg_width: u32) -> Result<AccountRound, AccountSyncError> {
        // The sign-in is read once the round before is over: signed out
        // meanwhile, this one sends nothing.
        let round = self.round().map_err(AccountSyncError::Other)?;
        let Some(account) = saved(tokens) else { return Err(AccountSyncError::SignedOut) };
        let Some(token) = account.token.as_deref() else { return Err(AccountSyncError::SignedOut) };
        let (on, library) = self.with(|s| Ok((log::enabled(&s.conn), log::library_id(&s.conn)))).map_err(AccountSyncError::Other)?;
        // A Keychain outlives the app's library (deleted and installed
        // again): only signing in joins this library to the account.
        if !on {
            return Err(AccountSyncError::SignedOut);
        }
        // Never one library's notes into another.
        if library != account.library_id {
            return Err(AccountSyncError::Other(EngineError::Other { message: "This device\u{2019}s notes don\u{2019}t belong to the account that\u{2019}s signed in, so nothing was sent.".into() }));
        }
        let with = RoundWith::new("the server", SERVER_DISK_FULL);
        let report = self.sync_round(&round, &*to(&account.server, token), &with, on_wifi, svg_width).map_err(|e| match e {
            EngineError::Unauthorized => AccountSyncError::SignedOut,
            EngineError::Offline => AccountSyncError::Offline,
            EngineError::UpgradeRequired => AccountSyncError::UpdateNeeded,
            EngineError::Other { message } if message == learning_skills_sync::WENT_BACK => AccountSyncError::WentBack,
            e => AccountSyncError::Other(e),
        })?;
        Ok(AccountRound { report, full: with.full.take() })
    }
}
