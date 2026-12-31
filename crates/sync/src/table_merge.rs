//! Three-way merge of one table, cell by cell. A table is one block whose
//! cells are in its `attrs_json`; merged whole, one side's words would go.
//!
//! Rows and columns have no ids, so each side's are first matched to the
//! base's by what's in them (`matched`). Then, as for a note's blocks:
//! - a cell changed on one side only: that side's;
//! - a row or column gone on one side: gone, unless the other side
//!   changed a cell in it (an edit never loses to a delete);
//! - new on either side: kept, ours first at the same spot; the very same
//!   row or column added on both: once;
//! - moved on both sides to different places, and formatting changed on
//!   both: the later wins, and it's reported;
//! - a cell's words changed on both sides: both versions in that cell,
//!   "ours ↳ also edited on <device>: theirs".
//!
//! Every cell whose words a side changed from its match in the base is in
//! a row and a column that stay, and goes into the merged cell. A row
//! replaced by one much like it can't be told from that row edited: the
//! other side's edits of the old row go into it.

use crate::merge::{Lost, marker, merge_with_losses, styles};
use learning_skills_store::BlockRow;
use serde_json::{Map, Value, json};
use std::collections::HashMap;

/// A merged table.
pub(crate) struct Merged {
    pub attrs: String,
    /// A cell has both versions in it.
    pub both: bool,
    /// What the earlier side lost by clock.
    pub lost: Vec<Lost>,
}

struct Grid {
    aligns: Vec<Value>,
    widths: Option<Vec<Value>>,
    rows: Vec<Vec<Value>>,
    /// Everything else in the attrs (`header`, `anchor`).
    rest: Map<String, Value>,
}

fn blank_cell() -> Value {
    json!({ "text": "", "runs": [] })
}

fn text(cell: &Value) -> &str {
    cell.get("text").and_then(Value::as_str).unwrap_or("")
}

fn blank(cell: &Value) -> bool {
    text(cell).trim().is_empty()
}

impl Grid {
    /// `None`: not a table we read.
    fn read(attrs: &str) -> Option<Grid> {
        let Value::Object(mut rest) = serde_json::from_str(attrs).ok()? else { return None };
        let mut array = |key: &str| match rest.shift_remove(key) {
            None => Some(None),
            Some(Value::Array(a)) => Some(Some(a)),
            Some(_) => None,
        };
        let mut aligns = array("cols")?.unwrap_or_default();
        let mut widths = array("widths")?;
        let mut rows = Vec::new();
        for r in array("rows")?.unwrap_or_default() {
            let Value::Array(cells) = r else { return None };
            if !cells.iter().all(Value::is_object) {
                return None;
            }
            rows.push(cells);
        }
        // Every row as long as the longest.
        let cols = rows.iter().map(Vec::len).max().unwrap_or(0).max(aligns.len());
        if rows.len().max(cols) > MOST_LINES || rows.len().saturating_mul(cols) > MOST_CELLS {
            return None;
        }
        aligns.resize(cols, json!("left"));
        rows.iter_mut().for_each(|r| r.resize(cols, blank_cell()));
        if let Some(w) = &mut widths {
            w.resize(cols, json!(120.));
        }
        Some(Grid { aligns, widths, rows, rest })
    }

    /// As `store` writes it: the same keys in the same order.
    fn write(self) -> String {
        let mut m = Map::new();
        m.insert("cols".into(), self.aligns.into());
        m.insert("rows".into(), self.rows.into());
        let mut rest = self.rest;
        if let Some(h) = rest.shift_remove("header") {
            m.insert("header".into(), h);
        }
        if let Some(w) = self.widths {
            m.insert("widths".into(), w.into());
        }
        m.extend(rest);
        Value::Object(m).to_string()
    }

    fn cols(&self) -> usize {
        self.aligns.len()
    }
}

fn runs_text(cell: &Value) -> String {
    match cell.get("runs") {
        Some(Value::Array(a)) if a.is_empty() => String::new(),
        Some(r) => r.to_string(),
        None => String::new(),
    }
}

/// The same words with the same marks, however the runs are split.
fn same(a: &Value, b: &Value) -> bool {
    a == b || (text(a) == text(b) && styles(&runs_text(a), text(a).len()) == styles(&runs_text(b), text(b).len()))
}

