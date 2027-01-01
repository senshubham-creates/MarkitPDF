//! The bar that opens over selected text, for using the app without the
//! wheel: every tool in one row, or your own tools with the rest in an
//! upper part behind an arrow.

use super::*;
use crate::icons;
use crate::model::Excerpt;
use crate::store::{BarStyle, BarTool, WheelStyle};

/// Where the bar opens: a point on a page (it moves with the page), or in
/// the window when `page` is `None`.
#[derive(Clone, Copy, Debug)]
pub(super) struct BarAt {
    pub page: Option<usize>,
    pub at: [f32; 2],
}

#[derive(Default)]
pub(super) struct SelBar {
    /// The upper part is open.
    up: bool,
    /// Moving tools in and out of the bar.
    editing: bool,
    /// More colours are open.
    colours: bool,
    /// Its size last frame, to tell whether it fits above the text.
    size: Vec2,
    /// How wide the row was; the upper part is as wide.
    row: f32,
    /// It was under the text last frame.
    below: bool,
}

impl BarTool {
    pub fn label(self) -> &'static str {
        match self {
            BarTool::Colours => "Colours",
            BarTool::Highlight => "Highlight",
            BarTool::Underline => "Underline",
            BarTool::Wavy => "Wavy line",
            BarTool::Merge => "Merge",
            BarTool::Copy => "Copy",
            BarTool::Google => "Google",
            BarTool::Claude => "Claude",
            BarTool::Sticky => "Sticky note",
            BarTool::Text => "Text box",
            BarTool::Pen => "Pen",
            BarTool::Eraser => "Eraser",
            BarTool::Stickers => "Stickers",
            BarTool::Screenshot => "Screenshot",
            BarTool::Paste => "Paste",
            BarTool::Undo => "Undo",
            BarTool::Redo => "Redo",
            BarTool::Menu => "Menu",
        }
    }

    fn tip(self) -> &'static str {
        match self {
            BarTool::Merge => "Merge with the last highlight",
            BarTool::Google => "Search Google",
            BarTool::Claude => "Ask Claude",
            t => t.label(),
        }
    }

    /// Only works with text selected.
    fn needs_text(self) -> bool {
        matches!(
            self,
            BarTool::Highlight
                | BarTool::Underline
                | BarTool::Wavy
                | BarTool::Merge
                | BarTool::Copy
                | BarTool::Google
                | BarTool::Claude
        )
    }

    fn icon(self, dark: bool) -> (&'static str, Color32) {
        let tool = |t, n| (icons::tool_svg(t), icons::colour(n, dark));
        let button = |b, n| (icons::button_svg(b), icons::colour(n, dark));
        // Rose 0, blue 1, amber 2, so that no two beside each other match.
        match self {
            // (Drawn as four dots.)
            BarTool::Colours => ("", icons::colour(1, dark)),
            BarTool::Highlight => tool(Tool::Highlight, 1),
            BarTool::Underline => tool(Tool::Underline, 2),
            BarTool::Wavy => tool(Tool::Wavy, 0),
            BarTool::Merge => button(Button::Merge, 2),
            BarTool::Copy => button(Button::Copy, 1),
            BarTool::Google => (
                icons::button_svg(Button::Google),
                icons::button_colour(Button::Google, dark),
            ),
            BarTool::Claude => (
                icons::button_svg(Button::Claude),
                icons::button_colour(Button::Claude, dark),
            ),
            BarTool::Sticky => tool(Tool::Sticky, 0),
            BarTool::Text => tool(Tool::TextBox, 2),
            BarTool::Pen => tool(Tool::Pen, 1),
            BarTool::Eraser => tool(Tool::Eraser, 1),
            BarTool::Stickers => button(Button::Stickers, 0),
            BarTool::Screenshot => button(Button::Screenshot, 1),
            BarTool::Paste => button(Button::Paste, 2),
            BarTool::Undo => button(Button::Undo, 1),
            BarTool::Redo => button(Button::Redo, 2),
            BarTool::Menu => button(Button::Menu, 0),
        }
    }
}

/// What was pressed on the bar.
enum Press {
    Tool(BarTool),
    Ink(Ink),
    Colours,
    Up,
    Edit,
    StartOver,
    /// Put a tool in the bar, before this one or at the end.
    Put(BarTool, Option<BarTool>),
    /// Take a tool out of the bar.
    Take(BarTool),
}

