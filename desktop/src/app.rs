//! The MarkitPDF window: the PDF pages, the notes panel, and a round tool
//! wheel floating over them.

mod banner;
mod clips;
mod extras;
mod pages;
mod selbar;
mod side;
mod split;
mod syncing;
mod updating;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Id, Key, Layout, Margin, Pos2, Rect,
    RichText, ScrollArea, Sense, Shape, Stroke, TextEdit, TextureHandle, TextureOptions, Vec2,
};

use crate::composite::{self, PixelHighlight};
use crate::diagram::{self, FromDrawio};
use crate::files::{self, Picture, SaveAs};
use crate::glass;
use crate::model::{
    self, DocState, Ink, Mark, MarkKind, PageRect, Priority, STICKY_SIZE, Segment, Style,
};
use crate::pdf::PdfDoc;
use crate::phone::{self, Drag, Touch};
use crate::rich::{self, Block};
use crate::selection;
use crate::store::{self, RecentDoc, Settings, Store};
use crate::wheel::{self, Action, Button, Tool, WheelState, WheelView};

/// Egui points per PDF point at 100% zoom (PDF is 72 dpi, screens ~96).
const BASE_SCALE: f32 = 96.0 / 72.0;
const PAGE_GAP: f32 = 16.0;
const MIN_ZOOM: f32 = 0.25;
const MAX_ZOOM: f32 = 5.0;
/// How many not-yet-rendered pages to draw per frame, to keep scrolling smooth.
const RENDERS_PER_FRAME: usize = 2;
const SAVE_DELAY: Duration = Duration::from_millis(400);
/// Most undo steps kept per document.
const MAX_UNDO: usize = 100;
/// Pen line width, in PDF points.
const PEN_WIDTH: f32 = 2.0;
/// Text box font size and default width, in PDF points.
const TEXT_SIZE: f32 = 12.0;
/// Text sizes offered for text boxes (points on the page).
const TEXT_SIZES: [(&str, f32); 12] = [
    ("8", 8.0),
    ("10", 10.0),
    ("12", 12.0),
    ("14", 14.0),
    ("16", 16.0),
    ("18", 18.0),
    ("20", 20.0),
    ("24", 24.0),
    ("28", 28.0),
    ("32", 32.0),
    ("40", 40.0),
    ("48", 48.0),
];
const TEXT_WIDTH: f32 = 220.0;
const BLUE: Color32 = Color32::from_rgb(0x25, 0x63, 0xeb);

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// A note's colour for its name and strip: the strong one on light panels,
/// the light one on dark panels, where the strong one is hard to read.
fn label_colour(ink: Ink, dark: bool) -> Color32 {
    rgb(if dark {
        ink.fill_rgb()
    } else {
        ink.accent_rgb()
    })
}

/// Highlighter colour. The selected note's highlight is a little deeper,
/// without changing its hue.
fn highlight_rgb(ink: Ink, strong: bool) -> [u8; 3] {
    let fill = ink.fill_rgb();
    if !strong {
        return fill;
    }
    fill.map(|v| (v as u16 * 88 / 100) as u8)
}

/// A text selection on one page, as character indexes.
#[derive(Clone, Copy, Debug)]
struct Selection {
    page: usize,
    anchor: usize,
    head: usize,
}

impl Selection {
    fn range(&self) -> (usize, usize) {
        selection::range(self.anchor, self.head)
    }
}

/// A rendered page kept on the GPU, plus the plain render so highlights can
/// be repainted without asking PDFium again.
struct PageTexture {
    width_px: u32,
    height_px: u32,
    base: Vec<u8>,
    texture: TextureHandle,
    /// Fingerprint of the highlights painted into `texture`.
    painted: Option<u64>,
}

/// Dragging out a box for a screenshot.
#[derive(Clone, Debug, Default)]
struct Snip {
    /// Screen points where the drag started and where it is now.
    drag: Option<(Pos2, Pos2)>,
    /// Add the picture to this note instead of making a new one.
    target: Option<String>,
}

/// What the notes panel asks for this frame.
enum NotesRequest {
    /// Add something to this note.
    Insert(String, clips::Insert),
    /// Take a screenshot for this note.
    Screenshot(String),
    /// Save this picture (file name) somewhere.
    SavePicture(String),
    /// Open the diagram panel for this note.
    Diagram(String),
    /// Take the diagram out of this note.
    RemoveDiagram(String),
    ExportMarkdown,
    SavePdf,
    /// Send all notes to Notion.
    SendToNotion,
    /// Open this PDF's page in Notion.
    OpenInNotion,
    Flashcards,
    /// Arrange the pages.
    Arrange,
    /// Open another PDF at one of its notes.
    OpenNote {
        path: PathBuf,
        page: usize,
        id: String,
    },
}

/// A finished screenshot box.
#[derive(Clone)]
struct Snipped {
    /// On screen, to crop the captured window.
    rect: Rect,
    /// The page and the box on it, when the box started on a page.
    area: Option<(usize, PageRect)>,
    target: Option<String>,
}

struct OpenDoc {
    pdf: PdfDoc,
    /// The PDF file's bytes, for "Save PDF".
    bytes: Vec<u8>,
    doc_id: String,
    title: String,
    state: DocState,
    /// Set when notes changed and have not been written yet.
    dirty_since: Option<Instant>,
    textures: HashMap<usize, PageTexture>,
    selection: Option<Selection>,
    /// The highlight popup is open for the current selection, at this point.
    popup_at: Option<selbar::BarAt>,
    /// Where the pages are in the window this frame, and the window's part
    /// that shows them.
    page_rects: Vec<(usize, Rect)>,
    /// Where the notes are in the panel now, as far as they show.
    card_rects: Vec<(String, Rect)>,
    view: Rect,
    /// The sentence being read aloud: page and characters.
    reading: Option<(usize, usize, usize)>,
    /// The list of references, once a citation was clicked.
    references: Option<Vec<crate::cite::Reference>>,
    cite: Option<extras::CiteOpen>,
    /// Where you were before following a link: page and points down it.
    back: Option<(usize, f32)>,
    /// The excerpt selected in the notes panel (also where merged highlights go).
    active: Option<String>,
    /// Newest excerpt, used as the merge target when nothing is selected.
    last_created: Option<String>,
    /// Scroll the pages so this page is at the top, on the next frame.
    scroll_to_page: Option<usize>,
    /// With it: how far down the page (in points), and how far down the
    /// window that spot should be (0 to 1).
    scroll_to_spot: Option<(f32, f32)>,
    /// The PDF's own bookmarks.
    outline: Vec<crate::pdf::OutlineItem>,
    /// They were worked out from the text, as the PDF has none.
    headings: crate::headings::Headings,
    /// Searching the PDF's text.
    find: crate::find::Finder,
    figures: crate::find::Figures,
    /// Small page pictures (`None` if one couldn't be drawn).
    thumbs: side::Thumbs,
    /// Scroll the notes panel to the active card, on the next frame.
    scroll_notes_to_active: bool,
    current_page: usize,
    /// Page and page point in the middle of the view (where Paste puts text).
    view_center: Option<(usize, [f32; 2])>,
    undo: Vec<DocState>,
    redo: Vec<DocState>,
    /// The text box or sticky note being typed in.
    editing: Option<String>,
    /// Put the keyboard focus in the editor on the next frame.
    focus_editor: bool,
    /// The pen stroke being drawn: page and points.
    stroke: Option<(usize, Vec<[f32; 2]>)>,
    /// A text box, sticky note or sticker being dragged, and where it was
    /// grabbed.
    moving: Option<(String, [f32; 2])>,
    /// A sticker being resized by its corner.
    resizing: Option<String>,
    /// A sticker picked on the wheel or in the tray, waiting for a click on
    /// the page.
    placing: Option<String>,
    /// The eraser removed something during the current gesture.
    erased: bool,
    /// Set while the Screenshot button waits for a box to be dragged.
    snip: Option<Snip>,
    /// Text of the last selection (marked straight away), for Copy.
    last_text: Option<String>,
    /// Where the pictures in this PDF's notes are kept.
    image_dir: Option<PathBuf>,
    /// Loaded note pictures, by file name (`None` if it couldn't be read).
    pictures: HashMap<String, Option<egui::TextureHandle>>,
    /// What the fingers on the pages are doing (phones).
    touch: Touch,
    /// Scrolling on after a flick, in points a second (phones).
    flick: Vec2,
    /// The spot of the pages a scrolling finger holds (phones).
    grab: Option<Vec2>,
    /// Where the pages were last frame: zoom, scroll offset and view.
    last_view: Option<(f32, Vec2, Rect)>,
}

impl OpenDoc {
    fn mark_dirty(&mut self) {
        self.dirty_since.get_or_insert_with(Instant::now);
    }

    /// Remembers the notes as they are now, before a change, for Undo.
    fn checkpoint(&mut self) {
        push_undo(&mut self.undo, &mut self.redo, self.state.clone());
    }

    /// Drops the last checkpoint when the change it was for didn't happen.
    fn drop_checkpoint(&mut self) {
        self.undo.pop();
    }

    fn undo(&mut self) -> bool {
        self.finish_editing();
        let Some(prev) = self.undo.pop() else {
            return false;
        };
        self.redo.push(std::mem::replace(&mut self.state, prev));
        self.after_history_change();
        true
    }

    fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        self.undo.push(std::mem::replace(&mut self.state, next));
        self.after_history_change();
        true
    }

    fn after_history_change(&mut self) {
        self.editing = None;
        self.moving = None;
        self.stroke = None;
        let exists = |id: &Option<String>, s: &DocState| {
            id.as_deref().is_some_and(|id| s.find(id).is_some())
        };
        if !exists(&self.active, &self.state) {
            self.active = None;
        }
        if !exists(&self.last_created, &self.state) {
            self.last_created = None;
        }
        self.mark_dirty();
    }

    /// Stops typing in a text box or sticky note; an empty one is removed.
    fn finish_editing(&mut self) {
        let Some(id) = self.editing.take() else {
            return;
        };
        let empty = self
            .state
            .marks
            .iter()
            .find(|m| m.id == id)
            .and_then(|m| m.text())
            .is_some_and(|t| t.trim().is_empty());
        if empty {
            self.state.remove(&id);
            self.mark_dirty();
        }
    }

    fn start_editing(&mut self, id: String) {
        if self.editing.as_deref() == Some(id.as_str()) {
            return;
        }
        self.finish_editing();
        // One undo step for each round of typing.
        self.checkpoint();
        self.editing = Some(id);
        self.focus_editor = true;
    }

    /// Adds a text box with `text` at a page point and returns its id.
    fn add_text_box(&mut self, page: usize, at: [f32; 2], text: String, ink: Ink) -> String {
        let (page_w, page_h) = self
            .pdf
            .page_sizes
            .get(page)
            .copied()
            .unwrap_or((600.0, 800.0));
        let x = at[0].clamp(0.0, (page_w - 60.0).max(0.0));
        let y = at[1].clamp(0.0, (page_h - TEXT_SIZE * 2.0).max(0.0));
        let w = TEXT_WIDTH.min(page_w - x - 8.0).max(60.0);
        let id = model::new_id();
        self.state.marks.push(Mark {
            id: id.clone(),
            page,
            colour: ink.accent_rgb(),
            kind: MarkKind::TextBox {
                rect: PageRect {
                    x,
                    y,
                    w,
                    h: TEXT_SIZE * 1.4,
                },
                text,
                font_size: TEXT_SIZE,
                font: Default::default(),
                border: false,
                fill: None,
            },
            created_at: model::now_string(),
        });
        self.mark_dirty();
        id
    }

    /// Removes whatever is under the page point: pen strokes, text boxes,
    /// sticky notes and highlights. Returns whether anything went.
    fn erase_at(&mut self, page: usize, x: f32, y: f32, slop: f32) -> bool {
        let before = (self.state.marks.len(), self.state.excerpts.len());
        self.state.marks.retain(|m| !m.hit(page, x, y, slop));
        let hit: Vec<String> = self
            .state
            .excerpts
            .iter()
            .filter(|e| {
                e.segments
                    .iter()
                    .any(|s| s.page == page && s.rects.iter().any(|r| r.contains(x, y)))
            })
            .map(|e| e.id.clone())
            .collect();
        for id in hit {
            self.state.remove(&id);
            if self.active.as_deref() == Some(id.as_str()) {
                self.active = None;
            }
            if self.last_created.as_deref() == Some(id.as_str()) {
                self.last_created = None;
            }
        }
        let changed = before != (self.state.marks.len(), self.state.excerpts.len());
        if changed {
            self.mark_dirty();
        }
        changed
    }
}

fn push_undo(undo: &mut Vec<DocState>, redo: &mut Vec<DocState>, state: DocState) {
    undo.push(state);
    if undo.len() > MAX_UNDO {
        undo.remove(0);
    }
    redo.clear();
}

/// Taking a screenshot of a box on the page: the wheel and other overlays
/// are hidden for a frame, then the window is captured and cropped.
enum Shot {
    Idle,
    /// Hide overlays this frame, and ask for the next frame to be captured.
    Hide(Snipped),
    /// Waiting for the captured image.
    Waiting(Snipped, Arc<Mutex<Option<Arc<egui::ColorImage>>>>),
}

pub struct MarkitApp {
    store: Option<Store>,
    recent: Vec<RecentDoc>,
    /// The start screen's contents, worked out when it is first shown.
    home: Option<crate::home::Home>,
    /// Open the next PDF at this page (a note on the start screen).
    pending_page: Option<usize>,
    /// … with this note chosen.
    pending_note: Option<String>,
    side: side::Side,
    bar: selbar::SelBar,
    /// Reading aloud.
    reader: Option<extras::Reader>,
    /// Flashcards, shown in place of the pages.
    study: Option<extras::Study>,
    /// The page arranger, also shown in place of the pages.
    arrange: Option<pages::Arrange>,
    /// The other PDF, with two side by side.
    pane: Option<split::Pane>,
    /// The wheel folds to its dot on the start screen, out of the way; it
    /// opens again with the next PDF if it was open.
    wheel_was_open: bool,
    /// Where the folded wheel stays on a phone.
    wheel_rest: Option<Pos2>,
    doc: Option<OpenDoc>,
    zoom: f32,
    /// Colour, tool, Merge highlights, notes panel and wheel position; saved.
    settings: Settings,
    wheel: WheelState,
    /// The wheel's menu, open next to this point.
    menu_at: Option<Pos2>,
    shot: Shot,
    /// Last title sent to the window, so it is only sent when it changes.
    window_title: String,
    /// One-line message in the footer, e.g. "Saved" or an error.
    status: Option<(String, bool)>,
    /// A problem that stops the app from working (e.g. PDFium missing).
    fatal: Option<String>,
    pending_open: Option<PathBuf>,
    /// The custom background picture, loaded.
    background: Option<(PathBuf, Option<TextureHandle>)>,
    tray: Tray,
    /// draw.io, open for one note in the diagram panel.
    diagram: Option<diagram::Editor>,
    /// A note whose diagram opens once the open one has closed.
    diagram_next: Option<String>,
    /// The open diagram has changed (one undo step each time it opens).
    diagram_changed: bool,
    /// Google, open in the search panel.
    search: Option<crate::web::Search>,
    clips: clips::Clips,
    /// Text to look up on Google on the next frame.
    search_request: Option<String>,
    notion: NotionState,
    sync: syncing::SyncState,
    update: updating::UpdateState,
    /// On a phone, the zoom that made the page fill the width, and that
    /// width; `None` to work it out on the next frame.
    fitted: Option<(f32, f32)>,
    /// The long press that already brought up the wheel (when it began).
    held: Option<f64>,
    #[cfg(target_os = "android")]
    fingers: phone::Fingers,
}

/// Sending notes to Notion: the saved connection, the setup window and a
/// send under way.
#[derive(Default)]
struct NotionState {
    config: crate::notion::Config,
    /// The "Connect Notion" window is open.
    setup: Option<NotionSetup>,
    /// A send under way: its news, and the PDF it is for.
    sending: Option<(std::sync::mpsc::Receiver<crate::notion::Progress>, String)>,
}

#[derive(Default)]
struct NotionSetup {
    token: String,
    link: String,
    pages: Vec<crate::notion::Target>,
    chosen: Option<crate::notion::Target>,
    looking: Option<std::sync::mpsc::Receiver<anyhow::Result<crate::notion::Connected>>>,
    error: Option<String>,
    /// Send as soon as it is set up.
    then_send: bool,
}

/// The sticker tray: the whole sticker library, stamps and favourites.
#[derive(Default)]
struct Tray {
    open: bool,
    /// Showing stamps (else stickers).
    stamps: bool,
    /// Group of stickers shown: `None` for favourites, `Some("")` for all.
    group: Option<&'static str>,
    search: String,
    new_word: String,
    new_colour: Priority,
}

impl MarkitApp {
    /// Waits for a click on the page to stick `art` down.
    fn start_placing(&mut self, art: String) {
        let Some(doc) = &mut self.doc else {
            self.status = Some(("Open a PDF first".into(), true));
            return;
        };
        self.status = Some((
            format!(
                "{}: {}",
                crate::stickers::label(&art),
                phone::say(
                    "click the page to place it (Shift-click for more, Esc to stop)",
                    "tap the page to place it",
                )
            ),
            false,
        ));
        doc.placing = Some(art);
    }

