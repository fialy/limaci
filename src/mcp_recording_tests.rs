//! The AI's edits of a note with a recording that isn't finished: one that
//! runs here, one cut off, or one running on another device. In the note
//! all three are a recording block without a file. The AI's words go in
//! and the block stays, with its id: a recording ends when its block goes.

use super::{Ctx, apply};
use learning_skills_core::{Block, BlockId, BlockKind, DocId, Library, RichText};
use serde_json::{Value, json};

const REC: BlockId = BlockId(102);

fn block(id: u64, kind: BlockKind, s: &str) -> Block {
    Block { text: RichText::plain(s), ..Block::new(BlockId(id), kind) }
}

fn audio(id: u64, src: &str, name: &str) -> Block {
    block(id, BlockKind::Audio { src: src.into(), duration_s: if src.is_empty() { 0. } else { 3. } }, name)
}

fn text(id: u64, s: &str) -> Block {
    block(id, BlockKind::Text, s)
}

fn lib_with(blocks: Vec<Block>) -> (Library, DocId) {
    let mut lib = Library::new();
    let id = lib.create_note("Note", None).unwrap();
    lib.get_mut(id).unwrap().blocks = blocks;
    (lib, id)
}

/// "one", a recording not finished, "two".
fn note(name: &str) -> (Library, DocId) {
    lib_with(vec![text(101, "one"), audio(102, "", name), text(103, "two")])
}

fn run(lib: &mut Library, tool: &str, args: Value) -> Result<String, String> {
    let assets = std::env::temp_dir().join("lsk-ai-recording-none");
    apply(lib, &Ctx { assets: &assets, web_ok: false }, &Default::default(), tool, &args).map(|p| super::text_only(&p))
}

fn write(lib: &mut Library, id: DocId, md: &str) -> Result<String, String> {
    run(lib, "write_note", json!({ "id_or_slug": id.0.to_string(), "markdown": md }))
}

fn read(lib: &mut Library, id: DocId) {
    run(lib, "read_note", json!({ "id_or_slug": id.0.to_string() })).unwrap();
}

/// The recording `REC` ends, as `b.m4a`.
fn ends(lib: &mut Library, id: DocId) {
    let b = lib.get_mut(id).unwrap().blocks.iter_mut().find(|b| b.id == REC).unwrap();
    *b = audio(102, "b.m4a", "Recording, today");
}

/// The note as lines: a recording as its id and file.
fn lines(lib: &Library, id: DocId) -> Vec<String> {
    let line = |b: &Block| match &b.kind {
        BlockKind::Audio { src, .. } => format!("rec {} {src}", b.id.0),
        _ => b.text.text.clone(),
    };
    lib.get(id).unwrap().blocks.iter().map(line).collect()
}

const LINE: &str = "<!-- audio:  (0.0s) -->";

/// Written without its line (the AI read the note before the recording
/// started, or left it out), with it, or with it moved.
#[test]
fn write_note_keeps_a_recording_that_is_not_finished() {
    for name in ["", "Talk"] {
        let line = learning_skills_core::format::markdown::audio_line("", 0., name);
        for (md, want) in [
            ("one\n\ntwo".to_string(), vec!["one", "rec 102 ", "two"]),
            ("one, edited\n\ntwo\n\nthree".into(), vec!["one, edited", "rec 102 ", "two", "three"]),
            ("- a whole\n- new\n\n# body".into(), vec!["rec 102 ", "a whole", "new", "body"]),
            (String::new(), vec!["rec 102 "]),
            (format!("one\n\n{line}\n\ntwo, edited"), vec!["one", "rec 102 ", "two, edited"]),
            (format!("one\n\ntwo\n\n{line}"), vec!["one", "two", "rec 102 "]),
            (format!("{line}\n\nall\n\nnew"), vec!["rec 102 ", "all", "new"]),
        ] {
            let (mut lib, id) = note(name);
            let said = write(&mut lib, id, &md).unwrap();
            assert_eq!(lines(&lib, id), want, "{md:?}");
            let kept = lib.get(id).unwrap().blocks.iter().find(|b| b.id == REC).unwrap().clone();
            assert_eq!(kept, audio(102, "", name), "{md:?}: as it was");
            assert_eq!(said.contains(super::KEPT_RECORDING), !md.contains(&line), "the AI is told: {said}");
        }
    }
}

/// Its name is given when it ends, so one the AI gives it now isn't taken,
/// and the AI is told.
#[test]
fn write_note_does_not_rename_one() {
    let (mut lib, id) = note("Talk");
    let said = write(&mut lib, id, "one\n\n<!-- audio:  (0.0s): Other -->\n\ntwo").unwrap();
    assert!(said.contains(super::KEPT_RECORDING), "{said}");
    assert_eq!(lib.get(id).unwrap().blocks[1], audio(102, "", "Talk"));
}

