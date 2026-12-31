//! Signing in on the Mac, for packs (`docs/design/packs-in-the-apps.md`
//! §4): an email code, through `HttpAccount`; the token in the Keychain
//! (`keychain`), never in `library.db`, the settings or a log.
//!
//! No GPUI here, and every call blocks: the screens run these off the
//! main thread (`packs_ui`), with nothing borrowed.

use learning_skills_engine::account::TokenStore;
use learning_skills_net::account::{AccountApi, SignedIn, Verify};
use learning_skills_sync::TransportError;
use serde_json::{Value, json};

/// The server for accounts, syncing through one, and packs. `None` in a
/// build without them: the rest of the app works all the same.
pub const SERVER: Option<&str> = Some("https://api.limaci.com");

/// The server to use: `LSKILLS_SERVER` when set (a local test, the
/// rehearsal), otherwise `SERVER`.
pub fn server() -> Option<String> {
    server_for(std::env::var("LSKILLS_SERVER").ok().as_deref())
}

/// The server for `LSKILLS_SERVER` = `named`. A throwaway run uses only a
/// named one, never the real server, unless it was built for that
/// (`sandbox::BUILT_AS`); and so do the tests.
pub fn server_for(named: Option<&str>) -> Option<String> {
    server_in(named, crate::sandbox::on() && crate::sandbox::BUILT_AS.is_none() || cfg!(test))
}

/// `only_named`: never the real one.
fn server_in(named: Option<&str>, only_named: bool) -> Option<String> {
    let named = named.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    if only_named { named } else { named.or_else(|| SERVER.map(str::to_string)) }
}

/// Who's signed in, as every window shows it. Its debug form shows the
/// address's domain only.
#[derive(Clone, Default, PartialEq)]
pub enum AccountState {
    /// Not read yet.
    #[default]
    Unknown,
    /// No server in this build.
    NotOnline,
    SignedOut,
    SignedIn { email: String },
}

impl std::fmt::Debug for AccountState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AccountState::Unknown => f.write_str("Unknown"),
            AccountState::NotOnline => f.write_str("NotOnline"),
            AccountState::SignedOut => f.write_str("SignedOut"),
            AccountState::SignedIn { email } => f.debug_struct("SignedIn").field("email", &EmailDomain(email)).finish(),
        }
    }
}

/// An address in a debug form: `…@domain`, never the name before it
/// (an address is personal).
struct EmailDomain<'a>(&'a str);

impl std::fmt::Debug for EmailDomain<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0.rsplit_once('@') {
            Some((_, domain)) => write!(f, "{:?}", format!("…@{domain}")),
            None => f.write_str("\"…\""),
        }
    }
}

impl AccountState {
    /// The account chip's second line.
    pub fn plan_line(&self) -> &'static str {
        match self {
            AccountState::SignedIn { .. } => "Signed in",
            _ => crate::account::LOCAL_PLAN,
        }
    }

    /// The account menu's first line.
    pub fn menu_header(&self) -> String {
        match self {
            AccountState::SignedIn { email } => email.clone(),
            _ => "Not signed in".into(),
        }
    }
}

/// What the Keychain item holds, as one JSON value.
#[derive(Clone, PartialEq)]
pub struct Saved {
    pub server: String,
    pub email: String,
    /// This Mac's id on the server: its library's own, as it syncs with.
    pub device_id: String,
    pub token: String,
    /// The account's id there; empty from a sign-in that didn't keep it.
    pub user_id: String,
    /// The account's library; empty in an item from before it was kept.
    pub library_id: String,
    /// The server was asked to delete the account, and its answer never
    /// came (`account_sync`).
    pub deleting: bool,
}

/// This Mac, for signing in.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ThisMac {
    pub device_id: String,
    pub name: String,
    /// Its notes are in an account: that library's id. Only its account
    /// fits.
    pub library: Option<String>,
}

