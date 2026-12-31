//! A table edited on two devices before they sync: no words are lost, and
//! both devices end with the same table, whichever syncs first.

mod common;

use common::*;
use learning_skills_core::{Align, BlockKind, RichText, Table, TableCell};
use learning_skills_hub::testing::fake_hub;
use learning_skills_store::rows_of;
use learning_skills_sync::merge::Lost;
use learning_skills_sync::{Event, SyncReport};

const SHOP: &str = "| Item | Count | Where |\n|---|---|---|\n| apples | 3 | market |\n| bread | 1 | bakery |\n| candles | 12 | attic |";

/// Change the first table of note `uid` on `d`.
fn on_table(d: &mut Device, uid: &str, f: impl FnOnce(&mut Table)) {
    let mut lib = d.lib();
    let id = d.id(uid).unwrap();
    let doc = lib.get_mut(id).unwrap();
    let t = doc.blocks.iter_mut().find_map(|b| if let BlockKind::Table(t) = &mut b.kind { Some(t) } else { None }).expect("a table");
    f(t);
    lib.mark_dirty(id);
    d.save(lib);
}

fn type_in(d: &mut Device, uid: &str, r: usize, c: usize, text: &str) {
    on_table(d, uid, |t| t.rows[r][c].text = RichText::plain(text));
}

fn row(cells: &[&str]) -> Vec<TableCell> {
    cells.iter().map(|c| TableCell::plain(*c)).collect()
}

fn add_col(t: &mut Table, at: usize, cells: &[&str]) {
    t.col_aligns.insert(at, Align::Left);
    for (r, c) in t.rows.iter_mut().zip(cells) {
        r.insert(at, TableCell::plain(*c));
    }
}

fn drop_col(t: &mut Table, at: usize) {
    t.col_aligns.remove(at);
    for r in &mut t.rows {
        r.remove(at);
    }
}

/// Every table of the note, as its cells' words.
fn tables(d: &Device, uid: &str) -> Vec<Vec<Vec<String>>> {
    let lib = d.lib();
    let doc = lib.get(d.id(uid).unwrap()).unwrap();
    doc.blocks
        .iter()
        .filter_map(|b| if let BlockKind::Table(t) = &b.kind { Some(t) } else { None })
        .map(|t| t.rows.iter().map(|r| r.iter().map(|c| c.text.text.clone()).collect()).collect())
        .collect()
}

/// The edits made apart, then synced, once with each device first. Both
/// must end with the very same stored blocks, and one table. The table
/// for each order (Mac first, phone first), and the merging sync's report.
fn both_orders(md: &str, mac_edit: impl Fn(&mut Device, &str), phone_edit: impl Fn(&mut Device, &str)) -> [(Vec<Vec<String>>, SyncReport); 2] {
    [true, false].map(|mac_first| {
        let hub = fake_hub(LIBRARY);
        let (mut mac, mut phone) = (Device::new(&hub, "Mac"), Device::new(&hub, "Phone"));
        let n = mac.create("SYNC TEST table", None, &format!("intro\n\n{md}\n\nend"));
        settle(&[&mac, &phone]);
        mac_edit(&mut mac, &n);
        std::thread::sleep(std::time::Duration::from_millis(3));
        phone_edit(&mut phone, &n);
        let report = if mac_first {
            mac.sync();
            phone.sync()
        } else {
            phone.sync();
            mac.sync()
        };
        settle(&[&mac, &phone]);
        assert_same(&[&mac, &phone]);
        let stored = |d: &Device| rows_of(&d.lib().get(d.id(&n).unwrap()).unwrap().blocks);
        assert_eq!(stored(&mac), stored(&phone), "the same blocks on both");
        let mut all = tables(&mac, &n);
        assert_eq!(all.len(), 1, "one table: {all:?}");
        (all.remove(0), report)
    })
}

fn grid(rows: &[&[&str]]) -> Vec<Vec<String>> {
    rows.iter().map(|r| r.iter().map(|c| c.to_string()).collect()).collect()
}

fn conflicts(r: &SyncReport) -> usize {
    r.events.iter().filter(|e| matches!(e, Event::Conflict { .. })).count()
}

#[test]
fn different_cells_edited_are_both_kept() {
    for (t, r) in both_orders(SHOP, |d, n| type_in(d, n, 1, 1, "5"), |d, n| type_in(d, n, 3, 2, "cellar")) {
        assert_eq!(t, grid(&[&["Item", "Count", "Where"], &["apples", "5", "market"], &["bread", "1", "bakery"], &["candles", "12", "cellar"]]));
        assert_eq!(conflicts(&r), 0, "nothing clashed");
        assert!(!r.events.iter().any(|e| matches!(e, Event::MergeLost { .. })), "nothing lost: {:?}", r.events);
    }
}

