//! A web view laid over part of the window: draw.io and the Google panel.
//!
//! It is a `wry` child web view.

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

struct View {
    webview: wry::WebView,
    // Kept alive as long as the web view (its data folder).
    _context: wry::WebContext,
}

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

impl View {
    /// (On an iPad, `wry` leaves its view as large as the window.)
    #[cfg(target_os = "ios")]
    fn set_bounds(&self, b: Bounds) {
        use wry::WebViewExtIOS;
        crate::ios::place(&self.webview.webview(), [b.x, b.y], [b.w, b.h]);
    }

    #[cfg(not(target_os = "ios"))]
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
        #[cfg(target_os = "ios")]
        crate::ios::take_keys();
        #[cfg(not(target_os = "ios"))]
        let _ = self.webview.focus_parent();
    }
}

/// Makes the web view, with `bg` behind its page.
pub(crate) fn build(
    builder: wry::WebViewBuilder<'_>,
    window: &impl wry::raw_window_handle::HasWindowHandle,
    bg: wry::RGBA,
) -> wry::Result<wry::WebView> {
    // On an iPad, giving it to the builder sets something that only a Mac's
    // web view has, and the app stops.
    if cfg!(target_os = "ios") {
        let view = builder.build_as_child(window)?;
        view.set_background_color(bg)?;
        return Ok(view);
    }
    builder.with_background_color(bg).build_as_child(window)
}

/// Child web views need a real window: on Linux only X11 (not Wayland).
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

#[cfg(not(target_os = "linux"))]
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
