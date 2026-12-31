//! An answer read as it's written, against a stand-in on this Mac that
//! sends slowly, breaks off, sends nonsense or never answers. Never a real
//! Ollama; made-up words only.

use super::*;
use crate::ollama::{OllamaEvent, Phase, run_turn_with};
use crate::ollama_room::Room;
use serde_json::json;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{Sender, channel};
use std::time::Instant;

const OK: &str = "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nConnection: close\r\n\r\n";
const WAIT: Duration = Duration::from_secs(20);

/// A stand-in: `answer` writes to each connection, given which it is and
/// what was asked; the bodies asked.
fn stand_in(answer: impl Fn(usize, &mut TcpStream) + Send + 'static) -> (String, Receiver<Value>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let host = format!("http://{}", l.local_addr().unwrap());
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        for (i, c) in l.incoming().enumerate() {
            let Ok(mut c) = c else { break };
            let mut r = BufReader::new(c.try_clone().unwrap());
            let mut len = 0;
            loop {
                let mut line = String::new();
                if r.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    len = v.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0; len];
            let _ = r.read_exact(&mut body);
            let _ = tx.send(serde_json::from_slice(&body).unwrap_or(Value::Null));
            answer(i, &mut c);
        }
    });
    (host, rx)
}

fn put(c: &mut TcpStream, s: &str) {
    let _ = c.write_all(s.as_bytes());
    let _ = c.flush();
}

fn line(v: Value) -> String {
    format!("{v}\n")
}

fn says(t: &str) -> String {
    line(json!({ "message": { "role": "assistant", "content": t }, "done": false }))
}

fn end() -> String {
    line(json!({ "message": { "role": "assistant", "content": "" }, "done": true, "prompt_eval_count": 9 }))
}

/// Waits until the app closes the connection, and says that it did.
fn hold(c: &mut TcpStream, closed: &Sender<()>) {
    let _ = c.set_read_timeout(Some(WAIT));
    if !matches!(c.read(&mut [0; 8]), Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut)) {
        let _ = closed.send(());
    }
}

fn system(id: &str) -> Value {
    json!({ "role": "system", "content": format!("Rules.\n=== Current note ===\nid: {id}\nslug: s\n") })
}

type Run = (Vec<OllamaEvent>, Vec<String>, Vec<Value>);

/// One turn from start to end: its events, the tools run, the history.
fn turn(host: &str) -> Run {
    let (tx, rx) = async_channel::unbounded();
    let ran = std::cell::RefCell::new(Vec::new());
    let mut history = vec![system("4")];
    run_turn_with("What is this?", host, "m", Room { ask: Some(16_384), tokens: 16_384, more: true, think: None }, &mut history, &tx, &|n, _| {
        ran.borrow_mut().push(n.to_string());
        Ok("found".into())
    });
    let events: Vec<OllamaEvent> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
    let Some(OllamaEvent::Done(kept)) = events.last().cloned() else { panic!("{events:?}") };
    (events, ran.into_inner(), kept)
}

fn words(events: &[OllamaEvent]) -> String {
    events.iter().filter_map(|e| if let OllamaEvent::AssistantText(t) = e { Some(t.as_str()) } else { None }).collect()
}

fn error(events: &[OllamaEvent]) -> Option<(String, Option<String>)> {
    events.iter().find_map(|e| match e {
        OllamaEvent::Error(e) => Some((e.clone(), None)),
        OllamaEvent::ErrorWithDetails(e, raw) => Some((e.clone(), Some(raw.clone()))),
        _ => None,
    })
}

