//! What's done with a picture in an AI reply (`editor::PictureAct`): shown
//! larger, put in the open note, copied, saved. What leaves the panel is
//! the drawing as the AI wrote it, whose `currentColor` is black, so it
//! reads on white whatever the app's colours are.

use crate::app::Workspace;
use crate::app::commands;
use crate::editor::{PictureAct, image};
use gpui::{ClipboardItem, Context, Image, ImageFormat};
use learning_skills_core::{Block, BlockId, BlockKind};
use std::path::{Path, PathBuf};

/// A reply's picture outside the panel.
enum Found {
    /// A drawing's own SVG.
    Drawing(String),
    /// A file: the library's, or a loaded web picture's.
    File(PathBuf),
}

fn found(src: &str) -> Option<Found> {
    if let Some(hash) = crate::reply_pictures::drawn_hash(Path::new(src)) {
        return crate::reply_pictures::source_of(&hash).map(Found::Drawing);
    }
    let file = if image::is_remote(src) { image::reply_copy(src) } else { image::file_of(src) };
    file.map(Found::File)
}

impl Found {
    /// Its file's bytes and its kind, off the main thread.
    fn read(self) -> Result<(Vec<u8>, String), String> {
        match self {
            Found::Drawing(svg) => Ok((svg.into_bytes(), "svg".into())),
            Found::File(f) => {
                let ext = f.extension().and_then(|e| e.to_str()).unwrap_or("png").to_ascii_lowercase();
                Ok((std::fs::read(&f).map_err(|e| e.to_string())?, ext))
            }
        }
    }
}

/// What a drawing is saved as. A saved SVG opens in a browser, which runs
/// its scripts and loads its web addresses: one that may hold any (it's an
/// AI's) is saved as the picture he sees.
fn saved_kind(svg: &str) -> &'static str {
    if learning_skills_pictures::svg::check_shared(svg.as_bytes()).is_ok() { "svg" } else { "png" }
}

/// An SVG as a PNG on white, drawn by the SVG helper.
fn png(svg: &[u8]) -> Result<Vec<u8>, String> {
    crate::mcp::svg_png(svg).map(|s| s.bytes).map_err(|e| format!("{e:?}"))
}

/// Where a picture of the kind `ext` goes when `to` was chosen, and whether
/// as a PNG: an SVG is one if the name ends so. A name with another ending
/// gets the picture's own after it.
fn place(to: PathBuf, ext: &str) -> (PathBuf, bool) {
    let named = to.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if ext == "svg" && named == "png" {
        return (to, true);
    }
    let same = named == ext || matches!((named.as_str(), ext), ("jpg", "jpeg") | ("jpeg", "jpg"));
    if same {
        return (to, false);
    }
    let mut name = to.into_os_string();
    name.push(format!(".{ext}"));
    (name.into(), false)
}

/// `blocks` at the caret, or at the note's end; what was done. Pictures
/// can't go inside a code block, which takes only words: with one among
/// them, all go right after it.
fn put(core: &mut learning_skills_core::editor::Core, blocks: Vec<Block>) -> Result<&'static str, String> {
    fn pictures(b: &[Block]) -> bool {
        b.iter().any(|b| matches!(b.kind, BlockKind::Image { .. }) || pictures(&b.children))
    }
    let caret = core.sel.map(|s| s.caret.block);
    let code = core.doc.blocks.iter().find(|b| Some(b.id) == caret && matches!(b.kind, BlockKind::Code { .. })).map(|b| b.id);
    if let Some(code) = code.filter(|_| pictures(&blocks)) {
        return core.add_after(code, blocks).map(|()| "Inserted after the code.");
    }
    Ok(if core.insert_at_cursor_or_end(blocks)? { commands::AT_END } else { "Inserted at the cursor." })
}

impl Workspace {
    pub(crate) fn picture_act(&mut self, act: &PictureAct, cx: &mut Context<Self>) {
        match act {
            PictureAct::Larger { src, back } => {
                self.viewer_next = Some((src.clone(), back.clone()));
                cx.notify();
            }
            PictureAct::Add(src) => {
                let done = self.add_reply_picture(src, cx);
                self.say_inserted(done, cx);
            }
            PictureAct::Copy(src) => self.copy_reply_picture(src, cx),
            PictureAct::SaveAs(src) => self.save_reply_picture(src, cx),
        }
    }

    /// What an insert from a reply did, or why it didn't, as a notice, so
    /// the click isn't met with nothing.
    pub(crate) fn say_inserted(&mut self, done: Result<String, String>, cx: &mut Context<Self>) {
        let e = done.unwrap_or_else(|e| e);
        let mut msg: String = e.chars().take(1).flat_map(char::to_uppercase).chain(e.chars().skip(1)).collect();
        if !msg.ends_with('.') {
            msg.push('.');
        }
        self.editor.update(cx, |ed, cx| ed.show_notice(msg, cx));
    }