impl std::fmt::Debug for Saved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The address's domain only (as net's `Verify` and
        // `ProviderSignedIn` show it), never the name before it.
        let email = match self.email.rsplit_once('@') {
            Some((_, domain)) => format!("{:?}", format!("…@{domain}")),
            None => format!("{:?}", "…"),
        };
        write!(f, "Saved {{ server: {:?}, email: {email}, device_id: {:?}, token: … }}", self.server, self.device_id)
    }
}

const SAVED_VERSION: u64 = 1;

impl Saved {
    fn to_json(&self) -> String {
        json!({
            "v": SAVED_VERSION, "server": self.server, "email": self.email, "device_id": self.device_id, "token": self.token,
            "user_id": self.user_id, "library_id": self.library_id, "deleting": self.deleting,
        })
        .to_string()
    }

    fn from_json(s: &str) -> Option<Saved> {
        let v: Value = serde_json::from_str(s).ok()?;
        if v.get("v").and_then(Value::as_u64) != Some(SAVED_VERSION) {
            return None;
        }
        let text = |k: &str| v.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string);
        Some(Saved {
            server: text("server")?,
            email: text("email")?,
            device_id: text("device_id")?,
            token: text("token")?,
            user_id: text("user_id").unwrap_or_default(),
            library_id: text("library_id").unwrap_or_default(),
            deleting: v.get("deleting").and_then(Value::as_bool).unwrap_or(false),
        })
    }
}

/// What the store holds, if it's ours and readable.
pub fn saved(tokens: &dyn TokenStore) -> Option<Saved> {
    tokens.get().as_deref().and_then(Saved::from_json)
}

/// Keep `s` as this Mac's sign-in.
pub fn keep(tokens: &dyn TokenStore, s: &Saved) -> Result<(), String> {
    tokens.set(&s.to_json()).map_err(|_| "This Mac's Keychain didn't take the sign-in. Try again.".to_string())
}

pub const SIGN_IN_TO_GO_ON: &str = "This Mac is signed out. Sign in to go on.";
/// Signing in to an account these notes aren't in.
pub const OTHER_ACCOUNT: &str = "This Mac\u{2019}s notes are in another account. Sign in to that one.";

/// Who's signed in to `server` (none: packs aren't online).
pub fn load(tokens: &dyn TokenStore, server: Option<&str>) -> AccountState {
    let Some(server) = server else { return AccountState::NotOnline };
    match saved(tokens) {
        Some(s) if s.server == server => AccountState::SignedIn { email: s.email },
        _ => AccountState::SignedOut,
    }
}

/// The token for `server`, for a call that needs one. Don't keep it.
/// (Find packs and Publish use it, from step 2.)
#[cfg_attr(not(test), allow(dead_code))]
pub fn token(tokens: &dyn TokenStore, server: &str) -> Option<String> {
    saved(tokens).filter(|s| s.server == server).map(|s| s.token)
}

/// The token of who's signed in to `server`, and the account's id there
/// (its email, from a sign-in that didn't keep the id): one read of the
/// Keychain. Don't keep them.
pub fn signed_in(tokens: &dyn TokenStore, server: &str) -> Option<(String, String)> {
    saved(tokens).filter(|s| s.server == server).map(|s| (s.token, if s.user_id.is_empty() { s.email } else { s.user_id }))
}

/// An email address as typed: trimmed and lower case, or why it isn't one.
pub fn check_email(raw: &str) -> Result<String, String> {
    let e = raw.trim().to_lowercase();
    let no = || Err("That doesn't look like an email address.".to_string());
    if e.is_empty() || e.len() > 254 || e.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return no();
    }
    let Some((local, domain)) = e.split_once('@') else { return no() };
    if local.is_empty() || domain.contains('@') || !domain.contains('.') || domain.starts_with('.') || domain.ends_with('.') {
        return no();
    }
    Ok(e)
}

/// The code from the email: 8 digits, spaces allowed between them.
pub fn check_code(raw: &str) -> Result<String, String> {
    let c: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
    if c.len() == 8 && c.bytes().all(|b| b.is_ascii_digit()) { Ok(c) } else { Err("The code is the 8 digits in the email.".into()) }
}

