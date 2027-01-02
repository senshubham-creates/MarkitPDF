//! Saving to disk: one JSON file of notes per PDF, plus a list of recent PDFs.
//!
//! Notes are keyed by a SHA-256 of the PDF's bytes, so renaming or moving a
//! file keeps its notes, and two different PDFs never share notes.
//! Files live in the platform's app-data folder:
//! - Windows: `%APPDATA%\MarkitPDF\MarkitPDF\data`
//! - macOS:   `~/Library/Application Support/com.MarkitPDF.MarkitPDF`

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::model::{DocState, Ink};
use crate::wheel::Tool;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecentDoc {
    pub doc_id: String,
    pub title: String,
    pub path: PathBuf,
    pub opened_at: String,
    /// The page you were on (zero-based), to pick up where you left off.
    #[serde(default)]
    pub last_page: usize,
    /// Pages in the PDF (0 if not known yet).
    #[serde(default)]
    pub page_count: usize,
}

/// Window settings kept between runs: where the tool wheel is, whether it is
/// open, and the chosen tools.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Centre of the tool wheel in window points; `None` puts it top-left.
    pub wheel_center: Option<[f32; 2]>,
    pub wheel_open: bool,
    /// The colour chosen on the wheel.
    pub ink: Ink,
    /// The tool chosen on the wheel.
    pub tool: Tool,
    /// "Merge highlights": new highlights join the selected note.
    pub merge: bool,
    pub notes_visible: bool,
    /// Font and text size in notes.
    pub note_font: crate::rich::NoteFont,
    pub note_size: f32,
    /// Light, dark, or as the computer is set.
    pub appearance: Appearance,
    /// Glass (the default), frosted glass or classic.
    pub theme: crate::glass::ThemeName,
    /// Your own background picture (a copy kept in the app's folder), shown
    /// behind everything in any theme instead of the theme's own.
    pub background: Option<PathBuf>,
    /// Favourite stickers and stamps (art ids, see `stickers`): these are
    /// the ones on the wheel's sticker rings, in this order.
    pub fav_stickers: Vec<String>,
    pub fav_stamps: Vec<String>,
    /// Stamps with your own words.
    pub custom_stamps: Vec<String>,
    /// The start screen's look.
    pub start_screen: StartScreen,
    /// It is dark (pale ink on black).
    pub start_dark: bool,
    /// How the folded tool wheel looks.
    pub wheel_style: WheelStyle,
    /// The bar over selected text, used with "No wheel".
    pub bar: BarStyle,
    /// The tools in your own bar, in order.
    pub bar_tools: Vec<BarTool>,
    /// The colours behind the Glass themes in light mode.
    pub tint: crate::glass::Tint,
    /// PDF pages are dark with light text.
    pub dark_pages: bool,
    /// Speed of reading aloud (1 is normal).
    pub read_speed: f32,
    /// The voice reading aloud, a number in `speech::VOICES`.
    pub read_voice: usize,
    /// Your cloud folder that keeps the notes the same on every computer.
    pub sync_folder: Option<PathBuf>,
    /// Copy the PDFs to it too.
    pub sync_pdfs: bool,
    /// The day a newer version was last looked for.
    pub update_looked: String,
    /// The newer version you chose not to hear about again.
    pub update_skipped: String,
}

/// The folded tool wheel: a dotted cube that builds itself, the Iron Man
/// style reactor disc, or a round drop of ink dots.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WheelStyle {
    #[default]
    Cube,
    IronMan,
    DotCircle,
    /// No wheel: select text and the tools open above it.
    None,
}

impl WheelStyle {
    pub const ALL: [WheelStyle; 4] = [
        WheelStyle::Cube,
        WheelStyle::IronMan,
        WheelStyle::DotCircle,
        WheelStyle::None,
    ];

    pub fn label(self) -> &'static str {
        match self {
            WheelStyle::Cube => "Cube",
            WheelStyle::IronMan => "Iron Man",
            WheelStyle::DotCircle => "Dot circle",
            WheelStyle::None => "No wheel",
        }
    }
}

