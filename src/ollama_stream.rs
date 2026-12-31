//! One request to Ollama whose answer is read as it's written, line by
//! line, so that Stop works at any moment, also while Ollama loads the
//! model or reads a long note and sends nothing.
//!
//! On this Mac it goes over the socket another AI's answers come over
//! (`local_ai::stream::post_lines`): Stop closes it, and Ollama stops too.
//! At another computer (its address may be https) `ureq` sends it from a
//! thread of its own: the turn ends at once, and the connection closes
//! when Ollama next sends something.

use crate::local_ai::stream::{Limits, POLL, Went, lines_of, post_lines};
use crate::ollama::{CUT_OFF, describe_error, not_running, said_words, unreached, unreadable};
use learning_skills_requests::Fetch as _;
use serde_json::Value;
use std::io::{self, Read};
use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};
use std::time::Duration;

/// How a request ended other than well.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Ended {
    Stopped,
    /// What to say, and the raw error for Copy Details.
    Error(String, Option<String>),
}

/// Nothing came for `Limits`' time (`NOTHING`).
pub(crate) const SILENT: &str = "Ollama sent nothing for 15 minutes, so the answer was stopped. It may be stuck: quit Ollama and open it again, or choose a smaller model in Settings \u{2192} AI.";

/// POST `body` to `/api/chat`, each line of the answer to `each`.
pub(crate) fn post(host: &str, model: &str, body: &Value, stopped: &dyn Fn() -> bool, limits: Limits, each: &mut dyn FnMut(&Value)) -> Result<(), Ended> {
    match crate::local_ai::check_address(host) {
        Ok(base) if base == host.trim_end_matches('/') => {
            let bytes = serde_json::to_vec(body).unwrap_or_default();
            read(host, model, each, |line| post_lines(&base, "/api/chat", &bytes, stopped, limits, line))
        }
        _ => elsewhere(host, model, body, stopped, limits, each),
    }
}

/// `go`, with what it hands on read as JSON, and how it ended in words.
fn read(host: &str, model: &str, each: &mut dyn FnMut(&Value), go: impl FnOnce(&mut dyn FnMut(&str) -> Result<(), String>) -> Result<(), Went>) -> Result<(), Ended> {
    let mut said = None;
    let mut began = false;
    let got = go(&mut |line: &str| {
        if line.trim().is_empty() {
            return Ok(());
        }
        let v: Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
        // It failed in the middle.
        if let Some(e) = v["error"].as_str() {
            said = Some(e.to_string());
            return Err(String::new());
        }
        began = true;
        each(&v);
        Ok(())
    });
    if let Some(said) = said {
        return Err(Ended::Error(said_words(model, None, &said), None));
    }
    got.map_err(|w| match w {
        Went::Stopped => Ended::Stopped,
        Went::NotThere => Ended::Error(not_running(host), None),
        Went::NoFirstWord | Went::Silent => Ended::Error(SILENT.into(), None),
        Went::Redirect => Ended::Error(said_words(model, Some(302), ""), None),
        Went::Status(code, body) => {
            let said = serde_json::from_str::<Value>(&body).ok().and_then(|v| v["error"].as_str().map(str::to_string)).unwrap_or_default();
            Ended::Error(said_words(model, Some(code), &said), None)
        }
        Went::Broken(raw) if began => Ended::Error(CUT_OFF.into(), Some(raw)),
        Went::Broken(raw) => Ended::Error(unreached(host), Some(raw)),
        Went::Each(raw) => {
            let (shown, raw) = unreadable(&raw);
            Ended::Error(shown, Some(raw))
        }
    })
}

/// What the sending thread hands on.
enum Piece {
    Bytes(Vec<u8>),
    Refused(Box<ureq::Error>),
    Broke(String),
}

/// The pieces as a reader whose reads wait at most `POLL`.
struct Pieces<'a> {
    rx: Receiver<Piece>,
    now: io::Cursor<Vec<u8>>,
    refused: &'a mut Option<Box<ureq::Error>>,
}

impl Read for Pieces<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            let n = self.now.read(buf)?;
            if n > 0 || buf.is_empty() {
                return Ok(n);
            }
            match self.rx.recv_timeout(POLL) {
                Ok(Piece::Bytes(b)) => self.now = io::Cursor::new(b),
                Ok(Piece::Refused(e)) => {
                    *self.refused = Some(e);
                    return Err(io::Error::other("refused"));
                }
                Ok(Piece::Broke(e)) => return Err(io::Error::new(io::ErrorKind::InvalidData, e)),
                Err(RecvTimeoutError::Timeout) => return Err(io::ErrorKind::TimedOut.into()),
                Err(RecvTimeoutError::Disconnected) => return Ok(0),
            }
        }
    }
}

/// `post`, to an Ollama that isn't at a plain address on this Mac.
fn elsewhere(host: &str, model: &str, body: &Value, stopped: &dyn Fn() -> bool, limits: Limits, each: &mut dyn FnMut(&Value)) -> Result<(), Ended> {
    let (tx, rx) = sync_channel(16);
    let (url, body) = (format!("{host}/api/chat"), body.clone());
    std::thread::spawn(move || {
        // Reads end a little after the turn has given up on them.
        let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(30)).timeout_read(limits.first_word + 4 * POLL).build();
        let mut r = match agent.post(&url).fetch_json(body) {
            Ok(r) => r.into_reader(),
            Err(e) => {
                let _ = tx.send(Piece::Refused(Box::new(e)));
                return;
            }
        };
        let mut buf = vec![0; 16 * 1024];
        loop {
            let piece = match r.read(&mut buf) {
                Ok(0) => return,
                Ok(n) => Piece::Bytes(buf[..n].to_vec()),
                Err(e) => Piece::Broke(e.to_string()),
            };
            // Nobody listens any more: the connection goes with `r`.
            if matches!(piece, Piece::Broke(_)) | tx.send(piece).is_err() {
                return;
            }
        }
    });
    let mut refused = None;
    let got = read(host, model, each, |line| lines_of(Pieces { rx, now: Default::default(), refused: &mut refused }, stopped, limits, line));
    match refused {
        Some(e) => {
            let (shown, raw) = describe_error(host, model, *e);
            Err(Ended::Error(shown, raw))
        }
        None => got,
    }
}

#[cfg(test)]
#[path = "ollama_stream_tests.rs"]
mod tests;
