//! A picture the hub refuses for what it is (not a picture, too big) is
//! tried three times per version of its bytes, then left alone on this
//! device; the round goes on, and the notice comes once.

mod common;

use common::*;
use learning_skills_hub::testing::{FakeTransport, TINY_PNG, fake_hub};
use learning_skills_store::assets;
use learning_skills_sync::files::{PictureProblem, REFUSED_NOT_A_PICTURE};
use learning_skills_sync::{Transport, TransportError};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;

fn pic(n: u8) -> Vec<u8> {
    let mut b = TINY_PNG.to_vec();
    b.extend_from_slice(&[n; 8]);
    b
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    /// `refuse` is refused as not a picture; the rest go up.
    Refuse,
    /// Every upload: the hub can't be reached.
    Offline,
    /// Every upload: 503, retry later.
    Busy,
    /// `refuse` is refused as too big.
    TooBig,
}

/// The fake hub, refusing one name, counting each name's uploads.
struct Hub<'a> {
    inner: &'a FakeTransport,
    refuse: RefCell<String>,
    mode: Cell<Mode>,
    puts: RefCell<HashMap<String, usize>>,
    /// Each name's downloads, drawings apart (`<name>?png`).
    gets: RefCell<HashMap<String, usize>>,
    /// The SVG the hub can't draw.
    undrawable: RefCell<String>,
}

impl Transport for Hub<'_> {
    fn push(&self, c: &[learning_skills_sync::Change]) -> Result<learning_skills_sync::PushResult, TransportError> {
        self.inner.push(c)
    }
    fn pull(&self, after: Option<u64>, limit: usize) -> Result<learning_skills_sync::PullResult, TransportError> {
        self.inner.pull(after, limit)
    }
    fn put_asset(&self, name: &str, bytes: &[u8], sha256: &str) -> Result<(), TransportError> {
        *self.puts.borrow_mut().entry(name.to_string()).or_default() += 1;
        match self.mode.get() {
            Mode::Offline => return Err(TransportError::Offline),
            Mode::Busy => return Err(TransportError::RetryLater(None)),
            Mode::Refuse if *self.refuse.borrow() == name => return Err(TransportError::Permanent(REFUSED_NOT_A_PICTURE.into())),
            Mode::TooBig if *self.refuse.borrow() == name => return Err(TransportError::TooBig("at most 10 bytes".into())),
            _ => {}
        }
        self.inner.put_asset(name, bytes, sha256)
    }
    fn get_asset(&self, name: &str, w: Option<u32>) -> Result<Option<learning_skills_sync::Fetched>, TransportError> {
        let what = if w.is_some() { format!("{name}?png") } else { name.to_string() };
        *self.gets.borrow_mut().entry(what).or_default() += 1;
        if w.is_some() && *self.undrawable.borrow() == name {
            return Err(TransportError::Permanent("unreadable".into()));
        }
        self.inner.get_asset(name, w)
    }
}

fn hub_for<'a>(d: &'a Device, refuse: &str, mode: Mode) -> Hub<'a> {
    Hub { inner: &d.t, refuse: RefCell::new(refuse.into()), mode: Cell::new(mode), puts: RefCell::default(), gets: RefCell::default(), undrawable: RefCell::default() }
}

fn phone() -> Device {
    Device::on_disk(&fake_hub(LIBRARY), &Default::default(), "Phone")
}

/// A picture in a note on `d`.
fn add(d: &mut Device, n: u8) -> String {
    let note = d.create(&format!("SYNC TEST refused {n}"), None, "");
    let name = assets::add(&d.conn, &pic(n), "png", None).unwrap();
    d.add_image(&note, &name);
    name
}

fn round(d: &Device, h: &Hub) -> learning_skills_sync::SyncReport {
    learning_skills_sync::sync_once(&d.conn, h).unwrap()
}

fn failed_names(r: &learning_skills_sync::SyncReport) -> Vec<String> {
    r.files.failed.iter().map(|(n, _)| n.clone()).collect()
}

