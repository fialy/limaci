//! Recording sound on this device (the phone). The app records into a
//! file the engine names, in `recording/` beside `assets/`; the note has
//! an empty recording block meanwhile, as on the Mac. When it ends, the
//! finished `.m4a` moves to `audio/` and the block names it.
//!
//! What runs is written down here (`KEY`, this device's own, never
//! synced), so a recording the app didn't end goes into its note at the
//! next launch, and one whose note was deleted goes in if the note comes
//! back. No sound is ever deleted.

use crate::{Engine, EngineError, State, blocks, caps, capped};
use learning_skills_core::block::random_block_id;
use learning_skills_core::editor::end_recording;
use learning_skills_core::{Block, BlockId, BlockKind, clean_clip_name};
use learning_skills_store::{assets, audio, read_meta_in, write_meta_in};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// The recordings made here that aren't in their notes yet (JSON).
const KEY: &str = "recordings.here";

/// A recording made here that isn't in its note yet.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordingHere {
    pub uid: String,
    pub block_id: u64,
    /// The sound as it's recorded (`.aac`: what's there can be played
    /// however it ended).
    pub capture: String,
    /// Where the app puts the finished recording (`.m4a`).
    pub finished: String,
    /// It couldn't be read: its block says so, with Remove.
    pub interrupted: bool,
}

/// Where a recording's block is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordingPlace {
    InNote,
    /// The note is there; its block was deleted.
    BlockGone,
    NoteGone,
}

/// One line of `KEY`. `done`: its file is in `audio/`, with the name and
/// length its block gets once it's back.
#[derive(Clone)]
struct Entry {
    uid: String,
    block: u64,
    /// The file's name without its extension: a UUID.
    file: String,
    interrupted: bool,
    done: Option<(String, f32)>,
}

impl Entry {
    fn read(v: &Value) -> Option<Entry> {
        let file = v["file"].as_str()?;
        // Only a name made here (a UUID): it becomes a path.
        if file.is_empty() || !file.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
            return None;
        }
        Some(Entry {
            uid: v["uid"].as_str()?.into(),
            // As text: JSON's numbers don't hold 63 bits everywhere.
            block: v["block"].as_str()?.parse().ok()?,
            file: file.into(),
            interrupted: v["interrupted"].as_bool().unwrap_or(false),
            done: v["name"].as_str().map(|n| (n.to_string(), v["seconds"].as_f64().unwrap_or(0.) as f32)),
        })
    }

    fn json(&self) -> Value {
        let mut v = json!({ "uid": self.uid, "block": self.block.to_string(), "file": self.file, "interrupted": self.interrupted });
        if let Some((name, seconds)) = &self.done {
            v["name"] = json!(name);
            v["seconds"] = json!(seconds);
        }
        v
    }

    /// Its bare name in `audio/`, as every device's block has it.
    fn src(&self) -> String {
        format!("{}.m4a", self.file)
    }
}

fn entries(conn: &Connection) -> Vec<Entry> {
    let list = read_meta_in(conn, KEY).and_then(|s| serde_json::from_str::<Vec<Value>>(&s).ok()).unwrap_or_default();
    list.iter().filter_map(Entry::read).collect()
}

/// The list, read whole: one that can't be is an error, never fewer.
fn entries_checked(conn: &Connection) -> Result<Vec<Entry>, EngineError> {
    let Some(list) = read_meta_in(conn, KEY) else { return Ok(Vec::new()) };
    let all: Option<Vec<Entry>> = serde_json::from_str::<Vec<Value>>(&list).ok().and_then(|l| l.iter().map(Entry::read).collect());
    all.ok_or_else(|| failed("can't read the list of recordings", "it's damaged"))
}

fn write_entries(conn: &Connection, all: &[Entry]) -> Result<(), EngineError> {
    Ok(write_meta_in(conn, KEY, &Value::from(all.iter().map(Entry::json).collect::<Vec<_>>()).to_string())?)
}

