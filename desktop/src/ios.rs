//! What only an iPad's own system can do for the app: asking for files, the
//! clipboard, the keyboard (on the screen or a real one), and opening links.
//!
//! The rest is the same code as on a computer. An iPad never waits for an
//! answer, so what the system says arrives as an [`Event`] on a later frame.

use std::cell::{OnceCell, RefCell};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use eframe::egui;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_avf_audio::{AVAudioSession, AVAudioSessionCategoryPlayback};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{
    NSArray, NSData, NSDictionary, NSNotification, NSNotificationCenter, NSObject,
    NSObjectProtocol, NSSet, NSString, NSURL, NSURLBookmarkCreationOptions,
    NSURLBookmarkResolutionOptions, NSValue,
};
use objc2_ui_kit::{
    NSValueUIGeometryExtensions, UIApplication, UIApplicationWillResignActiveNotification,
    UIDocumentPickerDelegate, UIDocumentPickerViewController, UIGestureRecognizerState, UIImage,
    UIKey, UIKeyInput, UIKeyModifierFlags, UIKeyboardFrameEndUserInfoKey, UIKeyboardHIDUsage,
    UIKeyboardWillChangeFrameNotification, UIPanGestureRecognizer, UIPasteboard, UIPress,
    UIPressesEvent, UIScrollTypeMask, UITextInputTraits, UIView, UIWindow,
};
#[expect(deprecated, reason = "the new way needs far more code")]
use objc2_ui_kit::{
    UIGraphicsBeginImageContextWithOptions, UIGraphicsEndImageContext,
    UIGraphicsGetImageFromCurrentImageContext,
};
use objc2_uniform_type_identifiers::{UTType, UTTypeFolder, UTTypeImage, UTTypePDF};

use crate::files::{PdfFor, Picture};

/// Something the system had to say, for the app to act on.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// A PDF was picked (a copy that the app has to keep).
    Pdf(PdfFor, PathBuf),
    /// A background picture was picked.
    Background(PathBuf),
    /// Pictures were picked for this note.
    NotePictures(String, Vec<PathBuf>),
    /// A folder to sync through was picked.
    SyncFolder(PathBuf),
    /// A file was saved, under this name.
    Saved(String),
    /// Another app comes to the front: save now.
    Pause,
}

/// What a file dialog is open for.
#[derive(Clone)]
enum Asked {
    Pdf(PdfFor),
    Background,
    NotePictures(String),
    SyncFolder,
    Save,
}

#[derive(Default)]
struct Shared {
    ctx: Option<egui::Context>,
    events: Vec<Event>,
    input: Vec<egui::Event>,
    modifiers: egui::Modifiers,
    /// How much of the bottom the keyboard covers, in points.
    keyboard: f32,
    /// A text field has the focus.
    typing: bool,
    secret: bool,
}

static SHARED: Mutex<Option<Shared>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Shared) -> R) -> R {
    let mut g = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_default())
}

/// Changes what the next frame gets, and asks for that frame.
fn tell(f: impl FnOnce(&mut Shared)) {
    let ctx = with(|s| {
        f(s);
        s.ctx.clone()
    });
    if let Some(ctx) = ctx {
        ctx.request_repaint();
    }
}

struct Views {
    /// Gets a real keyboard's keys while nothing is being typed.
    keys: Retained<Keys>,
    /// Has the iPad's keyboard open for it.
    typing: Retained<Typing>,
}

thread_local! {
    static HELPER: OnceCell<Retained<Helper>> = const { OnceCell::new() };
    static VIEWS: OnceCell<Views> = const { OnceCell::new() };
    static ASKED: RefCell<Option<Asked>> = const { RefCell::new(None) };
}

// ----- the system's messages ---------------------------------------------------