#[test]
fn a_file_refused_three_times_isnt_sent_a_fourth_and_the_rest_go_on() {
    let mut phone = phone();
    let bad = add(&mut phone, 1);
    let h = hub_for(&phone, &bad, Mode::Refuse);
    let mut good = vec![];
    for i in 0..6 {
        // A new good picture each round, made after the refused one.
        good.push(assets::add(&phone.conn, &pic(10 + i), "png", None).unwrap());
        let r = round(&phone, &h);
        assert_eq!(r.files.uploaded, vec![good.last().unwrap().clone()], "round {i}");
    }
    assert_eq!(h.puts.borrow()[&bad], 3, "tried three times, then left alone");
    // Still here, still in its note, still waiting for a hub that takes it.
    assert!(phone.assets_dir().join(&bad).is_file());
    assert_eq!(assets::get(&phone.conn, &bad).unwrap().map(|a| (a.have, a.pushed)), Some((true, false)));
}

#[test]
fn the_same_file_with_new_bytes_is_sent_again() {
    let mut phone = phone();
    let bad = add(&mut phone, 1);
    let h = hub_for(&phone, &bad, Mode::Refuse);
    for _ in 0..4 {
        round(&phone, &h);
    }
    assert_eq!(h.puts.borrow()[&bad], 3);
    // Its bytes change: tried again from zero, three more times.
    std::fs::write(phone.assets_dir().join(&bad), pic(2)).unwrap();
    for _ in 0..5 {
        round(&phone, &h);
    }
    assert_eq!(h.puts.borrow()[&bad], 6);
}

#[test]
fn an_offline_round_or_a_503_isnt_a_refusal() {
    let mut phone = phone();
    let bad = add(&mut phone, 1);
    let h = hub_for(&phone, &bad, Mode::Refuse);
    round(&phone, &h);
    for mode in [Mode::Offline, Mode::Busy, Mode::Offline, Mode::Busy] {
        h.mode.set(mode);
        let r = round(&phone, &h);
        assert!(r.files.stopped.is_some(), "the pictures stopped: {:?}", r.files);
    }
    // Two more refusals still to go: the offline and busy rounds didn't count.
    h.mode.set(Mode::Refuse);
    for _ in 0..4 {
        round(&phone, &h);
    }
    assert_eq!(h.puts.borrow()[&bad], 1 + 4 + 2);
}

#[test]
fn the_notice_comes_once_not_every_round() {
    for mode in [Mode::Refuse, Mode::TooBig] {
        let mut phone = phone();
        let bad = add(&mut phone, 1);
        let h = hub_for(&phone, &bad, mode);
        let mut notices = vec![];
        for _ in 0..6 {
            let r = round(&phone, &h);
            notices.extend(failed_names(&r).into_iter().zip(r.files.failed.iter().map(|(_, p)| p.clone())));
        }
        assert_eq!(notices.len(), 1, "{notices:?}");
        assert_eq!(notices[0].0, bad);
        match (mode, &notices[0].1) {
            (Mode::Refuse, PictureProblem::NotAPicture) | (Mode::TooBig, PictureProblem::TooBig { .. }) => {}
            (_, p) => panic!("{p:?}"),
        }
    }
}

/// A file replaced on disk before it went up (the same name, other
/// bytes): it goes up as it is now, with that hash, and its record says
/// so; not refused as "cut off?" round after round.
#[test]
fn a_replaced_file_goes_up_with_its_new_bytes() {
    let hub = fake_hub(LIBRARY);
    let files = learning_skills_hub::testing::FakeFiles::default();
    let mut phone = Device::on_disk(&hub, &files, "Phone");
    let name = add(&mut phone, 1);
    std::fs::write(phone.assets_dir().join(&name), pic(2)).unwrap();
    let r = phone.sync();
    assert_eq!(r.files.uploaded, vec![name.clone()], "{:?}", r.files);
    assert_eq!(files.lock().unwrap().get(&name), Some(&pic(2)), "the hub has the file as it is now");
    let row = assets::get(&phone.conn, &name).unwrap().unwrap();
    assert_eq!((row.sha256, row.size, row.pushed), (Some(assets::sha256_hex(&pic(2))), Some(pic(2).len() as i64), true));
    // Nothing more to send.
    let calls = *phone.t.asset_calls.borrow();
    phone.sync();
    assert_eq!(*phone.t.asset_calls.borrow(), calls);
}

