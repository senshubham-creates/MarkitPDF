//! Asking for files: the system's Open and Save dialogs, and pictures on
//! the clipboard.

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

mod system {
    use super::*;

    pub fn pick_pdf() -> Option<PathBuf> {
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
    pub fn pick_note_pictures() -> Vec<PathBuf> {
        rfd::FileDialog::new()
            .set_title("Add pictures to the note")
            .add_filter("Pictures", &crate::clip::PICTURES)
            .pick_files()
            .unwrap_or_default()
    }

    pub fn pick_folder(title: &str) -> Option<PathBuf> {
        rfd::FileDialog::new().set_title(title).pick_folder()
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

pub use system::*;
