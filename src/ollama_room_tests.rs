//! What Ollama is asked for, and what goes when it isn't enough, against
//! a stand-in on this Mac. Never a real Ollama; made-up notes only.

use super::*;
use crate::ollama::{NO_ROOM_LEFT, ONLY_PART, OllamaEvent, run_turn_with, too_small};
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::Arc;

pub(crate) type Asked = Arc<Mutex<Vec<(String, Value)>>>;

/// A stand-in: `answer` for each request's path and body.
pub(crate) fn stand_in(mut answer: impl FnMut(&str, &Value) -> Value + Send + 'static) -> (String, Asked) {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let host = format!("http://{}", l.local_addr().unwrap());
    let asked: Asked = Default::default();
    let a = asked.clone();
    std::thread::spawn(move || {
        for c in l.incoming() {
            let Ok(mut c) = c else { break };
            let mut r = BufReader::new(c.try_clone().unwrap());
            let (mut path, mut len) = (String::new(), 0);
            loop {
                let mut line = String::new();
                if r.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                if path.is_empty() {
                    path = line.split(' ').nth(1).unwrap_or_default().to_string();
                }
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    len = v.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0; len];
            let _ = r.read_exact(&mut body);
            let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
            let said = answer(&path, &body).to_string();
            a.lock().unwrap().push((path, body));
            let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{said}", said.len());
        }
    });
    (host, asked)
}

/// An Ollama that takes `its` by itself and has a model of `most`, with
/// `parameters` of its own; `loaded`: with this size already.
fn ollama(its: usize, most: usize, parameters: &'static str, loaded: Option<usize>) -> (String, Asked) {
    let mut now = loaded;
    stand_in(move |path, body| match path {
        "/api/show" => json!({ "parameters": parameters, "model_info": { "general.architecture": "qwen3", "qwen3.context_length": most } }),
        "/api/ps" => json!({ "models": now.map(|n| json!({ "name": "m:latest", "model": "m:latest", "context_length": n })).into_iter().collect::<Vec<_>>() }),
        _ => {
            now = Some(body["options"]["num_ctx"].as_u64().map_or(its, |n| n as usize));
            json!({ "message": { "role": "assistant", "content": "" }, "done": true })
        }
    })
}

fn size(host: &str, wanted: usize) -> Option<usize> {
    find(host, "m", wanted, Default::default(), &|| false, &|_| ()).ask
}

#[test]
fn it_asks_by_the_macs_memory() {
    assert_eq!([8, 15, 16, 24, 64].map(|gb: u64| wanted(gb << 30)), [8_192, 8_192, 16_384, 16_384, 16_384]);
    assert_eq!(wanted(0), 8_192, "not known");
    assert!(memory() >= 4 << 30, "this Mac says how much it has");
    assert!(here("http://127.0.0.1:11434") && here("http://localhost:11434") && !here("http://192.168.1.4:11434"));
}

#[test]
fn never_more_than_the_model_reads_nor_less_than_is_set() {
    assert_eq!(size(&ollama(4_096, 40_960, "", None).0, 16_384), Some(16_384), "Ollama's own is smaller");
    assert_eq!(size(&ollama(4_096, 8_192, "", None).0, 16_384), Some(8_192), "the model's most");
    assert_eq!(size(&ollama(4_096, 131_072, "stop \"x\"\nnum_ctx                        65536", None).0, 16_384), Some(65_536), "the model's own setting");
    assert_eq!(size(&ollama(4_096, 131_072, "num_ctx 2048", None).0, 16_384), Some(16_384));
    assert_eq!(size(&ollama(32_768, 131_072, "", None).0, 16_384), Some(32_768), "Ollama's own setting");
    assert_eq!(size(&ollama(4_096, 131_072, "", Some(65_536)).0, 16_384), Some(65_536), "loaded with more");
}

