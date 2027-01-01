//! Asking for files: the system's Open and Save dialogs, and pictures on
//! the clipboard.
//!
//! On Windows and macOS a dialog answers straight away. Android's pickers
//! are screens of their own, so there the answer comes later, as an
//! [`crate::android::Event`].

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

#[cfg(not(target_os = "android"))]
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

#[cfg(target_os = "android")]
mod system {
    use super::*;
    use crate::android;

    pub fn pick_pdf() -> Option<PathBuf> {
        android::command("pick", &["open", "application/pdf"]);
        None
    }

    pub fn pick_picture() -> Option<PathBuf> {
        android::command("pick", &["background", "image/*"]);
        None
    }

    pub fn pick_note_pictures() -> Vec<PathBuf> {
        android::command("pick", &["notePicture", "image/*"]);
        Vec::new()
    }

    /// Android's folders can't be used as files, so there is none to pick.
    pub fn pick_folder(_title: &str) -> Option<PathBuf> {
        None
    }

    /// Has `write` make the file in the app's own folder, then Android asks
    /// where to put it. `Some` only if making it failed.
    pub fn save(
        ask: SaveAs<'_>,
        write: impl FnOnce(&Path) -> Result<()>,
    ) -> Option<Result<String>> {
        let made = android::outgoing_dir().map_err(Into::into).and_then(|dir| {
            let path = dir.join(&ask.file_name);
            write(&path)?;
            Ok(path)
        });
        match made {
            Ok(path) => {
                let mime = match ask.kind.1 {
                    "pdf" => "application/pdf",
                    "png" => "image/png",
                    _ => "text/markdown",
                };
                android::command("save", &[&path.to_string_lossy(), &ask.file_name, mime]);
                None
            }
            Err(e) => Some(Err(e)),
        }
    }

    pub fn clipboard_text() -> Option<String> {
        android::clipboard_text()
    }

    pub fn clipboard_picture() -> Option<Picture> {
        let img = image::open(android::clipboard_image()?).ok()?.into_rgba8();
        Some(Picture {
            width: img.width() as usize,
            height: img.height() as usize,
            rgba: img.into_raw(),
        })
    }

    /// Copies a picture. Returns whether it worked.
    pub fn copy_picture(p: &Picture) -> bool {
        let Ok(dir) = android::outgoing_dir() else {
            return false;
        };
        let png = dir.join("screenshot.png");
        let saved = image::save_buffer(
            &png,
            &p.rgba,
            p.width as u32,
            p.height as u32,
            image::ColorType::Rgba8,
        );
        if saved.is_ok() {
            android::copy_image(&png);
        }
        saved.is_ok()
    }
}

pub use system::*;