const B: f32 = 38.0;
const CHIP: f32 = 35.0;

/// What the rows need to draw themselves.
struct Look {
    has_text: bool,
    can_undo: bool,
    can_redo: bool,
    can_merge: bool,
    ink: Ink,
    editing: bool,
    colours: bool,
}

impl Look {
    fn enabled(&self, t: BarTool) -> bool {
        self.editing
            || match t {
                BarTool::Undo => self.can_undo,
                BarTool::Redo => self.can_redo,
                BarTool::Merge => self.has_text && self.can_merge,
                t => self.has_text || !t.needs_text(),
            }
    }
}

impl OpenDoc {
    /// Where a bar spot is in the window now, and how high the text there
    /// is: (x, top, bottom). `None` when it has scrolled out of view.
    fn bar_spot(&mut self, b: BarAt) -> Option<(f32, f32, f32)> {
        let Some(page) = b.page else {
            return Some((b.at[0], b.at[1], b.at[1]));
        };
        let (_, rect) = self.page_rects.iter().copied().find(|(p, _)| *p == page)?;
        let scale = rect.width() / self.pdf.page_sizes[page].0;
        let x = rect.left() + b.at[0] * scale;
        let (mut top, mut bottom) = (b.at[1], b.at[1]);
        if let Some(sel) = self.selection.filter(|s| s.page == page) {
            let (s, e) = sel.range();
            let rects = selection::rects_for_range(self.pdf.chars(page), s, e);
            let first = rects.iter().map(|r| r.y).fold(f32::INFINITY, f32::min);
            let last = rects.iter().map(|r| r.y + r.h).fold(0.0, f32::max);
            // Over the first line, unless that is far from the mouse.
            let line = rects
                .iter()
                .find(|r| (r.y - 3.0..=r.y + r.h + 3.0).contains(&b.at[1]));
            let near = |y: f32| (y - b.at[1]).abs() * scale < 180.0;
            if first.is_finite() {
                top = if near(first) {
                    first
                } else {
                    line.map_or(b.at[1] - 8.0, |r| r.y)
                };
                bottom = if near(last) {
                    last
                } else {
                    line.map_or(b.at[1] + 8.0, |r| r.y + r.h)
                };
            }
        }
        let (top, bottom) = (rect.top() + top * scale, rect.top() + bottom * scale);
        (bottom > self.view.top() && top < self.view.bottom()).then_some((x, top, bottom))
    }

    /// The mark on exactly the selected text, if there is one.
    fn mark_on_selection(&self) -> Option<String> {
        let sel = self.selection?;
        let (s, e) = sel.range();
        let on = |x: &Excerpt| {
            x.segments
                .iter()
                .any(|g| g.page == sel.page && g.char_start == s && g.char_end == e)
        };
        let active = self.active.as_deref().and_then(|id| self.state.find(id));
        active
            .filter(|x| on(x))
            .or_else(|| self.state.excerpts.iter().find(|x| on(x)))
            .map(|x| x.id.clone())
    }

    /// Marks the selected text, or changes the mark that is on it.
    fn mark_selection(&mut self, ink: Ink, style: Style) {
        let Some(id) = self.mark_on_selection() else {
            add_highlight(self, ink, style, false);
            return;
        };
        if let Some(x) = self.state.find(&id)
            && (x.ink() != ink || x.style != style)
        {
            self.checkpoint();
            if let Some(x) = self.state.find_mut(&id) {
                x.set_ink(ink);
                x.style = style;
                x.updated_at = model::now_string();
            }
            self.mark_dirty();
        }
        self.selection = None;
        self.popup_at = None;
        self.last_created = Some(id.clone());
        self.active = Some(id);
    }

    /// The highlight that Merge adds the selected text to.
    fn merge_target(&self) -> Option<(String, Ink, Style)> {
        let on = self.mark_on_selection();
        [&self.active, &self.last_created]
            .into_iter()
            .flatten()
            .filter(|id| Some(*id) != on.as_ref())
            .find_map(|id| self.state.find(id))
            .or_else(|| {
                self.state
                    .excerpts
                    .iter()
                    .filter(|x| Some(&x.id) != on.as_ref())
                    .max_by(|a, b| a.created_at.cmp(&b.created_at))
            })
            .filter(|x| x.style != Style::Area)
            .map(|x| (x.id.clone(), x.ink(), x.style))
    }