/// The bar that opens over selected text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BarStyle {
    /// Your own tools, and the rest behind an arrow.
    #[default]
    Mine,
    /// Every tool in one row.
    All,
}

impl BarStyle {
    pub const ALL: [BarStyle; 2] = [BarStyle::Mine, BarStyle::All];

    pub fn label(self) -> &'static str {
        match self {
            BarStyle::Mine => "My tools",
            BarStyle::All => "All tools",
        }
    }
}

/// A tool on that bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BarTool {
    /// P1 to P4 and more colours.
    Colours,
    Highlight,
    Underline,
    Wavy,
    Merge,
    Copy,
    Google,
    Claude,
    Sticky,
    Text,
    Pen,
    Eraser,
    Stickers,
    Screenshot,
    Paste,
    Undo,
    Redo,
    Menu,
}

impl BarTool {
    /// Every tool, as grouped on the bar that shows them all.
    pub const GROUPS: [&'static [BarTool]; 5] = [
        &[BarTool::Colours],
        &[
            BarTool::Highlight,
            BarTool::Underline,
            BarTool::Wavy,
            BarTool::Merge,
        ],
        &[BarTool::Copy, BarTool::Google, BarTool::Claude],
        &[
            BarTool::Sticky,
            BarTool::Text,
            BarTool::Pen,
            BarTool::Eraser,
            BarTool::Stickers,
        ],
        &[
            BarTool::Screenshot,
            BarTool::Paste,
            BarTool::Undo,
            BarTool::Redo,
            BarTool::Menu,
        ],
    ];
    /// What your own bar starts with.
    pub const FIRST: [BarTool; 6] = [
        BarTool::Colours,
        BarTool::Highlight,
        BarTool::Underline,
        BarTool::Merge,
        BarTool::Copy,
        BarTool::Claude,
    ];
}

/// How the start screen looks: ink and paper in 3D (dots that gather into
/// a book) or 2D (a page drawn in ink). It doesn't follow the theme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum StartScreen {
    /// (There was a third one, "Glass". It had no way back to these two, so
    /// it now means this one.)
    #[default]
    #[serde(alias = "Glass")]
    Ink3D,
    Ink2D,
}

impl StartScreen {
    pub const ALL: [StartScreen; 2] = [StartScreen::Ink3D, StartScreen::Ink2D];

    pub fn label(self) -> &'static str {
        match self {
            StartScreen::Ink3D => "Ink 3D",
            StartScreen::Ink2D => "Ink 2D",
        }
    }
}

/// Light or dark look.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

impl Appearance {
    pub const ALL: [Appearance; 3] = [Appearance::System, Appearance::Light, Appearance::Dark];

    pub fn label(self) -> &'static str {
        match self {
            Appearance::System => "Auto",
            Appearance::Light => "Light",
            Appearance::Dark => "Dark",
        }
    }

    pub fn theme(self) -> eframe::egui::ThemePreference {
        match self {
            Appearance::System => eframe::egui::ThemePreference::System,
            Appearance::Light => eframe::egui::ThemePreference::Light,
            Appearance::Dark => eframe::egui::ThemePreference::Dark,
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            wheel_center: None,
            wheel_open: true,
            ink: Ink::default(),
            tool: Tool::default(),
            merge: false,
            notes_visible: true,
            note_font: crate::rich::NoteFont::default(),
            note_size: 15.0,
            appearance: Appearance::System,
            theme: crate::glass::ThemeName::default(),
            background: None,
            fav_stickers: crate::stickers::default_favourite_stickers(),
            fav_stamps: crate::stickers::default_favourite_stamps(),
            custom_stamps: Vec::new(),
            start_screen: StartScreen::default(),
            start_dark: false,
            wheel_style: WheelStyle::default(),
            bar: BarStyle::default(),
            bar_tools: BarTool::FIRST.to_vec(),
            tint: Default::default(),
            dark_pages: false,
            read_speed: 1.0,
            read_voice: 0,
            sync_folder: None,
            sync_pdfs: false,
            update_looked: String::new(),
            update_skipped: String::new(),
        }
    }
}

pub struct Store {
    root: PathBuf,
}

