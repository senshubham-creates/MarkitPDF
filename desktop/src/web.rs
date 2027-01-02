//! Look things up from the wheel: Google search in a panel beside the
//! notes, and Claude in the browser.
//!
//! Google runs in a web view inside the window, so a word can be looked up
//! without leaving the page. Claude opens in the default browser instead,
//! where the person is already signed in (Google sign-in refuses embedded
//! web views), with the selected text as the question.

use std::path::Path;

#[cfg(not(target_os = "android"))]
use anyhow::Context as _;
use anyhow::Result;

use crate::webpanel::WebPanel;

/// The id of the search panel's embedded view in egui.
pub fn view_id() -> eframe::egui::Id {
    eframe::egui::Id::unique("markitpdf-search-view")
}

#[cfg(not(target_os = "android"))]
const MOBILE_UA: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_5 like Mac OS X) \
AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.5 Mobile/15E148 Safari/604.1";

/// Percent-encodes `s` for a URL query value.
pub fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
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

/// Whether `url` is a web page's address (and not a file's or an app's).
pub fn is_web(url: &str) -> bool {
    let web = |scheme: &str| {
        url.get(..scheme.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(scheme))
            && url.len() > scheme.len()
    };
    (web("https://") || web("http://")) && !url.chars().any(char::is_control)
}

/// A new Claude chat with `q` filled in.
pub fn claude_url(q: &str) -> String {
    if q.is_empty() {
        "https://claude.ai/new".into()
    } else {
        format!("https://claude.ai/new?q={}", encode(q))
    }
}

/// A new chat in the Claude desktop app with `q` filled in.
pub fn claude_app_url(q: &str) -> String {
    if q.is_empty() {
        "claude://claude.ai/new".into()
    } else {
        format!("claude://claude.ai/new?q={}", encode(q))
    }
}

/// Asks Claude about `q`. Android opens the Claude app when it is there
/// (it takes claude.ai links) and the browser otherwise.
#[cfg(target_os = "android")]
pub fn ask_claude(q: &str) -> Result<&'static str> {
    crate::android::open_url(&claude_url(q));
    Ok("the Claude app or your browser")
}

/// Opens `url` in the default browser (or the app that owns it).
#[cfg(target_os = "android")]
pub fn open_in_browser(url: &str) -> Result<()> {
    crate::android::open_url(url);
    Ok(())
}

/// Whether something (the Claude desktop app) opens `claude://` links.
#[cfg(not(target_os = "android"))]
fn claude_app_installed() -> bool {
    use std::process::{Command, Stdio};
    let quiet = |mut c: Command| {
        c.stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output()
            .map(|o| o.status.success() && !String::from_utf8_lossy(&o.stdout).trim().is_empty())
            .unwrap_or(false)
    };
    if cfg!(target_os = "macos") {
        let home = std::env::var("HOME").unwrap_or_default();
        if Path::new("/Applications/Claude.app").exists()
            || Path::new(&home).join("Applications/Claude.app").exists()
        {
            return true;
        }
        // Anywhere else: ask Spotlight for the app's bundle id.
        let mut c = Command::new("mdfind");
        c.arg("kMDItemCFBundleIdentifier == 'com.anthropic.claudefordesktop'");
        quiet(c)
    } else if cfg!(windows) {
        let mut c = Command::new("reg");
        c.args(["query", r"HKCU\Software\Classes\claude"]);
        let mut c2 = Command::new("reg");
        c2.args(["query", r"HKCR\claude"]);
        quiet(c) || quiet(c2)
    } else {
        let mut c = Command::new("xdg-mime");
        c.args(["query", "default", "x-scheme-handler/claude"]);
        quiet(c)
    }
}

/// Asks Claude about `q`: in the Claude desktop app when it is installed,
/// otherwise in the browser. Returns where it went.
#[cfg(not(target_os = "android"))]
pub fn ask_claude(q: &str) -> Result<&'static str> {
    if claude_app_installed() && open_with_system(&claude_app_url(q)).is_ok() {
        return Ok("the Claude app");
    }
    open_in_browser(&claude_url(q))?;
    Ok("your browser")
}

/// Opens the web page `url` in the default browser. Addresses come from pages
/// too, so anything else (a file, another app's own scheme) is refused: the
/// system would open it, whatever it is.
#[cfg(not(target_os = "android"))]
pub fn open_in_browser(url: &str) -> Result<()> {
    anyhow::ensure!(is_web(url), "that isn't a web address");
    open_with_system(url)
}