/// Chosen in Settings, it's that size, up to the model's most: also when
/// Ollama has more set, and with nothing loaded only to look.
#[test]
fn a_chosen_room_is_what_its_asked_for() {
    let wish = |room| OllamaWish { room, ..Default::default() };
    let of = |most, room| {
        let (host, asked) = ollama(65_536, most, "num_ctx 65536", None);
        let r = find(&host, "m", 16_384, wish(room), &|| false, &|_| ());
        assert!(asked.lock().unwrap().iter().all(|(p, _)| p != "/api/chat"), "nothing loaded");
        (r.ask, r.tokens, r.more)
    };
    assert_eq!(of(131_072, OllamaRoom::Small), (Some(8_192), 8_192, true));
    assert_eq!(of(131_072, OllamaRoom::Medium), (Some(16_384), 16_384, true));
    assert_eq!(of(131_072, OllamaRoom::Large), (Some(32_768), 32_768, false));
    assert_eq!(of(16_384, OllamaRoom::Large), (Some(16_384), 16_384, false), "no more than the model reads");
    // The real rules and tools leave room for a note in the smallest.
    assert_eq!(OllamaRoom::Small.tokens(), Some(TIGHT));
    let cloud = stand_in(|_, _| json!({ "remote_host": "https://ollama.com" })).0;
    assert_eq!(find(&cloud, "m", 16_384, wish(OllamaRoom::Small), &|| false, &|_| ()).ask, None, "Ollama's cloud sets its own");
    let gb = |n: u64| n << 30;
    assert_eq!([gb(8), gb(16), gb(24), gb(32), 0].map(|m| heavy(OllamaRoom::Large, m)), [true, true, true, false, false]);
    assert_eq!([gb(8), gb(16)].map(|m| heavy(OllamaRoom::Medium, m)), [true, false]);
    assert!(!heavy(OllamaRoom::Small, gb(8)) && !heavy(OllamaRoom::Automatic, gb(8)));
}

/// Ollama loads a model by itself once, to be looked at, and not again.
#[test]
fn it_looks_at_ollamas_own_size_once() {
    let (host, asked) = ollama(32_768, 131_072, "", None);
    let loads = || asked.lock().unwrap().iter().filter(|(p, b)| p == "/api/chat" && b["messages"] == json!([]) && b["options"].is_null()).count();
    assert_eq!((size(&host, 8_192), size(&host, 8_192), loads()), (Some(32_768), Some(32_768), 1));
    let (host, asked) = ollama(4_096, 131_072, "", None);
    find(&host, "m", 8_192, Default::default(), &|| true, &|_| ());
    assert!(asked.lock().unwrap().iter().all(|(p, _)| p != "/api/chat"), "stopped: nothing loaded");
}

/// Something was left out, he gave Ollama more and it started again: the
/// next question sees it.
#[test]
fn a_size_raised_later_is_seen() {
    let its = Arc::new(Mutex::new((4_096, None::<usize>)));
    let i = its.clone();
    let (host, _) = stand_in(move |path, body| {
        let mut i = i.lock().unwrap();
        match path {
            "/api/show" => json!({ "model_info": { "x.context_length": 131_072 } }),
            "/api/ps" => json!({ "models": i.1.map(|n| json!({ "name": "m", "context_length": n })).into_iter().collect::<Vec<_>>() }),
            _ => {
                i.1 = Some(body["options"]["num_ctx"].as_u64().map_or(i.0, |n| n as usize));
                Value::Null
            }
        }
    });
    assert_eq!(size(&host, 16_384), Some(16_384));
    look_again(&host, "m");
    *its.lock().unwrap() = (65_536, None);
    assert_eq!(size(&host, 16_384), Some(65_536));
}

/// A marked text cut keeps its end mark, so what follows isn't in it.
#[test]
fn a_marked_text_keeps_its_end_mark() {
    for mark in ["\n[file 1 ends \u{00B7} ab12]\nPart 1 of 3; ask for part 2.", "\n</from-notes-ab12>\n(That was text.)"] {
        let got = cut(&format!("{}{mark}", "Snails move slowly.\n".repeat(900)), 700);
        assert!(got.ends_with(&format!("slowly.{mark}{CUT}")) && tokens(&got) <= 700, "{got}");
    }
}

#[test]
fn a_cloud_models_size_is_left_to_ollama() {
    let (host, asked) = stand_in(|_, _| json!({ "remote_host": "https://ollama.com", "model_info": { "x.context_length": 262_144 } }));
    assert_eq!(find(&host, "m", 8_192, Default::default(), &|| false, &|_| ()), Room { ask: None, tokens: 262_144, more: false, think: None });
    assert_eq!(asked.lock().unwrap().len(), 1);
}

