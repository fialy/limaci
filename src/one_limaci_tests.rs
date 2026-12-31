use super::*;
use std::io::{BufRead as _, BufReader};
use std::process::{Child, Command, Stdio};
use std::time::Instant;

const DB: &str = "LSKILLS_TEST_HOLDS";
const OTHER: fn() -> bool = || panic!("asked for other copies though there is a lock");

struct Dir(std::path::PathBuf);
impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("lsk-one-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
    fn db(&self) -> std::path::PathBuf {
        self.0.join("library.db")
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Not a test of its own: the other copy, as a program of its own. It
/// takes the lock as the app does (`old`: as an app before 1.0 does), says
/// whether it got it, and stays until it's killed.
#[test]
fn the_other_copy() {
    let Ok(v) = std::env::var(DB) else { return };
    let (old, db) = v.split_once('|').unwrap();
    let held = if old == "old" {
        let f = std::fs::File::create(crate::persistence::lock_path(Path::new(db))).unwrap();
        f.try_lock_shared().ok().map(|()| f)
    } else {
        lock_or_refuse(Path::new(db), Duration::from_millis(200), OTHER).ok().flatten()
    };
    println!("\nother copy: {}", if held.is_some() { "open" } else { "refused" });
    if held.is_some() {
        std::thread::sleep(Duration::from_secs(60));
    }
}

fn other_copy(kind: &str, db: &Path) -> (Child, bool) {
    let mut c = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "one_limaci::tests::the_other_copy", "--nocapture"])
        .env(DB, format!("{kind}|{}", db.display()))
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let said = BufReader::new(c.stdout.take().unwrap()).lines().map_while(Result::ok).find(|l| l.starts_with("other copy: ")).expect("the other copy says how it went");
    (c, said.ends_with("open"))
}

fn kill(mut c: Child) {
    // SIGKILL: as a crash or a forced quit, nothing of its own tidies up.
    c.kill().unwrap();
    c.wait().unwrap();
}

const SHORT: Duration = Duration::from_millis(200);

/// Two copies on one library: the second is refused, whichever program it
/// is. After a crash the lock is gone by itself, its file left behind.
#[test]
fn a_second_copy_is_refused_until_the_first_is_gone() {
    let d = Dir::new("second");
    let (first, open) = other_copy("new", &d.db());
    assert!(open);
    assert!(lock_or_refuse(&d.db(), SHORT, OTHER).is_err(), "beside the first");
    kill(first);
    assert!(crate::persistence::lock_path(&d.db()).exists());
    let lock = lock_or_refuse(&d.db(), Duration::from_secs(2), OTHER).expect("after a crash");
    assert!(lock.is_some());
    let (third, open) = other_copy("new", &d.db());
    assert!(!open, "refused beside this one");
    kill(third);
    drop(lock);
    let (fourth, open) = other_copy("new", &d.db());
    assert!(open);
    kill(fourth);
}

/// An app from before 1.0 has the lock shared: not beside it either.
#[test]
fn its_refused_beside_an_app_from_before() {
    let d = Dir::new("old");
    let (old, open) = other_copy("old", &d.db());
    assert!(open);
    assert!(lock_or_refuse(&d.db(), SHORT, OTHER).is_err());
    kill(old);
}

/// Opened again while the last one still quits: it waits for it.
#[test]
fn a_quick_restart_waits_for_the_last_one() {
    let d = Dir::new("restart");
    let (last, _) = other_copy("new", &d.db());
    let quits = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(500));
        kill(last);
    });
    let t = Instant::now();
    assert!(lock_or_refuse(&d.db(), WAIT, OTHER).expect("it opens").is_some());
    assert!(t.elapsed() >= Duration::from_millis(400));
    quits.join().unwrap();
}

/// It goes by the library: one with its own notes opens beside another.
#[test]
fn a_copy_with_its_own_notes_isnt_refused() {
    let (a, b) = (Dir::new("a"), Dir::new("b"));
    let (first, _) = other_copy("new", &a.db());
    assert!(lock_or_refuse(&b.db(), SHORT, OTHER).unwrap().is_some());
    kill(first);
}

/// No lock can be made (here: a folder stands where its file goes): the
/// notes still open, unless macOS says another copy runs.
#[test]
fn without_a_lock_the_notes_still_open_unless_another_copy_runs() {
    let d = Dir::new("cant");
    std::fs::create_dir(crate::persistence::lock_path(&d.db())).unwrap();
    assert!(matches!(lock_or_refuse(&d.db(), SHORT, || false), Ok(None)));
    assert!(lock_or_refuse(&d.db(), SHORT, || true).is_err());
}

/// The AI's helper, called while the app is closed, waits for a web
/// picture without the lock: the app opens meanwhile.
#[test]
fn a_helper_waiting_for_a_web_picture_doesnt_hold_the_library() {
    use learning_skills_core::{Block, BlockId, BlockKind};
    let _d = crate::persistence::TestDir::new("one-picture");
    let db = crate::persistence::db_path();
    let conn = crate::persistence::open_at(&db).unwrap();
    let mut lib = crate::persistence::read_library(&conn).unwrap();
    let id = lib.create_note("SYNC TEST picture", None).unwrap();
    let picture = |n, src: &str| Block::new(BlockId(n), BlockKind::Image { src: src.into(), alt: None, width: None });
    lib.get_mut(id).unwrap().blocks = vec![picture(1, "https://pictures.test/a.png"), picture(2, "0123456789ab.svg")];
    let assets = crate::persistence::assets_dir();
    std::fs::create_dir_all(&assets).unwrap();
    std::fs::write(assets.join("0123456789ab.svg"), r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 20"><rect width="9" height="9"/></svg>"#).unwrap();
    crate::persistence::save_changes_in(&conn, &mut lib, 1).unwrap();
    drop(conn);
    crate::persistence::write_meta(crate::settings::WEB_PICTURES_KEY, "1");
    let free = std::rc::Rc::new(std::cell::Cell::new(None));
    let seen = free.clone();
    crate::editor::image::PRETEND.with(|p| {
        *p.borrow_mut() = Some(Box::new(move |_| {
            // Up to a second: another test's child may keep a copy of the
            // lock's file until it runs its own program.
            seen.set(Some(crate::mcp_bridge::hold_app_lock_waiting(&db, Duration::from_secs(1)).is_ok()));
            Err("no web here".into())
        }))
    });
    let said = crate::mcp::direct("view_image", &serde_json::json!({ "id_or_slug": id.0.to_string() }));
    crate::editor::image::PRETEND.with(|p| *p.borrow_mut() = None);
    assert_eq!(free.get(), Some(true), "{said:?}");
    // And its drawings are still drawn (or said why not) before they're sent.
    let parts = said.unwrap();
    assert!(parts.len() >= 2 && parts.iter().all(|p| p["type"] == "text" || p["type"] == "image"), "{parts:?}");
}
