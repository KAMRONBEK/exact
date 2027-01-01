//! The keys that an app heard and that are still down. Each release goes to the element that heard
//! the press.
use crate::Held;
use std::collections::VecDeque;

#[derive(Clone)]
pub(crate) struct Stroke {
    /// The physical key, as the system numbers it.
    pub code: u32,
    /// `KeyboardEvent.key`. A release without one takes that of its press.
    pub name: String,
    pub held: Held,
    pub repeat: bool,
    pub locks: u8,
}

impl Stroke {
    /// The system gives the modifiers from before the event. Count the key itself when it is one.
    pub fn turn(&mut self, down: bool) {
        match self.name.as_str() {
            "Shift" => self.held.shift = down,
            "Control" => self.held.control = down,
            "Alt" => self.held.alt = down,
            "Meta" => self.held.meta = down,
            _ => {}
        }
    }
}

/// A key that is down, with the element that heard its press.
pub(crate) struct Down {
    pub focus: Option<(u32, u32)>,
    pub dialog: Option<(u32, u32)>,
    pub stroke: Stroke,
}

/// In the order of the presses.
#[derive(Default)]
pub(crate) struct Downs {
    keys: VecDeque<Down>,
}

impl Downs {
    pub fn clear(&mut self) {
        self.keys.clear();
    }

    /// Note a press. A repeat that another element hears first gives the release that the earlier
    /// element is owed. Send that one and call this again.
    pub fn press(
        &mut self,
        focus: Option<(u32, u32)>,
        dialog: Option<(u32, u32)>,
        stroke: &Stroke,
    ) -> Option<Down> {
        if let Some(at) = self.at(stroke.code) {
            let key = &self.keys[at];
            if stroke.repeat && (key.focus, key.dialog) == (focus, dialog) {
                return None;
            }
            if stroke.repeat {
                return self.release(stroke.clone());
            }
            // The system kept the release of the earlier press, for example in its own menu.
            self.keys.remove(at);
        }
        self.keys.push_back(Down {
            focus,
            dialog,
            stroke: stroke.clone(),
        });
        None
    }

    pub fn release(&mut self, mut stroke: Stroke) -> Option<Down> {
        let key = self.keys.remove(self.at(stroke.code)?)?;
        if stroke.name.is_empty() {
            stroke.name = key.stroke.name;
        }
        // The other key of a pair can still be down.
        let still = self.keys.iter().any(|key| key.stroke.name == stroke.name);
        stroke.turn(still);
        Some(Down { stroke, ..key })
    }

    /// The window lost the keyboard. Gives the release of the first key that is down.
    #[cfg(all(target_os = "linux", feature = "desktop"))]
    pub fn leave(&mut self, locks: u8) -> Option<Down> {
        let mut key = self.keys.pop_front()?;
        key.stroke.held = Held::default();
        key.stroke.locks = locks;
        Some(key)
    }

    fn at(&self, code: u32) -> Option<usize> {
        self.keys.iter().position(|key| key.stroke.code == code)
    }
}
