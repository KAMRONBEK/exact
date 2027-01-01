//! When a hint opens and closes, and what it says (LLP 1271.005 D10).
//!
//! The window's half, which shows it, is `win32/hints.rs`.
use super::*;
use display::{frame::Grid, host::Binding, Rect};
use exact_scene::{Kind, Snapshot};

/// How long Windows waits before it shows a tooltip, unless the person changed that.
const DELAY: u16 = 500;
/// The space between a button and its hint, in layout pixels.
const GAP: f32 = 4.;

/// A hint to show beside its button. The numbers count pixels of the window's client area.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub text: String,
    pub opener: Rect,
    /// How wide the page made the hint.
    pub width: i32,
    pub gap: i32,
    pub dark: bool,
    pub side: Binding,
}

/// A node and its generation.
type Target = (u32, u32);

pub(super) struct Hints {
    delays: [Duration; 2],
    /// The last input was a key, so a change of the focus comes from the keyboard.
    keys: bool,
    /// The last input was a press. The pointer that made it may only have arrived with it.
    pressed: bool,
    active: bool,
    /// The buttons under the pointer and with the focus.
    at: [Option<Target>; 2],
    /// Which of the two asked last, for which button, and when its hint opens.
    asked: Option<(usize, Target, Duration)>,
    open: bool,
}

impl Default for Hints {
    fn default() -> Self {
        Self {
            delays: [Duration::from_millis(DELAY.into()); 2],
            keys: false,
            pressed: false,
            active: true,
            at: [None; 2],
            asked: None,
            open: false,
        }
    }
}

impl Hints {
    /// Take note of an input before the page gets it. Escape that closes a hint goes no further.
    pub(super) fn heed(&mut self, input: Input) -> Input {
        #[cfg(feature = "forms")]
        if let Input::Left(key, held, repeat) = input {
            return match self.heed(Input::Stroke(key, held, repeat)) {
                Input::Stroke(..) => input,
                closed => closed,
            };
        }
        self.pressed = matches!(input, Input::Down(..) | Input::Context(..));
        #[cfg(feature = "pointers")]
        {
            self.pressed |= matches!(input, Input::MouseDown(..));
        }
        let closes = match input {
            Input::Stroke(key, ..) => {
                self.keys = true;
                let closing = ["Escape", "Enter", " ", "PageUp", "PageDown", "Home", "End"];
                closing.contains(&key)
            }
            #[cfg(feature = "tray")]
            Input::Typed(..) => {
                self.keys = true;
                false
            }
            _ if self.pressed => {
                self.keys = false;
                true
            }
            Input::Wheel(..) | Input::Pan(..) => true,
            #[cfg(feature = "pull-refresh")]
            Input::Pull(..) => true,
            _ => false,
        };
        if closes {
            self.asked = None;
            let open = std::mem::take(&mut self.open);
            if open && matches!(input, Input::Stroke("Escape", held, _) if held.bare()) {
                return Input::Tick;
            }
        }
        input
    }

    /// Whether this offers the Escape that closes the open hint. No action hears that key.
    #[cfg(feature = "forms")]
    pub(super) fn closes_with(&self, event: &crate::field::Event) -> bool {
        use display::keymap::Value::Name;
        matches!(event, crate::field::Event::Offer(offer)
            if self.open && offer.key == Name("Escape") && offer.held.bare())
    }

    /// Tab that leaves an `iframe` is a key, though the page of the app never gets it.
    #[cfg(feature = "web")]
    pub(super) fn heard(&mut self, heard: &frames::Heard) {
        self.keys |= matches!(heard, frames::Heard::Left { .. });
    }