    /// Opens the bar on a mark that was clicked, with its text selected.
    pub(super) fn open_bar_on(&mut self, id: &str, page: usize, at: [f32; 2]) {
        let Some(seg) = self.state.find(id).and_then(|x| {
            x.segments.iter().filter(|s| s.page == page).find(|s| {
                s.rects.iter().any(|r| {
                    (r.x..=r.x + r.w).contains(&at[0])
                        && (r.y - 3.0..=r.y + r.h + 3.0).contains(&at[1])
                })
            })
        }) else {
            return;
        };
        let (s, e) = (seg.char_start, seg.char_end);
        if e <= s || e > self.pdf.chars(page).len() {
            return; // A screenshot, or another version of the file.
        }
        self.selection = Some(Selection {
            page,
            anchor: s,
            head: e - 1,
        });
        self.popup_at = Some(BarAt {
            page: Some(page),
            at,
        });
    }

    /// A new sticky note around a point, opened for typing.
    pub(super) fn add_sticky(&mut self, page: usize, at: [f32; 2], ink: Ink) {
        self.checkpoint();
        let id = model::new_id();
        let half = STICKY_SIZE / 2.0;
        self.state.marks.push(Mark {
            id: id.clone(),
            page,
            colour: ink.fill_rgb(),
            kind: MarkKind::Sticky {
                x: at[0] - half,
                y: at[1] - half,
                text: String::new(),
                font: Default::default(),
                font_size: 14.0,
            },
            created_at: model::now_string(),
        });
        self.mark_dirty();
        self.editing = Some(id);
        self.focus_editor = true;
    }
}

impl MarkitApp {
    /// "No wheel": tools open over the selected text instead.
    pub(super) fn no_wheel(&self) -> bool {
        self.settings.wheel_style == WheelStyle::None
    }

    /// Opens the bar at a point in the window (a right-click, or a long
    /// press), for the tools that need no text.
    pub(super) fn open_bar(&mut self, at: Pos2) {
        let Some(doc) = &mut self.doc else { return };
        self.menu_at = None;
        doc.finish_editing();
        doc.popup_at = Some(match doc.page_rects.iter().find(|(_, r)| r.contains(at)) {
            Some((p, r)) => {
                let v = (at - r.min) * (doc.pdf.page_sizes[*p].0 / r.width());
                BarAt {
                    page: Some(*p),
                    at: [v.x, v.y],
                }
            }
            None => BarAt {
                page: None,
                at: [at.x, at.y],
            },
        });
    }