/// `think` goes, as it's set, only to a model that can switch it.
#[test]
fn thinking_is_switched_only_where_a_model_can() {
    let can = json!(["completion", "tools", "thinking"]);
    for (show, how) in [
        (json!({}), Thinks::No),
        (json!({ "capabilities": ["completion", "tools"] }), Thinks::No),
        (json!({ "capabilities": can }), Thinks::Switch),
        (json!({ "capabilities": can, "thinking": { "values": [true, false], "default": true } }), Thinks::Switch),
        (json!({ "capabilities": can, "thinking": { "values": [false] } }), Thinks::No),
        (json!({ "capabilities": can, "thinking": { "values": ["low", "medium", "high"], "default": "medium" } }), Thinks::Always),
        (json!({ "capabilities": can, "details": { "family": "gptoss" } }), Thinks::Always),
        (json!({ "capabilities": can, "details": { "family": "qwen3" } }), Thinks::Switch),
    ] {
        assert_eq!(thinks(&show), how, "{show}");
        let say = show.clone();
        let (host, _) = stand_in(move |path, _| if path == "/api/show" { say.clone() } else { json!({ "models": [{ "name": "m", "context_length": 4_096 }] }) });
        let sent = |think| find(&host, "m", 8_192, OllamaWish { think, ..Default::default() }, &|| false, &|_| ()).think;
        // Never sent to a model that would refuse it.
        for wanted in [false, true] {
            assert_eq!(sent(wanted), (how == Thinks::Switch).then_some(wanted), "{show}");
        }
        assert_eq!(about(&host, "m").map(|k| k.thinks), Some(how));
    }
}

const RULES: &str = "Rules: be brief.\n\n";

fn system(note: &str) -> Value {
    json!({ "role": "system", "content": format!("{RULES}{NOTE}\n{note}") })
}

fn said(role: &str, t: &str) -> Value {
    json!({ "role": role, "content": t })
}

fn all(sent: &[Value]) -> usize {
    sent.iter().map(cost).sum()
}

#[test]
fn what_fits_goes_as_it_is() {
    let h = [system("Snails."), said("user", "one"), said("assistant", "two"), said("user", "What is this?")];
    assert_eq!(fit(&h, &[], 1_000), Ok((h.to_vec(), Left::default())));
}

/// What it thought for earlier answers isn't sent or counted again; what it
/// thinks in this turn, between its calls, is.
#[test]
fn old_thoughts_dont_go_again() {
    let thought = |t: &str, long: &str| json!({ "role": "assistant", "content": t, "thinking": long });
    let old = "I wonder. ".repeat(2_000);
    let h = [system("x"), said("user", "One"), thought("1", &old), said("user", "Two"), thought("", "Look."), said("tool", "Snails.")];
    let (sent, left) = fit(&h, &[], 4_096).unwrap();
    assert_eq!(left, Left::default(), "nothing had to go for them");
    assert_eq!(sent.len(), h.len());
    assert_eq!(sent[2], said("assistant", "1"));
    assert_eq!(sent[3..], h[3..]);
}

#[test]
fn a_long_note_loses_its_end_never_the_rules_or_the_question() {
    let note = format!("FIRST\n{}LAST", "Snails move slowly over wet leaves.\n".repeat(900));
    let h = [system(&note), said("user", "What is this?")];
    let (sent, left) = fit(&h, &[], 4_096).unwrap();
    let s = text(&sent[0]);
    assert!(s.starts_with(RULES) && s.contains("FIRST") && !s.contains("LAST"));
    assert!(s.ends_with(&format!("leaves.{CUT}")), "at a line's end, and said: {}", &s[s.len() - 200..]);
    assert_eq!(sent[1], h[1]);
    assert_eq!(left, Left { note: true, ..Default::default() });
    assert!(all(&sent) <= 3_700, "with room for the answer: {}", all(&sent));
    assert!(all(&sent) > 3_000, "and no more left out than needed: {}", all(&sent));
}

#[test]
fn the_chats_oldest_turns_go_first() {
    let long = "words of an answer ".repeat(150);
    let mut h = vec![system("A short note.")];
    for n in 0..6 {
        h.extend([said("user", &format!("question {n}")), said("assistant", &long)]);
    }
    h.push(said("user", "And now?"));
    let (sent, left) = fit(&h, &[], 4_096).unwrap();
    assert_eq!(left, Left { turns: true, ..Default::default() });
    assert_eq!((sent.last(), sent[1]["role"].as_str()), (h.last(), Some("user")), "whole turns only");
    assert_eq!(text(&sent[0]), format!("{RULES}{EARLIER}{NOTE}\nA short note."), "the AI is told");
    assert_eq!(sent[1..], h[h.len() - (sent.len() - 1)..], "the newest are kept");
    assert!(sent.len() > 2 && all(&sent) <= 4_096);
}