    /// The sticker tray: every sticker and stamp, with search, groups and
    /// stars for favourites (favourites go on the wheel's rings).
    fn sticker_tray(&mut self, ctx: &egui::Context) {
        if !self.tray.open {
            return;
        }
        let mut open = true;
        let mut pick = None;
        let mut settings_changed = false;
        let near = self
            .wheel
            .center
            .map(|c| c + Vec2::new(wheel::STICK_OUT + 16.0, -220.0))
            .unwrap_or(Pos2::new(400.0, 80.0));
        egui::Window::new("Stickers")
            .open(&mut open)
            .default_pos(near)
            .default_size([400.0, 470.0])
            .resizable(true)
            .collapsible(false)
            .show(ctx, |ui| {
                let tray = &mut self.tray;
                let settings = &mut self.settings;
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut tray.stamps, false, "Stickers");
                    ui.selectable_value(&mut tray.stamps, true, "Study stamps");
                });
                ui.add_space(4.0);
                if !tray.stamps {
                    ui.add(
                        TextEdit::singleline(&mut tray.search)
                            .hint_text("Search stickers… (fire, star, book)")
                            .desired_width(f32::INFINITY),
                    );
                    ui.horizontal_wrapped(|ui| {
                        ui.selectable_value(&mut tray.group, None, "★ Favourites");
                        ui.selectable_value(&mut tray.group, Some(""), "All");
                        for g in crate::stickers::GROUPS {
                            ui.selectable_value(&mut tray.group, Some(g), g);
                        }
                    });
                    ui.separator();
                    let q = tray.search.trim().to_lowercase();
                    let arts: Vec<String> = match tray.group {
                        None => settings.fav_stickers.clone(),
                        Some(g) => crate::stickers::library()
                            .iter()
                            .filter(|s| g.is_empty() || s.group == g)
                            .filter(|s| q.is_empty() || s.name.contains(q.as_str()))
                            .map(|s| s.art())
                            .collect(),
                    };
                    if arts.is_empty() {
                        ui.weak(if tray.group.is_none() {
                            "Star stickers to put them on the wheel."
                        } else {
                            "No stickers match."
                        });
                    }
                    let cell = 52.0;
                    let cols = ((ui.available_width() / cell).floor() as usize).max(1);
                    let rows = arts.len().div_ceil(cols);
                    ScrollArea::vertical().auto_shrink(false).show_rows(
                        ui,
                        cell,
                        rows,
                        |ui, range| {
                            for row in range {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 0.0;
                                    for art in arts.iter().skip(row * cols).take(cols) {
                                        let fav = settings.fav_stickers.contains(art);
                                        match sticker_tile(ui, art, Vec2::splat(cell), fav) {
                                            TileClick::Pick => pick = Some(art.clone()),
                                            TileClick::Star => {
                                                toggle(&mut settings.fav_stickers, art);
                                                settings_changed = true;
                                            }
                                            TileClick::None => {}
                                        }
                                    }
                                });
                            }
                        },
                    );
                } else {
                    let mut all = crate::stickers::builtin_stamps();
                    all.extend(settings.custom_stamps.iter().cloned());
                    ScrollArea::vertical()
                        .auto_shrink(false)
                        .max_height(ui.available_height() - 70.0)
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                for art in &all {
                                    let h = 44.0;
                                    let w = (h * crate::stickers::aspect(art)).min(170.0);
                                    let fav = settings.fav_stamps.contains(art);
                                    match sticker_tile(ui, art, Vec2::new(w + 8.0, h), fav) {
                                        TileClick::Pick => pick = Some(art.clone()),
                                        TileClick::Star => {
                                            toggle(&mut settings.fav_stamps, art);
                                            settings_changed = true;
                                        }
                                        TileClick::None => {}
                                    }
                                }
                            });
                        });
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.add(
                            TextEdit::singleline(&mut tray.new_word)
                                .hint_text("Your own stamp…")
                                .desired_width(130.0)
                                .char_limit(16),
                        );
                        for p in Priority::ALL {
                            ui.selectable_value(
                                &mut tray.new_colour,
                                p,
                                RichText::new(p.short()).color(rgb(p.accent_rgb())).strong(),
                            );
                        }
                        let word = tray.new_word.trim().to_string();
                        if ui
                            .add_enabled(!word.is_empty(), egui::Button::new("Add"))
                            .clicked()
                        {
                            let art = crate::stickers::stamp_art(&word, tray.new_colour);
                            if !settings.custom_stamps.contains(&art) {
                                settings.custom_stamps.push(art.clone());
                            }
                            if !settings.fav_stamps.contains(&art) {
                                settings.fav_stamps.push(art);
                            }
                            tray.new_word.clear();
                            settings_changed = true;
                        }
                    });
                }
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.weak(
                        RichText::new(
                            "Click to place, ☆ to put it on the wheel. \
                             Stickers: OpenMoji (openmoji.org), CC BY-SA 4.0.",
                        )
                        .small(),
                    );
                });
            });
        if !open {
            self.tray.open = false;
        }
        if settings_changed {
            self.save_settings();
        }
        if let Some(art) = pick {
            self.start_placing(art);
        }
    }

    /// Asks for a picture and keeps a copy of it as the background.
    fn pick_background(&mut self) {
        if let Some(path) = files::pick_picture() {
            self.use_background(&path);
        }
    }

    /// Keeps a copy of this picture as the background.
    fn use_background(&mut self, path: &Path) {
        let Some(store) = &self.store else {
            return;
        };
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("png")
            .to_ascii_lowercase();
        let dest = store.root().join(format!("background.{ext}"));
        match std::fs::copy(path, &dest) {
            Ok(_) => {
                self.settings.background = Some(dest);
                self.background = None;
            }
            Err(e) => self.status = Some((format!("Couldn't use that picture: {e}"), true)),
        }
    }

    /// Paints the custom background picture, filling the window (cropped,
    /// never stretched). False if there is none.
    fn paint_background(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        rect: Rect,
    ) -> bool {
        let Some(path) = self.settings.background.clone() else {
            return false;
        };
        if self.background.as_ref().is_none_or(|(p, _)| *p != path) {
            let tex = load_background(ctx, &path);
            if tex.is_none() {
                self.status = Some(("Couldn't load the background picture".into(), true));
            }
            self.background = Some((path, tex));
        }
        let Some((_, Some(tex))) = &self.background else {
            return false;
        };
        let size = tex.resolution_vec2();
        let scale = (rect.width() / size.x).max(rect.height() / size.y);
        let shown = size * scale;
        let uv_size = Vec2::new(rect.width() / shown.x, rect.height() / shown.y);
        let uv_min = (Vec2::splat(1.0) - uv_size) / 2.0;
        painter.image(
            tex.id(),
            rect,
            Rect::from_min_size(uv_min.to_pos2(), uv_size),
            Color32::WHITE,
        );
        true
    }

    pub fn new(cc: &eframe::CreationContext<'_>, open_path: Option<PathBuf>) -> Self {
        // Ctrl +/- zoom the PDF, not the whole interface.
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        crate::rich::install_fonts(&cc.egui_ctx);

        let (store, status) = match Store::open_default() {
            Ok(s) => (Some(s), None),
            Err(e) => (None, Some((format!("Notes can't be saved: {e:#}"), true))),
        };
        let recent = store.as_ref().map(|s| s.recent()).unwrap_or_default();
        let notion_config = store
            .as_ref()
            .map(|s| crate::notion::Config::load(s.root()))
            .unwrap_or_default();
        let settings = store.as_ref().map(|s| s.settings()).unwrap_or_default();
        cc.egui_ctx.set_theme(settings.appearance.theme());
        glass::install(&cc.egui_ctx, settings.theme);
        let wheel = WheelState {
            center: settings.wheel_center.map(|[x, y]| Pos2::new(x, y)),
            open: settings.wheel_open,
            palette_open: false,
            stickers_open: false,
            turn: 0.0,
        };
        let (fatal, status) = match crate::pdf::ready() {
            Ok(true) => (None, status),
            Ok(false) => {
                let text = "PDFs open without the extra protection on this computer";
                (None, status.or(Some((text.into(), false))))
            }
            Err(e) => (Some(format!("{e:#}")), status),
        };
        MarkitApp {
            store,
            recent,
            home: None,
            pending_page: None,
            pending_note: None,
            side: Default::default(),
            bar: Default::default(),
            reader: None,
            study: None,
            arrange: None,
            pane: None,
            wheel_was_open: false,
            wheel_rest: None,
            doc: None,
            zoom: 1.0,
            settings,
            wheel,
            menu_at: None,
            shot: Shot::Idle,
            window_title: String::new(),
            status,
            fatal,
            pending_open: open_path,
            background: None,
            tray: Tray {
                group: Some(""),
                ..Default::default()
            },
            diagram: None,
            diagram_next: None,
            diagram_changed: false,
            search: None,
            clips: Default::default(),
            search_request: None,
            sync: Default::default(),
            update: Default::default(),
            notion: NotionState {
                config: notion_config,
                ..Default::default()
            },
            fitted: None,
            held: None,
            #[cfg(target_os = "android")]
            fingers: Default::default(),
        }
    }

    // ----- documents -------------------------------------------------------

    fn open_path(&mut self, path: &Path) {
        if let Some(doc) = &mut self.doc {
            doc.finish_editing();
        }
        // The diagram is saved as it is drawn; its picture stays as it was.
        self.close_diagram_now();
        self.save_now();
        self.home = None;
        match self.try_open(path) {
            Ok(mut doc) => {
                self.status = None;
                // One that is open on the other side is brought to hand.
                let other = self.pane.as_ref().and_then(|p| p.doc.as_ref());
                if other.is_some_and(|d| d.doc_id == doc.doc_id) {
                    self.swap_panes();
                    if let (Some(d), true) = (&mut self.doc, doc.active.is_some()) {
                        d.scroll_to_page = doc.scroll_to_page.take();
                        d.active = doc.active.take();
                        d.scroll_notes_to_active = true;
                    }
                    return;
                }
                self.doc = Some(doc);
                self.fitted = None;
                // On a phone the open wheel would cover the page.
                if std::mem::take(&mut self.wheel_was_open) && !phone::is_phone() {
                    self.wheel.open = true;
                }
            }
            Err(e) => {
                self.status = Some((format!("Could not open {}: {e:#}", path.display()), true))
            }
        }
    }

    fn try_open(&mut self, path: &Path) -> anyhow::Result<OpenDoc> {
        let bytes = std::fs::read(path)?;
        let doc_id = store::doc_id_for(&bytes);
        let pdf = PdfDoc::open(bytes.clone())?;
        let title = pdf.title().unwrap_or_else(|| {
            path.file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        });
        let state = self
            .store
            .as_ref()
            .map(|s| s.load_doc(&doc_id))
            .unwrap_or_default();
        // Pick up where you left off, or at the note chosen on the start screen.
        let pages = pdf.page_count();
        let left_off = self
            .recent
            .iter()
            .find(|r| r.doc_id == doc_id)
            .map_or(0, |r| r.last_page);
        let start = self
            .pending_page
            .take()
            .unwrap_or(left_off)
            .min(pages.saturating_sub(1));
        if let Some(store) = &self.store {
            match store.touch_recent(RecentDoc {
                doc_id: doc_id.clone(),
                title: title.clone(),
                path: path.to_path_buf(),
                opened_at: model::now_string(),
                last_page: start,
                page_count: pages,
            }) {
                Ok(list) => self.recent = list,
                Err(e) => self.status = Some((format!("{e:#}"), true)),
            }
        }
        let image_dir = self.store.as_ref().map(|s| s.image_dir(&doc_id));
        let outline = pdf.outline();
        let note = self
            .pending_note
            .take()
            .filter(|id| state.find(id).is_some());
        Ok(OpenDoc {
            image_dir,
            pdf,
            bytes,
            doc_id,
            title,
            state,
            dirty_since: None,
            textures: HashMap::new(),
            selection: None,
            popup_at: None,
            page_rects: Vec::new(),
            card_rects: Vec::new(),
            view: Rect::NOTHING,
            reading: None,
            references: None,
            cite: None,
            back: None,
            active: note.clone(),
            last_created: None,
            scroll_to_page: Some(start),
            scroll_to_spot: None,
            outline,
            find: Default::default(),
            figures: Default::default(),
            headings: Default::default(),
            thumbs: HashMap::new(),
            scroll_notes_to_active: note.is_some(),
            current_page: start,
            view_center: None,
            undo: Vec::new(),
            redo: Vec::new(),
            editing: None,
            focus_editor: false,
            stroke: None,
            moving: None,
            resizing: None,
            placing: None,
            erased: false,
            snip: None,
            last_text: None,
            pictures: HashMap::new(),
            touch: Touch::Idle,
            flick: Vec2::ZERO,
            grab: None,
            last_view: None,
        })
    }

    fn pick_and_open(&mut self) {
        if let Some(path) = files::pick_pdf() {
            self.open_path(&path);
        }
    }

    fn save_now(&mut self) {
        let (Some(doc), Some(store)) = (self.doc.as_mut(), self.store.as_ref()) else {
            return;
        };
        if doc.dirty_since.is_none() {
            return;
        }
        match store.save_doc(&doc.doc_id, &doc.state) {
            Ok(()) => {
                doc.dirty_since = None;
                self.status = Some(("All changes saved".into(), false));
                self.sync_soon();
            }
            Err(e) => self.status = Some((format!("Save failed: {e:#}"), true)),
        }
    }

    fn export_markdown(&mut self) {
        let Some(doc) = &self.doc else { return };
        let md = model::export_markdown(&doc.title, &doc.state);
        let ask = SaveAs {
            title: "Export notes as Markdown",
            file_name: format!("{} notes.md", sanitize_file_name(&doc.title)),
            kind: ("Markdown", "md"),
        };
        let saved = files::save(ask, |path| {
            std::fs::write(path, md)?;
            // Pictures go in an "images" folder next to the file.
            let names: Vec<&String> = doc
                .state
                .excerpts
                .iter()
                .flat_map(|e| {
                    e.images
                        .iter()
                        .chain(e.diagram.as_ref().and_then(|d| d.preview.as_ref()))
                })
                .collect();
            if let (false, Some(src), Some(dir)) =
                (names.is_empty(), doc.image_dir.as_ref(), path.parent())
            {
                let out = dir.join("images");
                std::fs::create_dir_all(&out)?;
                for n in names {
                    std::fs::copy(src.join(n), out.join(n))?;
                }
            }
            Ok(())
        });
        if let Some(result) = saved {
            self.status = Some(match result {
                Ok(at) => (format!("Exported to {at}"), false),
                Err(e) => (format!("Export failed: {e}"), true),
            });
        }
    }

    /// Writes a copy of the PDF with every highlight, line, text box and
    /// sticky note built in.
    fn save_pdf_with_marks(&mut self) {
        let Some(doc) = &mut self.doc else { return };
        doc.finish_editing();
        let ask = SaveAs {
            title: "Save PDF with your marks",
            file_name: format!("{} (marked).pdf", sanitize_file_name(&doc.title)),
            kind: ("PDF", "pdf"),
        };
        let saved = files::save(ask, |path| {
            let bytes = crate::export_pdf::with_marks(&doc.bytes, &doc.state)?;
            Ok(std::fs::write(path, bytes)?)
        });
        if let Some(result) = saved {
            self.status = Some(match result {
                Ok(at) => (format!("Saved PDF to {at}"), false),
                Err(e) => (format!("Saving the PDF failed: {e:#}"), true),
            });
        }
    }

    // ----- Notion -------------------------------------------------------------

    /// Link to this PDF's page in Notion, if it has one.
    fn notion_url(&self) -> Option<String> {
        let doc = self.doc.as_ref()?;
        let id = self.notion.config.pages.get(&doc.doc_id)?;
        Some(format!("https://www.notion.so/{}", id.replace('-', "")))
    }

    fn save_notion_config(&mut self) {
        if let Some(store) = &self.store
            && let Err(e) = self.notion.config.save(store.root())
        {
            self.status = Some((format!("Couldn't save Notion settings: {e}"), true));
        }
    }

    fn open_notion_setup(&mut self, then_send: bool) {
        let error = self.notion.config.unlock().err();
        let c = &self.notion.config;
        self.notion.setup = Some(NotionSetup {
            token: c.token.clone(),
            chosen: c.parent.clone(),
            pages: c.parent.clone().into_iter().collect(),
            then_send,
            error: error.map(|e| format!("{e:#}")),
            ..Default::default()
        });
    }

    /// Sends this PDF's notes to Notion (first asking how, if not set up).
    fn send_to_notion(&mut self, ctx: &egui::Context) {
        if self.notion.sending.is_some() {
            return;
        }
        let Some(doc) = &mut self.doc else {
            self.status = Some(("Open a PDF first".into(), true));
            return;
        };
        if !self.notion.config.ready() || self.notion.config.unlock().is_err() {
            self.open_notion_setup(true);
            return;
        }
        doc.finish_editing();
        let c = &self.notion.config;
        let Some(parent) = c.parent.clone() else {
            return;
        };
        let job = crate::notion::Job {
            token: c.token.clone(),
            parent: parent.id,
            old_page: c.pages.get(&doc.doc_id).cloned(),
            title: doc.title.clone(),
            state: doc.state.clone(),
            image_dir: doc.image_dir.clone().unwrap_or_default(),
            pdf: doc.bytes.clone(),
            sent_on: time::OffsetDateTime::now_utc()
                .format(time::macros::format_description!(
                    "[day] [month repr:short] [year]"
                ))
                .unwrap_or_default(),
        };
        let rx = crate::notion::start(job, ctx.clone());
        self.notion.sending = Some((rx, doc.doc_id.clone()));
        self.status = Some(("Sending to Notion…".into(), false));
    }

    /// Picks up news from a send under way.
    fn notion_progress(&mut self, ctx: &egui::Context) {
        use crate::notion::Progress;
        let Some((rx, doc_id)) = &self.notion.sending else {
            return;
        };
        let doc_id = doc_id.clone();
        let mut finished = None;
        while let Ok(p) = rx.try_recv() {
            match p {
                Progress::Step(s) => self.status = Some((s, false)),
                Progress::Done(r) => finished = Some(r),
            }
        }
        let Some(result) = finished else { return };
        self.notion.sending = None;
        match result {
            Ok((page, url)) => {
                self.notion.config.pages.insert(doc_id, page);
                self.save_notion_config();
                self.status = Some(("Sent to Notion".into(), false));
                ctx.open_url(egui::OpenUrl::new_tab(url));
            }
            Err(e) => {
                let e = format!("{e:#}");
                if e.starts_with(crate::notion::BAD_TOKEN) {
                    self.open_notion_setup(true);
                    if let Some(setup) = &mut self.notion.setup {
                        setup.token.clear();
                        setup.error = Some(e.clone());
                    }
                }
                self.status = Some((e, true));
            }
        }
    }

    /// The "Connect Notion" window: paste your own token once.
    fn notion_window(&mut self, ctx: &egui::Context) {
        let Some(setup) = &mut self.notion.setup else {
            return;
        };
        if let Some(rx) = &setup.looking
            && let Ok(r) = rx.try_recv()
        {
            setup.looking = None;
            match r {
                Ok(found) => {
                    setup.chosen = found.home;
                    setup.pages = found.pages;
                    setup.error = None;
                }
                Err(e) => setup.error = Some(format!("{e:#}")),
            }
        }
        let connected = self.notion.config.connected();
        let mut open = true;
        let (mut save, mut disconnect) = (false, false);
        egui::Window::new("Connect Notion")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(420.0)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(
                    "Notes go into your own Notion, with their formatting, \
                     pictures and marked pages. Set this up once.",
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.strong("1.");
                    ui.label("Make a token in Notion and copy it:");
                });
                ui.horizontal(|ui| {
                    ui.add_space(18.0);
                    if ui.button("Open Notion tokens ↗").clicked() {
                        ctx.open_url(egui::OpenUrl::new_tab(crate::notion::TOKENS_URL));
                    }
                    ui.weak("New token → Notion API → Create token");
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.strong("2.");
                    ui.label("Paste it here, then press Connect:");
                });
                ui.horizontal(|ui| {
                    ui.add_space(18.0);
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut setup.token)
                            .password(true)
                            .hint_text("ntn_…")
                            .desired_width(250.0),
                    );
                    if edit.changed() {
                        // Another token may be another person's Notion.
                        setup.chosen = None;
                        setup.pages.clear();
                        setup.looking = None;
                    }
                    let can = !setup.token.trim().is_empty() && setup.looking.is_none();
                    let label = if setup.looking.is_some() {
                        "Connecting…"
                    } else {
                        "Connect"
                    };
                    if ui.add_enabled(can, egui::Button::new(label)).clicked() {
                        let (tx, rx) = std::sync::mpsc::channel();
                        let (token, link) = (setup.token.clone(), setup.link.clone());
                        let ctx = ctx.clone();
                        std::thread::spawn(move || {
                            let _ = tx.send(crate::notion::Api::new(&token).connect(&link));
                            ctx.request_repaint();
                        });
                        setup.error = None;
                        setup.looking = Some(rx);
                    }
                });
                ui.add_space(6.0);
                if !setup.pages.is_empty() {
                    ui.horizontal(|ui| {
                        ui.strong("✓");
                        ui.label("Connected. Notes go into this page:");
                    });
                    ui.horizontal(|ui| {
                        ui.add_space(18.0);
                        let shown = setup
                            .chosen
                            .as_ref()
                            .map_or("Pick a page".to_string(), |t| truncate(&t.title, 40));
                        egui::ComboBox::from_id_salt("notion-page")
                            .width(330.0)
                            .selected_text(shown)
                            .show_ui(ui, |ui| {
                                for t in &setup.pages {
                                    let on = setup.chosen.as_ref().is_some_and(|c| c.id == t.id);
                                    if ui.selectable_label(on, truncate(&t.title, 50)).clicked() {
                                        setup.chosen = Some(t.clone());
                                    }
                                }
                            });
                    });
                } else {
                    ui.horizontal(|ui| {
                        ui.add_space(18.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut setup.link)
                                .hint_text("Optional: link to the page to use")
                                .desired_width(330.0),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.add_space(18.0);
                        ui.weak("Without a link, it makes a private page, \"MarkitPDF notes\".");
                    });
                }
                if let Some(e) = &setup.error {
                    ui.add_space(4.0);
                    ui.colored_label(Color32::from_rgb(220, 70, 60), e);
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let ok = !setup.token.trim().is_empty() && setup.chosen.is_some();
                    let label = if setup.then_send {
                        "Save and send"
                    } else {
                        "Save"
                    };
                    if ui
                        .add_enabled(ok, egui::Button::new(egui::RichText::new(label).strong()))
                        .clicked()
                    {
                        save = true;
                    }
                    if connected && ui.button("Disconnect").clicked() {
                        disconnect = true;
                    }
                });
                ui.add_space(4.0);
                ui.weak("The token stays on this device. Everyone connects their own Notion.");
            });
        if save {
            let setup = self.notion.setup.take().unwrap_or_default();
            self.notion.config.set_token(setup.token.trim());
            self.notion.config.parent = setup.chosen;
            self.save_notion_config();
            if setup.then_send {
                self.send_to_notion(ctx);
            } else {
                self.status = Some(("Notion is set up".into(), false));
            }
        } else if disconnect {
            self.notion.setup = None;
            self.status = Some(match self.notion.config.disconnect() {
                Ok(()) => ("Notion is disconnected on this device".into(), false),
                Err(e) => (format!("The Notion token is still stored: {e:#}"), true),
            });
            self.save_notion_config();
        } else if !open {
            self.notion.setup = None;
        }
    }

    fn set_zoom(&mut self, z: f32) {
        self.zoom = z.clamp(MIN_ZOOM, MAX_ZOOM);
        if let Some(doc) = &mut self.doc {
            doc.popup_at = None;
        }
    }

    fn set_tool(&mut self, tool: Tool) {
        let was = self.settings.tool;
        if self.no_wheel() && is_text_tool(tool) {
            // Selecting text is all there is: the keys mark what is
            // selected, and nothing stays in hand.
            self.settings.tool = Tool::Cursor;
            if let Some(doc) = &mut self.doc {
                doc.finish_editing();
                if tool != Tool::Cursor && doc.selection.is_some() {
                    add_highlight(doc, self.settings.ink, text_style(tool), false);
                }
            }
            self.save_settings();
            return;
        }
        self.settings.tool = tool;
        if let Some(doc) = &mut self.doc {
            doc.finish_editing();
            // Text picked with the cursor, then a marking tool: mark it.
            if was == Tool::Cursor
                && tool != Tool::Cursor
                && is_text_tool(tool)
                && doc.selection.is_some()
            {
                add_highlight(
                    doc,
                    self.settings.ink,
                    text_style(tool),
                    self.settings.merge,
                );
            }
            if !is_text_tool(tool) {
                doc.selection = None;
                doc.popup_at = None;
            }
        }
        self.save_settings();
    }

    fn undo(&mut self) {
        if let Some(doc) = &mut self.doc
            && !doc.undo()
        {
            self.status = Some(("Nothing to undo".into(), false));
        }
    }

    fn redo(&mut self) {
        if let Some(doc) = &mut self.doc
            && !doc.redo()
        {
            self.status = Some(("Nothing to redo".into(), false));
        }
    }

    fn copy(&mut self, ctx: &egui::Context) {
        let Some(doc) = &mut self.doc else { return };
        if let Some(sel) = doc.selection {
            let (s, e) = sel.range();
            ctx.copy_text(selection::text_for_range(doc.pdf.chars(sel.page), s, e));
            doc.popup_at = None;
            self.status = Some(("Copied".into(), false));
        } else if let Some(t) = &doc.last_text {
            ctx.copy_text(t.clone());
            self.status = Some(("Copied".into(), false));
        }
    }

    /// The text selected on the page, or the last text marked.
    fn selected_text(&mut self) -> String {
        let Some(doc) = &mut self.doc else {
            return String::new();
        };
        if let Some(sel) = doc.selection {
            let (s, e) = sel.range();
            selection::text_for_range(doc.pdf.chars(sel.page), s, e)
        } else {
            doc.last_text.clone().unwrap_or_default()
        }
    }

    /// Searches Google in the search panel, opening it if need be.
    fn open_search(&mut self, ctx: &egui::Context, window: &eframe::EmbeddedViews, q: String) {
        if let Some(search) = &mut self.search {
            search.search(&q);
            return;
        }
        let data_dir = self
            .store
            .as_ref()
            .map(|s| s.webview_dir().join("search"))
            .unwrap_or_else(|| std::env::temp_dir().join("markitpdf-search"));
        match crate::web::Search::open(window, &data_dir, &q, ctx.clone()) {
            Ok(s) => self.search = Some(s),
            Err(e) => self.status = Some((format!("Google can't open here: {e:#}"), true)),
        }
    }

    /// The search panel: Google in a web view, with a box to search again.
    fn search_panel(&mut self, ui: &mut egui::Ui) {
        let Some(search) = &mut self.search else {
            return;
        };
        let dark = ui.visuals().dark_mode;
        let inset = glass::INSET;
        let mut close = false;
        let full = ui.max_rect().width();
        let panel = side_panel(ui, "search", (full * 0.32).max(380.0))
            .min_size(320.0)
            .frame(glass::panel_frame(
                dark,
                Margin {
                    left: 0,
                    right: inset,
                    top: inset,
                    bottom: inset,
                },
                Margin::symmetric(8, 6),
            ));
        show_panel(ui, panel, |ui| {
            ui.horizontal(|ui| {
                ui.label(glass::title("Google", 17.0));
                if ui.button("←").on_hover_text("Back").clicked() {
                    search.back();
                }
                let mut q = search.query.clone();
                let width = (ui.available_width() - 160.0).max(80.0);
                let r = ui.add(
                    TextEdit::singleline(&mut q)
                        .desired_width(width)
                        .hint_text("Search Google"),
                );
                if r.changed() {
                    search.query = q.clone();
                }
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    search.search(&q);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .button("Close")
                        .on_hover_text("Close the search")
                        .clicked()
                    {
                        close = true;
                    }
                    if ui
                        .button("Browser")
                        .on_hover_text("Open this page in your browser")
                        .clicked()
                    {
                        let _ = crate::web::open_in_browser(&search.url());
                    }
                });
            });
            ui.add_space(4.0);
            let rect = ui.available_rect_before_wrap();
            egui::EmbeddedView::new(crate::web::view_id())
                .above()
                .show_in(ui, rect);
            ui.allocate_rect(rect, Sense::hover());
        });
        if cfg!(target_os = "linux") {
            search.pump();
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
        if close && let Some(s) = self.search.take() {
            s.close();
        }
    }

    /// Puts copied text on the page as a text box, in the middle of the view.
    fn paste_text(&mut self, text: String) {
        let ink = self.settings.ink;
        let Some(doc) = &mut self.doc else { return };
        let text = text.trim_end().to_string();
        if text.is_empty() {
            self.status = Some(("Nothing to paste: copy some text first".into(), false));
            return;
        }
        doc.finish_editing();
        let (page, at) = doc.view_center.unwrap_or((doc.current_page, [72.0, 72.0]));
        let at = [at[0] - TEXT_WIDTH / 2.0, at[1]];
        doc.checkpoint();
        let id = doc.add_text_box(page, at, text, ink);
        doc.editing = Some(id);
        doc.focus_editor = true;
        self.status = Some((
            "Pasted as a text box. Use the Text tool to drag it.".into(),
            false,
        ));
    }

    fn paste_from_clipboard(&mut self) {
        if let Some(text) = files::clipboard_text() {
            self.paste_text(text);
            return;
        }
        match files::clipboard_picture() {
            Some(p) => self.paste_picture(p.rgba, p.width, p.height),
            None => {
                self.status = Some((
                    "Nothing to paste: copy some text or a picture first".into(),
                    false,
                ));
            }
        }
    }

    /// Puts a copied picture into the selected note.
    fn paste_picture(&mut self, rgba: Vec<u8>, w: usize, h: usize) {
        let Some(doc) = &self.doc else {
            return;
        };
        let Some(id) = doc.active.clone() else {
            self.status = Some((
                "To paste a picture, click a note first, then paste".into(),
                false,
            ));
            return;
        };
        let picture = Picture {
            rgba,
            width: w,
            height: h,
        };
        self.add_picture(&id, &picture);
    }

    fn start_screenshot(&mut self) {
        self.start_screenshot_for(None);
    }

    /// Screenshot for a note: the picture is added to note `target`, or
    /// (with `None`) becomes a new note marking that part of the page.
    fn start_screenshot_for(&mut self, target: Option<String>) {
        if let Some(doc) = &mut self.doc {
            doc.finish_editing();
            doc.selection = None;
            doc.popup_at = None;
            doc.snip = Some(Snip { drag: None, target });
            self.status = Some((
                phone::say(
                    "Screenshot: drag a box over the page (Esc to cancel)",
                    "Screenshot: drag a box over the page (Back to cancel)",
                )
                .into(),
                false,
            ));
        }
    }

    /// Crops the captured window to the box, copies it, and puts it in the
    /// notes: in the chosen note, or as a new note marking that box.
    fn finish_screenshot(&mut self, ctx: &egui::Context, image: &egui::ColorImage, snip: Snipped) {
        let rect = snip.rect;
        let [iw, ih] = image.resolution();
        let pixels = image.pixels();
        let ppp = iw as f32 / ctx.viewport_rect().width().max(1.0);
        let px = |v: f32, max: usize| ((v * ppp).round().max(0.0) as usize).min(max);
        let (x0, x1) = (px(rect.min.x, iw), px(rect.max.x, iw));
        let (y0, y1) = (px(rect.min.y, ih), px(rect.max.y, ih));
        if x1 <= x0 + 1 || y1 <= y0 + 1 {
            return;
        }
        let (w, h) = (x1 - x0, y1 - y0);
        let mut rgba = Vec::with_capacity(w * h * 4);
        for y in y0..y1 {
            for x in x0..x1 {
                let c = pixels[y * iw + x];
                rgba.extend_from_slice(&[c.r(), c.g(), c.b(), 255]);
            }
        }
        let picture = Picture {
            rgba,
            width: w,
            height: h,
        };
        let copied = files::copy_picture(&picture);
        let copied_note = if copied { " (and copied)" } else { "" };
        let (Some(doc), Some(store)) = (&mut self.doc, &self.store) else {
            return;
        };
        let name = match store.save_image(&doc.doc_id, &picture.rgba, w as u32, h as u32) {
            Ok(n) => n,
            Err(e) => {
                self.status = Some((format!("{e:#}"), true));
                return;
            }
        };
        let before = doc.state.clone();
        let now = model::now_string();
        let added = if let Some(id) = snip.target.filter(|id| doc.state.find(id).is_some()) {
            if let Some(ex) = doc.state.find_mut(&id) {
                ex.images.push(name);
                ex.updated_at = now;
            }
            Some((id, format!("Screenshot added to the note{copied_note}")))
        } else if let Some((page, area)) = snip.area {
            let id = doc
                .state
                .add_area(page, area, self.settings.ink, name, &now);
            doc.last_created = Some(id.clone());
            Some((id, format!("Screenshot added to your notes{copied_note}")))
        } else {
            None
        };
        match added {
            Some((id, msg)) => {
                push_undo(&mut doc.undo, &mut doc.redo, before);
                doc.active = Some(id);
                doc.scroll_notes_to_active = true;
                doc.mark_dirty();
                self.settings.notes_visible = true;
                self.status = Some((msg, false));
            }
            None => {
                self.status = Some(if copied {
                    ("Screenshot copied".into(), false)
                } else {
                    ("Screenshot could not be copied".into(), true)
                });
            }
        }
    }

    /// Saves a note picture somewhere the person picks.
    fn save_picture_as(&mut self, name: &str) {
        let Some(src) = self
            .doc
            .as_ref()
            .and_then(|d| d.image_dir.as_ref())
            .map(|d| d.join(name))
        else {
            return;
        };
        let title = self
            .doc
            .as_ref()
            .map(|d| d.title.clone())
            .unwrap_or_default();
        let ask = SaveAs {
            title: "Save picture",
            file_name: format!("{} screenshot.png", sanitize_file_name(&title)),
            kind: ("PNG image", "png"),
        };
        let saved = files::save(ask, |path| {
            std::fs::copy(&src, path)?;
            Ok(())
        });
        if let Some(result) = saved {
            self.status = Some(match result {
                Ok(at) => (format!("Saved {at}"), false),
                Err(e) => (format!("Picture not saved: {e}"), true),
            });
        }
    }

    // ----- diagrams --------------------------------------------------------

    /// Opens draw.io in the diagram panel for note `id`. If another note's
    /// diagram is open, that one is saved and closed first.
    fn open_diagram(&mut self, ctx: &egui::Context, window: &eframe::EmbeddedViews, id: String) {
        if let Some(ed) = &mut self.diagram {
            if ed.note_id != id {
                self.diagram_next = Some(id);
                ed.start_closing();
            }
            return;
        }
        let Some(doc) = &self.doc else { return };
        let Some(ex) = doc.state.find(&id) else {
            return;
        };
        let xml = ex
            .diagram
            .as_ref()
            .map(|d| d.xml.clone())
            .unwrap_or_default();
        let data_dir = self
            .store
            .as_ref()
            .map(|s| s.webview_dir())
            .unwrap_or_else(|| std::env::temp_dir().join("markitpdf-webview"));
        let dark = ctx.global_style().visuals.dark_mode;
        match diagram::Editor::open(window, &data_dir, &doc.doc_id, &id, &xml, dark, ctx.clone()) {
            Ok(ed) => {
                self.diagram = Some(ed);
                self.diagram_changed = false;
                self.status = Some((
                    "Diagram: it saves as you draw. Done puts its picture in the note.".into(),
                    false,
                ));
            }
            Err(e) => self.status = Some((format!("The diagram editor can't open: {e:#}"), true)),
        }
    }

    /// Closes the diagram panel straight away (its drawing is already
    /// saved; the note keeps its last picture).
    fn close_diagram_now(&mut self) {
        if let Some(ed) = self.diagram.take() {
            ed.release_focus();
        }
        self.diagram_next = None;
    }

    /// Handles what draw.io sent. Returns a note whose diagram should open
    /// next.
    fn diagram_tick(&mut self, ctx: &egui::Context) -> Option<String> {
        // The note (or its PDF) went away: nothing left to save into.
        let gone = self.diagram.as_ref().is_some_and(|ed| {
            !self
                .doc
                .as_ref()
                .is_some_and(|d| d.doc_id == ed.doc_id && d.state.find(&ed.note_id).is_some())
        });
        if gone {
            self.close_diagram_now();
            return None;
        }
        let ed = self.diagram.as_mut()?;
        let events = ed.poll();
        let (doc_id, note_id) = (ed.doc_id.clone(), ed.note_id.clone());
        let mut close = false;
        for ev in events {
            match ev {
                FromDrawio::Changed { xml, exit } => {
                    self.set_diagram_xml(&doc_id, &note_id, xml);
                    if exit && let Some(ed) = &mut self.diagram {
                        ed.start_closing();
                    }
                }
                FromDrawio::Exported { png, xml } => {
                    self.set_diagram_picture(&doc_id, &note_id, png, xml);
                    close |= self
                        .diagram
                        .as_ref()
                        .is_some_and(|e| matches!(e.stage, diagram::Stage::Closing(_)));
                }
                FromDrawio::Exit => {
                    if let Some(ed) = &mut self.diagram {
                        ed.start_closing();
                    }
                }
                FromDrawio::Init | FromDrawio::Other => {}
            }
        }
        if let Some(diagram::Stage::Closing(since)) = self.diagram.as_ref().map(|e| e.stage) {
            // Don't wait for ever for the picture.
            if since.elapsed() > Duration::from_secs(5) {
                close = true;
            } else {
                ctx.request_repaint_after(Duration::from_millis(50));
            }
        }
        if cfg!(target_os = "linux") && self.diagram.is_some() {
            // WebKitGTK runs its events when the app does.
            ctx.request_repaint_after(Duration::from_millis(16));
        }
        if close {
            if let Some(ed) = self.diagram.take() {
                ed.release_focus();
            }
            self.status = Some(("Diagram saved in the note".into(), false));
            return self.diagram_next.take();
        }
        None
    }

    /// The open note's diagram as draw.io last saved it.
    fn set_diagram_xml(&mut self, doc_id: &str, note_id: &str, xml: String) {
        let Some(doc) = self.doc.as_mut().filter(|d| d.doc_id == doc_id) else {
            return;
        };
        if doc.state.find(note_id).is_none() || xml.is_empty() {
            return;
        }
        if doc
            .state
            .find(note_id)
            .and_then(|e| e.diagram.as_ref())
            .is_some_and(|d| d.xml == xml)
        {
            return;
        }
        if !self.diagram_changed {
            // One undo step for each time the diagram is open.
            doc.checkpoint();
            self.diagram_changed = true;
        }
        if let Some(ex) = doc.state.find_mut(note_id) {
            ex.diagram.get_or_insert_default().xml = xml;
            ex.updated_at = model::now_string();
        }
        doc.mark_dirty();
    }

    /// The picture of the open note's diagram. An empty diagram is taken out
    /// of the note.
    fn set_diagram_picture(
        &mut self,
        doc_id: &str,
        note_id: &str,
        png: Option<Vec<u8>>,
        xml: String,
    ) {
        if !xml.is_empty() {
            self.set_diagram_xml(doc_id, note_id, xml);
        }
        let saved = match (&png, &self.store) {
            (Some(png), Some(store)) => match store.save_png(doc_id, png) {
                Ok(name) => Some(name),
                Err(e) => {
                    self.status = Some((format!("Diagram picture not saved: {e:#}"), true));
                    return;
                }
            },
            _ => None,
        };
        let Some(doc) = self.doc.as_mut().filter(|d| d.doc_id == doc_id) else {
            return;
        };
        if doc.state.find(note_id).is_none() {
            return;
        }
        match saved {
            Some(name) => {
                if let Some(ex) = doc.state.find_mut(note_id) {
                    ex.diagram.get_or_insert_default().preview = Some(name);
                }
            }
            // Nothing drawn: no diagram.
            None if png.is_none() => {
                if doc.state.find(note_id).is_some_and(|e| e.diagram.is_none()) {
                    return;
                }
                if !self.diagram_changed {
                    doc.checkpoint();
                    self.diagram_changed = true;
                }
                if let Some(ex) = doc.state.find_mut(note_id) {
                    ex.diagram = None;
                }
            }
            None => return,
        }
        if let Some(ex) = doc.state.find_mut(note_id) {
            ex.updated_at = model::now_string();
        }
        doc.mark_dirty();
    }

    /// Takes the diagram out of a note (with Undo).
    fn remove_diagram(&mut self, id: &str) {
        if self.diagram.as_ref().is_some_and(|e| e.note_id == id) {
            self.close_diagram_now();
        }
        let Some(doc) = &mut self.doc else { return };
        if doc.state.find(id).is_some_and(|e| e.diagram.is_some()) {
            doc.checkpoint();
            if let Some(ex) = doc.state.find_mut(id) {
                ex.diagram = None;
                ex.updated_at = model::now_string();
            }
            doc.mark_dirty();
        }
    }

    /// The diagram panel, left of the notes: draw.io in a web view under a
    /// small title bar.
    fn diagram_panel(&mut self, ui: &mut egui::Ui) {
        let Some(ed) = &self.diagram else { return };
        let closing = matches!(ed.stage, diagram::Stage::Closing(_));
        let note = self
            .doc
            .as_ref()
            .and_then(|d| d.state.find(&ed.note_id))
            .map(|e| e.page_summary())
            .unwrap_or_default();
        let dark = ui.visuals().dark_mode;
        let inset = glass::INSET;
        let mut done = false;
        let full = ui.max_rect().width();
        let panel = side_panel(ui, "diagram", (full * 0.45).max(420.0))
            .min_size(360.0)
            .frame(glass::panel_frame(
                dark,
                Margin {
                    left: 0,
                    right: inset,
                    top: inset,
                    bottom: inset,
                },
                Margin::symmetric(8, 6),
            ));
        show_panel(ui, panel, |ui| {
            ui.horizontal(|ui| {
                ui.label(glass::title("Diagram", 17.0));
                ui.weak(format!("for the note on {}", note.to_lowercase()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let label = if closing { "Saving…" } else { "Done" };
                    if ui
                        .add_enabled(!closing, egui::Button::new(label))
                        .on_hover_text("Save the diagram's picture in the note and close")
                        .clicked()
                    {
                        done = true;
                    }
                });
            });
            ui.add_space(4.0);
            let rect = ui.available_rect_before_wrap();
            egui::EmbeddedView::new(diagram::view_id())
                .above()
                .show_in(ui, rect);
            ui.allocate_rect(rect, Sense::hover());
        });
        if done && let Some(ed) = &mut self.diagram {
            ed.start_closing();
        }
    }

    // ----- phones ------------------------------------------------------------

    #[cfg(target_os = "android")]
    fn android_event(&mut self, event: crate::android::Event) {
        use crate::android::Event;
        match event {
            Event::Open(path) => match crate::android::keep_pdf(&path, &self.recent) {
                Ok(path) => self.pending_open = Some(path),
                Err(e) => self.status = Some((format!("Could not open that PDF: {e}"), true)),
            },
            Event::Background(path) => {
                self.use_background(&path);
                self.save_settings();
            }
            Event::NotePicture(path) => {
                if let Some(id) = self.doc.as_ref().and_then(|d| d.active.clone()) {
                    match crate::clip::picture_file(&path) {
                        Ok(p) => self.add_picture(&id, &p),
                        Err(e) => self.status = Some((format!("{e:#}"), true)),
                    }
                }
            }
            Event::Saved(name) => self.status = Some((format!("Saved {name}"), false)),
            Event::Failed(why) => self.status = Some((why, true)),
            Event::Back => {
                if !self.go_back() {
                    crate::android::command("leave", &[]);
                }
            }
            Event::Pause => self.save_now(),
        }
    }

    /// The Back button: closes whatever is open on top, then the PDF.
    /// False when there is nothing left to close.
    #[cfg(target_os = "android")]
    fn go_back(&mut self) -> bool {
        if self.notion.setup.take().is_some()
            || std::mem::take(&mut self.tray.open)
            || self.menu_at.take().is_some()
            || std::mem::take(&mut self.wheel.palette_open)
            || std::mem::take(&mut self.wheel.stickers_open)
        {
            return true;
        }
        if let Some(s) = self.search.take() {
            s.close();
            return true;
        }
        if let Some(ed) = &mut self.diagram {
            ed.start_closing();
            return true;
        }
        let Some(doc) = &mut self.doc else {
            return false;
        };
        if doc.editing.is_some() || doc.snip.is_some() || doc.placing.is_some() {
            doc.finish_editing();
            doc.snip = None;
            doc.placing = None;
            self.status = None;
            return true;
        }
        // Back to the start screen.
        self.save_now();
        self.doc = None;
        self.home = None;
        self.status = None;
        true
    }

    /// Where a finger has just been held still for a moment, on a phone.
    fn long_press(&mut self, ctx: &egui::Context) -> Option<Pos2> {
        if !phone::is_phone() || !matches!(self.doc.as_ref()?.touch, Touch::Idle | Touch::Scroll) {
            return None;
        }
        // Not on the wheel itself: that is pressed, or about to be dragged.
        let wheel = self.wheel.center.unwrap_or(Pos2::ZERO);
        let wheel_r = wheel::reach(self.wheel.open, false);
        let long_enough = ctx.options(|o| o.input_options.max_click_duration);
        let (began, at) = ctx.input(|i| {
            let p = &i.pointer;
            let (began, from, at) = (p.press_start_time()?, p.press_origin()?, p.latest_pos()?);
            let long = p.primary_down()
                && i.time - began > long_enough
                && i.multi_touch().is_none()
                && from.distance(at) < 8.0
                && at.distance(wheel) > wheel_r;
            long.then_some((began, at))
        })?;
        if self.held == Some(began) {
            return None;
        }
        self.held = Some(began);
        crate::haptics::tick();
        Some(at)
    }

    // ----- frame -----------------------------------------------------------

    fn handle_input(&mut self, ctx: &egui::Context) {
        let dropped: Option<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")))
        });
        if let Some(p) = dropped {
            self.pending_open = Some(p);
        }
        // Picture files go in the chosen note, and so does a copied picture
        // while typing in it (text pastes by itself).
        let (pictures, pasted) = ctx.input(|i| {
            let files: Vec<PathBuf> = i
                .raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|p| crate::clip::is_picture(p))
                .collect();
            let pasted = i.events.iter().find_map(|e| match e {
                egui::Event::PasteImage(img) => Some(img.clone()),
                _ => None,
            });
            (files, pasted)
        });
        if !pictures.is_empty() && self.doc.is_some() {
            match self.doc.as_ref().and_then(|d| d.active.clone()) {
                Some(id) => self.add_picture_files(ctx, &id, pictures),
                None => {
                    self.status = Some(("Click a note first, then drop the picture".into(), false));
                }
            }
        }

        let typing = ctx.text_edit_focused();
        let (open, zoom_in, zoom_out, zoom_reset, pinch) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::COMMAND, Key::O),
                i.consume_key(egui::Modifiers::COMMAND, Key::Plus)
                    || i.consume_key(egui::Modifiers::COMMAND, Key::Equals),
                i.consume_key(egui::Modifiers::COMMAND, Key::Minus),
                i.consume_key(egui::Modifiers::COMMAND, Key::Num0),
                i.zoom_delta(),
            )
        });
        if open {
            self.pick_and_open();
        }
        if zoom_in {
            self.set_zoom(self.zoom * 1.2);
        }
        if zoom_out {
            self.set_zoom(self.zoom / 1.2);
        }
        if zoom_reset {
            self.set_zoom(1.0);
        }
        // On a phone the pages handle the pinch, to zoom at the fingers.
        if (pinch - 1.0).abs() > f32::EPSILON && !phone::is_phone() {
            self.set_zoom(self.zoom * pinch);
        }
        if self.doc.is_some() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::F))
        {
            self.side.start_search();
            self.settings.notes_visible = true;
        }
        if let Some(img) = pasted
            && self.doc.is_some()
            && !self.covered()
        {
            let [w, h] = img.resolution();
            let rgba: Vec<u8> = img
                .pixels()
                .iter()
                .flat_map(|c| c.to_srgba_unmultiplied())
                .collect();
            self.paste_picture(rgba, w, h);
        }
        if typing || self.doc.is_none() || self.covered() {
            return;
        }

        // Undo, redo, paste, and one key per tool (when not typing).
        let (undo, redo, paste, tool) = ctx.input_mut(|i| {
            let redo = i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::Z)
                || i.consume_key(egui::Modifiers::COMMAND, Key::Y);
            let undo = i.consume_key(egui::Modifiers::COMMAND, Key::Z);
            let paste = i.events.iter().find_map(|e| match e {
                egui::Event::Paste(t) => Some(t.clone()),
                _ => None,
            });
            let tool = Tool::ALL
                .into_iter()
                .find(|t| i.modifiers.is_none() && i.key_pressed(t.key()));
            (undo, redo, paste, tool)
        });
        if undo {
            self.undo();
        }
        if redo {
            self.redo();
        }
        if let Some(t) = paste {
            self.paste_text(t);
        }
        if let Some(t) = tool {
            self.set_tool(t);
        }
    }

    fn save_settings(&mut self) {
        self.settings.wheel_center = self.wheel.center.map(|c| [c.x, c.y]);
        self.settings.wheel_open = self.wheel.open;
        if let Some(store) = &self.store
            && let Err(e) = store.save_settings(&self.settings)
        {
            self.status = Some((format!("Settings not saved: {e:#}"), true));
        }
    }

    /// The round, movable tool wheel (there is no toolbar along the top).
    fn tool_wheel(&mut self, ui: &mut egui::Ui) {
        let view = WheelView {
            has_doc: self.doc.is_some(),
            zoom: self.zoom,
            ink: self.settings.ink,
            tool: self.settings.tool,
            can_copy: self
                .doc
                .as_ref()
                .is_some_and(|d| d.selection.is_some() || d.last_text.is_some()),
            can_undo: self.doc.as_ref().is_some_and(|d| !d.undo.is_empty()),
            can_redo: self.doc.as_ref().is_some_and(|d| !d.redo.is_empty()),
            merge: self.settings.merge,
            fav_stamps: self.settings.fav_stamps.clone(),
            fav_stickers: self.settings.fav_stickers.clone(),
            style: self.settings.wheel_style,
        };
        // On a phone it also keeps out of the way of the keyboard.
        let hidden =
            !matches!(self.shot, Shot::Idle) || (phone::is_phone() && ui.ctx().text_edit_focused());
        // Folded, the wheel rests by the right edge of the page, or where it was
        // last put. Opening moves it, as it takes the whole width.
        let folded = phone::is_phone() && !self.wheel.open;
        if folded && self.wheel_rest.is_none() {
            let r = ui.max_rect();
            self.wheel_rest = Some(Pos2::new(r.right(), r.top() + r.height() * 0.42));
        }
        if folded {
            self.wheel.center = self.wheel_rest;
        }
        let out = wheel::show(ui, &mut self.wheel, &view, hidden);
        if folded && !self.wheel.open && ui.ctx().dragged_id().is_some() {
            self.wheel_rest = self.wheel.center;
        }
        let mut save = out.changed && ui.ctx().dragged_id().is_none();
        // On a phone the open wheel covers the page, so it folds once
        // something is chosen that is then used on the page.
        if phone::is_phone()
            && match out.action {
                Some(Action::Tool(_) | Action::Ink(_) | Action::Sticker { .. }) => true,
                Some(Action::StickerLibrary) => true,
                Some(Action::Button(b)) => !matches!(
                    b,
                    Button::Undo | Button::Redo | Button::Menu | Button::Merge | Button::Stickers
                ),
                _ => false,
            }
        {
            self.wheel.open = false;
            self.wheel.stickers_open = false;
            save = true;
        }
        match out.action {
            None => {}
            Some(Action::ZoomIn) => self.set_zoom(self.zoom * 1.2),
            Some(Action::ZoomOut) => self.set_zoom(self.zoom / 1.2),
            Some(Action::ZoomReset) if phone::is_phone() => self.fitted = None,
            Some(Action::ZoomReset) => self.set_zoom(1.0),
            Some(Action::Tool(t)) => self.set_tool(t),
            Some(Action::Ink(ink)) => {
                self.settings.ink = ink;
                save = true;
                let (tool, merge) = (self.settings.tool, self.settings.merge);
                if let Some(doc) = &mut self.doc {
                    // With text selected, picking a colour marks it.
                    if doc.selection.is_some() {
                        add_highlight(doc, ink, text_style(tool), merge);
                    }
                    // Recolour the text box or sticky note being typed in.
                    if let Some(id) = doc.editing.clone()
                        && let Some(m) = doc.state.find_mark_mut(&id)
                    {
                        m.colour = match m.kind {
                            MarkKind::Sticky { .. } => ink.fill_rgb(),
                            _ => ink.accent_rgb(),
                        };
                        doc.mark_dirty();
                    }
                }
            }
            Some(Action::Sticker { stamp, index }) => {
                let list = if stamp {
                    &self.settings.fav_stamps
                } else {
                    &self.settings.fav_stickers
                };
                if let Some(art) = list.get(index).cloned() {
                    self.start_placing(art);
                }
            }
            Some(Action::StickerLibrary) => self.tray.open = !self.tray.open,
            // The wheel opens its sticker rings itself.
            Some(Action::Button(Button::Stickers)) => {}
            Some(Action::Button(Button::Menu)) => {
                self.menu_at = if self.menu_at.is_some() {
                    None
                } else {
                    Some(out.menu_anchor)
                };
            }
            Some(Action::Button(b)) => self.press_button(ui.ctx(), b),
        }
        if save {
            self.save_settings();
        }
        if !hidden {
            self.wheel_menu(ui.ctx(), out.center);
        }
    }

    /// The buttons that do something at once, on the wheel or the bar.
    fn press_button(&mut self, ctx: &egui::Context, b: Button) {
        match b {
            Button::Undo => self.undo(),
            Button::Redo => self.redo(),
            Button::Copy => self.copy(ctx),
            Button::Paste => self.paste_from_clipboard(),
            Button::Google => {
                self.search_request = Some(crate::web::query(&self.selected_text()));
            }
            Button::Claude => {
                let q = crate::web::query(&self.selected_text());
                self.status = Some(match crate::web::ask_claude(&q) {
                    Ok(at) if q.is_empty() => (format!("Opened Claude in {at}"), false),
                    Ok(at) => (format!("Asking Claude in {at}"), false),
                    Err(e) => (format!("Couldn't open Claude: {e:#}"), true),
                });
            }
            Button::Screenshot => self.start_screenshot(),
            Button::Merge => {
                self.settings.merge = !self.settings.merge;
                self.save_settings();
                self.status = Some((
                    if self.settings.merge {
                        "Merge highlights is on: new marks join the selected note".into()
                    } else {
                        "Merge highlights is off".into()
                    },
                    false,
                ));
            }
            Button::Stickers | Button::Menu => {}
        }
    }

    /// The menu from the wheel's ☰ button: files, export and options.
    fn wheel_menu(&mut self, ctx: &egui::Context, wheel_center: Pos2) {
        let Some(anchor) = self.menu_at else {
            return;
        };
        // Beside the wheel's buttons, on the same side as them.
        let screen = ctx.content_rect();
        let out = wheel::BUTTON_R + 8.0;
        let (pivot, pos) = if anchor.x >= wheel_center.x {
            (Align2::LEFT_CENTER, Pos2::new(anchor.x + out, anchor.y))
        } else {
            (Align2::RIGHT_CENTER, Pos2::new(anchor.x - out, anchor.y))
        };
        let no_wheel = self.no_wheel();
        let (pivot, pos) = if no_wheel {
            (Align2::CENTER_CENTER, anchor)
        } else {
            (pivot, pos)
        };
        // On a phone, in the middle: there is no room beside the wheel.
        let phone = phone::is_phone();
        let (pivot, pos) = if phone {
            (Align2::CENTER_CENTER, screen.center())
        } else {
            (pivot, pos)
        };
        let current = self.doc.as_ref().map(|d| d.doc_id.clone());
        let has_doc = self.doc.is_some();
        let mut close = false;
        let (mut do_open, mut do_save, mut do_export) = (false, false, false);
        let (mut do_notion, mut do_notion_setup) = (false, false);
        let (mut do_read, mut do_cards) = (false, false);
        let (mut do_arrange, mut do_split) = (false, false);
        let mut settings_changed = false;
        let area = egui::Area::new(Id::unique("wheel-menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .pivot(pivot)
            .constrain(true)
            .show(ctx, |ui| {
                let mut rows = |ui: &mut egui::Ui| {
                    ui.set_min_width(240.0);
                    if ui.button("Open PDF…").clicked() {
                        do_open = true;
                    }
                    ui.add_enabled_ui(has_doc, |ui| {
                        if ui
                            .button("Save PDF with your marks…")
                            .on_hover_text(
                                "A copy that shows your highlights, lines, text boxes and \
                                 sticky notes in any PDF app",
                            )
                            .clicked()
                        {
                            do_save = true;
                        }
                        if ui.button("Export notes as Markdown…").clicked() {
                            do_export = true;
                        }
                        if ui
                            .button("Send notes to Notion")
                            .on_hover_text(
                                "Make a Notion page with every highlight, note, picture \
                                 and marked page, formatted",
                            )
                            .clicked()
                        {
                            do_notion = true;
                        }
                    });
                    ui.add_enabled_ui(has_doc, |ui| {
                        options_row(ui, |ui| {
                            if crate::speech::AVAILABLE && ui.button("Read aloud").clicked() {
                                do_read = true;
                            }
                            if ui.button("Flashcards").clicked() {
                                do_cards = true;
                            }
                            if ui.button("Arrange pages…").clicked() {
                                do_arrange = true;
                            }
                            let text = "Two PDFs side by side";
                            if !phone::is_phone()
                                && ui.selectable_label(self.pane.is_some(), text).clicked()
                            {
                                do_split = true;
                            }
                        });
                    });
                    if ui.button("Notion settings…").clicked() {
                        do_notion_setup = true;
                    }
                    if !phone::is_phone() && ui.button("Sync notes…").clicked() {
                        self.sync.open = true;
                        close = true;
                    }
                    ui.separator();
                    ui.weak("Recent PDFs");
                    if self.recent.is_empty() {
                        ui.weak("None yet");
                    }
                    for r in self.recent.clone() {
                        let is_current = current.as_deref() == Some(r.doc_id.as_str());
                        let resp = ui
                            .add(egui::Button::selectable(is_current, truncate(&r.title, 60)))
                            .on_hover_text(r.path.display().to_string());
                        if resp.clicked() {
                            if !is_current {
                                self.pending_open = Some(r.path.clone());
                            }
                            close = true;
                        }
                    }
                    ui.separator();
                    settings_changed |= ui
                        .checkbox(&mut self.settings.merge, "Merge highlights")
                        .on_hover_text(
                            "On: new marks of the same colour and style are added to the \
                             selected (or newest) note instead of starting a new one.",
                        )
                        .changed();
                    settings_changed |= ui
                        .checkbox(&mut self.settings.notes_visible, "Show notes panel")
                        .changed();
                    settings_changed |= ui
                        .checkbox(&mut self.settings.dark_pages, "Dark pages")
                        .on_hover_text("Pages turn dark with light text")
                        .changed();
                    options_row(ui, |ui| {
                        ui.label("Theme");
                        for t in glass::ThemeName::ALL {
                            if ui
                                .selectable_value(&mut self.settings.theme, t, t.label())
                                .changed()
                            {
                                glass::install(ui.ctx(), t);
                                settings_changed = true;
                            }
                        }
                    });
                    if glass::tinted(self.settings.theme, ui.visuals().dark_mode) {
                        options_row(ui, |ui| {
                            ui.label("Glass colours");
                            settings_changed |= tint_choices(ui, &mut self.settings.tint);
                        });
                    }
                    options_row(ui, |ui| {
                        ui.label("Wheel style");
                        for l in store::WheelStyle::ALL {
                            if ui
                                .selectable_value(&mut self.settings.wheel_style, l, l.label())
                                .on_hover_text(match l {
                                    store::WheelStyle::None => {
                                        "Select text and the tools open above it. Right-click \
                                         for the tools that need no text."
                                    }
                                    _ => "How the folded wheel looks",
                                })
                                .changed()
                            {
                                if l == store::WheelStyle::None {
                                    if is_text_tool(self.settings.tool) {
                                        self.settings.tool = Tool::Cursor;
                                    }
                                    self.status = Some((
                                        "Select some text, or right-click the page".into(),
                                        false,
                                    ));
                                } else {
                                    if self.settings.tool == Tool::Cursor {
                                        self.settings.tool = Tool::Highlight;
                                    }
                                    if let Some(doc) = &mut self.doc {
                                        doc.popup_at = None;
                                    }
                                }
                                settings_changed = true;
                            }
                        }
                    });
                    if self.settings.wheel_style == store::WheelStyle::None {
                        options_row(ui, |ui| {
                            ui.label("Bar on selected text");
                            for b in store::BarStyle::ALL {
                                settings_changed |= ui
                                    .selectable_value(&mut self.settings.bar, b, b.label())
                                    .changed();
                            }
                        });
                    }
                    options_row(ui, |ui| {
                        ui.label("Start screen");
                        for l in store::StartScreen::ALL {
                            if ui
                                .selectable_value(&mut self.settings.start_screen, l, l.label())
                                .changed()
                            {
                                if let Some(h) = &mut self.home {
                                    h.ink = Default::default();
                                }
                                settings_changed = true;
                            }
                        }
                    });
                    options_row(ui, |ui| {
                        ui.label("Background");
                        if ui
                            .button("Picture…")
                            .on_hover_text("Use your own picture behind everything")
                            .clicked()
                        {
                            self.pick_background();
                            settings_changed = true;
                        }
                        if self.settings.background.is_some() && ui.button("Theme's own").clicked()
                        {
                            self.settings.background = None;
                            self.background = None;
                            settings_changed = true;
                        }
                    });
                    options_row(ui, |ui| {
                        ui.label("Mode");
                        for a in store::Appearance::ALL {
                            if ui
                                .selectable_value(&mut self.settings.appearance, a, a.label())
                                .changed()
                            {
                                ui.ctx().set_theme(a.theme());
                                settings_changed = true;
                            }
                        }
                    });
                };
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_max_width((screen.width() - 40.0).min(430.0));
                    ScrollArea::vertical()
                        .max_height(screen.height() - 40.0)
                        .min_scrolled_height(screen.height() - 40.0)
                        .show(ui, |ui| rows(ui));
                });
            });
        if settings_changed {
            self.save_settings();
        }
        if do_open || do_save || do_export || do_notion || do_notion_setup {
            close = true;
        }
        if do_read || do_cards || do_arrange || do_split {
            close = true;
        }
        // A press on the wheel is left to the wheel (its menu button toggles
        // the menu); a press anywhere else closes it.
        let on_wheel =
            |p: Pos2| !phone && !no_wheel && p.distance(wheel_center) <= wheel::reach(true, false);
        let clicked_outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !area.response.rect.contains(p) && !on_wheel(p))
        });
        let esc = ctx.input(|i| i.key_pressed(Key::Escape));
        if close || esc || clicked_outside {
            self.menu_at = None;
        }
        if do_split {
            self.toggle_split();
        }
        if do_arrange {
            self.start_arranging();
        }
        if do_read {
            self.toggle_reading();
        }
        if do_cards {
            self.start_study();
        }
        if do_open {
            self.pick_and_open();
        }
        if do_save {
            self.save_pdf_with_marks();
        }
        if do_export {
            self.export_markdown();
        }
        if do_notion {
            self.send_to_notion(ctx);
        }
        if do_notion_setup {
            self.open_notion_setup(false);
        }
    }

    fn footer(&mut self, ui: &mut egui::Ui) {
        let narrow = phone::narrow(ui.max_rect().width());
        // The title stands out; the rest is small.
        if let Some(f) = ui.style_mut().text_styles.get_mut(&egui::TextStyle::Body) {
            f.size = 11.5;
        }
        ui.horizontal_centered(|ui| {
            if narrow && let Some(doc) = &self.doc {
                // Room for the page, and one message or the title.
                ui.weak(format!(
                    "{} / {}",
                    doc.current_page + 1,
                    doc.pdf.page_count()
                ));
                ui.separator();
                let (text, error) = match &self.status {
                    Some((msg, error)) => (RichText::new(msg), *error),
                    None => (glass::title(&doc.title, 14.0), false),
                };
                let text = if error {
                    text.color(Color32::from_rgb(0xdc, 0x26, 0x26))
                } else {
                    text
                };
                ui.add(egui::Label::new(text).truncate());
                return;
            }
            if let Some(doc) = &self.doc {
                ui.label(glass::title(&truncate(&doc.title, 60), 14.0))
                    .on_hover_text(&doc.title);
                ui.separator();
                ui.weak(format!(
                    "Page {} of {}",
                    doc.current_page + 1,
                    doc.pdf.page_count()
                ));
                ui.separator();
                ui.weak(format!(
                    "{} note{}",
                    doc.state.excerpts.len(),
                    if doc.state.excerpts.len() == 1 {
                        ""
                    } else {
                        "s"
                    }
                ));
                ui.separator();
                if !self.no_wheel() || !is_text_tool(self.settings.tool) {
                    ui.weak(self.settings.tool.label());
                    ui.separator();
                }
            }
            let saving = self.doc.as_ref().is_some_and(|d| d.dirty_since.is_some());
            match &self.status {
                Some((msg, true)) => {
                    ui.colored_label(Color32::from_rgb(0xdc, 0x26, 0x26), msg);
                }
                _ if saving => {
                    ui.weak("Saving…");
                }
                Some((msg, false)) => {
                    ui.weak(msg);
                }
                None => {}
            }
            self.footer_buttons(ui);
        });
    }

    fn empty_state(&mut self, ui: &mut egui::Ui) {
        if let Some(err) = &self.fatal {
            ui.vertical_centered(|ui| {
                ui.add_space((ui.available_height() * 0.25).max(24.0));
                ui.label(RichText::new("PDF engine not found").size(20.0).strong());
                ui.add_space(8.0);
                ui.label(
                    "MarkitPDF needs the PDFium library file next to the app \
                     (pdfium.dll on Windows, libpdfium.dylib on macOS).",
                );
                ui.add_space(8.0);
                ui.weak(err);
            });
            return;
        }
        if self.home.is_none() {
            self.wheel_was_open |= self.wheel.open;
            self.wheel.open = false;
            self.home = Some(crate::home::Home::build(self.store.as_ref(), &self.recent));
        }
        let look = self.settings.start_screen;
        let dark = self.settings.start_dark;
        let action = self.home.as_mut().and_then(|h| h.show_ink(ui, look, dark));
        match action {
            Some(crate::home::HomeAction::Look(l)) => {
                self.settings.start_screen = l;
                self.save_settings();
            }
            Some(crate::home::HomeAction::Dark(on)) => {
                self.settings.start_dark = on;
                self.save_settings();
            }
            Some(crate::home::HomeAction::Open(path, page)) => {
                self.pending_page = page;
                self.pending_open = Some(path);
            }
            Some(crate::home::HomeAction::Pick) => self.pick_and_open(),
            None => {}
        }
    }

    /// Remembers the page you're on in the recent list, so the start screen
    /// can offer to carry on from there.
    fn remember_page(&mut self) {
        let Some(doc) = &self.doc else { return };
        let Some(r) = self.recent.iter_mut().find(|r| r.doc_id == doc.doc_id) else {
            return;
        };
        if r.last_page == doc.current_page && r.page_count == doc.pdf.page_count() {
            return;
        }
        r.last_page = doc.current_page;
        r.page_count = doc.pdf.page_count();
        if let Some(store) = &self.store
            && let Err(e) = store.save_recent(&self.recent)
        {
            self.status = Some((format!("{e:#}"), true));
        }
    }
}

