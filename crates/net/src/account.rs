//! Signing in to an account on the server (design §2.1–2.2, protocol 2's
//! client half): email codes, the account's devices, signing one out.
//!
//! `AccountApi` is what the engine calls (with a fake in its tests);
//! `HttpAccount` speaks it to the server over HTTPS, with the same address
//! rules as the sync transport (`client::base`). Nothing here keeps a
//! token: the engine hands it to its `TokenStore`.

use learning_skills_requests::Fetch as _;
use crate::client::{agent_with, base, json_of, map_err, segment, status_error, trusting};
use crate::oauth::Providers;
use crate::{PROTOCOL, PROTOCOL_HEADER};
use learning_skills_sync::TransportError;
use serde_json::{Value, json};

/// What the right code gets a device.
#[derive(Clone, PartialEq)]
pub struct SignedIn {
    pub device_token: String,
    pub user_id: String,
    pub library_id: String,
    pub server_id: String,
}

/// Never the token.
impl std::fmt::Debug for SignedIn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SignedIn")
            .field("user_id", &self.user_id)
            .field("library_id", &self.library_id)
            .field("server_id", &self.server_id)
            .finish_non_exhaustive()
    }
}

/// One of the account's signed-in devices.
#[derive(Clone, Debug, PartialEq)]
pub struct DeviceInfo {
    pub device_id: String,
    pub name: String,
    pub platform: String,
    /// Unix seconds.
    pub signed_in_at: i64,
    pub last_seen: i64,
    /// The device asking.
    pub this: bool,
}

/// The account, as its page shows it.
#[derive(Clone, Default, PartialEq)]
pub struct About {
    pub email: Option<String>,
    /// Bytes used and allowed, where the server says it.
    pub storage: Option<(u64, u64)>,
}

/// The address's domain only.
impl std::fmt::Debug for About {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("About").field("email", &self.email.as_deref().map(EmailDomain)).field("storage", &self.storage).finish()
    }
}

/// What came of asking to delete the account.
#[derive(Clone, Debug, PartialEq)]
pub enum Deletion {
    /// The account and everything the server kept for it are gone. The
    /// sign-ins (`google`, `apple`) that couldn't be told yet.
    Done { revoke_failed: Vec<String> },
    /// Wrong or expired: nothing was deleted, and the token still works.
    WrongCode,
}

/// What came of offering this library to an account (`offer_library`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offered {
    /// The account has this library id now, and nothing else yet.
    Taken,
    /// It has changes or files.
    NotEmpty,
    /// Other devices are signed in to it.
    OtherDevices,
    /// Another account has this library, or another device is moving one in.
    Refused,
}

/// The code from the email, for this device.
#[derive(Clone, Copy)]
pub struct Verify<'a> {
    pub email: &'a str,
    pub code: &'a str,
    pub device_id: &'a str,
    pub device_name: &'a str,
    pub platform: &'a str,
}

/// Never the code.
impl std::fmt::Debug for Verify<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Verify")
            .field("email", &EmailDomain(self.email))
            .field("device_id", &self.device_id)
            .field("device_name", &self.device_name)
            .field("platform", &self.platform)
            .finish_non_exhaustive()
    }
}

/// What the app got back from Google's sign-in window, for this device
/// (`oauth::Request` made the verifier and nonce).
#[derive(Clone, Copy)]
pub struct GoogleSignIn<'a> {
    pub code: &'a str,
    pub code_verifier: &'a str,
    pub nonce: &'a str,
    pub device_id: &'a str,
    pub device_name: &'a str,
    pub platform: &'a str,
}

/// Signed in through a provider: the device's token, and the address the
/// provider gave, if any (for the account menu).
#[derive(Clone, PartialEq)]
pub struct ProviderSignedIn {
    pub signed: SignedIn,
    pub email: Option<String>,
}

/// The address's domain only: an address is personal.
impl std::fmt::Debug for ProviderSignedIn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderSignedIn").field("signed", &self.signed).field("email", &self.email.as_deref().map(EmailDomain)).finish()
    }
}

/// An address in a debug form: `…@domain`, never the name before it.
struct EmailDomain<'a>(&'a str);

impl std::fmt::Debug for EmailDomain<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0.rsplit_once('@') {
            Some((_, domain)) => write!(f, "\"…@{domain}\""),
            None => f.write_str("\"…\""),
        }
    }
}

/// The server's words when the account's notes didn't go back to this Mac
/// (`/v1/import/code`): apart from its other refusals, which are for the
/// person to read.
pub const NOT_BACK_HERE: &str = "the notes didn't go back to this Mac";