/// Two of them stay two, in order, and the other blocks keep their ids.
#[test]
fn write_note_keeps_every_one_and_the_other_blocks_ids() {
    let (mut lib, id) = lib_with(vec![text(101, "one"), audio(102, "", ""), audio(103, "", ""), text(104, "two")]);
    write(&mut lib, id, "one\n\ntwo\n\nthree").unwrap();
    assert_eq!(lines(&lib, id), ["one", "rec 102 ", "rec 103 ", "two", "three"]);
    let ids: Vec<u64> = lib.get(id).unwrap().blocks.iter().map(|b| b.id.0).collect();
    assert_eq!((ids[0], ids[3]), (101, 104));
}

/// A finished recording moved to its place doesn't take its id.
#[test]
fn a_finished_recording_never_takes_its_place() {
    let (mut lib, id) = lib_with(vec![audio(101, "a.m4a", ""), text(103, "one"), audio(102, "", "")]);
    write(&mut lib, id, "one\n\n<!-- audio: a.m4a (3.0s) -->").unwrap();
    let after = lines(&lib, id);
    assert!(after.contains(&"rec 102 ".to_string()), "{after:?}");
    assert_eq!(after.iter().filter(|l| l.ends_with("a.m4a")).count(), 1, "{after:?}");
}

/// Record Again keeps the old take in its block while it runs, so the
/// block looks finished: `while_recording` names it.
#[test]
fn write_note_keeps_the_block_recorded_into_again() {
    let (mut lib, id) = lib_with(vec![text(101, "one"), audio(102, "a.m4a", "Talk"), text(103, "two")]);
    super::while_recording(Some((id, REC)), || write(&mut lib, id, "one\n\ntwo")).unwrap();
    assert_eq!(lines(&lib, id), ["one", "rec 102 a.m4a", "two"]);
    // Only while it runs, and only in that note.
    read(&mut lib, id);
    super::while_recording(Some((DocId(id.0 + 1), REC)), || write(&mut lib, id, "one\n\ntwo")).unwrap();
    assert_eq!(lines(&lib, id), ["one", "two"]);
}

/// The new text goes in after it; taking it out is refused.
#[test]
fn replace_block_keeps_a_recording_that_is_not_finished() {
    let args = |id: DocId, md: &str| json!({ "id_or_slug": id.0.to_string(), "block": "102", "markdown": md });
    for md in ["new".to_string(), format!("{LINE}\n\nnew")] {
        let (mut lib, id) = note("");
        run(&mut lib, "replace_block", args(id, &md)).unwrap();
        assert_eq!(lines(&lib, id), ["one", "rec 102 ", "new", "two"], "{md:?}");
    }
    let (mut lib, id) = note("");
    let before = lib.get(id).unwrap().clone();
    let no = run(&mut lib, "replace_block", args(id, "")).unwrap_err();
    assert_eq!(no, super::RECORDING_STAYS);
    assert!(super::refusal_line(&no).is_some(), "it's in the activity list");
    assert_eq!(crate::live_steps::Why::of_error(&no), crate::live_steps::Why::Recording, "the step in the chat says why");
    assert_eq!(lib.get(id).unwrap(), &before);
    // A finished one is replaced and removed as ever.
    let (mut lib, id) = lib_with(vec![text(101, "one"), audio(102, "a.m4a", "")]);
    read(&mut lib, id);
    run(&mut lib, "replace_block", args(id, "")).unwrap();
    assert_eq!(lines(&lib, id), ["one"]);
}

/// In a quote there's no place to keep it: nothing changes.
#[test]
fn write_note_refuses_when_one_is_inside_another_block() {
    let mut quote = block(101, BlockKind::Quote, "said");
    quote.children.push(audio(102, "", ""));
    let (mut lib, id) = lib_with(vec![quote]);
    let before = lib.get(id).unwrap().clone();
    assert_eq!(write(&mut lib, id, "all new").unwrap_err(), super::RECORDING_STAYS);
    assert_eq!(lib.get(id).unwrap(), &before);
}

/// The AI read the note while it ran (a first take, or Record Again over
/// `a.m4a`), and writes it back after it ended: it stays, with its sound,
/// whatever the AI made of its line.
#[test]
fn one_that_ended_since_the_ai_read_the_note_stays() {
    for (was, line) in [("", LINE), ("a.m4a", "<!-- audio: a.m4a (3.0s) -->")] {
        for (md, want, told) in [
            (format!("one\n\n{line}\n\ntwo, edited"), vec!["one", "rec 102 b.m4a", "two, edited"], false),
            (format!("one\n\ntwo\n\n{line}"), vec!["one", "two", "rec 102 b.m4a"], false),
            ("one\n\ntwo, edited".into(), vec!["one", "rec 102 b.m4a", "two, edited"], true),
            (String::new(), vec!["rec 102 b.m4a"], true),
        ] {
            let (mut lib, id) = lib_with(vec![text(101, "one"), audio(102, was, ""), text(103, "two")]);
            read(&mut lib, id);
            ends(&mut lib, id);
            let said = write(&mut lib, id, &md).unwrap();
            assert_eq!(lines(&lib, id), want, "{was:?} {md:?}");
            assert_eq!(lib.get(id).unwrap().blocks.iter().find(|b| b.id == REC), Some(&audio(102, "b.m4a", "Recording, today")), "whole");
            assert_eq!(said.contains(super::KEPT_NEW_RECORDING), told, "{said}");
            assert!(!said.contains(super::KEPT_RECORDING), "{said}");
        }
    }
}