#[test]
fn two_cells_of_one_row_edited_are_both_kept() {
    for (t, _) in both_orders(SHOP, |d, n| type_in(d, n, 2, 0, "rye bread"), |d, n| type_in(d, n, 2, 1, "2")) {
        assert_eq!(t[2], ["rye bread", "2", "bakery"]);
        assert_eq!(t.len(), 4);
    }
}

#[test]
fn the_same_cell_edited_on_both_keeps_both_versions_in_it() {
    let [(mac_first, r1), (phone_first, r2)] =
        both_orders(SHOP, |d, n| type_in(d, n, 2, 2, "corner shop"), |d, n| type_in(d, n, 2, 2, "supermarket"));
    assert_eq!(mac_first[2], ["bread", "1", "supermarket ↳ also edited on Mac: corner shop"]);
    assert_eq!(phone_first[2], ["bread", "1", "corner shop ↳ also edited on Phone: supermarket"]);
    assert_eq!((conflicts(&r1), conflicts(&r2)), (1, 1), "said");
}

#[test]
fn the_same_words_typed_on_both_stay_once() {
    for (t, r) in both_orders(SHOP, |d, n| type_in(d, n, 2, 2, "shop"), |d, n| {
        type_in(d, n, 2, 2, "shop");
        type_in(d, n, 1, 1, "4");
    }) {
        assert_eq!((t[1][1].as_str(), t[2][2].as_str()), ("4", "shop"));
        assert_eq!(conflicts(&r), 0);
    }
}

#[test]
fn a_row_added_on_one_side_and_a_cell_edited_on_the_other() {
    for at in [1, 2, 4] {
        let add = |d: &mut Device, n: &str| on_table(d, n, |t| t.rows.insert(at, row(&["dates", "7", "pantry"])));
        for (t, _) in both_orders(SHOP, add, |d, n| type_in(d, n, 2, 1, "9")) {
            let mut want = grid(&[&["Item", "Count", "Where"], &["apples", "3", "market"], &["bread", "9", "bakery"], &["candles", "12", "attic"]]);
            want.insert(at, vec!["dates".into(), "7".into(), "pantry".into()]);
            assert_eq!(t, want, "added at {at}");
        }
    }
}

