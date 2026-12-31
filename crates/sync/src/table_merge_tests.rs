use super::*;

/// A table's attrs from its cells' words.
fn attrs(rows: &[Vec<String>]) -> String {
    let cols = rows.first().map_or(0, Vec::len);
    let cell = |t: &String| json!({ "text": t, "runs": if t.is_empty() { json!([]) } else { json!([{ "len": t.len() }]) } });
    json!({ "cols": vec!["left"; cols], "rows": rows.iter().map(|r| r.iter().map(cell).collect::<Vec<_>>()).collect::<Vec<_>>() }).to_string()
}

fn grid(rows: &[&[&str]]) -> Vec<Vec<String>> {
    rows.iter().map(|r| r.iter().map(|c| c.to_string()).collect()).collect()
}

fn words(attrs: &str) -> Vec<Vec<String>> {
    Grid::read(attrs).unwrap().rows.iter().map(|r| r.iter().map(|c| text(c).to_string()).collect()).collect()
}

fn merged(b: &[&[&str]], o: &[&[&str]], t: &[&[&str]]) -> Vec<Vec<String>> {
    words(&merge_tables(&attrs(&grid(b)), &attrs(&grid(o)), &attrs(&grid(t)), true, "Mac").unwrap().attrs)
}

#[test]
fn rows_that_look_alike_are_told_apart() {
    // "yes" and "no" everywhere: ours deletes the first, theirs edits the last.
    let b: &[&[&str]] = &[&["Bird", "Seen"], &["wren", "yes"], &["robin", "yes"], &["kite", "yes"]];
    let o: &[&[&str]] = &[&["Bird", "Seen"], &["robin", "yes"], &["kite", "yes"]];
    let t: &[&[&str]] = &[&["Bird", "Seen"], &["wren", "yes"], &["robin", "yes"], &["kite", "no"]];
    assert_eq!(merged(b, o, t), grid(&[&["Bird", "Seen"], &["robin", "yes"], &["kite", "no"]]));
}

#[test]
fn a_one_column_table_edited_and_added_to() {
    let b: &[&[&str]] = &[&["Jobs"], &["paint the fence"], &["mend the gate"]];
    let o: &[&[&str]] = &[&["Jobs"], &["paint the fence white"], &["mend the gate"], &["sweep"]];
    let t: &[&[&str]] = &[&["Jobs"], &["paint the fence"], &["oil the lamp"]];
    assert_eq!(merged(b, o, t), grid(&[&["Jobs"], &["paint the fence white"], &["oil the lamp"], &["sweep"]]));
}

#[test]
fn an_emptied_cell_doesn_t_win_over_words_typed_in_it() {
    let b: &[&[&str]] = &[&["a", "b"], &["c", "d"]];
    let o: &[&[&str]] = &[&["a", "b"], &["c", ""]];
    let t: &[&[&str]] = &[&["a", "b"], &["c", "dawn"]];
    assert_eq!(merged(b, o, t)[1][1], "dawn");
    assert_eq!(merged(b, t, o)[1][1], "dawn");
}

/// The same row added on both (as when the hub's log is read again): once.
#[test]
fn the_same_new_row_on_both_is_one() {
    let b: &[&[&str]] = &[&["a", "b"]];
    let o: &[&[&str]] = &[&["a", "b"], &["x", "y"]];
    let t: &[&[&str]] = &[&["a", "b"], &["x", "y"], &["p", "q"]];
    assert_eq!(merged(b, o, t), grid(&[&["a", "b"], &["x", "y"], &["p", "q"]]));
}

#[test]
fn both_versions_in_a_cell_keep_their_marks_and_aren_t_added_twice() {
    let cell = |t: &str, runs: Value| json!({ "cols": ["left"], "rows": [[{ "text": t, "runs": runs }]] }).to_string();
    let b = cell("x", json!([{ "len": 1 }]));
    let o = cell("mine", json!([{ "len": 4, "bold": true }]));
    let t = cell("theirs", json!([{ "len": 6, "italic": true }]));
    let m = merge_tables(&b, &o, &t, true, "Mac").unwrap();
    assert!(m.both && m.lost.is_empty());
    let sep = " ↳ also edited on Mac: ";
    let want = cell(&format!("mine{sep}theirs"), json!([{ "len": 4, "bold": true }, { "len": sep.len() }, { "len": 6, "italic": true }]));
    assert_eq!(m.attrs, want);
    // Merged again with either version over the old base: as it was.
    for again in [&o, &t] {
        for m2 in [merge_tables(&b, &m.attrs, again, true, "Mac").unwrap(), merge_tables(&b, again, &m.attrs, true, "Mac").unwrap()] {
            assert_eq!(m2.attrs, want);
            assert!(!m2.both);
        }
    }
}

