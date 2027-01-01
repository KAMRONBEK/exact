//! `keyup` in a window that paints itself. The window tells which physical key it has, and the
//! release goes to the element that heard the press.
use super::*;
use crate::downs::{Down, Downs, Stroke};
use exact_plan::EventKind;

/// The page that took a press: the visit and its panels.
type Page = (u64, Vec<(u32, u32)>);

#[derive(Default)]
pub(super) struct Releases {
    /// The physical key of the input that runs now, or zero.
    code: u32,
    page: Page,
    downs: Downs,
}

impl Releases {
    /// A host whose app has no `keyup` action keeps nothing.
    pub fn of(plan: &exact_plan::Plan) -> Option<Box<Self>> {
        let mut handlers = plan.handlers.iter();
        handlers
            .any(|h| h.event == EventKind::Keyup)
            .then(Box::default)
    }
}

impl<
        C: Calls,
        H: Http,
        const DATA: bool,
        const EDITS: bool,
        const ROUTES: bool,
        const SELECT: u32,
    > Host<C, H, DATA, EDITS, ROUTES, SELECT>
{
    /// Name the physical key whose press comes next, or zero for an input that is no key.
    pub fn key_code(&mut self, code: u32) {
        if let Some(releases) = &mut self.releases {
            releases.code = code;
        }
    }

    /// The window lost the keyboard, so it does not see its keys come up. As in a browser, no
    /// action hears them.
    pub fn forget_keys(&mut self) {
        if let Some(releases) = &mut self.releases {
            releases.downs.clear();
        }
    }

    /// A key came up. An empty `name` takes that of its press.
    pub fn release_key(&mut self, code: u32, name: &str, mut held: Held) -> Result<After, String> {
        let locks = std::mem::take(&mut held.locks);
        let stroke = Stroke {
            code,
            name: name.into(),
            held,
            repeat: false,
            locks,
        };
        let down = self.releases_here().and_then(|r| r.downs.release(stroke));
        if let Some(down) = down {
            self.send_release(down)?;
        }
        Ok(self.after())
    }

    /// The release of a key that no keyboard sent, at the element that got its press.
    #[cfg(feature = "places")]
    pub(super) fn release_tap(&mut self, focus: (u32, u32), name: &str) -> Result<(), String> {
        if self.releases.is_none() {
            return Ok(());
        }
        self.send_release(Down {
            focus: Some(focus),
            dialog: None,
            stroke: Stroke {
                code: 0,
                name: name.into(),
                held: Held::NONE,
                repeat: false,
                locks: 0,
            },
        })
    }

    /// Note the press that the page is about to hear at `focus`. If another element heard the key
    /// until now, it hears the release first, which can move the focus. Returns the focus.
    pub(super) fn note_press(
        &mut self,
        mut focus: Option<u32>,
        name: &str,
        held: Held,
        repeat: bool,
        locks: u8,
    ) -> Result<Option<u32>, String> {
        let Some(code) = self.releases.as_ref().map(|r| r.code).filter(|&c| c != 0) else {
            return Ok(focus);
        };
        let stroke = Stroke {
            code,
            name: name.into(),
            held,
            repeat,
            locks,
        };
        loop {
            let owner = |host: &Self, node: Option<u32>| {
                node.and_then(|n| Some((n, host.engine.node_generation(n)?)))
            };
            let at = owner(self, focus);
            let dialog = match at {
                Some(_) => None,
                None => owner(self, self.top_dialog()),
            };
            let earlier = self
                .releases_here()
                .and_then(|r| r.downs.press(at, dialog, &stroke));
            let Some(down) = earlier else {
                return Ok(focus);
            };
            self.send_release(down)?;
            focus = self.live_focus();
        }
    }

    /// The keys of the page in front. Another page does not hear the keys of the one before.
    fn releases_here(&mut self) -> Option<&mut Releases> {
        let releases = self.releases.as_mut()?;
        let (visit, panels) = (self.navigation.visit, &self.navigation.panels);
        if releases.page.0 != visit || releases.page.1 != *panels {
            releases.page = (visit, panels.clone());
            releases.downs.clear();
        }
        Some(releases)
    }

    fn send_release(&mut self, down: Down) -> Result<(), String> {
        let stroke = down.stroke;
        let heard = self.engine.dispatch_display_release(
            down.focus,
            down.dialog,
            &stroke.name,
            stroke.held.modifiers(),
            stroke.locks,
        )?;
        if heard {
            self.settle()?;
        }
        Ok(())
    }
}
