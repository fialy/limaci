//! Another AI on this Mac, part 1 (local-ai.md §1): the typed address, and
//! the one way to ask it, which reaches only this Mac. Fake servers on
//! 127.0.0.1 with free ports (never 1234, 8080, 9931 or 11434).

use super::{MAX_ANSWER, check, check_address, get, loopback, model_for, models, read_answer};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A server answering every request with `answer`; how many it got.
fn server(answer: &'static str) -> (u16, Arc<AtomicUsize>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let got = Arc::new(AtomicUsize::new(0));
    let n = got.clone();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { break };
            n.fetch_add(1, Ordering::SeqCst);
            let mut buf = [0u8; 4096];
            let _ = s.read(&mut buf);
            let _ = s.write_all(answer.as_bytes());
        }
    });
    (port, got)
}

fn json(body: &str) -> String {
    format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
}

#[test]
fn the_three_names_of_this_mac_are_taken() {
    for (typed, kept) in [
        ("http://localhost:1234", "http://localhost:1234"),
        ("http://127.0.0.1:9931/v1", "http://127.0.0.1:9931"),
        ("http://[::1]:8080/", "http://[::1]:8080"),
        ("  http://localhost:1234/v1/  ", "http://localhost:1234"),
        ("http://localhost", "http://localhost"),
    ] {
        assert_eq!(check_address(typed).as_deref(), Ok(kept), "{typed}");
    }
}

#[test]
fn every_other_form_is_refused_in_plain_words() {
    let https = "doesn\u{2019}t use https";
    let user = "user name";
    let marks = "?, # or \\";
    let host = "Only a program on this Mac";
    let port = "The port is a number";
    let path = "ends at the port, or at /v1";
    for (typed, words) in [
        ("https://localhost:1234", https),
        ("http://user@localhost:1234", user),
        ("http://user:pw@localhost:1234", user),
        ("http://localhost:1234?x=1", marks),
        ("http://localhost:1234#top", marks),
        ("http://evil.com?@localhost", marks),
        ("http://evil.com\\@localhost", marks),
        ("http://example.com:1234", host),
        ("http://0.0.0.0:1234", host),
        ("http://studio.local:1234", host),
        ("http://localhost.example.com:1234", host),
        ("http://localhostx:1234", host),
        ("http://127.1:1234", host),
        ("http://2130706433:1234", host),
        ("http://127.0.0.2:1234", host),
        ("http://[::ffff:127.0.0.1]:1234", host),
        ("http://localhost:99999", port),
        ("http://localhost:12a", port),
        ("http://localhost:+80", port),
        ("http://localhost:1234/api", path),
        ("localhost:1234", "Start the address with http://"),
        ("", "Start the address with http://"),
    ] {
        let e = check_address(typed).expect_err(typed);
        assert!(e.contains(words) && e.ends_with('.'), "{typed}: {e}");
    }
}

