//! Diagrams in notes, drawn with draw.io.
//!
//! draw.io (<https://github.com/jgraph/drawio>, Apache License 2.0) runs
//! offline in a web view inside the window, from the files that
//! `scripts/fetch-drawio.sh` puts in `desktop/drawio/` (and the release
//! builds copy into the app). It talks to the app with draw.io's embed mode
//! and its JSON message protocol:
//!
//! - draw.io says `init` when it is ready; the app answers with `load` and
//!   the note's diagram.
//! - Every change comes back as `autosave` (and `save` from its Save button),
//!   with the whole diagram as XML, which goes into the note.
//! - When the panel closes, the app asks for an `export` as PNG, the picture
//!   that the note shows.
//!
//! The protocol parts are plain functions, tested below. [`Editor`] owns the
//! web view.

use std::borrow::Cow;
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc;

use anyhow::{Context as _, Result, anyhow};
use base64::Engine as _;
use serde_json::{Value, json};

/// The id of the panel's embedded view in egui.
pub fn view_id() -> eframe::egui::Id {
    eframe::egui::Id::unique("markitpdf-drawio-view")
}

/// The URL scheme the draw.io files are served under.
const SCHEME: &str = "drawio";

/// Where the draw.io files are, if they are anywhere.
pub fn drawio_dir() -> Option<PathBuf> {
    candidate_dirs()
        .into_iter()
        .find(|d| d.join("index.html").is_file() && d.join("js/app.min.js").is_file())
}

/// Places to look for the draw.io folder, most specific first.
fn candidate_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(p) = std::env::var("MARKITPDF_DRAWIO_DIR") {
        dirs.push(PathBuf::from(p));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        // Next to MarkitPDF.exe on Windows; in the app's Resources on a Mac.
        dirs.push(dir.join("drawio"));
        dirs.push(dir.join("../Resources/drawio"));
    }
    if let Ok(cwd) = std::env::current_dir() {
        // Where scripts/fetch-drawio puts it during development.
        dirs.push(cwd.join("drawio"));
    }
    dirs.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("drawio"));
    dirs
}

/// The address of the editor page. `dark` follows the app's look.
pub fn editor_url(dark: bool) -> String {
    // Windows' WebView2 serves custom schemes as http://<scheme>.localhost.
    let base = if cfg!(windows) {
        format!("http://{SCHEME}.localhost")
    } else {
        format!("{SCHEME}://localhost")
    };
    // embed + proto=json: the message protocol. stealth + lockdown: no
    // cloud storage, no network. noSaveBtn: changes save by themselves; the
    // "Save & Exit" button closes the panel.
    format!(
        "{base}/index.html?embed=1&proto=json&spin=1&noSaveBtn=1&saveAndExit=1&noExitBtn=1\
         &stealth=1&lockdown=1&pwa=0&lang=en&libraries=1&dark={}",
        u8::from(dark)
    )
}

/// What draw.io told the app.
#[derive(Debug, Clone, PartialEq)]
pub enum FromDrawio {
    /// Ready for the diagram.
    Init,
    /// The diagram changed (autosave), or its Save button was pressed
    /// (`exit` for "Save & Exit").
    Changed { xml: String, exit: bool },
    /// The PNG asked for with [`export_message`]. `None` when the diagram
    /// has nothing in it.
    Exported { png: Option<Vec<u8>>, xml: String },
    /// Its Exit button.
    Exit,
    /// Anything else (load, configure, …).
    Other,
}

/// Reads one message from draw.io.
pub fn parse_event(msg: &str) -> Option<FromDrawio> {
    let v: Value = serde_json::from_str(msg).ok()?;
    let xml = || v["xml"].as_str().unwrap_or_default().to_string();
    Some(match v["event"].as_str()? {
        "init" => FromDrawio::Init,
        "autosave" => FromDrawio::Changed {
            xml: xml(),
            exit: false,
        },
        "save" => FromDrawio::Changed {
            xml: xml(),
            exit: v["exit"].as_bool().unwrap_or(false),
        },
        "export" => {
            let empty = is_empty_bounds(&v["bounds"]);
            let png = if empty {
                None
            } else {
                v["data"].as_str().and_then(png_from_data_url)
            };
            FromDrawio::Exported { png, xml: xml() }
        }
        "exit" => FromDrawio::Exit,
        _ => FromDrawio::Other,
    })
}

