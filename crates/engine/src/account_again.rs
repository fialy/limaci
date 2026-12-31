//! Starting again after an account was deleted (back-to-wifi.md §2): its
//! notes stay on the devices, under the library id they always had, and
//! may go to a new account, which then takes that id.
//!
//! So that two people's notes never meet, a device offers its id only when
//! it knows that its old account is gone, and a server takes it only into
//! an account with nothing in it. Knowing takes one word beside the saved
//! account: `deleting` before the server is asked, `deleted` after its yes.
//! Was the answer lost, the server is asked again: a device that was only
//! signed out hears `signed_out`, one whose account is gone `unauthorized`.

use crate::account::{Saved, TokenStore, keychain, saved};
use crate::{EngineError, guard};
use learning_skills_net::account::{AccountApi, HttpAccount, Offered, SignedIn};
use learning_skills_sync::TransportError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leaving {
    /// The server was asked to delete the account; no answer yet.
    Deleting,
    /// The account is gone.
    Deleted,
}

impl Leaving {
    pub(crate) fn word(self) -> &'static str {
        match self {
            Leaving::Deleting => "deleting",
            Leaving::Deleted => "deleted",
        }
    }

    pub(crate) fn of(word: &str) -> Option<Leaving> {
        [Leaving::Deleting, Leaving::Deleted].into_iter().find(|l| l.word() == word)
    }
}

/// The account has other notes, or this device can't know its own is gone.
pub(crate) const OTHER_ACCOUNT: &str = "this device's notes belong to another account; sign in to that one. If you deleted it, sign in first on the device you deleted it on.";
const OTHER_DEVICES: &str = "Another device is signed in to this account already. Sign out there first, then sign in here.";
const NOT_EMPTY: &str = "This account already has other notes, so this device\u{2019}s notes can\u{2019}t go there.";

/// Ask whether the account is gone, if a deletion's answer was lost. What
/// can't be told changes nothing.
pub fn settle_deletion(tokens: &dyn TokenStore) -> Result<Option<Saved>, EngineError> {
    let Some(a) = saved(tokens) else { return Ok(None) };
    settle_deletion_via(&HttpAccount::new(&a.server), tokens)
}

pub fn settle_deletion_via(api: &dyn AccountApi, tokens: &dyn TokenStore) -> Result<Option<Saved>, EngineError> {
    let Some(mut a) = saved(tokens) else { return Ok(None) };
    let (Some(Leaving::Deleting), Some(token)) = (a.leaving, a.token.clone()) else { return Ok(Some(a)) };
    match guard(|| Ok(api.devices(&token)))? {
        Err(TransportError::Unauthorized) => (a.leaving, a.token) = (Some(Leaving::Deleted), None),
        // Only signed out: the account is there.
        Err(TransportError::SignedOut) => (a.leaving, a.token) = (None, None),
        // There still, perhaps with the deletion on its way; or no answer.
        _ => return Ok(Some(a)),
    }
    keep(tokens, &token, &a)?;
    Ok(saved(tokens))
}

/// Write `a`, what became of the sign-in with `token`: unless the person
/// signed in anew while the server was asked.
pub(crate) fn keep(tokens: &dyn TokenStore, token: &str, a: &Saved) -> Result<(), EngineError> {
    if saved(tokens).and_then(|now| now.token).as_deref() == Some(token) {
        tokens.set(&a.to_json()).map_err(keychain)?;
    }
    Ok(())
}

/// This library, whose account is gone, to the account just signed in to.
/// An account that has the id already (another device of the same person's
/// gave it, or this one before it was cut off) is as good. A refusal comes
/// back as what to say.
pub(crate) fn offer(api: &dyn AccountApi, signed: &SignedIn, library: &str) -> Result<(), EngineError> {
    let say = |m: &str| Err(EngineError::Other { message: m.into() });
    match guard(|| Ok(api.offer_library(&signed.device_token, library)?))? {
        Offered::Taken => Ok(()),
        _ if signed.library_id == library => Ok(()),
        Offered::OtherDevices => say(OTHER_DEVICES),
        Offered::NotEmpty => say(NOT_EMPTY),
        Offered::Refused => say(OTHER_ACCOUNT),
    }
}