/// Hands `url` to whatever opens it. Only for addresses made by the app.
#[cfg(not(target_os = "android"))]
fn open_with_system(url: &str) -> Result<()> {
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
    panel: WebPanel,
    /// What the box at the top of the panel says.
    pub query: String,
    /// What its pages send (see `clip.js`), and the key that proves it is
    /// our script talking.
    #[cfg(not(target_os = "android"))]
    sent: std::sync::mpsc::Receiver<String>,
    #[cfg(not(target_os = "android"))]
    key: String,
    /// Where the page is in the window.
    at: eframe::egui::Pos2,
}

impl Search {
    /// Android: one of the system's web views, laid over the app.
    #[cfg(target_os = "android")]
    pub fn open<W>(
        _window: &W,
        _data_dir: &Path,
        q: &str,
        _repaint: eframe::egui::Context,
    ) -> Result<Self> {
        Ok(Search {
            // Its own browser name already is a phone's.
            panel: WebPanel::open("search", &google_url(q), "", "", false),
            query: q.to_string(),
            at: Default::default(),
        })
    }

    #[cfg(not(target_os = "android"))]
    pub fn open(
        window: &impl wry::raw_window_handle::HasWindowHandle,
        data_dir: &Path,
        q: &str,
        repaint: eframe::egui::Context,
    ) -> Result<Self> {
        crate::webpanel::check_window(window)?;
        crate::webpanel::platform_init()?;
        let mut context = wry::WebContext::new(Some(data_dir.to_path_buf()));
        let (script, key) = crate::clip::script();
        let (tx, sent) = std::sync::mpsc::channel::<String>();
        let webview = wry::WebViewBuilder::new_with_web_context(&mut context)
            .with_url(google_url(q))
            // A phone's browser name, so Google lays its page out to fit
            // the narrow panel instead of a full desktop width.
            .with_user_agent(MOBILE_UA)
            // "Add to note" on text and pictures.
            .with_initialization_script_for_main_only(script, true)
            .with_ipc_handler(move |req| {
                let _ = tx.send(req.into_body());
                repaint.request_repaint();
            })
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
            panel: WebPanel::new(webview, context),
            query: q.to_string(),
            sent,
            key,
            at: Default::default(),
        })
    }

    /// Searches for `q`.
    pub fn search(&mut self, q: &str) {
        self.query = q.to_string();
        self.panel.load_url(&google_url(q));
    }

    /// What the page sent since the last time, each with the place its
    /// positions count from.
    pub fn messages(&self) -> Vec<(crate::clip::Message, eframe::egui::Pos2)> {
        #[cfg(target_os = "android")]
        return Vec::new();
        #[cfg(not(target_os = "android"))]
        self.sent
            .try_iter()
            .filter_map(|raw| Some((crate::clip::message(&self.key, &raw)?, self.at)))
            .collect()
    }

    /// The page shown now (to open it in the browser).
    pub fn url(&self) -> String {
        self.panel.url().unwrap_or_else(|| google_url(&self.query))
    }

    pub fn back(&self) {
        self.panel.run_script("history.back()");
    }

    pub fn pump(&self) {
        crate::webpanel::platform_pump();
    }

    /// Puts the view at `rect` (in egui points), or hides it.
    pub fn place(&mut self, rect: Option<eframe::egui::Rect>, pixels_per_point: f32) {
        if let Some(r) = rect {
            self.at = r.min;
        }
        self.panel.place(rect, pixels_per_point, false);
    }

    pub fn close(self) {
        self.panel.close();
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
    fn only_web_pages_open() {
        assert!(is_web("https://a.org/x") && is_web("HTTP://a.org"));
        for bad in [
            "file:///C:/Windows/System32/calc.exe",
            "file://server/share/x.exe",
            r"\\server\share\x.exe",
            "ms-settings:about",
            "javascript:alert(1)",
            " https://a.org",
            "https://a.org/\nx",
            "https://",
            "é",
            "",
        ] {
            assert!(!is_web(bad), "{bad}");
            #[cfg(not(target_os = "android"))]
            assert!(open_in_browser(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn urls_encode_the_text() {
        assert_eq!(
            google_url("café & tea?"),
            "https://www.google.com/search?q=caf%C3%A9%20%26%20tea%3F"
        );
        assert_eq!(
            claude_url("what is 2+2"),
            "https://claude.ai/new?q=what%20is%202%2B2"
        );
        assert_eq!(
            claude_app_url("what is 2+2"),
            "claude://claude.ai/new?q=what%20is%202%2B2"
        );
        assert_eq!(claude_url(""), "https://claude.ai/new");
        assert_eq!(google_url(""), "https://www.google.com/");
    }
}