/// draw.io reports the drawing's bounds; zero means nothing is drawn.
fn is_empty_bounds(b: &Value) -> bool {
    let w = b["width"].as_f64().unwrap_or(0.0);
    let h = b["height"].as_f64().unwrap_or(0.0);
    w <= 0.0 && h <= 0.0
}

/// The bytes of a `data:image/png;base64,…` URL.
pub fn png_from_data_url(url: &str) -> Option<Vec<u8>> {
    let b64 = url.strip_prefix("data:image/png;base64,")?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(b64.trim())
        .ok()?;
    bytes.starts_with(b"\x89PNG\r\n\x1a\n").then_some(bytes)
}

/// Opens `xml` in the editor (empty: a new diagram), with autosave on.
pub fn load_message(xml: &str) -> String {
    json!({ "action": "load", "xml": xml, "autosave": 1 }).to_string()
}

/// Asks for the diagram as a PNG, at twice its size so it stays sharp.
pub fn export_message() -> String {
    json!({ "action": "export", "format": "png", "scale": 2, "border": 12 }).to_string()
}

/// JavaScript that delivers `msg` to draw.io (see `diagram_bridge.js`).
fn deliver_script(msg: &str) -> String {
    // A JSON string literal is a valid JavaScript string literal.
    let lit = serde_json::to_string(msg).unwrap_or_else(|_| "\"\"".into());
    format!("window.__markit && window.__markit.send({lit});")
}

/// The file under `root` that a request for `path` means, if it is one.
/// Refuses anything that would leave `root`.
pub fn resolve(root: &Path, path: &str) -> Option<PathBuf> {
    let path = percent_decode(path.split(['?', '#']).next().unwrap_or(""));
    let rel = path.trim_start_matches('/');
    let rel = if rel.is_empty() { "index.html" } else { rel };
    let rel = Path::new(rel);
    if !rel.components().all(|c| matches!(c, Component::Normal(_))) {
        return None;
    }
    let file = root.join(rel);
    file.is_file().then_some(file)
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Ok(v) =
                u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or(""), 16)
        {
            out.push(v);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The content type for a file, by its extension.
pub fn mime_for(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("html" | "htm") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json",
        Some("txt") => "text/plain; charset=utf-8",
        Some("xml") => "application/xml",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("gif") => "image/gif",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("ico") => "image/x-icon",
        Some("webp") => "image/webp",
        Some("woff") => "font/woff",
        Some("woff2") => "font/woff2",
        Some("ttf") => "font/ttf",
        Some("otf") => "font/otf",
        Some("wasm") => "application/wasm",
        _ => "application/octet-stream",
    }
}

fn respond(root: &Path, path: &str) -> wry::http::Response<Cow<'static, [u8]>> {
    let found = resolve(root, path).and_then(|f| std::fs::read(&f).ok().map(|b| (f, b)));
    let builder = wry::http::Response::builder().header("Access-Control-Allow-Origin", "*");
    let res = match found {
        Some((file, bytes)) => builder
            .status(200)
            .header("Content-Type", mime_for(&file))
            .body(Cow::Owned(bytes)),
        None => builder.status(404).body(Cow::Borrowed(&b""[..])),
    };
    res.unwrap_or_else(|_| wry::http::Response::new(Cow::Borrowed(&b""[..])))
}

/// Where the editor is in its life.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stage {
    /// Waiting for draw.io to start.
    Loading,
    /// Drawing.
    Ready,
    /// Asked for the picture; closes when it comes (or after a while).
    Closing(std::time::Instant),
}

