//! Signing in to an account on the server (design §9 step 4, the engine
//! half): email codes, the account's devices, signing out. The apps keep
//! the token in the Keychain through `TokenStore`; it never goes into the
//! library's database.
//!
//! What the store keeps is one small JSON value (`Saved`), so signing out
//! drops the token but remembers which account this library belongs to:
//! signing in again to that account picks up its pending changes, and
//! another account's library is refused.
//!
//! Every call to the server is made with the engine's lock released.

use crate::account_again::{self, Leaving};
use crate::{Engine, EngineError, guard};
pub use learning_skills_net::account::DeviceInfo;
use learning_skills_net::account::{AccountApi, Deletion, HttpAccount, Verify};
use learning_skills_store::{assets, log};
use learning_skills_sync::TransportError;
use serde_json::{Value, json};

/// Where the app keeps the account's token: the Keychain on the Mac and
/// the iPhone. One value, set and read whole.
pub trait TokenStore: Send + Sync {
    fn get(&self) -> Option<String>;
    fn set(&self, value: &str) -> Result<(), String>;
    fn clear(&self) -> Result<(), String>;
}

/// The account this library syncs with, as kept in the `TokenStore`.
#[derive(Clone, PartialEq)]
pub struct Saved {
    pub server: String,
    pub user_id: String,
    pub library_id: String,
    /// `None` once signed out.
    pub token: Option<String>,
    /// The account is being deleted, or gone (`account_again`).
    pub leaving: Option<Leaving>,
}

/// Never the token: only whether there is one.
impl std::fmt::Debug for Saved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Saved")
            .field("server", &self.server)
            .field("user_id", &self.user_id)
            .field("library_id", &self.library_id)
            .field("signed_in", &self.token.is_some())
            .field("leaving", &self.leaving)
            .finish()
    }
}

const SAVED_VERSION: u64 = 1;

/// A wrong or expired sign-in code: a whole sentence, said as it is, as
/// pairing's is (`WRONG_CODE`).
const SIGN_IN_WRONG_CODE: &str = "That code is wrong or has expired. Ask for a new one.";

impl Saved {
    pub(crate) fn to_json(&self) -> String {
        let mut v = json!({ "v": SAVED_VERSION, "server": self.server, "user_id": self.user_id, "library_id": self.library_id, "token": self.token });
        // An older Robora passes it over, and refuses other accounts.
        if let Some(l) = self.leaving {
            v["account"] = json!(l.word());
        }
        v.to_string()
    }

    fn from_json(s: &str) -> Option<Saved> {
        let v: Value = serde_json::from_str(s).ok()?;
        if v.get("v").and_then(Value::as_u64) != Some(SAVED_VERSION) {
            return None;
        }
        let text = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
        Some(Saved { server: text("server")?, user_id: text("user_id")?, library_id: text("library_id")?, token: text("token").filter(|t| !t.is_empty()), leaving: text("account").as_deref().and_then(Leaving::of) })
    }
}

/// What the store holds, if it's ours and readable.
pub fn saved(tokens: &dyn TokenStore) -> Option<Saved> {
    tokens.get().as_deref().and_then(Saved::from_json)
}

#[derive(Clone, Debug, PartialEq)]
pub struct SignInResult {
    pub user_id: String,
    pub library_id: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SignOutResult {
    /// Kept here, to go after the next sign-in to the same account.
    pub unsent_changes: u32,
    pub unsent_pictures: u32,
    /// `false`: the server couldn't be reached, so this device is still in
    /// the account's list until it's removed there (the token is gone here
    /// either way).
    pub server_told: bool,
}

/// The server the token is for; `given` (the app's setting, which may have
/// changed since) only when nothing is saved, and then there's no token.
fn saved_server(tokens: &dyn TokenStore, given: String) -> String {
    saved(tokens).map_or(given, |a| a.server)
}

pub(crate) fn keychain(e: String) -> EngineError {
    EngineError::Other { message: format!("couldn't keep the sign-in: {e}") }
}

/// Said when a device that syncs with a Mac signs in to an account that
/// isn't its library's.
pub const SYNCS_WITH_MAC: &str = "This device syncs with your Mac. First move the notes to your account on that Mac, then sign in here with the same email.";

impl Engine {
    /// Email a sign-in code to `email`.
    pub fn sign_in_start(&self, server: String, email: String) -> Result<(), EngineError> {
        crate::capped("server's address", &server, crate::caps::ADDRESS)?;
        self.sign_in_start_via(&HttpAccount::new(&server), email)
    }