pub(crate) const MAX_RECENT: usize = 12;
/// The folder with the app's own copies of PDFs (on an iPad).
const KEPT: &str = "pdfs";
/// The name of your background picture, without its kind.
pub(crate) const BACKGROUND: &str = "background";

impl Store {
    /// Store in the platform's app-data folder.
    pub fn open_default() -> Result<Self> {
        let dirs = directories::ProjectDirs::from("com", "MarkitPDF", "MarkitPDF")
            .context("could not find an app-data folder for this user")?;
        Self::at(dirs.data_dir())
    }

    pub fn at(root: &Path) -> Result<Self> {
        fs::create_dir_all(root.join("docs"))
            .with_context(|| format!("could not create {}", root.display()))?;
        Ok(Store {
            root: root.to_path_buf(),
        })
    }

    fn doc_path(&self, doc_id: &str) -> PathBuf {
        self.root.join("docs").join(format!("{doc_id}.json"))
    }

    /// Loads the notes for a PDF. A file that can't be read is moved aside
    /// (to `<id>.corrupt.json`) rather than overwritten by the next save.
    pub fn load_doc(&self, doc_id: &str) -> DocState {
        let path = self.doc_path(doc_id);
        let Ok(bytes) = fs::read(&path) else {
            return DocState::new();
        };
        match serde_json::from_slice(&bytes) {
            Ok(state) => state,
            Err(_) => {
                let _ = fs::rename(&path, path.with_extension("corrupt.json"));
                DocState::new()
            }
        }
    }

    /// The saved notes, or `None` if there are none or they can't be read.
    pub fn read_doc(&self, doc_id: &str) -> Option<DocState> {
        serde_json::from_slice(&fs::read(self.doc_path(doc_id)).ok()?).ok()
    }

    /// The PDFs that have saved notes.
    pub fn doc_ids(&self) -> Vec<String> {
        fs::read_dir(self.root.join("docs"))
            .into_iter()
            .flatten()
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter_map(|n| n.strip_suffix(".json").map(String::from))
            .filter(|n| n.len() == 64)
            .collect()
    }

    /// Folder for the pictures in a PDF's notes.
    pub fn image_dir(&self, doc_id: &str) -> PathBuf {
        self.root.join("docs").join(format!("{doc_id}-images"))
    }

    /// Saves an RGBA picture as a PNG in the PDF's image folder and returns
    /// its file name.
    pub fn save_image(&self, doc_id: &str, rgba: &[u8], w: u32, h: u32) -> Result<String> {
        let dir = self.image_dir(doc_id);
        fs::create_dir_all(&dir).with_context(|| format!("could not create {}", dir.display()))?;
        let name = format!("{}.png", crate::model::new_id());
        image::save_buffer(dir.join(&name), rgba, w, h, image::ColorType::Rgba8)
            .context("could not save the picture")?;
        Ok(name)
    }

    /// Saves PNG bytes (a diagram's picture) in the PDF's image folder and
    /// returns its file name.
    pub fn save_png(&self, doc_id: &str, png: &[u8]) -> Result<String> {
        anyhow::ensure!(png.starts_with(b"\x89PNG\r\n\x1a\n"), "not a PNG picture");
        let dir = self.image_dir(doc_id);
        fs::create_dir_all(&dir).with_context(|| format!("could not create {}", dir.display()))?;
        let name = format!("{}.png", crate::model::new_id());
        write_atomic(&dir.join(&name), png)?;
        Ok(name)
    }

    /// Where the diagram editor keeps its browser data.
    pub fn webview_dir(&self) -> PathBuf {
        self.root.join("webview")
    }

    pub fn save_doc(&self, doc_id: &str, state: &DocState) -> Result<()> {
        write_atomic(&self.doc_path(doc_id), &serde_json::to_vec_pretty(state)?)
    }

