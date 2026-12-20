//! Look things up from the wheel: Google search in a panel beside the
//! notes, and Claude in the browser.
//!
//! Google runs in a web view inside the window, so a word can be looked up
//! without leaving the page. Claude opens in the default browser instead,
//! where the person is already signed in (Google sign-in refuses embedded
//! web views), with the selected text as the question.

use std::path::Path;

use anyhow::{Context as _, Result};

/// The id of the search panel's embedded view in egui.
pub fn view_id() -> eframe::egui::Id {
    eframe::egui::Id::unique("markitpdf-search-view")
}

/// Percent-encodes `s` for a URL query value.
pub fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Tidies selected text into a query: one line, spaces squeezed, and not
/// too long for a search box.
pub fn query(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut q = words.join(" ");
    if q.chars().count() > 300 {
        q = q.chars().take(300).collect();
    }
    q
}

pub fn google_url(q: &str) -> String {
    if q.is_empty() {
        return "https://www.google.com/".into();
    }
    format!("https://www.google.com/search?q={}", encode(q))
}

/// A new Claude chat with `q` filled in.
pub fn claude_url(q: &str) -> String {
    if q.is_empty() {
        "https://claude.ai/new".into()
    } else {
        format!("https://claude.ai/new?q={}", encode(q))
    }
}

/// Opens `url` in the default browser.
pub fn open_in_browser(url: &str) -> Result<()> {
    let mut cmd = if cfg!(target_os = "macos") {
        let mut c = std::process::Command::new("open");
        c.arg(url);
        c
    } else if cfg!(windows) {
        let mut c = std::process::Command::new("rundll32");
        c.args(["url.dll,FileProtocolHandler", url]);
        c
    } else {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(url);
        c
    };
    cmd.spawn().context("could not open the browser")?;
    Ok(())
}

/// Google in a web view, for the search panel.
pub struct Search {
    webview: wry::WebView,
    _context: wry::WebContext,
    /// What the box at the top of the panel says.
    pub query: String,
    placed: Option<wry::Rect>,
    settle: u32,
}

impl Search {
    pub fn open(
        window: &impl wry::raw_window_handle::HasWindowHandle,
        data_dir: &Path,
        q: &str,
    ) -> Result<Self> {
        crate::diagram::check_window(window)?;
        crate::diagram::platform_init()?;
        let mut context = wry::WebContext::new(Some(data_dir.to_path_buf()));
        let webview = wry::WebViewBuilder::new_with_web_context(&mut context)
            .with_url(google_url(q))
            // Links that want a new window go to the browser.
            .with_new_window_req_handler(|url, _features| {
                let _ = open_in_browser(&url);
                wry::NewWindowResponse::Deny
            })
            .with_background_color((255, 255, 255, 255))
            .with_visible(false)
            .with_accept_first_mouse(true)
            .build_as_child(window)
            .context("could not start the search panel")?;
        Ok(Search {
            webview,
            _context: context,
            query: q.to_string(),
            placed: None,
            settle: 0,
        })
    }

    /// Searches for `q`.
    pub fn search(&mut self, q: &str) {
        self.query = q.to_string();
        let _ = self.webview.load_url(&google_url(q));
    }

    /// The page shown now (to open it in the browser).
    pub fn url(&self) -> String {
        self.webview
            .url()
            .unwrap_or_else(|_| google_url(&self.query))
    }

    pub fn back(&self) {
        let _ = self.webview.evaluate_script("history.back()");
    }

    pub fn pump(&self) {
        crate::diagram::platform_pump();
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
                if !same && cfg!(target_os = "linux") {
                    self.settle = 30;
                }
                let again = self.settle > 0;
                self.settle = self.settle.saturating_sub(1);
                if !same || again {
                    let _ = self.webview.set_bounds(bounds);
                    if self.placed.is_none() {
                        let _ = self.webview.set_visible(true);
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

    pub fn close(self) {
        let _ = self.webview.set_visible(false);
        let _ = self.webview.focus_parent();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queries_are_one_tidy_line() {
        assert_eq!(
            query("  photo-\n synthesis\tin  plants "),
            "photo- synthesis in plants"
        );
        assert_eq!(query(&"a ".repeat(400)).chars().count(), 300);
    }

    #[test]
    fn urls_encode_the_text() {
        assert_eq!(
            google_url("café & tea?"),
            "https://www.google.com/search?q=caf%C3%A9+%26+tea%3F"
        );
        assert_eq!(
            claude_url("what is 2+2"),
            "https://claude.ai/new?q=what+is+2%2B2"
        );
        assert_eq!(claude_url(""), "https://claude.ai/new");
        assert_eq!(google_url(""), "https://www.google.com/");
    }
}