    pub fn sign_in_start_via(&self, api: &dyn AccountApi, email: String) -> Result<(), EngineError> {
        crate::capped("email", &email, crate::caps::EMAIL)?;
        guard(|| Ok(api.start(&email)?))
    }

    /// The code from the email signs this device in: the token goes into
    /// `tokens`, and this library syncs with the account's from now on
    /// (the notes already here go up with the next sync). A library that
    /// syncs with a Mac, or with another account, is refused, unless that
    /// Mac moved it to this account, or the account it had was deleted from
    /// here and this one is empty (`account_again`).
    /// `platform`: `mac`, `iphone`, `ipad` or `nvim`.
    pub fn sign_in_verify(&self, server: String, email: String, code: String, platform: String, tokens: &dyn TokenStore) -> Result<SignInResult, EngineError> {
        crate::capped("server's address", &server, crate::caps::ADDRESS)?;
        self.sign_in_verify_via(&HttpAccount::new(&server), server, email, code, platform, tokens)
    }

    pub fn sign_in_verify_via(&self, api: &dyn AccountApi, server: String, email: String, code: String, platform: String, tokens: &dyn TokenStore) -> Result<SignInResult, EngineError> {
        crate::capped("email", &email, crate::caps::EMAIL)?;
        crate::capped("code", &code, crate::caps::CODE)?;
        crate::capped("platform", &platform, crate::caps::PLATFORM)?;
        let mut before = saved(tokens);
        let (enabled, library_id, device_id, device_name, hub_id) = self.with(|s| {
            let hub = learning_skills_store::read_meta_in(&s.conn, log::META_HUB_ID);
            Ok((log::enabled(&s.conn), log::library_id(&s.conn), log::device_id(&s.conn), log::device_name(&s.conn), hub))
        })?;
        if device_id.is_empty() {
            return Err(EngineError::Other { message: "this library has no device id".into() });
        }
        // Syncing already, but not with an account: with the Mac, which
        // moves its library to one first (`net::move_library`). Then the
        // account's library is this one, told by the id, never by what the
        // Mac says.
        let with_mac = enabled && before.as_ref().is_none_or(|a| a.library_id != library_id);
        if before.as_ref().is_some_and(|a| a.leaving == Some(Leaving::Deleting) && a.server == server) {
            before = account_again::settle_deletion_via(api, tokens)?;
        }
        let v = Verify { email: &email, code: &code, device_id: &device_id, device_name: &device_name, platform: &platform };
        let signed = guard(|| {
            api.verify(&v).map_err(|e| match e {
                TransportError::Unauthorized => EngineError::Other { message: SIGN_IN_WRONG_CODE.into() },
                e => e.into(),
            })
        })?;
        // This library's account is gone, and it syncs with nothing since: a
        // Mac it was paired with after that has a hub id of its own.
        let gone = enabled
            && before.as_ref().is_some_and(|a| a.leaving == Some(Leaving::Deleted) && a.library_id == library_id && a.user_id != signed.user_id)
            && hub_id.as_deref() == Some(signed.server_id.as_str());
        if gone {
            if let Err(e) = account_again::offer(api, &signed, &library_id) {
                let _ = api.remove_device(&signed.device_token, &device_id);
                return Err(e);
            }
        } else if enabled && signed.library_id != library_id {
            // Signed in on the server, but this library is another
            // account's: undo that, so the device isn't left in its list.
            let _ = api.remove_device(&signed.device_token, &device_id);
            if with_mac {
                return Err(EngineError::Other { message: SYNCS_WITH_MAC.into() });
            }
            return Err(EngineError::Other { message: account_again::OTHER_ACCOUNT.into() });
        }
        let library = if gone { library_id.clone() } else { signed.library_id.clone() };
        // Another account than the one this library was in: its log is
        // another, so it's read from its start, and what it lacks goes to
        // it. Before the sign-in is kept: cut off between, nothing is sent.
        if enabled && !with_mac && before.as_ref().is_some_and(|a| a.user_id != signed.user_id) {
            self.with(|s| Ok(learning_skills_sync::start_afresh_with(&s.conn, &signed.server_id)?))?;
        }
        let now = Saved { server, user_id: signed.user_id.clone(), library_id: library.clone(), token: Some(signed.device_token.clone()), leaving: None };
        // The token first: if turning sync on then fails, signing in again
        // still finds this library's account.
        if let Err(e) = tokens.set(&now.to_json()) {
            let _ = api.remove_device(&signed.device_token, &device_id);
            return Err(keychain(e));
        }
        self.with(|s| {
            if !enabled {
                log::enable_sync(&s.conn, Some(&library))?;
            }
            // The hub it syncs with now. No start over: the account has the
            // log this device read, at the same places; pairing with a Mac
            // later does start over.
            if !signed.server_id.is_empty() {
                learning_skills_store::write_meta_in(&s.conn, log::META_HUB_ID, &signed.server_id)?;
            }
            Ok(())
        })?;
        Ok(SignInResult { user_id: signed.user_id, library_id: library })
    }