    /// The bar and, while drawing, the pill that puts the pen down.
    pub(super) fn selection_bar(&mut self, ctx: &egui::Context) {
        if !matches!(self.shot, Shot::Idle) {
            return;
        }
        self.pen_pill(ctx);
        let Some(doc) = &mut self.doc else { return };
        let Some(at) = doc.popup_at else {
            self.bar.up &= self.bar.editing;
            self.bar.editing = false;
            self.bar.colours = false;
            return;
        };
        let Some((x, top, bottom)) = doc.bar_spot(at) else {
            return;
        };
        let look = Look {
            has_text: doc.selection.is_some(),
            can_undo: !doc.undo.is_empty(),
            can_redo: !doc.redo.is_empty(),
            can_merge: doc.merge_target().is_some(),
            ink: doc
                .mark_on_selection()
                .and_then(|id| doc.state.find(&id))
                .map_or(self.settings.ink, |x| x.ink()),
            editing: self.bar.editing,
            colours: self.bar.colours,
        };
        let view = doc.view;
        let mine = self.settings.bar == BarStyle::Mine;
        let tools = self.settings.bar_tools.clone();
        let bar = &mut self.bar;
        // Above the text, or under it where there is no room above.
        let gap = 12.0;
        // (It stays put while tools are moved about.)
        let fits_below = top - gap - bar.size.y < view.top()
            && view.bottom() - bottom > view.top().max(top) - view.top();
        let below = if bar.editing { bar.below } else { fits_below };
        bar.below = below;
        let (pivot, pos) = if doc.selection.is_none() {
            // Opened at the pointer: about a centimetre from it, below and
            // to the right, or on the other side where there is no room.
            let size = bar.size;
            let (right, down) = (
                x + 28.0 + size.x <= view.right(),
                top + 28.0 + size.y <= view.bottom(),
            );
            let pick = |on: bool, a, b| if on { a } else { b };
            (
                Align2([
                    pick(right, Align::Min, Align::Max),
                    pick(down, Align::Min, Align::Max),
                ]),
                Pos2::new(
                    x + if right { 28.0 } else { -28.0 },
                    top + if down { 28.0 } else { -28.0 },
                ),
            )
        } else if below {
            (Align2::CENTER_TOP, Pos2::new(x, bottom + gap))
        } else {
            (Align2::CENTER_BOTTOM, Pos2::new(x, top - gap))
        };
        let room = view.intersect(ctx.content_rect()).shrink(6.0);
        let max_w = room.width();
        let mut press = None;
        let mut row_rect = Rect::NOTHING;
        let dark = ctx.global_style().visuals.dark_mode;
        let area = egui::Area::new(Id::unique("selection-bar"))
            .order(egui::Order::Foreground)
            .pivot(pivot)
            .fixed_pos(pos)
            .constrain_to(room)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(0.0, 6.0);
                ui.vertical_centered(|ui| {
                    let mut parts: Vec<u8> = vec![2];
                    if look.colours {
                        parts.insert(0, 1);
                    }
                    if mine && bar.up {
                        parts.insert(0, 0);
                    }
                    if below {
                        parts.reverse();
                    }
                    for part in parts {
                        match part {
                            0 => {
                                glass::bar_frame(dark, 14).show(ui, |ui| {
                                    upper(ui, &tools, &look, (max_w, bar.row), &mut press)
                                });
                            }
                            1 => {
                                glass::bar_frame(dark, 12)
                                    .show(ui, |ui| shades(ui, look.ink, &mut press));
                            }
                            _ => {
                                let groups: Vec<Vec<BarTool>> = if mine {
                                    vec![tools.clone()]
                                } else {
                                    BarTool::GROUPS.iter().map(|g| g.to_vec()).collect()
                                };
                                let r = glass::bar_frame(dark, 15).show(ui, |ui| {
                                    row(
                                        ui,
                                        &groups,
                                        mine.then_some(bar.up),
                                        &look,
                                        max_w,
                                        &mut press,
                                    )
                                });
                                row_rect = r.response.rect;
                            }
                        }
                    }
                });
            });
        bar.row = row_rect.width();
        bar.size = area.response.rect.size();
        // The little point towards the text.
        let edge = if below {
            row_rect.top()
        } else {
            row_rect.bottom()
        };
        let away = if below { -1.0 } else { 1.0 };
        let tip_x = x.clamp(
            row_rect.left() + 20.0,
            (row_rect.right() - 20.0).max(row_rect.left() + 20.0),
        );
        if doc.selection.is_some() && row_rect.is_finite() && (edge - pos.y).abs() < 3.0 {
            let (fill, rim) = glass::bar_colours(dark);
            let p = ctx.layer_painter(area.response.layer_id);
            let pts = [
                Pos2::new(tip_x - 7.0, edge - away * 1.2),
                Pos2::new(tip_x, edge + away * 6.5),
                Pos2::new(tip_x + 7.0, edge - away * 1.2),
            ];
            p.add(Shape::convex_polygon(pts.to_vec(), fill, Stroke::NONE));
            p.line_segment([pts[0], pts[1]], rim);
            p.line_segment([pts[1], pts[2]], rim);
        }
        if let Some(p) = press {
            self.bar_press(ctx, p, row_rect);
        }
    }

    fn bar_press(&mut self, ctx: &egui::Context, press: Press, row: Rect) {
        let tools = &mut self.settings.bar_tools;
        match press {
            Press::Colours => self.bar.colours = !self.bar.colours,
            Press::Up => {
                self.bar.up = !self.bar.up;
                self.bar.editing = false;
                self.bar.colours = false;
            }
            Press::Edit => {
                self.bar.editing = !self.bar.editing;
                self.bar.colours = false;
            }
            Press::StartOver => {
                *tools = BarTool::FIRST.to_vec();
                self.save_settings();
            }
            Press::Put(t, before) => {
                if before != Some(t) {
                    tools.retain(|x| *x != t);
                    let n = before
                        .and_then(|b| tools.iter().position(|x| *x == b))
                        .unwrap_or(tools.len());
                    tools.insert(n, t);
                    self.save_settings();
                }
            }
            Press::Take(t) => {
                tools.retain(|x| *x != t);
                self.save_settings();
            }
            Press::Ink(ink) => {
                self.settings.ink = ink;
                self.bar.colours = false;
                if let Some(doc) = &mut self.doc
                    && doc.selection.is_some()
                {
                    // Keep the style of a mark that is already there.
                    let style = doc
                        .mark_on_selection()
                        .and_then(|id| doc.state.find(&id))
                        .map_or(Style::Highlight, |x| x.style);
                    doc.mark_selection(ink, style);
                }
                self.save_settings();
            }
            Press::Tool(BarTool::Colours) => self.bar.colours = !self.bar.colours,
            Press::Tool(t) => self.bar_tool(ctx, t, row),
        }
    }

    fn bar_tool(&mut self, ctx: &egui::Context, t: BarTool, row: Rect) {
        let ink = self.settings.ink;
        let Some(doc) = &mut self.doc else { return };
        // Undo and Redo leave the bar open, to press again.
        match t {
            BarTool::Undo => return self.undo(),
            BarTool::Redo => return self.redo(),
            _ => {}
        }
        // The spot for a sticky note or text box: after the selected text,
        // or where the bar was opened.
        let at = doc.popup_at.and_then(|b| Some((b.page?, b.at)));
        let (page, at) = at
            .or(doc.view_center)
            .unwrap_or((doc.current_page, [72.0, 72.0]));
        let style = match t {
            BarTool::Underline => Some(Style::Underline),
            BarTool::Wavy => Some(Style::Wavy),
            BarTool::Highlight => Some(Style::Highlight),
            _ => None,
        };
        if let Some(style) = style {
            // A mark that is there keeps its colour.
            let ink = doc
                .mark_on_selection()
                .and_then(|id| doc.state.find(&id))
                .map_or(ink, |x| x.ink());
            doc.mark_selection(ink, style);
            return;
        }
        if t == BarTool::Merge {
            if let Some((id, ink, style)) = doc.merge_target() {
                doc.active = Some(id);
                add_highlight(doc, ink, style, true);
                self.status = Some(("Merged with the last highlight".into(), false));
            }
            return;
        }
        let button = match t {
            BarTool::Copy => Some(Button::Copy),
            BarTool::Google => Some(Button::Google),
            BarTool::Claude => Some(Button::Claude),
            BarTool::Screenshot => Some(Button::Screenshot),
            BarTool::Paste => Some(Button::Paste),
            _ => None,
        };
        if let Some(b) = button {
            self.press_button(ctx, b);
        }
        let Some(doc) = &mut self.doc else { return };
        doc.popup_at = None;
        if t != BarTool::Copy {
            doc.selection = None;
        }
        match t {
            BarTool::Sticky => doc.add_sticky(page, [at[0], at[1] + STICKY_SIZE], ink),
            BarTool::Text => {
                doc.checkpoint();
                let at = [at[0], at[1] - TEXT_SIZE * 0.7];
                let id = doc.add_text_box(page, at, String::new(), ink);
                doc.editing = Some(id);
                doc.focus_editor = true;
            }
            BarTool::Pen => self.set_tool(Tool::Pen),
            BarTool::Eraser => self.set_tool(Tool::Eraser),
            BarTool::Stickers => self.tray.open = true,
            BarTool::Menu => self.menu_at = Some(Pos2::new(row.center().x, row.top())),
            _ => {}
        }
    }

    /// With the pen or eraser in hand: its name, colours, and Done.
    fn pen_pill(&mut self, ctx: &egui::Context) {
        let tool = self.settings.tool;
        if is_text_tool(tool) {
            return;
        }
        let Some(doc) = &self.doc else { return };
        let dark = ctx.global_style().visuals.dark_mode;
        let mut done = ctx.input(|i| i.key_pressed(Key::Escape)) && doc.editing.is_none();
        let mut ink = None;
        egui::Area::new(Id::unique("pen-pill"))
            .order(egui::Order::Foreground)
            .pivot(Align2::CENTER_BOTTOM)
            .fixed_pos(Pos2::new(doc.view.center().x, doc.view.bottom() - 16.0))
            .constrain_to(ctx.content_rect())
            .show(ctx, |ui| {
                glass::bar_frame(dark, 15).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.set_min_height(B);
                        ui.add_space(6.0);
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
                        let c = icons::colour(1, dark);
                        icons::paint(ui.painter(), icons::tool_svg(tool), r.center(), 22.0, c);
                        ui.label(tool.label());
                        if tool != Tool::Eraser {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            for p in Priority::ALL {
                                if chip(ui, p.into(), self.settings.ink == p.into()).clicked() {
                                    ink = Some(Ink::from(p));
                                }
                            }
                            ui.add_space(6.0);
                        }
                        done |= ui.button("Done").clicked();
                        ui.add_space(4.0);
                    });
                });
            });
        if let Some(ink) = ink {
            self.settings.ink = ink;
            self.save_settings();
        }
        if done {
            self.set_tool(Tool::Cursor);
        }
    }
}