/// draw.io in a web view, for one note.
pub struct Editor {
    webview: wry::WebView,
    // Kept alive as long as the web view (its data folder).
    _context: wry::WebContext,
    rx: mpsc::Receiver<String>,
    pub doc_id: String,
    pub note_id: String,
    /// The diagram to open when draw.io is ready.
    xml: String,
    pub stage: Stage,
    /// Where the view was last put, in physical pixels.
    placed: Option<wry::Rect>,
    /// Frames left to set the same bounds again (Linux, see `place`).
    settle: u32,
}

impl Editor {
    /// Opens draw.io in `window` for the note `note_id`, with its diagram
    /// `xml` (empty for a new one). The view starts hidden until the panel
    /// places it.
    pub fn open(
        window: &impl wry::raw_window_handle::HasWindowHandle,
        data_dir: &Path,
        doc_id: &str,
        note_id: &str,
        xml: &str,
        dark: bool,
        repaint: eframe::egui::Context,
    ) -> Result<Self> {
        let root = drawio_dir().ok_or_else(|| {
            anyhow!("the draw.io files are missing (run scripts/fetch-drawio.sh)")
        })?;
        check_window(window)?;
        platform_init()?;
        let (tx, rx) = mpsc::channel::<String>();
        let mut context = wry::WebContext::new(Some(data_dir.to_path_buf()));
        let bg = if dark {
            (30, 30, 30, 255)
        } else {
            (255, 255, 255, 255)
        };
        let builder = wry::WebViewBuilder::new_with_web_context(&mut context)
            .with_url(editor_url(dark))
            .with_initialization_script_for_main_only(include_str!("diagram_bridge.js"), true)
            .with_asynchronous_custom_protocol(SCHEME.into(), move |_id, request, responder| {
                let root = root.clone();
                let path = request.uri().path().to_string();
                // Read files off the UI thread; app.min.js is large.
                std::thread::spawn(move || responder.respond(respond(&root, &path)));
            })
            .with_ipc_handler(move |req| {
                let _ = tx.send(req.into_body());
                repaint.request_repaint();
            })
            // Links (Help, the draw.io site) don't take over the panel.
            .with_navigation_handler(|url| {
                url.starts_with(&format!("{SCHEME}:"))
                    || url.starts_with(&format!("http://{SCHEME}.localhost"))
                    || url.starts_with("about:")
                    || url.starts_with("data:")
                    || url.starts_with("blob:")
            })
            .with_new_window_req_handler(|_url, _features| wry::NewWindowResponse::Deny)
            .with_background_color(bg)
            .with_visible(false)
            .with_focused(true)
            // On a Mac, the first click in an inactive window already draws.
            .with_accept_first_mouse(true)
            .with_devtools(cfg!(debug_assertions));
        let webview = builder
            .build_as_child(window)
            .context("could not start the diagram editor")?;
        Ok(Editor {
            webview,
            _context: context,
            rx,
            doc_id: doc_id.to_string(),
            note_id: note_id.to_string(),
            xml: xml.to_string(),
            stage: Stage::Loading,
            placed: None,
            settle: 0,
        })
    }

    /// The messages that came in since the last call. Answers `init` with
    /// the diagram by itself.
    pub fn poll(&mut self) -> Vec<FromDrawio> {
        platform_pump();
        let mut out = Vec::new();
        while let Ok(msg) = self.rx.try_recv() {
            let Some(ev) = parse_event(&msg) else {
                continue;
            };
            if ev == FromDrawio::Init {
                let load = load_message(&self.xml);
                self.send(&load);
                if self.stage == Stage::Loading {
                    self.stage = Stage::Ready;
                }
            }
            out.push(ev);
        }
        out
    }

    fn send(&self, msg: &str) {
        let _ = self.webview.evaluate_script(&deliver_script(msg));
    }

    /// Asks for the picture and closes when it arrives.
    pub fn start_closing(&mut self) {
        if !matches!(self.stage, Stage::Closing(_)) {
            if self.stage == Stage::Ready {
                self.send(&export_message());
                self.stage = Stage::Closing(std::time::Instant::now());
            } else {
                // Never got going: nothing to wait for.
                self.stage =
                    Stage::Closing(std::time::Instant::now() - std::time::Duration::from_secs(60));
            }
        }
    }