/// What the sheet says for an error from the server.
pub fn message(e: &TransportError) -> String {
    match e {
        TransportError::Offline => "Can't reach the server. Your notes are fine; try again when you're online.".into(),
        TransportError::Unauthorized => "That code isn't right, or it's more than 10 minutes old. Send a new one.".into(),
        TransportError::RetryLater(_) => "Too many tries for now. Wait a minute, then try again.".into(),
        TransportError::Permanent(m) => m.chars().take(300).collect(),
        _ => "Something went wrong on the server. Your notes are fine; try again later.".into(),
    }
}

/// Email a code to `email`.
pub fn start(api: &dyn AccountApi, email: &str) -> Result<(), String> {
    let email = check_email(email)?;
    api.start(&email).map_err(|e| message(&e))
}

/// Sign in to `server` with the code: the token goes into `tokens`.
pub fn verify(api: &dyn AccountApi, tokens: &dyn TokenStore, server: &str, mac: &ThisMac, email: &str, code: &str) -> Result<AccountState, String> {
    let email = check_email(email)?;
    let code = check_code(code)?;
    let got = api
        .verify(&Verify { email: &email, code: &code, device_id: &mac.device_id, device_name: &mac.name, platform: "mac" })
        .map_err(|e| message(&e))?;
    keep_new(api, tokens, server, mac, email, got)
}

/// Sign in to `server` with the code Google's window came back with, and
/// `req`'s verifier and nonce: the token goes into `tokens`.
pub fn google(api: &dyn AccountApi, tokens: &dyn TokenStore, server: &str, mac: &ThisMac, code: &str, req: &learning_skills_net::oauth::Request) -> Result<AccountState, String> {
    let g = learning_skills_net::account::GoogleSignIn { code, code_verifier: &req.verifier, nonce: &req.nonce, device_id: &mac.device_id, device_name: &mac.name, platform: "mac" };
    let got = api.google(&g).map_err(|e| match e {
        TransportError::Unauthorized => "Google didn\u{2019}t confirm that sign-in. Try again, or use your email.".to_string(),
        e => message(&e),
    })?;
    // No address from Google: the menu still says who.
    let email = got.email.unwrap_or_else(|| "Google account".into());
    keep_new(api, tokens, server, mac, email, got.signed)
}

/// The sign-in just made is this Mac's from now on.
fn keep_new(api: &dyn AccountApi, tokens: &dyn TokenStore, server: &str, mac: &ThisMac, email: String, got: SignedIn) -> Result<AccountState, String> {
    // Synced with, another account would get these notes mixed with its own.
    if mac.library.as_ref().is_some_and(|l| *l != got.library_id) {
        let _ = api.remove_device(&got.device_token, &mac.device_id);
        return Err(OTHER_ACCOUNT.into());
    }
    let device_id = mac.device_id.clone();
    keep(tokens, &Saved { server: server.to_string(), email: email.clone(), device_id, token: got.device_token, user_id: got.user_id, library_id: got.library_id, deleting: false })?;
    Ok(AccountState::SignedIn { email })
}

/// Sign this Mac out: the server is told if it can be, and the token is
/// forgotten here whatever it says.
pub fn sign_out(api: &dyn AccountApi, tokens: &dyn TokenStore) -> AccountState {
    if let Some(s) = saved(tokens) {
        let _ = api.remove_device(&s.token, &s.device_id);
    }
    let _ = tokens.clear();
    AccountState::SignedOut
}

/// A store in memory: tests, and never the Keychain.
#[cfg(any(test, not(target_os = "macos")))]
#[derive(Default)]
pub struct MemoryTokens(std::sync::Mutex<Option<String>>);

#[cfg(any(test, not(target_os = "macos")))]
impl TokenStore for MemoryTokens {
    fn get(&self) -> Option<String> {
        self.0.lock().unwrap().clone()
    }
    fn set(&self, value: &str) -> Result<(), String> {
        *self.0.lock().unwrap() = Some(value.to_string());
        Ok(())
    }
    fn clear(&self) -> Result<(), String> {
        *self.0.lock().unwrap() = None;
        Ok(())
    }
}

#[cfg(test)]
#[path = "account_client_tests.rs"]
mod tests;
