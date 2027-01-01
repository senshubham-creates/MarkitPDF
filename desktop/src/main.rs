// Release builds on Windows open no console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use eframe::egui;
use markitpdf::app::MarkitApp;

/// The app's own icon for the window, taskbar and (on a Mac, when run
/// outside the .app bundle) the Dock. Bundled builds also carry it as
/// `assets/icon/markitpdf.icns` (Mac) and `markitpdf.ico` (Windows .exe).
fn app_icon() -> egui::IconData {
    // Mac icons leave a margin round the tile, as the system's own do.
    #[cfg(target_os = "macos")]
    let png: &[u8] = include_bytes!("../assets/icon/markitpdf-mac-512.png");
    #[cfg(not(target_os = "macos"))]
    let png: &[u8] = include_bytes!("../assets/icon/markitpdf-256.png");
    eframe::icon_data::from_png_bytes(png).unwrap_or_default()
}

fn main() -> eframe::Result {
    #[cfg(target_os = "ios")]
    markitpdf::ios::print_warnings();
    // The app starts itself again like this to read a PDF.
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == markitpdf::apart::ARG)
    {
        markitpdf::apart::serve();
    }
    #[cfg(debug_assertions)]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == markitpdf::apart::tries::TRY_ARG)
    {
        markitpdf::apart::tries::serve();
    }
    // (An iPad lets no app start a program, and keeps each app to itself.)
    if cfg!(not(target_os = "ios"))
        && let Ok(app) = std::env::current_exe()
    {
        markitpdf::apart::read_with(app);
    }

    // `markitpdf path/to/file.pdf` opens that file (also used by "Open with" on Windows).
    let open_path = std::env::args_os().nth(1).map(std::path::PathBuf::from);

    let size = markitpdf::touch::preview().unwrap_or(egui::Vec2::new(1280.0, 860.0));
    let viewport = egui::ViewportBuilder::default()
        .with_title("MarkitPDF")
        .with_app_id("com.markitpdf.MarkitPDF")
        .with_inner_size(size)
        .with_min_inner_size(size.min(egui::Vec2::new(720.0, 480.0)))
        .with_drag_and_drop(true)
        .with_icon(app_icon());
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
        #[cfg_attr(not(target_os = "ios"), expect(unused_mut))]
        let mut options = eframe::NativeOptions {
            viewport: viewport.clone(),
            renderer,
            ..Default::default()
        };
        // Ask an iPad for no more than it has: the window library asks for
        // the usual limits, and quits where one is lower (older iPads, and
        // the simulator).
        #[cfg(target_os = "ios")]
        if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup
        {
            let usual = setup.device_descriptor.clone();
            setup.device_descriptor = std::sync::Arc::new(move |adapter| {
                let mut device = usual(adapter);
                device.required_limits = device
                    .required_limits
                    .or_worse_values_from(&adapter.limits());
                device
            });
        }
        eframe::run_native(
            "MarkitPDF",
            options,
            Box::new(move |cc| Ok(Box::new(MarkitApp::new(cc, open_path)))),
        )
    };
    #[cfg(target_os = "ios")]
    return run(eframe::Renderer::Wgpu, open_path);
    #[cfg(not(target_os = "ios"))]
    match run(eframe::Renderer::Wgpu, open_path.clone()) {
        Err(e) => {
            eprintln!("GPU renderer failed ({e}); trying OpenGL");
            run(eframe::Renderer::Glow, open_path)
        }
        ok => ok,
    }
}
