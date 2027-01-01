//! Fingers on an iPad: the same screens and tools as on a computer, used by
//! touch. It is always held sideways, so nothing needs a narrower layout.
//!
//! Set `MARKITPDF_IPAD=1210x834` when running on a computer to try it in a
//! window of that size (an 11-inch iPad Pro); the mouse is then one finger.

use std::sync::OnceLock;

use eframe::egui::{Context, Event, Pos2, Rect, Vec2};

/// Size from `MARKITPDF_IPAD`, to try the iPad version on a computer.
pub fn preview() -> Option<Vec2> {
    let v = std::env::var("MARKITPDF_IPAD").ok()?;
    let (w, h) = v.split_once('x')?;
    Some(Vec2::new(w.parse().ok()?, h.parse().ok()?))
}

/// Whether fingers do the work: on an iPad, or a preview of one.
pub fn is_touch() -> bool {
    static TOUCH: OnceLock<bool> = OnceLock::new();
    *TOUCH.get_or_init(|| cfg!(target_os = "ios") || preview().is_some())
}

/// In a preview, leaves out what an iPad's status bar (top) and home line
/// (bottom) take; a real one reports that itself.
pub fn clear_area(mut window: Rect) -> Rect {
    if preview().is_some() {
        window.min.y += 24.0;
        window.max.y -= 20.0;
    }
    window
}

/// Whether the iPad's own keyboard covers much of the screen.
pub fn keyboard_up(ctx: &Context) -> bool {
    is_touch() && clear_area(ctx.content_rect()).height() < 600.0
}

/// `touch` on an iPad, else `computer`: for words like "tap" and "click".
pub fn say<'a>(computer: &'a str, touch: &'a str) -> &'a str {
    if is_touch() { touch } else { computer }
}

/// What the fingers on the pages are doing, from the first one down until
/// the last one is up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Touch {
    #[default]
    Idle,
    /// One finger using the tool (marking, drawing, moving a sticker).
    Tool,
    /// One finger scrolling.
    Scroll,
    /// Two fingers scrolling and zooming.
    Pinch,
}

/// What one finger does when it starts to move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drag {
    /// Always the tool: pen, eraser, screenshot, or something grabbed.
    Tool,
    /// Marks text when it moves along the lines, else scrolls.
    Text,
    /// Always scrolls.
    Scroll,
}

/// Decides what a finger that has moved by `moved` is doing.
pub fn decide(drag: Drag, moved: Vec2) -> Touch {
    // Held still: a long press, not a drag.
    if moved.length() < 3.0 {
        return Touch::Scroll;
    }
    match drag {
        Drag::Tool => Touch::Tool,
        Drag::Text if moved.x.abs() > moved.y.abs() => Touch::Tool,
        Drag::Text | Drag::Scroll => Touch::Scroll,
    }
}

/// The scroll offset that keeps the same spot of the page under the fingers.
/// `spot` is that spot in the new layout, `finger` where it is in the view.
pub fn keep_under(spot: Pos2, finger: Vec2) -> Vec2 {
    (spot.to_vec2() - finger).max(Vec2::ZERO)
}

/// Speed left `dt` seconds after a flick; stops when it is slow.
pub fn coast(speed: Vec2, dt: f32) -> Vec2 {
    let v = speed * (-3.2 * dt).exp();
    if v.length() < 20.0 { Vec2::ZERO } else { v }
}

/// Finger events, handed to the app the way a mouse would send them.
///
/// A finger lands and presses in one go, and is gone the moment it lifts.
/// Much of the app looks at what is under the pointer first, so the landing
/// gets a frame of its own before the press, the press one before the lift,
/// and the lift one before the pointer goes.
#[derive(Default)]
pub struct Fingers {
    waiting: Vec<Event>,
    here: bool,
}

impl Fingers {
    /// Takes the events that just came in, and leaves those for this frame.
    /// True if some are waiting for the next one.
    pub fn step(&mut self, events: &mut Vec<Event>) -> bool {
        let mut all = std::mem::take(&mut self.waiting);
        all.append(events);
        let was_here = self.here;
        let (mut pressed_now, mut lifted) = (false, false);
        let split = all.iter().position(|e| match e {
            Event::PointerButton { pressed: true, .. } => {
                pressed_now = true;
                !was_here || lifted
            }
            Event::PointerButton { pressed: false, .. } => {
                lifted = true;
                pressed_now
            }
            Event::PointerGone => lifted,
            _ => false,
        });
        self.waiting = all.split_off(split.unwrap_or(all.len()));
        for e in &all {
            match e {
                Event::PointerMoved(_) => self.here = true,
                Event::PointerGone => self.here = false,
                _ => {}
            }
        }
        // A press with no move before it must not wait for ever.
        self.here |= matches!(self.waiting.first(), Some(Event::PointerButton { .. }));
        *events = all;
        !self.waiting.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn along_the_lines_marks_and_up_or_down_scrolls() {
        assert_eq!(decide(Drag::Text, Vec2::new(9.0, 2.0)), Touch::Tool);
        assert_eq!(decide(Drag::Text, Vec2::new(-9.0, 2.0)), Touch::Tool);
        assert_eq!(decide(Drag::Text, Vec2::new(2.0, 9.0)), Touch::Scroll);
        assert_eq!(decide(Drag::Tool, Vec2::new(2.0, 9.0)), Touch::Tool);
        assert_eq!(decide(Drag::Scroll, Vec2::new(9.0, 0.0)), Touch::Scroll);
    }

    #[test]
    fn a_long_press_marks_nothing() {
        for d in [Drag::Tool, Drag::Text, Drag::Scroll] {
            assert_eq!(decide(d, Vec2::new(1.0, 1.0)), Touch::Scroll);
        }
    }

    #[test]
    fn a_flick_slows_down_and_stops() {
        let mut v = Vec2::new(0.0, 2000.0);
        let mut frames = 0;
        while v != Vec2::ZERO {
            let next = coast(v, 1.0 / 60.0);
            assert!(next.length() < v.length());
            v = next;
            frames += 1;
        }
        assert!((60..240).contains(&frames), "{frames} frames");
    }

    #[test]
    fn pinching_keeps_the_page_under_the_fingers() {
        let off = keep_under(Pos2::new(300.0, 900.0), Vec2::new(100.0, 400.0));
        assert_eq!(off, Vec2::new(200.0, 500.0));
        assert_eq!(keep_under(Pos2::ZERO, Vec2::splat(50.0)), Vec2::ZERO);
    }

    #[test]
    fn a_tap_becomes_hover_press_and_lift() {
        use eframe::egui::{Modifiers, PointerButton};
        let at = Pos2::new(5.0, 5.0);
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::default(),
        };
        let mut fingers = Fingers::default();
        let mut events = vec![
            Event::PointerMoved(at),
            button(true),
            button(false),
            Event::PointerGone,
        ];
        assert!(fingers.step(&mut events));
        assert_eq!(events, [Event::PointerMoved(at)]);
        let mut events = vec![];
        assert!(fingers.step(&mut events));
        assert_eq!(events, [button(true)]);
        let mut events = vec![];
        assert!(fingers.step(&mut events));
        assert_eq!(events, [button(false)]);
        let mut events = vec![];
        assert!(!fingers.step(&mut events));
        assert_eq!(events, [Event::PointerGone]);
    }
}