    /// "Add to Note": the picture `src` of a reply at the caret of the open
    /// note, a real picture there, one undo step, as Insert into Note does
    /// it. A drawing is stored as `add_svg` stores one; a library picture is
    /// checked as any in a reply (`mcp::reply_blocks`: never a locked note's).
    pub(crate) fn add_reply_picture(&mut self, src: &str, cx: &mut Context<Self>) -> Result<String, String> {
        if self.current.is_none() {
            return Err("no note is open; nothing was changed".into());
        }
        let picture = |src: String| Block::new(BlockId(learning_skills_core::block::random_block_id()), BlockKind::Image { src, alt: None, width: None });
        let blocks = match crate::reply_pictures::drawn_hash(Path::new(src)) {
            Some(hash) => {
                // The same locks as any change from the AI's words.
                crate::ai_lock::access()?;
                vec![crate::reply_pictures::drawing_block(&hash)?]
            }
            None => {
                let doc = learning_skills_core::Document { blocks: vec![picture(src.to_string())], ..Default::default() };
                let md = learning_skills_core::format::markdown::to_markdown(&doc);
                let access = crate::ai_lock::access()?;
                let blocks = crate::mcp::reply_blocks(self.lib(cx), &access, self.current, &md);
                if !blocks.iter().any(|b| matches!(b.kind, BlockKind::Image { .. })) {
                    return Err("that picture can't go in a note; nothing was changed".into());
                }
                blocks
            }
        };
        self.insert_from_reply(blocks, cx)
    }

    /// A reply's `blocks` at the caret of the open note, or at its end: one
    /// undo step. What the panel draws goes in as a picture, stored only
    /// once the blocks are known to have a place.
    pub(crate) fn insert_from_reply(&mut self, mut blocks: Vec<Block>, cx: &mut Context<Self>) -> Result<String, String> {
        // Tried on a copy: a refusal leaves no picture's file behind.
        let ed = self.editor.read(cx);
        if ed.read_only {
            return Err("the note can't be edited here; nothing was changed".into());
        }
        let mut copy = learning_skills_core::editor::Core::new(ed.core.doc.clone());
        copy.sel = ed.core.sel;
        put(&mut copy, blocks.clone())?;
        crate::reply_pictures::store_drawings(&crate::persistence::assets_dir(), &mut blocks)?;
        let mut said = "";
        self.editor.update(cx, |ed, cx| {
            ed.edit_as_step(cx, |core| {
                said = put(core, blocks)?;
                Ok(())
            })
        })?;
        self.save_current(cx);
        Ok(said.into())
    }

    /// "Copy Image": a PNG on white for an SVG, else the file as it is.
    fn copy_reply_picture(&mut self, src: &str, cx: &mut Context<Self>) {
        let Some(f) = found(src) else { return };
        let made = cx.background_executor().spawn(async move {
            let (bytes, ext) = f.read()?;
            if ext == "svg" {
                return Ok((png(&bytes)?, ImageFormat::Png));
            }
            let format = image::clipboard_format(Path::new(&format!("a.{ext}"))).ok_or("not a picture's file")?;
            Ok::<_, String>((bytes, format))
        });
        cx.spawn(async move |this, cx| {
            let made = made.await;
            let _ = this.update(cx, |ws, cx| match made {
                Ok((bytes, format)) => cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(format, bytes))),
                Err(e) => ws.say_failed("Couldn\u{2019}t copy the picture. Try again in a moment.", "Copying a picture", &e, cx),
            });
        })
        .detach();
    }

    fn say_failed(&mut self, msg: &str, what: &str, e: &str, cx: &mut Context<Self>) {
        self.editor.update(cx, |ed, cx| ed.show_notice_with_details(msg.into(), crate::feedback::details(what, e), cx));
    }

    /// "Save As…": the save panel, then an SVG or a PNG by the name's
    /// ending (a drawing), or the picture's file.
    fn save_reply_picture(&mut self, src: &str, cx: &mut Context<Self>) {
        let Some(f) = found(src) else { return };
        let name = match &f {
            Found::Drawing(svg) => format!("Drawing.{}", saved_kind(svg)),
            Found::File(file) => {
                let ext = file.extension().and_then(|e| e.to_str()).unwrap_or("png").to_ascii_lowercase();
                crate::editor::picture_menu::save_as_name(src, &ext, None, "Answer", 1, false)
            }
        };
        let rx = cx.prompt_for_new_path(&crate::editor::picture_menu::save_dir(), Some(&name));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(chosen))) = rx.await else { return };
            let saved = cx
                .background_executor()
                .spawn(async move {
                    let io = std::io::Error::other;
                    let own = if let Found::File(f) = &f { f.canonicalize().ok() } else { None };
                    let kind = if let Found::Drawing(svg) = &f { Some(saved_kind(svg)) } else { None };
                    let (mut bytes, mut ext) = f.read().map_err(io)?;
                    if kind == Some("png") {
                        (bytes, ext) = (png(&bytes).map_err(io)?, "png".into());
                    }
                    let (to, as_png) = place(chosen.clone(), &ext);
                    // Another name than the panel asked about: never over a
                    // file that's there.
                    if to != chosen && to.exists() {
                        return Err(io(format!("there is already a file named {}", to.file_name().unwrap_or_default().to_string_lossy())));
                    }
                    // Onto itself: it's there already.
                    if own.is_some() && to.canonicalize().ok() == own {
                        return Ok(to);
                    }
                    std::fs::write(&to, if as_png { png(&bytes).map_err(io)? } else { bytes }).map(|_| to)
                })
                .await;
            match saved {
                Ok(to) => crate::editor::picture_menu::saved_in(&to),
                Err(e) => {
                    let (msg, details) = crate::editor::picture_menu::save_failed("picture", &e);
                    let _ = this.update(cx, |ws, cx| ws.editor.update(cx, |ed, cx| ed.show_notice_with_details(msg, details, cx)));
                }
            }
        })
        .detach();
    }
}

#[cfg(test)]
#[path = "reply_picture_acts_tests.rs"]
mod tests;