#[test]
fn the_longest_text_is_cut_and_a_short_one_isnt() {
    let h = [system("A short note."), said("user", "Look it up"), said("tool", &"a long page of it ".repeat(2_000)), said("tool", "a short one")];
    let (sent, left) = fit(&h, &[], 4_096).unwrap();
    assert_eq!(left, Left { looked_up: true, ..Default::default() });
    assert!(text(&sent[2]).ends_with(CUT));
    assert_eq!((&sent[0], &sent[3]), (&h[0], &h[3]));
    assert!(all(&sent) <= 4_096);
}

#[test]
fn a_question_too_long_by_itself_isnt_cut() {
    assert!(fit(&[system("x"), said("user", &"why ".repeat(5_000))], &[], 4_096).is_err_and(|room| room > 3_000 && room < 3_584));
}

/// The rules and every tool leave more than a third of the smallest size.
#[test]
fn the_real_tools_leave_room_for_a_note() {
    let tools = crate::ollama::ollama_tools();
    let h = [json!({ "role": "system", "content": crate::app::compose_local_prompt(None) }), said("user", "")];
    let fixed = tools.iter().map(|t| ours(&t.to_string())).sum::<usize>() + ours(text(&h[0]));
    assert!(fixed < TIGHT * 6 / 10, "{fixed} of {TIGHT}");
    assert!(crate::app::compose_local_prompt(None).contains(NOTE));
    assert!(fit(&h, &tools, TIGHT).is_ok());
}

#[test]
fn counted_on_the_safe_side() {
    // One made-up note counted by Ollama (qwen3 8B, 2026-12-30): 28,670
    // characters came to about 6,100 tokens.
    assert!(tokens(&"Snails move slowly over wet leaves. ".repeat(796)) > 6_100);
    assert_eq!(tokens("14000"), 5);
    assert!(tokens("蜗牛很慢") >= 4 && tokens("Мы") >= 2 && tokens("🐌") >= 2);
    let s = "蜗牛🐌".repeat(3_000);
    assert!(cut(&s, 500).ends_with(CUT), "cut between letters, never inside one");
}

fn turn(room: usize, history: &mut Vec<Value>, ask: &str, answers: Vec<Value>) -> (Vec<Value>, Vec<OllamaEvent>, Vec<String>) {
    let mut answers = answers.into_iter();
    let (host, asked) = stand_in(move |_, _| {
        let mut a = answers.next().unwrap_or_else(|| json!({}));
        a["done"] = json!(true);
        a
    });
    let (tx, rx) = async_channel::unbounded();
    let ran = std::cell::RefCell::new(Vec::new());
    run_turn_with(ask, &host, "m", Room { ask: Some(room), tokens: room, more: true, think: None }, history, &tx, &|n, _| {
        ran.borrow_mut().push(n.to_string());
        Ok("done".into())
    });
    let asked = asked.lock().unwrap().iter().map(|(_, b)| b.clone()).collect();
    (asked, std::iter::from_fn(|| rx.try_recv().ok()).collect(), ran.into_inner())
}

fn reply(t: &str, read: usize) -> Value {
    json!({ "message": { "role": "assistant", "content": t }, "prompt_eval_count": read })
}

fn shown(events: &[OllamaEvent]) -> String {
    events.iter().filter_map(|e| if let OllamaEvent::AssistantText(t) = e { Some(t.as_str()) } else { None }).collect()
}

fn noted(events: &[OllamaEvent]) -> String {
    events.iter().filter_map(|e| if let OllamaEvent::Note(t) = e { Some(t.as_str()) } else { None }).collect()
}