// ----- drawing -------------------------------------------------------------

fn focus_ring(ui: &egui::Ui, resp: &egui::Response, r: f32) {
    if resp.has_focus() {
        let blue = glass::accent(ui.visuals().dark_mode);
        ui.painter().rect_stroke(
            resp.rect,
            r,
            Stroke::new(2.0, blue),
            egui::StrokeKind::Inside,
        );
    }
}

/// A P1–P4 colour, always with its name on it.
fn chip(ui: &mut egui::Ui, ink: Ink, on: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(CHIP, B), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, ink.label()));
    let p = ui.painter();
    let accent = rgb(ink.accent_rgb());
    let r = if resp.hovered() { 15.5 } else { 14.5 };
    if on {
        p.circle_stroke(rect.center(), 17.5, Stroke::new(1.8, accent));
    }
    p.circle(
        rect.center(),
        r,
        rgb(ink.fill_rgb()),
        Stroke::new(1.0, accent),
    );
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        ink.short(),
        FontId::proportional(12.5),
        Color32::from_gray(20),
    );
    focus_ring(ui, &resp, 10.0);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(ink.label())
}

/// The rainbow disc that opens more colours.
fn rainbow(ui: &mut egui::Ui, open: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(CHIP + 2.0, B), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, "More colours"));
    let c = rect.center();
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(c, Color32::from_gray(245));
    const N: u32 = 36;
    for i in 0..=N {
        let a = i as f32 / N as f32;
        let col = rgb(wheel::hsl(a * 360.0, 0.75, 0.6));
        mesh.colored_vertex(c + Vec2::angled(a * std::f32::consts::TAU) * 14.5, col);
        if i > 0 {
            mesh.add_triangle(0, i, i + 1);
        }
    }
    ui.painter().add(Shape::mesh(mesh));
    let edge = ui.visuals().weak_text_color();
    let w = if open { 2.0 } else { 1.0 };
    ui.painter().circle_stroke(c, 14.5, Stroke::new(w, edge));
    focus_ring(ui, &resp, 10.0);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("More colours")
}