/// The cell's runs, covering its text exactly.
fn runs_over(cell: &Value) -> Vec<Value> {
    let len = text(cell).len() as u64;
    if let Some(Value::Array(runs)) = cell.get("runs") {
        let sum = runs.iter().try_fold(0u64, |n, r| n.checked_add(r.get("len")?.as_u64()?));
        if sum == Some(len) {
            return runs.clone();
        }
    }
    if len == 0 { Vec::new() } else { vec![json!({ "len": len })] }
}

/// `a` with `between` and `b` after it.
fn joined(a: &Value, between: &str, b: &Value) -> Value {
    let mut runs = runs_over(a);
    runs.push(json!({ "len": between.len() }));
    runs.extend(runs_over(b));
    let mut out = a.clone();
    out["text"] = format!("{}{between}{}", text(a), text(b)).into();
    out["runs"] = runs.into();
    out
}

/// The table with an "also edited" marker in front of its first cell.
pub(crate) fn mark_first_cell(attrs: &str, marker: &str) -> Option<String> {
    let mut g = Grid::read(attrs)?;
    let first = g.rows.first_mut()?.first_mut()?;
    *first = joined(&blank_cell(), marker, first);
    Some(g.write())
}

/// `a` is an earlier clash with `b` as one of its versions: `b`'s words
/// are in it already.
fn holds(a: &str, b: &str) -> bool {
    let sep = marker("");
    let sep = format!(" {}", sep.trim_end_matches(": "));
    if a.split(&sep).skip(1).any(|v| v.strip_suffix(b).is_some_and(|front| front.ends_with(": "))) {
        return true;
    }
    a.strip_prefix(b).is_some_and(|rest| rest.starts_with(&sep)) || a.strip_suffix(b).is_some_and(|front| front.ends_with(": ") && front.contains(&sep))
}

/// How alike two lines (rows or columns) are, from 0 to 1000 (the same
/// words), over the pairs of their cells. Words weigh more than blanks.
fn alike<'a>(pairs: impl Iterator<Item = (&'a str, &'a str)>) -> u32 {
    let (mut got, mut of) = (0u64, 0u64);
    for (a, b) in pairs {
        let weight = if a.is_empty() && b.is_empty() { 1 } else { 10 };
        of += weight * 1000;
        got += weight * u64::from(words_alike(a, b));
    }
    (got * 1000).checked_div(of).unwrap_or(0) as u32
}

/// 1000: equal; less by how much of the longer the two share at their
/// start and end; 0 under two fifths.
fn words_alike(a: &str, b: &str) -> u32 {
    if a == b {
        return 1000;
    }
    let (short, long) = (a.len().min(b.len()), a.len().max(b.len()));
    let front = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count();
    let back = a.bytes().rev().zip(b.bytes().rev()).take(short - front).take_while(|(x, y)| x == y).count();
    let part = ((front + back) * 1000 / long) as u32;
    if part < 400 { 0 } else { part * 9 / 10 }
}

/// A table of more cells than this isn't merged by cell: rows of uneven
/// length are filled up, so a few bytes could ask for all the memory.
const MOST_CELLS: usize = 1_000_000;

/// Nor one with more rows or columns than this: placing them takes the
/// square of it.
const MOST_LINES: usize = 10_000;

/// More pairs of lines than this aren't compared one by one.
const MOST_PAIRS: usize = 1_000_000;