/// A long note: the size is asked for, the person reads that its end was
/// left out, the AI can't write the whole note from its part, and the
/// chat's own history stays whole.
#[test]
fn a_turn_with_a_long_note_says_what_was_left_out() {
    let note = "Snails move slowly over wet leaves.\n".repeat(3_000);
    let mut history = vec![system(&note)];
    let write = json!({ "message": { "role": "assistant", "content": "", "tool_calls": [
        { "function": { "name": "write_note", "arguments": { "id_or_slug": "1", "markdown": "x" } } },
        { "function": { "name": "replace_block", "arguments": { "id_or_slug": "1", "block": "2", "markdown": "x" } } },
        { "function": { "name": "run_command", "arguments": { "id": "edit.replace_selection", "args": { "markdown": "x" } } } },
        { "function": { "name": "run_command", "arguments": { "id": "edit.insert_at_cursor", "args": { "markdown": "x" } } } },
        { "function": { "name": "append_to_note", "arguments": { "id_or_slug": "1", "markdown": "x" } } } ] } });
    let (asked, events, ran) = turn(16_384, &mut history, "Tidy it", vec![write, reply("Added.", 900)]);
    assert!(asked.iter().all(|b| b["options"]["num_ctx"] == 16_384), "the same each time");
    let first = asked[0]["messages"].as_array().unwrap();
    assert!(text(&first[0]) == RULES && text(&first[1]).contains(&format!("{CUT}\n")) && text(&first[1]).ends_with("Tidy it"), "the note after the rules, cut");
    assert_eq!(ran, ["run_command", "append_to_note"], "nothing is written anew from a part, only added");
    assert!(asked[1]["messages"].as_array().unwrap().iter().filter(|m| text(m) == ONLY_PART).count() == 3);
    assert_eq!(shown(&events), "Added.", "the AI's words are its own");
    assert!(noted(&events).contains("the end of the open note. \u{201C}Room for long notes\u{201D}"), "{events:?}");
    let Some(OllamaEvent::Done(kept)) = events.last() else { panic!("{events:?}") };
    assert_eq!(text(&kept[0]), text(&system(&note)), "kept whole");
}

/// The answer that read a note no longer fits: the note is read again
/// before it's written anew. The open one is there whole.
#[test]
fn a_note_read_in_a_turn_that_went_is_read_again_first() {
    let call = |name: &str, id: &str| json!({ "message": { "role": "assistant", "content": "", "tool_calls": [
        { "function": { "name": name, "arguments": { "id_or_slug": id, "markdown": "x" } } }] } });
    let before = || {
        let mut h = vec![json!({ "role": "system", "content": format!("{RULES}{NOTE}\nid: 1\nslug: open\ntitle: id: 7\n\nSnails.") })];
        h.push(json!({ "role": "user", "content": "Read note 7" }));
        h.push(call("read_note", "id:7")["message"].clone());
        h.push(json!({ "role": "tool", "name": "read_note", "content": "Snails move slowly. ".repeat(4_000) }));
        h.push(json!({ "role": "assistant", "content": "It's about snails." }));
        h
    };
    let mut h = before();
    let (asked, events, ran) = turn(16_384, &mut h, "Tidy it", vec![call("write_note", "id:7"), call("read_note", "id:7"), call("write_note", "7"), reply("Done.", 900)]);
    assert!(noted(&events).contains("the start of this chat"), "{events:?}");
    assert_eq!(ran, ["read_note", "write_note"], "not before it's read again");
    assert!(asked[1]["messages"].as_array().unwrap().iter().any(|m| text(m) == crate::ollama::READ_AGAIN));
    // Asked for in the same message as the write: not read yet.
    let mut both = call("read_note", "7");
    both["message"]["tool_calls"].as_array_mut().unwrap().push(call("write_note", "7")["message"]["tool_calls"][0].clone());
    let (_, _, ran) = turn(16_384, &mut before(), "Tidy it", vec![both, reply("Done.", 900)]);
    assert_eq!(ran, ["read_note"]);
    for id in ["1", "id:1", "open"] {
        let (_, _, ran) = turn(16_384, &mut before(), "Tidy this note", vec![call("write_note", id), reply("Done.", 900)]);
        assert_eq!(ran, ["write_note"], "the open note: {id}");
    }
}

/// An answer that ends in an error says it too: what it did before, it did
/// from a part.
#[test]
fn an_error_after_a_cut_still_says_what_was_left_out() {
    let add = json!({ "message": { "role": "assistant", "content": "", "tool_calls": [
        { "function": { "name": "append_to_note", "arguments": { "id_or_slug": "1", "markdown": "why ".repeat(20_000) } } }] } });
    let (_, events, ran) = turn(16_384, &mut vec![system(&"Snails move slowly.\n".repeat(5_000))], "Add to it", vec![add]);
    assert_eq!(ran, ["append_to_note"]);
    assert!(events.iter().any(|e| matches!(e, OllamaEvent::Error(e) if e == NO_ROOM_LEFT)), "{events:?}");
    assert!(noted(&events).contains("the end of the open note"), "{events:?}");
    assert!(matches!(events.last(), Some(OllamaEvent::Done(_))));
}