define_class!(
    /// Hears about files, the keyboard and the app being put away.
    // SAFETY: NSObject has no rules for classes made from it.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "MarkitHelper"]
    struct Helper;

    unsafe impl NSObjectProtocol for Helper {}

    unsafe impl UIDocumentPickerDelegate for Helper {
        #[unsafe(method(documentPicker:didPickDocumentsAtURLs:))]
        fn picked(&self, _picker: &UIDocumentPickerViewController, urls: &NSArray<NSURL>) {
            if let Some(asked) = ASKED.take() {
                answer(asked, &urls.to_vec());
            }
        }

        #[unsafe(method(documentPickerWasCancelled:))]
        fn cancelled(&self, _picker: &UIDocumentPickerViewController) {
            ASKED.take();
        }
    }

    impl Helper {
        #[unsafe(method(keyboardMoves:))]
        fn keyboard_moves(&self, n: &NSNotification) {
            let covered = keyboard_height(n).unwrap_or(0.0);
            tell(|s| s.keyboard = covered);
        }

        #[unsafe(method(pausing:))]
        fn pausing(&self, _n: &NSNotification) {
            tell(|s| {
                set_modifiers(s, egui::Modifiers::NONE);
                s.events.push(Event::Pause);
            });
        }

        #[unsafe(method(scrolled:))]
        fn scrolled(&self, pan: &UIPanGestureRecognizer) {
            scrolled(pan);
        }
    }
);

/// How much of the screen's bottom the keyboard will cover. A small floating
/// keyboard covers nothing: it can be moved out of the way.
fn keyboard_height(n: &NSNotification) -> Option<f32> {
    let window = window()?;
    let info = n.userInfo()?;
    // SAFETY: a constant of the system's.
    let key: &AnyObject = unsafe { UIKeyboardFrameEndUserInfoKey };
    let frame = info.objectForKey(key)?.downcast::<NSValue>().ok()?;
    // SAFETY: this value is a rectangle.
    let frame = unsafe { frame.CGRectValue() };
    let screen = window.bounds();
    if frame.size.width < screen.size.width * 0.9 {
        return None;
    }
    Some((screen.size.height - frame.origin.y).max(0.0) as f32)
}

/// Two fingers on a trackpad, or a mouse's wheel.
fn scrolled(pan: &UIPanGestureRecognizer) {
    let view = pan.view();
    let (by, at) = (
        pan.translationInView(view.as_deref()),
        pan.locationInView(view.as_deref()),
    );
    pan.setTranslation_inView(CGPoint::ZERO, view.as_deref());
    let over = !matches!(
        pan.state(),
        UIGestureRecognizerState::Began | UIGestureRecognizerState::Changed
    );
    tell(|s| {
        s.input.push(egui::Event::PointerMoved(egui::pos2(
            at.x as f32,
            at.y as f32,
        )));
        s.input.push(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(by.x as f32, by.y as f32),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: s.modifiers,
        });
        if over {
            s.input.push(egui::Event::PointerGone);
        }
    });
}

fn answer(asked: Asked, urls: &[Retained<NSURL>]) {
    let paths: Vec<PathBuf> = urls.iter().filter_map(|u| path_of(u)).collect();
    let paths: Vec<PathBuf> = match asked {
        Asked::Background | Asked::NotePictures(_) => paths.into_iter().map(readable).collect(),
        _ => paths,
    };
    let Some(first) = paths.first().cloned() else {
        return;
    };
    let event = match asked {
        Asked::Pdf(what) => Event::Pdf(what, first),
        Asked::Background => Event::Background(first),
        Asked::NotePictures(id) => Event::NotePictures(id, paths),
        Asked::SyncFolder => {
            keep_folder(&urls[0]);
            Event::SyncFolder(first)
        }
        Asked::Save => Event::Saved(
            first
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        ),
    };
    tell(|s| s.events.push(event));
}

/// An iPad's photos are of a kind (HEIC) that the app can't read: those
/// become a JPEG.
fn readable(path: PathBuf) -> PathBuf {
    if image::ImageFormat::from_path(&path).is_ok_and(|f| f.can_read() && f.reading_enabled()) {
        return path;
    }
    let name = NSString::from_str(&path.to_string_lossy());
    let jpeg = UIImage::imageWithContentsOfFile(&name)
        .and_then(|i| upright(&i))
        .and_then(|i| i.jpeg_representation(0.9));
    let to = path.with_extension("jpg");
    match jpeg {
        Some(data) if std::fs::write(&to, data.to_vec()).is_ok() => to,
        _ => path,
    }
}