#[test]
fn a_cell_with_three_versions_holds_each() {
    let a = "one ↳ also edited on Mac: two ↳ also edited on Phone: three";
    for v in ["one", "two", "three", "two ↳ also edited on Phone: three", "one ↳ also edited on Mac: two"] {
        assert!(holds(a, v), "{v}");
    }
    assert!(!holds(a, "four") && !holds(a, "wo") && !holds("one", "one"));
}

/// A column added on both with other settings: the later's, and said.
#[test]
fn a_column_new_on_both_takes_the_later_s_settings() {
    let b = r#"{"cols":["left"],"rows":[[{"text":"a","runs":[{"len":1}]}]]}"#;
    let with = |align: &str| format!(r#"{{"cols":["left","{align}"],"rows":[[{{"text":"a","runs":[{{"len":1}}]}},{{"text":"b","runs":[{{"len":1}}]}}]]}}"#);
    for (later, want) in [(true, "right"), (false, "center")] {
        let m = merge_tables(b, &with("center"), &with("right"), later, "Mac").unwrap();
        assert_eq!((m.attrs, m.lost), (with(want), vec![Lost::Format]));
    }
}

#[test]
fn a_small_table_that_would_fill_the_memory_isn_t_merged() {
    let rows: Vec<Value> = std::iter::once(json!(vec![json!({}); 20_000])).chain(std::iter::repeat_n(json!([]), 20_000)).collect();
    let huge = json!({ "cols": [], "rows": rows }).to_string();
    let b = attrs(&grid(&[&["a"]]));
    assert!(merge_tables(&b, &b, &huge, true, "Mac").is_none());
}

#[test]
fn settings_merge_too_and_a_clash_is_the_later_s() {
    let t = |cols: [&str; 2], more: &str, w: &str| format!(r#"{{"cols":["{}","{}"],"rows":[[{{"text":"a","runs":[{{"len":1}}]}},{{"text":"{w}","runs":[{{"len":1}}]}}]]{more}}}"#, cols[0], cols[1]);
    let base = t(["left", "left"], "", "b");
    let ours = t(["center", "left"], r#","header":false"#, "b");
    let theirs = t(["left", "right"], r#","widths":[90.0,200.5]"#, "c");
    let m = merge_tables(&base, &ours, &theirs, true, "Mac").unwrap();
    assert_eq!(m.attrs, t(["center", "right"], r#","header":false,"widths":[90.0,200.5]"#, "c"), "as the store writes it");
    assert!(m.lost.is_empty());
    let other = t(["right", "left"], "", "b");
    let m = merge_tables(&base, &ours, &other, true, "Mac").unwrap();
    assert_eq!((m.attrs, m.lost), (t(["right", "left"], r#","header":false"#, "b"), vec![Lost::Format]));
    let m = merge_tables(&base, &ours, &other, false, "Mac").unwrap();
    assert_eq!(m.attrs, ours);
}

#[test]
fn a_row_moved_on_both_goes_where_the_later_put_it() {
    let b: &[&[&str]] = &[&["one"], &["two"], &["three"], &["four"]];
    let o = attrs(&grid(&[&["four"], &["one"], &["two"], &["three"]]));
    let t = attrs(&grid(&[&["one"], &["four"], &["two"], &["three"]]));
    let m = merge_tables(&attrs(&grid(b)), &o, &t, true, "Mac").unwrap();
    assert_eq!((words(&m.attrs), m.lost), (words(&t), vec![Lost::Place]));
    let m = merge_tables(&attrs(&grid(b)), &o, &t, false, "Mac").unwrap();
    assert_eq!(words(&m.attrs), words(&o));
}

#[test]
fn what_isn_t_a_table_isn_t_read_and_odd_runs_don_t_panic() {
    let ok = attrs(&grid(&[&["a"]]));
    for bad in ["", "[]", "{", r#"{"rows":3}"#, r#"{"rows":[3]}"#, r#"{"rows":[["a"]]}"#] {
        assert!(merge_tables(&ok, bad, &ok, true, "Mac").is_none(), "{bad}");
    }
    let odd = |t: &str| format!(r#"{{"cols":[],"rows":[[],[{{"text":"{t}","runs":[{{"len":{m}}},{{"len":{m}}},{{}}]}}]]}}"#, m = u64::MAX);
    let m = merge_tables(&odd("a"), &odd("é"), &odd("好"), true, "Mac").unwrap();
    assert!(words(&m.attrs)[1][0].contains('é') && words(&m.attrs)[1][0].contains('好'));
    // No rows at all.
    merge_tables("{}", "{}", "{}", true, "Mac").unwrap();
}

/// Random edits on both sides: every word typed is in the merged table,
/// a word nobody touched is there, and merging with an unchanged side
/// gives the other exactly.
#[test]
fn no_words_are_lost_whatever_the_edits() {
    let mut x: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut rand = move |n: usize| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x % n as u64) as usize
    };
    let mut typed = 0;
    // Few different words, so rows and columns look alike.
    let common = ["", "yes", "no", "3", "a longer cell"];
    for case in 0..3000 {
        let (r, c) = (1 + rand(5), 1 + rand(4));
        let base: Vec<Vec<String>> =
            (0..r).map(|_| (0..c).map(|_| if rand(3) == 0 { common[rand(common.len())].into() } else { typed += 1; format!("w{typed}.") }).collect()).collect();
        let mut edit = |g: &mut Vec<Vec<String>>| {
            for _ in 0..rand(5) {
                let (r, c) = (g.len(), g[0].len());
                match rand(9) {
                    0 => g.insert(rand(r + 1), vec![String::new(); c]),
                    1 => {
                        let at = rand(c + 1);
                        g.iter_mut().for_each(|x| x.insert(at, String::new()));
                    }
                    2 if r > 1 => drop(g.remove(rand(r))),
                    3 if c > 1 => {
                        let at = rand(c);
                        g.iter_mut().for_each(|x| drop(x.remove(at)));
                    }
                    4 => g.swap(rand(r), rand(r)),
                    5 => {
                        let (a, b) = (rand(c), rand(c));
                        g.iter_mut().for_each(|x| x.swap(a, b));
                    }
                    _ => {
                        typed += 1;
                        let cell = &mut g[rand(r)][rand(c)];
                        *cell = if rand(3) == 0 { format!("{cell}w{typed}.") } else { format!("w{typed}.") };
                    }
                }
            }
        };
        let (mut ours, mut theirs) = (base.clone(), base.clone());
        edit(&mut ours);
        edit(&mut theirs);
        let (b, o, t) = (attrs(&base), attrs(&ours), attrs(&theirs));
        let merge = |b: &str, o: &str, t: &str| words(&merge_tables(b, o, t, case % 2 == 0, "Mac").unwrap().attrs);
        assert_eq!(merge(&b, &o, &b), ours, "case {case}: only ours changed\n{base:?}");
        assert_eq!(merge(&b, &b, &t), theirs, "case {case}: only theirs changed\n{base:?}");
        let tokens = |g: &[Vec<String>]| -> std::collections::HashSet<String> { g.iter().flatten().flat_map(|c| c.split_inclusive('.')).filter(|w| w.starts_with('w')).map(str::to_string).collect() };
        let (was, a, z) = (tokens(&base), tokens(&ours), tokens(&theirs));
        for got in [merge(&b, &o, &t), merge(&b, &t, &o)] {
            let all: String = got.iter().flatten().cloned().collect();
            for w in a.union(&z).filter(|w| !was.contains(*w) || (a.contains(*w) && z.contains(*w))) {
                assert!(all.contains(w.as_str()), "case {case}: lost {w}\nbase {base:?}\nours {ours:?}\ntheirs {theirs:?}\ngot {got:?}");
            }
            assert!(got.iter().all(|r| r.len() == got[0].len()), "case {case}: a ragged table");
        }
    }
}

/// A big table edited on both sides merges in a moment.
#[test]
fn a_big_table_merges_quickly() {
    let base: Vec<Vec<String>> = (0..1500).map(|r| (0..6).map(|c| format!("row {r} cell {c}")).collect()).collect();
    let (mut ours, mut theirs) = (base.clone(), base.clone());
    ours.iter_mut().for_each(|r| r.insert(0, "new".into()));
    ours[3][2] = "mine".into();
    ours.remove(1400);
    theirs[1490][5] = "theirs".into();
    theirs.insert(2, vec!["x".into(); 6]);
    let start = std::time::Instant::now();
    let m = merge_tables(&attrs(&base), &attrs(&ours), &attrs(&theirs), true, "Mac").unwrap();
    println!("1,500 rows merged in {:?}", start.elapsed());
    // Comparing every row with every other took 43 s here.
    assert!(start.elapsed().as_secs() < 15, "{:?}", start.elapsed());
    let got = words(&m.attrs);
    assert_eq!((got.len(), got[0].len(), m.both), (1500, 7, false));
    assert!(got.iter().flatten().any(|c| c == "mine") && got.iter().flatten().any(|c| c == "theirs"));
}
