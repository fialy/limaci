//! Where this device's notes sync, and what the app's account page shows.

use crate::account::{DeviceInfo, TokenStore, saved};
use crate::{Engine, EngineError, guard};
use learning_skills_net::account::{AccountApi, HttpAccount};
use learning_skills_store::log;

/// One place at a time: a round goes nowhere else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncPlace {
    /// Not paired, and never signed in.
    Nowhere,
    /// The paired Mac.
    Mac,
    /// The account this device is signed in to.
    Account,
    /// The account, but this device is signed out of it (or it's gone).
    SignedOut,
    /// The app's pairing isn't the one this library was last joined to: a
    /// new pairing was cut off before the app kept it.
    PairAgain,
}

/// The account's page: what the server says of it.
#[derive(Clone, PartialEq)]
pub struct AccountPage {
    pub email: Option<String>,
    /// Bytes used and allowed, where the server says it.
    pub storage: Option<(u64, u64)>,
    pub devices: Vec<DeviceInfo>,
}

/// Never the address.
impl std::fmt::Debug for AccountPage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccountPage").field("storage", &self.storage).field("devices", &self.devices).finish_non_exhaustive()
    }
}

impl Engine {
    /// `paired_hub`: the hub id kept with the app's pairing, if it has one.
    /// The library remembers the hub it was last joined to (by pairing, or
    /// signing in), so an old pairing left in the Keychain is never synced
    /// with after a sign-in, nor an account after pairing with a Mac.
    pub fn sync_place(&self, tokens: &dyn TokenStore, paired_hub: Option<String>) -> Result<SyncPlace, EngineError> {
        let (on, library, hub) =
            self.with(|s| Ok((log::enabled(&s.conn), log::library_id(&s.conn), learning_skills_store::read_meta_in(&s.conn, log::META_HUB_ID))))?;
        // Paired before the library kept the hub's id: it has none.
        let hub = hub.filter(|h| !h.is_empty());
        if let Some(paired) = &paired_hub
            && (!on || hub.as_ref().is_none_or(|h| h == paired))
        {
            return Ok(SyncPlace::Mac);
        }
        // A Keychain outlives the app's library: another library's account
        // is none of this one's.
        Ok(match saved(tokens).filter(|a| on && a.library_id == library) {
            Some(a) if a.token.is_some() => SyncPlace::Account,
            Some(_) => SyncPlace::SignedOut,
            None if paired_hub.is_some() => SyncPlace::PairAgain,
            None => SyncPlace::Nowhere,
        })
    }

    pub fn account_page(&self, tokens: &dyn TokenStore) -> Result<AccountPage, EngineError> {
        let a = saved(tokens).ok_or(EngineError::Unauthorized)?;
        self.account_page_via(&HttpAccount::new(&a.server), tokens)
    }

    pub fn account_page_via(&self, api: &dyn AccountApi, tokens: &dyn TokenStore) -> Result<AccountPage, EngineError> {
        let token = saved(tokens).and_then(|a| a.token).ok_or(EngineError::Unauthorized)?;
        guard(|| {
            let about = api.about(&token)?;
            Ok(AccountPage { email: about.email, storage: about.storage, devices: api.devices(&token)? })
        })
    }

    /// Paired with a Mac, and the app kept that: the account the notes were
    /// in has no part in them now, so it's forgotten here (kept, it would
    /// say "signed out" once the Mac is removed), and told, if it can be.
    pub fn forget_account(&self, tokens: &dyn TokenStore) -> Result<(), EngineError> {
        let Some(a) = saved(tokens) else { return Ok(()) };
        let device_id = self.with(|s| Ok(log::device_id(&s.conn)))?;
        tokens.clear().map_err(crate::account::keychain)?;
        if let Some(token) = a.token {
            let _ = guard(|| Ok(HttpAccount::new(&a.server).remove_device(&token, &device_id)));
        }
        Ok(())
    }

    /// Sign out another of the account's devices.
    pub fn sign_out_device(&self, device_id: String, tokens: &dyn TokenStore) -> Result<(), EngineError> {
        crate::capped("device's id", &device_id, crate::caps::TOKEN)?;
        let a = saved(tokens).ok_or(EngineError::Unauthorized)?;
        let token = a.token.ok_or(EngineError::Unauthorized)?;
        guard(|| Ok(HttpAccount::new(&a.server).remove_device(&token, &device_id)?))
    }
}