impl MarkitApp {
    /// Everything in the window, each frame.
    fn window(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        #[cfg(target_os = "android")]
        for event in crate::android::take_events() {
            self.android_event(event);
        }
        if let Some(p) = self.pending_open.take() {
            self.open_path(&p);
        }
        if let Some(next) = self.diagram_tick(&ctx) {
            self.open_diagram(&ctx, frame.embedded_views(), next);
        }
        if let Some(q) = self.search_request.take() {
            self.open_search(&ctx, frame.embedded_views(), q);
        }
        self.press_other_pane(&ctx);
        self.handle_input(&ctx);

        let title = match &self.doc {
            Some(d) => format!("{} – MarkitPDF", d.title),
            None => "MarkitPDF".into(),
        };
        if title != self.window_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.window_title = title;
        }

        // Everything floats on a soft wash of colour, as panes of glass.
        let dark = ctx.global_style().visuals.dark_mode;
        glass::set_current(self.settings.theme, dark);
        glass::set_tint(self.settings.tint);
        // The ink start screen has its own paper, whatever the theme.
        let ink_home = self.doc.is_none() && self.fatal.is_none();
        let night = self.settings.start_dark;
        let k = ctx.animate_bool_with_time(Id::unique("start-dark"), night, 0.35);
        crate::inkhome::set_night(if ink_home { k } else { 0.0 });
        // It fills the whole screen, also behind a phone's status bar.
        let screen = ctx.viewport_rect();
        let backdrop = ui.painter().with_clip_rect(screen);
        if ink_home {
            crate::inkhome::paper_backdrop(&backdrop, screen);
        } else if !self.paint_background(&ctx, &backdrop, screen) {
            glass::backdrop(&backdrop, screen, dark);
        }
        #[cfg(target_os = "android")]
        crate::android::set_bars(if ink_home { night } else { dark });
        let inset = glass::INSET;
        if !ink_home || self.status.is_some() {
            egui::Panel::bottom("footer")
                .show_separator_line(false)
                .exact_size(32.0 + inset as f32)
                .frame(glass::panel_frame(
                    dark,
                    Margin {
                        left: inset,
                        right: inset,
                        top: 0,
                        bottom: inset,
                    },
                    Margin::symmetric(14, 0),
                ))
                .show(ui, |ui| self.footer(ui));
        }

