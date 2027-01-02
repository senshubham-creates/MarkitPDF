//! The bridge to Android's side of the app
//! (`android/app/src/main/java/com/markitpdf/app/MainActivity.java`).
//!
//! The app itself is the same Rust code as on Windows and macOS. This module
//! does what only Android can: the system's file pickers, clipboard, web
//! views, on-screen keyboard, and the parts of the screen covered by the
//! status bar, camera cut-out and keyboard.
//!
//! Rust asks for things with [`command`]; answers and events come back
//! through `nativeEvent` and are handled on the next frame.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, mpsc};
use std::time::{Duration, Instant};

use eframe::egui;
use jni::objects::{JClass, JObject, JString, JValue};
use jni::sys::jint;
use jni::{JNIEnv, JavaVM};
use winit::platform::android::activity::AndroidApp;

/// Something that happened on Android's side, for the app to act on.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// A PDF was picked, shared to the app or opened with it (our copy).
    Open(PathBuf),
    /// A background picture was picked (our copy).
    Background(PathBuf),
    /// A picture was picked for the chosen note (our copy).
    NotePicture(PathBuf),
    /// A file was saved, under this name.
    Saved(String),
    Failed(String),
    /// The Back button or gesture.
    Back,
    /// The app is going to the background: save now.
    Pause,
}

#[derive(Default)]
struct Shared {
    ctx: Option<egui::Context>,
    events: Vec<Event>,
    input: Vec<egui::Event>,
    /// Covered edges in physical pixels: left, top, right, bottom.
    insets: [i32; 4],
    dark: bool,
    page_url: Option<String>,
    page_messages: Option<mpsc::Sender<String>>,
    /// The keyboard is wanted (a text field has the focus).
    keyboard: bool,
    /// Last look of the status bar's icons sent to Android.
    bars_dark: Option<bool>,
}

static SHARED: Mutex<Option<Shared>> = Mutex::new(None);
static APP: OnceLock<AndroidApp> = OnceLock::new();
static ROOT: OnceLock<PathBuf> = OnceLock::new();
/// There are changes that are not on disk yet.
static UNSAVED: AtomicBool = AtomicBool::new(false);

fn with<R>(f: impl FnOnce(&mut Shared) -> R) -> R {
    let mut g: MutexGuard<Option<Shared>> = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_default())
}

/// Starts the app. Called by the Android activity on its own thread.
#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_tag("MarkitPDF")
            .with_max_level(log::LevelFilter::Warn),
    );
    let root = app
        .internal_data_path()
        .unwrap_or_else(|| PathBuf::from("/data/data/com.markitpdf.app/files"));
    let _ = ROOT.set(root);
    let _ = APP.set(app.clone());

    let options = eframe::NativeOptions {
        android_app: Some(app),
        // OpenGL ES 3: every phone this runs on has it. (wgpu fails to
        // start on Android when it has to use OpenGL, and there is no
        // second try, because the event loop can only be made once.)
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    let result = eframe::run_native(
        "MarkitPDF",
        options,
        Box::new(|cc| {
            with(|s| s.ctx = Some(cc.egui_ctx.clone()));
            Ok(Box::new(crate::app::MarkitApp::new(cc, None)))
        }),
    );
    if let Err(e) = result {
        log::error!("MarkitPDF stopped: {e}");
    }
    // The event loop can't start twice in one process, so the next launch
    // needs a new one.
    std::process::exit(0);
}

/// The app's private folder, where notes and copies of PDFs live.
pub fn data_dir() -> Option<&'static Path> {
    ROOT.get().map(PathBuf::as_path)
}

// ----- Rust to Java --------------------------------------------------------

fn jvm<R>(
    f: impl FnOnce(&mut JNIEnv, &JObject) -> jni::errors::Result<R>,
) -> jni::errors::Result<R> {
    let app = APP
        .get()
        .ok_or(jni::errors::Error::NullPtr("the app has not started"))?;
    // SAFETY: both pointers come from the running activity, and stay valid
    // as long as the process: MainActivity ends it when it is destroyed.
    let (vm, activity) = unsafe {
        (
            JavaVM::from_raw(app.vm_as_ptr().cast())?,
            JObject::from_raw(app.activity_as_ptr().cast()),
        )
    };
    let mut env = vm.attach_current_thread_permanently()?;
    let out = f(&mut env, &activity);
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_describe();
        let _ = env.exception_clear();
    }
    out
}

/// Asks the Java side to do something (see `MainActivity.command`).
pub fn command(name: &str, args: &[&str]) {
    let sent = jvm(|env, activity| {
        env.with_local_frame(args.len() as i32 + 8, |env| {
            let name = env.new_string(name)?;
            let list =
                env.new_object_array(args.len() as i32, "java/lang/String", JObject::null())?;
            for (i, a) in args.iter().enumerate() {
                let a = env.new_string(a)?;
                env.set_object_array_element(&list, i as i32, a)?;
            }
            env.call_method(
                activity,
                "command",
                "(Ljava/lang/String;[Ljava/lang/String;)V",
                &[JValue::Object(&name), JValue::Object(&list)],
            )?;
            Ok::<_, jni::errors::Error>(())
        })
    });
    if let Err(e) = sent {
        log::error!("{name} failed: {e}");
    }
}