    /// The account's signed-in devices.
    pub fn devices(&self, server: String, tokens: &dyn TokenStore) -> Result<Vec<DeviceInfo>, EngineError> {
        crate::capped("server's address", &server, crate::caps::ADDRESS)?;
        self.devices_via(&HttpAccount::new(&saved_server(tokens, server)), tokens)
    }

    pub fn devices_via(&self, api: &dyn AccountApi, tokens: &dyn TokenStore) -> Result<Vec<DeviceInfo>, EngineError> {
        let token = saved(tokens).and_then(|a| a.token).ok_or(EngineError::Unauthorized)?;
        guard(|| Ok(api.devices(&token)?))
    }

    /// Sign this device out: removed from the account on the server, and
    /// its token dropped here. Nothing waiting is dropped; the counts say
    /// what stays, for the app's warning.
    pub fn sign_out(&self, server: String, tokens: &dyn TokenStore) -> Result<SignOutResult, EngineError> {
        crate::capped("server's address", &server, crate::caps::ADDRESS)?;
        self.sign_out_via(&HttpAccount::new(&saved_server(tokens, server)), tokens)
    }

    pub fn sign_out_via(&self, api: &dyn AccountApi, tokens: &dyn TokenStore) -> Result<SignOutResult, EngineError> {
        let (unsent_changes, unsent_pictures, device_id) = self.with(|s| {
            let changes = log::pending(&s.conn)?.iter().filter(|(_, _, pushed)| !pushed).count();
            let (_, pictures) = assets::status(&s.conn)?;
            Ok((changes as u32, pictures, log::device_id(&s.conn)))
        })?;
        let Some(mut a) = saved(tokens) else {
            return Ok(SignOutResult { unsent_changes, unsent_pictures, server_told: false });
        };
        let Some(token) = a.token.take() else {
            return Ok(SignOutResult { unsent_changes, unsent_pictures, server_told: false });
        };
        let server_told = match guard(|| Ok(api.remove_device(&token, &device_id))) {
            Ok(Ok(())) => {
                a.leaving = None;
                true
            }
            // Already out on the server; or the account is gone, if that
            // was asked.
            Ok(Err(e @ (TransportError::Unauthorized | TransportError::SignedOut))) => {
                a.leaving = a.leaving.filter(|_| e == TransportError::Unauthorized).map(|_| Leaving::Deleted);
                true
            }
            // Without the token nobody could ever find out whether the
            // account is gone: signed out once that's known.
            Ok(Err(e)) if a.leaving.is_some() => return Err(e.into()),
            _ => false,
        };
        account_again::keep(tokens, &token, &a)?;
        Ok(SignOutResult { unsent_changes, unsent_pictures, server_told })
    }

