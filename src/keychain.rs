//! What the app keeps in the macOS Keychain here, each a generic password
//! of its own, only on this Mac (never synced to iCloud):
//! - the account's sign-in (`packs-in-the-apps.md` §4): service
//!   `learning-skills-app.account`, account `sign-in`, holding
//!   `account_client::Saved` as JSON;
//! - the person's OpenRouter key (`openrouter.rs`): service
//!   `learning-skills-app.openrouter`, account `api-key`.
//!
//! Tests never touch it: `store()` and `openrouter()` are memory there.

// In tests nothing makes a `Keychain` or an `OpenRouterKey`.
#![cfg_attr(test, allow(dead_code))]

use learning_skills_engine::account::TokenStore;
use std::sync::Arc;

pub const SERVICE: &str = "learning-skills-app.account";
/// A throwaway run's own entry, so it never reads or writes the owner's.
pub const SANDBOX_SERVICE: &str = "learning-skills-app.account.sandbox";

/// The Keychain service this run uses.
pub fn service() -> &'static str {
    if crate::sandbox::on() { own(crate::sandbox::BUILT_AS, SANDBOX_SERVICE, &OWN_SERVICE) } else { SERVICE }
}

static OWN_SERVICE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
static OWN_OPENROUTER: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// A test copy with a sign-in at the real server (`built`) has entries of
/// its own, not the ones that every throwaway run shares.
fn own(built: Option<&str>, shared: &'static str, name: &'static std::sync::OnceLock<String>) -> &'static str {
    match built {
        Some(id) => name.get_or_init(|| format!("{shared}.{id}")),
        None => shared,
    }
}

#[cfg(test)]
#[test]
fn a_test_copy_for_the_real_server_has_its_own_entries() {
    static A: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    assert_eq!(own(None, SANDBOX_SERVICE, &A), SANDBOX_SERVICE);
    assert_eq!(own(Some("com.limaci.mac.test"), SANDBOX_SERVICE, &A), format!("{SANDBOX_SERVICE}.com.limaci.mac.test"));
}
const ACCOUNT: &str = "sign-in";

/// Where the sign-in is kept: the Keychain in the app, memory in tests.
pub fn store() -> Arc<dyn TokenStore> {
    #[cfg(all(target_os = "macos", not(test)))]
    {
        Arc::new(Keychain)
    }
    #[cfg(any(not(target_os = "macos"), test))]
    {
        Arc::new(crate::account_client::MemoryTokens::default())
    }
}

/// The OpenRouter key's entry, and a throwaway run's own.
pub const OPENROUTER_SERVICE: &str = "learning-skills-app.openrouter";
pub const OPENROUTER_SANDBOX_SERVICE: &str = "learning-skills-app.openrouter.sandbox";
const OPENROUTER_ACCOUNT: &str = "api-key";
/// The entry's name in Keychain Access and in macOS's question.
pub const OPENROUTER_LABEL: &str = "Limaci: OpenRouter key";

/// The Keychain service this run keeps the OpenRouter key under.
pub fn openrouter_service() -> &'static str {
    if crate::sandbox::on() { own(crate::sandbox::BUILT_AS, OPENROUTER_SANDBOX_SERVICE, &OWN_OPENROUTER) } else { OPENROUTER_SERVICE }
}

/// One secret, kept. An error is why not, in words, never the secret. A
/// call may wait for the person's answer to macOS: never on the main
/// thread.
pub trait Secret: Send + Sync {
    /// `Ok(None)`: none is kept. A refusal is an error, never "none".
    fn read(&self) -> Result<Option<String>, String>;
    /// Keeps `value` in place of the one before.
    fn save(&self, value: &str) -> Result<(), String>;
    /// Gone; none kept is fine too.
    fn remove(&self) -> Result<(), String>;
}

/// Where the OpenRouter key is kept: the Keychain in the app; in tests
/// only what this thread's test put there (`test_secret`), else nowhere.
pub fn openrouter() -> Option<Arc<dyn Secret>> {
    #[cfg(all(target_os = "macos", not(test)))]
    {
        Some(Arc::new(OpenRouterKey))
    }
    #[cfg(all(not(target_os = "macos"), not(test)))]
    {
        None
    }
    #[cfg(test)]
    {
        test_secret::get()
    }
}