    /// Asks for a fresh picture without closing.
    pub fn request_picture(&self) {
        if self.stage == Stage::Ready {
            self.send(&export_message());
        }
    }

    /// Puts the view at `rect` (in egui points), or hides it.
    pub fn place(&mut self, rect: Option<eframe::egui::Rect>, pixels_per_point: f32) {
        match rect {
            Some(r) if r.width() >= 1.0 && r.height() >= 1.0 => {
                let ppp = pixels_per_point as f64;
                let bounds = wry::Rect {
                    position: wry::dpi::PhysicalPosition::new(
                        (r.min.x as f64 * ppp).round() as i32,
                        (r.min.y as f64 * ppp).round() as i32,
                    )
                    .into(),
                    size: wry::dpi::PhysicalSize::new(
                        (r.width() as f64 * ppp).round() as u32,
                        (r.height() as f64 * ppp).round() as u32,
                    )
                    .into(),
                };
                let same = self.placed.is_some_and(|p| {
                    p.position.to_physical::<i32>(1.0) == bounds.position.to_physical::<i32>(1.0)
                        && p.size.to_physical::<u32>(1.0) == bounds.size.to_physical::<u32>(1.0)
                });
                // WebKitGTK only takes a new size once GTK has run, so on
                // Linux the bounds are set again for a few frames.
                if !same && cfg!(target_os = "linux") {
                    self.settle = 30;
                }
                let again = self.settle > 0;
                self.settle = self.settle.saturating_sub(1);
                if !same || again {
                    let _ = self.webview.set_bounds(bounds);
                    if self.placed.is_none() {
                        let _ = self.webview.set_visible(true);
                        let _ = self.webview.focus();
                    }
                    self.placed = Some(bounds);
                }
            }
            _ => {
                if self.placed.take().is_some() {
                    let _ = self.webview.set_visible(false);
                }
            }
        }
    }

    /// Gives the keyboard back to the app's window.
    pub fn release_focus(&self) {
        let _ = self.webview.set_visible(false);
        let _ = self.webview.focus_parent();
    }
}

/// Child web views need a real window: on Linux only X11 (not Wayland).
pub(crate) fn check_window(window: &impl wry::raw_window_handle::HasWindowHandle) -> Result<()> {
    use wry::raw_window_handle::RawWindowHandle;
    let handle = window
        .window_handle()
        .map_err(|e| anyhow!("no window for the diagram editor ({e})"))?;
    match handle.as_raw() {
        RawWindowHandle::Wayland(_) => Err(anyhow!(
            "diagrams need X11 on Linux (start with WAYLAND_DISPLAY unset)"
        )),
        _ => Ok(()),
    }
}

