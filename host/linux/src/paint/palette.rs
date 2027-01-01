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

/// A contrast theme replaces all normal colours, including the accent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Desktop {
    Accent(Option<u32>),
    Contrast(Contrast),
}

impl Default for Desktop {
    fn default() -> Self {
        Self::Accent(None)
    }
}

impl Contrast {
    /// Text keeps the role of a link. Any other text has the one text colour.
    fn text_role(self, role: exact_scene::ColourRole) -> Option<u32> {
        use exact_scene::ColourRole::{Link, LinkText};
        matches!(role, Link | LinkText).then_some(self.link)
    }
}

/// What the app says of the lines of a text.
#[cfg(any(feature = "line-looks", feature = "desktop"))]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LineLook {
    /// The colours of the underline and of the line through the text, in RGBA order.
    pub inks: [Option<u32>; 2],
    /// From the baseline to the top of the underline, in layout pixels.
    pub offset: Option<f32>,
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
    pub dark: bool,
    pub(crate) styled: bool,
    /// The toolkit draws its own surfaces dark.
    #[cfg(feature = "desktop")]
    pub(crate) toolkit: bool,
    /// The app has a window of the desktop, not the basic panel.
    pub(crate) window: bool,
    pub(crate) accent: Option<[u32; 2]>,
    pub(crate) caret: Option<[u32; 2]>,
    /// The design's accent, or the desktop's when the design has none.
    pub(crate) default_accent: Option<[u32; 2]>,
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
        if !companion.has_colour_scopes() {
            return self;
        }
        let path: Vec<_> = std::iter::successors(node, |&id| scene.parent(id)).collect();
        path.into_iter()
            .rev()
            .fold(self, |p, id| p.enter(companion, id))
    }

    /// The palette of each node, where this is the page's. A reader can ask for the same node several times
    /// over.
    pub fn each<'a>(
        self,
        scene: &'a Snapshot,
        companion: &'a TerminalCompanion,
    ) -> impl Fn(u32) -> Self + 'a {
        let last = std::cell::Cell::new((0, self));
        move |node| {
            if last.get().0 != node {
                let palette = self.at(scene, companion, Some(node));
                #[cfg(feature = "contrast")]
                let palette = palette.around(scene, node);
                last.set((node, palette));
            }
            last.get().1
        }
    }

    pub fn enter(mut self, companion: &TerminalCompanion, node: u32) -> Self {
        use exact_core_plan::paint::ScopeColor;
        let Some(scope) = companion.colour_scope(node) else {
            return self;
        };
        if let Some(dark) = scope.dark {
            self.dark = dark;
            self.styled = true;
        }
        self.accent = match scope.accent {
            ScopeColor::Inherit => self.accent,
            ScopeColor::Auto | ScopeColor::Role(_) => None,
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

    /// High contrast has colours of its own for a link, for a button with a ground and for what is disabled.
    /// These are for `node`, which may be in one.
    #[cfg(feature = "contrast")]
    fn around(mut self, scene: &Snapshot, node: u32) -> Self {
        use exact_scene::Role;
        let Some(mut c) = self.contrast else {
            return self;
        };
        let mut found = false;
        for node in std::iter::successors(Some(node), |&node| scene.parent(node)) {
            let disabled = |item: &exact_scene::Item| {
                let pressable = Kind::of(item.node.kind) == Some(Kind::Pressable);
                pressable && item.node.flags & exact_scene::flag::DISABLED != 0
            };
            if scene.item(node).is_some_and(disabled) {
                self.contrast = Some(c);
                return self.quiet();
            }
            match scene.role(node) {
                Some(Role::Link) if !found => c.text = c.link,
                Some(Role::Button) if !found && grounded(scene, node) => {
                    (c.window, c.text) = (c.button, c.button_text);
                }
                _ => continue,
            }
            found = true;
        }
        self.contrast = Some(c);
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
        self.faded(parent, node, styled, own)
    }

    /// As [`Self::opacity`], for a node that shows at `own` now.
    pub(super) fn faded(
        self,
        parent: u32,
        node: &exact_scene::Node,
        styled: bool,
        own: f32,
    ) -> u32 {
        let styled = styled || self.contrast().is_some();
        (parent as f32 * node.drawn_opacity(own, styled).clamp(0.0, 1.0)).round() as u32
    }

    /// The colour of a control's part. `pair` holds the light and the dark one.
    pub fn tone(self, tone: Tone, pair: [u32; 2]) -> u32 {
        self.contrast().map_or_else(
            || {
                use exact_scene::ColourRole::{AccentColor, AccentColorText};
                let role = match tone {
                    Tone::Accent => AccentColor,
                    Tone::Mark => AccentColorText,
                    _ => return self.pick(pair),
                };
                self.accent_for(role)
                    .and_then(|accent| {
                        TerminalCompanion::neutral_role(role, self.dark, Some(accent))
                    })
                    .unwrap_or_else(|| self.pick(pair))
            },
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

    pub fn caret_colour(self) -> Option<u32> {
        self.caret
            .filter(|_| self.contrast().is_none())
            .map(|pair| self.pick(pair))
    }

    pub fn pick(self, pair: [u32; 2]) -> u32 {
        pair[usize::from(self.dark)]
    }

    /// The colour that fills a picture's shape. High contrast shows a tint in the colour
    /// that it gives to text, and leaves a transparent one transparent.
    pub(crate) fn tint(self, pair: Option<[u32; 2]>, role: Option<u8>) -> Option<u32> {
        let role = role.and_then(|id| exact_scene::ColourRole::of(id.into()));
        let light_or_dark = |pair| self.pick(pair);
        let own = pair.map(light_or_dark).or_else(|| {
            TerminalCompanion::neutral_role(role?, self.dark, self.accent_for(role?))
        })?;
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
        self.app_role(role)
    }

    fn app_role(self, role: exact_scene::ColourRole) -> Option<u32> {
        TerminalCompanion::neutral_role(role, self.dark, self.accent_for(role))
    }

    /// The nearest `accent-color` wins. Links, the accent and its ink fall back to the
    /// design's accent, then the desktop's.
    fn accent_for(self, role: exact_scene::ColourRole) -> Option<u32> {
        use exact_scene::ColourRole::{AccentColor, AccentColorText, Link, LinkText};
        let default = matches!(role, AccentColor | AccentColorText | Link | LinkText);
        self.accent
            .or(self.default_accent.filter(|_| default))
            .map(|pair| self.pick(pair))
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

    /// The lines of a text that a host draws where the font puts them, and what the app says of
    /// its lines.
    #[cfg(any(feature = "line-looks", feature = "desktop"))]
    pub fn text_lines(self, scene: &Snapshot, id: u32, mut lines: u8) -> (u8, Option<LineLook>) {
        // The table is empty in an app that colours and moves no line.
        let Some((own, _)) = scene.row::<exact_scene::TextLineInk>(id) else {
            return (lines, None);
        };
        let pairs = [
            [own.underline_light, own.underline_dark],
            [own.through_light, own.through_dark],
        ];
        let mut inks = [None; 2];
        for (i, pair) in pairs.into_iter().enumerate() {
            // High contrast draws each line in the colour of the letters.
            if self.contrast().is_none() && own.lines & (1 << i) != 0 {
                let ink = self.pick(pair);
                inks[i] = Some(ink);
                lines &= !(u8::from(ink & 255 == 0) << i);
            }
        }
        let offset = (own.lines & 4 != 0 && lines & 1 != 0).then_some(own.underline_offset);
        lines &= !u8::from(offset.is_some());
        let look = LineLook { inks, offset };
        (lines, (look != LineLook::default()).then_some(look))
    }

    #[cfg(feature = "app-surfaces")]
    pub(crate) fn surface_colour(
        self,
        colour: exact_core_plan::SurfaceColour<'_>,
    ) -> Option<[u8; 4]> {
        let local = self
            .accent
            .filter(|_| colour.value.eq_ignore_ascii_case("AccentColor"));
        let rgba = if let Some(pair) = local {
            self.pick(pair)
        } else {
            let value = colour.own.as_deref().unwrap_or(&colour.value);
            exact_core_plan::scheme_colour(value, self.dark).or_else(|| {
                let id = exact_core_plan::surface_role(value)?;
                self.app_role(exact_scene::ColourRole::of(id as u32 + 1)?)
            })?
        };
        Some(
            self.contrast()
                .map_or(rgba, |c| shown(rgba, c.window))
                .to_be_bytes(),
        )
    }

    /// The colour of a part of the page: the platform's if it has a `role`, or the app's own. High
    /// contrast replaces one that shows with `system`.
    pub fn shade(
        self,
        role: exact_scene::ColourRole,
        own: [u32; 2],
        system: impl Fn(Contrast) -> u32,
    ) -> u32 {
        let own = self.app_role(role).unwrap_or_else(|| self.pick(own));
        self.contrast().map_or(own, |c| shown(own, system(c)))
    }

    /// As [`Self::shade`], for text and what is drawn in its colour.
    pub fn words(self, role: exact_scene::ColourRole, own: [u32; 2]) -> u32 {
        self.shade(role, own, |c| c.text_role(role).unwrap_or(c.text))
    }

    pub fn box_paint(self, scene: &Snapshot, id: u32) -> Option<Paint> {
        Some(self.resolve(scene, id, scene.row::<Paint>(id)?.0))
    }
    pub(crate) fn resolve(self, scene: &Snapshot, id: u32, mut p: Paint) -> Paint {
        let plain = !self.dark && self.contrast().is_none();
        if plain && scene.rows::<exact_scene::ColourRoles>().is_empty() {
            return p;
        }
        let roles = scene
            .row::<exact_scene::ColourRoles>(id)
            .map(|(r, _)| *r)
            .unwrap_or_default();
        let color = |light, dark, role| self.shade(role, [light, dark], |c| c.text);
        // The rasterizer and the GTK box both read the light slots of this local copy.
        let ground = [p.background_light, p.background_dark];
        p.background_light = self.shade(roles.background, ground, |c| c.window);
        p.top_light = color(p.top_light, p.top_dark, roles.top);
        p.right_light = color(p.right_light, p.right_dark, roles.right);
        p.bottom_light = color(p.bottom_light, p.bottom_dark, roles.bottom);
        p.left_light = color(p.left_light, p.left_dark, roles.left);
        p
    }
}

/// Whether a node shows a background.
#[cfg(feature = "contrast")]
fn grounded(scene: &Snapshot, node: u32) -> bool {
    let paint = scene.row::<Paint>(node);
    let roles = scene.row::<exact_scene::ColourRoles>(node);
    paint.is_some_and(|(it, _)| (it.background_light | it.background_dark) & 255 != 0)
        || roles.is_some_and(|(it, _)| it.background != exact_scene::ColourRole::None)
}

/// A contrast theme replaces visible colours and leaves transparent areas clear.
fn shown(rgba: u32, ink: u32) -> u32 {
    if rgba & 255 == 0 {
        0
    } else {
        ink
    }
}

#[cfg(test)]
#[path = "palette_tests.rs"]
mod tests;