/// The picture as it is seen (photos are often stored turned), and not
/// needlessly large.
fn upright(image: &UIImage) -> Option<Retained<UIImage>> {
    // SAFETY: plain questions.
    let (size, scale) = unsafe { (image.size(), image.scale()) };
    let (w, h) = (size.width * scale, size.height * scale);
    let fit = (3000.0 / w.max(h)).min(1.0);
    let size = CGSize::new((w * fit).round(), (h * fit).round());
    #[expect(deprecated, reason = "the new way needs far more code")]
    {
        UIGraphicsBeginImageContextWithOptions(size, false, 1.0);
        image.drawInRect(CGRect::new(CGPoint::ZERO, size));
        let out = UIGraphicsGetImageFromCurrentImageContext();
        UIGraphicsEndImageContext();
        out
    }
}

fn path_of(url: &NSURL) -> Option<PathBuf> {
    Some(PathBuf::from(url.path()?.to_string()))
}

// ----- the keyboard --------------------------------------------------------------

define_class!(
    /// A view that gets the keys of a keyboard that is connected.
    // SAFETY: UIView has no rules that this breaks, and it is not dropped by hand.
    #[unsafe(super(UIView))]
    #[thread_kind = MainThreadOnly]
    #[name = "MarkitKeys"]
    struct Keys;

    unsafe impl NSObjectProtocol for Keys {}

    impl Keys {
        #[unsafe(method(canBecomeFirstResponder))]
        fn can_become_first_responder(&self) -> bool {
            true
        }

        #[unsafe(method(pressesBegan:withEvent:))]
        fn presses_began(&self, presses: &NSSet<UIPress>, event: Option<&UIPressesEvent>) {
            if !pressed(presses, true) {
                // SAFETY: the method being replaced, with what it was given.
                let _: () = unsafe { msg_send![super(self), pressesBegan: presses, withEvent: event] };
            }
        }

        #[unsafe(method(pressesEnded:withEvent:))]
        fn presses_ended(&self, presses: &NSSet<UIPress>, event: Option<&UIPressesEvent>) {
            pressed(presses, false);
            // SAFETY: as above.
            let _: () = unsafe { msg_send![super(self), pressesEnded: presses, withEvent: event] };
        }

        #[unsafe(method(pressesCancelled:withEvent:))]
        fn presses_cancelled(&self, presses: &NSSet<UIPress>, event: Option<&UIPressesEvent>) {
            pressed(presses, false);
            // SAFETY: as above.
            let _: () = unsafe { msg_send![super(self), pressesCancelled: presses, withEvent: event] };
        }

        // The Edit menu's own keys (Cmd C and so on) and the buttons over the
        // iPad's keyboard.
        #[unsafe(method(copy:))]
        fn copy(&self, _from: Option<&AnyObject>) {
            tell(|s| s.input.push(egui::Event::Copy));
        }

        #[unsafe(method(cut:))]
        fn cut(&self, _from: Option<&AnyObject>) {
            tell(|s| s.input.push(egui::Event::Cut));
        }

        #[unsafe(method(paste:))]
        fn paste(&self, _from: Option<&AnyObject>) {
            let event = if let Some(t) = clipboard_text() {
                egui::Event::Paste(t)
            } else if let Some(p) = clipboard_picture() {
                let size = [p.width, p.height];
                let image = egui::ColorImage::from_rgba_unmultiplied(size, &p.rgba);
                egui::Event::PasteImage(Arc::new(image))
            } else {
                return;
            };
            tell(|s| s.input.push(event));
        }

        #[unsafe(method(selectAll:))]
        fn select_all(&self, _from: Option<&AnyObject>) {
            tell(|s| s.input.extend(stroke(egui::Key::A, egui::Modifiers::COMMAND)));
        }
    }
);

define_class!(
    /// The same, with the iPad's keyboard open while it has the focus.
    // SAFETY: as for `Keys`.
    #[unsafe(super(Keys))]
    #[thread_kind = MainThreadOnly]
    #[name = "MarkitTyping"]
    struct Typing;

    unsafe impl NSObjectProtocol for Typing {}

    unsafe impl UITextInputTraits for Typing {
        #[unsafe(method(isSecureTextEntry))]
        fn secure(&self) -> bool {
            with(|s| s.secret)
        }
    }

    unsafe impl UIKeyInput for Typing {
        #[unsafe(method(hasText))]
        fn has_text(&self) -> bool {
            true
        }

        #[unsafe(method(insertText:))]
        fn insert_text(&self, text: &NSString) {
            let text = text.to_string();
            tell(|s| s.input.extend(typed(text)));
        }

        #[unsafe(method(deleteBackward))]
        fn delete_backward(&self) {
            tell(|s| {
                let m = s.modifiers;
                s.input.extend(stroke(egui::Key::Backspace, m));
            });
        }
    }
);

