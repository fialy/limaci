//! The chat's side of handing the AI files (`docs/design/ai-read-files.md`):
//! files taken in off the main thread, a PDF counted the same way, the
//! list sent with his next message and a neutral "(with N files)" in his
//! line, and the list emptied with another chat, a lock's cut or a quit.
//! The panel's chips, drop, paperclip and paste call these.

use crate::attachments::{self, Attachments, Kind};
use crate::app::Provider;
use crate::chat::Chat;
use gpui::{AppContext, Context};
use learning_skills_core::DocId;
use std::path::PathBuf;

pub(crate) const NOTE_LOCKED: &str = "A file here came from a note that\u{2019}s locked from AI now, so it was taken out.";
const PICTURE_TAKEN_OUT: &str = "The AI you chose can\u{2019}t see pictures, so the picture was taken out. Claude Code can.";

impl Chat {
    /// This chat's list, made on first use.
    pub(crate) fn files(&mut self) -> Result<&mut Attachments, String> {
        if self.attachments.is_none() {
            let root = crate::persistence::app_dir().join(attachments::FOLDER);
            self.attachments = Some(Attachments::new(&root).map_err(|_| attachments::CANT_OPEN.to_string())?);
        }
        Ok(self.attachments.as_mut().expect("just made"))
    }

    /// Hand over the files at `paths` (dropped, picked or pasted), each
    /// read once off the main thread; `from_note`: given from that note.
    /// A refusal is kept in `file_refusals` for the chips to say.
    pub(crate) fn hand_over_paths(&mut self, paths: Vec<PathBuf>, from_note: Option<DocId>, cx: &mut Context<Self>) {
        self.hand_over_named(paths.into_iter().map(|p| (p, None)).collect(), from_note, cx);
    }

    /// The same, each under a name of its own if it has one.
    pub(crate) fn hand_over_named(&mut self, files: Vec<(PathBuf, Option<String>)>, from_note: Option<DocId>, cx: &mut Context<Self>) {
        let dropped = self.files_dropped;
        cx.spawn(async move |this, cx| {
            for (path, name) in files {
                let read = cx
                    .background_spawn(async move {
                        let name = name.unwrap_or_else(|| path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
                        attachments::open_once(&path).map(|bytes| (name, bytes))
                    })
                    .await;
                let more = this.update(cx, |c, cx| {
                    // Another chat, or a lock, came while it was read.
                    if c.files_dropped != dropped {
                        return false;
                    }
                    match read {
                        Ok((name, bytes)) => {
                            c.hand_over_bytes(&name, &bytes, from_note, cx);
                        }
                        Err(e) => c.file_refusals.push(e.to_string()),
                    }
                    cx.notify();
                    true
                });
                if !more.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    /// Hand over `bytes` as `name` (a pasted picture, or a file read):
    /// its number, or `None` with why in `file_refusals`. A PDF is
    /// counted off the main thread, and taken off again if it can't be read.
    pub(crate) fn hand_over_bytes(&mut self, name: &str, bytes: &[u8], from_note: Option<DocId>, cx: &mut Context<Self>) -> Option<usize> {
        let added = self.files().and_then(|l| l.hand_over_bytes(name, bytes, from_note));
        let n = match added {
            Ok(n) => n,
            Err(e) => {
                self.file_refusals.push(e);
                return None;
            }
        };
        self.count_pages(n, cx);
        Some(n)
    }

    /// File `n`'s pages, if it's a PDF, counted off the main thread; it's
    /// taken off the list if it can't be read.
    pub(crate) fn count_pages(&mut self, n: usize, cx: &mut Context<Self>) {
        let Some(file) = self.attachments.as_ref().and_then(|l| l.get(n).ok()).cloned() else { return };
        if file.kind == Kind::Pdf {
            let copy = file.copy().to_path_buf();
            cx.spawn(async move |this, cx| {
                let pages = cx.background_spawn(async move { attachments::pdf_pages(&copy) }).await;
                let _ = this.update(cx, |c, cx| {
                    if let Some(l) = c.attachments.as_mut() {
                        match pages {
                            Ok(p) => l.set_pages(n, p),
                            Err(e) => {
                                l.remove(n);
                                c.file_refusals.push(e);
                            }
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }

    /// The ×: file `n` and its copy go.
    pub(crate) fn remove_file(&mut self, n: usize) {
        if let Some(l) = self.attachments.as_mut() {
            l.remove(n);
        }
    }

    /// Another chat, a lock's cut: the files and their copies go.
    pub(crate) fn drop_files(&mut self) {
        self.files_dropped += 1;
        if let Some(l) = self.attachments.as_mut() {
            l.clear();
        }
        self.file_refusals.clear();
    }

    /// Whether the files waiting may go to the AI chosen now. One from a
    /// note that's locked since is taken out, its name too. A picture for
    /// an AI that can't see it keeps the message here, or in Live (`live`),
    /// where nobody presses Send again, is taken out. Either is said.
    pub(crate) fn files_may_go(&mut self, live: bool) -> bool {
        let sees = matches!(self.provider, Provider::Claude | Provider::Nobody);
        let Some(l) = self.attachments.as_mut() else { return true };
        let ns = |l: &Attachments, out: &dyn Fn(&attachments::Handed) -> bool| l.waiting().filter(|f| out(f)).map(|f| f.n).collect::<Vec<_>>();
        let locked = ns(l, &|f| f.from_note.is_some_and(crate::quiz::locked));
        locked.iter().for_each(|&n| l.remove(n));
        let unseen = ns(l, &|f| !sees && matches!(f.kind, Kind::Picture(_) | Kind::Svg));
        if live {
            unseen.iter().for_each(|&n| l.remove(n));
        }
        if locked.is_empty() && unseen.is_empty() {
            return true;
        }
        self.file_refusals.clear();
        if !locked.is_empty() {
            self.file_refusals.push(NOTE_LOCKED.into());
        }
        if !unseen.is_empty() {
            self.file_refusals.push(if live { PICTURE_TAKEN_OUT } else { crate::ask_about::CANT_SEE_PICTURES }.into());
        }
        false
    }

    /// `(shown, model)` for a message: with files waiting, the list goes
    /// before what the model gets, and "(with N files)" after his line.
    pub(crate) fn with_files(&self, shown: String, model: String) -> (String, String) {
        match self.attachments.as_ref().and_then(|l| l.outgoing()) {
            Some((list, marker)) => (format!("{shown}\n\n{marker}"), format!("{list}\n\n{model}")),
            None => (shown, model),
        }
    }

    /// The message went: what was waiting went with it.
    pub(crate) fn files_sent(&mut self) {
        if let Some(l) = self.attachments.as_mut() {
            l.mark_sent();
        }
    }
}

#[cfg(test)]
#[path = "chat_files_tests.rs"]
pub(crate) mod tests;