/// A file damaged on disk (half written, say), not the bytes recorded
/// when it was added: never sent, so the damage doesn't reach the other
/// devices. Said once, checked three times, then left alone; its record
/// unchanged.
#[test]
fn a_damaged_file_isnt_sent_and_is_said_once() {
    let mut phone = phone();
    let name = add(&mut phone, 1);
    let before = assets::get(&phone.conn, &name).unwrap().unwrap();
    let cut = &pic(1)[..TINY_PNG.len() / 2];
    std::fs::write(phone.assets_dir().join(&name), cut).unwrap();
    let h = hub_for(&phone, "nothing", Mode::Refuse);
    let mut said = vec![];
    for _ in 0..6 {
        let r = round(&phone, &h);
        said.extend(r.files.failed);
    }
    assert_eq!(h.puts.borrow().get(&name), None, "never sent");
    assert_eq!(said, vec![(name.clone(), PictureProblem::Damaged)]);
    assert_eq!(assets::refusals(&phone.conn, &name, &assets::sha256_hex(cut)).unwrap(), 3, "checked three times");
    let after = assets::get(&phone.conn, &name).unwrap().unwrap();
    assert_eq!((after.sha256, after.size, after.have, after.pushed), (before.sha256, before.size, true, false), "the record is unchanged");
    assert!(phone.assets_dir().join(&name).is_file(), "and the file is kept");
}

/// Small, and over 100 MB once read: `svg::check` refuses it.
fn grows() -> Vec<u8> {
    format!("<!DOCTYPE svg [<!ENTITY a \"{}\">]><svg xmlns=\"http://www.w3.org/2000/svg\"><text>{}</text></svg>", "A".repeat(100_000), "&a;".repeat(1000)).into_bytes()
}