/// Ollama is off: that's what it says, nothing about the length.
#[test]
fn a_long_note_never_read_says_only_the_error() {
    let (tx, rx) = async_channel::unbounded();
    let host = format!("http://127.0.0.1:{}", crate::test_ports::refused_port());
    let mut history = vec![system(&"Snails move slowly.\n".repeat(5_000))];
    run_turn_with("What is this?", &host, "m", Room { ask: Some(16_384), tokens: 16_384, more: true, think: None }, &mut history, &tx, &|_, _| Ok(String::new()));
    let events: Vec<OllamaEvent> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
    assert_eq!((events.len(), noted(&events)), (3, String::new()), "{events:?}");
    assert!(matches!(events.last(), Some(OllamaEvent::Done(_))));
}

#[test]
fn a_turn_that_fits_says_nothing() {
    let (_, events, _) = turn(16_384, &mut vec![system("Snails.")], "What is this?", vec![reply("Snails.", 900)]);
    assert_eq!((shown(&events), noted(&events)), ("Snails.".into(), String::new()));
    let (_, events, _) = turn(16_384, &mut vec![system("Snails.")], "What is this?", vec![reply("Snails.", 16_384)]);
    assert!(noted(&events).contains("perhaps the start"), "Ollama read only its size");
}

#[test]
fn a_message_too_long_isnt_sent_and_says_so() {
    let mut history = vec![system("Snails.")];
    let (asked, events, _) = turn(8_192, &mut history, &"why ".repeat(9_000), Vec::new());
    assert!(asked.is_empty(), "nothing sent");
    assert!(matches!(&events[0], OllamaEvent::Error(e) if e.contains("too long for m, which has room for about")), "{events:?}");
    assert!(matches!(&events[1], OllamaEvent::Done(h) if h.len() == 1), "not in the chat's history either");
    // A model our own rules fill already: it isn't his message's fault.
    let (asked, events, _) = turn(2_048, &mut history, "What is this?", Vec::new());
    assert!(asked.is_empty() && matches!(&events[0], OllamaEvent::Error(e) if *e == too_small("m")), "{events:?}");
}

/// Its own calls fill the room in the middle of an answer: it stops, and
/// what was done stays in the history.
#[test]
fn an_answer_with_no_room_left_stops_and_says_so() {
    let big = json!({ "message": { "role": "assistant", "content": "", "tool_calls": [{ "function": { "name": "append_to_note", "arguments": { "id_or_slug": "1", "markdown": "why ".repeat(20_000) } } }] } });
    let (asked, events, ran) = turn(16_384, &mut vec![system("Snails.")], "Write a lot", vec![big]);
    assert_eq!((asked.len(), ran.len()), (1, 1));
    assert!(events.iter().any(|e| matches!(e, OllamaEvent::Error(e) if e == NO_ROOM_LEFT)), "{events:?}");
    assert!(matches!(events.last(), Some(OllamaEvent::Done(h)) if h.len() == 4));
}

/// The model is loaded with the size asked for before the question goes,
/// and only then: the panel can say what takes so long.
#[test]
fn it_loads_first_and_says_so_only_when_it_isnt_there() {
    let run = |loaded: Option<usize>| {
        let (host, asked) = ollama(4_096, 131_072, "", loaded);
        let told = std::cell::RefCell::new(Vec::new());
        ready(&host, "m", Room { ask: Some(16_384), tokens: 16_384, more: true, think: None }, &|| false, &|p| told.borrow_mut().push(p));
        let loads: Vec<Value> = asked.lock().unwrap().iter().filter(|(p, _)| p == "/api/chat").map(|(_, b)| b["options"]["num_ctx"].clone()).collect();
        (told.into_inner(), loads)
    };
    assert_eq!(run(None), (vec![Phase::Loading], vec![json!(16_384)]));
    assert_eq!(run(Some(4_096)), (vec![Phase::Loading], vec![json!(16_384)]), "there with less");
    assert_eq!(run(Some(16_384)), (vec![], vec![]));
    assert_eq!(run(Some(0)), (vec![], vec![]), "an Ollama that doesn't say");
}