#[cfg(target_os = "macos")]
pub struct Keychain;

#[cfg(target_os = "macos")]
pub struct OpenRouterKey;

#[cfg(target_os = "macos")]
mod mac {
    use super::{ACCOUNT, Keychain, OPENROUTER_ACCOUNT, OPENROUTER_LABEL, OpenRouterKey, Secret};
    use learning_skills_engine::account::TokenStore;
    use objc2_core_foundation::{CFData, CFDictionary, CFRetained, CFString, CFType};
    use objc2_security::{
        SecItemAdd, SecItemCopyMatching, SecItemDelete, errSecItemNotFound, errSecParam, errSecSuccess, kSecAttrAccessible,
        kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly, kSecAttrAccount, kSecAttrLabel, kSecAttrService, kSecClass, kSecClassGenericPassword,
        kSecMatchLimit, kSecMatchLimitOne, kSecReturnData, kSecValueData,
    };

    /// The query for one item, plus `extra` pairs.
    fn query(service: &str, account: &str, extra: &[(&CFString, &CFType)]) -> CFRetained<CFDictionary<CFString, CFType>> {
        let service = CFString::from_str(service);
        let account = CFString::from_str(account);
        // SAFETY: Security's constants are valid CFStrings for the
        // process's life.
        let (class, generic, svc, acct) = unsafe { (kSecClass, kSecClassGenericPassword, kSecAttrService, kSecAttrAccount) };
        let mut keys: Vec<&CFString> = vec![class, svc, acct];
        let mut values: Vec<&CFType> = vec![generic.as_ref(), service.as_ref(), account.as_ref()];
        for (k, v) in extra {
            keys.push(k);
            values.push(v);
        }
        CFDictionary::from_slices(&keys, &values)
    }

    /// The item's bytes; `Ok(None)` when there's no such item, else
    /// macOS's status.
    fn read(service: &str, account: &str) -> Result<Option<Vec<u8>>, i32> {
        // SAFETY: as in `query`; a constant CFBoolean.
        let (ret, yes, limit, one) = unsafe { (kSecReturnData, objc2_core_foundation::kCFBooleanTrue, kSecMatchLimit, kSecMatchLimitOne) };
        let yes = yes.ok_or(errSecParam)?;
        let q = query(service, account, &[(ret, yes.as_ref()), (limit, one.as_ref())]);
        let mut out: *const CFType = std::ptr::null();
        // SAFETY: a valid query; `out` receives a +1 reference or stays
        // null.
        match unsafe { SecItemCopyMatching(q.as_opaque(), &mut out) } {
            s if s == errSecItemNotFound => return Ok(None),
            s if s != errSecSuccess => return Err(s),
            _ => {}
        }
        let out = std::ptr::NonNull::new(out.cast_mut()).ok_or(errSecParam)?;
        // SAFETY: SecItemCopyMatching returned a retained object.
        let item = unsafe { CFRetained::from_raw(out) };
        item.downcast::<CFData>().map(|d| Some(d.to_vec())).map_err(|_| errSecParam)
    }

    /// The item made afresh with `value` (and `label`, its name in
    /// Keychain Access), so this build is the one macOS lets read it.
    fn save(service: &str, account: &str, label: Option<&str>, value: &str) -> Result<(), i32> {
        remove(service, account)?;
        let data = CFData::from_bytes(value.as_bytes());
        let label = label.map(CFString::from_str);
        // SAFETY: as in `query`.
        let (val, access, after, name) = unsafe { (kSecValueData, kSecAttrAccessible, kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly, kSecAttrLabel) };
        let mut extra: Vec<(&CFString, &CFType)> = vec![(val, data.as_ref()), (access, after.as_ref())];
        if let Some(l) = &label {
            extra.push((name, l.as_ref()));
        }
        let attrs = query(service, account, &extra);
        // SAFETY: valid attributes; no result asked for.
        match unsafe { SecItemAdd(attrs.as_opaque(), std::ptr::null_mut()) } {
            s if s == errSecSuccess => Ok(()),
            s => Err(s),
        }
    }

    fn remove(service: &str, account: &str) -> Result<(), i32> {
        let q = query(service, account, &[]);
        // SAFETY: a valid query.
        match unsafe { SecItemDelete(q.as_opaque()) } {
            s if s == errSecSuccess || s == errSecItemNotFound => Ok(()),
            s => Err(s),
        }
    }