/// The models, from `/v1/models`.
#[test]
fn the_models_are_listed() {
    let (port, got) = server(Box::leak(json(r#"{"object":"list","data":[{"id":"qwen3-8b","object":"model"},{"id":"gemma-3"}]}"#).into_boxed_str()));
    assert_eq!(models(&format!("http://127.0.0.1:{port}")).unwrap(), ["qwen3-8b", "gemma-3"]);
    // Once for the list, once for each of the two lists with kinds.
    assert_eq!(got.load(Ordering::SeqCst), 3);
}

/// A redirect isn't followed: the other server gets nothing.
#[test]
fn a_redirect_goes_nowhere() {
    let (other, got_other) = server("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}");
    let redirect: &'static str = Box::leak(format!("HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{other}/v1/models\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").into_boxed_str());
    let (port, _) = server(redirect);
    let e = get(&format!("http://127.0.0.1:{port}"), "/models").expect_err("a redirect is an error");
    assert!(e.contains("redirect"), "{e}");
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert_eq!(got_other.load(Ordering::SeqCst), 0);
}

/// A bad address that got into the settings anyway: nothing goes out.
#[test]
fn a_bad_saved_address_sends_nothing() {
    let (port, got) = server("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}");
    for saved in [format!("http://127.1:{port}"), format!("https://127.0.0.1:{port}"), format!("http://127.0.0.1:{port}/x")] {
        assert!(get(&saved, "/models").is_err(), "{saved}");
    }
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert_eq!(got.load(Ordering::SeqCst), 0);
}

/// Run by `a_proxy_in_the_environment_is_not_used` in a child process,
/// with HTTP_PROXY and ALL_PROXY set: the program is asked directly.
#[test]
#[ignore]
fn asks_directly_with_a_proxy_set() {
    let Ok(port) = std::env::var("LSK_LOCAL_AI_PORT") else { return };
    assert!(std::env::var("HTTP_PROXY").is_ok() && std::env::var("ALL_PROXY").is_ok());
    assert_eq!(models(&format!("http://127.0.0.1:{port}")).unwrap(), ["m"]);
}

#[test]
fn a_proxy_in_the_environment_is_not_used() {
    let (port, got) = server(Box::leak(json(r#"{"data":[{"id":"m"}]}"#).into_boxed_str()));
    let (proxy, got_proxy) = server("HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n");
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "local_ai::tests::asks_directly_with_a_proxy_set", "--ignored", "--nocapture"])
        .env("LSK_LOCAL_AI_PORT", port.to_string())
        .env("HTTP_PROXY", format!("http://127.0.0.1:{proxy}"))
        .env("http_proxy", format!("http://127.0.0.1:{proxy}"))
        .env("ALL_PROXY", format!("http://127.0.0.1:{proxy}"))
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && text.contains("1 passed"), "{text}");
    assert!(got.load(Ordering::SeqCst) > 0, "the program was asked");
    assert_eq!(got_proxy.load(Ordering::SeqCst), 0, "the proxy wasn't");
}

/// An endless line, and an endless answer, stop at their limits.
#[test]
/// (A streamed answer's lines: `stream::tests::a_long_line_or_a_long_answer_stops`.)
fn endless_answers_stop() {
    let e = read_answer(std::io::repeat(b'{').take((MAX_ANSWER * 2) as u64)).expect_err("a body too long");
    assert!(e.contains("too long"), "{e}");
    assert_eq!(read_answer(&b"{\"a\":1}"[..]).unwrap(), "{\"a\":1}");
}

/// The agent's own resolver: this Mac's addresses only, no DNS.
#[test]
fn names_resolve_only_to_this_mac() {
    assert_eq!(loopback("localhost:5").unwrap().len(), 2);
    assert!(loopback("127.0.0.1:5").unwrap().iter().all(|a| a.ip().is_loopback()));
    assert!(loopback("[::1]:5").unwrap().iter().all(|a| a.ip().is_loopback()));
    for n in ["example.com:80", "localhost.example.com:80", "10.0.0.2:80", "0.0.0.0:80", "127.0.0.2:80", "localhost"] {
        assert!(loopback(n).is_err(), "{n}");
    }
}

/// Every way the program can fail to answer says what happened, then one
/// thing to check: closed at once, an answer that isn't HTTP, and nothing
/// listening.
#[test]
fn a_failure_to_answer_says_what_to_check() {
    const ASK: &str = "Is the program running, with its server on?";
    let (closes, _) = server("");
    let (garbles, _) = server("not http at all\r\n\r\n");
    let free = crate::test_ports::refused_port();
    for port in [closes, garbles, free] {
        let e = get(&format!("http://127.0.0.1:{port}"), "/models").expect_err("no answer");
        assert!(e.ends_with(ASK), "port {port}: {e}");
        assert!(e.contains(&format!("127.0.0.1:{port}")), "{e}");
    }
}

/// A program answering each path in `lists` with its body, any other with
/// what LM Studio says to one it doesn't know.
fn program(lists: Vec<(&'static str, serde_json::Value)>) -> String {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { break };
            let mut buf = [0u8; 4096];
            let n = s.read(&mut buf).unwrap_or(0);
            let head = String::from_utf8_lossy(&buf[..n]).to_string();
            let body = lists.iter().find(|(p, _)| head.starts_with(&format!("GET {p} "))).map_or(r#"{"error":"Unexpected endpoint or method."}"#.to_string(), |(_, b)| b.to_string());
            let _ = s.write_all(json(&body).as_bytes());
        }
    });
    base
}

/// Models for searching aren't in the list, as they can't chat: by the kind
/// the program gives them, in LM Studio's list of today or the one before.
/// What it doesn't call that stays, whatever its name.
#[test]
fn search_models_are_left_out_by_what_the_program_says() {
    use serde_json::json;
    let all = |ids: &[&str]| json!({ "data": ids.iter().map(|i| json!({ "id": i })).collect::<Vec<_>>() });
    let ids = ["qwen/qwen3.5-9b", "text-embedding-nomic-embed-text-v1.5", "nomic-loaded", "embedding-chatter", "not-in-the-list"];
    let today = json!({ "models": [
        { "type": "llm", "key": "qwen/qwen3.5-9b", "loaded_instances": [{ "id": "qwen/qwen3.5-9b" }] },
        { "type": "embedding", "key": "text-embedding-nomic-embed-text-v1.5", "loaded_instances": [{ "id": "nomic-loaded" }] },
        { "type": "llm", "key": "embedding-chatter" },
    ] });
    let base = program(vec![("/v1/models", all(&ids)), ("/api/v1/models", today)]);
    assert_eq!(models(&base).unwrap(), ["qwen/qwen3.5-9b", "embedding-chatter", "not-in-the-list"]);
    // The older list.
    let before = json!({ "data": [{ "id": "a", "type": "vlm" }, { "id": "b", "type": "embeddings" }, { "id": "c" }] });
    let base = program(vec![("/v1/models", all(&["a", "b", "c"])), ("/api/v0/models", before)]);
    assert_eq!(models(&base).unwrap(), ["a", "c"]);
    // It doesn't say, or says something else: the list stays as it is.
    for other in [json!({ "models": "none" }), json!({ "models": [{ "key": "text-embedding-x" }, 3] }), json!([])] {
        let base = program(vec![("/v1/models", all(&["m", "text-embedding-x"])), ("/api/v1/models", other)]);
        assert_eq!(models(&base).unwrap(), ["m", "text-embedding-x"]);
    }
}

/// A new LM Studio has its own search model: with one chat model beside
/// it, that's the only one, used without choosing; alone, there's none.
#[test]
fn the_only_model_that_chats_is_the_only_one() {
    use crate::helper_check::Helper;
    use serde_json::json;
    let kinds = json!({ "models": [{ "type": "llm", "key": "chat" }, { "type": "embedding", "key": "search" }] });
    let base = program(vec![("/v1/models", json!({ "data": [{ "id": "chat" }, { "id": "search" }] })), ("/api/v1/models", kinds.clone())]);
    assert_eq!(model_for("", &base).as_deref(), Some("chat"));
    assert_eq!((check(&base, ""), check(&base, "chat"), check(&base, "search")), (Helper::Ready, Helper::Ready, Helper::LocalNoModel));
    let base = program(vec![("/v1/models", json!({ "data": [{ "id": "search" }] })), ("/api/v1/models", kinds)]);
    assert_eq!(models(&base).unwrap(), Vec::<String>::new());
    assert_eq!((model_for("", &base), check(&base, "")), (None, Helper::LocalNoModel));
    // One that's chosen is used without asking what else there is.
    assert_eq!(model_for("mine", "http://127.0.0.1:1").as_deref(), Some("mine"));
}