fn shades(ui: &mut egui::Ui, now: Ink, press: &mut Option<Press>) {
    ui.spacing_mut().item_spacing = Vec2::splat(4.0);
    for (s, l) in [(0.95, 0.82), (0.9, 0.7), (0.8, 0.56), (0.75, 0.42)] {
        ui.horizontal(|ui| {
            for k in 0..13 {
                let c = if k == 12 {
                    [(l * 255.0) as u8; 3]
                } else {
                    wheel::hsl(k as f32 * 30.0, s, l)
                };
                let ink = Ink::Custom(c);
                let (rect, resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                resp.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::Button, true, ink == now, ink.label())
                });
                let ring = if ink == now || resp.hovered() {
                    Stroke::new(2.0, ui.visuals().strong_text_color())
                } else {
                    Stroke::new(1.0, rgb(model::darken(c)))
                };
                ui.painter().circle(rect.center(), 10.5, rgb(c), ring);
                focus_ring(ui, &resp, 6.0);
                if resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(ink.label())
                    .clicked()
                {
                    *press = Some(Press::Ink(ink));
                }
            }
        });
    }
}

fn separator(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(11.0, B), Sense::hover());
    ui.painter().vline(
        r.center().x,
        r.center().y - 12.0..=r.center().y + 12.0,
        ui.visuals().widgets.noninteractive.bg_stroke,
    );
}

fn paint_icon(p: &egui::Painter, t: BarTool, c: Pos2, size: f32, dark: bool, fade: f32) {
    if t == BarTool::Colours {
        for (k, p4) in Priority::ALL.into_iter().enumerate() {
            let at = Vec2::new((k % 2) as f32 - 0.5, (k / 2) as f32 - 0.5) * size * 0.5;
            p.circle(
                c + at,
                size * 0.2,
                rgb(p4.fill_rgb()).gamma_multiply(fade),
                Stroke::new(1.0, rgb(p4.accent_rgb()).gamma_multiply(fade)),
            );
        }
        return;
    }
    let (svg, colour) = t.icon(dark);
    let mut p = p.clone();
    p.multiply_opacity(fade);
    icons::paint(&p, svg, c, size, colour);
}