    /// Email a code for deleting the account this device is signed in to
    /// (on its own server: the caller gives no address).
    pub fn delete_account_start(&self, tokens: &dyn TokenStore) -> Result<(), EngineError> {
        let a = saved(tokens).ok_or(EngineError::Unauthorized)?;
        self.delete_account_start_via(&HttpAccount::new(&a.server), tokens)
    }

    pub fn delete_account_start_via(&self, api: &dyn AccountApi, tokens: &dyn TokenStore) -> Result<(), EngineError> {
        let token = saved(tokens).and_then(|a| a.token).ok_or(EngineError::Unauthorized)?;
        guard(|| Ok(api.delete_start(&token)?))
    }

    /// Delete the account and all the server keeps for it, with the code
    /// from the email. The notes stay on every device, and nothing here
    /// changes but the token, which is dropped. The sign-ins that couldn't
    /// be told yet (`google`, `apple`). An error leaves the token saved. If
    /// the server did delete the account and its answer was lost, asking
    /// again, or the next sync, finds that out (`account_again`).
    pub fn delete_account(&self, code: String, tokens: &dyn TokenStore) -> Result<Vec<String>, EngineError> {
        let a = saved(tokens).ok_or(EngineError::Unauthorized)?;
        self.delete_account_via(&HttpAccount::new(&a.server), code, tokens)
    }

    pub fn delete_account_via(&self, api: &dyn AccountApi, code: String, tokens: &dyn TokenStore) -> Result<Vec<String>, EngineError> {
        crate::capped("code", &code, crate::caps::CODE)?;
        let mut a = saved(tokens).ok_or(EngineError::Unauthorized)?;
        let token = a.token.clone().ok_or(EngineError::Unauthorized)?;
        // Before it's asked: whatever becomes of the answer, it's known
        // that it was.
        a.leaving = Some(Leaving::Deleting);
        tokens.set(&a.to_json()).map_err(keychain)?;
        let answer = guard(|| Ok(api.delete(&token, &code)))?;
        let done = match answer {
            Ok(Deletion::Done { revoke_failed }) => Ok(revoke_failed),
            // Gone already: an earlier yes that never arrived.
            Err(TransportError::Unauthorized) => Ok(vec![]),
            Ok(Deletion::WrongCode) => Err(EngineError::Other { message: SIGN_IN_WRONG_CODE.into() }),
            Err(TransportError::SignedOut) => Err(EngineError::Unauthorized),
            // Unknown: `deleting` stays.
            Err(e) => return Err(e.into()),
        };
        a.leaving = done.is_ok().then_some(Leaving::Deleted);
        if done.is_ok() {
            a.token = None;
        }
        account_again::keep(tokens, &token, &a)?;
        done
    }
}

#[cfg(test)]
mod debug_tests {
    /// The saved account holds the device's token: its debug form never
    /// prints it.
    #[test]
    fn a_saved_account_never_prints_its_token() {
        let s = super::Saved { server: "https://sync.example.org".into(), user_id: "u1".into(), library_id: "l1".into(), token: Some("SECRET-device-token".into()), leaving: None };
        let shown = format!("{s:?}");
        assert!(!shown.contains("SECRET-device-token"), "{shown}");
        assert!(shown.contains("u1") && shown.contains("signed_in: true"), "{shown}");
    }
}
