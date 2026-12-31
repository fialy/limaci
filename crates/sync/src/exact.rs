//! One file of the hub's, exactly as the hub lists it, whatever is here
//! under its name: for a hub about to delete its copy (`net::go_back`).
//! The normal round (`files`) never replaces a file; this does, and keeps
//! the one that was here.

use crate::files::{FileOptions, Kept};
use crate::{Transport, TransportError};
use learning_skills_store::{assets, files};
use rusqlite::Connection;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub enum NotGot {
    /// This file: other bytes than the hub listed, or not what its name says.
    Bad(String),
    /// No space here to write it.
    Full,
    Hub(TransportError),
    Store(rusqlite::Error),
}

impl From<rusqlite::Error> for NotGot {
    fn from(e: rusqlite::Error) -> Self {
        NotGot::Store(e)
    }
}

fn io(e: std::io::Error) -> NotGot {
    if e.kind() == std::io::ErrorKind::StorageFull { NotGot::Full } else { NotGot::Bad(e.to_string()) }
}

/// The bytes on disk are the ones with this hash. Read, never taken from
/// the record.
pub fn is_here(conn: &Connection, name: &str, sha: &str) -> bool {
    assets::file_in(conn, name).filter(|p| p.is_file()).is_some_and(|p| assets::sha256_file(&p).is_ok_and(|(s, _)| s.eq_ignore_ascii_case(sha)))
}

/// Where another file that was here under `path`'s name is kept: hidden,
/// next to it, named by its own hash.
fn aside(path: &Path, sha: &str) -> PathBuf {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("file");
    path.with_file_name(format!(".kept-{sha}.{ext}"))
}

/// `name`, with the hash `sha`, comes here, unless it is. `false`: the hub
/// hasn't got it. A failure leaves what was here as it was.
pub fn fetch(conn: &Connection, t: &dyn Transport, name: &str, sha: &str, o: &FileOptions) -> Result<bool, NotGot> {
    let sha = sha.to_ascii_lowercase();
    let known = assets::get(conn, name)?;
    if is_here(conn, name, &sha) {
        if !known.is_some_and(|a| a.have && a.sha256.as_deref() == Some(&sha)) {
            let size = assets::file_in(conn, name).and_then(|p| p.metadata().ok()).map_or(0, |m| m.len());
            assets::mark_have(conn, name, &sha, size as i64)?;
        }
        return Ok(true);
    }
    let nowhere = || NotGot::Bad(format!("not a place for a file: {name:?}"));
    let ext = name.rsplit_once('.').map_or("", |(_, e)| e).to_ascii_lowercase();
    let bare = files::from_wire(name);
    let (path, max) = match bare {
        Some(bare) => (assets::assets_dir(conn).and_then(|d| files::dest_in(&d, bare)), files::MAX_BYTES as u64),
        None => {
            let dir = assets::dir_for(conn, name).ok_or_else(nowhere)?;
            std::fs::create_dir_all(&dir).map_err(io)?;
            (assets::file_path_in(&dir, name), assets::max_bytes(&ext))
        }
    };
    let path = path.ok_or_else(nowhere)?;
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let tmp = path.with_file_name(format!(".download-{}-{nanos}", std::process::id()));
    let got = (|| {
        let mut file = std::fs::File::create_new(&tmp).map_err(io)?;
        let mut out = Kept { file: &mut file, write: o.write_part, err: None };
        let said = match t.get_into(name, &mut out, max) {
            Ok(said) => said,
            Err(e) => {
                return Err(match (out.err.take(), e) {
                    (Some(e), _) => io(e),
                    (None, TransportError::Permanent(m) | TransportError::TooBig(m)) => NotGot::Bad(m),
                    (None, e) => NotGot::Hub(e),
                });
            }
        };
        if said.is_none() {
            return Ok(false);
        }
        file.sync_all().map_err(io)?;
        let (came, size) = assets::sha256_file(&tmp).map_err(io)?;
        if came != sha {
            return Err(NotGot::Bad(format!("the hash doesn't match ({size} bytes came)")));
        }
        match bare {
            Some(bare) => files::check_file(bare, &tmp, &sha).map_err(|e| NotGot::Bad(e.into()))?,
            None if assets::is_recording(&ext) => {
                let mut f = std::fs::File::open(&tmp).map_err(io)?;
                learning_skills_store::audio::check_m4a_file(&mut f).map_err(|_| NotGot::Bad(assets::ImageError::NotARecording.to_string()))?;
            }
            None => assets::check_file_as(&std::fs::read(&tmp).map_err(io)?, &ext).map_err(|e| NotGot::Bad(e.to_string()))?,
        }
        if path.is_file() {
            let (was, _) = assets::sha256_file(&path).map_err(io)?;
            match std::fs::hard_link(&path, aside(&path, &was)) {
                Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(io(e)),
                _ => {}
            }
        }
        std::fs::rename(&tmp, &path).map_err(io)?;
        assets::mark_have(conn, name, &sha, size as i64)?;
        Ok(true)
    })();
    if !matches!(got, Ok(true)) {
        let _ = std::fs::remove_file(&tmp);
    }
    got
}