/// A key going down and up.
fn stroke(key: egui::Key, modifiers: egui::Modifiers) -> [egui::Event; 2] {
    [true, false].map(|pressed| key_event(key, pressed, modifiers))
}

fn key_event(key: egui::Key, pressed: bool, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    }
}

/// Typed text as egui's events. Enter arrives as a line break, which egui
/// wants as the key; several lines at once are dictated or pasted.
fn typed(text: String) -> Vec<egui::Event> {
    match text.as_str() {
        "\n" | "\r" => stroke(egui::Key::Enter, egui::Modifiers::NONE).into(),
        "\t" => stroke(egui::Key::Tab, egui::Modifiers::NONE).into(),
        t if t.contains('\n') => vec![egui::Event::Paste(text)],
        _ => vec![egui::Event::Text(text)],
    }
}

/// Takes the keys of a connected keyboard. False if the system should turn
/// them into text.
fn pressed(presses: &NSSet<UIPress>, down: bool) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let mut ours = true;
    for press in presses.to_vec() {
        if let Some(key) = press.key(mtm) {
            ours &= key_moved(&key, down);
        } else {
            ours = false;
        }
    }
    ours
}

fn set_modifiers(s: &mut Shared, m: egui::Modifiers) {
    if std::mem::replace(&mut s.modifiers, m) != m {
        s.input.push(egui::Event::ModifiersChanged(m));
    }
}

fn key_moved(key: &UIKey, down: bool) -> bool {
    let code = key.keyCode();
    let flags = key.modifierFlags();
    let has = |f| flags.contains(f);
    let mut m = egui::Modifiers {
        alt: has(UIKeyModifierFlags::Alternate),
        ctrl: has(UIKeyModifierFlags::Control),
        shift: has(UIKeyModifierFlags::Shift),
        mac_cmd: has(UIKeyModifierFlags::Command),
        command: has(UIKeyModifierFlags::Command),
    };
    use UIKeyboardHIDUsage as Hid;
    let modifier = match code {
        Hid::KeyboardLeftShift | Hid::KeyboardRightShift => Some(&mut m.shift),
        Hid::KeyboardLeftControl | Hid::KeyboardRightControl => Some(&mut m.ctrl),
        Hid::KeyboardLeftAlt | Hid::KeyboardRightAlt => Some(&mut m.alt),
        Hid::KeyboardLeftGUI | Hid::KeyboardRightGUI => {
            m.mac_cmd = down;
            Some(&mut m.command)
        }
        _ => None,
    };
    if let Some(held) = modifier {
        *held = down;
        tell(|s| set_modifiers(s, m));
        return false;
    }
    let plain = key.charactersIgnoringModifiers().to_string();
    let special = match code {
        Hid::KeyboardEscape => Some(egui::Key::Escape),
        Hid::KeyboardTab => Some(egui::Key::Tab),
        Hid::KeyboardUpArrow => Some(egui::Key::ArrowUp),
        Hid::KeyboardDownArrow => Some(egui::Key::ArrowDown),
        Hid::KeyboardLeftArrow => Some(egui::Key::ArrowLeft),
        Hid::KeyboardRightArrow => Some(egui::Key::ArrowRight),
        Hid::KeyboardHome => Some(egui::Key::Home),
        Hid::KeyboardEnd => Some(egui::Key::End),
        Hid::KeyboardPageUp => Some(egui::Key::PageUp),
        Hid::KeyboardPageDown => Some(egui::Key::PageDown),
        Hid::KeyboardDeleteForward => Some(egui::Key::Delete),
        _ => None,
    };
    let typing = with(|s| s.typing);
    let found = match code {
        _ if special.is_some() => special,
        // While typing, the system turns the other keys into text. (Cmd C, X,
        // V and A come through the Edit menu.)
        _ if m.command && matches!(plain.to_lowercase().as_str(), "c" | "x" | "v" | "a") => None,
        _ if typing && !m.command && !m.ctrl => None,
        Hid::KeyboardReturnOrEnter => Some(egui::Key::Enter),
        Hid::KeyboardDeleteOrBackspace => Some(egui::Key::Backspace),
        _ => egui::Key::from_name(&plain),
    };
    tell(|s| {
        set_modifiers(s, m);
        if let Some(k) = found {
            s.input.push(key_event(k, down, m));
        }
    });
    found.is_some()
}