        let mut notes_request = None;
        let mut notes_rect = None;
        if let Some(doc) = &mut self.doc {
            doc.card_rects.clear();
        }
        let mut settings_dirty = false;
        let diagram_note = self.diagram.as_ref().map(|e| e.note_id.clone());
        // On a phone, draw.io and Google take the whole screen, and the
        // notes go under the page when the phone is upright.
        let full_screen = phone::is_phone() && (self.diagram.is_some() || self.search.is_some());
        let below = phone::narrow(ui.max_rect().width());
        // (While studying, the notes would give the answers away.)
        if self.doc.is_some() && self.settings.notes_visible && !full_screen && !self.covered() {
            let panel = if below {
                let h = ui.max_rect().height();
                egui::Panel::bottom("notes-below")
                    .default_size(h * 0.4)
                    .min_size(150.0)
                    .max_size((h * 0.75).max(150.0))
            } else {
                egui::Panel::right("notes")
                    .default_size(if phone::is_phone() { 320.0 } else { 360.0 })
                    .min_size(260.0)
            };
            let panel = panel.resizable(true).frame(glass::panel_frame(
                dark,
                Margin {
                    left: if below { inset } else { 0 },
                    right: inset,
                    top: inset,
                    bottom: inset,
                },
                Margin::symmetric(12, 6),
            ));
            let panel = show_panel(ui, panel, |ui| {
                if below {
                    // Keep its height however few notes there are.
                    ui.set_min_height(ui.available_height());
                }
                glass::sheen(
                    ui.painter(),
                    ui.max_rect().expand2(Vec2::new(12.0, 6.0)),
                    glass::radius() as f32,
                    dark,
                );
                if let Some(doc) = &mut self.doc {
                    let mut fmt = (self.settings.note_font.clone(), self.settings.note_size);
                    let notion = NotionButtons {
                        sending: self.notion.sending.is_some(),
                        has_page: self.notion.config.pages.contains_key(&doc.doc_id),
                    };
                    notes_request = side::show(
                        ui,
                        doc,
                        &mut self.side,
                        side::NotesCtx {
                            fmt: &mut fmt,
                            diagram_open: diagram_note.as_deref(),
                            notion,
                            store: self.store.as_ref(),
                            recent: &self.recent,
                        },
                    );
                    if fmt != (self.settings.note_font.clone(), self.settings.note_size) {
                        (self.settings.note_font, self.settings.note_size) = fmt;
                        settings_dirty = true;
                    }
                }
            });
            notes_rect = Some(panel.response.rect);
        }
        if settings_dirty {
            self.save_settings();
        }
        if let Some(said) = self.side.notice.take() {
            self.status = Some((said, false));
        }
        match notes_request {
            Some(NotesRequest::Screenshot(id)) => self.start_screenshot_for(Some(id)),
            Some(NotesRequest::Insert(id, what)) => self.insert(&ctx, &id, what),
            Some(NotesRequest::SavePicture(name)) => self.save_picture_as(&name),
            Some(NotesRequest::Diagram(id)) => {
                self.open_diagram(&ctx, frame.embedded_views(), id);
            }
            Some(NotesRequest::RemoveDiagram(id)) => self.remove_diagram(&id),
            Some(NotesRequest::OpenNote { path, page, id }) => {
                self.pending_page = Some(page);
                self.pending_note = Some(id);
                self.pending_open = Some(path);
                ctx.request_repaint();
            }
            Some(NotesRequest::Flashcards) => self.start_study(),
            Some(NotesRequest::Arrange) => self.start_arranging(),
            Some(NotesRequest::ExportMarkdown) => self.export_markdown(),
            Some(NotesRequest::SavePdf) => self.save_pdf_with_marks(),
            Some(NotesRequest::SendToNotion) => self.send_to_notion(&ctx),
            Some(NotesRequest::OpenInNotion) => {
                if let Some(url) = self.notion_url() {
                    ctx.open_url(egui::OpenUrl::new_tab(url));
                }
            }
            None => {}
        }

        self.clips_step(&ctx);
        self.paint_carried(&ctx);
        self.diagram_panel(ui);
        self.notion_window(&ctx);
        self.sync_step(&ctx);
        self.sync_window(&ctx);
        self.update_step(&ctx);
        self.notion_progress(&ctx);
        if self.doc.is_some() {
            self.search_panel(ui);
        } else if let Some(s) = self.search.take() {
            s.close();
        }

        // On a Mac the window's title bar is see-through (the traffic
        // lights sit over the backdrop), so pages start below it.
        let top = if cfg!(target_os = "macos") { 28 } else { 0 };
        // The pages end where the notes do, a little above the footer. (Notes
        // under the pages have that space above them already.)
        let gap = if self.doc.is_some() && !(below && notes_rect.is_some()) {
            inset
        } else {
            0
        };
        let mut snipped = None;
        let tools = PageTools {
            merge: self.settings.merge,
            ink: self.settings.ink,
            tool: self.settings.tool,
            hide_overlays: !matches!(self.shot, Shot::Idle),
            bar: self.no_wheel(),
            dark: self.settings.dark_pages,
            right: false,
            in_hand: true,
        };
        egui::CentralPanel::default_margins()
            .frame(egui::Frame::NONE.inner_margin(Margin {
                top,
                bottom: gap,
                ..Margin::ZERO
            }))
            .show(ui, |ui| {
                if self.study_view(ui) || self.arrange_view(ui) {
                    // (These cover the pages.)
                } else if self.pane.is_some() && self.doc.is_some() {
                    snipped = self.two_panes(ui, &tools);
                } else if let Some(doc) = &mut self.doc {
                    if phone::is_phone() && ui.available_width() > 50.0 {
                        // Fill the width, and again when the phone is
                        // turned, unless you have zoomed since.
                        let w = ui.available_width();
                        let refit = self
                            .fitted
                            .is_none_or(|(z, was)| z == self.zoom && (was - w).abs() > 1.0);
                        if refit {
                            self.zoom = fit_zoom(&doc.pdf.page_sizes, w);
                            self.fitted = Some((self.zoom, w));
                        }
                    }
                    snipped = pages_view(ui, doc, &tools, &mut self.zoom);
                } else {
                    self.empty_state(ui);
                }
            });
        self.remember_page();
        if let Some(snip) = snipped {
            self.status = None;
            self.shot = Shot::Hide(snip);
        }

