//! Print (the icon beside ⋯, ⌘P, File › Print…): the open note as it is
//! on screen now, laid out as Export as PDF does (`export_pdf`), then
//! macOS's own print window over it. The page's file is in a new folder of
//! this user's alone, and gone before that window opens: the window has
//! the pages in memory, so Cancel leaves nothing. One left by a crash in
//! between goes at the next start (`sweep`). Nothing here is logged.

use crate::app::Workspace;
use crate::export_pdf::{PageMaker, plan_for};
use gpui::{Context, PromptButton, PromptLevel, Window};
use learning_skills_core::DocId;
use std::path::{Path, PathBuf};

/// The folders' names: this, the process, and a random part.
const PREFIX: &str = "lskills-print-";

/// A folder this old isn't in use, whatever runs under its number now.
const OLD: std::time::Duration = std::time::Duration::from_secs(3600);

/// Said when the page can't be made.
const FAILED: &str = "The note couldn\u{2019}t be printed.";

/// A folder for one page, this user's alone; it goes with this.
struct Folder(PathBuf);

impl Folder {
    fn new(temp: &Path) -> std::io::Result<Folder> {
        use std::os::unix::fs::DirBuilderExt;
        let at = temp.join(format!("{PREFIX}{}-{}", std::process::id(), uuid::Uuid::new_v4().simple()));
        std::fs::DirBuilder::new().mode(0o700).create(&at)?;
        Ok(Folder(at))
    }

    fn page(&self) -> PathBuf {
        self.0.join("note.pdf")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// At launch: the folders of runs that quit while a page was made.
pub fn sweep(temp: &Path) {
    let runs = |pid: i32| pid > 0 && unsafe { libc::kill(pid, 0) } == 0;
    for e in std::fs::read_dir(temp).into_iter().flatten().flatten() {
        let name = e.file_name();
        let Some(pid) = name.to_str().and_then(|n| n.strip_prefix(PREFIX)).and_then(|n| n.split('-').next()).and_then(|p| p.parse::<i32>().ok()) else { continue };
        // (Not a link's target: the folder itself.)
        let Ok(meta) = e.path().symlink_metadata() else { continue };
        let old = meta.modified().ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a > OLD);
        if meta.is_dir() && (old || !runs(pid)) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

thread_local! {
    /// One at a time, from the click until macOS's window is over.
    static BUSY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The page last made (tests stop there).
    #[cfg(test)]
    static MADE: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

struct Busy;

impl Busy {
    fn start() -> Option<Busy> {
        (!BUSY.replace(true)).then_some(Busy)
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        BUSY.set(false);
    }
}

/// Note `id` of `lib` as a page, and how many pictures didn't fit in it.
fn html_of(lib: &learning_skills_core::Library, id: DocId, assets: &Path, audio: &Path) -> Result<(String, usize), String> {
    // A lock is about the AI: on paper it's the person's own note.
    let plan = plan_for(lib, id, false, &|_| false, assets, audio).map_err(|_| "It isn\u{2019}t there any more.".to_string())?;
    let mut maker = PageMaker::new(assets, audio);
    let html = maker.page(&plan, 0).html;
    Ok((html, maker.left_out()))
}

impl Workspace {
    /// Print the open note.
    pub(crate) fn print_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.current else { return };
        let Some(busy) = Busy::start() else { return };
        // The words typed a moment ago too.
        self.save_current(cx);
        let snap = crate::export_md_menu::Snapshot {
            locked: Default::default(),
            uids: Default::default(),
            assets: crate::persistence::assets_dir(),
            audio: crate::persistence::app_dir().join("audio"),
        };
        let lib = crate::export_md_menu::Now::take(self.lib(cx), &snap, id, false, true).lib;
        #[cfg(not(test))]
        let title = self.lib(cx).get(id).map(|d| learning_skills_core::links::shown_title(&d.title.text)).unwrap_or_default();
        #[cfg(not(test))]
        let over = learning_skills_pdf::front_window();
        cx.spawn_in(window, async move |this, cx| {
            let _busy = busy;
            let html = cx.background_executor().spawn(async move { html_of(&lib, id, &snap.assets, &snap.audio) }).await;
            // Said before macOS's window opens: Cancel is still there.
            let html = html.map(|(html, left_out)| {
                if let Some(line) = crate::export_pdf::left_out_line(left_out) {
                    let _ = this.update(cx, |ws, cx| ws.editor.update(cx, |ed, cx| ed.show_notice(line, cx)));
                }
                html
            });
            #[cfg(test)]
            let done = html.map(|h| MADE.with(|m| *m.borrow_mut() = Some(h)));
            #[cfg(not(test))]
            let done = match html {
                Ok(html) => print(&html, &title, over, cx).await,
                Err(e) => Err(e),
            };
            if let Err(e) = done {
                let _ = this.update_in(cx, |_, window, cx| drop(window.prompt(PromptLevel::Warning, FAILED, Some(&e), &[PromptButton::ok("OK")], cx)));
            }
        })
        .detach();
    }
}

/// The page made, and macOS's window over `over` until it's done with.
#[cfg(not(test))]
async fn print(html: &str, title: &str, over: Option<learning_skills_pdf::Over>, cx: &mut gpui::AsyncWindowContext) -> Result<(), String> {
    use learning_skills_pdf::{Job, Printing, Step};
    const POLL: std::time::Duration = std::time::Duration::from_millis(50);
    let mtm = objc2::MainThreadMarker::new().ok_or("not on the main thread")?;
    let over = over.ok_or("there\u{2019}s no window to print from")?;
    let paper = learning_skills_pdf::paper_here();
    let folder = Folder::new(&std::env::temp_dir()).map_err(|e| e.to_string())?;
    let mut job = Job::start(mtm, html, &folder.page(), paper);
    loop {
        cx.background_executor().timer(POLL).await;
        match job.poll() {
            Step::Working => {}
            Step::Done => break,
            Step::Failed(e) => return Err(e),
        }
    }
    drop(job);
    let pages = std::fs::read(folder.page()).map_err(|e| e.to_string())?;
    drop(folder);
    let printing = Printing::start(mtm, &pages, paper, title, &over, None)?;
    while !printing.is_over() {
        cx.background_executor().timer(POLL).await;
    }
    Ok(())
}

#[cfg(test)]
#[path = "print_note_tests.rs"]
mod tests;