// ----- what goes wrong ----

struct Say;

impl log::Log for Say {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::Level::Warn
    }

    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            eprintln!("{} {}: {}", r.level(), r.target(), r.args());
        }
    }

    fn flush(&self) {}
}

/// Prints warnings where a Mac that is connected can read them: the window
/// library only logs why it can't start.
pub fn print_warnings() {
    if log::set_logger(&Say).is_ok() {
        log::set_max_level(log::LevelFilter::Warn);
    }
}

// ----- each frame ------------------------------------------------------------------

/// Gets ready, once the app has a window to draw in.
pub fn start(ctx: &egui::Context) {
    with(|s| s.ctx = Some(ctx.clone()));
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let helper = helper(mtm);
    let center = NSNotificationCenter::defaultCenter();
    // SAFETY: the methods exist, take a notification, and the helper lives as
    // long as the app. The audio calls have no rules of their own.
    unsafe {
        center.addObserver_selector_name_object(
            &helper,
            sel!(keyboardMoves:),
            Some(UIKeyboardWillChangeFrameNotification),
            None,
        );
        center.addObserver_selector_name_object(
            &helper,
            sel!(pausing:),
            Some(UIApplicationWillResignActiveNotification),
            None,
        );
        // Reading aloud is heard with the iPad on silent too.
        if let Some(playback) = AVAudioSessionCategoryPlayback {
            let _ = AVAudioSession::sharedInstance().setCategory_error(playback);
        }
    }
}

fn helper(mtm: MainThreadMarker) -> Retained<Helper> {
    HELPER.with(|h| {
        h.get_or_init(|| {
            // SAFETY: NSObject's own init.
            unsafe { msg_send![Helper::alloc(mtm), init] }
        })
        .clone()
    })
}

/// The app's one window.
fn window() -> Option<Retained<UIWindow>> {
    let app = UIApplication::sharedApplication(MainThreadMarker::new()?);
    #[expect(deprecated, reason = "the app has only one window")]
    app.keyWindow()
}

/// Puts the two views that take keys into the window.
fn add_views() {
    let (Some(mtm), Some(window)) = (MainThreadMarker::new(), window()) else {
        return;
    };
    VIEWS.with(|v| {
        if v.get().is_some() {
            return;
        }
        let Some(root) = window.rootViewController().and_then(|c| c.view()) else {
            return;
        };
        let spot = CGRect::new(CGPoint::ZERO, CGSize::new(1.0, 1.0));
        // SAFETY: UIView's own init, and a method that the helper has.
        let (keys, typing, pan): (Retained<Keys>, Retained<Typing>, _) = unsafe {
            (
                msg_send![Keys::alloc(mtm), initWithFrame: spot],
                msg_send![Typing::alloc(mtm), initWithFrame: spot],
                UIPanGestureRecognizer::initWithTarget_action(
                    UIPanGestureRecognizer::alloc(mtm),
                    Some(&helper(mtm)),
                    Some(sel!(scrolled:)),
                ),
            )
        };
        // Only for a trackpad or a wheel: fingers come as touches.
        pan.setAllowedScrollTypesMask(UIScrollTypeMask::All);
        pan.setAllowedTouchTypes(&NSArray::new());
        root.addGestureRecognizer(&pan);
        root.addSubview(&keys);
        root.addSubview(&typing);
        keys.becomeFirstResponder();
        let _ = v.set(Views { keys, typing });
    });
}

/// Puts a view at this place in the window, in pixels.
pub fn place(view: &UIView, [x, y]: [i32; 2], [w, h]: [u32; 2]) {
    let Some(window) = view.window() else { return };
    // (The window itself always says 1.)
    let scale = window.screen().scale();
    view.setFrame(CGRect::new(
        CGPoint::new(f64::from(x) / scale, f64::from(y) / scale),
        CGSize::new(f64::from(w) / scale, f64::from(h) / scale),
    ));
}