    /// The button whose hint is due, after the pointer or the focus went `to` other ones.
    fn follow(&mut self, to: [Option<Target>; 2], now: Duration, active: bool) -> Option<u32> {
        // The focus asks only when a key moved it.
        let asks = [!self.pressed, self.keys];
        for (by, to) in to.into_iter().enumerate() {
            if std::mem::replace(&mut self.at[by], to) == to {
                continue;
            }
            self.asked.take_if(|asked| asked.0 == by);
            if let Some(to) = to.filter(|_| asks[by]) {
                self.asked = Some((by, to, now + self.delays[by]));
            }
        }
        if std::mem::replace(&mut self.active, active) && !active {
            // The focus comes back with the window, and no key brought it.
            self.keys = false;
            self.asked = None;
        }
        let due = self.asked.filter(|asked| asked.2 <= now);
        due.map(|(_, (node, _), _)| node)
    }
}

impl<C: Sources> Display<C> {
    /// The delays for the pointer and for the focus, in milliseconds.
    pub fn delay_hints(&mut self, delays: [Option<u16>; 2]) {
        self.view.hints.delays =
            delays.map(|delay| Duration::from_millis(delay.unwrap_or(DELAY).into()));
    }

    /// The hint to show now. Its button is in the frame just shown. A finger is no `mouse`: it
    /// leaves the pointer where it touched.
    pub fn hint(&mut self, now: Duration, active: bool, mouse: bool) -> Option<Shown> {
        let host = &self.host;
        let target = |node: u32| {
            host.companion().nodes.get(&node)?.interest.as_ref()?;
            Some((node, host.snapshot().item(node)?.node.generation))
        };
        let pointed = host.pointed().filter(|_| mouse);
        let to = [pointed, host.focus()].map(|node| node.and_then(target));
        let hints = &mut self.view.hints;
        let shown = hints
            .follow(to, now, active)
            .and_then(|node| say(host, node, self.view.shown));
        hints.open = shown.is_some();
        if shown.is_none() {
            // A hint that cannot show does not come later.
            hints.asked.take_if(|asked| asked.2 <= now);
        }
        shown
    }

    /// When the next hint opens.
    pub fn hint_due(&self) -> Option<Duration> {
        let hints = &self.view.hints;
        hints.asked.filter(|_| !hints.open).map(|asked| asked.2)
    }
}

fn say<C: Sources>(host: &Host<C>, node: u32, pixels: (u32, u32)) -> Option<Shown> {
    let side = host.hint(node)?;
    let mut buttons = host.presented()?.controls.iter();
    let button = buttons.find(|c| c.node == node)?;
    let grid = Grid::new(host.size(), pixels);
    let opener = grid.rect(button.rect.intersect(button.clip));
    let scene = host.snapshot();
    let text = lines(scene, side.root.node);
    let width = scene.item(side.root.node)?.node.width;
    let scale = pixels.0 as f32 / host.size().0 as f32;
    (!text.is_empty() && !opener.is_empty()).then(|| Shown {
        text,
        opener,
        width: (width * scale).ceil() as i32,
        gap: (GAP * scale).round() as i32,
        dark: host.dark(),
        side,
    })
}

/// The paragraphs of a hint, one for each line. Those beside each other share a line.
fn lines(scene: &Snapshot, root: u32) -> String {
    let mut out = String::new();
    let mut bottom = 0.;
    let mut stack = vec![(root, 0.)];
    while let Some((id, y)) = stack.pop() {
        let Some(item) = scene.item(id).filter(|_| !scene.display_none(id)) else {
            continue;
        };
        if Kind::of(item.node.kind) != Some(Kind::Text) {
            let children = item.children.iter().rev();
            stack.extend(children.map(|&c| (c, y + scene.item(c).map_or(0., |i| i.node.y))));
            continue;
        }
        let mut text = String::new();
        // Admission refuses `visibility` inside a hint.
        tree::words(scene, &|_| false, id, &mut text);
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        let end = y + item.node.height;
        if out.is_empty() {
            bottom = end;
        } else if y < bottom {
            out.push(' ');
            bottom = bottom.max(end);
        } else {
            out.push_str("\r\n");
            bottom = end;
        }
        out.push_str(text);
    }
    out
}