        // On top of everything else, and movable; only once a PDF is open.
        if self.covered() {
            self.menu_at = None;
        } else if self.doc.is_some() && !full_screen && self.no_wheel() {
            // (The menu first: the click that opens it is not one outside it.)
            let at = self.menu_at.unwrap_or_default();
            self.wheel_menu(ui.ctx(), at);
            self.selection_bar(ui.ctx());
        } else if self.doc.is_some() && !full_screen {
            self.tool_wheel(ui);
        } else {
            self.menu_at = None;
        }
        self.sticker_tray(ui.ctx());
        if !self.covered() && matches!(self.shot, Shot::Idle) {
            self.reading(ui.ctx());
            self.citations(ui.ctx());
        }

        // Right-click (or a two-finger tap) anywhere brings the wheel to the
        // pointer, or folds it if it is open. Not when that click opened a
        // menu of its own (a picture's menu, say).
        let right = ctx.input(|i| {
            i.pointer
                .button_clicked(egui::PointerButton::Secondary)
                .then(|| i.pointer.interact_pos())
                .flatten()
        });
        // A double-click does the same (on the wheel too), except in the
        // notes panel or while typing.
        let double = ctx.input(|i| {
            i.pointer
                .button_double_clicked(egui::PointerButton::Primary)
                .then(|| i.pointer.interact_pos())
                .flatten()
        });
        let double = double
            .filter(|p| !notes_rect.is_some_and(|r| r.contains(*p)) && !ctx.text_edit_focused());
        // On a phone a long press does.
        let held = self
            .long_press(&ctx)
            .filter(|p| !notes_rect.is_some_and(|r| r.contains(*p)) && !ctx.text_edit_focused());
        if self.covered() {
            // Nothing to mark here.
        } else if self.no_wheel() {
            if let Some(at) = right.or(held)
                && !notes_rect.is_some_and(|r| r.contains(at))
                && self.doc.is_some()
                && !full_screen
                && !egui::Popup::is_any_open(&ctx)
                && matches!(self.shot, Shot::Idle)
            {
                self.open_bar(at);
            }
        } else if let Some(at) = right.or(double).or(held)
            && !full_screen
            && !egui::Popup::is_any_open(&ctx)
            && matches!(self.shot, Shot::Idle)
        {
            let grid = self.settings.wheel_style == store::WheelStyle::Cube && !glass::ink();
            // Over the pages, not over the notes panel beside them.
            let mut page = ctx.content_rect();
            if let Some(r) = notes_rect.filter(|r| at.x < r.left() && !phone::is_phone()) {
                page.max.x = r.left();
            }
            self.wheel.summon_or_close(at, page, grid);
            self.menu_at = None;
            self.save_settings();
        }

        // Screenshot: hide overlays, capture the next frame, then crop.
        match std::mem::replace(&mut self.shot, Shot::Idle) {
            Shot::Idle => {}
            Shot::Hide(snip) => {
                let slot = Arc::new(Mutex::new(None));
                let (s, c) = (slot.clone(), ctx.clone());
                ctx.request_screenshot(move |img| {
                    if let Ok(mut g) = s.lock() {
                        *g = Some(img);
                    }
                    c.request_repaint();
                });
                ctx.request_repaint();
                self.shot = Shot::Waiting(snip, slot);
            }
            Shot::Waiting(snip, slot) => {
                let img = slot.lock().ok().and_then(|mut g| g.take());
                match img {
                    Some(img) => self.finish_screenshot(&ctx, &img, snip),
                    None => {
                        ctx.request_repaint_after(Duration::from_millis(16));
                        self.shot = Shot::Waiting(snip, slot);
                    }
                }
            }
        }

        // Autosave shortly after the last change.
        if let Some(since) = self.doc.as_ref().and_then(|d| d.dirty_since) {
            let due = since + SAVE_DELAY;
            let now = Instant::now();
            if now >= due {
                self.save_now();
                // Show "saved" in the footer straight away.
                ctx.request_repaint();
            } else {
                ctx.request_repaint_after(due - now);
            }
        }
    }
}

impl eframe::App for MarkitApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        // Keep clear of a phone's status bar, camera and keyboard. On a
        // computer this is the whole window.
        let clear = ui.ctx().content_rect();
        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(clear));
        self.window(&mut inner, frame);
    }
    #[cfg(target_os = "android")]
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        crate::android::add_input(raw_input, ctx.pixels_per_point());
        if self.fingers.step(&mut raw_input.events) {
            ctx.request_repaint();
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(doc) = &mut self.doc {
            doc.finish_editing();
        }
        self.close_diagram_now();
        self.save_now();
        self.sync_last(&egui::Context::default());
    }

    /// Moves the diagram editor's web view to where the panel put it.
    fn output_hook(&mut self, ctx: &egui::Context, output: &mut egui::FullOutput) {
        #[cfg(target_os = "android")]
        {
            crate::android::handle_output(ctx, &mut output.platform_output);
            let unsaved = self.doc.as_ref().is_some_and(|d| d.dirty_since.is_some());
            crate::android::set_unsaved(unsaved);
        }
        if let Some(ed) = &mut self.diagram {
            let view = output
                .platform_output
                .embedded_views
                .iter()
                .find(|v| v.id == diagram::view_id())
                .map(|v| v.visible);
            ed.place(view, ctx.pixels_per_point());
        }
        if let Some(search) = &mut self.search {
            let view = output
                .platform_output
                .embedded_views
                .iter()
                .find(|v| v.id == crate::web::view_id())
                .map(|v| v.visible);
            search.place(view, ctx.pixels_per_point());
        }
    }
}

// ----- pages ---------------------------------------------------------------

/// What the pages need to know about the wheel.
#[derive(Clone, Copy)]
struct PageTools {
    merge: bool,
    ink: Ink,
    tool: Tool,
    /// A screenshot is being taken: draw no selection boxes or editors.
    hide_overlays: bool,
    /// No wheel: selecting text opens the bar.
    bar: bool,
    /// Dark pages with light text.
    dark: bool,
    /// The right one of two PDFs.
    right: bool,
    /// The PDF in hand, which gets the keys (the other only shows).
    in_hand: bool,
}

/// The light glass colours to choose from: a small picture and a name.
fn tint_choices(ui: &mut egui::Ui, now: &mut glass::Tint) -> bool {
    let mut changed = false;
    for t in glass::Tint::ALL {
        let text = ui.painter().layout_no_wrap(
            t.label().into(),
            egui::TextStyle::Button.resolve(ui.style()),
            ui.visuals().text_color(),
        );
        let size = Vec2::new(text.size().x + 42.0, ui.spacing().interact_size.y.max(24.0));
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        let on = *now == t;
        resp.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, t.label())
        });
        if on || resp.hovered() || resp.has_focus() {
            let fill = if on {
                ui.visuals().selection.bg_fill
            } else {
                ui.visuals().widgets.hovered.weak_bg_fill
            };
            ui.painter().rect_filled(rect, 6.0, fill);
        }
        let pic = Rect::from_min_size(
            rect.min + Vec2::new(5.0, 4.0),
            Vec2::new(26.0, size.y - 8.0),
        );
        t.swatch(ui.painter(), pic);
        ui.painter().rect_stroke(
            pic,
            0.0,
            Stroke::new(1.0, ui.visuals().weak_text_color()),
            egui::StrokeKind::Outside,
        );
        let at = Pos2::new(pic.right() + 6.0, rect.center().y - text.size().y / 2.0);
        ui.painter().galley(at, text, ui.visuals().text_color());
        if resp.clicked() && !on {
            *now = t;
            changed = true;
        }
    }
    changed
}

/// A label and its choices, wrapped onto more lines where needed.
fn options_row(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal_wrapped(add);
}

/// Shows a panel you can resize, without egui's line along its edge: it is
/// drawn on the background, and dark while you point at it. The pointer
/// still turns into arrows there.
fn show_panel<R>(
    ui: &mut egui::Ui,
    panel: egui::Panel,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    let style = ui.style().clone();
    let w = &mut ui.visuals_mut().widgets;
    w.hovered.fg_stroke = Stroke::NONE;
    w.active.fg_stroke = Stroke::NONE;
    let inside = style.clone();
    let shown = panel.show_separator_line(false).show(ui, |ui| {
        ui.set_style(inside);
        add(ui)
    });
    ui.set_style(style);
    shown
}

/// The panel for draw.io or Google: beside the notes, or the whole screen
/// on a phone.
fn side_panel(ui: &egui::Ui, id: &'static str, width: f32) -> egui::Panel {
    let panel = egui::Panel::right(id);
    if phone::is_phone() {
        panel
            .resizable(false)
            .exact_size(ui.available_rect_before_wrap().width())
    } else {
        panel.resizable(true).default_size(width)
    }
}

/// The zoom at which the widest page fills `width` (at most 100%).
fn fit_zoom(page_sizes: &[(f32, f32)], width: f32) -> f32 {
    let widest = page_sizes.iter().map(|s| s.0).fold(1.0, f32::max);
    ((width - 2.0 * PAGE_GAP) / (widest * BASE_SCALE)).clamp(MIN_ZOOM, 1.0)
}

/// Where the pages go: stacked vertically and centred.
struct PageStack {
    sizes: Vec<Vec2>,
    tops: Vec<f32>,
    width: f32,
    height: f32,
}

impl PageStack {
    fn new(page_sizes: &[(f32, f32)], scale: f32, view_width: f32) -> Self {
        let sizes: Vec<Vec2> = page_sizes
            .iter()
            .map(|&(w, h)| Vec2::new(w * scale, h * scale))
            .collect();
        let max_w = sizes.iter().map(|s| s.x).fold(0.0, f32::max);
        let mut tops = Vec::with_capacity(sizes.len());
        let mut y = PAGE_GAP;
        for s in &sizes {
            tops.push(y);
            y += s.y + PAGE_GAP;
        }
        PageStack {
            width: (max_w + 2.0 * PAGE_GAP).max(view_width),
            height: y,
            sizes,
            tops,
        }
    }

    /// The same spot of the same page in another layout (another zoom).
    fn moved_to(&self, at: Pos2, other: &PageStack) -> Pos2 {
        let Some(i) = self.tops.iter().rposition(|t| *t <= at.y).or(Some(0)) else {
            return at;
        };
        let (Some(a), Some(b)) = (self.sizes.get(i), other.sizes.get(i)) else {
            return at;
        };
        let k = b.x / a.x.max(1.0);
        Pos2::new(
            other.width / 2.0 + (at.x - self.width / 2.0) * k,
            other.tops[i] + (at.y - self.tops[i]) * k,
        )
    }
}

/// Scrolling and zooming the pages with fingers. Returns the new scroll
/// offset when it changes.
fn touch_pages(ctx: &egui::Context, doc: &mut OpenDoc, zoom: &mut f32) -> Option<Vec2> {
    let (was_zoom, offset, view) = doc.last_view?;
    let (pinch, down, released, finger, speed, dt) = ctx.input(|i| {
        let p = &i.pointer;
        (
            i.multi_touch(),
            i.any_touches() || p.primary_down(),
            p.any_released(),
            p.latest_pos(),
            p.velocity(),
            i.stable_dt.min(0.05),
        )
    });
    // The fingers' middle, in the view, before and after this frame.
    let mut fingers = None;
    if let Some(m) = pinch
        && (doc.touch == Touch::Pinch || view.contains(m.center_pos))
    {
        if doc.touch != Touch::Pinch {
            // The first finger was not marking or drawing after all.
            doc.touch = Touch::Pinch;
            doc.selection = None;
            doc.stroke = None;
            doc.moving = None;
            doc.resizing = None;
            if let Some(s) = &mut doc.snip {
                s.drag = None;
            }
        }
        doc.flick = Vec2::ZERO;
        *zoom = (*zoom * m.zoom_delta).clamp(MIN_ZOOM, MAX_ZOOM);
        let now = m.center_pos - view.min;
        fingers = Some((now - m.translation_delta, now));
    } else if doc.touch == Touch::Scroll
        && (down || released)
        && let Some(grab) = doc.grab
        && let Some(finger) = finger
    {
        if down {
            doc.flick = speed;
        }
        return Some((grab - finger.to_vec2()).max(Vec2::ZERO));
    } else if !down && !released {
        doc.touch = Touch::Idle;
    }
    if fingers.is_none() && *zoom != was_zoom {
        // Zoomed with the wheel: around the middle of the view.
        fingers = Some((view.size() / 2.0, view.size() / 2.0));
    }
    if let Some((before, now)) = fingers {
        let layout = |z: f32| PageStack::new(&doc.pdf.page_sizes, z * BASE_SCALE, view.width());
        let (old, new) = (layout(was_zoom), layout(*zoom));
        let spot = old.moved_to((offset + before).to_pos2(), &new);
        return Some(phone::keep_under(spot, now));
    }
    if down {
        doc.flick = Vec2::ZERO;
    } else if doc.flick != Vec2::ZERO {
        let to = offset - doc.flick * dt;
        doc.flick = phone::coast(doc.flick, dt);
        ctx.request_repaint();
        return Some(to.max(Vec2::ZERO));
    }
    None
}

/// What a finger that starts to move at `at` on page `i` is for.
fn finger_drag(doc: &OpenDoc, tool: Tool, i: usize, at: [f32; 2], slop: f32) -> Drag {
    if doc.snip.is_some() || matches!(tool, Tool::Pen | Tool::Eraser) {
        return Drag::Tool;
    }
    if doc.placing.is_some() {
        return Drag::Scroll;
    }
    let grabbed = doc.state.marks.iter().any(|m| {
        m.hit(i, at[0], at[1], slop)
            && match m.kind {
                MarkKind::Sticker { .. } => true,
                MarkKind::TextBox { .. } => tool == Tool::TextBox,
                MarkKind::Sticky { .. } => tool == Tool::Sticky,
                MarkKind::Ink { .. } => false,
            }
    });
    if grabbed {
        Drag::Tool
    } else if is_text_tool(tool) {
        Drag::Text
    } else {
        Drag::Scroll
    }
}

/// The style a text tool marks with (other tools highlight from the popup).
fn text_style(tool: Tool) -> Style {
    match tool {
        Tool::Underline => Style::Underline,
        Tool::Wavy => Style::Wavy,
        _ => Style::Highlight,
    }
}

/// Tools that select text: the cursor, and the ones that mark it.
fn is_text_tool(tool: Tool) -> bool {
    matches!(
        tool,
        Tool::Cursor | Tool::Highlight | Tool::Underline | Tool::Wavy
    )
}

/// Points of a wavy line along `y` from `x0` to `x1`.
fn wavy_points(x0: f32, x1: f32, y: f32, amp: f32, wavelength: f32) -> Vec<Pos2> {
    let steps = (((x1 - x0) / wavelength) * 8.0).ceil().max(2.0) as usize;
    (0..=steps)
        .map(|k| {
            let x = x0 + (x1 - x0) * k as f32 / steps as f32;
            let phase = (x - x0) / wavelength * std::f32::consts::TAU;
            Pos2::new(x, y + phase.sin() * amp)
        })
        .collect()
}

