//! The colours a subtree takes from its colour scheme, accent and theme.
use super::*;

/// The system's high contrast colours in RGBA (LLP 1271.005 D4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Contrast {
    pub window: u32,
    pub text: u32,
    pub link: u32,
    pub disabled: u32,
    pub button: u32,
    pub button_text: u32,
    pub highlight: u32,
    pub highlight_text: u32,
}

impl Contrast {
    /// Text keeps the role of a link. Any other text has the one text colour.
    fn text_role(self, role: exact_scene::ColourRole) -> Option<u32> {
        use exact_scene::ColourRole::{Link, LinkText};
        matches!(role, Link | LinkText).then_some(self.link)
    }
}

/// A part of a control that the painter colours itself.
#[derive(Clone, Copy)]
pub enum Tone {
    Ground,
    Edge,
    Quiet,
    Accent,
    Mark,
}

/// The worker selects colors before handing a frame to the display.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Palette {
    pub(crate) dark: bool,
    pub(crate) styled: bool,
    /// The app has a window of the desktop, not the basic panel.
    pub(crate) window: bool,
    pub(crate) accent: Option<[u32; 2]>,
    pub(crate) caret: Option<[u32; 2]>,
    pub(crate) system_accent: Option<u32>,
    #[cfg(feature = "contrast")]
    pub(crate) contrast: Option<Contrast>,
    #[cfg(feature = "clear-ground")]
    pub(crate) clear: bool,
}

/// A control with the host's look shows the focus in reverse, not with a ring.
pub(super) const REVERSED: bool = !cfg!(feature = "contrast");

impl Palette {
    pub fn canvas(self) -> u32 {
        self.role(exact_scene::ColourRole::Canvas).unwrap()
    }

    /// What a frame shows where the page paints nothing.
    pub(super) fn ground(self) -> u32 {
        #[cfg(feature = "clear-ground")]
        if self.clear {
            return 0;
        }
        self.canvas()
    }

    pub(crate) fn canvas_text(self) -> u32 {
        self.role(exact_scene::ColourRole::CanvasText).unwrap()
    }

    pub(crate) fn at(
        self,
        scene: &Snapshot,
        companion: &TerminalCompanion,
        node: Option<u32>,
    ) -> Self {
        if companion.scopes.is_empty() {
            return self;
        }
        let path: Vec<_> = std::iter::successors(node, |&id| scene.parent(id)).collect();
        path.into_iter()
            .rev()
            .fold(self, |p, id| p.enter(companion, id))
    }

    pub fn enter(mut self, companion: &TerminalCompanion, node: u32) -> Self {
        use exact_core_plan::paint::ScopeColor;
        let Some(scope) = companion.scopes.get(&node) else {
            return self;
        };
        if let Some(dark) = scope.dark {
            self.dark = dark;
            self.styled = true;
        }
        self.accent = match scope.accent {
            ScopeColor::Inherit => self.accent,
            ScopeColor::Auto | ScopeColor::Role(_) => self.system_accent.map(|color| [color; 2]),
            ScopeColor::Pair(pair) => Some(pair),
        };
        self.caret = match scope.caret {
            ScopeColor::Inherit => self.caret,
            ScopeColor::Auto | ScopeColor::Role(_) => None,
            ScopeColor::Pair(pair) => Some(pair),
        };
        self
    }

    /// The system's colours, when it asks for them over the app's.
    #[inline]
    pub fn contrast(self) -> Option<Contrast> {
        #[cfg(feature = "contrast")]
        return self.contrast;
        #[cfg(not(feature = "contrast"))]
        None
    }

    /// High contrast draws what is in a disabled box in the colour of a disabled control.
    #[cfg(feature = "contrast")]
    pub(super) fn quiet(mut self) -> Self {
        if let Some(c) = &mut self.contrast {
            (c.text, c.link) = (c.disabled, c.disabled);
        }
        self
    }

    /// How opaque `node` is over a `parent` of that alpha. High contrast has a colour for what is
    /// disabled, so nothing fades for it.
    pub(super) fn opacity(
        self,
        parent: u32,
        node: &exact_scene::Node,
        meta: Option<&TerminalNodeMeta>,
    ) -> u32 {
        let (own, styled) = meta.map_or((1.0, false), |m| (m.opacity, m.disabled_styled));
        let styled = styled || self.contrast().is_some();
        (parent as f32 * node.drawn_opacity(own, styled).clamp(0.0, 1.0)).round() as u32
    }

    /// The colour of a control's part. `pair` holds the light and the dark one.
    pub fn tone(self, tone: Tone, pair: [u32; 2]) -> u32 {
        self.contrast().map_or_else(
            || self.pick(pair),
            |c| match tone {
                Tone::Ground => c.window,
                Tone::Edge => c.text,
                Tone::Quiet => c.disabled,
                Tone::Accent => c.highlight,
                Tone::Mark => c.highlight_text,
            },
        )
    }