/// Asks the Java side for a text (see `MainActivity.query`); empty if there
/// is none.
fn query(name: &str) -> String {
    jvm(|env, activity| {
        let name = env.new_string(name)?;
        let out = env
            .call_method(
                activity,
                "query",
                "(Ljava/lang/String;)Ljava/lang/String;",
                &[JValue::Object(&name)],
            )?
            .l()?;
        if out.is_null() {
            return Ok(String::new());
        }
        let out = JString::from(out);
        let text: String = env.get_string(&out)?.into();
        Ok(text)
    })
    .unwrap_or_default()
}

pub fn open_url(url: &str) {
    command("openUrl", &[url]);
}

pub fn copy_text(text: &str) {
    command("copyText", &[text]);
}

/// Copies the picture in this PNG file.
pub fn copy_image(png: &Path) {
    command("copyImage", &[&png.to_string_lossy()]);
}

pub fn clipboard_text() -> Option<String> {
    Some(query("clipboardText")).filter(|t| !t.trim().is_empty())
}

/// A PNG file with the copied picture, if a picture was copied.
pub fn clipboard_image() -> Option<PathBuf> {
    Some(query("clipboardImage"))
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
}

/// A light tap felt in the hand.
pub fn tick() {
    command("tick", &[]);
}

/// A fresh, empty folder for a file on its way out of the app.
pub fn outgoing_dir() -> std::io::Result<PathBuf> {
    let dir = data_dir()
        .map(|d| d.join("outgoing"))
        .unwrap_or_else(|| std::env::temp_dir().join("outgoing"));
    if dir.exists() {
        std::fs::remove_dir_all(&dir)?;
    }
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// Keeps the app's own copy of a PDF that came in, so it opens again from
/// Recent (Android only lends the original). Copies of PDFs that have left
/// the Recent list are deleted; their notes are kept, and come back when
/// the PDF is opened again.
pub fn keep_pdf(from: &Path, recent: &[crate::store::RecentDoc]) -> std::io::Result<PathBuf> {
    let root = data_dir().ok_or(std::io::ErrorKind::NotFound)?.join("pdfs");
    let id = crate::store::doc_id_for(&std::fs::read(from)?);
    if let Ok(old) = std::fs::read_dir(&root) {
        for d in old.flatten() {
            let name = d.file_name();
            let known = recent.iter().any(|r| name == r.doc_id.as_str());
            if !known && name != id.as_str() {
                let _ = std::fs::remove_dir_all(d.path());
            }
        }
    }
    let dir = root.join(&id);
    // The same PDF again, perhaps under a new name.
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    let to = dir.join(from.file_name().unwrap_or("document.pdf".as_ref()));
    if std::fs::rename(from, &to).is_err() {
        std::fs::copy(from, &to)?;
        let _ = std::fs::remove_file(from);
    }
    Ok(to)
}

// ----- web views -----------------------------------------------------------

/// Messages from the diagram page go to `tx` from now on.
pub fn on_page_message(tx: mpsc::Sender<String>) {
    with(|s| s.page_messages = Some(tx));
}

/// The address shown in the search panel.
pub fn page_url() -> Option<String> {
    with(|s| s.page_url.clone())
}

// ----- each frame ----------------------------------------------------------

/// What happened since the last frame.
pub fn take_events() -> Vec<Event> {
    with(|s| std::mem::take(&mut s.events))
}

/// Lets Android wait for a save before the app is put away.
pub fn set_unsaved(unsaved: bool) {
    UNSAVED.store(unsaved, Ordering::Release);
}

/// Adds what winit doesn't report on Android: text from the on-screen
/// keyboard, the covered edges of the screen, and light or dark mode.
pub fn add_input(raw: &mut egui::RawInput, pixels_per_point: f32) {
    with(|s| {
        raw.events.append(&mut s.input);
        let [left, top, right, bottom] = s.insets.map(|v| v as f32 / pixels_per_point);
        raw.safe_area_insets = Some(egui::SafeAreaInsets(egui::epaint::MarginF32 {
            left,
            right,
            top,
            bottom,
        }));
        raw.system_theme = Some(if s.dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        });
    });
}