    fn said(status: i32) -> String {
        format!("the Keychain said {status}")
    }

    impl TokenStore for Keychain {
        fn get(&self) -> Option<String> {
            String::from_utf8(read(super::service(), ACCOUNT).ok()??).ok()
        }

        fn set(&self, value: &str) -> Result<(), String> {
            save(super::service(), ACCOUNT, None, value).map_err(said)
        }

        fn clear(&self) -> Result<(), String> {
            remove(super::service(), ACCOUNT).map_err(said)
        }
    }

    impl Secret for OpenRouterKey {
        fn read(&self) -> Result<Option<String>, String> {
            match read(super::openrouter_service(), OPENROUTER_ACCOUNT) {
                Ok(None) => Ok(None),
                Ok(Some(b)) => String::from_utf8(b).map(Some).map_err(|_| "what\u{2019}s saved there isn\u{2019}t a key".to_string()),
                Err(s) => Err(crate::hub_key::keychain_words(s)),
            }
        }

        fn save(&self, value: &str) -> Result<(), String> {
            save(super::openrouter_service(), OPENROUTER_ACCOUNT, Some(OPENROUTER_LABEL), value).map_err(crate::hub_key::keychain_words)
        }

        fn remove(&self) -> Result<(), String> {
            remove(super::openrouter_service(), OPENROUTER_ACCOUNT).map_err(crate::hub_key::keychain_words)
        }
    }
}

/// Tests: a stand-in for the Keychain's OpenRouter entry, this thread's
/// only. A test that puts none there has none, so a window opened with
/// OpenRouter chosen reads nothing.
#[cfg(test)]
pub(crate) mod test_secret {
    use super::Secret;
    use std::cell::RefCell;
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    pub struct Memory {
        pub kept: Mutex<Option<String>>,
        /// Why every read, save or remove fails, when set.
        pub refuses: Mutex<Option<String>>,
        /// What was asked of it, in order: "read", "save", "remove".
        pub asked: Mutex<Vec<&'static str>>,
        /// Run once, while the next question is open.
        pub during: Mutex<Option<fn()>>,
    }

    impl Memory {
        fn ask(&self, what: &'static str) -> Result<(), String> {
            self.asked.lock().unwrap().push(what);
            if let Some(f) = self.during.lock().unwrap().take() {
                f();
            }
            self.refuses.lock().unwrap().clone().map_or(Ok(()), Err)
        }
        pub fn refuse(&self, why: Option<&str>) {
            *self.refuses.lock().unwrap() = why.map(str::to_string);
        }
        pub fn kept(&self) -> Option<String> {
            self.kept.lock().unwrap().clone()
        }
        pub fn asked(&self) -> Vec<&'static str> {
            std::mem::take(&mut *self.asked.lock().unwrap())
        }
    }

    impl Secret for Memory {
        fn read(&self) -> Result<Option<String>, String> {
            self.ask("read")?;
            Ok(self.kept())
        }
        fn save(&self, value: &str) -> Result<(), String> {
            self.ask("save")?;
            *self.kept.lock().unwrap() = Some(value.to_string());
            Ok(())
        }
        fn remove(&self) -> Result<(), String> {
            self.ask("remove")?;
            *self.kept.lock().unwrap() = None;
            Ok(())
        }
    }

    thread_local! {
        static HERE: RefCell<Option<Arc<Memory>>> = const { RefCell::new(None) };
    }

    pub fn get() -> Option<Arc<dyn Secret>> {
        HERE.with(|h| h.borrow().clone()).map(|m| m as Arc<dyn Secret>)
    }

    /// Gone again when it's dropped.
    pub struct Put(pub Arc<Memory>);

    impl Drop for Put {
        fn drop(&mut self) {
            HERE.with(|h| *h.borrow_mut() = None);
        }
    }

    /// This thread's entry, holding `kept`.
    pub fn put(kept: Option<&str>) -> Put {
        let m = Arc::new(Memory { kept: Mutex::new(kept.map(str::to_string)), ..Memory::default() });
        HERE.with(|h| *h.borrow_mut() = Some(m.clone()));
        Put(m)
    }
}
