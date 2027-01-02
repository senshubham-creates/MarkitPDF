//! Text and pictures taken from the Google panel, or from files, for a note.
//!
//! The panel can show any web page, so nothing from it is trusted: a message
//! counts only with the panel's own key (see `clip.js`), pictures come only
//! from http and https addresses or from the message itself, and their sizes
//! are limited.

use std::io::Cursor;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context as _, Result, bail, ensure};
use base64::Engine as _;
use serde::Deserialize;

use crate::files::Picture;

/// Longest text taken, in characters.
const MAX_TEXT: usize = 20_000;
/// Largest picture file, in bytes.
const MAX_FILE: usize = 25 * 1024 * 1024;
/// Most pixels a picture may have on a side before and after it is read.
const MAX_SIDE: u32 = 16_000;
const KEEP_SIDE: u32 = 2400;

/// The picture files that can go in a note.
pub const PICTURES: [&str; 5] = ["png", "jpg", "jpeg", "webp", "gif"];

/// Something for a note.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Clip {
    Text {
        text: String,
    },
    Picture {
        /// An http, https or data address.
        src: String,
    },
}

/// What the page in the panel says. Places are in its physical pixels.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "do", rename_all = "lowercase")]
pub enum Message {
    Add {
        #[serde(flatten)]
        clip: Clip,
    },
    Copy {
        text: String,
    },
    Drag {
        #[serde(flatten)]
        clip: Clip,
        x: f32,
        y: f32,
    },
    Move {
        x: f32,
        y: f32,
    },
    Drop {
        x: f32,
        y: f32,
    },
    Cancel,
}

/// The script for the panel's pages, and the key its messages start with.
pub fn script() -> (String, String) {
    let key = uuid::Uuid::new_v4().simple().to_string();
    (include_str!("clip.js").replace("__KEY__", &key), key)
}

/// Reads a message from the page; `None` unless it is from our script.
pub fn message(key: &str, raw: &str) -> Option<Message> {
    // (A picture inside a message is a third larger than its file.)
    if raw.len() > MAX_FILE * 3 / 2 {
        return None;
    }
    let mut m: Message = serde_json::from_str(raw.strip_prefix(key)?).ok()?;
    match &mut m {
        Message::Copy { text }
        | Message::Add {
            clip: Clip::Text { text },
        }
        | Message::Drag {
            clip: Clip::Text { text },
            ..
        } => {
            *text = tidy(text);
            if text.is_empty() {
                return None;
            }
        }
        _ => {}
    }
    Some(m)
}

/// Page text for a note: no odd characters, no runs of empty lines.
fn tidy(text: &str) -> String {
    let mut out = String::new();
    let mut empty = 0;
    for line in text.replace("\r\n", "\n").split(['\n', '\r']) {
        let line: String = line
            .chars()
            .map(|c| if c == '\t' || c == '\u{a0}' { ' ' } else { c })
            .filter(|c| !c.is_control() && !matches!(c, '\u{200b}' | '\u{feff}'))
            .collect();
        let line = line.trim_end();
        empty = if line.is_empty() { empty + 1 } else { 0 };
        if empty < 2 {
            out.push_str(line);
            out.push('\n');
        }
    }
    let out: String = out.trim().chars().take(MAX_TEXT).collect();
    out.trim_end().to_string()
}

/// Gets a picture from its address. Takes a while: not for the UI thread.
pub fn picture(src: &str) -> Result<Picture> {
    if src
        .get(..5)
        .is_some_and(|s| s.eq_ignore_ascii_case("data:"))
    {
        return decode(&from_data_url(src)?);
    }
    ensure!(crate::web::is_web(src), "that isn't a web address");
    let mut res = crate::notion::https_agent(Duration::from_secs(30))
        .get(src)
        .header("User-Agent", "Mozilla/5.0 (compatible; MarkitPDF)")
        .header("Accept", "image/png,image/jpeg,image/webp,image/gif")
        .call()
        .context("could not reach the picture's website")?;
    ensure!(
        res.status().is_success(),
        "the picture's website refused ({})",
        res.status().as_u16()
    );
    let bytes = res
        .body_mut()
        .with_config()
        .limit(MAX_FILE as u64)
        .read_to_vec()
        .context("the picture could not be loaded")?;
    decode(&bytes)
}