/// It came after the AI read the note (recorded here, or by sync), or the
/// AI never read the note.
#[test]
fn one_the_ai_never_saw_stays() {
    for reads in [true, false] {
        let _t = crate::ai_journal::Applying::new(Some(crate::ai_journal::new_turn()));
        let (mut lib, id) = lib_with(vec![text(101, "one"), text(103, "two")]);
        if reads {
            read(&mut lib, id);
        }
        lib.get_mut(id).unwrap().blocks.insert(1, audio(102, "b.m4a", "From the iPhone"));
        let said = write(&mut lib, id, "one\n\nnew\n\ntwo").unwrap();
        assert_eq!(lines(&lib, id), ["one", "rec 102 b.m4a", "new", "two"]);
        assert!(said.contains(super::KEPT_NEW_RECORDING), "{said}");
        // Read since, and left out: it goes.
        read(&mut lib, id);
        let said = write(&mut lib, id, "one\n\ntwo").unwrap();
        assert_eq!(lines(&lib, id), ["one", "two"]);
        assert!(!said.contains("recording"), "{said}");
    }
}

/// What another turn read is not what this one read.
#[test]
fn another_turns_reading_does_not_count() {
    use crate::ai_journal::{Applying, new_turn};
    let (mut lib, id) = note("");
    let (a, b) = (Some(new_turn()), Some(new_turn()));
    {
        let _t = Applying::new(a);
        read(&mut lib, id);
    }
    ends(&mut lib, id);
    {
        let _t = Applying::new(b);
        read(&mut lib, id);
    }
    let _t = Applying::new(a);
    write(&mut lib, id, "one\n\ntwo").unwrap();
    assert_eq!(lines(&lib, id), ["one", "rec 102 b.m4a", "two"]);
}

/// Two ran, one ended: each line is its own recording.
#[test]
fn the_one_that_ended_and_the_one_that_runs_keep_their_places() {
    let (mut lib, id) = lib_with(vec![audio(102, "", ""), text(101, "one"), audio(104, "", "")]);
    read(&mut lib, id);
    ends(&mut lib, id);
    write(&mut lib, id, &format!("{LINE}\n\none, edited\n\n{LINE}\n\ntwo")).unwrap();
    assert_eq!(lines(&lib, id), ["rec 102 b.m4a", "one, edited", "rec 104 ", "two"]);
}

/// The one block, read while it ran: never taken out, and its line is it.
#[test]
fn replace_block_keeps_one_that_ended_since() {
    let args = |id: DocId, md: &str| json!({ "id_or_slug": id.0.to_string(), "block": "102", "markdown": md });
    for (md, told) in [("new".to_string(), true), (format!("{LINE}\n\nnew"), false)] {
        let (mut lib, id) = note("");
        read(&mut lib, id);
        ends(&mut lib, id);
        let said = run(&mut lib, "replace_block", args(id, &md)).unwrap();
        assert_eq!(lines(&lib, id), ["one", "rec 102 b.m4a", "new", "two"], "{md:?}");
        assert_eq!(said.contains(super::KEPT_NEW_RECORDING), told, "{said}");
    }
    let (mut lib, id) = note("");
    read(&mut lib, id);
    ends(&mut lib, id);
    let before = lib.get(id).unwrap().clone();
    let no = run(&mut lib, "replace_block", args(id, "")).unwrap_err();
    assert_eq!(no, super::NEW_RECORDING_STAYS);
    assert!(super::refusal_line(&no).is_some(), "it's in the activity list");
    assert_eq!(crate::live_steps::Why::of_error(&no), crate::live_steps::Why::NewRecording);
    assert_eq!(lib.get(id).unwrap(), &before);
    // Shown it since (a search hit shows its block), it goes.
    run(&mut lib, "search", json!({ "query": "Recording, today" })).unwrap();
    run(&mut lib, "replace_block", args(id, "")).unwrap();
    assert_eq!(lines(&lib, id), ["one", "two"]);
}