/// The server's sign-in endpoints. Errors as for sync: `Unauthorized`
/// for a wrong code or an unknown token, `SignedOut`, `Permanent` with
/// `TOO_MANY_DEVICES` (no room for another device) or with the server's
/// words for a bad address or closed sign-up, `Offline`, `RetryLater`.
pub trait AccountApi: Send + Sync {
    /// Email a code to `email`.
    fn start(&self, email: &str) -> Result<(), TransportError>;
    fn verify(&self, v: &Verify) -> Result<SignedIn, TransportError>;
    fn devices(&self, token: &str) -> Result<Vec<DeviceInfo>, TransportError>;
    /// Sign out `device_id` (this device's own id, or another's).
    fn remove_device(&self, token: &str, device_id: &str) -> Result<(), TransportError>;
    /// Whose account it is, and its storage.
    fn about(&self, _token: &str) -> Result<About, TransportError> {
        Ok(About::default())
    }
    /// Email a code for taking the notes back to this Mac.
    fn back_code(&self, _token: &str) -> Result<(), TransportError> {
        Err(TransportError::Permanent("going back isn't available here".into()))
    }
    /// Email a code for moving this Mac's notes to the account again, after
    /// they went back here. `Permanent(NOT_BACK_HERE)`: this account's
    /// never did, so it takes none.
    fn again_code(&self, _token: &str) -> Result<(), TransportError> {
        Err(TransportError::Permanent("moving there again isn't available here".into()))
    }
    /// Email a code for deleting the account. `Permanent` with the
    /// server's words for an account without an address.
    fn delete_start(&self, _token: &str) -> Result<(), TransportError> {
        Err(TransportError::Permanent("deleting an account isn't available here".into()))
    }
    /// Delete the account, with that code.
    fn delete(&self, _token: &str, _code: &str) -> Result<Deletion, TransportError> {
        Err(TransportError::Permanent("deleting an account isn't available here".into()))
    }
    /// Give the account, if it's empty, this library's id: for a library
    /// whose account was deleted. Again after a cut-off: it goes on.
    fn offer_library(&self, _token: &str, _library_id: &str) -> Result<Offered, TransportError> {
        Err(TransportError::Permanent("this server takes no library".into()))
    }
    /// Which sign-ins besides email the server offers. A server without
    /// the endpoint offers none.
    fn providers(&self) -> Result<Providers, TransportError> {
        Ok(Providers::none())
    }
    /// Sign in with Google's code: `Unauthorized` when the server, or
    /// Google, refuses it.
    fn google(&self, _g: &GoogleSignIn) -> Result<ProviderSignedIn, TransportError> {
        Err(TransportError::Permanent("Google sign-in isn't available here".into()))
    }
}

pub struct HttpAccount {
    base: Result<String, TransportError>,
    agent: ureq::Agent,
}

impl HttpAccount {
    /// The server at `addr`, trusting Mozilla's roots.
    pub fn new(addr: &str) -> HttpAccount {
        HttpAccount { base: base(addr), agent: agent_with(None) }
    }

    /// The same, trusting only the certificate `der` (DER).
    pub fn with_trusted_certificate(addr: &str, der: &[u8]) -> HttpAccount {
        match trusting(der) {
            Ok(tls) => HttpAccount { base: base(addr), agent: agent_with(Some(&tls)) },
            Err(e) => HttpAccount { base: Err(e), agent: agent_with(None) },
        }
    }

    fn url(&self, path: &str) -> Result<String, TransportError> {
        self.base.clone().map(|b| format!("{b}{path}"))
    }
}