/// `block`'s line, changed by `f`, or taken out when it gives `None`.
fn change(conn: &Connection, block: u64, f: impl FnOnce(Entry) -> Option<Entry>) -> Result<(), EngineError> {
    let mut all = entries(conn);
    if let Some(i) = all.iter().position(|e| e.block == block) {
        let e = all.remove(i);
        if let Some(e) = f(e) {
            all.insert(i, e);
        }
    }
    write_entries(conn, &all)
}

fn entry(conn: &Connection, block: u64) -> Result<Entry, EngineError> {
    entries(conn).into_iter().find(|e| e.block == block).ok_or(EngineError::NotFound)
}

fn failed(what: &str, e: impl std::fmt::Display) -> EngineError {
    EngineError::Other { message: format!("{what}: {e}") }
}

/// Block `id` among `list` and what's in them.
fn find(list: &[Block], id: u64) -> Option<&Block> {
    list.iter().find_map(|b| if b.id.0 == id { Some(b) } else { find(&b.children, id) })
}

/// `end_recording`, in the blocks inside blocks too (a sync may have
/// moved it).
fn end_in(list: &mut [Block], id: u64, kind: &BlockKind, name: &str) -> bool {
    end_recording(list, BlockId(id), kind, name) || list.iter_mut().any(|b| end_in(&mut b.children, id, kind, name))
}

impl State {
    fn recording_dir(&self) -> PathBuf {
        self.assets.parent().unwrap_or(Path::new(".")).join("recording")
    }

    fn place(&self, e: &Entry) -> RecordingPlace {
        match self.id(&e.uid).ok().and_then(|id| self.lib.get(id)) {
            None => RecordingPlace::NoteGone,
            Some(d) => match find(&d.blocks, e.block).map(|b| &b.kind) {
                Some(BlockKind::Audio { src, .. }) if src.is_empty() || *src == e.src() => RecordingPlace::InNote,
                // Gone, or an empty line now: the Mac shows a recording
                // that isn't its own as interrupted, with Remove, which
                // keeps the block's id.
                _ => RecordingPlace::BlockGone,
            },
        }
    }

    /// The recordings that aren't in their notes: how many whose block is
    /// there (running, cut off, or ended and not put in), and how many
    /// whose note or block is gone while their sound is only here. An
    /// ended one of those is in `audio/`, and goes to the Mac as any other.
    pub(crate) fn recordings_out(&self) -> Result<(u32, u32), EngineError> {
        let dir = self.recording_dir();
        // One that can't be looked at counts.
        let has_sound = |ext: &str, e: &Entry| match std::fs::metadata(dir.join(format!("{}.{ext}", e.file))) {
            Ok(m) => m.len() > 0,
            Err(x) => x.kind() != std::io::ErrorKind::NotFound,
        };
        let (mut waiting, mut without_note) = (0, 0);
        for e in entries_checked(&self.conn)? {
            if self.place(&e) == RecordingPlace::InNote {
                waiting += 1;
            } else if e.done.is_none() && (has_sound("aac", &e) || has_sound("m4a", &e)) {
                without_note += 1;
            }
        }
        Ok((waiting, without_note))
    }

    /// The finished recordings whose blocks are back (their note was
    /// restored, here or by a sync), put in. Also as the library opens.
    pub(crate) fn settle_recordings(&mut self) -> Result<(), EngineError> {
        for e in entries(&self.conn).into_iter().filter(|e| e.done.is_some()) {
            if self.place(&e) == RecordingPlace::InNote {
                self.put_in(&e)?;
            }
        }
        Ok(())
    }

    /// `e`'s block names its file (already in `audio/`), saved; then its
    /// line goes. Only for one `place` finds in its note: any other keeps
    /// its line, and goes in if its block comes back.
    fn put_in(&mut self, e: &Entry) -> Result<(), EngineError> {
        self.writable()?;
        let Some((name, seconds)) = &e.done else { return Ok(()) };
        let id = self.id(&e.uid)?;
        let kind = BlockKind::Audio { src: e.src(), duration_s: *seconds };
        let doc = self.lib.get_mut(id).ok_or(EngineError::NotFound)?;
        if end_in(&mut doc.blocks, e.block, &kind, name) {
            doc.modified_at = learning_skills_store::now();
            self.lib.mark_dirty(id);
        }
        // Refused (a full disk), memory is what's stored again (`save`),
        // and the line stays: the next try starts from the empty block.
        self.save()?;
        change(&self.conn, e.block, |_| None)
    }
}