#[test]
fn a_row_added_on_both_sides_at_the_same_place() {
    let add = |cells: [&'static str; 3]| move |d: &mut Device, n: &str| on_table(d, n, |t| t.rows.push(row(&cells)));
    for (t, _) in both_orders(SHOP, add(["dates", "7", "pantry"]), add(["eggs", "6", "fridge"])) {
        assert_eq!(t.len(), 6);
        assert!(t.contains(&vec!["dates".into(), "7".into(), "pantry".into()]) && t.contains(&vec!["eggs".into(), "6".into(), "fridge".into()]), "{t:?}");
    }
}

#[test]
fn a_column_added_on_one_side_and_a_cell_edited_on_the_other() {
    for at in [0, 1, 3] {
        let add = |d: &mut Device, n: &str| on_table(d, n, |t| add_col(t, at, &["Price", "2.10", "3.40", "0.80"]));
        for (t, _) in both_orders(SHOP, add, |d, n| type_in(d, n, 2, 1, "9")) {
            let mut want = grid(&[&["Item", "Count", "Where"], &["apples", "3", "market"], &["bread", "9", "bakery"], &["candles", "12", "attic"]]);
            for (r, c) in want.iter_mut().zip(["Price", "2.10", "3.40", "0.80"]) {
                r.insert(at, c.into());
            }
            assert_eq!(t, want, "added at {at}");
        }
    }
}

#[test]
fn a_column_and_a_row_added_apart_cross() {
    let col = |d: &mut Device, n: &str| on_table(d, n, |t| add_col(t, 1, &["Price", "2.10", "3.40", "0.80"]));
    let line = |d: &mut Device, n: &str| on_table(d, n, |t| t.rows.insert(2, row(&["dates", "7", "pantry"])));
    for (t, _) in both_orders(SHOP, col, line) {
        assert_eq!(t[0], ["Item", "Price", "Count", "Where"]);
        assert_eq!(t[2], ["dates", "", "7", "pantry"]);
        assert_eq!(t[3], ["bread", "3.40", "1", "bakery"]);
    }
}

#[test]
fn a_row_removed_stays_removed_unless_it_was_edited_on_the_other_side() {
    let remove = |d: &mut Device, n: &str| on_table(d, n, |t| drop(t.rows.remove(2)));
    for (t, _) in both_orders(SHOP, remove, |d, n| type_in(d, n, 3, 1, "13")) {
        assert_eq!(t, grid(&[&["Item", "Count", "Where"], &["apples", "3", "market"], &["candles", "13", "attic"]]));
    }
    // An edit never loses to a delete.
    for (t, _) in both_orders(SHOP, remove, |d, n| type_in(d, n, 2, 1, "9")) {
        assert_eq!(t, grid(&[&["Item", "Count", "Where"], &["apples", "3", "market"], &["bread", "9", "bakery"], &["candles", "12", "attic"]]));
    }
}

#[test]
fn a_column_removed_stays_removed_unless_it_was_edited_on_the_other_side() {
    let remove = |d: &mut Device, n: &str| on_table(d, n, |t| drop_col(t, 1));
    for (t, _) in both_orders(SHOP, remove, |d, n| type_in(d, n, 3, 2, "cellar")) {
        assert_eq!(t, grid(&[&["Item", "Where"], &["apples", "market"], &["bread", "bakery"], &["candles", "cellar"]]));
    }
    for (t, _) in both_orders(SHOP, remove, |d, n| type_in(d, n, 3, 1, "13")) {
        assert_eq!(t, grid(&[&["Item", "Count", "Where"], &["apples", "3", "market"], &["bread", "1", "bakery"], &["candles", "13", "attic"]]));
    }
    // A row the other side added has words in it: the column stays.
    let add = |d: &mut Device, n: &str| on_table(d, n, |t| t.rows.push(row(&["dates", "7", "pantry"])));
    for (t, _) in both_orders(SHOP, remove, add) {
        assert_eq!(t[4], ["dates", "7", "pantry"]);
    }
}

#[test]
fn a_row_moved_and_edited_on_the_other_side_has_the_edit_at_its_new_place() {
    let up = |d: &mut Device, n: &str| on_table(d, n, |t| t.rows.swap(2, 3));
    for (t, _) in both_orders(SHOP, up, |d, n| type_in(d, n, 3, 1, "13")) {
        assert_eq!(t, grid(&[&["Item", "Count", "Where"], &["apples", "3", "market"], &["candles", "13", "attic"], &["bread", "1", "bakery"]]));
    }
}

#[test]
fn a_column_moved_and_a_cell_edited_on_the_other_side() {
    let left = |d: &mut Device, n: &str| on_table(d, n, |t| t.rows.iter_mut().for_each(|r| r.swap(1, 2)));
    for (t, _) in both_orders(SHOP, left, |d, n| type_in(d, n, 2, 1, "9")) {
        assert_eq!(t[0], ["Item", "Where", "Count"]);
        assert_eq!(t[2], ["bread", "bakery", "9"]);
    }
}

/// Bold on one device, the same word made a link on the other: the later
/// is kept (as for a paragraph), and that's said.
#[test]
fn a_cell_s_formatting_changed_on_both_is_said() {
    let mark = |bold: bool| {
        move |d: &mut Device, n: &str| {
            on_table(d, n, |t| {
                let m = &mut t.rows[1][0].text.runs[0].marks;
                if bold { m.bold = true } else { m.italic = true }
            })
        }
    };
    for (_, r) in both_orders(SHOP, mark(true), mark(false)) {
        let said = r.events.iter().any(|e| matches!(e, Event::MergeLost { blocks, .. } if blocks.len() == 1 && blocks[0].1 == Lost::Format));
        assert!(said, "{:?}", r.events);
        assert_eq!(conflicts(&r), 0);
    }
}

/// Synced again and again, and a cell with both versions edited further:
/// the marker isn't added a second time.
#[test]
fn a_settled_clash_doesn_t_grow() {
    let hub = fake_hub(LIBRARY);
    let (mut mac, mut phone) = (Device::new(&hub, "Mac"), Device::new(&hub, "Phone"));
    let n = mac.create("SYNC TEST table", None, SHOP);
    settle(&[&mac, &phone]);
    type_in(&mut mac, &n, 1, 0, "pears");
    type_in(&mut phone, &n, 1, 0, "plums");
    settle(&[&mac, &phone]);
    let first = tables(&mac, &n);
    type_in(&mut mac, &n, 2, 0, "rolls");
    type_in(&mut phone, &n, 3, 0, "lamps");
    settle(&[&mac, &phone]);
    assert_same(&[&mac, &phone]);
    let t = tables(&phone, &n);
    assert_eq!(t[0][1], first[0][1], "as it was");
    assert_eq!((t[0][2][0].as_str(), t[0][3][0].as_str()), ("rolls", "lamps"));
}