/// One tool: an icon, with its name under it in the upper part. While
/// customising it can be pressed or dragged to the other part.
fn tool_button(
    ui: &mut egui::Ui,
    t: BarTool,
    size: Vec2,
    named: bool,
    look: &Look,
    press: &mut Option<Press>,
) {
    let on = look.enabled(t);
    let sense = match (on, look.editing) {
        (false, _) => Sense::hover(),
        (_, true) => Sense::click_and_drag(),
        _ => Sense::click(),
    };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, t.label()));
    let dark = ui.visuals().dark_mode;
    let fade = if on { 1.0 } else { 0.3 };
    let held = look.editing && resp.dragged();
    if on && resp.hovered() {
        ui.painter().rect_filled(
            rect.shrink(1.0),
            10.0,
            ui.visuals().widgets.hovered.weak_bg_fill,
        );
    }
    let c = if named {
        rect.center_top() + Vec2::new(0.0, 20.0)
    } else {
        rect.center()
    };
    let fade = if held { 0.25 } else { fade };
    paint_icon(ui.painter(), t, c, 23.0, dark, fade);
    if named {
        ui.painter().text(
            rect.center_bottom() - Vec2::new(0.0, 12.0),
            Align2::CENTER_CENTER,
            t.label(),
            FontId::proportional(12.5),
            ui.visuals().strong_text_color().gamma_multiply(fade),
        );
    }
    focus_ring(ui, &resp, 10.0);
    if look.editing {
        // A plus or minus on its corner.
        let b = c + Vec2::new(12.0, -11.0);
        let ink = ui.visuals().strong_text_color();
        let paper = glass::bar_colours(dark).0;
        ui.painter().circle_filled(b, 7.5, ink);
        let line = Stroke::new(1.6, paper);
        ui.painter().hline(b.x - 3.5..=b.x + 3.5, b.y, line);
        if named {
            ui.painter().vline(b.x, b.y - 3.5..=b.y + 3.5, line);
        }
        resp.dnd_set_drag_payload(t);
        if held && let Some(p) = ui.ctx().pointer_latest_pos() {
            let top = ui.ctx().layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                Id::unique("bar-drag"),
            ));
            paint_icon(&top, t, p, 27.0, dark, 1.0);
        }
        if let Some(over) = resp.dnd_hover_payload::<BarTool>()
            && !named
            && *over != t
        {
            let blue = Stroke::new(2.5, glass::accent(dark));
            ui.painter().vline(rect.left(), rect.y_range(), blue);
        }
        if let Some(d) = resp.dnd_release_payload::<BarTool>() {
            *press = Some(if named {
                Press::Take(*d)
            } else {
                Press::Put(*d, Some(t))
            });
        } else if resp.clicked() {
            *press = Some(if named {
                Press::Put(t, None)
            } else {
                Press::Take(t)
            });
        }
        resp.on_hover_cursor(egui::CursorIcon::Grab)
            .on_hover_text(if named {
                "Add to the bar"
            } else {
                "Take out of the bar"
            });
        return;
    }
    if resp.clicked() {
        *press = Some(Press::Tool(t));
    }
    if on {
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        if !named || t.tip() != t.label() {
            resp.on_hover_text(t.tip());
        }
    } else if t.needs_text() {
        resp.on_hover_text(format!("{} (select some text first)", t.tip()));
    }
}

fn colour_chips(ui: &mut egui::Ui, look: &Look, press: &mut Option<Press>) {
    for p in Priority::ALL {
        let ink = Ink::from(p);
        if chip(ui, ink, look.ink == ink).clicked() {
            *press = Some(Press::Ink(ink));
        }
    }
    if matches!(look.ink, Ink::Custom(_)) && chip(ui, look.ink, true).clicked() {
        *press = Some(Press::Ink(look.ink));
    }
    if rainbow(ui, look.colours).clicked() {
        *press = Some(Press::Colours);
    }
}

fn colours_width(look: &Look) -> f32 {
    let more = matches!(look.ink, Ink::Custom(_));
    CHIP * (if more { 6.0 } else { 5.0 }) + 2.0
}