/// Hands egui's requests to Android: the keyboard, copied text and links.
pub fn handle_output(ctx: &egui::Context, out: &mut egui::PlatformOutput) {
    // The keyboard is ours (see `TextInput` in Java), not winit's, which
    // drops what is typed on it.
    let ime = out.ime.take();
    let tapped = ctx.input(|i| i.pointer.any_click());
    let was = with(|s| std::mem::replace(&mut s.keyboard, ime.is_some()));
    match (&ime, was) {
        // Tapping the field again brings back a keyboard that was put away.
        (Some(o), was) if !was || tapped => {
            let secret = matches!(o.purpose, egui::IMEPurpose::Password);
            command("keyboard", &["1", if secret { "1" } else { "0" }]);
        }
        (None, true) => command("keyboard", &["0", "0"]),
        _ => {}
    }
    out.commands.retain(|c| match c {
        egui::OutputCommand::CopyText(t) => {
            copy_text(t);
            false
        }
        egui::OutputCommand::OpenUrl(u) => {
            open_url(&u.url);
            false
        }
        _ => true,
    });
}

/// Dark or light icons in the status bar, to read on what is behind it.
pub fn set_bars(dark_behind: bool) {
    let changed = with(|s| s.bars_dark.replace(dark_behind) != Some(dark_behind));
    if changed {
        command("bars", &[if dark_behind { "1" } else { "0" }]);
    }
}

// ----- Java to Rust --------------------------------------------------------

fn key(key: egui::Key) -> [egui::Event; 2] {
    [true, false].map(|pressed| egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    })
}

/// Text from the keyboard as egui's events. Enter arrives as a line break,
/// which egui wants as the key.
fn committed(text: String) -> Vec<egui::Event> {
    let clear = egui::Event::Ime(egui::ImeEvent::Commit(String::new()));
    match text.as_str() {
        "\n" => {
            let mut v = vec![clear];
            v.extend(key(egui::Key::Enter));
            v
        }
        t if t.contains('\n') => vec![clear, egui::Event::Paste(text)],
        _ => vec![egui::Event::Ime(egui::ImeEvent::Commit(text))],
    }
}

fn on_event(name: &str, text: String) {
    if name == "pause" {
        with(|s| s.events.push(Event::Pause));
    } else {
        with(|s| match name {
            "open" => s.events.push(Event::Open(text.into())),
            "background" => s.events.push(Event::Background(text.into())),
            "notePicture" => s.events.push(Event::NotePicture(text.into())),
            "saved" => s.events.push(Event::Saved(text)),
            "failed" => s.events.push(Event::Failed(text)),
            "back" => s.events.push(Event::Back),
            "dark" => s.dark = text == "1",
            "pageUrl" => s.page_url = Some(text),
            "pageMessage" => {
                if let Some(tx) = &s.page_messages {
                    let _ = tx.send(text);
                }
            }
            "commit" => s.input.extend(committed(text)),
            "preedit" => s.input.push(egui::Event::Ime(egui::ImeEvent::Preedit {
                text,
                active_range_chars: None,
            })),
            "delete" => {
                let mut n = text.split(',').filter_map(|n| n.parse().ok());
                s.input
                    .push(egui::Event::Ime(egui::ImeEvent::DeleteSurrounding {
                        before_chars: n.next().unwrap_or(0),
                        after_chars: n.next().unwrap_or(0),
                    }));
            }
            "key" => {
                if let Some(k) = egui::Key::from_name(&text) {
                    s.input.extend(key(k));
                }
            }
            "edit" => match text.as_str() {
                "copy" => s.input.push(egui::Event::Copy),
                "cut" => s.input.push(egui::Event::Cut),
                "all" => s.input.push(egui::Event::Key {
                    key: egui::Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::COMMAND,
                }),
                _ => {}
            },
            "paste" => s.input.push(egui::Event::Paste(text)),
            _ => log::warn!("unknown event {name}"),
        });
    }
    let ctx = with(|s| s.ctx.clone());
    if let Some(ctx) = ctx {
        ctx.request_repaint();
    }
    if name == "pause" {
        // Hold Android's thread briefly, so the last words typed are on
        // disk before it may end the app.
        let start = Instant::now();
        while UNSAVED.load(Ordering::Acquire) && start.elapsed() < Duration::from_millis(600) {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// `MainActivity.nativeEvent(String name, String text)`
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_markitpdf_app_MainActivity_nativeEvent(
    mut env: JNIEnv,
    _class: JClass,
    name: JString,
    text: JString,
) {
    let (Ok(name), Ok(text)) = (
        env.get_string(&name).map(String::from),
        env.get_string(&text).map(String::from),
    ) else {
        return;
    };
    on_event(&name, text);
}

/// `MainActivity.nativeInsets(int left, int top, int right, int bottom)`
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_markitpdf_app_MainActivity_nativeInsets(
    _env: JNIEnv,
    _class: JClass,
    left: jint,
    top: jint,
    right: jint,
    bottom: jint,
) {
    let ctx = with(|s| {
        s.insets = [left, top, right, bottom];
        s.ctx.clone()
    });
    if let Some(ctx) = ctx {
        ctx.request_repaint();
    }
}
