//! `pointerdown`, `pointermove`, `pointerup` and `pointercancel` from a mouse
//! (LLP 1271.005 D12).
use super::*;
use crate::keys::Held;
use crate::paint::{Corner, Target};
use exact_core_engine::{PointerHandlers, PointerSample};
use exact_plan::EventKind;

/// How far the pointer moves before a press becomes a drag, in layout pixels.
pub const DRAG: f32 = 4.;

/// The primary button while the pointer moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Up,
    Down,
    /// Down, and the pointer has been more than [`DRAG`] away from the press.
    Dragged,
    /// Other buttons held during the move, including the primary button if down.
    Chord {
        buttons: u8,
        dragged: bool,
    },
}

impl Button {
    pub fn with_buttons(self, other: u8) -> Self {
        if other == 0 {
            return self;
        }
        Self::Chord {
            buttons: self.buttons() | other,
            dragged: self.dragged(),
        }
    }

    fn buttons(self) -> u8 {
        match self {
            Self::Up => 0,
            Self::Down | Self::Dragged => 1,
            Self::Chord { buttons, .. } => buttons,
        }
    }

    pub(super) fn dragged(self) -> bool {
        matches!(self, Self::Dragged | Self::Chord { dragged: true, .. })
    }
}

#[derive(Default)]
pub(super) struct Mouse {
    tracking: Tracking,
    /// Where the last move was. Windows repeats a move when a window under the pointer changes.
    last: Option<(f32, f32)>,
    pub(super) pan: Option<Box<super::pan::Pan>>,
}

#[derive(Clone, Copy, Default)]
enum Tracking {
    #[default]
    Outside,
    Over(u32, u32),
    Held(Hold),
}

impl Mouse {
    pub(super) fn exit(&mut self) {
        if !matches!(self.tracking, Tracking::Held(_)) {
            self.tracking = Tracking::Outside;
            self.last = None;
        }
    }
}

#[derive(Default)]
struct Motion {
    moved: [f32; 2],
    captured: bool,
}

impl Motion {
    fn since(at: (f32, f32), last: (f32, f32), captured: bool) -> Self {
        Self {
            moved: [at.0 - last.0, at.1 - last.1],
            captured,
        }
    }
}

/// A press of the primary button on an element that handles pointer events.
#[derive(Clone, Copy)]
struct Hold {
    node: u32,
    generation: u32,
    /// The corner painted last. An element can leave the frame during a drag.
    corner: Corner,
    at: (f32, f32),
    modifiers: u8,
    drag: Drag,
}

#[derive(Clone, Copy, PartialEq)]
enum Drag {
    None,
    // The window saw a drag and a return to the same point in one batch.
    // Suppress the click, but wait for a distinct move before taking capture.
    Returned,
    Captured,
}

