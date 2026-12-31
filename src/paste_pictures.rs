//! Many pictures at once (`docs/tasks/big-pastes.md` part 3): stored in
//! the background, then put in together, in their order, as one undo
//! step, where they were pasted, in the note they were pasted in, even
//! if he has typed, switched notes or closed the pane since.
//!
//! The workspace owns the job, not the editor: a closed pane's editor is
//! gone, the workspace isn't. One job runs at a time, so two pastes never
//! interleave. A window closed with its workspace drops its jobs: the
//! pictures already stored stay in `assets/`, and nothing more happens.

use crate::app::Workspace;
use crate::persistence;
use gpui::{AppContext, Context, EntityId, PathPromptOptions, Task};
use learning_skills_core::{BlockId, BlockKind, Core, DocId, PastePlace};
use std::collections::VecDeque;
use std::path::PathBuf;

/// One paste waiting or being stored.
pub(crate) struct Job {
    note: DocId,
    place: PastePlace,
    paths: Vec<PathBuf>,
    /// The editor pasted in, and its revision then.
    editor: EntityId,
    rev: u64,
}

/// A file picker that's open ("/Image"), and the note it's for.
struct Picking {
    key: u64,
    note: DocId,
    place: PastePlace,
    /// Finds the note: once it's deleted, another can get its id. None: it
    /// was kept as a new note meanwhile (`follow_notes`), and `note` is it.
    slug: Option<String>,
}

#[derive(Default)]
pub(crate) struct Jobs {
    picking: Vec<Picking>,
    picks: u64,
    waiting: VecDeque<Job>,
    running: Option<Task<()>>,
    /// The note the running one is for.
    running_for: Option<DocId>,
}

impl Jobs {
    /// The notes pictures are being picked or stored for, or wait to be.
    pub(crate) fn notes(&self) -> impl Iterator<Item = DocId> + '_ {
        self.running_for.into_iter().chain(self.waiting.iter().map(|j| j.note)).chain(self.picking.iter().map(|p| p.note))
    }

    /// Notes that are now others (`made`: old to new).
    pub(crate) fn follow_notes(&mut self, made: &std::collections::HashMap<DocId, DocId>) {
        if let Some(id) = &mut self.running_for {
            *id = made.get(id).copied().unwrap_or(*id);
        }
        for p in &mut self.picking {
            if let Some(&now) = made.get(&p.note) {
                (p.note, p.slug) = (now, None);
            }
        }
        for j in &mut self.waiting {
            j.note = made.get(&j.note).copied().unwrap_or(j.note);
        }
    }
}

/// Each file stored in `assets`: its picture, or why not (its name and
/// the reason).
/// The pictures stored, and the ones that couldn't be: each file's name
/// and the raw error.
fn store_all(assets: &std::path::Path, paths: &[PathBuf]) -> (Vec<BlockKind>, Vec<(String, String)>) {
    let mut kinds = Vec::new();
    let mut bad = Vec::new();
    for p in paths {
        match learning_skills_store::assets::store_file_in(assets, p) {
            Ok(src) => kinds.push(BlockKind::Image { src, alt: None, width: None }),
            Err(e) => {
                let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                bad.push((name, e.to_string()));
            }
        }
    }
    (kinds, bad)
}

/// The notice for pictures that couldn't be added: their names and what to
/// do; the raw errors for Copy Details only.
pub(crate) fn failed_notice(bad: &[(String, String)]) -> (String, String) {
    let shown = match bad {
        [(name, _)] => format!("Couldn't add {name}. Try adding it again."),
        _ => {
            let names: Vec<&str> = bad.iter().map(|(n, _)| n.as_str()).collect();
            format!("Couldn't add {} pictures: {}. Try adding them again.", bad.len(), names.join(", "))
        }
    };
    let raw: Vec<String> = bad.iter().map(|(n, e)| format!("{n}: {e}")).collect();
    (shown, crate::feedback::details("Adding pictures", &raw.join("\n")))
}

/// The notice when the note went before its pictures arrived.
pub(crate) fn note_gone(n: usize) -> String {
    if n == 1 {
        "The note was deleted, so the picture wasn't added.".into()
    } else {
        format!("The note was deleted, so the {n} pictures weren't added.")
    }
}

impl Workspace {
    /// The open note's editor asked for `paths` to be stored and put in at
    /// `place`.
    pub(crate) fn store_pictures(&mut self, paths: Vec<PathBuf>, place: PastePlace, rev: u64, cx: &mut Context<Self>) {
        self.note_for_new_tab(cx);
        let Some(note) = self.current else { return };
        let editor = self.editor.entity_id();
        self.picture_jobs.waiting.push_back(Job { note, place, paths, editor, rev });
        self.next_picture_job(cx);
    }