/// The bar itself. `up` is whether the upper part is open (`None` for the
/// bar with every tool, which has none). Wraps where it doesn't fit.
fn row(
    ui: &mut egui::Ui,
    groups: &[Vec<BarTool>],
    up: Option<bool>,
    look: &Look,
    max_w: f32,
    press: &mut Option<Press>,
) {
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    let width = |t: BarTool| {
        if t == BarTool::Colours && !look.editing {
            colours_width(look)
        } else {
            B
        }
    };
    // Break into lines first, so the bar is only as wide as it has to be.
    let max_w = max_w - 16.0;
    let mut lines: Vec<Vec<Option<BarTool>>> = vec![Vec::new()];
    let mut x = 0.0;
    for (n, group) in groups.iter().enumerate() {
        for (k, t) in group.iter().enumerate() {
            let gap = if n > 0 && k == 0 { 11.0 } else { 0.0 };
            let w = width(*t);
            if x > 0.0 && x + gap + w > max_w {
                lines.push(Vec::new());
                x = 0.0;
            } else if gap > 0.0 && x > 0.0 {
                lines.last_mut().unwrap().push(None);
                x += gap;
            }
            lines.last_mut().unwrap().push(Some(*t));
            x += w;
        }
    }
    if up.is_some() && x + 11.0 + B > max_w {
        lines.push(Vec::new());
    }
    let last = lines.len() - 1;
    for (n, line) in lines.iter().enumerate() {
        ui.horizontal(|ui| {
            for t in line {
                match t {
                    None => separator(ui),
                    Some(BarTool::Colours) if !look.editing => colour_chips(ui, look, press),
                    Some(t) => tool_button(ui, *t, Vec2::splat(B), false, look, press),
                }
            }
            let Some(open) = up.filter(|_| n == last) else {
                return;
            };
            if !line.is_empty() {
                separator(ui);
            }
            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(B), Sense::click());
            let tip = if open { "Close" } else { "More tools" };
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, tip));
            if resp.hovered() {
                let fill = ui.visuals().widgets.hovered.weak_bg_fill;
                ui.painter().rect_filled(rect.shrink(1.0), 10.0, fill);
            }
            let svg = if open { icons::DOWN } else { icons::UP };
            let ink = ui.visuals().strong_text_color();
            icons::paint(ui.painter(), svg, rect.center(), 16.0, ink);
            focus_ring(ui, &resp, 10.0);
            if let Some(d) = resp.dnd_release_payload::<BarTool>() {
                *press = Some(Press::Put(*d, None));
            }
            if resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(tip)
                .clicked()
            {
                *press = Some(Press::Up);
            }
        });
    }
}

/// The upper part: every tool that is not in the bar, with its name.
fn upper(
    ui: &mut egui::Ui,
    mine: &[BarTool],
    look: &Look,
    (max_w, row_w): (f32, f32),
    press: &mut Option<Press>,
) {
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    let rest: Vec<BarTool> = BarTool::GROUPS
        .iter()
        .flat_map(|g| g.iter().copied())
        .filter(|t| !mine.contains(t))
        .collect();
    // As wide as the bar, when that gives the names room.
    let width = row_w.max(426.0).min(max_w) - 16.0;
    let cols = ((width / 68.0).floor() as usize).clamp(3, 7);
    let cell = width / cols as f32;
    ui.set_width(width);
    if rest.is_empty() {
        ui.add_space(8.0);
        ui.weak("Every tool is in your bar.");
        ui.add_space(8.0);
    }
    for line in rest.chunks(cols) {
        ui.horizontal(|ui| {
            for t in line {
                tool_button(ui, *t, Vec2::new(cell, 62.0), true, look, press);
            }
        });
    }
    ui.add_space(4.0);
    let (line, _) = ui.allocate_exact_size(Vec2::new(width, 1.0), Sense::hover());
    ui.painter().hline(
        line.x_range(),
        line.center().y,
        ui.visuals().widgets.noninteractive.bg_stroke,
    );
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.add_space(4.0);
        if look.editing {
            ui.label("Press or drag a tool to move it.");
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(4.0);
            if look.editing {
                if ui.button("Done").clicked() {
                    *press = Some(Press::Edit);
                }
                if ui.button("Start over").clicked() {
                    *press = Some(Press::StartOver);
                }
            } else if ui.button("Customise").clicked() {
                *press = Some(Press::Edit);
            }
        });
    });
}