/// The first words are here while Ollama still writes the rest.
#[test]
fn the_words_come_while_they_are_written() {
    let (go, wait) = channel::<()>();
    let (host, _asked) = stand_in(move |_, c| {
        put(c, OK);
        put(c, &says("Snails "));
        // Not before the test has seen them.
        if wait.recv_timeout(WAIT).is_ok() {
            put(c, &(says("move slowly.") + &end()));
        }
    });
    let (tx, rx) = async_channel::unbounded();
    let worker = std::thread::spawn(move || {
        run_turn_with("What is this?", &host, "m", Room { ask: None, tokens: 16_384, more: true, think: None }, &mut vec![system("-")], &tx, &|_, _| Ok(String::new()));
    });
    let mut seen = Vec::new();
    while words(&seen).is_empty() {
        seen.push(rx.recv_blocking().expect("its first words"));
    }
    assert_eq!(words(&seen), "Snails ");
    assert!(matches!(seen[0], OllamaEvent::Phase(Phase::Reading { note: false })), "{seen:?}");
    go.send(()).unwrap();
    worker.join().unwrap();
    while let Ok(e) = rx.try_recv() {
        seen.push(e);
    }
    assert_eq!((words(&seen).as_str(), error(&seen)), ("Snails move slowly.", None));
}

/// A tool call in a streamed answer is run once the answer has ended, and
/// what it thinks is never shown, though Ollama gets it back.
#[test]
fn a_streamed_tool_call_runs_and_the_thinking_isnt_shown() {
    let (host, asked) = stand_in(|i, c| {
        put(c, OK);
        if i > 0 {
            return put(c, &(says("\n\n") + &says("Three notes.") + &end()));
        }
        for t in ["SECRET ", "thoughts"] {
            put(c, &line(json!({ "message": { "role": "assistant", "content": "", "thinking": t }, "done": false })));
        }
        let call = json!({ "message": { "role": "assistant", "content": "", "tool_calls": [{ "function": { "name": "search", "arguments": { "query": "snails" } } }] }, "done": false });
        put(c, &(says("Let me look.") + &line(call) + &end()));
    });
    let (events, ran, kept) = turn(&host);
    assert_eq!((words(&events).as_str(), ran, error(&events)), ("Let me look.Three notes.", vec!["search".to_string()], None));
    let phases: Vec<Phase> = events.iter().filter_map(|e| if let OllamaEvent::Phase(p) = e { Some(*p) } else { None }).collect();
    assert_eq!(phases, [Phase::Reading { note: true }, Phase::Thinking, Phase::Thinking]);
    let shown: Vec<_> = events.iter().filter(|e| !matches!(e, OllamaEvent::Done(_))).collect();
    assert!(!format!("{shown:?}").contains("SECRET"), "{shown:?}");
    let (first, second) = (asked.recv_timeout(WAIT).unwrap(), asked.recv_timeout(WAIT).unwrap());
    assert_eq!(first["stream"], true);
    assert_eq!(second["messages"][2]["thinking"], "SECRET thoughts");
    assert_eq!(second["messages"][2]["tool_calls"][0]["function"]["arguments"]["query"], "snails");
    assert_eq!(second["messages"][3], json!({ "role": "tool", "name": "search", "content": "found" }));
    assert_eq!(kept.len(), 5);
}

/// What it thinks, written into the answer itself in pieces cut anywhere:
/// not shown nor kept as said, whatever comes after it is.
#[test]
fn thoughts_in_the_answer_itself_arent_shown() {
    for (pieces, shown, thought) in [
        (vec!["\n<th", "ink>SECRET ", "thoughts</thi", "nk>\n\n", "Snails ", "move."], "Snails move.", "SECRET thoughts"),
        (vec!["<think>\n\n</think>\n\nSnails."], "Snails.", "\n\n"),
        (vec!["<", "b>Snails</b> and <think>"], "<b>Snails</b> and <think>", ""),
        (vec!["<th"], "<th", ""),
        (vec!["<think>SECRET"], "", "SECRET"),
        (vec!["<think></think>\n"], "", ""),
    ] {
        let tagged = pieces.concat().trim_start().starts_with("<think>");
        let (host, _) = stand_in(move |_, c| put(c, &(OK.to_string() + &pieces.iter().map(|p| says(p)).collect::<String>() + &end())));
        let (events, _, kept) = turn(&host);
        let last = kept.last().unwrap();
        assert_eq!((words(&events).as_str(), last["content"].as_str(), last["thinking"].as_str().unwrap_or_default()), (shown, Some(shown), thought));
        assert_eq!(events.iter().filter(|e| matches!(e, OllamaEvent::Phase(Phase::Thinking))).count(), usize::from(tagged), "said once");
        assert_eq!(error(&events).map(|e| e.0), shown.is_empty().then(|| crate::ollama::ONLY_THOUGHT.to_string()));
    }
}