/// Reads a picture file.
pub fn picture_file(path: &Path) -> Result<Picture> {
    let size = std::fs::metadata(path)?.len();
    ensure!(size <= MAX_FILE as u64, "that picture is too large");
    decode(&std::fs::read(path)?)
}

/// Whether this file is a picture, by its name.
pub fn is_picture(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| PICTURES.iter().any(|p| p.eq_ignore_ascii_case(e)))
}

fn from_data_url(src: &str) -> Result<Vec<u8>> {
    let Some((head, body)) = src.split_once(',') else {
        bail!("that picture is empty");
    };
    ensure!(
        head.to_ascii_lowercase().ends_with(";base64"),
        "that kind of picture can't be added"
    );
    // (Pages may write + / = as %2B %2F %3D.)
    let body = body
        .replace("%2B", "+")
        .replace("%2F", "/")
        .replace("%3D", "=");
    base64::engine::general_purpose::STANDARD
        .decode(body.trim())
        .context("that picture is damaged")
}

fn decode(bytes: &[u8]) -> Result<Picture> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    ensure!(
        reader.format().is_some(),
        "that kind of picture can't be added"
    );
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(512 * 1024 * 1024);
    reader.limits(limits);
    let mut img = reader
        .decode()
        .context("that kind of picture can't be added")?;
    if img.width().max(img.height()) > KEEP_SIDE {
        img = img.resize(KEEP_SIDE, KEEP_SIDE, image::imageops::FilterType::Triangle);
    }
    let img = img.to_rgba8();
    Ok(Picture {
        width: img.width() as usize,
        height: img.height() as usize,
        rgba: img.into_raw(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(w, h, image::Rgba([9, 8, 7, 255]))
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }

    #[test]
    fn only_messages_with_the_key_count() {
        let (js, key) = script();
        assert!(js.contains(&key) && !js.contains("__KEY__"));
        assert_ne!(key, script().1);
        let body = r#"{"do":"add","kind":"text","text":"a\u0000b\n\n\n\nc "}"#;
        assert_eq!(message(&key, body), None);
        assert_eq!(message(&key, &format!("{}{body}", "0".repeat(32))), None);
        assert_eq!(
            message(&key, &format!("{key}{body}")),
            Some(Message::Add {
                clip: Clip::Text {
                    text: "ab\n\nc".into()
                }
            })
        );
        let drag = format!(r#"{key}{{"do":"drag","kind":"picture","src":"x","x":1,"y":2.5}}"#);
        assert!(matches!(message(&key, &drag), Some(Message::Drag { y, .. }) if y == 2.5));
        let blank = format!(r#"{key}{{"do":"copy","text":" \n "}}"#);
        assert_eq!(message(&key, &blank), None);
    }

    #[test]
    fn pictures_come_from_the_web_or_the_message_only() {
        for bad in ["file:///etc/passwd", "/etc/passwd", "ftp://a.org/x.png", ""] {
            assert!(picture(bad).is_err(), "{bad}");
        }
        let b64 = base64::engine::general_purpose::STANDARD.encode(png(3, 2));
        let p = picture(&format!("data:image/png;base64,{b64}")).unwrap();
        assert_eq!((p.width, p.height, p.rgba[0]), (3, 2, 9));
        assert!(picture("data:text/html,<b>x</b>").is_err());
        assert!(picture("data:image/png;base64,AAAA").is_err());
    }

    #[test]
    fn large_pictures_are_made_smaller() {
        let p = decode(&png(4800, 30)).unwrap();
        assert_eq!((p.width, p.height), (2400, 15));
        assert!(decode(&png(MAX_SIDE + 1, 1)).is_err());
    }
}