/// WebKitGTK needs GTK started on this thread (Linux only).
#[cfg(target_os = "linux")]
pub(crate) fn platform_init() -> Result<()> {
    if !gtk::is_initialized_main_thread() {
        gtk::init().map_err(|e| anyhow!("could not start GTK for the diagram editor ({e})"))?;
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn platform_init() -> Result<()> {
    Ok(())
}

/// Lets WebKitGTK run its events (Linux only; elsewhere the system does it).
#[cfg(target_os = "linux")]
pub(crate) fn platform_pump() {
    while gtk::events_pending() {
        gtk::main_iteration_do(false);
    }
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn platform_pump() {}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG_1PX: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

    #[test]
    fn reads_drawio_events() {
        assert_eq!(parse_event(r#"{"event":"init"}"#), Some(FromDrawio::Init));
        assert_eq!(
            parse_event(r#"{"event":"autosave","xml":"<mxfile/>"}"#),
            Some(FromDrawio::Changed {
                xml: "<mxfile/>".into(),
                exit: false
            })
        );
        assert_eq!(
            parse_event(r#"{"event":"save","xml":"<a/>","exit":true}"#),
            Some(FromDrawio::Changed {
                xml: "<a/>".into(),
                exit: true
            })
        );
        assert_eq!(parse_event(r#"{"event":"exit"}"#), Some(FromDrawio::Exit));
        assert_eq!(
            parse_event(r#"{"event":"load","xml":""}"#),
            Some(FromDrawio::Other)
        );
        assert_eq!(parse_event("not json"), None);
        assert_eq!(parse_event(r#"{"action":"load"}"#), None);
    }

    #[test]
    fn export_gives_the_png_unless_the_diagram_is_empty() {
        let msg = format!(
            r#"{{"event":"export","format":"png","data":"data:image/png;base64,{PNG_1PX}","xml":"<x/>","bounds":{{"x":1,"y":2,"width":120,"height":60}}}}"#
        );
        match parse_event(&msg) {
            Some(FromDrawio::Exported {
                png: Some(png),
                xml,
            }) => {
                assert!(png.starts_with(b"\x89PNG"));
                assert_eq!(xml, "<x/>");
            }
            other => panic!("{other:?}"),
        }
        let empty = format!(
            r#"{{"event":"export","data":"data:image/png;base64,{PNG_1PX}","xml":"<x/>","bounds":{{"x":0,"y":0,"width":0,"height":0}}}}"#
        );
        assert_eq!(
            parse_event(&empty),
            Some(FromDrawio::Exported {
                png: None,
                xml: "<x/>".into()
            })
        );
        // Not a PNG.
        assert_eq!(png_from_data_url("data:image/png;base64,aGVsbG8="), None);
        assert_eq!(
            png_from_data_url("data:image/svg+xml;base64,aGVsbG8="),
            None
        );
    }

    #[test]
    fn messages_to_drawio_are_json() {
        let v: Value = serde_json::from_str(&load_message("<mxfile/>")).unwrap();
        assert_eq!(v["action"], "load");
        assert_eq!(v["xml"], "<mxfile/>");
        assert_eq!(v["autosave"], 1);
        let v: Value = serde_json::from_str(&export_message()).unwrap();
        assert_eq!(v["action"], "export");
        assert_eq!(v["format"], "png");
        // Quotes and line breaks in a diagram can't break out of the script.
        let s = deliver_script(&load_message("<a b=\"1\">\n</script>'"));
        assert!(s.starts_with("window.__markit && window.__markit.send(\""));
        assert!(!s.contains('\n'));
    }

    #[test]
    fn serves_only_files_inside_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("js")).unwrap();
        std::fs::write(dir.path().join("index.html"), "<html>").unwrap();
        std::fs::write(dir.path().join("js/a b.js"), "x").unwrap();
        let root = dir.path();
        assert_eq!(resolve(root, "/"), Some(root.join("index.html")));
        assert_eq!(
            resolve(root, "/index.html?embed=1"),
            Some(root.join("index.html"))
        );
        assert_eq!(resolve(root, "/js/a%20b.js"), Some(root.join("js/a b.js")));
        assert_eq!(resolve(root, "/../secret"), None);
        assert_eq!(resolve(root, "/js/%2e%2e/%2e%2e/secret"), None);
        assert_eq!(resolve(root, "/missing.js"), None);
        assert_eq!(
            mime_for(Path::new("x/app.min.js")),
            "text/javascript; charset=utf-8"
        );
        assert_eq!(mime_for(Path::new("a.SVG")), "image/svg+xml");
        let res = respond(root, "/index.html");
        assert_eq!(res.status(), 200);
        assert_eq!(respond(root, "/nope").status(), 404);
    }

    #[test]
    fn editor_url_is_embed_mode_and_offline() {
        let url = editor_url(true);
        for part in ["embed=1", "proto=json", "stealth=1", "dark=1"] {
            assert!(url.contains(part), "{url}");
        }
        if cfg!(windows) {
            assert!(url.starts_with("http://drawio.localhost/index.html?"));
        } else {
            assert!(url.starts_with("drawio://localhost/index.html?"));
        }
    }
}