/// Which of a side's `m` lines each of the base's `n` lines is, by how
/// alike they are (`score`, up to 1000): first the lines with the same
/// words found once on each side (`keys`, `None`: don't look), then,
/// between those, the best run in the same order, then lines moved
/// elsewhere, then, between two matched lines, as many left on both
/// sides: each is the other, rewritten.
fn matched(n: usize, m: usize, keys: Option<(&[String], &[String])>, score: impl Fn(usize, usize) -> u32) -> Vec<Option<usize>> {
    let mut out: Vec<Option<usize>> = vec![None; n];
    let mut used = vec![false; m];
    let mut anchors = Vec::new();
    if let Some((b, s)) = keys {
        let once = |k: &[String]| -> HashMap<String, Option<usize>> {
            let mut at: HashMap<String, Option<usize>> = HashMap::new();
            for (i, k) in k.iter().enumerate().filter(|(_, k)| !k.is_empty()) {
                at.entry(k.clone()).and_modify(|x| *x = None).or_insert(Some(i));
            }
            at
        };
        let (in_b, in_s) = (once(b), once(s));
        for (i, k) in b.iter().enumerate() {
            if in_b.get(k) == Some(&Some(i))
                && let Some(&Some(j)) = in_s.get(k)
            {
                out[i] = Some(j);
                used[j] = true;
                anchors.push((i, j));
            }
        }
    }
    // Between the ones in order; the rest of them moved.
    let (mut i0, mut j0) = (0, 0);
    for (i1, j1) in in_order(&anchors).into_iter().chain(std::iter::once((n, m))) {
        let is: Vec<usize> = (i0..i1).filter(|&i| out[i].is_none()).collect();
        let js: Vec<usize> = (j0..j1).filter(|&j| !used[j]).collect();
        for (i, j) in aligned(&is, &js, &score) {
            out[i] = Some(j);
            used[j] = true;
        }
        (i0, j0) = (i1 + 1, j1 + 1);
    }
    // Moved: the most alike first.
    let is: Vec<usize> = (0..n).filter(|&i| out[i].is_none()).collect();
    let js: Vec<usize> = (0..m).filter(|&j| !used[j]).collect();
    if is.len().saturating_mul(js.len()) <= MOST_PAIRS {
        let mut rest: Vec<(std::cmp::Reverse<u32>, usize, usize)> = Vec::new();
        for &i in &is {
            rest.extend(js.iter().map(|&j| (std::cmp::Reverse(score(i, j)), i, j)).filter(|x| x.0.0 >= 600));
        }
        rest.sort();
        for (_, i, j) in rest {
            if out[i].is_none() && !used[j] {
                out[i] = Some(j);
                used[j] = true;
            }
        }
    }
    // Rewritten in place.
    let mut i = 0;
    while i < n {
        if out[i].is_some() {
            i += 1;
            continue;
        }
        let gap = (i..n).take_while(|&k| out[k].is_none()).count();
        let from = if i == 0 { 0 } else { out[i - 1].map_or(0, |j| j + 1) };
        let free: Vec<usize> = (from..m).take_while(|&j| !used[j]).collect();
        if free.len() == gap {
            for (k, j) in free.into_iter().enumerate() {
                out[i + k] = Some(j);
            }
        }
        i += gap;
    }
    out
}

/// The longest run of `pairs` (sorted by the first) whose second also
/// goes up.
fn in_order(pairs: &[(usize, usize)]) -> Vec<(usize, usize)> {
    // The pair that ends the best run of each length, and the one before
    // each pair.
    let mut ends: Vec<usize> = Vec::new();
    let mut before: Vec<Option<usize>> = Vec::with_capacity(pairs.len());
    for (k, p) in pairs.iter().enumerate() {
        let len = ends.partition_point(|&e| pairs[e].1 < p.1);
        before.push(len.checked_sub(1).map(|l| ends[l]));
        if len == ends.len() { ends.push(k) } else { ends[len] = k }
    }
    let mut out = Vec::new();
    let mut at = ends.last().copied();
    while let Some(k) = at {
        out.push(pairs[k]);
        at = before[k];
    }
    out.reverse();
    out
}

