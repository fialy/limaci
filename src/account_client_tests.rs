//! Signing in on the Mac (`account_client`), against a fake server and an
//! in-memory store: never the network or the real Keychain.

use super::*;
use learning_skills_engine::account::TokenStore;
use learning_skills_net::account::{AccountApi, DeviceInfo, SignedIn, Verify};
use learning_skills_sync::TransportError;
use std::sync::Mutex;

#[derive(Default)]
struct Fake {
    /// What was asked, in order: "start <email>", "verify <email> <code> <device>",
    /// "remove <token> <device>".
    calls: Mutex<Vec<String>>,
    /// The next answer to `start`, `verify` or `remove_device`, if not OK.
    fail: Mutex<Option<TransportError>>,
}

impl Fake {
    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
    fn fail_next(&self, e: TransportError) {
        *self.fail.lock().unwrap() = Some(e);
    }
    fn answer(&self, call: String) -> Result<(), TransportError> {
        self.calls.lock().unwrap().push(call);
        match self.fail.lock().unwrap().take() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
}

const TOKEN: &str = "secret-token-made-for-this-test";

impl AccountApi for Fake {
    fn start(&self, email: &str) -> Result<(), TransportError> {
        self.answer(format!("start {email}"))
    }
    fn verify(&self, v: &Verify) -> Result<SignedIn, TransportError> {
        self.answer(format!("verify {} {} {}", v.email, v.code, v.device_id))?;
        Ok(SignedIn { device_token: TOKEN.into(), user_id: "u1".into(), library_id: "l1".into(), server_id: "s1".into() })
    }
    fn devices(&self, _: &str) -> Result<Vec<DeviceInfo>, TransportError> {
        Ok(vec![])
    }
    fn remove_device(&self, token: &str, device_id: &str) -> Result<(), TransportError> {
        self.answer(format!("remove {token} {device_id}"))
    }
}

const SERVER: &str = "https://api.example.test";

fn mac() -> ThisMac {
    ThisMac { device_id: "mac-1".into(), name: "Test Mac".into(), library: None }
}

fn signed_in(api: &Fake, tokens: &MemoryTokens) -> AccountState {
    start(api, " Sam@Example.org ").unwrap();
    verify(api, tokens, SERVER, &mac(), "Sam@Example.org", "1234 5678").unwrap()
}

#[test]
fn with_no_server_packs_arent_online_and_nothing_is_read() {
    let tokens = MemoryTokens::default();
    tokens.set("anything").unwrap();
    assert_eq!(load(&tokens, None), AccountState::NotOnline);
}

#[test]
fn the_right_code_signs_in_and_keeps_the_token_only_in_the_store() {
    let (api, tokens) = (Fake::default(), MemoryTokens::default());
    assert_eq!(load(&tokens, Some(SERVER)), AccountState::SignedOut);
    let state = signed_in(&api, &tokens);
    assert_eq!(state, AccountState::SignedIn { email: "sam@example.org".into() });
    let calls = api.calls();
    assert_eq!(calls[0], "start sam@example.org", "trimmed, lower case");
    assert!(calls[1].starts_with("verify sam@example.org 12345678 "), "{}", calls[1]);

    // Read back on the next launch; the token is there to use.
    assert_eq!(load(&tokens, Some(SERVER)), state);
    assert_eq!(token(&tokens, SERVER).as_deref(), Some(TOKEN));
    // Never in what's shown, logged or copied.
    for shown in [format!("{state:?}"), format!("{:?}", saved(&tokens)), state.menu_header(), state.plan_line().to_string()] {
        assert!(!shown.contains(TOKEN), "{shown}");
    }
}

#[test]
fn a_store_for_another_server_or_unreadable_is_signed_out() {
    let (api, tokens) = (Fake::default(), MemoryTokens::default());
    signed_in(&api, &tokens);
    assert_eq!(load(&tokens, Some("https://other.example.test")), AccountState::SignedOut);
    assert_eq!(token(&tokens, "https://other.example.test"), None);
    tokens.set("not json").unwrap();
    assert_eq!(load(&tokens, Some(SERVER)), AccountState::SignedOut);
}

#[test]
fn a_wrong_code_or_no_network_says_so_and_saves_nothing() {
    let (api, tokens) = (Fake::default(), MemoryTokens::default());
    start(&api, "sam@example.org").unwrap();
    api.fail_next(TransportError::Unauthorized);
    let e = verify(&api, &tokens, SERVER, &mac(), "sam@example.org", "12345678").unwrap_err();
    assert!(e.contains("isn't right"), "{e}");
    assert_eq!(tokens.get(), None);

    api.fail_next(TransportError::Offline);
    let e = start(&api, "sam@example.org").unwrap_err();
    assert_eq!(e, "Can't reach the server. Your notes are fine; try again when you're online.");
    api.fail_next(TransportError::RetryLater(None));
    assert!(start(&api, "sam@example.org").unwrap_err().contains("Wait a minute"));
}

#[test]
fn what_isnt_an_email_or_a_code_never_goes_to_the_server() {
    let (api, tokens) = (Fake::default(), MemoryTokens::default());
    for bad in ["", "sam", "sam@", "@example.org", "sam@example", "sam @example.org", "a@b@example.org", "sam@exam\nple.org"] {
        assert!(start(&api, bad).is_err(), "{bad:?}");
    }
    let long = format!("{}@example.org", "a".repeat(250));
    assert!(start(&api, &long).is_err());
    for bad in ["", "1234567", "123456789", "1234abcd", "12345678x"] {
        assert!(verify(&api, &tokens, SERVER, &mac(), "sam@example.org", bad).is_err(), "{bad:?}");
    }
    assert_eq!(api.calls(), Vec::<String>::new());
}

/// This build's server: https, beside the website. No test ever gets it.
#[test]
fn the_server_is_ours_and_no_test_reaches_it() {
    assert_eq!(super::SERVER, Some("https://api.limaci.com"));
    assert_eq!(server_for(None), None);
    assert_eq!(super::server_in(None, false).as_deref(), super::SERVER, "Limaci, and a copy built for it");
    assert_eq!(super::server_in(Some(" http://127.0.0.1:9 "), false).as_deref(), Some("http://127.0.0.1:9"));
}

/// The iPhone app has its own copy of the address: where one stands in its
/// code, it's this one. (Read while testing; a copy of the code without
/// `ios/` is fine.)
#[test]
fn the_iphone_app_names_the_same_server() {
    let Ok(dir) = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/ios/LearningSkills")) else { return };
    for file in dir.map(|f| f.unwrap().path()).filter(|f| f.extension().is_some_and(|e| e == "swift")) {
        let code = std::fs::read_to_string(&file).unwrap();
        for at in code.match_indices("\"https://api.").map(|(i, _)| i + 1) {
            let address = code[at..].split('"').next().unwrap();
            assert_eq!(Some(address), super::SERVER, "{}", file.display());
        }
    }
}

/// The device the server knows is the one the notes sync as.
#[test]
fn it_signs_in_as_the_librarys_own_device() {
    let (api, tokens) = (Fake::default(), MemoryTokens::default());
    signed_in(&api, &tokens);
    assert!(api.calls()[1].ends_with(" mac-1"), "{:?}", api.calls());
    let s = saved(&tokens).unwrap();
    assert_eq!((s.device_id.as_str(), s.user_id.as_str(), s.library_id.as_str(), s.deleting), ("mac-1", "u1", "l1", false));
}

/// Notes that are in one account never meet another's.
#[test]
fn a_mac_whose_notes_are_in_an_account_signs_in_to_no_other() {
    let (api, tokens) = (Fake::default(), MemoryTokens::default());
    let of = |l: &str| ThisMac { library: Some(l.into()), ..mac() };
    assert_eq!(verify(&api, &tokens, SERVER, &of("another"), "sam@example.org", "12345678").unwrap_err(), OTHER_ACCOUNT);
    assert_eq!(api.calls().last().unwrap(), &format!("remove {TOKEN} mac-1"), "signed out there again");
    assert_eq!(tokens.get(), None);
    verify(&api, &tokens, SERVER, &of("l1"), "sam@example.org", "12345678").unwrap();
}

/// An item from before the library was kept there still reads.
#[test]
fn an_older_sign_in_still_reads() {
    let tokens = MemoryTokens::default();
    tokens.set(&format!(r#"{{"v":1,"server":"{SERVER}","email":"sam@example.org","device_id":"d","token":"t"}}"#)).unwrap();
    let s = saved(&tokens).unwrap();
    assert_eq!((s.library_id.as_str(), s.deleting), ("", false));
    keep(&tokens, &Saved { deleting: true, ..s }).unwrap();
    assert!(saved(&tokens).unwrap().deleting);
}

#[test]
fn signing_out_tells_the_server_and_forgets_the_token_even_offline() {
    let (api, tokens) = (Fake::default(), MemoryTokens::default());
    signed_in(&api, &tokens);
    let device = saved(&tokens).unwrap().device_id;
    assert_eq!(sign_out(&api, &tokens), AccountState::SignedOut);
    assert_eq!(api.calls().last().unwrap(), &format!("remove {TOKEN} {device}"));
    assert_eq!(tokens.get(), None);

    signed_in(&api, &tokens);
    api.fail_next(TransportError::Offline);
    assert_eq!(sign_out(&api, &tokens), AccountState::SignedOut);
    assert_eq!(tokens.get(), None, "signed out on this Mac whatever the server said");
}

#[test]
fn the_chip_and_menu_words() {
    assert_eq!(AccountState::NotOnline.plan_line(), crate::account::LOCAL_PLAN);
    assert_eq!(AccountState::SignedOut.plan_line(), crate::account::LOCAL_PLAN);
    assert_eq!(AccountState::SignedIn { email: "sam@example.org".into() }.plan_line(), "Signed in");
    assert_eq!(AccountState::SignedOut.menu_header(), "Not signed in");
    assert_eq!(AccountState::SignedIn { email: "sam@example.org".into() }.menu_header(), "sam@example.org");
}

/// What's kept, in a debug form (a panic, a log line): the address's
/// domain only, never the name before it; no token.
#[test]
fn the_saved_accounts_debug_shows_only_the_domain() {
    let s = Saved { server: SERVER.into(), email: "sam@example.org".into(), device_id: "d".into(), token: TOKEN.into(), user_id: "u1".into(), library_id: String::new(), deleting: false };
    let shown = format!("{s:?}");
    assert!(!shown.contains("sam"), "{shown}");
    assert!(shown.contains("\"…@example.org\""), "{shown}");
    assert!(!shown.contains(TOKEN), "{shown}");
    let odd = Saved { email: "no-at-sign".into(), ..s };
    let shown = format!("{odd:?}");
    assert!(!shown.contains("no-at-sign") && shown.contains("email: \"…\""), "{shown}");
}

/// An address is personal: the account's debug forms show its domain
/// only, and never the token.
#[test]
fn the_account_never_prints_its_address_or_token() {
    let state = AccountState::SignedIn { email: "sam.private@example.org".into() };
    let saved = Saved { server: "https://s".into(), email: "sam.private@example.org".into(), device_id: "d1".into(), token: "tok-SECRET-123".into(), user_id: "u1".into(), library_id: "l".into(), deleting: false };
    let shown = format!("{state:?} {state:#?} {saved:?} {saved:#?}");
    assert!(!shown.contains("sam.private") && !shown.contains("tok-SECRET-123"), "{shown}");
    assert!(shown.contains("…@example.org"), "{shown}");
    assert_eq!(format!("{:?}", AccountState::SignedOut), "SignedOut");
}