impl Engine {
    /// A recording begins in note `uid`: an empty recording block, and the
    /// file to record into. After block `after_block` (or the top-level
    /// block it's in); where that's an empty paragraph, before it, so the
    /// caret there is right below the recording; `None` or gone: at the
    /// end.
    pub fn start_recording(&self, uid: String, after_block: Option<u64>) -> Result<RecordingHere, EngineError> {
        self.with(|s| {
            s.writable()?;
            let id = s.id(&uid)?;
            let dir = s.recording_dir();
            std::fs::create_dir_all(&dir).map_err(|e| failed("can't record here", e))?;
            let block = random_block_id();
            let e = Entry { uid: uid.clone(), block, file: learning_skills_store::log::new_uid(), interrupted: false, done: None };
            // Written down first: a block without its line would be an
            // interrupted recording no one here knows of.
            let mut all = entries(&s.conn);
            all.push(e.clone());
            write_entries(&s.conn, &all)?;
            let doc = s.lib.get_mut(id).ok_or(EngineError::NotFound)?;
            let mut new = Block::new(BlockId(block), BlockKind::Audio { src: String::new(), duration_s: 0. });
            let at = after_block.and_then(|a| doc.blocks.iter().position(|b| b.id.0 == a || find(&b.children, a).is_some()));
            let at = match at {
                Some(i) => {
                    let b = &doc.blocks[i];
                    new.depth = b.depth;
                    let empty = b.kind == BlockKind::Text && b.text.is_empty() && b.children.is_empty();
                    if empty { i } else { i + 1 }
                }
                None => doc.blocks.len(),
            };
            doc.blocks.insert(at, new);
            doc.modified_at = learning_skills_store::now();
            s.lib.mark_dirty(id);
            s.save()?;
            Ok(here(&dir, &e))
        })
    }

    /// The recordings made here that aren't in their notes yet: at launch,
    /// what the last run didn't end. Not those already finished whose
    /// note or block is gone. One the app ended before its block was
    /// saved, with nothing recorded, is forgotten.
    pub fn recordings_here(&self) -> Result<Vec<RecordingHere>, EngineError> {
        self.with(|s| {
            let dir = s.recording_dir();
            for e in entries(&s.conn).into_iter().filter(|e| e.done.is_none()) {
                let capture = dir.join(format!("{}.aac", e.file));
                // Missing or empty; one that can't be looked at stays.
                let nothing = match std::fs::metadata(&capture) {
                    Ok(m) => m.len() == 0,
                    Err(x) => x.kind() == std::io::ErrorKind::NotFound,
                };
                // Not while the notes may not be what's stored: its block
                // may be there.
                if !s.stale && nothing && !dir.join(e.src()).is_file() && s.place(&e) == RecordingPlace::BlockGone && !kept_file(&s.conn, &e) {
                    // Failing (a full disk), it's for the next launch: the
                    // others are still given.
                    _ = change(&s.conn, e.block, |_| None);
                }
            }
            Ok(entries(&s.conn).iter().filter(|e| e.done.is_none()).map(|e| here(&dir, e)).collect())
        })
    }

    /// Where the running recording `block_id` is: its note or its block
    /// may be deleted, here or by a sync.
    pub fn recording_place(&self, block_id: u64) -> Result<RecordingPlace, EngineError> {
        self.with(|s| {
            // Else a block that's stored could be said to be deleted.
            s.writable()?;
            Ok(s.place(&entry(&s.conn, block_id)?))
        })
    }