/// Draws the pages and handles everything done on them. Returns the screen
/// rect of a finished screenshot box.
fn pages_view(
    ui: &mut egui::Ui,
    doc: &mut OpenDoc,
    tools: &PageTools,
    zoom: &mut f32,
) -> Option<Snipped> {
    let ctx = ui.ctx().clone();
    let phone = phone::is_phone();
    let scroll_to = if phone {
        touch_pages(&ctx, doc, zoom)
    } else {
        None
    };
    let zoom = *zoom;
    let scale = zoom * BASE_SCALE;
    let ppp = ctx.pixels_per_point();
    // Without the wheel text is only selected; the bar marks it.
    let tool = if tools.bar && is_text_tool(tools.tool) {
        Tool::Cursor
    } else {
        tools.tool
    };
    doc.page_rects.clear();
    let mut snipped = None;

    let PageStack {
        sizes,
        tops,
        width: content_w,
        height: content_h,
    } = PageStack::new(&doc.pdf.page_sizes, scale, ui.available_width());

    // A faint scroll bar until you reach for it: a dark one looks like a
    // line beside the pages.
    ui.spacing_mut().scroll.active_handle_opacity = 0.25;
    let mut area = ScrollArea::both()
        .id_salt(("pages", tools.right))
        .auto_shrink(false);
    if phone {
        // One finger marks or scrolls: that is decided here, not by egui.
        area = area.scroll_source(egui::containers::scroll_area::ScrollSource {
            drag: egui::containers::scroll_area::DragScroll::Never,
            ..Default::default()
        });
    }
    if let Some(p) = doc.scroll_to_page.take()
        && let Some(&top) = tops.get(p)
    {
        let to = match doc.scroll_to_spot.take() {
            Some((y, down)) => top + y * scale - ui.available_height() * down,
            None => top - PAGE_GAP,
        };
        area = area.vertical_scroll_offset(to.max(0.0));
        doc.flick = Vec2::ZERO;
    } else if let Some(to) = scroll_to {
        area = area.scroll_offset(to);
    }

    // Keyboard shortcuts that act on the selection.
    let (copy, escape, number, enter) = ctx.input_mut(|i| {
        if !tools.in_hand {
            return (false, false, None, false);
        }
        let copy = i.events.iter().any(|e| matches!(e, egui::Event::Copy));
        let esc = i.key_pressed(Key::Escape);
        let num = [Key::Num1, Key::Num2, Key::Num3, Key::Num4]
            .iter()
            .position(|k| i.key_pressed(*k) && i.modifiers.is_none());
        let enter = i.key_pressed(Key::Enter) && i.modifiers.is_none();
        (copy, esc, num, enter)
    });
    let typing = ctx.text_edit_focused();
    if escape {
        doc.placing = None;
        doc.selection = None;
        doc.popup_at = None;
        doc.snip = None;
        doc.finish_editing();
    }
    if doc.selection.is_none() && !typing {
        if copy && let Some(t) = &doc.last_text {
            ctx.copy_text(t.clone());
        }
        // 1–4 right after marking (or with a note selected) changes its
        // priority.
        if let Some(n) = number
            && let Some(id) = doc.active.clone()
        {
            let before = doc.state.clone();
            let ink: Ink = Priority::ALL[n].into();
            if let Some(ex) = doc.state.find_mut(&id)
                && ex.ink() != ink
            {
                ex.set_ink(ink);
                ex.updated_at = model::now_string();
                push_undo(&mut doc.undo, &mut doc.redo, before);
                doc.mark_dirty();
            }
        }
    }
    if let Some(sel) = doc.selection {
        if copy && !typing {
            let (s, e) = sel.range();
            let text = selection::text_for_range(doc.pdf.chars(sel.page), s, e);
            ctx.copy_text(text);
        }
        if let Some(n) = number
            && !typing
        {
            add_highlight(doc, Priority::ALL[n].into(), text_style(tool), tools.merge);
        } else if enter && !typing {
            // Enter marks in the colour chosen on the wheel.
            add_highlight(doc, tools.ink, text_style(tool), tools.merge);
        }
    }

    let mut rendered_this_frame = 0;
    let mut sticky_editor: Option<(String, Pos2)> = None;
    let out = area.show_viewport(ui, |ui, viewport| {
        ui.set_min_size(Vec2::new(content_w, content_h));
        let origin = ui.max_rect().min;
        let visible = viewport.expand(400.0);

        // Track the page in the middle of the view for the footer, and the
        // point there for Paste.
        let mid = viewport.center();
        if let Some(p) = tops
            .iter()
            .zip(&sizes)
            .position(|(t, s)| mid.y >= *t && mid.y <= t + s.y + PAGE_GAP)
        {
            doc.current_page = p;
            let left = (content_w - sizes[p].x) / 2.0;
            doc.view_center = Some((
                p,
                [
                    ((mid.x - left) / scale).clamp(0.0, doc.pdf.page_sizes[p].0),
                    ((mid.y - tops[p]) / scale).clamp(0.0, doc.pdf.page_sizes[p].1),
                ],
            ));
        }

        for (i, (&top, &size)) in tops.iter().zip(&sizes).enumerate() {
            let local = Rect::from_min_size(Pos2::new((content_w - size.x) / 2.0, top), size);
            if !local.intersects(visible) {
                continue;
            }
            let rect = local.translate(origin.to_vec2());
            doc.page_rects.push((i, rect));
            let painter = ui.painter_at(rect.expand(8.0));

            // Shadow and white paper (a comic panel in Shōnen Burst: an
            // ink border and a solid shadow).
            if glass::comic() {
                painter.rect_filled(rect.translate(Vec2::new(6.0, 6.0)), 0.0, glass::INK);
                painter.rect_filled(rect.expand(2.5), 0.0, glass::INK);
            } else {
                painter.rect_filled(
                    rect.translate(Vec2::new(0.0, 2.0)),
                    2.0,
                    Color32::from_black_alpha(40),
                );
            }
            let paper = if tools.dark {
                Color32::from_gray(composite::NIGHT)
            } else {
                Color32::WHITE
            };
            painter.rect_filled(rect, 0.0, paper);

            // Page image, rendered at screen resolution (re-rendered when zoom changes a lot).
            // Not larger than the graphics chip takes, nor (on a phone) than
            // its memory likes.
            let max_side =
                ctx.input(|i| i.max_texture_side)
                    .min(if phone { 4096 } else { usize::MAX }) as f32;
            let fit = (max_side / (size.max_elem() * ppp)).min(1.0);
            let want_px = (size.x * ppp * fit).floor().max(1.0) as u32;
            // While pinching, the page is stretched; it's drawn sharp after.
            let stale = doc.textures.get(&i).is_none_or(|t| {
                doc.touch != Touch::Pinch
                    && (t.width_px as f32 - want_px as f32).abs() / want_px as f32 > 0.08
            });
            if stale && rendered_this_frame < RENDERS_PER_FRAME {
                rendered_this_frame += 1;
                match doc.pdf.render(i, want_px) {
                    Ok((w, h, rgba)) => {
                        let img = egui::ColorImage::from_rgba_unmultiplied(
                            [w as usize, h as usize],
                            &rgba,
                        );
                        let texture =
                            ctx.load_texture(format!("page-{i}"), img, TextureOptions::LINEAR);
                        doc.textures.insert(
                            i,
                            PageTexture {
                                width_px: w,
                                height_px: h,
                                base: rgba,
                                texture,
                                painted: None,
                            },
                        );
                    }
                    Err(e) => {
                        painter.text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            format!("Page {} failed: {e}", i + 1),
                            FontId::proportional(14.0),
                            Color32::RED,
                        );
                    }
                }
            }
            // Highlights are painted into the page image (multiply, borderless).
            if let Some(t) = doc.textures.get_mut(&i) {
                let px_per_pt = t.width_px as f32 / doc.pdf.page_sizes[i].0;
                let mut hls = Vec::new();
                for ex in doc
                    .state
                    .excerpts
                    .iter()
                    .filter(|e| e.style == Style::Highlight)
                {
                    let rgb =
                        highlight_rgb(ex.ink(), doc.active.as_deref() == Some(ex.id.as_str()));
                    for seg in ex.segments.iter().filter(|s| s.page == i) {
                        for r in &seg.rects {
                            hls.push(PixelHighlight {
                                x0: r.x * px_per_pt,
                                y0: r.y * px_per_pt,
                                x1: (r.x + r.w) * px_per_pt,
                                y1: (r.y + r.h) * px_per_pt,
                                rgb,
                            });
                        }
                    }
                }
                let key = composite::key(&hls) ^ u64::from(tools.dark);
                if t.painted != Some(key) {
                    let mut rgba = composite::multiply(&t.base, t.width_px, t.height_px, &hls);
                    if tools.dark {
                        composite::night(&mut rgba);
                    }
                    let img = egui::ColorImage::from_rgba_unmultiplied(
                        [t.width_px as usize, t.height_px as usize],
                        &rgba,
                    );
                    t.texture.set(img, TextureOptions::LINEAR);
                    t.painted = Some(key);
                }
            }
            if let Some(t) = doc.textures.get(&i) {
                painter.image(
                    t.texture.id(),
                    rect,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            } else {
                painter.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    "Loading…",
                    FontId::proportional(14.0),
                    Color32::GRAY,
                );
            }

            let to_screen = |r: &PageRect| {
                Rect::from_min_size(
                    rect.min + Vec2::new(r.x, r.y) * scale,
                    Vec2::new(r.w, r.h) * scale,
                )
            };
            let pt_to_screen = |p: [f32; 2]| rect.min + Vec2::new(p[0], p[1]) * scale;

            if !tools.hide_overlays {
                doc.paint_matches(i, &painter, to_screen);
            }

            // Underlines and wavy underlines, drawn over the page.
            for ex in doc
                .state
                .excerpts
                .iter()
                .filter(|e| e.style != Style::Highlight)
            {
                let active = doc.active.as_deref() == Some(ex.id.as_str());
                let col = rgb(ex.ink().accent_rgb());
                for seg in ex.segments.iter().filter(|s| s.page == i) {
                    for r in &seg.rects {
                        let sr = to_screen(r);
                        let thick =
                            (r.h * 0.07 * scale).clamp(1.0, 4.0) * if active { 1.6 } else { 1.0 };
                        let y = sr.bottom() - sr.height() * 0.06;
                        if ex.style == Style::Area {
                            // A box with a light tint of the colour.
                            let fill = ex.ink().fill_rgb();
                            painter.rect(
                                sr,
                                2.0,
                                Color32::from_rgba_unmultiplied(fill[0], fill[1], fill[2], 40),
                                Stroke::new(if active { 2.5 } else { 1.5 }, col),
                                egui::StrokeKind::Outside,
                            );
                        } else if ex.style == Style::Underline {
                            painter.line_segment(
                                [Pos2::new(sr.left(), y), Pos2::new(sr.right(), y)],
                                Stroke::new(thick, col),
                            );
                        } else {
                            let amp = (sr.height() * 0.09).max(1.2);
                            let wl = (sr.height() * 0.45).max(4.0);
                            painter.add(Shape::line(
                                wavy_points(sr.left(), sr.right(), y, amp, wl),
                                Stroke::new(thick, col),
                            ));
                        }
                    }
                }
            }

            // Pen strokes, text boxes and sticky notes.
            for idx in 0..doc.state.marks.len() {
                if doc.state.marks[idx].page != i {
                    continue;
                }
                let mark_id = doc.state.marks[idx].id.clone();
                let editing = doc.editing.as_deref() == Some(mark_id.as_str());
                let colour = rgb(doc.state.marks[idx].colour);
                let mut new_colour = None;
                match &mut doc.state.marks[idx].kind {
                    MarkKind::Ink { points, width } => {
                        let pts: Vec<Pos2> = model::smooth_points(points)
                            .into_iter()
                            .map(pt_to_screen)
                            .collect();
                        let w = (*width * scale).max(1.0);
                        if pts.len() == 1 {
                            painter.circle_filled(pts[0], w / 2.0, colour);
                        } else {
                            painter.add(Shape::line(pts, Stroke::new(w, colour)));
                        }
                    }
                    MarkKind::TextBox {
                        rect: r,
                        text,
                        font_size,
                        font,
                        border,
                        fill,
                    } => {
                        let sr = to_screen(r);
                        let look =
                            |hide_marks: bool, font: &rich::NoteFont, size: f32| rich::Look {
                                font: font.clone(),
                                size: size * scale,
                                text: colour,
                                strong: colour,
                                faint: colour.gamma_multiply(0.45),
                                accent: colour,
                                highlight: Color32::from_rgba_unmultiplied(255, 214, 0, 120),
                                hide_marks,
                            };
                        let paint_box =
                            |painter: &egui::Painter,
                             rr: Rect,
                             border: bool,
                             fill: Option<[u8; 4]>| {
                                let bx = rr.expand(3.0 * scale.max(0.5));
                                if let Some([fr, fg, fb, fa]) = fill {
                                    painter.rect_filled(
                                        bx,
                                        2.0,
                                        Color32::from_rgba_unmultiplied(fr, fg, fb, fa),
                                    );
                                }
                                if border {
                                    painter.rect_stroke(
                                        bx,
                                        2.0,
                                        Stroke::new((1.0 * scale).max(1.0), colour),
                                        egui::StrokeKind::Inside,
                                    );
                                }
                            };
                        if editing && !tools.hide_overlays {
                            let te_id = Id::unique(("text-box", mark_id.as_str()));
                            // Formatting bar above the box.
                            let mut bar_sel = None;
                            let mut picked = colour;
                            let mut changed = false;
                            egui::Area::new(Id::unique(("text-box-bar", mark_id.as_str())))
                                .order(egui::Order::Foreground)
                                .fixed_pos(sr.left_top() - Vec2::new(4.0, 8.0))
                                .pivot(egui::Align2::LEFT_BOTTOM)
                                .constrain(true)
                                .show(&ctx, |ui| {
                                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                                        ui.set_max_width(430.0);
                                        let (f0, s0) = (font.clone(), *font_size);
                                        bar_sel = format_bar(
                                            ui,
                                            &mark_id,
                                            text,
                                            te_id,
                                            font,
                                            font_size,
                                            &TEXT_SIZES,
                                        );
                                        changed |=
                                            bar_sel.is_some() || f0 != *font || s0 != *font_size;
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().button_padding = Vec2::new(6.0, 2.0);
                                            ui.label("Text");
                                            let mut c = [picked.r(), picked.g(), picked.b()];
                                            if egui::color_picker::color_edit_button_srgb(
                                                ui, &mut c,
                                            )
                                            .on_hover_text("Text colour")
                                            .changed()
                                            {
                                                picked = Color32::from_rgb(c[0], c[1], c[2]);
                                                changed = true;
                                            }
                                            ui.separator();
                                            let mut has_fill = fill.is_some();
                                            if ui.checkbox(&mut has_fill, "Background").changed() {
                                                *fill = has_fill.then_some([255, 246, 190, 255]);
                                                changed = true;
                                            }
                                            if let Some([fr, fg, fb, fa]) = fill {
                                                let mut c = Color32::from_rgba_unmultiplied(
                                                    *fr, *fg, *fb, *fa,
                                                );
                                                if egui::color_picker::color_edit_button_srgba(
                                                    ui,
                                                    &mut c,
                                                    egui::color_picker::Alpha::OnlyBlend,
                                                )
                                                .on_hover_text("Background colour")
                                                .changed()
                                                {
                                                    *fill = Some(c.to_srgba_unmultiplied());
                                                    changed = true;
                                                }
                                            }
                                            ui.separator();
                                            changed |= ui.checkbox(border, "Border").changed();
                                        });
                                    });
                                });
                            if picked != colour {
                                new_colour = Some([picked.r(), picked.g(), picked.b()]);
                            }
                            if changed {
                                doc.dirty_since.get_or_insert_with(Instant::now);
                            }
                            paint_box(&painter, sr, *border, *fill);
                            let lk = look(false, font, *font_size);
                            let mut layouter =
                                |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap: f32| {
                                    let mut job = rich::layout(buf.as_str(), &lk);
                                    job.wrap.max_width = wrap;
                                    ui.fonts_mut(|f| f.layout_job(job))
                                };
                            let edit = TextEdit::multiline(text)
                                .id(te_id)
                                .font(FontId::new(*font_size * scale, font.family(false)))
                                .text_color(colour)
                                .frame(egui::Frame::NONE)
                                .margin(Margin::ZERO)
                                .desired_width(sr.width())
                                .desired_rows(1)
                                .layouter(&mut layouter)
                                .hint_text("Type here…");
                            let er = ui.put(
                                Rect::from_min_size(
                                    sr.min,
                                    Vec2::new(sr.width(), sr.height().max(10.0)),
                                ),
                                edit,
                            );
                            if doc.focus_editor {
                                er.request_focus();
                                doc.focus_editor = false;
                            }
                            if let Some((x, y)) = bar_sel {
                                let mut st = egui::text_edit::TextEditState::load(&ctx, te_id)
                                    .unwrap_or_default();
                                st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                                    egui::text::CCursor::new(x),
                                    egui::text::CCursor::new(y),
                                )));
                                st.store(&ctx, te_id);
                                ctx.memory_mut(|m| m.request_focus(te_id));
                            }
                            if er.changed() {
                                doc.dirty_since.get_or_insert_with(Instant::now);
                            }
                            r.h = (er.rect.height() / scale).max(*font_size * 1.2);
                            painter.rect_stroke(
                                to_screen(r).expand(6.0),
                                4.0,
                                Stroke::new(1.0, BLUE),
                                egui::StrokeKind::Outside,
                            );
                        } else {
                            let mut job = rich::layout(text, &look(true, font, *font_size));
                            job.wrap.max_width = sr.width();
                            let galley = painter.layout_job(job);
                            r.h = (galley.size().y / scale).max(*font_size * 1.2);
                            paint_box(&painter, to_screen(r), *border, *fill);
                            painter.galley(sr.min, galley, colour);
                            if tool == Tool::TextBox && !tools.hide_overlays {
                                painter.rect_stroke(
                                    to_screen(r).expand(6.0),
                                    4.0,
                                    Stroke::new(1.0, Color32::from_gray(190)),
                                    egui::StrokeKind::Outside,
                                );
                            }
                        }
                    }
                    MarkKind::Sticker { rect: r, art } => {
                        crate::stickers::paint(&painter, art, to_screen(r), 1.0);
                    }
                    MarkKind::Sticky { x, y, .. } => {
                        let sr = to_screen(&PageRect {
                            x: *x,
                            y: *y,
                            w: STICKY_SIZE,
                            h: STICKY_SIZE,
                        });
                        paint_sticky(&painter, sr, colour, editing && !tools.hide_overlays);
                        if editing {
                            sticky_editor = Some((mark_id.clone(), sr.right_top()));
                        }
                    }
                }
                if let Some(c) = new_colour {
                    doc.state.marks[idx].colour = c;
                }
            }
            // The stroke being drawn right now.
            if let Some((p, pts)) = &doc.stroke
                && *p == i
            {
                let col = rgb(tools.ink.accent_rgb());
                let spts: Vec<Pos2> = model::smooth_points(pts)
                    .into_iter()
                    .map(pt_to_screen)
                    .collect();
                painter.add(Shape::line(
                    spts,
                    Stroke::new((PEN_WIDTH * scale).max(1.0), col),
                ));
            }

            // The sentence being read aloud.
            if let Some((_, s, e)) = doc.reading.filter(|r| r.0 == i)
                && !tools.hide_overlays
            {
                for r in selection::rects_for_range(doc.pdf.chars(i), s, e) {
                    painter.rect_filled(
                        to_screen(&r).expand(1.0),
                        3.0,
                        Color32::from_rgba_unmultiplied(59, 130, 246, 60),
                    );
                }
            }

            // Current selection.
            if let Some(sel) = doc.selection.filter(|s| s.page == i)
                && !tools.hide_overlays
            {
                let (s, e) = sel.range();
                for r in selection::rects_for_range(doc.pdf.chars(i), s, e) {
                    painter.rect_filled(
                        to_screen(&r),
                        0.0,
                        Color32::from_rgba_unmultiplied(59, 130, 246, 90),
                    );
                }
            }

            // Pointer input on the page.
            let resp = ui.interact(
                rect,
                Id::unique(("page", tools.right, i)),
                Sense::click_and_drag(),
            );
            let to_page = |p: Pos2| {
                let v = (p - rect.min) / scale;
                [v.x, v.y]
            };
            let press = ctx
                .input(|inp| inp.pointer.press_origin())
                .or(resp.interact_pointer_pos());
            if phone {
                if resp.drag_started()
                    && doc.touch == Touch::Idle
                    && let Some((from, to)) = press.zip(resp.interact_pointer_pos())
                {
                    let drag = finger_drag(doc, tool, i, to_page(from), 9.0 / scale);
                    doc.touch = phone::decide(drag, to - from);
                    // Follows the finger from where it landed.
                    if doc.touch == Touch::Scroll
                        && let Some((_, offset, _)) = doc.last_view
                    {
                        doc.grab = Some(from.to_vec2() + offset);
                    }
                }
                // These fingers scroll; the tools leave them alone.
                if matches!(doc.touch, Touch::Scroll | Touch::Pinch) {
                    continue;
                }
            }
            // (id, is a pen stroke) of the mark under the pointer.
            let hover_mark = resp
                .hover_pos()
                .and_then(|p| {
                    let pp = to_page(p);
                    doc.state.hit_mark(i, pp[0], pp[1], 3.0)
                })
                .map(|m| (m.id.clone(), matches!(m.kind, MarkKind::Ink { .. })));

            // Placing a sticker picked on the wheel or in the tray: it
            // follows the pointer, and a click sticks it down (Shift-click
            // to place more of the same).
            if let Some(art) = doc.placing.clone()
                && doc.snip.is_none()
            {
                let (w, h) = crate::stickers::default_size(&art);
                if let Some(hp) = resp.hover_pos() {
                    ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
                    let ghost = Rect::from_center_size(hp, Vec2::new(w, h) * scale);
                    crate::stickers::paint(&painter, &art, ghost, 0.65);
                }
                if resp.clicked()
                    && let Some(p) = resp.interact_pointer_pos()
                {
                    let pp = to_page(p);
                    doc.finish_editing();
                    doc.checkpoint();
                    doc.state.marks.push(Mark {
                        id: model::new_id(),
                        page: i,
                        colour: [0, 0, 0],
                        kind: MarkKind::Sticker {
                            rect: PageRect {
                                x: pp[0] - w / 2.0,
                                y: pp[1] - h / 2.0,
                                w,
                                h,
                            },
                            art,
                        },
                        created_at: model::now_string(),
                    });
                    doc.mark_dirty();
                    if !ctx.input(|inp| inp.modifiers.shift) {
                        doc.placing = None;
                    }
                }
                continue;
            }

            // Stickers on the page: drag to move, drag the corner dot to
            // resize (with any tool but the pen and eraser).
            if doc.snip.is_none() && !matches!(tool, Tool::Eraser | Tool::Pen) {
                const HANDLE: f32 = 9.0;
                let slop = HANDLE / scale;
                let sticker_at = |state: &DocState, pp: [f32; 2]| {
                    state.marks.iter().rev().find_map(|m| match &m.kind {
                        MarkKind::Sticker { rect: r, .. } if m.hit(i, pp[0], pp[1], slop) => {
                            Some((m.id.clone(), *r))
                        }
                        _ => None,
                    })
                };
                let is_sticker = |state: &DocState, id: &str| {
                    state
                        .marks
                        .iter()
                        .any(|m| m.id == id && matches!(m.kind, MarkKind::Sticker { .. }))
                };
                if let Some(id) = doc.resizing.clone() {
                    ctx.set_cursor_icon(egui::CursorIcon::ResizeNwSe);
                    if resp.dragged()
                        && let Some(p) = resp.interact_pointer_pos()
                    {
                        let pp = to_page(p);
                        if let Some(m) = doc.state.find_mark_mut(&id)
                            && let MarkKind::Sticker { rect: r, art } = &mut m.kind
                        {
                            let a = crate::stickers::aspect(art);
                            let w = (pp[0] - r.x).max((pp[1] - r.y) * a).clamp(12.0, 600.0);
                            r.w = w;
                            r.h = w / a;
                        }
                        doc.mark_dirty();
                    }
                    if resp.drag_stopped() || !ctx.input(|inp| inp.pointer.primary_down()) {
                        doc.resizing = None;
                    }
                    continue;
                }
                if let Some((id, grab)) = doc.moving.clone()
                    && is_sticker(&doc.state, &id)
                {
                    ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
                    if resp.dragged()
                        && let Some(p) = resp.interact_pointer_pos()
                    {
                        let pp = to_page(p);
                        let (pw, ph) = doc.pdf.page_sizes[i];
                        if let Some(m) = doc.state.find_mark_mut(&id)
                            && let MarkKind::Sticker { rect: r, .. } = &mut m.kind
                        {
                            r.x = (pp[0] - grab[0]).clamp(-r.w * 0.5, pw - r.w * 0.5);
                            r.y = (pp[1] - grab[1]).clamp(-r.h * 0.5, ph - r.h * 0.5);
                        }
                        doc.mark_dirty();
                    }
                    if resp.drag_stopped() || !ctx.input(|inp| inp.pointer.primary_down()) {
                        doc.moving = None;
                    }
                    continue;
                }
                let hover = resp
                    .hover_pos()
                    .and_then(|p| sticker_at(&doc.state, to_page(p)).map(|s| (p, s)));
                if let Some((p, (_, r))) = &hover {
                    let sr = to_screen(r);
                    let near = p.distance(sr.right_bottom()) <= HANDLE;
                    if !tools.hide_overlays {
                        let blue = Color32::from_rgb(0x1d, 0x6f, 0xf2);
                        painter.rect_stroke(
                            sr.expand(2.0),
                            4.0,
                            Stroke::new(1.0, blue.gamma_multiply(0.7)),
                            egui::StrokeKind::Outside,
                        );
                        painter.circle(
                            sr.right_bottom(),
                            if near { 6.0 } else { 4.5 },
                            Color32::WHITE,
                            Stroke::new(1.5, blue),
                        );
                    }
                    ctx.set_cursor_icon(if near {
                        egui::CursorIcon::ResizeNwSe
                    } else {
                        egui::CursorIcon::Grab
                    });
                }
                if resp.drag_started()
                    && let Some(p) = press
                    && let Some((id, r)) = sticker_at(&doc.state, to_page(p))
                {
                    doc.finish_editing();
                    doc.checkpoint();
                    if p.distance(to_screen(&r).right_bottom()) <= HANDLE {
                        doc.resizing = Some(id);
                    } else {
                        let pp = to_page(p);
                        doc.moving = Some((id, [pp[0] - r.x, pp[1] - r.y]));
                    }
                    continue;
                }
                if hover.is_some() && (resp.clicked() || resp.hovered()) {
                    // Over a sticker: nothing else happens here.
                    continue;
                }
            }

            if let Some(snip) = &mut doc.snip {
                // Screenshot: drag a box.
                if resp.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
                }
                if resp.drag_started()
                    && let Some(p) = press
                {
                    snip.drag = Some((p, p));
                }
                if resp.dragged()
                    && let (Some(p), Some(d)) = (resp.interact_pointer_pos(), snip.drag.as_mut())
                {
                    d.1 = p;
                }
                if resp.drag_stopped()
                    && let Some((a, b)) = snip.drag
                {
                    let r = Rect::from_two_pos(a, b);
                    if r.width() > 4.0 && r.height() > 4.0 {
                        // The part of the box on this page, in page points.
                        let on_page = r.intersect(rect);
                        let area = (on_page.width() > 2.0 && on_page.height() > 2.0).then(|| {
                            let p0 = to_page(on_page.min);
                            let p1 = to_page(on_page.max);
                            (
                                i,
                                PageRect {
                                    x: p0[0],
                                    y: p0[1],
                                    w: p1[0] - p0[0],
                                    h: p1[1] - p0[1],
                                },
                            )
                        });
                        snipped = Some(Snipped {
                            rect: r,
                            area,
                            target: snip.target.clone(),
                        });
                    }
                    doc.snip = None;
                }
                continue;
            }

            match tool {
                Tool::Cursor | Tool::Highlight | Tool::Underline | Tool::Wavy => {
                    if resp.hovered() {
                        let on_link = resp.hover_pos().is_some_and(|p| doc.is_link(i, to_page(p)));
                        let icon = if on_link || hover_mark.as_ref().is_some_and(|(_, ink)| !ink) {
                            egui::CursorIcon::PointingHand
                        } else if doc.pdf.chars(i).is_empty()
                            || (tool == Tool::Cursor && !tools.bar)
                        {
                            // The Cursor tool keeps the arrow pointer.
                            egui::CursorIcon::Default
                        } else {
                            egui::CursorIcon::Text
                        };
                        ctx.set_cursor_icon(icon);
                    }
                    // A drag is only recognised after the pointer has moved a little,
                    // so start the selection where the button went down.
                    if resp.drag_started()
                        && let Some(p) = press
                    {
                        let pp = to_page(p);
                        doc.finish_editing();
                        doc.popup_at = None;
                        doc.selection = selection::hit_char(doc.pdf.chars(i), pp[0], pp[1], 24.0)
                            .map(|c| Selection {
                                page: i,
                                anchor: c,
                                head: c,
                            });
                    }
                    if resp.dragged()
                        && let (Some(p), Some(sel)) =
                            (resp.interact_pointer_pos(), doc.selection.as_mut())
                        && sel.page == i
                    {
                        let pp = to_page(p);
                        if let Some(c) =
                            selection::hit_char(doc.pdf.chars(i), pp[0], pp[1], f32::INFINITY)
                        {
                            sel.head = c;
                        }
                        // Keep scrolling while dragging near the edge of the view.
                        ui.scroll_to_rect(Rect::from_center_size(p, Vec2::splat(40.0)), None);
                    }
                    if resp.drag_stopped()
                        && let (Some(sel), Some(p)) = (doc.selection, resp.interact_pointer_pos())
                    {
                        let (mut s, mut e) = sel.range();
                        if phone {
                            // Fingers are blunt: take whole words.
                            (s, e) = selection::whole_words(doc.pdf.chars(i), s, e);
                            doc.selection = Some(Selection {
                                page: i,
                                anchor: s,
                                head: e - 1,
                            });
                        }
                        let text = selection::text_for_range(doc.pdf.chars(i), s, e);
                        if text.trim().is_empty() {
                            doc.selection = None;
                        } else if tool == Tool::Cursor {
                            // Just selected, ready to copy (or to mark by
                            // picking a highlight tool next).
                            doc.last_text = Some(text);
                            if tools.bar {
                                doc.popup_at = Some(selbar::BarAt {
                                    page: Some(i),
                                    at: to_page(p),
                                });
                            }
                        } else {
                            // Marked straight away in the wheel's colour and
                            // style; the text stays ready to copy.
                            doc.last_text = Some(text);
                            add_highlight(doc, tools.ink, text_style(tool), tools.merge);
                        }
                    }
                    if resp.clicked()
                        && let Some(p) = resp.interact_pointer_pos()
                    {
                        let pp = to_page(p);
                        doc.selection = None;
                        doc.popup_at = None;
                        // A text box or sticky note opens for typing.
                        if let Some((id, false)) = hover_mark.clone() {
                            doc.start_editing(id);
                        } else {
                            doc.finish_editing();
                            let hit = doc.state.hit_test(i, pp[0], pp[1]).map(|e| e.id.clone());
                            if hit.is_none() && !resp.double_clicked() {
                                doc.follow(&ctx, i, pp);
                            }
                            doc.scroll_notes_to_active = hit.is_some();
                            doc.active = hit.clone();
                            if tools.bar
                                && let Some(id) = hit
                            {
                                doc.open_bar_on(&id, i, pp);
                            }
                        }
                        // A double-click selects a word.
                        if tools.bar
                            && resp.double_clicked()
                            && let Some(c) =
                                selection::hit_char(doc.pdf.chars(i), pp[0], pp[1], 6.0)
                        {
                            let chars = doc.pdf.chars(i);
                            let (s, e) = selection::whole_words(chars, c, c + 1);
                            let text = selection::text_for_range(chars, s, e);
                            if e > s && !text.trim().is_empty() {
                                doc.last_text = Some(text);
                                doc.selection = Some(Selection {
                                    page: i,
                                    anchor: s,
                                    head: e - 1,
                                });
                                doc.popup_at = Some(selbar::BarAt {
                                    page: Some(i),
                                    at: pp,
                                });
                            }
                        }
                    }
                }
                Tool::Pen => {
                    if resp.hovered() {
                        ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
                    }
                    if resp.drag_started()
                        && let Some(p) = press
                    {
                        doc.finish_editing();
                        doc.stroke = Some((i, vec![to_page(p)]));
                    }
                    if resp.dragged()
                        && let (Some(p), Some((sp, pts))) =
                            (resp.interact_pointer_pos(), doc.stroke.as_mut())
                        && *sp == i
                    {
                        let (pw, ph) = doc.pdf.page_sizes[i];
                        let pp = to_page(p);
                        pts.push([pp[0].clamp(0.0, pw), pp[1].clamp(0.0, ph)]);
                    }
                    if resp.drag_stopped()
                        && let Some((sp, pts)) = doc.stroke.take()
                    {
                        let points = model::thin_points(&pts, 0.8);
                        if !points.is_empty() {
                            doc.checkpoint();
                            doc.state.marks.push(Mark {
                                id: model::new_id(),
                                page: sp,
                                colour: tools.ink.accent_rgb(),
                                kind: MarkKind::Ink {
                                    points,
                                    width: PEN_WIDTH,
                                },
                                created_at: model::now_string(),
                            });
                            doc.mark_dirty();
                        }
                    }
                    if resp.clicked()
                        && let Some(p) = resp.interact_pointer_pos()
                    {
                        // A tap draws a dot.
                        doc.finish_editing();
                        doc.checkpoint();
                        doc.state.marks.push(Mark {
                            id: model::new_id(),
                            page: i,
                            colour: tools.ink.accent_rgb(),
                            kind: MarkKind::Ink {
                                points: vec![to_page(p)],
                                width: PEN_WIDTH,
                            },
                            created_at: model::now_string(),
                        });
                        doc.mark_dirty();
                    }
                }
                Tool::TextBox | Tool::Sticky => {
                    let want_sticky = tool == Tool::Sticky;
                    let movable = |state: &DocState, id: &str| {
                        state.marks.iter().any(|m| {
                            m.id == id
                                && matches!(
                                    (&m.kind, want_sticky),
                                    (MarkKind::TextBox { .. }, false)
                                        | (MarkKind::Sticky { .. }, true)
                                )
                        })
                    };
                    let over = hover_mark
                        .as_ref()
                        .is_some_and(|(id, _)| movable(&doc.state, id));
                    if resp.hovered() {
                        ctx.set_cursor_icon(if over {
                            egui::CursorIcon::Grab
                        } else if want_sticky {
                            egui::CursorIcon::Cell
                        } else {
                            egui::CursorIcon::Text
                        });
                    }
                    // Drag a box or note to move it.
                    if resp.drag_started()
                        && let Some(p) = press
                    {
                        let pp = to_page(p);
                        let grabbed = doc
                            .state
                            .hit_mark(i, pp[0], pp[1], 3.0)
                            .filter(|m| movable(&doc.state, &m.id))
                            .map(|m| {
                                let origin = match &m.kind {
                                    MarkKind::TextBox { rect: r, .. }
                                    | MarkKind::Sticker { rect: r, .. } => [r.x, r.y],
                                    MarkKind::Sticky { x, y, .. } => [*x, *y],
                                    MarkKind::Ink { .. } => [0.0, 0.0],
                                };
                                (m.id.clone(), [pp[0] - origin[0], pp[1] - origin[1]])
                            });
                        if let Some(g) = grabbed {
                            doc.checkpoint();
                            doc.moving = Some(g);
                        }
                    }
                    if resp.dragged()
                        && let (Some(p), Some((id, grab))) =
                            (resp.interact_pointer_pos(), doc.moving.clone())
                    {
                        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
                        let pp = to_page(p);
                        let (pw, ph) = doc.pdf.page_sizes[i];
                        if let Some(m) = doc.state.find_mark_mut(&id) {
                            let nx = (pp[0] - grab[0]).clamp(0.0, (pw - 10.0).max(0.0));
                            let ny = (pp[1] - grab[1]).clamp(0.0, (ph - 10.0).max(0.0));
                            match &mut m.kind {
                                MarkKind::TextBox { rect: r, .. }
                                | MarkKind::Sticker { rect: r, .. } => {
                                    r.x = nx;
                                    r.y = ny;
                                }
                                MarkKind::Sticky { x, y, .. } => {
                                    *x = nx;
                                    *y = ny;
                                }
                                MarkKind::Ink { .. } => {}
                            }
                        }
                        doc.mark_dirty();
                    }
                    if resp.drag_stopped() {
                        doc.moving = None;
                    }
                    if resp.clicked()
                        && let Some(p) = resp.interact_pointer_pos()
                    {
                        let pp = to_page(p);
                        if let Some((id, _)) = hover_mark.clone().filter(|(_, ink)| !ink) {
                            // Open an existing text box or note.
                            doc.start_editing(id);
                        } else if doc.editing.is_some() {
                            // A click outside just stops typing.
                            doc.finish_editing();
                        } else if want_sticky {
                            doc.add_sticky(i, pp, tools.ink);
                        } else {
                            doc.checkpoint();
                            let at = [pp[0], pp[1] - TEXT_SIZE * 0.7];
                            let id = doc.add_text_box(i, at, String::new(), tools.ink);
                            doc.editing = Some(id);
                            doc.focus_editor = true;
                        }
                    }
                }
                Tool::Eraser => {
                    if resp.hovered() {
                        ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
                    }
                    let slop = 4.0 / zoom;
                    if resp.drag_started() {
                        doc.finish_editing();
                        doc.checkpoint();
                        doc.erased = false;
                        if let Some(p) = press {
                            let pp = to_page(p);
                            doc.erased |= doc.erase_at(i, pp[0], pp[1], slop);
                        }
                    }
                    if resp.dragged()
                        && let Some(p) = resp.interact_pointer_pos()
                    {
                        let pp = to_page(p);
                        doc.erased |= doc.erase_at(i, pp[0], pp[1], slop);
                    }
                    if resp.drag_stopped() && !doc.erased {
                        doc.drop_checkpoint();
                    }
                    if resp.clicked()
                        && let Some(p) = resp.interact_pointer_pos()
                    {
                        doc.finish_editing();
                        doc.checkpoint();
                        let pp = to_page(p);
                        if !doc.erase_at(i, pp[0], pp[1], slop) {
                            doc.drop_checkpoint();
                        }
                    }
                }
            }
        }

        // Screenshot box being dragged.
        if let Some(Snip {
            drag: Some((a, b)), ..
        }) = doc.snip.clone()
        {
            let r = Rect::from_two_pos(a, b);
            let p = ui.painter();
            p.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(37, 99, 235, 30));
            p.rect_stroke(r, 0.0, Stroke::new(1.5, BLUE), egui::StrokeKind::Middle);
        }
    });

    doc.last_view = Some((zoom, out.state.clamped_offset(), out.inner_rect));

    if rendered_this_frame > 0 {
        ctx.request_repaint();
    }

    doc.view = out.inner_rect;

    // Drop textures far away from the view to save memory.
    let view = out.state.clamped_offset().y..out.state.clamped_offset().y + out.inner_rect.height();
    doc.textures.retain(|i, _| {
        let top = tops[*i];
        let bottom = top + sizes[*i].y;
        bottom > view.start - 3000.0 && top < view.end + 3000.0
    });

    if !tools.hide_overlays
        && let Some((id, at)) = sticky_editor
    {
        sticky_note_editor(&ctx, doc, &id, at);
    }
    snipped
}

