//! What a run is asked never goes on its command line, where every account
//! on the Mac can read it (`ps`): it comes on stdin, whole and unchanged,
//! and a `claude` that doesn't read it holds nothing up. A stand-in for
//! Claude Code writes down what it was given; made-up words only.

use crate::chat::{ChildHandle, Prompts, RunEvent};
use crate::web_pages::Web;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const WORD: &str = "SYNCTESTPRIVATEWORD";
const ANSWER: &str = r#"{"type":"result","subtype":"success","is_error":false,"result":"Made up","session_id":"s1"}"#;

/// A stand-in that runs `script`, in a folder of its own ($d in it).
fn stand_in(name: &str, script: &str) -> (PathBuf, PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("lsk-prompt-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let fake = dir.join("claude");
    std::fs::write(&fake, format!("#!/bin/sh\nd='{}'\n{script}\n", dir.display())).unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    (dir, fake)
}

/// Writes down its arguments, its environment and its stdin, and answers.
fn recorder(name: &str) -> (PathBuf, PathBuf) {
    stand_in(name, &format!("printf '%s\\n' \"$@\" > \"$d/args\"\nenv > \"$d/env\"\ncat > \"$d/stdin\"\necho '{ANSWER}'"))
}

fn typed(fake: PathBuf, dir: &Path, prompt: &str, handle: &ChildHandle) -> Vec<RunEvent> {
    let prompts = Prompts { fresh: prompt.into(), turn: Some(1) };
    let rx = crate::chat::run_claude(move || Some(fake), dir.to_path_buf(), prompts, handle.clone(), Web::Off, Default::default());
    std::iter::from_fn(|| rx.recv_blocking().ok()).collect()
}

fn hidden_and_whole(dir: &Path, prompt: &str, what: &str) {
    let read = |f: &str| std::fs::read(dir.join(f)).unwrap_or_else(|e| panic!("{what}: the stand-in didn't run: {f}: {e}"));
    for f in ["args", "env"] {
        assert!(!String::from_utf8_lossy(&read(f)).contains(WORD), "{what}: the prompt is in its {f}");
    }
    assert!(read("stdin") == prompt.as_bytes(), "{what}: not the same prompt: {} bytes of {}", read("stdin").len(), prompt.len());
}

/// Words that a shell, an option parser or a line reader could trip over.
fn prompts() -> Vec<(&'static str, String)> {
    vec![
        ("plain", format!("{WORD} hello")),
        ("dash", format!("--model {WORD}")),
        ("one dash", format!("-{WORD}")),
        ("lines", format!("\n\n{WORD}\r\none\n\ttwo\n\n")),
        ("special", format!("{WORD} 'a' \"b\" `c` $HOME $(id) \\n * ; | & < > @/etc/hosts /help ü 漢字 🐌 e\u{301} \u{200B}")),
        // Far over what a command line can hold (1 MB), as a long note is.
        ("long", format!("{WORD} {}", "Sch\u{F6}ne lange Notiz.\n".repeat(200_000))),
    ]
}

#[test]
fn a_typed_turns_prompt_is_only_on_stdin() {
    let _data = crate::persistence::TestDir::new("prompt-typed");
    for (what, prompt) in prompts() {
        let (dir, fake) = recorder("typed");
        let events = typed(fake, &dir, &prompt, &ChildHandle::default());
        hidden_and_whole(&dir, &prompt, what);
        assert!(events.iter().any(|e| matches!(e, RunEvent::Claude(crate::agent_panel::ClaudeEvent::Result { .. }))), "{what}: answered");
        assert!(!events.iter().any(|e| matches!(e, RunEvent::Err(_))), "{what}: no error");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// With a model and an effort chosen, both go on the command line and the
/// question still doesn't: neither takes the other's place.
#[test]
fn a_chosen_model_goes_beside_a_prompt_on_stdin() {
    let _data = crate::persistence::TestDir::new("prompt-model");
    for (what, prompt) in prompts() {
        let (dir, fake) = recorder("model");
        let prompts = Prompts { fresh: prompt.clone(), turn: Some(1) };
        let choice = crate::claude_model::Choice { model: "haiku".into(), effort: "low".into() };
        let rx = crate::chat::run_claude(move || Some(fake), dir.clone(), prompts, ChildHandle::default(), Web::Off, choice);
        let events: Vec<RunEvent> = std::iter::from_fn(|| rx.recv_blocking().ok()).collect();
        hidden_and_whole(&dir, &prompt, what);
        let args = std::fs::read_to_string(dir.join("args")).unwrap();
        let args: Vec<&str> = args.lines().collect();
        for (flag, value) in [("--model", "haiku"), ("--effort", "low")] {
            let at = args.iter().position(|a| *a == flag).unwrap_or_else(|| panic!("{what}: no {flag} in {args:?}"));
            assert_eq!(args.get(at + 1), Some(&value), "{what}");
        }
        assert!(!events.iter().any(|e| matches!(e, RunEvent::Err(_))), "{what}: no error");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn a_chats_naming_is_only_on_stdin() {
    for (what, prompt) in prompts() {
        let (dir, fake) = recorder("name");
        let name = crate::chat_name::run(crate::chat_name::command(&fake, &dir), &prompt, Duration::from_secs(20), &ChildHandle::default());
        hidden_and_whole(&dir, &prompt, what);
        assert_eq!(name.as_deref(), Some("Made up"), "{what}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Not signed in, say: it quits with its words and reads nothing. They're
/// shown, soon, however long the prompt.
#[test]
fn one_that_quits_without_reading_says_why() {
    let _data = crate::persistence::TestDir::new("prompt-quits");
    let (dir, fake) = stand_in("quits", "echo 'SYNC TEST not signed in' >&2\nexit 1");
    let long = WORD.repeat(200_000);
    let t = Instant::now();
    let events = typed(fake.clone(), &dir, &long, &ChildHandle::default());
    assert!(events.iter().any(|e| matches!(e, RunEvent::Err(t) if t.contains("SYNC TEST not signed in"))), "its words are shown");
    assert_eq!(crate::chat_name::run(crate::chat_name::command(&fake, &dir), &long, Duration::from_secs(20), &ChildHandle::default()), None);
    assert!(t.elapsed() < Duration::from_secs(10), "took {:?}", t.elapsed());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Stopped while it still hasn't read a long prompt: the run ends, and so
/// does the thread that was giving it.
#[test]
fn stop_ends_one_that_never_reads() {
    let _data = crate::persistence::TestDir::new("prompt-stop");
    let long = WORD.repeat(200_000);
    let (dir, fake) = stand_in("stop", "echo up > \"$d/up\"\nexec sleep 60");
    let handle = ChildHandle::default();
    let (stop, up) = (handle.clone(), dir.join("up"));
    let stopper = std::thread::spawn(move || {
        let t = Instant::now();
        while !up.exists() && t.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(20));
        }
        stop.kill();
        up.exists()
    });
    let t = Instant::now();
    typed(fake, &dir, &long, &handle);
    assert!(stopper.join().unwrap(), "it had started");
    assert!(t.elapsed() < Duration::from_secs(30), "took {:?}", t.elapsed());
    // The thread itself.
    let mut child = std::process::Command::new("/bin/sleep").arg("60").stdin(std::process::Stdio::piped()).spawn().unwrap();
    let giving = super::hand_over(&mut child, &long);
    std::thread::sleep(Duration::from_millis(200));
    assert!(!giving.is_finished(), "too long for the pipe: it waits");
    child.kill().unwrap();
    child.wait().unwrap();
    let t = Instant::now();
    while !giving.is_finished() && t.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(giving.is_finished(), "it goes with the child");
    let _ = std::fs::remove_dir_all(&dir);
}