/// Takes the keyboard back from a web page.
pub fn take_keys() {
    VIEWS.with(|v| {
        if let Some(v) = v.get() {
            v.keys.becomeFirstResponder();
        }
    });
}

/// What happened since the last frame.
pub fn take_events() -> Vec<Event> {
    with(|s| std::mem::take(&mut s.events))
}

/// Adds the keys, and what the status bar, the home line and the keyboard
/// cover. (The window library only says so once, often before the window
/// knows it.)
pub fn add_input(raw: &mut egui::RawInput) {
    let covered = window().map(|w| w.safeAreaInsets());
    with(|s| {
        raw.events.append(&mut s.input);
        raw.focused = true;
        if let Some(c) = covered {
            raw.safe_area_insets = Some(egui::SafeAreaInsets(egui::epaint::MarginF32 {
                left: c.left as f32,
                right: c.right as f32,
                top: c.top as f32,
                bottom: (c.bottom as f32).max(s.keyboard),
            }));
        }
    });
}

/// Does what egui asks of the system: the keyboard, copied text and links.
pub fn handle_output(ctx: &egui::Context, out: &mut egui::PlatformOutput) {
    add_views();
    // The keyboard is ours, not winit's: that one has no Enter, arrows or
    // shortcuts.
    let ime = out.ime.take();
    let tapped = ctx.input(|i| i.pointer.any_pressed());
    let (was, covered) = with(|s| {
        s.secret = matches!(&ime, Some(o) if o.purpose == egui::IMEPurpose::Password);
        (std::mem::replace(&mut s.typing, ime.is_some()), s.keyboard)
    });
    VIEWS.with(|v| {
        let Some(v) = v.get() else { return };
        if ime.is_some() {
            // Tapping the field again brings back a keyboard that was put away.
            if !was || (tapped && !v.typing.isFirstResponder()) {
                v.typing.becomeFirstResponder();
            }
        } else if was || (tapped && covered > 0.0) {
            // (The second: it was open for a web page beside the PDF.)
            v.keys.becomeFirstResponder();
        }
    });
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

// ----- asking for files --------------------------------------------------------------

fn show(asked: Asked, picker: &UIDocumentPickerViewController, mtm: MainThreadMarker) {
    let Some(mut top) = window().and_then(|w| w.rootViewController()) else {
        return;
    };
    while let Some(over) = top.presentedViewController() {
        top = over;
    }
    picker.setDelegate(Some(ProtocolObject::from_ref(&*helper(mtm))));
    ASKED.set(Some(asked));
    top.presentViewController_animated_completion(picker, true, None);
}

fn ask(asked: Asked) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    // SAFETY: constants of the system's.
    let (pdf, image, folder) = unsafe { (UTTypePDF, UTTypeImage, UTTypeFolder) };
    let (kind, copy, many): (&UTType, _, _) = match asked {
        Asked::Pdf(_) | Asked::Save => (pdf, true, false),
        Asked::Background => (image, true, false),
        Asked::NotePictures(_) => (image, true, true),
        // The folder itself, not a copy of it.
        Asked::SyncFolder => (folder, false, false),
    };
    let picker = UIDocumentPickerViewController::initForOpeningContentTypes_asCopy(
        UIDocumentPickerViewController::alloc(mtm),
        &NSArray::from_slice(&[kind]),
        copy,
    );
    picker.setAllowsMultipleSelection(many);
    show(asked, &picker, mtm);
}

pub fn pick_pdf(what: PdfFor) {
    ask(Asked::Pdf(what));
}

pub fn pick_background() {
    ask(Asked::Background);
}

pub fn pick_note_pictures(note: &str) {
    ask(Asked::NotePictures(note.to_string()));
}

pub fn pick_sync_folder() {
    ask(Asked::SyncFolder);
}

/// Asks where to put a copy of this file.
pub fn save(file: &Path) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let url = NSURL::fileURLWithPath(&NSString::from_str(&file.to_string_lossy()));
    let picker = UIDocumentPickerViewController::initForExportingURLs_asCopy(
        UIDocumentPickerViewController::alloc(mtm),
        &NSArray::from_retained_slice(&[url]),
        true,
    );
    show(Asked::Save, &picker, mtm);
}