/// A sticky note's icon: a square note with a folded corner and lines.
fn paint_sticky(painter: &egui::Painter, r: Rect, colour: Color32, open: bool) {
    let fold = r.width() * 0.3;
    painter.rect_filled(
        r.translate(Vec2::new(1.0, 2.0)),
        2.0,
        Color32::from_black_alpha(50),
    );
    let body = vec![
        r.left_top(),
        r.right_top(),
        Pos2::new(r.right(), r.bottom() - fold),
        Pos2::new(r.right() - fold, r.bottom()),
        r.left_bottom(),
    ];
    let edge = if open {
        Stroke::new(2.0, BLUE)
    } else {
        Stroke::new(1.0, Color32::from_black_alpha(90))
    };
    painter.add(Shape::convex_polygon(body, colour, edge));
    painter.add(Shape::convex_polygon(
        vec![
            Pos2::new(r.right(), r.bottom() - fold),
            Pos2::new(r.right() - fold, r.bottom() - fold),
            Pos2::new(r.right() - fold, r.bottom()),
        ],
        colour.gamma_multiply(0.75),
        Stroke::new(1.0, Color32::from_black_alpha(90)),
    ));
    for k in 0..3 {
        let y = r.top() + r.height() * (0.25 + 0.18 * k as f32);
        let x1 = if k == 2 {
            r.right() - fold - 2.0
        } else {
            r.right() - r.width() * 0.18
        };
        painter.line_segment(
            [Pos2::new(r.left() + r.width() * 0.18, y), Pos2::new(x1, y)],
            Stroke::new((r.height() * 0.05).max(1.0), Color32::from_black_alpha(110)),
        );
    }
}

/// The open sticky note: a small card next to its icon to type in.
fn sticky_note_editor(ctx: &egui::Context, doc: &mut OpenDoc, id: &str, at: Pos2) {
    let Some(idx) = doc.state.marks.iter().position(|m| m.id == id) else {
        return;
    };
    let colour = doc.state.marks[idx].colour;
    let focus = std::mem::take(&mut doc.focus_editor);
    let mut delete = false;
    let mut done = false;
    let mut changed = false;
    egui::Area::new(Id::unique(("sticky-editor", id)))
        .order(egui::Order::Foreground)
        .fixed_pos(at + Vec2::new(8.0, 0.0))
        .constrain(true)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .fill(rgb(colour))
                .show(ui, |ui| {
                    ui.set_width(300.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Sticky note").strong().color(Color32::BLACK));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.small_button("Done").clicked() {
                                done = true;
                            }
                            if bin_button(ui, "Delete this sticky note").clicked() {
                                delete = true;
                            }
                        });
                    });
                    if let MarkKind::Sticky {
                        text,
                        font,
                        font_size,
                        ..
                    } = &mut doc.state.marks[idx].kind
                    {
                        // Font, size, headings, bold… as in notes and text
                        // boxes, on a light strip so it reads on any colour.
                        let te_id = Id::unique(("sticky-text", id));
                        let mut refocus = None;
                        egui::Frame::NONE
                            .fill(Color32::from_white_alpha(170))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin::same(4))
                            .show(ui, |ui| {
                                ui.visuals_mut().override_text_color = Some(Color32::BLACK);
                                let (f0, s0) = (font.clone(), *font_size);
                                refocus =
                                    format_bar(ui, id, text, te_id, font, font_size, &TEXT_SIZES);
                                changed |= refocus.is_some() || f0 != *font || s0 != *font_size;
                            });
                        let look = rich::Look {
                            hide_marks: false,
                            font: font.clone(),
                            size: *font_size,
                            text: Color32::BLACK,
                            strong: Color32::BLACK,
                            faint: Color32::from_black_alpha(110),
                            accent: Color32::from_rgb(0x1d, 0x5b, 0xd8),
                            highlight: Color32::from_rgba_unmultiplied(255, 220, 0, 150),
                        };
                        let mut layouter =
                            |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap: f32| {
                                let mut job = rich::layout(buf.as_str(), &look);
                                job.wrap.max_width = wrap;
                                ui.fonts_mut(|f| f.layout_job(job))
                            };
                        let out = TextEdit::multiline(text)
                            .id(te_id)
                            .hint_text("Write a note…")
                            .font(FontId::new(*font_size, font.family(false)))
                            .desired_rows(4)
                            .desired_width(f32::INFINITY)
                            .text_color(Color32::BLACK)
                            .background_color(Color32::from_white_alpha(150))
                            .layouter(&mut layouter)
                            .show(ui);
                        if focus {
                            out.response.request_focus();
                        }
                        if let Some((x, y)) = refocus {
                            let mut st = out.state.clone();
                            st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                                egui::text::CCursor::new(x),
                                egui::text::CCursor::new(y),
                            )));
                            st.store(ui.ctx(), te_id);
                            ui.memory_mut(|m| m.request_focus(te_id));
                        }
                        changed |= out.response.changed();
                    }
                });
        });
    if changed {
        doc.mark_dirty();
    }
    if delete {
        doc.state.remove(id);
        doc.editing = None;
        doc.mark_dirty();
    } else if done {
        doc.finish_editing();
    }
}

fn add_highlight(doc: &mut OpenDoc, ink: Ink, style: Style, merge: bool) {
    let Some(sel) = doc.selection.take() else {
        return;
    };
    doc.popup_at = None;
    let (s, e) = sel.range();
    let chars = doc.pdf.chars(sel.page);
    // Store the text as one line: PDF line breaks are layout, not content.
    let text = selection::text_for_range(chars, s, e)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let rects = selection::rects_for_range(chars, s, e);
    if text.is_empty() || rects.is_empty() {
        return;
    }
    let now = model::now_string();
    let segment = Segment {
        id: model::new_id(),
        page: sel.page,
        text,
        char_start: s,
        char_end: e,
        rects,
        created_at: now.clone(),
    };
    let target = if merge {
        doc.active.clone().or_else(|| doc.last_created.clone())
    } else {
        None
    };
    doc.checkpoint();
    let id = doc
        .state
        .add_highlight(segment, ink, style, target.as_deref(), &now);
    doc.last_created = Some(id.clone());
    doc.active = Some(id);
    doc.scroll_notes_to_active = true;
    doc.mark_dirty();
}

/// The formatting bar for rich text (notes and text boxes): font, size,
/// paragraph style, bold, italic, underline, highlight and lists. Edits
/// `text` around the selection of the text box `te_id`; returns the
/// selection to put back when something changed.
fn format_bar(
    ui: &mut egui::Ui,
    salt: &str,
    text: &mut String,
    te_id: Id,
    font: &mut rich::NoteFont,
    size: &mut f32,
    sizes: &[(&str, f32)],
) -> Option<(usize, usize)> {
    let state = egui::text_edit::TextEditState::load(ui.ctx(), te_id).unwrap_or_default();
    let (ca, cb) = state
        .cursor
        .char_range()
        .map(|r| (r.secondary.index.0, r.primary.index.0))
        .unwrap_or_else(|| {
            let n = text.chars().count();
            (n, n)
        });
    let (lo, hi) = (ca.min(cb), ca.max(cb));
    let mut new_sel: Option<(usize, usize)> = None;
    let moved = |d: isize| {
        let mv = |c: usize| (c as isize + d).max(0) as usize;
        Some((mv(lo), mv(hi)))
    };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.spacing_mut().button_padding = Vec2::new(6.0, 2.0);
        egui::ComboBox::from_id_salt(("fmt-font", salt))
            .selected_text(font.label().to_string())
            .width(112.0)
            .height(420.0)
            .show_ui(ui, |ui| {
                let mut header = None;
                for c in rich::choices() {
                    let group = if c.bundled {
                        "Included"
                    } else {
                        "On this computer"
                    };
                    if header != Some(group) {
                        if header.is_some() {
                            ui.separator();
                        }
                        ui.weak(group);
                        header = Some(group);
                    }
                    let f = rich::NoteFont(c.key.to_string());
                    let label = RichText::new(c.label).family(f.family(false)).size(15.0);
                    ui.selectable_value(font, f, label);
                }
            })
            .response
            .on_hover_text("Font");
        let size_name = sizes
            .iter()
            .find(|(_, v)| (*v - *size).abs() < 0.1)
            .map_or_else(|| format!("{size:.0}"), |(n, _)| n.to_string());
        egui::ComboBox::from_id_salt(("fmt-size", salt))
            .selected_text(size_name)
            .width(66.0)
            .height(420.0)
            .show_ui(ui, |ui| {
                for (n, v) in sizes {
                    ui.selectable_value(size, *v, *n);
                }
            })
            .response
            .on_hover_text("Text size");
        // The line the cursor is on.
        let line_start = rich::line_start(text, lo);
        let line: String = text
            .chars()
            .skip(line_start)
            .take_while(|c| *c != '\n')
            .collect();
        let current = Block::of_line(&line).0;
        let mut block = current;
        egui::ComboBox::from_id_salt(("fmt-block", salt))
            .selected_text(block.label())
            .width(96.0)
            .show_ui(ui, |ui| {
                for b in Block::ALL {
                    ui.selectable_value(&mut block, b, b.label());
                }
            });
        if block != current {
            new_sel = moved(rich::set_block(text, lo, hi, block));
        }
        let fmt_button = |ui: &mut egui::Ui, label: RichText, hint: &str| {
            ui.add(egui::Button::new(label).min_size(Vec2::new(24.0, 0.0)))
                .on_hover_text(hint)
                .clicked()
        };
        let mut mark = None;
        if fmt_button(ui, RichText::new("B").strong(), "Bold (wraps in **)") {
            mark = Some("**");
        }
        if fmt_button(ui, RichText::new("I").italics(), "Italic (wraps in *)") {
            mark = Some("*");
        }
        if fmt_button(
            ui,
            RichText::new("U").underline(),
            "Underline (wraps in ++)",
        ) {
            mark = Some("++");
        }
        if fmt_button(
            ui,
            RichText::new("H")
                .background_color(Color32::from_rgba_unmultiplied(255, 214, 0, 140))
                .color(Color32::BLACK),
            "Highlight (wraps in ==)",
        ) {
            mark = Some("==");
        }
        if let Some(m) = mark {
            new_sel = Some(rich::toggle_mark(text, lo, hi, m));
        }
        // Lists: one menu for bullets, dashes and numbers.
        let current = rich::List::of_line(&line);
        let mut list = current;
        egui::ComboBox::from_id_salt(("fmt-list", salt))
            .selected_text(list.map_or("List", |l| l.label()))
            .width(92.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut list, None, "No list");
                for l in rich::List::ALL {
                    ui.selectable_value(&mut list, Some(l), l.label());
                }
            })
            .response
            .on_hover_text("Bullets, dashes or a numbered list");
        if list != current {
            new_sel = moved(rich::set_list(text, lo, hi, list));
        }
    });
    new_sel
}

// ----- notes panel ---------------------------------------------------------

/// What the notes panel shows about Notion.
#[derive(Clone, Copy, Default)]
struct NotionButtons {
    sending: bool,
    /// This PDF has a page in Notion already.
    has_page: bool,
}