/// `think` is sent when the model takes it, in every round, and otherwise
/// isn't there at all.
#[test]
fn think_goes_only_to_a_model_that_takes_it() {
    for think in [None, Some(false), Some(true)] {
        let (host, asked) = stand_in(|_, c| put(c, &(OK.to_string() + &says("Snails.") + &end())));
        let (tx, _rx) = async_channel::unbounded();
        run_turn_with("What is this?", &host, "m", Room { ask: None, tokens: 16_384, more: true, think }, &mut vec![system("-")], &tx, &|_, _| Ok(String::new()));
        assert_eq!(asked.recv_timeout(WAIT).unwrap().get("think"), think.map(Value::from).as_ref());
    }
}

/// It stops halfway: what came is shown, it's said, and nothing half-said
/// is kept or run.
#[test]
fn an_answer_that_stops_halfway_is_said_and_not_run() {
    let call = line(json!({ "message": { "role": "assistant", "content": "", "tool_calls": [{ "function": { "name": "write_note", "arguments": {} } }] }, "done": false }));
    let half = says("Snails ") + &call;
    for (head, broke) in [(OK.to_string(), false), (OK.replace("Connection", "Content-Length: 9000\r\nConnection"), true)] {
        let half = half.clone();
        let (host, _) = stand_in(move |_, c| put(c, &format!("{head}{half}")));
        let (events, ran, kept) = turn(&host);
        assert_eq!((words(&events).as_str(), ran.len(), kept.len()), ("Snails ", 0, 2));
        let (shown, raw) = error(&events).expect("said");
        assert_eq!((shown.as_str(), raw.is_some()), (CUT_OFF, broke));
    }
    // What it said of a note that didn't fit was from a part: that's said.
    let (host, _) = stand_in(|_, c| put(c, &format!("{OK}{}", says("Snails "))));
    let (tx, rx) = async_channel::unbounded();
    let long = format!("{}{}", system("4")["content"].as_str().unwrap(), "Snails move slowly.\n".repeat(5_000));
    run_turn_with("What is this?", &host, "m", Room { ask: None, tokens: 16_384, more: true, think: None }, &mut vec![json!({ "role": "system", "content": long })], &tx, &|_, _| Ok(String::new()));
    assert!(std::iter::from_fn(|| rx.try_recv().ok()).any(|e| matches!(e, OllamaEvent::Note(t) if t.contains("the end of the open note"))));
}

