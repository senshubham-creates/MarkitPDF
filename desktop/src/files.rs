//! Asking for files: the system's Open and Save dialogs, and pictures on
//! the clipboard.
//!
//! On a computer a dialog waits for its answer. An iPad's doesn't: nothing
//! comes back here, and the answer follows as an event (see `ios`).

use std::path::{Path, PathBuf};

use anyhow::Result;

/// A picture as rows of RGBA pixels.
pub struct Picture {
    pub rgba: Vec<u8>,
    pub width: usize,
    pub height: usize,
}

/// What a Save dialog offers.
pub struct SaveAs<'a> {
    pub title: &'a str,
    pub file_name: String,
    /// The kind of file, as shown in the dialog, and its extension.
    pub kind: (&'a str, &'a str),
}

/// What a PDF is picked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PdfFor {
    Reading,
    /// To show beside the one that is open.
    Beside,
    /// To add its pages in Arrange pages.
    Pages,
}

#[cfg(not(target_os = "ios"))]
mod system {
    use super::*;

    pub fn pick_pdf(_what: PdfFor) -> Option<PathBuf> {
        rfd::FileDialog::new()
            .set_title("Open a PDF")
            .add_filter("PDF", &["pdf"])
            .pick_file()
    }

    pub fn pick_picture() -> Option<PathBuf> {
        rfd::FileDialog::new()
            .add_filter("Pictures", &["png", "jpg", "jpeg"])
            .pick_file()
    }

    /// Pictures for a note.
    pub fn pick_note_pictures(_note: &str) -> Vec<PathBuf> {
        rfd::FileDialog::new()
            .set_title("Add pictures to the note")
            .add_filter("Pictures", &crate::clip::PICTURES)
            .pick_files()
            .unwrap_or_default()
    }

    /// The folder to keep notes in, the same on every device.
    pub fn pick_sync_folder() -> Option<PathBuf> {
        rfd::FileDialog::new()
            .set_title("Folder to keep your notes in")
            .pick_folder()
    }

    /// Asks where to save, then has `write` write the file there. `None`
    /// when the dialog was cancelled.
    pub fn save(
        ask: SaveAs<'_>,
        write: impl FnOnce(&Path) -> Result<()>,
    ) -> Option<Result<String>> {
        let path = rfd::FileDialog::new()
            .set_title(ask.title)
            .set_file_name(ask.file_name)
            .add_filter(ask.kind.0, &[ask.kind.1])
            .save_file()?;
        Some(write(&path).map(|()| path.display().to_string()))
    }

    pub fn clipboard_text() -> Option<String> {
        arboard::Clipboard::new()
            .ok()?
            .get_text()
            .ok()
            .filter(|t| !t.trim().is_empty())
    }

    pub fn clipboard_picture() -> Option<Picture> {
        let img = arboard::Clipboard::new().ok()?.get_image().ok()?;
        Some(Picture {
            width: img.width,
            height: img.height,
            rgba: img.bytes.into_owned(),
        })
    }

    /// Copies a picture. Returns whether it worked.
    pub fn copy_picture(p: &Picture) -> bool {
        arboard::Clipboard::new()
            .and_then(|mut c| {
                c.set_image(arboard::ImageData {
                    width: p.width,
                    height: p.height,
                    bytes: std::borrow::Cow::Borrowed(&p.rgba),
                })
            })
            .is_ok()
    }
}

#[cfg(target_os = "ios")]
mod system {
    use super::*;
    use crate::ios;
    pub use crate::ios::{clipboard_picture, clipboard_text, copy_picture};

    pub fn pick_pdf(what: PdfFor) -> Option<PathBuf> {
        ios::pick_pdf(what);
        None
    }

    pub fn pick_picture() -> Option<PathBuf> {
        ios::pick_background();
        None
    }

    /// Pictures for a note.
    pub fn pick_note_pictures(note: &str) -> Vec<PathBuf> {
        ios::pick_note_pictures(note);
        Vec::new()
    }

    /// The folder to keep notes in, the same on every device.
    pub fn pick_sync_folder() -> Option<PathBuf> {
        ios::pick_sync_folder();
        None
    }

    /// Has `write` make the file, then the iPad asks where to put it. `Some`
    /// only if making it failed.
    pub fn save(
        ask: SaveAs<'_>,
        write: impl FnOnce(&Path) -> Result<()>,
    ) -> Option<Result<String>> {
        // (The other dialogs' words; this one has none, and takes the kind
        // from the name.)
        let _ = (ask.title, ask.kind);
        let made = ios::outgoing_dir().map_err(Into::into).and_then(|dir| {
            let path = dir.join(&ask.file_name);
            write(&path)?;
            Ok(path)
        });
        match made {
            Ok(path) => {
                ios::save(&path);
                None
            }
            Err(e) => Some(Err(e)),
        }
    }
}

pub use system::*;