    /// Recording `block_id` ended, its `.m4a` at `finished`: checked, moved
    /// to `audio/`, waiting to go to the Mac, and in its note as `name`.
    /// Its note or block gone: the file is kept, and goes in if they come
    /// back. Doing it again after it stopped half-way is safe.
    pub fn finish_recording(&self, block_id: u64, name: String, duration_s: f32) -> Result<RecordingPlace, EngineError> {
        capped("recording's name", &name, caps::TITLE)?;
        if !(duration_s.is_finite() && duration_s >= 0.) {
            return Err(EngineError::Other { message: "not a recording's length".into() });
        }
        self.with(|s| {
            s.writable()?;
            let mut e = entry(&s.conn, block_id)?;
            let dir = s.recording_dir();
            let audio_dir = assets::audio_dir(&s.conn).ok_or_else(|| failed("can't keep the recording", "no folder"))?;
            let kept = audio_dir.join(e.src());
            // There already: an earlier try got this far. Never replaced,
            // its hash is known.
            if !kept.is_file() {
                let made = dir.join(e.src());
                let mut f = std::fs::File::open(&made).map_err(|e| failed("can't read the recording", e))?;
                audio::check_m4a_file(&mut f).map_err(|_| failed("can't read the recording", assets::ImageError::NotARecording))?;
                std::fs::create_dir_all(&audio_dir).map_err(|e| failed("can't keep the recording", e))?;
                std::fs::rename(&made, &kept).map_err(|e| failed("can't keep the recording", e))?;
            }
            // Before the note's save, whose pass takes a file without a row
            // for one that came from the Mac, and never sends it.
            assets::record_added(&s.conn, &e.src()).map_err(|e| failed("can't keep the recording", e))?;
            let name = Some(clean_clip_name(&name)).filter(|n| !n.is_empty()).unwrap_or_else(|| "Recording".into());
            e.done = Some((name, duration_s));
            change(&s.conn, block_id, |_| Some(e.clone()))?;
            let place = s.place(&e);
            if place == RecordingPlace::InNote {
                s.put_in(&e)?;
            }
            // The sound is in `audio/`: the capture isn't needed, nor an
            // `.m4a` made again after a crash past the move.
            for ext in ["aac", "m4a"] {
                _ = std::fs::remove_file(dir.join(format!("{}.{ext}", e.file)));
            }
            Ok(place)
        })
    }

    /// What was recorded into `block_id` can't be read: its block says it
    /// was interrupted, on this device, until it's removed.
    pub fn recording_interrupted(&self, block_id: u64) -> Result<(), EngineError> {
        self.with(|s| change(&s.conn, block_id, |e| Some(Entry { interrupted: true, ..e })))
    }

    /// The empty recording `block_id` goes out of its note (one that
    /// couldn't start, or an interrupted one's Remove). One that has its
    /// sound stays. The capture is deleted only when nothing is in it.
    pub fn remove_recording(&self, block_id: u64) -> Result<(), EngineError> {
        self.with(|s| {
            s.writable()?;
            let e = entry(&s.conn, block_id)?;
            if s.place(&e) == RecordingPlace::InNote {
                let id = s.id(&e.uid)?;
                let doc = s.lib.get_mut(id).ok_or(EngineError::NotFound)?;
                if is_empty_recording(&doc.blocks, block_id) {
                    blocks::delete_one(&mut doc.blocks, block_id)?;
                    doc.modified_at = learning_skills_store::now();
                    s.lib.mark_dirty(id);
                    s.save()?;
                }
            }
            change(&s.conn, block_id, |_| None)?;
            let capture = s.recording_dir().join(format!("{}.aac", e.file));
            if std::fs::metadata(&capture).is_ok_and(|m| m.len() == 0) {
                _ = std::fs::remove_file(capture);
            }
            Ok(())
        })
    }
}

/// Its `.m4a` is in `audio/` already.
fn kept_file(conn: &Connection, e: &Entry) -> bool {
    assets::audio_dir(conn).is_some_and(|d| d.join(e.src()).is_file())
}

fn is_empty_recording(list: &[Block], id: u64) -> bool {
    list.iter().any(|b| (b.id.0 == id && b.kind.is_recording()) || is_empty_recording(&b.children, id))
}

fn here(dir: &Path, e: &Entry) -> RecordingHere {
    let path = |ext: &str| dir.join(format!("{}.{ext}", e.file)).to_string_lossy().into_owned();
    RecordingHere { uid: e.uid.clone(), block_id: e.block, capture: path("aac"), finished: path("m4a"), interrupted: e.interrupted }
}
