//! A web view laid over part of the window: draw.io and the Google panel.
//!
//! On Windows and macOS this is a `wry` child web view. On Android it is one
//! of the system's own web views, which the Java side puts over the app.

use eframe::egui;

/// Where a view sits, in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Bounds {
    x: i32,
    y: i32,
    w: u32,
    h: u32,
}

pub struct WebPanel {
    view: View,
    placed: Option<Bounds>,
    /// Frames left to set the same bounds again (Linux, see `place`).
    settle: u32,
}

impl WebPanel {
    /// Puts the view at `rect` (in egui points), or hides it. With `focus`
    /// it takes the keyboard when it first shows.
    pub fn place(&mut self, rect: Option<egui::Rect>, pixels_per_point: f32, focus: bool) {
        let Some(r) = rect.filter(|r| r.width() >= 1.0 && r.height() >= 1.0) else {
            if self.placed.take().is_some() {
                self.view.hide();
            }
            return;
        };
        let bounds = Bounds {
            x: (r.min.x * pixels_per_point).round() as i32,
            y: (r.min.y * pixels_per_point).round() as i32,
            w: (r.width() * pixels_per_point).round() as u32,
            h: (r.height() * pixels_per_point).round() as u32,
        };
        let same = self.placed == Some(bounds);
        // WebKitGTK only takes a new size once GTK has run, so on Linux the
        // bounds are set again for a few frames.
        if !same && cfg!(target_os = "linux") {
            self.settle = 30;
        }
        let again = self.settle > 0;
        self.settle = self.settle.saturating_sub(1);
        if !same || again {
            self.view.set_bounds(bounds);
            if self.placed.is_none() {
                self.view.show(focus);
            }
            self.placed = Some(bounds);
        }
    }

    pub fn run_script(&self, js: &str) {
        self.view.run_script(js);
    }

    pub fn load_url(&self, url: &str) {
        self.view.load_url(url);
    }

    /// The address shown now, if known.
    pub fn url(&self) -> Option<String> {
        self.view.url()
    }

    /// Hides the view and gives the keyboard back to the app's window.
    pub fn close(&self) {
        self.view.close();
    }
}

#[cfg(not(target_os = "android"))]
struct View {
    webview: wry::WebView,
    // Kept alive as long as the web view (its data folder).
    _context: wry::WebContext,
}

#[cfg(not(target_os = "android"))]
impl WebPanel {
    pub fn new(webview: wry::WebView, context: wry::WebContext) -> Self {
        WebPanel {
            view: View {
                webview,
                _context: context,
            },
            placed: None,
            settle: 0,
        }
    }
}

#[cfg(not(target_os = "android"))]
impl View {
    fn set_bounds(&self, b: Bounds) {
        let _ = self.webview.set_bounds(wry::Rect {
            position: wry::dpi::PhysicalPosition::new(b.x, b.y).into(),
            size: wry::dpi::PhysicalSize::new(b.w, b.h).into(),
        });
    }

    fn show(&self, focus: bool) {
        let _ = self.webview.set_visible(true);
        if focus {
            let _ = self.webview.focus();
        }
    }

    fn hide(&self) {
        let _ = self.webview.set_visible(false);
    }

    fn run_script(&self, js: &str) {
        let _ = self.webview.evaluate_script(js);
    }

    fn load_url(&self, url: &str) {
        let _ = self.webview.load_url(url);
    }

    fn url(&self) -> Option<String> {
        self.webview.url().ok()
    }

    fn close(&self) {
        self.hide();
        let _ = self.webview.focus_parent();
    }
}

/// Android's web view, by the name the Java side knows it by.
#[cfg(target_os = "android")]
struct View(&'static str);

#[cfg(target_os = "android")]
impl WebPanel {
    /// Opens `url` in a hidden web view. `script` runs before the page's
    /// own scripts; `agent` is the browser name (empty: the system's).
    pub fn open(name: &'static str, url: &str, agent: &str, script: &str, dark: bool) -> Self {
        let dark = if dark { "1" } else { "0" };
        crate::android::command("webOpen", &[name, url, agent, script, dark]);
        WebPanel {
            view: View(name),
            placed: None,
            settle: 0,
        }
    }
}

#[cfg(target_os = "android")]
impl View {
    fn set_bounds(&self, b: Bounds) {
        let [x, y, w, h] = [b.x, b.y, b.w as i32, b.h as i32].map(|v| v.to_string());
        crate::android::command("webPlace", &[self.0, &x, &y, &w, &h]);
    }

    fn show(&self, focus: bool) {
        let focus = if focus { "1" } else { "0" };
        crate::android::command("webShow", &[self.0, focus]);
    }

    fn hide(&self) {
        crate::android::command("webHide", &[self.0]);
    }

    fn run_script(&self, js: &str) {
        crate::android::command("webScript", &[self.0, js]);
    }

    fn load_url(&self, url: &str) {
        crate::android::command("webLoad", &[self.0, url]);
    }

    fn url(&self) -> Option<String> {
        crate::android::page_url()
    }

    fn close(&self) {
        crate::android::command("webClose", &[self.0]);
    }
}

/// Child web views need a real window: on Linux only X11 (not Wayland).
#[cfg(not(target_os = "android"))]
pub(crate) fn check_window(
    window: &impl wry::raw_window_handle::HasWindowHandle,
) -> anyhow::Result<()> {
    use anyhow::anyhow;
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
pub(crate) fn platform_init() -> anyhow::Result<()> {
    if !gtk::is_initialized_main_thread() {
        gtk::init()
            .map_err(|e| anyhow::anyhow!("could not start GTK for the diagram editor ({e})"))?;
    }
    Ok(())
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub(crate) fn platform_init() -> anyhow::Result<()> {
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