/// Another block replaced by its old line doesn't make it twice.
#[test]
fn its_old_line_in_another_place_is_not_the_recording() {
    let (mut lib, id) = note("");
    read(&mut lib, id);
    ends(&mut lib, id);
    run(&mut lib, "replace_block", json!({ "id_or_slug": id.0.to_string(), "block": "101", "markdown": LINE })).unwrap();
    assert_eq!(lines(&lib, id).iter().filter(|l| l.starts_with("rec ")).count(), 1);
}

/// In a quote there's no place to keep it: refused until it's read.
#[test]
fn write_note_refuses_one_that_ended_inside_another_block() {
    let mut quote = block(101, BlockKind::Quote, "said");
    quote.children.push(audio(102, "b.m4a", ""));
    let (mut lib, id) = lib_with(vec![quote]);
    let before = lib.get(id).unwrap().clone();
    assert_eq!(write(&mut lib, id, "all new").unwrap_err(), super::NEW_RECORDING_STAYS);
    assert_eq!(lib.get(id).unwrap(), &before);
    read(&mut lib, id);
    write(&mut lib, id, "all new").unwrap();
    assert_eq!(lines(&lib, id), ["all new"]);
}

/// A search that shows it finished, or a second reading, comes between:
/// the first reading's line is still it, and left out it stays, as the
/// AI's text is from before.
#[test]
fn a_search_in_between_loses_nothing() {
    for (tool, args) in [("search", json!({ "query": "Recording, today" })), ("read_note", json!({ "id_or_slug": "1" }))] {
        for (was, line) in [("", LINE), ("a.m4a", "<!-- audio: a.m4a (3.0s) -->")] {
            let _t = crate::ai_journal::Applying::new(Some(crate::ai_journal::new_turn()));
            let (mut lib, id) = lib_with(vec![text(101, "one"), audio(102, was, ""), text(103, "two")]);
            assert_eq!(id, DocId(1));
            read(&mut lib, id);
            ends(&mut lib, id);
            run(&mut lib, tool, args.clone()).unwrap();
            write(&mut lib, id, &format!("one\n\n{line}\n\ntwo")).unwrap();
            assert_eq!(lines(&lib, id), ["one", "rec 102 b.m4a", "two"], "{tool} {was:?}");
            if tool == "search" {
                write(&mut lib, id, "one\n\ntwo").unwrap();
                assert_eq!(lines(&lib, id), ["one", "rec 102 b.m4a", "two"], "{was:?}");
            }
        }
    }
}

/// Read in an earlier turn while it ran: it stays, and its old line
/// isn't left in the note as words.
#[test]
fn an_earlier_turns_line_is_not_left_as_words() {
    let (mut lib, id) = note("");
    read(&mut lib, id);
    ends(&mut lib, id);
    let _t = crate::ai_journal::Applying::new(Some(crate::ai_journal::new_turn()));
    write(&mut lib, id, &format!("one\n\n{LINE}\n\ntwo, edited")).unwrap();
    assert_eq!(lines(&lib, id), ["one", "rec 102 b.m4a", "two, edited"]);
}

/// Read again after one ended: the line of the one that still runs isn't
/// taken for it, whichever comes first.
#[test]
fn the_line_of_one_that_runs_is_not_the_one_that_ended() {
    let (mut lib, id) = lib_with(vec![audio(102, "", ""), text(101, "one"), audio(104, "", "")]);
    read(&mut lib, id);
    ends(&mut lib, id);
    read(&mut lib, id);
    write(&mut lib, id, &format!("{LINE}\n\none\n\n<!-- audio: b.m4a (3.0s): Recording, today -->")).unwrap();
    assert_eq!(lines(&lib, id), ["rec 104 ", "one", "rec 102 b.m4a"]);
}

/// Both ran at the first reading, one had ended at the second: the one
/// line left is the one that runs, and the other goes, as it was read.
#[test]
fn the_ended_one_left_out_goes_and_the_running_ones_line_is_its_own() {
    let (mut lib, id) = lib_with(vec![audio(102, "", ""), text(101, "one"), audio(104, "", "")]);
    read(&mut lib, id);
    ends(&mut lib, id);
    read(&mut lib, id);
    write(&mut lib, id, &format!("one\n\n{LINE}")).unwrap();
    assert_eq!(lines(&lib, id), ["one", "rec 104 "]);
}

/// Lines from an earlier turn, one ended since: no empty recording more
/// than runs.
#[test]
fn an_old_line_never_adds_a_recording() {
    let (mut lib, id) = lib_with(vec![audio(102, "b.m4a", ""), text(101, "one"), audio(104, "", "")]);
    write(&mut lib, id, &format!("{LINE}\n\none\n\n{LINE}")).unwrap();
    let mut recs: Vec<String> = lines(&lib, id).into_iter().filter(|l| l.starts_with("rec")).collect();
    recs.sort();
    assert_eq!(recs, ["rec 102 b.m4a", "rec 104 "]);
}