impl<C: Calls, H: Http, const D: bool, const E: bool, const R: bool, const S: u32>
    Host<C, H, D, E, R, S>
{
    /// The primary button went down with these keys held.
    pub fn pointer_down_with(
        &mut self,
        (x, y): (f32, f32),
        at: (f32, f32),
        keys: Held,
    ) -> Result<(), String> {
        self.end_hold(None)?;
        self.end_pan(None)?;
        let bar = self.bar_at(x, y).is_some();
        self.pointer_down(x, y)?;
        // Windows gives the mouse to the field that has the focus, and this press moves it there.
        let field = self.pressed.is_some_and(|node| self.editable(node));
        if bar || field {
            return Ok(());
        }
        // A press on a slider is the slider's alone.
        let slider = self.slider_position().map(|(node, _)| node);
        // The action of `pointerdown` can move the page. The press was on what it showed before.
        let pan = self.pointer_target(x, y, |p| p.pan).map(|(node, _)| node);
        if let Some((node, corner)) = self
            .pointer_target(x, y, PointerHandlers::listens)
            .filter(|(node, _)| slider.is_none_or(|s| s == *node))
        {
            self.hold(node, corner, at, keys)?;
        }
        if slider.is_none() {
            self.begin_pan(pan, at);
        }
        self.offer_slider()?;
        self.end_lost()
    }

    fn hold(
        &mut self,
        node: u32,
        corner: Corner,
        at: (f32, f32),
        keys: Held,
    ) -> Result<(), String> {
        let Some(generation) = self.snapshot.item(node).map(|n| n.node.generation) else {
            return Ok(());
        };
        self.mouse.last = Some(at);
        self.mouse.tracking = Tracking::Held(Hold {
            node,
            generation,
            corner,
            at,
            modifiers: keys.pointer_bits(),
            drag: Drag::None,
        });
        self.point_at(
            node,
            corner,
            EventKind::Pointerdown,
            at,
            keys.pointer_bits(),
            true,
            Motion::default(),
        )
    }

    /// The pointer moved. The window follows `button`, because it sees every move.
    pub fn pointer_move_with(
        &mut self,
        (x, y): (f32, f32),
        at: (f32, f32),
        keys: Held,
        button: Button,
    ) -> Result<(), String> {
        self.end_lost()?;
        self.move_over(
            (x, y),
            exact_engine_api::Crossing {
                at: exact_engine_api::MouseRelease {
                    modifiers: keys.pointer_bits(),
                    ..keys.release([at.0, at.1], None, 1)
                },
                buttons: button.buttons(),
            },
        )?;
        self.tell_move((x, y), at, keys, button)?;
        self.move_pan(at, button.dragged())?;
        self.offer_slider()?;
        self.end_lost()
    }

    /// End the press on a slider that the page disabled, hid or covered with a dialog.
    fn end_lost(&mut self) -> Result<(), String> {
        if self.slider.is_some() && self.slider_position().is_none() {
            self.pointer_cancel()?;
        }
        Ok(())
    }

    fn tell_move(
        &mut self,
        hit: (f32, f32),
        at: (f32, f32),
        keys: Held,
        button: Button,
    ) -> Result<(), String> {
        let before = self.mouse.tracking;
        let last = self.mouse.last.replace(at);
        if last == Some(at) || self.gripping() {
            if let Tracking::Held(hold) = &mut self.mouse.tracking {
                if button.dragged() && hold.drag == Drag::None {
                    hold.drag = Drag::Returned;
                }
            }
            return Ok(());
        }
        if let Tracking::Held(mut c) = before {
            // The first move past the threshold still names the box under the pointer.
            let motion = Motion::since(at, c.at, c.drag == Drag::Captured);
            if button.dragged() || c.drag == Drag::Returned {
                c.drag = Drag::Captured;
            }
            self.follow_hold(&mut c, at, keys);
            self.mouse.tracking = Tracking::Held(c);
            if self.lives(&c) {
                self.point_at(
                    c.node,
                    c.corner,
                    EventKind::Pointermove,
                    at,
                    c.modifiers,
                    true,
                    motion,
                )?;
            }
            return Ok(());
        }
        self.mouse.tracking = Tracking::Outside;
        // A press that began elsewhere keeps its moves from the elements it crosses.
        if button.buttons() & 1 != 0 {
            return Ok(());
        }
        let Some((node, corner)) = self.pointer_target(hit.0, hit.1, |p| p.moves) else {
            return Ok(());
        };
        let Some(generation) = self.snapshot.item(node).map(|item| item.node.generation) else {
            return Ok(());
        };
        self.mouse.tracking = Tracking::Over(node, generation);
        let motion = match (before, last) {
            (Tracking::Over(n, g), Some(last)) if (n, g) == (node, generation) => {
                Motion::since(at, last, false)
            }
            _ => Motion::default(),
        };
        self.point_at(
            node,
            corner,
            EventKind::Pointermove,
            at,
            keys.pointer_bits(),
            false,
            motion,
        )
    }

    /// The primary button came up. The element hears it before its `press`, and a drag has none.
    pub(super) fn release_hold(&mut self, at: (f32, f32), keys: Held) -> Result<(), String> {
        let dragged = self.end_hold(Some((at, keys)))?;
        if dragged {
            self.pointer_leave();
        }
        self.end_pan(Some(at))
    }

    /// The primary button came up over a page that moved since the press, or from a slider.
    /// Neither presses anything.
    pub fn pointer_lift(
        &mut self,
        (x, _): (f32, f32),
        at: (f32, f32),
        keys: Held,
    ) -> Result<(), String> {
        self.drag_slider(x);
        self.offer_slider()?;
        self.end_lost()?;
        self.end_hold(Some((at, keys)))?;
        self.end_pan(Some(at))?;
        self.end_slider()
    }

    /// The window lost the pointer. The element hears the end of its press at the last place.
    pub fn pointer_cancel(&mut self) -> Result<(), String> {
        self.pointer_leave();
        self.end_hold(None)?;
        self.end_pan(None)
    }

    /// End the press once, by a release or, without `end`, by an interruption. Say whether it
    /// was a drag.
    fn end_hold(&mut self, end: Option<((f32, f32), Held)>) -> Result<bool, String> {
        let Tracking::Held(mut c) = self.mouse.tracking else {
            return Ok(false);
        };
        self.mouse.tracking = Tracking::Outside;
        let previous = c.at;
        if let Some((at, keys)) = end {
            self.follow_hold(&mut c, at, keys);
        }
        let hears = self.handlers(c.node);
        let drags = hears.moves && c.drag != Drag::None;
        let event = match end {
            None if hears.cancel => EventKind::Pointercancel,
            _ => EventKind::Pointerup,
        };
        if self.lives(&c) {
            let motion = Motion::since(c.at, previous, hears.moves && c.drag == Drag::Captured);
            self.point_at(c.node, c.corner, event, c.at, c.modifiers, false, motion)?;
        }
        Ok(drags)
    }

    fn follow_hold(&self, c: &mut Hold, at: (f32, f32), keys: Held) {
        let painted = self.presented().and_then(|f| {
            let mut shown = f.pointers.iter().enumerate();
            let (at, (target, _)) = shown.find(|(_, (p, _))| p.node == c.node)?;
            Some(f.corner(Target::Pointer(at), target.rect))
        });
        c.corner = painted.unwrap_or(c.corner);
        (c.at, c.modifiers) = (at, keys.pointer_bits());
    }

    fn lives(&self, c: &Hold) -> bool {
        let item = self.snapshot.item(c.node);
        item.is_some_and(|n| n.node.generation == c.generation)
    }

    /// Cursor and hover regions alone cannot change the destination of a queued press.
    #[cfg(feature = "windows-cursor")]
    pub fn takes_pointer(&self, node: u32) -> bool {
        let hears = self.handlers(node);
        hears.any() || hears.asks()
    }

    pub(super) fn handlers(&self, node: u32) -> PointerHandlers {
        let meta = self.companion.nodes.get(&node);
        meta.map(|m| m.pointer).unwrap_or_default()
    }

    /// The innermost element under a point whose handlers pass `hears`, unless a control
    /// outside it covers the point.
    pub(super) fn pointer_target(
        &self,
        x: f32,
        y: f32,
        hears: impl Fn(PointerHandlers) -> bool,
    ) -> Option<(u32, Corner)> {
        let (px, py) = (x.floor() as i32, y.floor() as i32);
        let frame = self.presented()?;
        let mut pointers = frame.pointers.iter().enumerate();
        let (at, (target, before)) = pointers.rfind(|(at, (p, _))| {
            p.covers(px, py)
                && frame.shows(Target::Pointer(*at), px, py)
                && self.enabled(p.node)
                && !self.inert(p.node)
                && hears(self.handlers(p.node))
        })?;
        let over = frame.controls.iter().enumerate().skip(*before);
        let covered = over
            .filter(|(at, c)| c.covers(px, py) && frame.shows(Target::Control(*at), px, py))
            .any(|(_, c)| c.node != target.node && !self.inside(c.node, target.node));
        (!covered).then(|| {
            let corner = frame.corner(Target::Pointer(at), target.rect);
            (target.node, corner)
        })
    }

    fn point_at(
        &mut self,
        node: u32,
        corner: Corner,
        event: EventKind,
        (x, y): (f32, f32),
        modifiers: u8,
        pressed: bool,
        motion: Motion,
    ) -> Result<(), String> {
        let hears = self.handlers(node);
        let heard = match event {
            EventKind::Pointerdown => hears.down,
            EventKind::Pointermove => hears.moves,
            EventKind::Pointercancel => hears.cancel,
            _ => hears.up,
        };
        if !heard {
            return Ok(());
        }
        let sample = PointerSample {
            border: corner.offset(x, y),
            client: [x, y],
            pressed,
            modifiers,
        };
        self.engine
            .terminal_pointer(node, event, sample, motion.moved, motion.captured)?;
        self.settle()
    }
}
