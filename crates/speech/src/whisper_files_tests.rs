//! Made-up files only: empty ones as long as the real ones take no room.

use super::*;
use std::io::Write;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("lskills-whisper-files-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn put(&self, name: &str, begins: &[u8], bytes: u64) {
        let mut f = std::fs::File::create(self.0.join(name)).unwrap();
        f.write_all(begins).unwrap();
        f.set_len(bytes).unwrap();
    }

    fn good(&self, f: &WhisperFile) {
        self.put(f.name, MAGIC, f.bytes);
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn ready_only_with_a_model_and_the_detector() {
    let dir = Folder::new("ready");
    let [turbo, slow] = &WHISPER_MODELS;
    assert_eq!(state(&dir.0.join("none")), WhisperState::Missing);
    assert_eq!(state(&dir.0), WhisperState::Missing);
    dir.good(slow);
    assert_eq!((state(&dir.0), files(&dir.0)), (WhisperState::Missing, None), "no voice detector");
    dir.good(&WHISPER_DETECTOR);
    assert_eq!(state(&dir.0), WhisperState::Ready);
    assert_eq!(files(&dir.0).unwrap().0, dir.0.join(slow.name));
    dir.good(turbo);
    assert_eq!(files(&dir.0).unwrap().0, dir.0.join(turbo.name), "the fast one first");
    // Half of the fast one: the other still does.
    dir.put(turbo.name, MAGIC, turbo.bytes / 2);
    assert_eq!(state(&dir.0), WhisperState::Ready);
    assert_eq!(files(&dir.0).unwrap().0, dir.0.join(slow.name));
}

#[test]
fn a_half_or_wrong_file_is_named() {
    let dir = Folder::new("wrong");
    let turbo = &WHISPER_MODELS[0];
    dir.good(&WHISPER_DETECTOR);
    let web_page = b"<!do";
    for (begins, bytes) in [(MAGIC, 0), (MAGIC, 4), (MAGIC, turbo.bytes - 1), (web_page, turbo.bytes), (MAGIC, turbo.bytes + 1)] {
        dir.put(turbo.name, begins, bytes);
        assert_eq!((state(&dir.0), files(&dir.0)), (WhisperState::Broken(turbo.name), None), "{begins:?} {bytes}");
    }
    dir.good(turbo);
    dir.put(WHISPER_DETECTOR.name, MAGIC, 10);
    assert_eq!(state(&dir.0), WhisperState::Broken(WHISPER_DETECTOR.name));
    // A folder with its name.
    std::fs::remove_file(dir.0.join(WHISPER_DETECTOR.name)).unwrap();
    std::fs::create_dir(dir.0.join(WHISPER_DETECTOR.name)).unwrap();
    assert_eq!(state(&dir.0), WhisperState::Broken(WHISPER_DETECTOR.name));
}

/// Another app's file, or a name a browser changed: said by name.
#[test]
fn files_it_can_t_use_are_named() {
    let dir = Folder::new("others");
    assert!(others(&dir.0.join("none")).is_empty());
    dir.good(&WHISPER_DETECTOR);
    for n in ["ggml-large-v3-turbo.bin.txt", "a.mlmodelc", ".DS_Store"] {
        dir.put(n, MAGIC, 10);
    }
    assert_eq!(others(&dir.0), ["a.mlmodelc", "ggml-large-v3-turbo.bin.txt"]);
    assert_eq!(state(&dir.0), WhisperState::Missing);
}

/// The right size and beginning, but damaged: found out before it's
/// loaded, once; put there again, it's looked at again.
#[test]
fn a_file_is_read_whole_once() {
    let dir = Folder::new("whole");
    let path = dir.0.join(WHISPER_DETECTOR.name);
    dir.good(&WHISPER_MODELS[0]);
    dir.good(&WHISPER_DETECTOR);
    let never = || false;
    assert_eq!(state(&dir.0), WhisperState::Ready, "not known yet");
    assert_eq!(whole(&path, &|| true), Ok(None), "the app quits");
    assert!(whole(&path, &never).unwrap_err().contains("download it again"));
    assert_eq!(state(&dir.0), WhisperState::Broken(WHISPER_DETECTOR.name));
    assert!(whole(&path, &|| panic!("read again")).is_err());
    // Another in its place, as long and from the same moment.
    let when = std::fs::metadata(&path).unwrap().modified().unwrap();
    std::fs::rename(&path, dir.0.join("away")).unwrap();
    dir.good(&WHISPER_DETECTOR);
    std::fs::File::options().write(true).open(&path).unwrap().set_modified(when).unwrap();
    assert_eq!(state(&dir.0), WhisperState::Ready, "looked at again");

    std::fs::write(&path, b"lmgg made up").unwrap();
    // Any other sum than its own is wrong; its own is right, and kept.
    let sum: String = Sha256::digest(b"lmgg made up").iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(whole_as(&path, &sum, &never), Ok(Some(())));
    assert_eq!(whole_as(&path, &sum, &|| panic!("read again")), Ok(Some(())));
    assert_eq!(read_before(&path), Some(true));
}