    /// Keeps notes for a PDF made from others, with their pictures. Notes it
    /// already has stay.
    pub fn adopt(&self, doc_id: &str, state: &DocState, from: &[&str]) -> Result<()> {
        if self.doc_path(doc_id).exists() || from.contains(&doc_id) {
            return Ok(());
        }
        let to = self.image_dir(doc_id);
        for name in state.excerpts.iter().flat_map(|x| x.pictures()) {
            for id in from {
                let at = self.image_dir(id).join(name);
                if at.is_file() {
                    fs::create_dir_all(&to)
                        .with_context(|| format!("could not create {}", to.display()))?;
                    fs::copy(&at, to.join(name)).context("could not copy a note's picture")?;
                    break;
                }
            }
        }
        self.save_doc(doc_id, state)
    }

    pub fn recent(&self) -> Vec<RecentDoc> {
        let mut list: Vec<RecentDoc> = fs::read(self.root.join("recent.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        for d in &mut list {
            self.follow_move(&mut d.path);
        }
        list
    }

    /// An iPad gives the app's folder a new name each time the app is
    /// installed again. A path into the old one becomes one into this one.
    fn follow_move(&self, path: &mut PathBuf) {
        let inside = [KEPT, BACKGROUND].into_iter().find_map(|name| {
            let parts: Vec<_> = path.iter().collect();
            let at = parts.iter().rposition(|p| {
                p.to_str().is_some_and(|p| {
                    p.strip_prefix(name)
                        .is_some_and(|r| r.is_empty() || r.starts_with('.'))
                })
            })?;
            Some(parts[at..].iter().collect::<PathBuf>())
        });
        if let Some(inside) = inside
            && !path.exists()
            && self.root.join(&inside).exists()
        {
            *path = self.root.join(inside);
        }
    }

    /// Keeps the app's own copy of a PDF that an iPad handed over, so that it
    /// opens again from Recent. Copies of PDFs that have left the Recent list
    /// are deleted; their notes stay, and come back with the PDF.
    pub fn keep_pdf(&self, from: &Path, recent: &[RecentDoc]) -> Result<PathBuf> {
        let kept = self.root.join(KEPT);
        let id = doc_id_for(&fs::read(from)?);
        for old in fs::read_dir(&kept).into_iter().flatten().flatten() {
            let name = old.file_name();
            if name != id.as_str() && !recent.iter().any(|r| name == r.doc_id.as_str()) {
                let _ = fs::remove_dir_all(old.path());
            }
        }
        let to = kept
            .join(&id)
            .join(from.file_name().unwrap_or("document.pdf".as_ref()));
        if to != from {
            // (The same PDF again, perhaps under a new name.)
            let _ = fs::remove_dir_all(kept.join(&id));
            fs::create_dir_all(kept.join(&id))?;
            fs::copy(from, &to)?;
            let _ = fs::remove_file(from);
        }
        Ok(to)
    }

    pub fn settings(&self) -> Settings {
        let mut s: Settings = fs::read(self.root.join("settings.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        // Medium notes used to be 14.
        if s.note_size == 14.0 {
            s.note_size = 15.0;
        }
        if let Some(b) = &mut s.background {
            self.follow_move(b);
        }
        s
    }

    /// The app's data folder.
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn save_settings(&self, settings: &Settings) -> Result<()> {
        write_atomic(
            &self.root.join("settings.json"),
            &serde_json::to_vec_pretty(settings)?,
        )
    }

    /// Saves the recent list as it is (after the page you're on changed).
    pub fn save_recent(&self, list: &[RecentDoc]) -> Result<()> {
        write_atomic(
            &self.root.join("recent.json"),
            &serde_json::to_vec_pretty(list)?,
        )
    }

    /// Adds PDFs that came with a sync below the ones opened here, while
    /// there is room. `None` if the list stays as it was.
    pub fn offer_recent(&self, docs: Vec<RecentDoc>) -> Result<Option<Vec<RecentDoc>>> {
        let mut list = self.recent();
        let was = list.len();
        for d in docs {
            if list.len() < MAX_RECENT && !list.iter().any(|r| r.doc_id == d.doc_id) {
                list.push(d);
            }
        }
        if list.len() == was {
            return Ok(None);
        }
        self.save_recent(&list)?;
        Ok(Some(list))
    }

    /// Puts the document at the top of the recent list.
    pub fn touch_recent(&self, doc: RecentDoc) -> Result<Vec<RecentDoc>> {
        let mut list = self.recent();
        list.retain(|d| d.doc_id != doc.doc_id && d.path != doc.path);
        list.insert(0, doc);
        list.truncate(MAX_RECENT);
        write_atomic(
            &self.root.join("recent.json"),
            &serde_json::to_vec_pretty(&list)?,
        )?;
        Ok(list)
    }
}

/// Id of a PDF: hex SHA-256 of its bytes.
pub fn doc_id_for(bytes: &[u8]) -> String {
    let hash = Sha256::digest(bytes);
    hash.iter().map(|b| format!("{b:02x}")).collect()
}

/// Writes to a temporary file then renames it, so a crash never leaves a
/// half-written notes file.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, bytes).with_context(|| format!("could not write {}", tmp.display()))?;
    fs::rename(&tmp, path).with_context(|| format!("could not replace {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{PageRect, Priority, Segment, Style};

    #[test]
    fn the_full_bar_has_every_tool_once() {
        let all: Vec<BarTool> = BarTool::GROUPS.concat();
        let once: std::collections::HashSet<_> = all.iter().collect();
        assert_eq!((all.len(), once.len()), (18, 18));
        assert!(BarTool::FIRST.iter().all(|t| all.contains(t)));
    }

    fn recent_doc(doc_id: &str, path: &Path) -> RecentDoc {
        RecentDoc {
            doc_id: doc_id.into(),
            title: String::new(),
            path: path.into(),
            opened_at: String::new(),
            last_page: 0,
            page_count: 0,
        }
    }

    #[test]
    fn kept_pdfs_are_found_after_the_app_is_installed_again() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = (dir.path().join("A"), dir.path().join("B"));
        let store = Store::at(&old).unwrap();
        let picked = dir.path().join("Heart.pdf");
        fs::write(&picked, b"one").unwrap();
        let kept = store.keep_pdf(&picked, &[]).unwrap();
        assert!(!picked.exists() && kept.starts_with(&old));
        // Opened from Recent again: it stays where it is.
        assert_eq!(store.keep_pdf(&kept, &[]).unwrap(), kept);
        let elsewhere = dir.path().join("Mine.pdf");
        store.touch_recent(recent_doc("x", &elsewhere)).unwrap();
        store
            .touch_recent(recent_doc(&doc_id_for(b"one"), &kept))
            .unwrap();
        let background = old.join("background.png");
        fs::write(&background, b"").unwrap();
        let s = Settings {
            background: Some(background),
            ..Default::default()
        };
        store.save_settings(&s).unwrap();

        fs::rename(&old, &new).unwrap();
        let store = Store::at(&new).unwrap();
        let list = store.recent();
        assert!(list[0].path.starts_with(&new) && list[0].path.exists());
        assert_eq!(list[1].path, elsewhere);
        assert_eq!(
            store.settings().background,
            Some(new.join("background.png"))
        );

        // One that has left the list makes room.
        fs::write(&picked, b"two").unwrap();
        store.keep_pdf(&picked, &[]).unwrap();
        assert!(!list[0].path.exists());
    }

    #[test]
    fn old_settings_keep_the_wheel_and_get_the_new_choices() {
        let s: Settings = serde_json::from_str(r#"{"wheel_style":"IronMan"}"#).unwrap();
        assert_eq!(s.wheel_style, WheelStyle::IronMan);
        assert_eq!(s.bar_tools, BarTool::FIRST);
        assert_eq!(s.tint, crate::glass::Tint::WhiteRed);
    }

    #[test]
    fn the_start_screen_is_always_ink() {
        let read = |s: &str| -> Settings {
            serde_json::from_str(&format!(r#"{{"start_screen":"{s}","theme":"Classic"}}"#)).unwrap()
        };
        assert_eq!(read("Glass").start_screen, StartScreen::Ink3D);
        assert_eq!(read("Glass").theme, crate::glass::ThemeName::Classic);
        assert_eq!(read("Ink2D").start_screen, StartScreen::Ink2D);
    }

    #[test]
    fn notes_round_trip_per_document() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::at(dir.path()).unwrap();
        let a = doc_id_for(b"pdf one");
        let b = doc_id_for(b"pdf two");
        assert_ne!(a, b);

        let mut state = DocState::new();
        state.add_highlight(
            Segment {
                id: "s".into(),
                page: 0,
                text: "hi".into(),
                char_start: 0,
                char_end: 2,
                rects: vec![PageRect {
                    x: 0.0,
                    y: 0.0,
                    w: 1.0,
                    h: 1.0,
                }],
                created_at: "t".into(),
            },
            Priority::P1,
            Style::Highlight,
            None,
            "t",
        );
        store.save_doc(&a, &state).unwrap();
        assert_eq!(store.load_doc(&a), state);
        assert!(store.load_doc(&b).excerpts.is_empty());
    }

    #[test]
    fn recent_list_moves_reopened_doc_to_top() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::at(dir.path()).unwrap();
        let mk = |id: &str| RecentDoc {
            doc_id: id.into(),
            title: id.into(),
            path: PathBuf::from(format!("/{id}.pdf")),
            opened_at: "t".into(),
            last_page: 0,
            page_count: 0,
        };
        store.touch_recent(mk("a")).unwrap();
        store.touch_recent(mk("b")).unwrap();
        let list = store.touch_recent(mk("a")).unwrap();
        let ids: Vec<_> = list.iter().map(|d| d.doc_id.as_str()).collect();
        assert_eq!(ids, vec!["a", "b"]);
        assert_eq!(store.recent(), list);
    }

    #[test]
    fn older_recent_lists_load_and_page_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::at(dir.path()).unwrap();
        // A list saved before the page was remembered.
        fs::write(
            dir.path().join("recent.json"),
            r#"[{"doc_id":"a","title":"A","path":"/a.pdf","opened_at":"t"}]"#,
        )
        .unwrap();
        let mut list = store.recent();
        assert_eq!(list[0].last_page, 0);
        list[0].last_page = 41;
        list[0].page_count = 448;
        store.save_recent(&list).unwrap();
        assert_eq!(store.recent()[0].last_page, 41);
        assert_eq!(store.recent()[0].page_count, 448);
    }

    #[test]
    fn settings_round_trip_and_default_when_missing() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::at(dir.path()).unwrap();
        assert_eq!(store.settings(), Settings::default());
        let s = Settings {
            wheel_center: Some([120.0, 300.0]),
            wheel_open: false,
            ink: Ink::Custom([1, 2, 3]),
            tool: Tool::Pen,
            merge: true,
            notes_visible: false,
            ..Settings::default()
        };
        store.save_settings(&s).unwrap();
        assert_eq!(store.settings(), s);
        // Older or partial files still load, filling in the rest.
        fs::write(dir.path().join("settings.json"), br#"{"merge":true}"#).unwrap();
        let loaded = store.settings();
        assert!(loaded.merge && loaded.wheel_open && loaded.notes_visible);
    }

    #[test]
    fn corrupt_file_loads_as_empty() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::at(dir.path()).unwrap();
        fs::write(dir.path().join("docs/x.json"), b"{not json").unwrap();
        assert!(store.load_doc("x").excerpts.is_empty());
        assert!(dir.path().join("docs/x.corrupt.json").exists());
    }

    #[test]
    fn pictures_are_saved_per_pdf() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::at(dir.path()).unwrap();
        let px = [255u8, 0, 0, 255].repeat(6);
        let name = store.save_image("abc", &px, 3, 2).unwrap();
        assert!(name.ends_with(".png"));
        let back = image::open(store.image_dir("abc").join(&name)).unwrap();
        assert_eq!((back.width(), back.height()), (3, 2));
    }

    #[test]
    fn diagram_pictures_must_be_png() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::at(dir.path()).unwrap();
        let mut png = Vec::new();
        image::RgbaImage::new(4, 3)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let name = store.save_png("abc", &png).unwrap();
        let back = image::open(store.image_dir("abc").join(&name)).unwrap();
        assert_eq!((back.width(), back.height()), (4, 3));
        assert!(store.save_png("abc", b"<svg/>").is_err());
    }
}