fn text(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn bad(what: &str) -> TransportError {
    TransportError::Permanent(format!("the server's answer had no {what}"))
}

fn signed_in(a: &Value) -> Result<SignedIn, TransportError> {
    let s = SignedIn { device_token: text(a, "device_token"), user_id: text(a, "user_id"), library_id: text(a, "library_id"), server_id: text(a, "server_id") };
    if s.device_token.is_empty() {
        return Err(bad("token"));
    }
    if s.library_id.is_empty() {
        return Err(bad("library"));
    }
    Ok(s)
}

impl AccountApi for HttpAccount {
    fn start(&self, email: &str) -> Result<(), TransportError> {
        self.agent
            .post(&self.url("/v1/auth/email/start")?)
            .set(PROTOCOL_HEADER, &PROTOCOL.to_string())
            .fetch_json(json!({ "email": email }))
            .map_err(map_err)?;
        Ok(())
    }

    fn providers(&self) -> Result<Providers, TransportError> {
        match self.agent.get(&self.url("/v1/auth/providers")?).set(PROTOCOL_HEADER, &PROTOCOL.to_string()).fetch() {
            Ok(r) => Ok(Providers::from_json(&json_of(r)?)),
            // An older server, or sign-in off.
            Err(ureq::Error::Status(404, _)) => Ok(Providers::none()),
            Err(e) => Err(map_err(e)),
        }
    }

    fn google(&self, g: &GoogleSignIn) -> Result<ProviderSignedIn, TransportError> {
        let r = self
            .agent
            .post(&self.url("/v1/auth/google")?)
            .set(PROTOCOL_HEADER, &PROTOCOL.to_string())
            .fetch_json(json!({ "code": g.code, "code_verifier": g.code_verifier, "nonce": g.nonce, "device_id": g.device_id, "device_name": g.device_name, "platform": g.platform }))
            .map_err(map_err)?;
        let a = json_of(r)?;
        let signed = signed_in(&a)?;
        let email = a.get("email").and_then(Value::as_str).map(str::trim).filter(|e| !e.is_empty() && e.len() <= 254 && !e.chars().any(char::is_control)).map(str::to_string);
        Ok(ProviderSignedIn { signed, email })
    }

    fn verify(&self, v: &Verify) -> Result<SignedIn, TransportError> {
        let r = self
            .agent
            .post(&self.url("/v1/auth/email/verify")?)
            .set(PROTOCOL_HEADER, &PROTOCOL.to_string())
            .fetch_json(json!({ "email": v.email, "code": v.code, "device_id": v.device_id, "device_name": v.device_name, "platform": v.platform }))
            .map_err(map_err)?;
        signed_in(&json_of(r)?)
    }

    fn devices(&self, token: &str) -> Result<Vec<DeviceInfo>, TransportError> {
        let r = self
            .agent
            .get(&self.url("/v1/devices")?)
            .set(PROTOCOL_HEADER, &PROTOCOL.to_string())
            .set("Authorization", &format!("Bearer {token}"))
            .fetch()
            .map_err(map_err)?;
        let v = json_of(r)?;
        let list = v.get("devices").and_then(Value::as_array).ok_or_else(|| bad("devices"))?;
        Ok(list
            .iter()
            .map(|d| DeviceInfo {
                device_id: text(d, "device_id"),
                name: text(d, "name"),
                platform: text(d, "platform"),
                signed_in_at: d.get("signed_in_at").and_then(Value::as_i64).unwrap_or(0),
                last_seen: d.get("last_seen").and_then(Value::as_i64).unwrap_or(0),
                this: d.get("this").and_then(Value::as_bool).unwrap_or(false),
            })
            .collect())
    }

    fn remove_device(&self, token: &str, device_id: &str) -> Result<(), TransportError> {
        self.agent
            .delete(&self.url(&format!("/v1/devices/{}", segment(device_id)))?)
            .set(PROTOCOL_HEADER, &PROTOCOL.to_string())
            .set("Authorization", &format!("Bearer {token}"))
            .fetch()
            .map_err(map_err)?;
        Ok(())
    }

    fn about(&self, token: &str) -> Result<About, TransportError> {
        let r = self
            .agent
            .get(&self.url("/v1/account")?)
            .set(PROTOCOL_HEADER, &PROTOCOL.to_string())
            .set("Authorization", &format!("Bearer {token}"))
            .fetch()
            .map_err(map_err)?;
        let v = json_of(r)?;
        let bytes = |k: &str| v.get("storage").and_then(|s| s.get(k)).and_then(Value::as_u64);
        Ok(About { email: Some(text(&v, "email")).filter(|e| !e.is_empty()), storage: bytes("used").zip(bytes("limit")) })
    }

    fn back_code(&self, token: &str) -> Result<(), TransportError> {
        self.agent
            .post(&self.url("/v1/back/code")?)
            .set(PROTOCOL_HEADER, &PROTOCOL.to_string())
            .set("Authorization", &format!("Bearer {token}"))
            .fetch_json(json!({}))
            .map_err(map_err)?;
        Ok(())
    }

    fn again_code(&self, token: &str) -> Result<(), TransportError> {
        self.agent
            .post(&self.url("/v1/import/code")?)
            .set(PROTOCOL_HEADER, &PROTOCOL.to_string())
            .set("Authorization", &format!("Bearer {token}"))
            .fetch_json(json!({}))
            .map_err(map_err)?;
        Ok(())
    }

    fn delete_start(&self, token: &str) -> Result<(), TransportError> {
        self.agent
            .post(&self.url("/v1/account/delete/start")?)
            .set(PROTOCOL_HEADER, &PROTOCOL.to_string())
            .set("Authorization", &format!("Bearer {token}"))
            .fetch_json(json!({}))
            .map_err(map_err)?;
        Ok(())
    }

    fn delete(&self, token: &str, code: &str) -> Result<Deletion, TransportError> {
        let r = self
            .agent
            .post(&self.url("/v1/account/delete")?)
            .set(PROTOCOL_HEADER, &PROTOCOL.to_string())
            .set("Authorization", &format!("Bearer {token}"))
            .fetch_json(json!({ "code": code }));
        let a = match r {
            Ok(r) => json_of(r)?,
            // The code, not the token: both are 401.
            Err(ureq::Error::Status(401, r)) => {
                let body = json_of(r).unwrap_or(Value::Null);
                if body.get("error").and_then(Value::as_str) == Some("bad_code") {
                    return Ok(Deletion::WrongCode);
                }
                return Err(status_error(401, &body, None));
            }
            Err(e) => return Err(map_err(e)),
        };
        if a.get("deleted").and_then(Value::as_bool) != Some(true) {
            return Err(bad("word that the account is deleted"));
        }
        let failed = a.get("revoke_failed").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect();
        Ok(Deletion::Done { revoke_failed: failed })
    }

    /// `/v1/import` with an empty list, as a Mac's move with nothing in it:
    /// a number of its own each time, as the server goes on with the newest.
    fn offer_library(&self, token: &str, library_id: &str) -> Result<Offered, TransportError> {
        let nothing: String = sha2::Digest::finalize(<sha2::Sha256 as sha2::Digest>::new()).iter().map(|b: &u8| format!("{b:02x}")).collect();
        let mut number = [0u8; 16];
        getrandom::getrandom(&mut number).map_err(|e| TransportError::Permanent(e.to_string()))?;
        let number: String = number.iter().map(|b| format!("{b:02x}")).collect();
        let steps = [json!({ "do": "start", "library_id": library_id, "try": number }), json!({ "do": "finish", "library_id": library_id, "count": 0, "rows": nothing, "revs": nothing })];
        for step in steps {
            let r = self
                .agent
                .post(&self.url("/v1/import")?)
                .set(PROTOCOL_HEADER, &PROTOCOL.to_string())
                .set("Authorization", &format!("Bearer {token}"))
                .fetch_json(step);
            match r {
                Ok(r) => {
                    json_of(r)?;
                }
                Err(ureq::Error::Status(409, r)) => {
                    let body = json_of(r).unwrap_or(Value::Null);
                    return Ok(match body.get("error").and_then(Value::as_str) {
                        Some("not_empty") => Offered::NotEmpty,
                        Some("other_devices") => Offered::OtherDevices,
                        _ => Offered::Refused,
                    });
                }
                Err(e) => return Err(map_err(e)),
            }
        }
        Ok(Offered::Taken)
    }
}

#[cfg(test)]
mod debug_tests {
    /// What the right code gets, and the code itself: never in a debug form.
    #[test]
    fn a_sign_in_never_prints_its_token_or_code() {
        let s = super::SignedIn { device_token: "SECRET-device-token".into(), user_id: "u1".into(), library_id: "l1".into(), server_id: "s1".into() };
        let v = super::Verify { email: "a@example.org", code: "12345678", device_id: "d", device_name: "Phone", platform: "ios" };
        for (shown, secret) in [(format!("{s:?}"), "SECRET-device-token"), (format!("{v:?}"), "12345678")] {
            assert!(!shown.contains(secret), "{shown}");
        }
    }

    /// An address is personal: a debug form shows only its domain.
    #[test]
    fn a_sign_in_shows_only_the_addresss_domain() {
        let v = super::Verify { email: "reader.name@example.org", code: "12345678", device_id: "d", device_name: "Phone", platform: "ios" };
        let p = super::ProviderSignedIn {
            signed: super::SignedIn { device_token: "SECRET-device-token".into(), user_id: "u1".into(), library_id: "l1".into(), server_id: "s1".into() },
            email: Some("reader.name@example.org".into()),
        };
        for shown in [format!("{v:?}"), format!("{p:?}"), format!("{p:#?}")] {
            assert!(!shown.contains("reader.name") && !shown.contains("SECRET"), "{shown}");
            assert!(shown.contains("example.org"), "the domain still helps: {shown}");
        }
        assert!(!format!("{:?}", super::ProviderSignedIn { email: Some("no-at-sign".into()), ..p.clone() }).contains("no-at-sign"));
    }
}
