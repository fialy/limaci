//! Whisper's files, which the person downloads and puts in a folder
//! themselves: are they there, and whole? whisper.cpp may end the app on
//! a file that isn't, so nothing is loaded before that's known.
//!
//! A look (`state`) is quick: each file's size and first bytes. The whole
//! of a file is read once (`whole`), before it's first loaded, off the
//! main thread (some seconds for the big one); what came of it is kept in a small hidden file beside it.

use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};

/// A file as its makers published it (Hugging Face, 2026-12-30).
#[derive(Debug, PartialEq, Eq)]
pub struct WhisperFile {
    pub name: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
}

/// The speech models it can use, the first one there: the fast one, else
/// the slower one.
pub static WHISPER_MODELS: [WhisperFile; 2] = [
    WhisperFile { name: "ggml-large-v3-turbo.bin", bytes: 1_624_555_275, sha256: "1fc70f774d38eb169993ac391eea357ef47c88757ef72ee5943879b7e8e2bc69" },
    WhisperFile { name: "ggml-large-v3-q5_0.bin", bytes: 1_081_140_203, sha256: "d75795ecff3f83b5faa89d1900604ad8c780abd5739fae406de19f23ecd98ad1" },
];
/// The voice detector, next to it.
pub static WHISPER_DETECTOR: WhisperFile =
    WhisperFile { name: "ggml-silero-v6.2.0.bin", bytes: 885_098, sha256: "2aa269b785eeb53a82983a20501ddf7c1d9c48e33ab63a41391ac6c9f7fb6987" };

/// How each of them begins ("ggml", as a number).
const MAGIC: &[u8; 4] = b"lmgg";

/// What a look at the folder says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhisperState {
    Ready,
    /// One or both aren't there.
    Missing,
    /// This one is there, but half of it, another kind, or damaged.
    Broken(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum One {
    Good,
    Gone,
    Bad,
}

pub(crate) fn state(folder: &Path) -> WhisperState {
    let models = WHISPER_MODELS.each_ref().map(|m| (m, one(folder, m)));
    let detector = one(folder, &WHISPER_DETECTOR);
    if detector == One::Good && models.iter().any(|m| m.1 == One::Good) {
        return WhisperState::Ready;
    }
    // One good model is enough: a bad one beside it isn't what's wrong.
    let any = models.iter().any(|m| m.1 == One::Good);
    let bad = models.iter().find(|m| !any && m.1 == One::Bad).map(|m| m.0.name);
    match bad.or((detector == One::Bad).then_some(WHISPER_DETECTOR.name)) {
        Some(name) => WhisperState::Broken(name),
        None => WhisperState::Missing,
    }
}

/// The model and the voice detector in `folder`, if both are good.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn files(folder: &Path) -> Option<(PathBuf, PathBuf)> {
    let model = WHISPER_MODELS.iter().find(|m| one(folder, m) == One::Good)?;
    (one(folder, &WHISPER_DETECTOR) == One::Good).then(|| (folder.join(model.name), folder.join(WHISPER_DETECTOR.name)))
}

/// What else lies in `folder`, by name (hidden ones left out): another
/// app's kind of file, or one of these under another name.
pub(crate) fn others(folder: &Path) -> Vec<String> {
    let known = |n: &str| WHISPER_MODELS.iter().chain([&WHISPER_DETECTOR]).any(|f| f.name == n);
    let Ok(all) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut names: Vec<String> = all.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| !n.starts_with('.') && !known(n)).collect();
    names.sort();
    names
}

fn one(folder: &Path, want: &WhisperFile) -> One {
    let path = folder.join(want.name);
    let Ok(about) = std::fs::metadata(&path) else { return One::Gone };
    let begins = || {
        let mut first = [0; 4];
        std::fs::File::open(&path).and_then(|mut f| f.read_exact(&mut first)).is_ok() && first == *MAGIC
    };
    if !about.is_file() || about.len() != want.bytes || !begins() || read_before(&path) == Some(false) { One::Bad } else { One::Good }
}

/// The file the outcome of reading `path` is kept in.
fn kept(path: &Path) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!(".{name}.checked"))
}

/// Which file it was: put there again, it's read again. Its number and
/// when it was last changed on this disk: a copy keeps the time its
/// source was written.
fn stamp(path: &Path) -> Option<String> {
    let about = std::fs::metadata(path).ok()?;
    let when = about.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    #[cfg(unix)]
    let here = {
        use std::os::unix::fs::MetadataExt;
        format!("{} {}.{}", about.ino(), about.ctime(), about.ctime_nsec())
    };
    #[cfg(not(unix))]
    let here = "";
    Some(format!("{} {} {here}", about.len(), when.as_nanos()))
}

/// Whether `path` was read before, and was whole.
fn read_before(path: &Path) -> Option<bool> {
    let said = std::fs::read_to_string(kept(path)).ok()?;
    let (which, how) = said.trim().rsplit_once(' ')?;
    (stamp(path)? == which).then_some(how == "good")
}

/// `path` is exactly the published file: read whole the first time. `Ok(None)`: `stop` said so.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn whole(path: &Path, stop: &dyn Fn() -> bool) -> Result<Option<()>, String> {
    let mut all = WHISPER_MODELS.iter().chain([&WHISPER_DETECTOR]);
    let Some(want) = all.find(|f| path.file_name().is_some_and(|n| n == f.name)) else { return Ok(Some(())) };
    whole_as(path, want.sha256, stop)
}

fn whole_as(path: &Path, sha256: &str, stop: &dyn Fn() -> bool) -> Result<Option<()>, String> {
    let damaged = || format!("{} is damaged or incomplete: download it again", path.display());
    match read_before(path) {
        Some(true) => return Ok(Some(())),
        Some(false) => return Err(damaged()),
        None => {}
    }
    let which = stamp(path);
    let why = |e: std::io::Error| format!("{}: {e}", path.display());
    let mut file = std::fs::File::open(path).map_err(why)?;
    let (mut sum, mut part) = (Sha256::new(), vec![0; 1 << 20]);
    loop {
        if stop() {
            return Ok(None);
        }
        match file.read(&mut part).map_err(why)? {
            0 => break,
            n => sum.update(&part[..n]),
        }
    }
    let good = sum.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>() == sha256;
    if let Some(which) = which {
        // Not kept (a full disk): it's read again next time.
        let _ = std::fs::write(kept(path), format!("{which} {}", if good { "good" } else { "bad" }));
    }
    if good { Ok(Some(())) } else { Err(damaged()) }
}

#[cfg(test)]
#[path = "whisper_files_tests.rs"]
mod tests;