/// The base's lines `is` paired with the side's `js`, in order, as alike
/// as can be.
fn aligned(is: &[usize], js: &[usize], score: &impl Fn(usize, usize) -> u32) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let (mut is, mut js) = (is, js);
    // The same lines at the start and the end need no search.
    while let (Some((&i, ri)), Some((&j, rj))) = (is.split_first(), js.split_first())
        && score(i, j) == 1000
    {
        out.push((i, j));
        (is, js) = (ri, rj);
    }
    while let (Some((&i, ri)), Some((&j, rj))) = (is.split_last(), js.split_last())
        && score(i, j) == 1000
    {
        out.push((i, j));
        (is, js) = (ri, rj);
    }
    let (rows, cols) = (is.len(), js.len());
    if rows == 0 || cols == 0 || rows.saturating_mul(cols) > MOST_PAIRS {
        return out;
    }
    // An unchanged line counts for three edited ones: two lines that
    // changed places are a move, not two edits. Among equals, the same
    // place.
    let gains: Vec<u64> = (0..rows * cols)
        .map(|k| {
            let (i, j) = (is[k / cols], js[k % cols]);
            match u64::from(score(i, j)) {
                0..300 => 0,
                1000 => 3_000_000 * 4096 + u64::from(i == j),
                s => s * s * 4096 + u64::from(i == j),
            }
        })
        .collect();
    let width = cols + 1;
    let mut best = vec![0u64; (rows + 1) * width];
    for i in (0..rows).rev() {
        for j in (0..cols).rev() {
            let g = gains[i * cols + j];
            let skip = best[(i + 1) * width + j].max(best[i * width + j + 1]);
            best[i * width + j] = if g > 0 { skip.max(g + best[(i + 1) * width + j + 1]) } else { skip };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < rows && j < cols {
        let g = gains[i * cols + j];
        if g > 0 && best[i * width + j] == g + best[(i + 1) * width + j + 1] {
            out.push((is[i], js[j]));
            i += 1;
            j += 1;
        } else if best[(i + 1) * width + j] >= best[i * width + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

/// Which of the side's rows and columns the base's are.
fn match_side(base: &Grid, side: &Grid) -> (Vec<Option<usize>>, Vec<Option<usize>>) {
    fn words(g: &Grid) -> Vec<Vec<&str>> {
        g.rows.iter().map(|r| r.iter().map(text).collect()).collect()
    }
    let (b, s) = (words(base), words(side));
    // A column's words in order, to compare columns before the rows are
    // matched.
    let sorted = |g: &[Vec<&str>], cols: usize| -> Vec<Vec<String>> {
        (0..cols)
            .map(|c| {
                let mut v: Vec<String> = g.iter().map(|r| r[c].to_string()).filter(|t| !t.is_empty()).collect();
                v.sort();
                v
            })
            .collect()
    };
    let (b_sorted, s_sorted) = (sorted(&b, base.cols()), sorted(&s, side.cols()));
    // How many of the words two columns share, wherever they are.
    let shared = |x: &[String], y: &[String]| -> u32 {
        let (mut i, mut j, mut n) = (0, 0, 0usize);
        while i < x.len() && j < y.len() {
            match x[i].cmp(&y[j]) {
                std::cmp::Ordering::Equal => (i, j, n) = (i + 1, j + 1, n + 1),
                std::cmp::Ordering::Less => i += 1,
                std::cmp::Ordering::Greater => j += 1,
            }
        }
        // Never "the same" for two columns that may differ in order.
        (n * 999).checked_div(x.len().max(y.len())).unwrap_or(0) as u32
    };
    // The same words at the top: the same column, whatever changed below.
    let headed = |i: usize, j: usize| match (b.first(), s.first()) {
        (Some(x), Some(y)) if x[i] == y[j] && !x[i].trim().is_empty() => 800,
        _ => 0,
    };
    let mut cols = matched(base.cols(), side.cols(), None, |i, j| {
        let in_place = if b.len() == s.len() { alike(b.iter().zip(&s).map(|(x, y)| (x[i], y[j]))) } else { 0 };
        in_place.max(shared(&b_sorted[i], &s_sorted[j])).max(headed(i, j))
    });
    let row_score = |cols: &[Option<usize>], i: usize, j: usize| alike(cols.iter().enumerate().filter_map(|(c, k)| k.map(|k| (b[i][c], s[j][k]))));
    let match_rows = |cols: &[Option<usize>]| {
        let pairs: Vec<(usize, usize)> = cols.iter().enumerate().filter_map(|(c, k)| k.map(|k| (c, k))).collect();
        let key = |cells: Vec<&str>| if cells.iter().all(|c| c.trim().is_empty()) { String::new() } else { cells.join("\u{1f}") };
        let b_keys: Vec<String> = b.iter().map(|r| key(pairs.iter().map(|p| r[p.0]).collect())).collect();
        let s_keys: Vec<String> = s.iter().map(|r| key(pairs.iter().map(|p| r[p.1]).collect())).collect();
        matched(b.len(), s.len(), Some((&b_keys[..], &s_keys[..])), |i, j| row_score(cols, i, j))
    };
    let rows = match_rows(&cols);
    // Once more, now that the rows are known.
    cols = matched(base.cols(), side.cols(), None, |i, j| {
        alike(rows.iter().enumerate().filter_map(|(r, k)| k.map(|k| (b[r][i], s[k][j])))).max(headed(i, j))
    });
    let rows = match_rows(&cols);
    (rows, cols)
}

/// A row or a column of the merged table: where it is on each side.
#[derive(Clone, Copy, Default)]
struct Line {
    b: Option<usize>,
    o: Option<usize>,
    t: Option<usize>,
}

/// The base's lines, then ours that are new, then theirs that are; the
/// very same new line on both sides (`alike`) is one.
fn lines(o: &[Option<usize>], n_o: usize, t: &[Option<usize>], n_t: usize, alike: impl Fn(usize, usize) -> bool) -> Vec<Line> {
    let mut out: Vec<Line> = o.iter().zip(t).enumerate().map(|(b, (&o, &t))| Line { b: Some(b), o, t }).collect();
    let new = |map: &[Option<usize>], n: usize| -> Vec<usize> {
        let had: std::collections::HashSet<usize> = map.iter().flatten().copied().collect();
        (0..n).filter(|i| !had.contains(i)).collect()
    };
    let mut theirs = new(t, n_t);
    for i in new(o, n_o) {
        let twin = theirs.iter().position(|&j| alike(i, j)).map(|k| theirs.remove(k));
        out.push(Line { b: None, o: Some(i), t: twin });
    }
    out.extend(theirs.into_iter().map(|j| Line { b: None, o: None, t: Some(j) }));
    out
}

/// The kept lines in their merged order, by the rules a note's blocks are
/// placed by (`merge_with_losses`, given a block per line); and whether
/// one was moved on both sides to different places.
fn placed(lines: &[Line], keep: &[bool], theirs_later: bool) -> (Vec<Line>, bool) {
    // A line one side dropped and that stays reads as edited there.
    let rows = |at: fn(&Line) -> Option<usize>, base: bool| -> Vec<BlockRow> {
        let mut here: Vec<(usize, usize)> = lines.iter().enumerate().filter_map(|(id, l)| at(l).map(|p| (p, id))).collect();
        here.sort();
        here.into_iter()
            .map(|(p, id)| {
                let l = &lines[id];
                let edited = !base && l.b.is_some() && keep[id] && (l.o.is_none() || l.t.is_none());
                (id as i64, None, p as i64, "Text".into(), if edited { "edited".into() } else { String::new() }, String::new(), String::new(), 0)
            })
            .collect()
    };
    let (ours, theirs) = if theirs_later { ("1", "2") } else { ("2", "1") };
    let (out, _, lost) = merge_with_losses(&rows(|l| l.b, true), &rows(|l| l.o, false), &rows(|l| l.t, false), ours, theirs, "");
    (out.iter().map(|r| lines[r.0 as usize]).collect(), !lost.is_empty())
}

/// One value changed on either side, neither or both: on both, the later
/// (`true`: the earlier is lost).
pub(crate) fn later_of<T: PartialEq + Clone>(b: &T, o: &T, t: &T, theirs_later: bool) -> (T, bool) {
    if o == b || o == t {
        (t.clone(), false)
    } else if t == b {
        (o.clone(), false)
    } else {
        (if theirs_later { t.clone() } else { o.clone() }, true)
    }
}

/// The three tables merged. `None`: one of them isn't a table we read.
pub(crate) fn merge_tables(base: &str, ours: &str, theirs: &str, theirs_later: bool, device: &str) -> Option<Merged> {
    let (b, o, t) = (Grid::read(base)?, Grid::read(ours)?, Grid::read(theirs)?);
    let (rows_o, cols_o) = match_side(&b, &o);
    let (rows_t, cols_t) = match_side(&b, &t);

    let row_pairs: Vec<(usize, usize)> = rows_o.iter().zip(&rows_t).filter_map(|(o, t)| Some(((*o)?, (*t)?))).collect();
    let cols = lines(&cols_o, o.cols(), &cols_t, t.cols(), |i, j| {
        row_pairs.iter().all(|&(x, y)| same(&o.rows[x][i], &t.rows[y][j])) && row_pairs.iter().any(|&(x, _)| !blank(&o.rows[x][i]))
    });
    let rows = lines(&rows_o, o.rows.len(), &rows_t, t.rows.len(), |i, j| {
        let mut words = false;
        cols.iter().all(|c| match (c.o.map(|c| &o.rows[i][c]), c.t.map(|c| &t.rows[j][c])) {
            (Some(x), Some(y)) => {
                words |= !blank(x);
                same(x, y)
            }
            (Some(x), None) | (None, Some(x)) => blank(x),
            (None, None) => true,
        }) && words
    });

    if rows.len().saturating_mul(cols.len()) > MOST_CELLS {
        return None;
    }

    // A side's cell that isn't the base's: another version of its cell,
    // or words where the base had no cell.
    let changed = |side: &Grid, r: (Option<usize>, Option<usize>), c: (Option<usize>, Option<usize>)| -> bool {
        let (Some(sr), Some(sc)) = (r.1, c.1) else { return false };
        let cell = &side.rows[sr][sc];
        match (r.0, c.0) {
            (Some(br), Some(bc)) => !same(cell, &b.rows[br][bc]),
            _ => !blank(cell),
        }
    };
    let stays = |l: &Line, others: &[Line], cell: &dyn Fn(&Grid, &Line, &Line, bool) -> bool| -> bool {
        match (l.b, l.o, l.t) {
            (None, ..) | (_, Some(_), Some(_)) => true,
            (_, Some(_), None) => others.iter().any(|x| cell(&o, l, x, true)),
            (_, None, Some(_)) => others.iter().any(|x| cell(&t, l, x, false)),
            (_, None, None) => false,
        }
    };
    let on = |l: &Line, ours: bool| (l.b, if ours { l.o } else { l.t });
    let keep_rows: Vec<bool> = rows.iter().map(|l| stays(l, &cols, &|g, l, x, ours| changed(g, on(l, ours), on(x, ours)))).collect();
    let keep_cols: Vec<bool> = cols.iter().map(|l| stays(l, &rows, &|g, l, x, ours| changed(g, on(x, ours), on(l, ours)))).collect();
    let (rows, rows_moved) = placed(&rows, &keep_rows, theirs_later);
    let (cols, cols_moved) = placed(&cols, &keep_cols, theirs_later);

    let (mut format, mut both) = (false, false);
    let sep = format!(" {}", marker(device));
    let mut cell_of = |r: &Line, c: &Line| -> Value {
        let at = |g: &Grid, r: Option<usize>, c: Option<usize>| Some(g.rows[r?][c?].clone());
        let (bc, oc, tc) = (at(&b, r.b, c.b), at(&o, r.o, c.o), at(&t, r.t, c.t));
        let (oc, tc) = match (oc, tc) {
            (Some(oc), Some(tc)) => (oc, tc),
            (Some(x), None) | (None, Some(x)) => return x,
            (None, None) => return bc.unwrap_or_else(blank_cell),
        };
        let is_base = |x: &Value| bc.as_ref().is_some_and(|b| same(x, b));
        if is_base(&oc) || same(&oc, &tc) {
            return tc;
        }
        if is_base(&tc) {
            return oc;
        }
        if text(&oc) == text(&tc) {
            format = true;
            return if theirs_later { tc } else { oc };
        }
        // Emptied on one side, written in on the other: the words stay.
        if blank(&oc) || holds(text(&tc), text(&oc)) {
            return tc;
        }
        if blank(&tc) || holds(text(&oc), text(&tc)) {
            return oc;
        }
        both = true;
        joined(&oc, &sep, &tc)
    };
    let cells: Vec<Vec<Value>> = rows.iter().map(|r| cols.iter().map(|c| cell_of(r, c)).collect()).collect();

    // A column's own settings; `None` where a side doesn't have it.
    let mut setting = |c: &Line, of: &dyn Fn(&Grid, usize) -> Option<Value>| -> Option<Value> {
        match (c.o, c.t) {
            (Some(i), Some(j)) => {
                let (oc, tc) = (of(&o, i), of(&t, j));
                let (v, lost) = match c.b {
                    Some(k) => later_of(&of(&b, k), &oc, &tc, theirs_later),
                    // New on both.
                    None => (if theirs_later { tc.clone() } else { oc.clone() }, oc != tc),
                };
                format |= lost;
                v
            }
            (Some(i), None) => of(&o, i),
            (None, Some(j)) => of(&t, j),
            (None, None) => c.b.and_then(|k| of(&b, k)),
        }
    };
    let aligns = cols.iter().map(|c| setting(c, &|g, i| g.aligns.get(i).cloned()).unwrap_or_else(|| json!("left"))).collect();
    let (with_widths, _) = later_of(&b.widths.is_some(), &o.widths.is_some(), &t.widths.is_some(), theirs_later);
    let widths = with_widths.then(|| cols.iter().map(|c| setting(c, &|g, i| g.widths.as_ref()?.get(i).cloned()).unwrap_or_else(|| json!(120.))).collect());

    let mut rest = Map::new();
    let keys: Vec<&String> = b.rest.keys().chain(o.rest.keys()).chain(t.rest.keys()).collect();
    for k in keys {
        if !rest.contains_key(k) {
            let (v, lost) = later_of(&b.rest.get(k), &o.rest.get(k), &t.rest.get(k), theirs_later);
            format |= lost;
            if let Some(v) = v {
                rest.insert(k.clone(), v.clone());
            }
        }
    }

    let mut lost = Vec::new();
    if format {
        lost.push(Lost::Format);
    }
    if rows_moved || cols_moved {
        lost.push(Lost::Place);
    }
    Some(Merged { attrs: Grid { aligns, widths, rows: cells, rest }.write(), both, lost })
}

#[cfg(test)]
#[path = "table_merge_tests.rs"]
mod tests;