#[test]
fn a_broken_line_and_ollamas_own_error_are_said() {
    let (host, _) = stand_in(|_, c| put(c, &format!("{OK}{}{{\"message\": oh\n", says("Snails "))));
    let (events, _, kept) = turn(&host);
    let (shown, raw) = error(&events).expect("said");
    assert!(shown.starts_with("Ollama's answer couldn't be read") && raw.is_some_and(|r| r.contains("line 1")), "{shown}");
    assert_eq!(kept.len(), 2);
    let (host, _) = stand_in(|_, c| put(c, &format!("{OK}{}", line(json!({ "error": "out of memory" })))));
    assert_eq!(error(&turn(&host).0), Some(("Ollama said: \u{201C}out of memory\u{201D}".into(), None)));
    // As it closes: with its own words or none.
    for (body, own) in [("", ""), ("{\"error\":\"llama runner process has terminated\"}", " It said: \u{201C}llama runner process has terminated\u{201D}")] {
        let (host, _) = stand_in(move |_, c| put(c, &format!("HTTP/1.1 500 Internal Server Error\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())));
        let said = format!("Ollama stopped with an error (500). It may have been closed, or run out of memory. Check that it\u{2019}s open, then send your message again.{own}");
        assert_eq!(error(&turn(&host).0), Some((said, None)));
    }
    let missing = "{\"error\":\"model \\\"m\\\" not found\"}";
    let (host, _) = stand_in(move |_, c| put(c, &format!("HTTP/1.1 404 Not Found\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{missing}", missing.len())));
    assert!(error(&turn(&host).0).is_some_and(|e| e.0.contains("ollama pull m")));
    let off = format!("http://127.0.0.1:{}", crate::test_ports::refused_port());
    assert!(error(&turn(&off).0).is_some_and(|e| e.0.starts_with("Ollama isn't running at")));
}

type Post = fn(&str, &str, &Value, &dyn Fn() -> bool, Limits, &mut dyn FnMut(&Value)) -> Result<(), Ended>;
/// On this Mac, and as at another computer.
const BOTH: [Post; 2] = [post, elsewhere];

/// No limit for an answer that keeps coming; one that's silent ends.
#[test]
fn only_silence_ends_it() {
    let short = Limits { first_word: Duration::from_millis(1_500), between_words: Duration::from_millis(1_500) };
    for post in BOTH {
        let (host, _) = stand_in(|_, c| {
            put(c, OK);
            for _ in 0..8 {
                std::thread::sleep(Duration::from_millis(300));
                put(c, &says("slowly "));
            }
            put(c, &end());
        });
        let (began, mut got) = (Instant::now(), 0);
        assert_eq!(post(&host, "m", &json!({}), &|| false, short, &mut |_| got += 1), Ok(()));
        assert!(began.elapsed() > short.first_word && got == 9, "{got}");
        for head in ["", OK] {
            let (closed, _keep) = channel();
            let (host, _) = stand_in(move |_, c| {
                put(c, head);
                hold(c, &closed);
            });
            assert_eq!(post(&host, "m", &json!({}), &|| false, short, &mut |_| ()), Err(Ended::Error(SILENT.into(), None)));
        }
    }
    assert!(SILENT.contains(&format!("for {} minutes", crate::local_ai::stream::NOTHING.as_secs() / 60)));
}

/// Stop, while it loads or reads (nothing came yet) and while it writes:
/// the turn ends at once, and on this Mac Ollama is let go.
#[test]
fn stop_works_in_every_phase() {
    for (which, post) in BOTH.into_iter().enumerate() {
        for sent in ["".to_string(), format!("{OK}{}", says("Snails "))] {
            let (closed, was_closed) = channel();
            let some = !sent.is_empty();
            let (host, asked) = stand_in(move |_, c| {
                put(c, &sent);
                hold(c, &closed);
            });
            let stop = std::sync::Arc::new(AtomicBool::new(false));
            let s = stop.clone();
            let (tx, came) = channel();
            let worker = std::thread::spawn(move || post(&host, "m", &json!({}), &|| s.load(SeqCst), Limits::default(), &mut |_| _ = tx.send(())));
            asked.recv_timeout(WAIT).expect("asked");
            if some {
                came.recv_timeout(WAIT).expect("its first words");
            }
            let pressed = Instant::now();
            stop.store(true, SeqCst);
            assert_eq!(worker.join().unwrap(), Err(Ended::Stopped));
            assert!(pressed.elapsed() < Duration::from_secs(5), "{:?}", pressed.elapsed());
            if which == 0 {
                was_closed.recv_timeout(WAIT).expect("the connection is closed");
            }
        }
    }
}

/// At another computer: the same answer, and the same words for what fails.
#[test]
fn another_computers_ollama_answers_the_same() {
    let (host, asked) = stand_in(|_, c| put(c, &format!("{OK}{}{}", says("Snails."), end())));
    let mut got = Vec::new();
    assert_eq!(elsewhere(&host, "m", &json!({ "model": "m" }), &|| false, Limits::default(), &mut |v| got.push(v["message"]["content"].clone())), Ok(()));
    assert_eq!((got, asked.recv_timeout(WAIT).unwrap()), (vec![json!("Snails."), json!("")], json!({ "model": "m" })));
    let off = format!("http://127.0.0.1:{}", crate::test_ports::refused_port());
    let Err(Ended::Error(shown, None)) = elsewhere(&off, "m", &json!({}), &|| false, Limits::default(), &mut |_| ()) else { panic!() };
    assert!(shown.starts_with("Ollama isn't running at"), "{shown}");
}
