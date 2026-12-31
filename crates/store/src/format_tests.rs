//! An older build never opens, or changes, a newer build's library.

use super::{FORMAT, NEWER, number};
use crate::{open_as, open_at, read_library, save_changes_in};
use learning_skills_core::Library;
use rusqlite::Connection;
use std::path::PathBuf;

struct Dir(PathBuf);
impl Dir {
    fn new(name: &str) -> Self {
        let d = std::env::temp_dir().join(format!("lsk-format-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Self(d)
    }
    fn db(&self) -> PathBuf {
        self.0.join("library.db")
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn add_note(conn: &Connection, title: &str) {
    let mut lib = read_library(conn).unwrap();
    lib.create_note(title, None);
    save_changes_in(conn, &mut lib, 1).unwrap();
}

fn titles(conn: &Connection) -> Vec<String> {
    let lib: Library = read_library(conn).unwrap();
    lib.roots().iter().map(|&r| lib.get(r).unwrap().title.text.clone()).collect()
}

/// The whole path: today's library, opened by a later build with a new
/// format, then by today's again (put back by hand, or an old copy).
#[test]
fn a_library_a_newer_build_has_opened_is_refused_and_left_as_it_is() {
    let d = Dir::new("newer");
    add_note(&open_at(&d.db()).unwrap(), "SYNC TEST one");
    {
        let newer = open_as(&d.db(), FORMAT + 1).unwrap();
        assert_eq!(titles(&newer), ["SYNC TEST one"], "the newer build has the notes");
        add_note(&newer, "SYNC TEST two");
    }
    let before = std::fs::read(d.db()).unwrap();
    for _ in 0..2 {
        let e = open_at(&d.db()).unwrap_err();
        assert_eq!(e.to_string(), NEWER, "the words alone, for the screen");
    }
    assert!(before == std::fs::read(d.db()).unwrap(), "not one byte changed");
    let newer = open_as(&d.db(), FORMAT + 1).unwrap();
    assert_eq!(titles(&newer), ["SYNC TEST one", "SYNC TEST two"], "and the newer build still opens it");
}

/// Refused before anything is set up: a file with a newer number and
/// nothing this build knows gets no table and no write-ahead log.
#[test]
fn the_number_is_read_before_anything_is_written() {
    let d = Dir::new("first");
    Connection::open(d.db()).unwrap().execute_batch(&format!("CREATE TABLE later (x); PRAGMA user_version = {}", FORMAT + 1)).unwrap();
    let before = std::fs::read(d.db()).unwrap();
    assert!(open_at(&d.db()).is_err());
    assert!(before == std::fs::read(d.db()).unwrap(), "not one byte changed");
}

/// Today's libraries carry no number, and opening one doesn't write any.
#[test]
fn todays_libraries_open_and_are_not_marked() {
    let d = Dir::new("today");
    add_note(&open_at(&d.db()).unwrap(), "SYNC TEST one");
    let c = open_at(&d.db()).unwrap();
    assert_eq!((number(&c).unwrap(), titles(&c)), (FORMAT, vec!["SYNC TEST one".to_string()]));
}

/// A copy made by "Back up now" is refused as its library is.
#[test]
fn a_backup_keeps_the_number() {
    let d = Dir::new("backup");
    let newer = open_as(&d.db(), FORMAT + 1).unwrap();
    let copy = crate::backup_db(&newer, &d.db(), "backup", crate::BACKUP_LIMIT).unwrap().path;
    assert_eq!(open_at(&copy).unwrap_err().to_string(), NEWER);
}