    /// The file picker (several at once) for the open note. What's picked
    /// goes into that note, at `place`; nowhere, and that's said, if it's
    /// gone by then. GPUI's picker can't filter by extension, so it lists
    /// every file: those that aren't pictures are skipped.
    pub(crate) fn pick_pictures(&mut self, place: PastePlace, rev: u64, cx: &mut Context<Self>) {
        self.note_for_new_tab(cx);
        let Some(note) = self.current else { return };
        let editor = self.editor.entity_id();
        let slug = self.lib(cx).slug(note).map(str::to_string);
        self.picture_jobs.picks += 1;
        let key = self.picture_jobs.picks;
        self.picture_jobs.picking.push(Picking { key, note, place, slug });
        let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some("Insert".into()) });
        cx.spawn(async move |ws, cx| {
            let picked = rx.await.ok().and_then(Result::ok).flatten().unwrap_or_default();
            let paths: Vec<_> = picked.into_iter().filter(|p| crate::editor::image::is_picture_name(p)).collect();
            let _ = ws.update(cx, |ws, cx| ws.pictures_picked(key, Job { note, place, paths, editor, rev }, cx));
        })
        .detach();
    }

    /// The picker `key` is closed, with `job`'s paths picked, or none.
    fn pictures_picked(&mut self, key: u64, mut job: Job, cx: &mut Context<Self>) {
        let Some(i) = self.picture_jobs.picking.iter().position(|p| p.key == key) else { return };
        let p = self.picture_jobs.picking.remove(i);
        // Pictures may have gone in there meanwhile (`pictures_stored`).
        job.place = p.place;
        let note = match &p.slug {
            Some(slug) => self.lib(cx).id_for_slug(slug),
            None => Some(p.note).filter(|&n| self.lib(cx).contains(n)),
        };
        match note {
            Some(note) if job.paths.is_empty() => self.no_picture_came(note, cx),
            Some(note) => {
                job.note = note;
                self.picture_jobs.waiting.push_back(job);
                self.next_picture_job(cx);
            }
            None if job.paths.is_empty() => {}
            None => {
                let msg = note_gone(job.paths.len());
                self.editor.update(cx, |ed, cx| ed.show_notice(msg, cx));
            }
        }
    }

    /// The next job, if none is running.
    fn next_picture_job(&mut self, cx: &mut Context<Self>) {
        if self.picture_jobs.running.is_some() {
            return;
        }
        let Some(job) = self.picture_jobs.waiting.pop_front() else { return };
        // Found here, on the main thread: in tests the folder is the test's.
        let assets = persistence::assets_dir();
        let paths = job.paths.clone();
        self.picture_jobs.running_for = Some(job.note);
        self.picture_jobs.running = Some(cx.spawn(async move |ws, cx| {
            let (kinds, bad) = cx.background_spawn(async move { store_all(&assets, &paths) }).await;
            let _ = ws.update(cx, |ws, cx| {
                let mut job = job;
                ws.picture_jobs.running = None;
                // Its note may have another id since (`follow_notes`).
                job.note = ws.picture_jobs.running_for.take().unwrap_or(job.note);
                ws.pictures_stored(job, kinds, bad, cx);
                ws.next_picture_job(cx);
            });
        }));
    }

    /// A job's pictures, stored: into the note's editor here or in another
    /// window, else into the library as an edit is saved.
    fn pictures_stored(&mut self, job: Job, kinds: Vec<BlockKind>, bad: Vec<(String, String)>, cx: &mut Context<Self>) {
        if !bad.is_empty() {
            let (msg, details) = failed_notice(&bad);
            self.editor.update(cx, |ed, cx| ed.show_notice_with_details(msg, details, cx));
        }
        if kinds.is_empty() {
            self.no_picture_came(job.note, cx);
            return;
        }
        if !self.lib(cx).contains(job.note) {
            let msg = note_gone(kinds.len());
            self.editor.update(cx, |ed, cx| ed.show_notice(msg, cx));
            return;
        }
        let mut last = self.put_in_pane(&job, kinds.clone(), cx);
        if last.is_none()
            && let Some(me) = self.me
        {
            crate::shared::for_other_windows(cx, me, |ws, _, cx| {
                if last.is_none() {
                    last = ws.put_in_pane(&job, kinds.clone(), cx);
                }
            });
        }
        if last.is_none() {
            // Shown nowhere: into the library, saved as an edit is (its
            // change logged, so it syncs), the ids the core gave them kept.
            let (note, place) = (job.note, job.place);
            self.take_given_title(note, cx);
            last = self.shared.update(cx, |sh, cx| {
                let doc = sh.library.get(note).cloned()?;
                let mut core = Core::new(doc);
                let last = core.insert_blocks_at_place(place, kinds, false);
                sh.library.set_doc(note, core.doc);
                persistence::save_note(&mut sh.library, note);
                cx.notify();
                last
            });
        }
        // A paste waiting for the same place goes after these, never
        // between or before them (the place's block may even be gone: an
        // empty line the first took).
        if let Some(last) = last {
            for w in self.picture_jobs.waiting.iter_mut().filter(|w| w.note == job.note && w.place == job.place) {
                w.place = PastePlace::After(last);
            }
            for p in self.picture_jobs.picking.iter_mut().filter(|p| p.note == job.note && p.place == job.place) {
                p.place = PastePlace::After(last);
            }
        }
    }

    /// Into the pane of this window showing the job's note, if one does:
    /// an edit of its editor, saved as his are (other panes and windows
    /// take it then). The last picture's id.
    fn put_in_pane(&mut self, job: &Job, kinds: Vec<BlockKind>, cx: &mut Context<Self>) -> Option<BlockId> {
        let editor = if self.current == Some(job.note) {
            self.editor.entity_id()
        } else {
            self.panes.parked.values().find(|p| p.current == Some(job.note))?.editor.entity_id()
        };
        let (place, pasted_in, rev) = (job.place, job.editor, job.rev);
        let mut last = None;
        self.in_pane_of(editor, cx, |ws, cx| {
            let caret = ws.editor.entity_id() == pasted_in && ws.editor.read(cx).core.revision() == rev;
            last = ws.editor.update(cx, |ed, cx| ed.put_pictures(place, kinds, caret, cx));
        });
        last
    }
}

#[cfg(test)]
#[path = "paste_pictures_tests.rs"]
mod tests;