    /// The ground, the text and the edge of a control that has the host's look.
    /// `field` is the palette of a field that shows its text in the page's font.
    pub(super) fn face(self, field: bool, shown: Option<Self>, disabled: bool) -> [u32; 3] {
        if !field && cfg!(feature = "contrast") {
            let c = self.contrast();
            let quiet = self.tone(Tone::Quiet, [0xa0a0a0ff, 0x6e6e6eff]);
            let ground = c.map_or(self.pick([0xfdfdfdff, 0x2d2d2dff]), |c| c.button);
            let text = c.map_or(self.canvas_text(), |c| c.button_text);
            let edge = c.map_or(self.pick([0xc8c8c8ff, 0x5a5a5aff]), |c| c.button_text);
            return match disabled {
                true => [ground, quiet, quiet],
                false => [ground, text, edge],
            };
        }
        let (ground, ink) = match (disabled, shown) {
            (true, shown) => shown
                .and_then(Self::contrast)
                .map_or((DISABLED_GROUND, DISABLED_INK), |c| (c.window, c.disabled)),
            (_, Some(palette)) => (palette.canvas(), palette.canvas_text()),
            _ => (GROUND, INK),
        };
        [ground, ink, ink]
    }

    /// The colour of a field's hint. The author may have chosen `pair`.
    pub fn hint(self, pair: Option<[u32; 2]>) -> u32 {
        self.tone(Tone::Quiet, pair.unwrap_or([0x767676ff, 0x9a9a9aff]))
    }

    pub fn pick(self, pair: [u32; 2]) -> u32 {
        pair[usize::from(self.dark)]
    }

    /// The colour that fills a picture's shape. High contrast shows a tint in the colour
    /// that it gives to text, and leaves a transparent one transparent.
    pub(super) fn tint(self, pair: Option<[u32; 2]>, role: Option<u8>) -> Option<u32> {
        let role = role.and_then(|id| exact_scene::ColourRole::of(id.into()));
        let light_or_dark = |pair| self.pick(pair);
        let accent = self.accent.map(light_or_dark);
        let own = pair
            .map(light_or_dark)
            .or_else(|| TerminalCompanion::neutral_role(role?, self.dark, accent))?;
        Some(match self.contrast() {
            Some(c) if own & 255 != 0 => role.and_then(|r| c.text_role(r)).unwrap_or(c.text),
            _ => own,
        })
    }

    // Scene role indices are one-based. A literal color has no role.
    pub fn role(self, role: exact_scene::ColourRole) -> Option<u32> {
        if let Some(c) = self.contrast() {
            use exact_scene::ColourRole::*;
            return match role {
                Canvas | Field => Some(c.window),
                Link | LinkText => Some(c.link),
                AccentColor | Highlight => Some(c.highlight),
                AccentColorText | HighlightText => Some(c.highlight_text),
                ButtonFace => Some(c.button),
                ButtonText => Some(c.button_text),
                GrayText => Some(c.disabled),
                // A literal colour.
                None => Option::None,
                _ => Some(c.text),
            };
        }
        TerminalCompanion::neutral_role(role, self.dark, self.accent.map(|pair| self.pick(pair)))
    }

    pub fn text_ink(self, scene: &Snapshot, id: u32) -> Option<u32> {
        if let Some(c) = self.contrast() {
            return c.text_role(scene.row::<exact_scene::ColourRoles>(id)?.0.text);
        }
        scene
            .row::<exact_scene::ColourRoles>(id)
            .and_then(|(r, _)| self.role(r.text))
            .or_else(|| {
                scene
                    .row::<TextColour>(id)
                    .map(|(r, _)| self.pick([r.light, r.dark]))
            })
    }

    pub fn box_paint(self, scene: &Snapshot, id: u32) -> Option<Paint> {
        Some(self.resolve(scene, id, scene.row::<Paint>(id)?.0))
    }
    pub(super) fn resolve(self, scene: &Snapshot, id: u32, mut p: Paint) -> Paint {
        if let Some(c) = self.contrast() {
            // What the app shows stays shown, in the system's colours.
            let shown = |light: u32, dark: u32, ink| match self.pick([light, dark]) & 255 {
                0 => 0,
                _ => ink,
            };
            p.background_light = shown(p.background_light, p.background_dark, c.window);
            p.top_light = shown(p.top_light, p.top_dark, c.text);
            p.right_light = shown(p.right_light, p.right_dark, c.text);
            p.bottom_light = shown(p.bottom_light, p.bottom_dark, c.text);
            p.left_light = shown(p.left_light, p.left_dark, c.text);
            return p;
        }
        if !self.dark && scene.rows::<exact_scene::ColourRoles>().is_empty() {
            return p;
        }
        let roles = scene
            .row::<exact_scene::ColourRoles>(id)
            .map(|(r, _)| *r)
            .unwrap_or_default();
        let color = |light, dark, role| self.role(role).unwrap_or_else(|| self.pick([light, dark]));
        // The rasterizer and the GTK box both read the light slots of this local copy.
        p.background_light = color(p.background_light, p.background_dark, roles.background);
        p.top_light = color(p.top_light, p.top_dark, roles.top);
        p.right_light = color(p.right_light, p.right_dark, roles.right);
        p.bottom_light = color(p.bottom_light, p.bottom_dark, roles.bottom);
        p.left_light = color(p.left_light, p.left_dark, roles.left);
        p
    }
}