/// A fresh, empty folder for a file on its way out of the app.
pub fn outgoing_dir() -> std::io::Result<PathBuf> {
    let dir = std::env::temp_dir().join("outgoing");
    if dir.exists() {
        std::fs::remove_dir_all(&dir)?;
    }
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

// ----- the folder to sync through ------------------------------------------------------

/// Where the system's own note of the chosen folder is kept: the app may only
/// use a folder outside its own again by showing it.
fn folder_note() -> Option<PathBuf> {
    Some(
        crate::store::Store::open_default()
            .ok()?
            .root()
            .join("sync-folder"),
    )
}

fn keep_folder(url: &NSURL) {
    // SAFETY: stays open as long as the app runs.
    unsafe { url.startAccessingSecurityScopedResource() };
    let data = url.bookmarkDataWithOptions_includingResourceValuesForKeys_relativeToURL_error(
        NSURLBookmarkCreationOptions::empty(),
        None,
        None,
    );
    if let (Ok(data), Some(note)) = (data, folder_note()) {
        let _ = std::fs::write(note, data.to_vec());
    }
}

/// The folder chosen earlier, open for use again.
pub fn sync_folder() -> Option<PathBuf> {
    let data = NSData::with_bytes(&std::fs::read(folder_note()?).ok()?);
    // SAFETY: no place is given for whether the note is out of date.
    let url = unsafe {
        NSURL::URLByResolvingBookmarkData_options_relativeToURL_bookmarkDataIsStale_error(
            &data,
            NSURLBookmarkResolutionOptions::empty(),
            None,
            std::ptr::null_mut(),
        )
    }
    .ok()?;
    // (Also makes a new note, in case the old one is out of date.)
    keep_folder(&url);
    path_of(&url)
}

// ----- the clipboard and links -----------------------------------------------------------

pub fn copy_text(text: &str) {
    // SAFETY: plain text, on the main thread.
    unsafe { UIPasteboard::generalPasteboard().setString(Some(&NSString::from_str(text))) };
}

pub fn clipboard_text() -> Option<String> {
    let board = UIPasteboard::generalPasteboard();
    // SAFETY: as above.
    let text = unsafe {
        if !board.hasStrings() {
            return None;
        }
        board.string()?
    };
    Some(text.to_string()).filter(|t| !t.trim().is_empty())
}

pub fn clipboard_picture() -> Option<Picture> {
    let board = UIPasteboard::generalPasteboard();
    // SAFETY: as above.
    let image = unsafe {
        if !board.hasImages() {
            return None;
        }
        board.image()?
    };
    let png = upright(&image)?.png_representation()?;
    let img = image::load_from_memory(&png.to_vec()).ok()?.into_rgba8();
    Some(Picture {
        width: img.width() as usize,
        height: img.height() as usize,
        rgba: img.into_raw(),
    })
}

/// Copies a picture. Returns whether it worked.
pub fn copy_picture(p: &Picture) -> bool {
    let mut png = std::io::Cursor::new(Vec::new());
    let (w, h) = (p.width as u32, p.height as u32);
    let kind = image::ColorType::Rgba8;
    if image::write_buffer_with_format(&mut png, &p.rgba, w, h, kind, image::ImageFormat::Png)
        .is_err()
    {
        return false;
    }
    let data = NSData::with_bytes(png.get_ref());
    let Some(image) = UIImage::initWithData(UIImage::alloc(), &data) else {
        return false;
    };
    // SAFETY: as above.
    unsafe { UIPasteboard::generalPasteboard().setImage(Some(&image)) };
    true
}

/// Opens a link in the app that it belongs to (Claude), or the browser.
pub fn open_url(url: &str) -> bool {
    let (Some(mtm), Some(url)) = (
        MainThreadMarker::new(),
        NSURL::URLWithString(&NSString::from_str(url)),
    ) else {
        return false;
    };
    let app = UIApplication::sharedApplication(mtm);
    // SAFETY: there are no options to get wrong.
    unsafe { app.openURL_options_completionHandler(&url, &NSDictionary::new(), None) };
    true
}