/// A hub (an older one took it) has a drawing this device refuses: the
/// rest of each round goes on, it's fetched three times and never again,
/// said once, and its place in the note, the note and the hub's file stay.
#[test]
fn a_drawing_refused_when_it_comes_down_holds_up_nothing() {
    let hub = fake_hub(LIBRARY);
    let files = learning_skills_hub::testing::FakeFiles::default();
    let mut mac = Device::on_disk(&hub, &files, "Mac");
    let phone = Device::on_disk(&hub, &files, "Phone");
    let note = mac.create("SYNC TEST grows", None, "before");
    let drawing = assets::svg_name(&grows());
    let drawing = drawing.as_str();
    mac.add_image(&note, drawing);
    files.lock().unwrap().insert(drawing.into(), grows());
    mac.sync();
    let h = hub_for(&phone, "nothing", Mode::Refuse);
    let mut said = round(&phone, &h).files.failed;
    for i in 0..6 {
        let good = format!("good{i}.png");
        mac.add_image(&note, &good);
        files.lock().unwrap().insert(good.clone(), pic(i));
        learning_skills_sync::sync_once(&mac.conn, &mac.t).unwrap();
        let own = assets::add(&phone.conn, &pic(50 + i), "png", None).unwrap();
        let r = round(&phone, &h);
        assert!(r.files.ready.contains(&good) && r.files.uploaded == [own] && r.files.stopped.is_none(), "round {i}: {:?}", r.files);
        said.extend(r.files.failed);
    }
    assert_eq!(h.gets.borrow()[drawing], 3, "fetched three times, then left alone");
    assert_eq!(said, vec![(drawing.to_string(), PictureProblem::NotAPicture)]);
    assert_eq!(assets::refused_here(&phone.conn).unwrap(), [drawing], "still said after a restart");
    assert!(!phone.assets_dir().join(drawing).exists(), "not kept here");
    assert_eq!(files.lock().unwrap().get(drawing), Some(&grows()), "the hub's is as it was");
    let shown = |d: &Device| assets::refs(&d.lib().get(d.id(&note).unwrap()).unwrap().blocks).contains(&drawing.to_string());
    assert!(shown(&phone) && shown(&mac), "the note keeps its place for it");
    // Put here by hand: found, and no longer said.
    std::fs::write(phone.assets_dir().join(drawing), b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>").unwrap();
    round(&phone, &h);
    assert_eq!(assets::refused_here(&phone.conn).unwrap(), Vec::<String>::new());
}

/// How often what came down as `name` was refused.
fn tries(d: &Device, name: &str) -> u32 {
    assets::refusals_of(&d.conn, name).unwrap()
}

/// What may pass never uses up a try, however often it happens: offline, a
/// busy hub, a cut-off download, a full disk, a file that can't be
/// written, a drawing the hub didn't manage. The good picture then comes.
#[test]
fn trouble_that_may_pass_never_counts_against_a_good_picture() {
    use learning_skills_sync::files::{FileOptions, sync_files};
    let hub = fake_hub(LIBRARY);
    let files = learning_skills_hub::testing::FakeFiles::default();
    let mut mac = Device::on_disk(&hub, &files, "Mac");
    let phone = Device::on_disk(&hub, &files, "Phone");
    let note = mac.create("SYNC TEST passing trouble", None, "");
    let drawing = b"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 9 9\"/>".to_vec();
    for (name, bytes) in [("good.png", pic(1)), ("good.svg", drawing)] {
        mac.add_image(&note, name);
        files.lock().unwrap().insert(name.into(), bytes);
    }
    mac.sync();
    // Its note only: no pictures yet.
    learning_skills_sync::sync_once_with(&phone.conn, &phone.t, None).unwrap();
    let h = hub_for(&phone, "nothing", Mode::Refuse);
    let go = |o: FileOptions| sync_files(&phone.conn, &h, &o).unwrap();
    let full: fn(&std::path::Path, &[u8]) -> std::io::Result<()> = |_, _| Err(std::io::ErrorKind::StorageFull.into());
    let locked: fn(&std::path::Path, &[u8]) -> std::io::Result<()> = |_, _| Err(std::io::ErrorKind::PermissionDenied.into());
    *h.undrawable.borrow_mut() = "good.svg".into();
    for _ in 0..5 {
        phone.t.faults.borrow_mut().offline = true;
        assert!(go(FileOptions::default()).stopped.is_some());
        phone.t.faults.borrow_mut().offline = false;
        for first in ["good.png", "good.svg"] {
            phone.t.faults.borrow_mut().cut_download = true;
            let r = go(FileOptions { first: vec![first.into()], write_file: locked, ..Default::default() });
            assert!(r.ready.is_empty() && r.failed.iter().all(|(_, p)| matches!(p, PictureProblem::NotDownloaded(_))), "{r:?}");
        }
        assert!(go(FileOptions { first: vec!["good.png".into()], write_file: full, ..Default::default() }).disk_full);
    }
    assert_eq!((tries(&phone, "good.png"), tries(&phone, "good.svg")), (0, 0));
    h.undrawable.borrow_mut().clear();
    let mut ready = go(FileOptions::default()).ready;
    ready.sort();
    assert_eq!(ready, ["good.png", "good.svg"]);
}

/// A picture damaged on the hub, which sends the damage with the damage's
/// own hash: a failed download each time, never a try used up, so it comes
/// once it's mended. Also at the same size, for a drawing named after its
/// hash, and where this device knows the picture's hash.
#[test]
fn a_picture_damaged_on_the_hub_comes_once_its_mended() {
    let hub = fake_hub(LIBRARY);
    let files = learning_skills_hub::testing::FakeFiles::default();
    let mut mac = Device::on_disk(&hub, &files, "Mac");
    let phone = Device::on_disk(&hub, &files, "Phone");
    let note = mac.create("SYNC TEST damaged on the hub", None, "");
    let drawing = b"<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" viewBox=\"0 0 9 9\"/>".to_vec();
    let hashed = assets::svg_name(&drawing);
    let good = [("a.png", pic(1)), ("known.png", pic(2)), ("b.svg", drawing.clone()), (hashed.as_str(), drawing)];
    for (name, bytes) in &good {
        mac.add_image(&note, name);
        files.lock().unwrap().insert(name.to_string(), bytes.clone());
    }
    mac.sync();
    learning_skills_sync::sync_once_with(&phone.conn, &phone.t, None).unwrap();
    assert_eq!(phone.conn.execute("UPDATE assets SET sha256 = ? WHERE name = 'known.png'", [assets::sha256_hex(&pic(2))]).unwrap(), 1);
    // Emptied, cut off inside an address, other words, and zeros at the
    // same size: four of each, one more than the tries.
    let damage: [fn(&[u8]) -> Vec<u8>; 4] = [|_| Vec::new(), |b| b[..if b[0] == b'<' { 60 } else { 20 }].to_vec(), |_| b"not the picture".to_vec(), |b| vec![0; b.len()]];
    for harm in damage {
        for (name, bytes) in &good {
            files.lock().unwrap().insert(name.to_string(), harm(bytes));
        }
        for _ in 0..4 {
            let r = phone.sync();
            assert_eq!(r.files.failed.len(), good.len(), "{:?}", r.files);
            assert!(r.files.ready.is_empty() && r.files.failed.iter().all(|(_, p)| matches!(p, PictureProblem::NotDownloaded(_))), "{:?}", r.files);
        }
    }
    for (name, bytes) in &good {
        assert_eq!(tries(&phone, name), 0, "{name}");
        files.lock().unwrap().insert(name.to_string(), bytes.clone());
    }
    assert_eq!(phone.sync().files.ready.len(), good.len());
    for (name, bytes) in &good {
        assert_eq!(&std::fs::read(phone.assets_dir().join(name)).unwrap(), bytes, "{name}");
    }
}

/// A refused drawing whose hash isn't known here (its name says nothing):
/// it can't be told from damage, so it's tried again, as a failed download.
#[test]
fn a_refused_drawing_without_a_hash_of_its_own_is_tried_again() {
    let hub = fake_hub(LIBRARY);
    let files = learning_skills_hub::testing::FakeFiles::default();
    let mut mac = Device::on_disk(&hub, &files, "Mac");
    let phone = Device::on_disk(&hub, &files, "Phone");
    let note = mac.create("SYNC TEST grows, dropped", None, "");
    mac.add_image(&note, "1a2b3c4d-dropped.svg");
    files.lock().unwrap().insert("1a2b3c4d-dropped.svg".into(), grows());
    mac.sync();
    for _ in 0..5 {
        let r = phone.sync();
        assert!(matches!(r.files.failed.as_slice(), [(_, PictureProblem::NotDownloaded(_))]), "{:?}", r.files);
    }
    assert_eq!(tries(&phone, "1a2b3c4d-dropped.svg"), 0);
}

/// A picture whose hash this device knows (it was here before): refused as
/// it was made, it's given up on whatever its name; refusals of a damaged
/// file that was here under its name don't count against it.
#[test]
fn where_the_hash_is_known_only_those_bytes_count() {
    let hub = fake_hub(LIBRARY);
    let files = learning_skills_hub::testing::FakeFiles::default();
    let mut mac = Device::on_disk(&hub, &files, "Mac");
    let phone = Device::on_disk(&hub, &files, "Phone");
    let note = mac.create("SYNC TEST known", None, "");
    let both = [("1a2b3c4d-grows.svg", grows()), ("5e6f7a8b-was-damaged.png", pic(1))];
    for (name, bytes) in &both {
        mac.add_image(&note, name);
        files.lock().unwrap().insert(name.to_string(), bytes.clone());
    }
    mac.sync();
    learning_skills_sync::sync_once_with(&phone.conn, &phone.t, None).unwrap();
    for (name, bytes) in &both {
        assert_eq!(phone.conn.execute("UPDATE assets SET sha256 = ? WHERE name = ?", [assets::sha256_hex(bytes).as_str(), *name]).unwrap(), 1);
    }
    for _ in 0..3 {
        assets::note_refusal(&phone.conn, both[1].0, &assets::sha256_hex(b"damaged")).unwrap();
    }
    let h = hub_for(&phone, "nothing", Mode::Refuse);
    let (mut said, mut ready) = (vec![], vec![]);
    for _ in 0..5 {
        let r = round(&phone, &h);
        said.extend(r.files.failed);
        ready.extend(r.files.ready);
    }
    assert_eq!(said, [(both[0].0.to_string(), PictureProblem::NotAPicture)]);
    assert_eq!(h.gets.borrow()[both[0].0], 3, "given up on");
    assert_eq!(ready, [both[1].0]);
    assert_eq!(tries(&phone, both[1].0), 0, "forgotten once it came");
}

/// Given up on under other rules (an older version's): tried again, both
/// ways, and taken if these rules take it.
#[test]
fn a_version_with_other_rules_tries_a_refused_picture_again() {
    let hub = fake_hub(LIBRARY);
    let files = learning_skills_hub::testing::FakeFiles::default();
    let mut mac = Device::on_disk(&hub, &files, "Mac");
    let mut phone = Device::on_disk(&hub, &files, "Phone");
    let note = mac.create("SYNC TEST other rules", None, "");
    mac.add_image(&note, "down.png");
    files.lock().unwrap().insert("down.png".into(), pic(1));
    mac.sync();
    let up = add(&mut phone, 2);
    let gave_up = |rules: &str| {
        for (name, bytes) in [("down.png", pic(1)), (up.as_str(), pic(2))] {
            let kept = format!("{rules}{}", assets::sha256_hex(&bytes));
            phone.conn.execute("INSERT OR REPLACE INTO asset_refusals(name, sha256, count) VALUES (?, ?, 3)", [name, &kept]).unwrap();
        }
    };
    // Under these rules: neither is tried.
    gave_up(&format!("{}:", assets::PICTURE_RULES));
    let r = phone.sync();
    assert!(!r.files.ready.contains(&"down.png".to_string()) && r.files.uploaded.is_empty(), "{:?}", r.files);
    assert_eq!(assets::refused_here(&phone.conn).unwrap(), ["down.png"]);
    // Under older ones, or as kept before the rules had a number.
    for rules in ["0:", ""] {
        gave_up(rules);
        assert_eq!(tries(&phone, "down.png"), 0, "{rules:?}");
        assert_eq!(assets::refused_here(&phone.conn).unwrap(), Vec::<String>::new(), "{rules:?}");
    }
    let r = phone.sync();
    assert!(r.files.ready.contains(&"down.png".to_string()) && r.files.uploaded == [up.clone()], "{:?}", r.files);
}

/// Going back to the version before the rules had a number: what it asks of
/// the list, word for word, over a list kept by this one. It finds no
/// refusal it knows, so it tries again; it counts and clears as it did.
#[test]
fn the_version_before_reads_the_list_too() {
    let mut phone = phone();
    let name = add(&mut phone, 1);
    let sha = assets::sha256_hex(&pic(1));
    for _ in 0..3 {
        assets::note_refusal(&phone.conn, &name, &sha).unwrap();
    }
    let c = &phone.conn;
    let count = |sha: &str| c.query_row("SELECT count FROM asset_refusals WHERE name = ? AND sha256 = ?", [&name, sha], |r| r.get::<_, u32>(0)).ok();
    assert_eq!(count(&sha), None, "no refusal of a good picture");
    let note = |sha: &str| {
        c.execute(
            "INSERT INTO asset_refusals(name, sha256, count) VALUES (?1, ?2, 1)
         ON CONFLICT(name) DO UPDATE SET count = CASE WHEN sha256 = excluded.sha256 THEN count + 1 ELSE 1 END, sha256 = excluded.sha256",
            [&name, sha],
        )
        .unwrap();
        count(sha)
    };
    assert_eq!((note(&sha), note(&sha)), (Some(1), Some(2)), "its own count, from one");
    // And here again: that count isn't one of these rules.
    assert_eq!(assets::refusals(c, &name, &sha).unwrap(), 0);
    assert_eq!(assets::note_refusal(c, &name, &sha).unwrap(), 1);
}