fn notes_panel(
    ui: &mut egui::Ui,
    doc: &mut OpenDoc,
    fmt: &mut (rich::NoteFont, f32),
    diagram_open: Option<&str>,
    notion: NotionButtons,
    links: &mut side::LinksUi,
    notice: &mut Option<String>,
) -> Option<NotesRequest> {
    let line = match doc.state.excerpts.len() {
        0 => "None yet".to_string(),
        n => format!("{n} so far"),
    };
    banner::show(ui, banner::Banner::Notes, &line);
    if doc.state.excerpts.is_empty() {
        ui.add_space(12.0);
        ui.weak(
            "Select text on a page, then pick a colour to highlight or underline it. \
             Your note for each one appears here and saves as you type. \
             A screenshot from the wheel also becomes a note, with the picture in it.",
        );
        return None;
    }
    let mut request = None;
    let image_dir = doc.image_dir.clone();
    // Export, always in reach at the bottom of the notes.
    egui::Panel::bottom("notes-export")
        .frame(egui::Frame::NONE.inner_margin(Margin::symmetric(0, 8)))
        .show_separator_line(false)
        .show(ui, |ui| {
            if let Some(f) = ui.style_mut().text_styles.get_mut(&egui::TextStyle::Button) {
                f.size = 12.0;
            }
            // One row of short names on an upright phone.
            let short = phone::narrow(ui.available_width());
            let say = |long: &'static str, brief: &'static str| if short { brief } else { long };
            let files = |ui: &mut egui::Ui, request: &mut Option<NotesRequest>| {
                if ui
                    .button(say("⬆ Export notes", "⬆ Export"))
                    .on_hover_text("Save all notes as a Markdown file")
                    .clicked()
                {
                    *request = Some(NotesRequest::ExportMarkdown);
                }
                if ui
                    .button(say("Save PDF with marks", "Save PDF"))
                    .on_hover_text("Save a copy of the PDF with your highlights and notes in it")
                    .clicked()
                {
                    *request = Some(NotesRequest::SavePdf);
                }
            };
            let to_notion = |ui: &mut egui::Ui, request: &mut Option<NotesRequest>| {
                let label = if notion.sending {
                    say("Sending to Notion…", "Sending…")
                } else {
                    say("Send to Notion", "Notion")
                };
                let send = ui.add_enabled(
                    !notion.sending,
                    egui::Button::new(egui::RichText::new(format!("N  {label}")).strong()),
                );
                if send
                    .on_hover_text(
                        "Make a Notion page with every highlight, note, picture and \
                         marked page, formatted. Sending again replaces it.",
                    )
                    .clicked()
                {
                    *request = Some(NotesRequest::SendToNotion);
                }
                if notion.has_page && ui.button(say("Open in Notion ↗", "Open ↗")).clicked() {
                    *request = Some(NotesRequest::OpenInNotion);
                }
            };
            let cards = |ui: &mut egui::Ui, request: &mut Option<NotesRequest>| {
                if ui
                    .button(say("Flashcards", "Cards"))
                    .on_hover_text("Go through your highlights with the key words hidden")
                    .clicked()
                {
                    *request = Some(NotesRequest::Flashcards);
                }
            };
            if short {
                ui.horizontal_wrapped(|ui| {
                    files(ui, &mut request);
                    to_notion(ui, &mut request);
                    cards(ui, &mut request);
                });
            } else {
                ui.horizontal_wrapped(|ui| files(ui, &mut request));
                ui.horizontal_wrapped(|ui| {
                    to_notion(ui, &mut request);
                    cards(ui, &mut request);
                });
            }
        });

    let mut delete: Option<String> = None;
    let mut goto: Option<(String, usize)> = None;
    let mut clip: Option<(String, bool)> = None;
    let mut changed = false;
    // The notes before this frame's change, for Undo.
    let mut before: Option<DocState> = None;
    let snapshot = doc.state.clone();
    let scroll_to_active = std::mem::take(&mut doc.scroll_notes_to_active);
    let dark = ui.visuals().dark_mode;

    ScrollArea::vertical()
        .id_salt("notes")
        .auto_shrink(false)
        .show(ui, |ui| {
            for id in doc.state.sorted_ids() {
                let is_active = doc.active.as_deref() == Some(id.as_str());
                let Some(ex) = doc.state.find_mut(&id) else {
                    continue;
                };
                let ink = ex.ink();
                let accent = label_colour(ink, ui.visuals().dark_mode);
                let frame = egui::Frame::NONE
                    .fill(glass::inner_fill(dark, is_active))
                    .corner_radius(CornerRadius::same(glass::card_radius()))
                    .shadow(glass::card_shadow())
                    .stroke(if is_active {
                        Stroke::new(glass::card_active_width(), accent)
                    } else {
                        glass::rim(dark)
                    })
                    .inner_margin(Margin {
                        left: 14,
                        right: 10,
                        top: 8,
                        bottom: 8,
                    });
                let card = frame.show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let mut choice = ex.priority;
                        let label = match ex.priority {
                            Some(p) => p.short(),
                            None => "–",
                        };
                        egui::ComboBox::from_id_salt(("prio", &id))
                            .selected_text(
                                RichText::new(label)
                                    .color(accent)
                                    .font(glass::semibold(12.0)),
                            )
                            .width(52.0)
                            .show_ui(ui, |ui| {
                                for opt in Priority::ALL {
                                    ui.selectable_value(
                                        &mut choice,
                                        Some(opt),
                                        RichText::new(opt.short())
                                            .color(label_colour(opt.into(), ui.visuals().dark_mode))
                                            .strong(),
                                    );
                                }
                                ui.selectable_value(&mut choice, None, "None");
                            })
                            .response
                            .on_hover_text("Priority");
                        if choice != ex.priority {
                            before.get_or_insert_with(|| snapshot.clone());
                            match choice {
                                Some(p) => ex.set_ink(Ink::Priority(p)),
                                // Keep the colour it has, without a priority.
                                None => ex.set_ink(Ink::Custom(ink.fill_rgb())),
                            }
                            ex.updated_at = model::now_string();
                            changed = true;
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if bin_button(ui, "Delete this mark and its note").clicked() {
                                delete = Some(id.clone());
                            }
                            // (On the chosen note it is under the text.)
                            if !is_active
                                && !ex.links.is_empty()
                                && side::clip_button(ui, ex.links.len(), false).clicked()
                            {
                                clip = Some((id.clone(), true));
                            }
                        });
                    });
                    let mut quote = ex.merged_text();
                    // Just the text (not "Underline ·" and so on).
                    if quote.is_empty() {
                        quote = ex.style.label().to_string();
                    }
                    // The whole highlighted text; past QUOTE_LINES lines it
                    // folds, with an arrow to open it all.
                    let open_id = Id::unique("note-quote-open").with(&id);
                    let open = ui
                        .ctx()
                        .data(|d| d.get_temp::<bool>(open_id).unwrap_or(false));
                    let font = FontId::proportional(QUOTE_SIZE);
                    let width = ui.available_width();
                    let cut = ui.fonts_mut(|f| {
                        let g = f.layout(quote.clone(), font, Color32::WHITE, width);
                        fold_point(&g, QUOTE_LINES)
                    });
                    let shown = match cut {
                        Some(n) if !open => {
                            let head: String = quote.chars().take(n).collect();
                            format!("{}…", head.trim_end())
                        }
                        _ => quote.clone(),
                    };
                    let quote_label = egui::Label::new(
                        RichText::new(shown)
                            .size(QUOTE_SIZE)
                            .italics()
                            .color(ui.visuals().weak_text_color()),
                    )
                    .sense(Sense::click());
                    if ui
                        .add(quote_label)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Go to this on the page")
                        .clicked()
                    {
                        goto = Some((id.clone(), ex.first_page()));
                    }
                    if cut.is_some() {
                        let (arrow, tip) = if open {
                            ("▴ Show less", "Fold the text again")
                        } else {
                            ("▾ Show all", "Show the whole highlighted text")
                        };
                        if ui
                            .add(
                                egui::Label::new(
                                    RichText::new(arrow).size(12.0).color(accent).strong(),
                                )
                                .sense(Sense::click()),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(tip)
                            .clicked()
                        {
                            ui.ctx().data_mut(|d| d.insert_temp(open_id, !open));
                        }
                    }
                    ui.add_space(2.0);
                    // Pictures in the note.
                    let mut remove_pic = None;
                    for (k, name) in ex.images.iter().enumerate() {
                        let tex = doc.pictures.entry(name.clone()).or_insert_with(|| {
                            image_dir
                                .as_ref()
                                .and_then(|d| load_picture(ui.ctx(), &d.join(name)))
                        });
                        let Some(tex) = tex else {
                            ui.weak("(picture missing)");
                            continue;
                        };
                        let size = tex.resolution_vec2();
                        let w = ui.available_width().min(size.x);
                        let h = (size.y * w / size.x.max(1.0)).min(320.0);
                        let w = size.x * h / size.y.max(1.0);
                        let resp = ui
                            .add(
                                egui::Image::new((tex.id(), Vec2::new(w, h)))
                                    .corner_radius(4)
                                    .sense(Sense::click()),
                            )
                            .on_hover_text("Right-click to save or remove");
                        resp.context_menu(|ui| {
                            if ui.button("Save picture…").clicked() {
                                request = Some(NotesRequest::SavePicture(name.clone()));
                                ui.close();
                            }
                            if ui.button("Remove from note").clicked() {
                                remove_pic = Some(k);
                                ui.close();
                            }
                        });
                        ui.add_space(4.0);
                    }
                    if let Some(k) = remove_pic {
                        before.get_or_insert_with(|| snapshot.clone());
                        ex.images.remove(k);
                        ex.updated_at = model::now_string();
                        changed = true;
                    }
                    // The note's diagram: its picture, or a line saying it
                    // is open in the diagram panel.
                    if diagram_open == Some(id.as_str()) {
                        ui.label(
                            RichText::new("Drawing in the diagram panel")
                                .color(accent)
                                .strong(),
                        );
                        ui.add_space(4.0);
                    } else if let Some(d) = &ex.diagram {
                        let tex = d.preview.as_ref().and_then(|name| {
                            doc.pictures
                                .entry(name.clone())
                                .or_insert_with(|| {
                                    image_dir
                                        .as_ref()
                                        .and_then(|dir| load_picture(ui.ctx(), &dir.join(name)))
                                })
                                .clone()
                        });
                        let resp = match tex {
                            Some(tex) => {
                                let size = tex.resolution_vec2() / 2.0;
                                let w = ui.available_width().min(size.x);
                                let h = (size.y * w / size.x.max(1.0)).min(360.0);
                                let w = size.x * h / size.y.max(1.0);
                                // On a white card, so dark lines show in dark mode.
                                let (rect, resp) = ui.allocate_exact_size(
                                    Vec2::new(ui.available_width(), h + 12.0),
                                    Sense::click(),
                                );
                                let card = Rect::from_center_size(
                                    rect.center(),
                                    Vec2::new(w + 12.0, h + 12.0),
                                );
                                ui.painter().rect_filled(card, 6.0, Color32::WHITE);
                                ui.painter().image(
                                    tex.id(),
                                    Rect::from_center_size(rect.center(), Vec2::new(w, h)),
                                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                    Color32::WHITE,
                                );
                                if resp.hovered() {
                                    ui.painter().rect_stroke(
                                        card,
                                        6.0,
                                        Stroke::new(2.0, accent),
                                        egui::StrokeKind::Outside,
                                    );
                                }
                                resp
                            }
                            None => ui.add(
                                egui::Label::new(
                                    RichText::new("Diagram (empty) · open").color(accent),
                                )
                                .sense(Sense::click()),
                            ),
                        };
                        let resp = resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Click to edit the diagram; right-click for more");
                        if resp.clicked() {
                            request = Some(NotesRequest::Diagram(id.clone()));
                        }
                        let preview = d.preview.clone();
                        resp.context_menu(|ui| {
                            if ui.button("Edit diagram").clicked() {
                                request = Some(NotesRequest::Diagram(id.clone()));
                                ui.close();
                            }
                            if let Some(name) = &preview
                                && ui.button("Save picture…").clicked()
                            {
                                request = Some(NotesRequest::SavePicture(name.clone()));
                                ui.close();
                            }
                            if ui.button("Remove diagram").clicked() {
                                request = Some(NotesRequest::RemoveDiagram(id.clone()));
                                ui.close();
                            }
                        });
                        ui.add_space(4.0);
                    }
                    // The note box starts three lines tall and grows with its
                    // text; edits save automatically.
                    let te_id = Id::unique(("note-edit", &id));
                    // After a formatting button: the selection to put back,
                    // with the keyboard back in the note.
                    let mut refocus: Option<(usize, usize)> = None;
                    // Formatting bar for the selected note.
                    if is_active {
                        let new_sel = format_bar(
                            ui,
                            &id,
                            &mut ex.note,
                            te_id,
                            &mut fmt.0,
                            &mut fmt.1,
                            &rich::SIZES,
                        );
                        if new_sel.is_some() {
                            before.get_or_insert_with(|| snapshot.clone());
                            ex.updated_at = model::now_string();
                            changed = true;
                            refocus = new_sel;
                        }
                    }
                    // Always keep two empty lines below the text, so the
                    // box grows as soon as you start a new line.
                    let rows_id = Id::unique(("note-rows", &id));
                    let rows: usize = ui.data(|d| d.get_temp(rows_id)).unwrap_or(1);
                    let look = rich::Look {
                        hide_marks: false,
                        font: fmt.0.clone(),
                        size: fmt.1,
                        text: ui.visuals().text_color(),
                        strong: ui.visuals().strong_text_color(),
                        faint: ui.visuals().weak_text_color().gamma_multiply(0.7),
                        accent,
                        highlight: if dark {
                            Color32::from_rgba_unmultiplied(255, 200, 0, 90)
                        } else {
                            Color32::from_rgba_unmultiplied(255, 220, 0, 150)
                        },
                    };
                    let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap: f32| {
                        let mut job = rich::layout(buf.as_str(), &look);
                        job.wrap.max_width = wrap;
                        ui.fonts_mut(|f| f.layout_job(job))
                    };
                    let breaks_before = ex.note.matches('\n').count();
                    let out = TextEdit::multiline(&mut ex.note)
                        .id(te_id)
                        .hint_text("Add a note…")
                        .font(FontId::new(fmt.1, fmt.0.family(false)))
                        .desired_rows(note_rows(rows))
                        .desired_width(f32::INFINITY)
                        .layouter(&mut layouter)
                        .show(ui);
                    if let Some((x, y)) = refocus {
                        let mut st = out.state.clone();
                        st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                            egui::text::CCursor::new(x),
                            egui::text::CCursor::new(y),
                        )));
                        st.store(ui.ctx(), te_id);
                        ui.memory_mut(|m| m.request_focus(te_id));
                    }
                    let now_rows = out.galley.rows.len().max(1);
                    if now_rows != rows {
                        ui.data_mut(|d| d.insert_temp(rows_id, now_rows));
                        ui.ctx().request_repaint();
                    }
                    let r = out.response;
                    if r.gained_focus() {
                        // One undo step for each round of typing in a note.
                        before.get_or_insert_with(|| snapshot.clone());
                        goto = goto.take().or(Some((id.clone(), usize::MAX)));
                    }
                    if r.changed() {
                        // Enter in a list starts the next item.
                        // (one more line break than before)
                        if ex.note.matches('\n').count() == breaks_before + 1
                            && let Some(c) = out.cursor_range.map(|c| c.primary.index.0)
                        {
                            let ls = rich::line_start(&ex.note, c);
                            let nls = rich::continue_list(&mut ex.note, ls);
                            let nc = (c as isize + nls as isize - ls as isize).max(0) as usize;
                            if nc != c {
                                let mut st = out.state.clone();
                                st.cursor.set_char_range(Some(egui::text::CCursorRange::one(
                                    egui::text::CCursor::new(nc),
                                )));
                                st.store(ui.ctx(), te_id);
                            }
                        }
                        ex.updated_at = model::now_string();
                        changed = true;
                    }
                    if is_active {
                        ui.horizontal(|ui| {
                            if camera_button(ui).clicked() {
                                request = Some(NotesRequest::Screenshot(id.clone()));
                            }
                            let tip = if ex.diagram.is_some() {
                                "Edit this note's diagram (draw.io)"
                            } else {
                                "Draw a diagram for this note (draw.io)"
                            };
                            if icon_button(ui, crate::icons::DIAGRAM, "◇", 2)
                                .on_hover_text(tip)
                                .clicked()
                            {
                                request = Some(NotesRequest::Diagram(id.clone()));
                            }
                            let open = links.is_open(&id);
                            if side::clip_button(ui, ex.links.len(), open).clicked() {
                                clip = Some((id.clone(), !ex.links.is_empty()));
                            }
                            if let Some(what) = clips::insert_button(ui) {
                                request = Some(NotesRequest::Insert(id.clone(), what));
                            }
                        });
                        if links.is_open(&id) {
                            match side::links_box(ui, &ex.links, links) {
                                Some(side::LinkChange::Add(l)) => {
                                    before.get_or_insert_with(|| snapshot.clone());
                                    ex.links.push(l);
                                    ex.updated_at = model::now_string();
                                    changed = true;
                                }
                                Some(side::LinkChange::Remove(k)) => {
                                    before.get_or_insert_with(|| snapshot.clone());
                                    ex.links.remove(k);
                                    ex.updated_at = model::now_string();
                                    changed = true;
                                    *notice = Some("Link removed. Undo brings it back.".into());
                                }
                                None => {}
                            }
                        }
                    }
                });
                // Accent bar just inside the card's left edge, kept clear of
                // its rounded corners.
                let r = card.response.rect;
                let shows = r.intersect(ui.clip_rect());
                if shows.is_positive() {
                    doc.card_rects.push((id.clone(), shows));
                }
                ui.painter().rect_filled(
                    Rect::from_min_max(
                        Pos2::new(r.min.x + 5.0, r.min.y + 14.0),
                        Pos2::new(r.min.x + 9.0, (r.max.y - 14.0).max(r.min.y + 18.0)),
                    ),
                    CornerRadius::same(2),
                    accent,
                );
                if is_active && scroll_to_active {
                    // (A tall one to its end, where new things go.)
                    let tall = r.height() > ui.clip_rect().height();
                    let align = if tall { Align::Max } else { Align::Center };
                    card.response.scroll_to_me(Some(align));
                }
                ui.add_space(6.0);
            }
        });

    if let Some((id, page)) = goto {
        if page != usize::MAX {
            doc.show_note(&id, page);
            // It is in view already: it was just clicked.
            doc.scroll_notes_to_active = false;
        }
        doc.active = Some(id);
    }
    if let Some((id, has_links)) = clip {
        links.toggle(&id, has_links);
        doc.active = Some(id);
    }
    if let Some(id) = delete {
        before.get_or_insert_with(|| snapshot.clone());
        doc.state.remove(&id);
        if doc.active.as_deref() == Some(id.as_str()) {
            doc.active = None;
        }
        if doc.last_created.as_deref() == Some(id.as_str()) {
            doc.last_created = None;
        }
        changed = true;
    }
    if let Some(b) = before {
        push_undo(&mut doc.undo, &mut doc.redo, b);
    }
    if changed {
        doc.mark_dirty();
    }
    request
}

// ----- helpers -------------------------------------------------------------

/// Height of a note box, in lines, for a note that takes `rows` lines:
/// three at least, and always two empty lines below the text.
fn note_rows(rows: usize) -> usize {
    (rows + 2).max(3)
}

/// Loads the background picture, scaled down to at most 2560 pixels across.
fn load_background(ctx: &egui::Context, path: &Path) -> Option<egui::TextureHandle> {
    let img = image::open(path).ok()?;
    let img = if img.width().max(img.height()) > 2560 {
        img.resize(2560, 2560, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let img = img.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let colour = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture("background", colour, egui::TextureOptions::LINEAR))
}

/// Loads a PNG from the note pictures folder as a texture.
fn load_picture(ctx: &egui::Context, path: &Path) -> Option<egui::TextureHandle> {
    let img = image::open(path).ok()?;
    // (A larger one than the graphics chip takes would stop the app.)
    let most = ctx.input(|i| i.max_texture_side).min(8192) as u32;
    let img = if img.width().max(img.height()) > most {
        img.resize(most, most, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let img = img.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let colour = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(ctx.load_texture(path.to_string_lossy(), colour, egui::TextureOptions::LINEAR))
}

/// A small bin icon button for deleting.
fn bin_button(ui: &mut egui::Ui, tip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(28.0, 24.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let hovered = resp.hovered();
        if hovered {
            p.rect_filled(rect, 7.0, ui.visuals().widgets.hovered.weak_bg_fill);
        }
        let colour = if hovered {
            Color32::from_rgb(0xe1, 0x1d, 0x2e)
        } else {
            ui.visuals().weak_text_color()
        };
        let s = if resp.is_pointer_button_down_on() {
            15.0
        } else {
            18.0
        };
        if !crate::icons::paint(p, crate::icons::TRASH, rect.center(), s, colour) {
            p.text(
                rect.center(),
                Align2::CENTER_CENTER,
                "🗑",
                FontId::proportional(14.0),
                colour,
            );
        }
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tip)
}

/// A small camera icon button (no words) that starts a screenshot for a note.
fn camera_button(ui: &mut egui::Ui) -> egui::Response {
    icon_button(ui, crate::icons::CAMERA, "📷", 1)
        .on_hover_text("Add a screenshot: drag a box over the page; the picture goes in this note")
}

/// A small icon button (no words) on a note card.
fn icon_button(
    ui: &mut egui::Ui,
    svg: &'static str,
    fallback: &str,
    tone: usize,
) -> egui::Response {
    let size = Vec2::new(34.0, 26.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let dark = ui.visuals().dark_mode;
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        let hovered = resp.hovered();
        if hovered {
            p.rect_filled(rect, 7.0, ui.visuals().widgets.hovered.weak_bg_fill);
        }
        let colour = crate::icons::colour(tone, dark);
        let s = if resp.is_pointer_button_down_on() {
            18.0
        } else if hovered {
            22.0
        } else {
            20.0
        };
        if !crate::icons::paint(p, svg, rect.center(), s, colour) {
            p.text(
                rect.center(),
                Align2::CENTER_CENTER,
                fallback,
                FontId::proportional(16.0),
                colour,
            );
        }
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// What a click on a tray tile did.
enum TileClick {
    None,
    Pick,
    Star,
}

/// Adds `item` to the list, or takes it out if it is there.
fn toggle(list: &mut Vec<String>, item: &str) {
    if let Some(k) = list.iter().position(|x| x == item) {
        list.remove(k);
    } else {
        list.push(item.to_string());
    }
}

/// A sticker in the tray, with a star in its corner for favourites.
fn sticker_tile(ui: &mut egui::Ui, art: &str, size: Vec2, fav: bool) -> TileClick {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if !ui.is_rect_visible(rect) {
        return TileClick::None;
    }
    let p = ui.painter();
    let hovered = resp.hovered();
    if hovered {
        p.rect_filled(
            rect.shrink(1.0),
            8.0,
            ui.visuals().widgets.hovered.weak_bg_fill,
        );
    }
    let pad = if hovered { 5.0 } else { 7.0 };
    crate::stickers::paint(p, art, rect.shrink(pad), 1.0);
    let star = Rect::from_min_size(rect.right_top() + Vec2::new(-16.0, 1.0), Vec2::splat(15.0));
    let over_star = resp
        .hover_pos()
        .is_some_and(|q| star.expand(2.0).contains(q));
    if fav || hovered {
        p.text(
            star.center(),
            Align2::CENTER_CENTER,
            if fav { "★" } else { "☆" },
            FontId::proportional(if over_star { 15.0 } else { 13.0 }),
            if fav {
                Color32::from_rgb(0xf5, 0xb3, 0x00)
            } else {
                ui.visuals().weak_text_color()
            },
        );
    }
    let resp = resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(if over_star {
            if fav {
                "Take off the wheel".to_string()
            } else {
                "Put on the wheel (favourite)".to_string()
            }
        } else {
            crate::stickers::label(art)
        });
    if resp.clicked() {
        if over_star {
            TileClick::Star
        } else {
            TileClick::Pick
        }
    } else {
        TileClick::None
    }
}

/// Highlighted text in a note shows this many lines before it folds.
const QUOTE_LINES: usize = 8;
/// Its text is smaller than your own.
const QUOTE_SIZE: f32 = 12.0;

/// Where to fold laid-out text after `lines` lines: the number of
/// characters in those lines, or `None` if it fits.
fn fold_point(g: &egui::Galley, lines: usize) -> Option<usize> {
    if g.rows.len() <= lines {
        return None;
    }
    Some(
        g.rows[..lines]
            .iter()
            .map(|r| r.char_count_including_newline().0)
            .sum(),
    )
}

fn truncate(s: &str, max_chars: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let cut: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{}…", cut.trim_end())
    }
}

fn sanitize_file_name(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " -_.()".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let cleaned = cleaned.trim().trim_matches('.').to_string();
    if cleaned.is_empty() {
        "MarkitPDF".into()
    } else {
        truncate(&cleaned, 80)
    }
}

#[cfg(test)]
mod tests {
    use super::note_rows;

    #[test]
    fn note_box_grows_from_the_second_line() {
        assert_eq!(note_rows(1), 3);
        assert_eq!(note_rows(2), 4);
        assert_eq!(note_rows(5), 7);
    }

    use super::*;

    #[test]
    fn truncate_counts_characters_not_bytes() {
        assert_eq!(truncate("héllo wörld", 20), "héllo wörld");
        assert_eq!(truncate("héllo wörld", 6), "héllo…");
    }

    #[test]
    fn file_names_are_safe_on_windows_and_mac() {
        assert_eq!(sanitize_file_name("a/b:c*?"), "a_b_c__");
        assert_eq!(sanitize_file_name("..."), "MarkitPDF");
    }

    #[test]
    fn wavy_line_spans_the_width() {
        let pts = wavy_points(10.0, 50.0, 100.0, 2.0, 8.0);
        assert_eq!(pts.first().unwrap().x, 10.0);
        assert!((pts.last().unwrap().x - 50.0).abs() < 1e-3);
        assert!(pts.iter().all(|p| (p.y - 100.0).abs() <= 2.0 + 1e-3));
        assert!(pts.iter().any(|p| p.y > 101.5) && pts.iter().any(|p| p.y < 98.5));
    }

    #[test]
    fn undo_history_is_capped_and_new_changes_clear_redo() {
        let (mut undo, mut redo) = (Vec::new(), vec![DocState::new()]);
        for _ in 0..MAX_UNDO + 5 {
            push_undo(&mut undo, &mut redo, DocState::new());
        }
        assert_eq!(undo.len(), MAX_UNDO);
        assert!(redo.is_empty());
    }
}
