use super::{Usage, fmt_bytes, usage_in};

/// A temporary library and pictures folder (never the real ones).
struct Temp(std::path::PathBuf);
impl Temp {
    fn new(name: &str) -> Self {
        let p = std::env::temp_dir().join(format!("lsk-account-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(p.join("assets")).unwrap();
        Self(p)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn usage_counts_notes_the_library_and_pictures() {
    let t = Temp::new("usage");
    let db = t.0.join("library.db");
    let conn = learning_skills_store::open_at(&db).unwrap();
    for i in 0..3 {
        conn.execute("INSERT INTO cards(slug, title, created_at, modified_at) VALUES (?, ?, 0, 0)", rusqlite::params![format!("n{i}"), "A note"])
            .unwrap();
    }
    std::fs::write(t.0.join("assets/a.png"), vec![0u8; 1000]).unwrap();
    std::fs::write(t.0.join("assets/b.jpg"), vec![0u8; 2500]).unwrap();
    std::fs::write(t.0.join("assets/.DS_Store"), vec![0u8; 99]).unwrap();
    let u = usage_in(&conn, &db, &t.0.join("assets"));
    assert_eq!(u.notes, 3);
    assert_eq!((u.pictures, u.picture_bytes), (2, 3500), "hidden files aren't pictures");
    let on_disk = std::fs::metadata(&db).unwrap().len();
    assert!(u.library_bytes >= on_disk && u.library_bytes > 0, "{} vs {on_disk}", u.library_bytes);
}

#[test]
fn no_pictures_folder_is_no_pictures() {
    let t = Temp::new("nofolder");
    let db = t.0.join("library.db");
    let conn = learning_skills_store::open_at(&db).unwrap();
    let u = usage_in(&conn, &db, &t.0.join("missing"));
    assert_eq!(u, Usage { library_bytes: u.library_bytes, ..Usage::default() });
}

#[test]
fn sizes_read_like_finders() {
    assert_eq!(fmt_bytes(0), "0 KB");
    assert_eq!(fmt_bytes(512), "1 KB");
    assert_eq!(fmt_bytes(48_600_000), "48.6 MB");
    assert_eq!(fmt_bytes(3_200_000_000), "3.2 GB");
}
