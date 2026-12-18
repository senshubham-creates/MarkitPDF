// Release builds on Windows open no console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use eframe::egui;
use markitpdf::app::MarkitApp;

fn main() -> eframe::Result {
    // `markitpdf path/to/file.pdf` opens that file (also used by "Open with" on Windows).
    let open_path = std::env::args_os().nth(1).map(std::path::PathBuf::from);

    let viewport = egui::ViewportBuilder::default()
        .with_title("MarkitPDF")
        .with_app_id("com.markitpdf.MarkitPDF")
        .with_inner_size([1280.0, 860.0])
        .with_min_inner_size([720.0, 480.0])
        .with_drag_and_drop(true);
    // On a Mac the backdrop runs up under a see-through title bar, as in
    // the system's own apps.
    #[cfg(target_os = "macos")]
    let viewport = viewport
        .with_fullsize_content_view(true)
        .with_titlebar_shown(false)
        .with_title_shown(false);

    // Draw with the GPU through wgpu (DirectX/Vulkan on Windows, Metal on
    // macOS). If that can't start, e.g. in a virtual machine without GPU
    // drivers, fall back to OpenGL.
    let run = |renderer: eframe::Renderer, open_path: Option<std::path::PathBuf>| {
        let options = eframe::NativeOptions {
            viewport: viewport.clone(),
            renderer,
            ..Default::default()
        };
        eframe::run_native(
            "MarkitPDF",
            options,
            Box::new(move |cc| Ok(Box::new(MarkitApp::new(cc, open_path)))),
        )
    };
    match run(eframe::Renderer::Wgpu, open_path.clone()) {
        Err(e) => {
            eprintln!("GPU renderer failed ({e}); trying OpenGL");
            run(eframe::Renderer::Glow, open_path)
        }
        ok => ok,
    }
}
