//! The page as the uniform renderer draws it (LLP 1172.023.007 D19). The host paints its controls as
//! before, on a clear sheet over the page, and those of each dialog and popover on a sheet over that.
mod files;
mod left;
mod present;
mod sheets;
mod turned;

use crate::artwork::Artwork;
use crate::Host;
use display::{
    host::motion::{exits::Leaving, Stated},
    paint::{Label, Palette, View},
    Calls, Frame, Rect,
};
use exact_core_engine::TerminalCompanion;
use exact_scene::{exgl, flag, GlyphLines, Kind, Snapshot};
use exact_uniform_windows::{self as uniform, Colours, Look, Other, State, Use};
pub(crate) use files::{File, Files};
use left::Left;
pub(crate) use present::Presenter;
use sheets::Sheets;
use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap, HashSet},
    ops::Range,
    rc::Rc,
    sync::Arc,
};
pub(crate) use turned::Changes;
use turned::Turned;

#[cfg(not(exact_tier2_text))]
compile_error!("the uniform renderer lays its own text out, which needs --cfg exact_tier2_text");

/// Names the page among the parts of a window, whose other parts have the names of their nodes. What is raised
/// over one has its name with every bit turned.
const PAGE: u32 = u32::MAX;

/// What the last page was made from.
#[derive(PartialEq)]
struct Made {
    revision: u64,
    palette: Palette,
    scale: f32,
    /// The nodes that the page leaves out, in order. `visibility` changes them between two revisions.
    apart: Vec<u32>,
    parts: Vec<u32>,
    /// The nodes that are over what the host has painted, for each of its sheets, in order.
    raised: Vec<Vec<u32>>,
    links: Vec<Links>,
    /// The boxes that have left it.
    left: Vec<u64>,
    /// The boxes that are turned, and what motion shows of which nodes, both in order.
    turned: Vec<u32>,
    played: Vec<(u32, std::mem::Discriminant<Other>)>,
}

/// A text with links: its node, the bytes of those in its words, and whether it is shown dark.
type Links = (u32, Vec<Range<usize>>, bool);

/// The page of one window, on the thread that has its engine.
pub(crate) struct Uniform {
    reader: uniform::Reader<File>,
    artwork: Arc<Artwork>,
    files: Files,
    /// Where the boxes of each text's links are in it, for the revision that they were found in.
    lines: (u64, HashMap<u32, uniform::Lines>),
    made: Option<Made>,
    turned: Turned,
    sheets: Sheets,
    /// The colours of the node that the walk is at.
    dark: bool,
    links: Vec<Links>,
    /// The sticky boxes that are not where their scroller has them, and how far below the window's top each
    /// would be and is.
    stuck: Vec<(u32, [f32; 2])>,
    /// The boxes that have left the page and still show, and whether the walk is in the last of them.
    left: Vec<Left>,
    leaves: bool,
    /// The scene with places for them, and the revision and the boxes that it is of.
    with: Option<(u64, Vec<u64>, Rc<Snapshot>)>,
    presenter: Option<Presenter>,
    /// The pixels of the display that a CSS pixel takes.
    pub scale: f32,
    /// What the page shows otherwise while an element is in a state, those states, and the ones that it was
    /// last shown in.
    looks: Vec<Look>,
    states: BTreeSet<(State, u32)>,
    shown: Vec<(State, u32)>,
}

impl Uniform {
    pub fn new(artwork: Arc<Artwork>, files: Files, dpi: u32) -> Self {
        Self {
            reader: reader(&artwork),
            artwork,
            files,
            lines: Default::default(),
            made: None,
            turned: Turned::default(),
            sheets: Sheets::default(),
            dark: false,
            links: Vec::new(),
            stuck: Vec::new(),
            left: Vec::new(),
            leaves: false,
            with: None,
            presenter: None,
            scale: dpi as f32 / 96.,
            looks: Vec::new(),
            states: BTreeSet::new(),
            shown: Vec::new(),
        }
    }

    /// Show the page in a window from now on.
    pub fn present(&mut self, presenter: Presenter) {
        self.presenter = Some(presenter);
    }

    /// What the window shows without its child windows.
    #[cfg(feature = "authored-tests")]
    pub fn picture(&self) -> Option<present::Picture> {
        self.presenter.as_ref()?.picture()
    }

    /// Whether the window shows nothing until it gets all of the page again.
    pub fn is_lost(&self) -> bool {
        self.presenter.as_ref().is_some_and(Presenter::is_lost)
    }

    /// Start a walk over the page.
    pub fn begin<C: Calls>(&mut self, host: &Host<C>) {
        self.links.clear();
        self.stuck.clear();
        self.left.clear();
        self.sheets.begin();
        self.look(host);
    }

    /// Read what the states change of the page.
    fn look<C: Calls>(&mut self, host: &Host<C>) {
        self.looks = looks(host, host.palette());
        let states = self.looks.iter();
        self.states = states.map(|look| (look.state, look.element)).collect();
    }

    /// What the states of elements make of each box now.
    pub fn stated<C: Calls>(&mut self, host: &Host<C>) -> HashMap<u32, Stated> {
        if host.stale() {
            self.look(host);
        }
        turned::stated(&self.looks, &self.now(host), |node| {
            host.palette_at(node).dark
        })
    }

    /// Whether the page shows a node otherwise under the pointer.
    pub fn hovers(&self, id: u32) -> bool {
        self.states.contains(&(State::Over, id))
    }

    /// Whether elements that the page then shows otherwise came into a state, or left one.
    pub fn turns<C: Calls>(&self, host: &Host<C>) -> bool {
        self.presenter.is_some() && self.now(host) != self.shown
    }

    /// The states that change the page now.
    fn now<C: Calls>(&self, host: &Host<C>) -> Vec<(State, u32)> {
        let over = host.hovered().map(|node| (State::Over, node));
        let keyed = host.view().focus.map(|node| (State::Keyed, node));
        let held = host.active().map(|node| (State::Held, node));
        let all = over.chain(keyed).chain(held);
        all.filter(|state| self.states.contains(state)).collect()
    }

    /// What the walk comes to next is a box that has left the page, or the page again.
    pub fn leaves(&mut self, left: Option<&Leaving>) {
        self.leaves = left.is_some();
        let taken = self.left.iter().map(Left::count).sum();
        self.left.extend(left.map(|left| Left::new(left, taken)));
    }

    /// The box that has left the page, if the walk is in one.
    fn leaving(&mut self) -> Option<&mut Left> {
        self.left.last_mut().filter(|_| self.leaves)
    }

    /// A node shows something in a part of the page, which may hide all that is under it. Says whether the
    /// host paints it on another sheet than the one that the frame has.
    pub fn shows(&mut self, id: u32, kind: Kind, seen: Rect, hides: bool) -> bool {
        let id = self.leaving().map_or(id, |left| left.name);
        match kind {
            Kind::Canvas | Kind::Video | Kind::WebView => self.sheets.paint(seen),
            _ if kind.drawn_by_role() => self.sheets.paint(seen),
            _ => {
                self.sheets.show(id, seen, hides);
                false
            }
        }
    }

    /// The same for a box that a transform moves with all that is in it, of which the host may paint something.
    pub fn shows_posed(&mut self, id: u32, seen: Rect, paints: bool) -> bool {
        let id = self.leaving().map_or(id, |left| left.name);
        self.sheets.show(id, seen, false);
        paints && self.sheets.paint(seen)
    }

    /// Give the frame that sheet.
    pub fn turn(&mut self, frame: &mut Frame) {
        self.sheets.turn(frame);
    }

    /// Whether the renderer draws what this node shows.
    pub fn draws(&mut self, kind: Kind, palette: Palette) -> bool {
        self.dark = palette.dark;
        matches!(kind, Kind::Image | Kind::Svg)
    }

    /// A sticky box is not where its scroller has it.
    pub fn sticks(&mut self, id: u32, from: f32, to: f32) {
        // What is in a box that has left the page stays where it was.
        let id = match self.leaving() {
            Some(left) if left.id() == id => left.name,
            Some(_) => return,
            None => id,
        };
        self.stuck.push((id, [from, to]));
    }

    /// The next boxes are above all that was drawn so far.
    pub fn lift(&mut self, frame: &mut Frame, boxes: &[(u32, (f32, f32))]) {
        self.sheets.lift(frame, boxes);
    }

    /// All that was drawn so far shows blurred by so many device pixels.
    pub fn blur(&mut self, frame: &mut Frame, by: f32) {
        self.sheets.blur(frame, by);
    }

    /// Find the links in a text that the renderer draws. Says whether this is one.
    pub fn text(&mut self, view: &View<'_>, label: Label<'_>) -> bool {
        let item = view.snapshot.item(label.id);
        let kind = item.and_then(|item| Kind::of(item.node.kind));
        if label.button || kind != Some(Kind::Text) {
            return false;
        }
        if !label.runs.iter().any(|run| run.tracks_hits()) {
            return true;
        }
        let links = label.runs.iter().filter(|run| run.is_link(view));
        let links: Vec<_> = links.map(|run| run.bytes.clone()).collect();
        let links = (label.id, links, self.dark);
        if let Some(left) = self.leaving() {
            left.links.push(links);
            return true;
        }
        let revision = view.snapshot.header.revision;
        if self.lines.0 != revision {
            self.lines = (revision, HashMap::new());
        }
        let lines = self.lines.1.entry(label.id).or_insert_with(|| {
            let row = view.snapshot.row::<GlyphLines>(label.id);
            let text = row.and_then(|(_, text)| exgl::decode_base64(text).ok());
            text.map(|text| uniform::Lines(text)).unwrap_or_default()
        });
        let insets = view.companion.insets.get(&label.id);
        let [top, _, _, left] = insets.copied().unwrap_or_default();
        let corner = [label.rect.x as f32 - left, label.rect.y as f32 - top];
        for run in label.runs.iter().filter(|run| run.tracks_hits()) {
            for [x, y, to_x, to_y] in lines.boxes(&run.bytes) {
                let [left, top] = [corner[0] + x, corner[1] + y];
                run.record_hit(Rect::snap(left, top, to_x - x, to_y - y));
            }
        }
        if !links.1.is_empty() {
            self.links.push(links);
        }
        true
    }

    /// Show what the walk found, in a window of this size in pixels.
    pub fn show<C: Calls>(
        &mut self,
        host: &Host<C>,
        palette: Palette,
        frame: &mut Frame,
        size: (u32, u32),
        changes: &Changes<'_>,
    ) -> Result<(), String> {
        let update = self.update(host, palette, frame, size, changes);
        match &self.presenter {
            Some(presenter) => presenter.show(update),
            None => Ok(()),
        }
    }

    fn update<C: Calls>(
        &mut self,
        host: &Host<C>,
        palette: Palette,
        frame: &mut Frame,
        (width, height): (u32, u32),
        changes: &Changes<'_>,
    ) -> present::Update {
        let fresh = self.is_lost() || self.made.is_none();
        if fresh {
            self.reader = reader(&self.artwork);
            self.made = None;
            self.sheets.forget();
        }
        let sheets = self.sheets.end(frame);
        let mut left = std::mem::take(&mut self.left);
        let new = self.follow_pictures(host, &left, fresh);
        let revision = host.snapshot().header.revision;
        let keys: Vec<u64> = left.iter().map(Left::key).collect();
        let with = self
            .with
            .take()
            .filter(|(of, had, _)| *of == revision && *had == keys);
        let with = with.filter(|_| !left.is_empty()).or_else(|| {
            let with = (!left.is_empty()).then(|| left::with(host.snapshot(), &left))?;
            let said = with.map_err(|why| eprintln!("The uniform renderer shows no exit: {why}"));
            Some((revision, keys, Rc::new(said.ok()?)))
        });
        if with.is_none() {
            left.clear();
        }
        self.with = with.clone();
        let scene = with.as_ref().map_or(host.snapshot(), |(.., scene)| scene);
        let opacity = opacity(scene, host.companion(), palette);
        let sidebar = sidebar(host);
        let boxes = sheets.iter().flat_map(|sheet| &sheet.boxes);
        let boxes = boxes.map(|(node, _)| *node);
        let boxes = boxes.chain(sidebar.map(|(aside, _)| aside));
        let tops: HashSet<u32> = boxes.clone().collect();
        let before = &self.turned;
        let mut own = self.stuck(host, scene);
        own.extend(left.iter().map(|left| (left.name, 0.)));
        let effect = |node| match left.iter().find(|left| left.name == node) {
            Some(left) => left.effect(palette),
            None => (changes.effect).map_or_else(Default::default, |effect| effect(node)),
        };
        let effect = match left.is_empty() {
            true => changes.effect,
            false => Some(&effect as _),
        };
        let changes = Changes { effect, ..*changes };
        let nodes = (0..scene.node_count()).filter_map(|place| scene.item_at(place));
        let mut now = changes.find(
            (scene, nodes.map(|item| item.node.node)),
            &opacity,
            &self.looks,
            before,
            self.scale,
            &tops,
            &own,
        );
        if palette.contrast().is_some() {
            let coloured = |look: &Look| matches!(look.other, Other::Background(_));
            now.played.retain(|look| !coloured(look));
        }
        let before = std::mem::replace(&mut self.turned, now);
        let mut turned: Vec<u32> = self.turned.poses.keys().copied().collect();
        turned.sort_unstable();
        let played = self.turned.played.iter();
        // A sticky box, or one that has left the page, is raised with all that is in it.
        let whole = |node: u32| {
            let around = std::iter::successors(Some(node), |node| scene.parent(*node));
            let around = around.filter(|node| own.iter().any(|(other, _)| other == node));
            match own.is_empty() {
                true => node,
                false => around.last().unwrap_or(node),
            }
        };
        // One that several sheets would have over them is over the lowest.
        let mut all = BTreeSet::new();
        let raised = sheets.iter().map(|sheet| {
            let nodes = sheet.raised.iter().map(|(node, _)| whole(*node));
            let new: BTreeSet<u32> = nodes.filter(|node| !all.contains(node)).collect();
            all.extend(&new);
            new.into_iter().collect()
        });
        let raised = raised.collect();
        let all: Vec<u32> = all.into_iter().collect();
        let mut apart = host.apart();
        apart.sort_unstable();
        let made = Made {
            revision,
            palette,
            scale: self.scale,
            apart,
            parts: boxes.collect(),
            raised,
            links: std::mem::take(&mut self.links),
            left: left.iter().map(Left::key).collect(),
            turned,
            played: played
                .filter(|look| !self.looks.iter().any(|other| other.alike(look)))
                .map(|look| (look.node, std::mem::discriminant(&look.other)))
                .collect(),
        };
        let again = new || self.made.as_ref() != Some(&made);
        let faded = faded(scene, host.companion(), palette);
        let mut looks = self.looks.clone();
        looks.extend(&self.turned.played);
        looks.sort_by_key(|look| look.node);
        let known = uniform::Known {
            layers: &made.apart,
            moving: &[],
            links: &made.links,
            faded: &faded,
            looks: &looks,
            lines: &[],
            posed: &made.turned,
            raised: &all,
            framed: &[],
            over: &[],
            colours: Colours {
                of: &colours(scene, host.companion(), palette),
                all: varies(host.companion(), palette),
            },
            forced: palette.contrast().map(|system| system.link),
        };
        let scheme = scheme(palette);
        let (reader, scale, now) = (&mut self.reader, self.scale, &self.turned);
        // A part, or what of it is raised over a sheet: which one of those over it, and the nodes.
        let mut part =
            |top: Option<u32>, (x, y): (f32, f32), within, raised: Option<(u32, &[u32])>| {
                let frame = top.and_then(|top| scene.window_frame(top));
                let [left, above] = frame.map_or([0.; 2], |(left, top, ..)| [left, top]);
                let place = [left - x, above - y];
                let ground = top.is_none() && raised.is_none();
                let ground = ground.then(|| palette.canvas().to_be_bytes());
                let sheet = match top.filter(|top| now.poses.contains_key(top)) {
                    Some(top) => {
                        let mut played = now.played.iter().filter(|look| look.node == top);
                        let own = played.find_map(Look::opacity).map(|(_, own)| own);
                        let own = own.unwrap_or_else(|| opacity(top, None));
                        Some(uniform::Sheet::of_posed(top, own))
                    }
                    None if !again => None,
                    None => match raised {
                        Some((_, raised)) => {
                            let known = uniform::Known { raised, ..known };
                            reader.read_raised(scene, top, &known, scheme, scale)
                        }
                        None => reader.read(scene, top, &known, scheme, scale),
                    },
                };
                uniform::Part {
                    name: match raised {
                        Some((nth, _)) => !top.unwrap_or(PAGE) ^ nth << 24,
                        None => top.unwrap_or(PAGE),
                    },
                    sheet,
                    corner: place.map(|by| (by * scale).round() as i32),
                    ground: ground.map(|[red, green, blue, _]| [red, green, blue]),
                    within,
                }
            };
        let across = |x: u32| (x as f32 * scale).round() as i32;
        let [right, bottom] = [width, height].map(|side| side as i32);
        let boxes: Vec<_> = sheets.iter().map(|sheet| sheet.boxes.clone()).collect();
        let storeys = sheets.into_iter().zip(&made.raised).enumerate();
        let storeys = storeys.map(|(at, (sheet, raised))| {
            // The storey that shows the boxes of this one.
            let lowest = at - sheet.nth as usize;
            let mut parts = |raised| match lowest {
                0 => match sidebar {
                    // The host draws a line in the last pixels of the sidebar.
                    Some((aside, wide)) => {
                        let page = [across(wide), 0, right, bottom];
                        let beside = [0, 0, across(wide - 1), bottom];
                        vec![
                            part(None, (wide as f32, 0.), Some(page), raised),
                            part(Some(aside), (0., 0.), Some(beside), raised),
                        ]
                    }
                    None => vec![part(None, (0., 0.), None, raised)],
                },
                _ => {
                    let boxes = boxes[lowest].iter();
                    let boxes = boxes.map(|(top, place)| part(Some(*top), *place, None, raised));
                    boxes.collect()
                }
            };
            uniform::Storey {
                blur: (sheet.blur > 0.).then_some(uniform::Blur {
                    by: sheet.blur,
                    with: crate::backdrop::soften,
                }),
                parts: match sheet.nth {
                    0 => parts(None),
                    _ => vec![],
                },
                raised: match raised.is_empty() {
                    true => vec![],
                    false => parts(Some((sheet.nth, raised))),
                },
                over: sheet.changes,
            }
        });
        let storeys = storeys.collect();
        // The page of a raised box has the box itself too.
        let inside = uniform::Known {
            raised: &[],
            ..known
        };
        let reads = |node| again || before.upright.get(&node) != now.upright.get(&node);
        let live = made.turned.iter();
        let live = live.filter(|node| !left.iter().any(|left| left.name == **node));
        let turned = live.map(|node| {
            let (scale, by) = now.upright[node];
            let sheet =
                reads(*node).then(|| reader.read_posed(scene, *node, &inside, scheme, scale, by));
            uniform::Turned {
                node: *node,
                sheet: sheet.flatten(),
                scale,
                by,
                pose: now.poses[node],
            }
        });
        let mut turned: Vec<_> = turned.collect();
        let mut played = now.played.clone();
        for left in &left {
            let (pages, more) = left.pages(reader, (now, scene), reads, palette, scale);
            turned.extend(pages);
            played.extend(more);
        }
        self.made = Some(made);
        self.shown = self.now(host);
        let items = (0..scene.node_count()).filter_map(|place| scene.item_at(place));
        let scrollers = items.filter(|item| item.node.flags & flag::SCROLLS != 0);
        let scrolled = scrollers.map(|item| {
            let by = host.scrolled(item.node.node);
            (item.node.node, by.map(|by| -(by * scale).round() as i32))
        });
        let scrolled = scrolled.filter(|(_, by)| *by != [0; 2]).collect();
        present::Update {
            fresh,
            frame: uniform::Update {
                size: [width, height],
                storeys,
                turned,
                scale,
                played,
                scrolled,
                states: self.shown.clone(),
            },
        }
    }

    /// How many CSS pixels below its place each sticky box shows. It ends on the same pixel of the display
    /// wherever its scroller is, though the scroller moves by whole pixels.
    fn stuck<C: Calls>(&self, host: &Host<C>, scene: &Snapshot) -> Vec<(u32, f64)> {
        let pixels = |by: f32| (by * self.scale).round();
        let stuck = self.stuck.iter().filter_map(|(node, [from, to])| {
            let (_, place, ..) = scene.window_frame(*node)?;
            let around = std::iter::successors(scene.parent(*node), |node| scene.parent(*node));
            let (mut scrolled, mut shown) = (0., pixels(place));
            for [_, by] in around.map(|node| host.scrolled(node)) {
                scrolled += by;
                shown -= pixels(by);
            }
            // The place of the dialog that it is in.
            shown += pixels(from + scrolled - place);
            Some((
                *node,
                f64::from(pixels(*to) - shown) / f64::from(self.scale),
            ))
        });
        stuck.collect()
    }

    /// Give the reader the files of new pictures, and forget those that no image names.
    fn follow_pictures<C: Calls>(&mut self, host: &Host<C>, left: &[Left], fresh: bool) -> bool {
        let named = host.companion().nodes.values();
        let named = named.filter_map(|m| m.image_source.as_deref());
        let named: HashSet<&str> = named.chain(left.iter().flat_map(Left::sources)).collect();
        self.files.follow(&mut self.reader, &named, fresh)
    }
}

/// The aside that the window shows at the left of the page, and the width of its place there.
fn sidebar<C: Calls>(_host: &Host<C>) -> Option<(u32, u32)> {
    #[cfg(feature = "custom-sidebar")]
    return _host.sidebar_beside_page();
    #[cfg(not(feature = "custom-sidebar"))]
    None
}

fn scheme(palette: Palette) -> uniform::Scheme {
    match palette.dark {
        true => uniform::Scheme::Dark,
        false => uniform::Scheme::Light,
    }
}

/// The opacity of each node, or what it is when motion shows another as the node's own. It is as the host itself
/// fades what it paints, so that a disabled control is faint too.
fn opacity<'a>(
    scene: &'a Snapshot,
    companion: &'a TerminalCompanion,
    palette: Palette,
) -> impl Fn(u32, Option<f32>) -> f32 + 'a {
    move |node, own| {
        let (Some(item), Some(meta)) = (scene.item(node), companion.node(node)) else {
            return own.unwrap_or(1.);
        };
        let styled = meta.disabled_styled || palette.contrast().is_some();
        item.node.drawn_opacity(own.unwrap_or(meta.opacity), styled)
    }
}

/// The nodes that show through, in order, each with its opacity.
fn faded(scene: &Snapshot, companion: &TerminalCompanion, palette: Palette) -> Vec<(u32, f32)> {
    let opacity = opacity(scene, companion, palette);
    let nodes = companion.nodes.keys().copied();
    let nodes = nodes.filter(|node| scene.item(*node).is_some());
    let faded = nodes.map(|node| (node, opacity(node, None)));
    let mut faded: Vec<_> = faded.filter(|(_, opacity)| *opacity < 1.).collect();
    faded.sort_unstable_by_key(|(node, _)| *node);
    faded
}

/// Each node's colours, as the host has them for what it paints itself.
fn colours<'a>(
    scene: &'a Snapshot,
    companion: &'a TerminalCompanion,
    palette: Palette,
) -> impl Fn(u32, Use, u32, [u32; 2]) -> Option<[u32; 2]> + 'a {
    let palettes = palette.each(scene, companion);
    move |node, of, role, own| {
        let palette = palettes(node);
        let role = exact_scene::ColourRole::of(role)?;
        let colour = match of {
            Use::Ground => palette.shade(role, own, |c| c.window),
            Use::Edge => palette.shade(role, own, |c| c.text),
            Use::Ink | Use::Tint => palette.words(role, own),
            Use::Line if palette.contrast().is_some() => return None,
            Use::Line | Use::Own => palette.role(role).unwrap_or_else(|| palette.pick(own)),
        };
        Some([colour; 2])
    }
}

/// Whether a part of the page has other colours than its scheme says.
fn varies(companion: &TerminalCompanion, palette: Palette) -> bool {
    companion.has_colour_scopes() || palette.contrast().is_some()
}

/// What the page shows otherwise under the pointer, with the keyboard's focus and while pressed.
fn looks<C: Calls>(host: &Host<C>, palette: Palette) -> Vec<Look> {
    let scene = host.snapshot();
    let colours = Colours {
        of: &colours(scene, host.companion(), palette),
        all: varies(host.companion(), palette),
    };
    let mut looks = uniform::hovered(scene, colours);
    for (node, meta) in &host.companion().nodes {
        if let Some(held) = meta.held.as_deref() {
            for (state, row) in [(State::Keyed, held.focus), (State::Held, held.press)] {
                looks.extend(Look::of(scene, state, *node, &row, colours));
            }
        }
    }
    if palette.contrast().is_some() {
        // The system's colours replace the app's in each state too.
        looks.retain(|look| matches!(look.other, Other::Opacity(_) | Other::Scale(_)));
    }
    looks.sort_by_key(|look| look.node);
    looks
}

/// A failed boot must join the font worker too. A page that never made a shaper has no worker.
pub(crate) struct Opening;

impl Drop for Opening {
    fn drop(&mut self) {
        uniform::finish_fonts();
    }
}

/// Has the page say what the renderer reads: its text is measured in the fonts that are drawn, among them those
/// of the app, and a symbol has the name of its drawing in the app's package.
pub(crate) fn prepare(
    engine: &mut exact_core_engine::CoreEngine,
    packed: Option<Arc<crate::Fonts>>,
) {
    engine.set_portable_symbols(true);
    engine.set_tier2_layout_factory(
        Box::new(move || {
            let packed = packed.clone().map(|fonts| fonts as Arc<_>);
            let shaper = Rc::new(RefCell::new(uniform::shaper(packed)));
            exact_core_layout::driver_all_with_inline(shaper)
        }),
        Box::new(()),
    );
}

fn reader(artwork: &Artwork) -> uniform::Reader<File> {
    let mut vectors = uniform::Vectors::default();
    for (site, drawing) in artwork.vectors() {
        vectors.insert(*site, drawing.clone());
    }
    for (name, drawing) in artwork.symbols() {
        vectors.symbol(name, |_| drawing);
    }
    uniform::Reader::new(vectors, uniform::letter)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct App(Arc<Artwork>);
    impl Calls for App {
        fn call(&mut self, source: &str, args: &[exact_plan::Value], answer: crate::Answer) {
            ().call(source, args, answer);
        }
    }
    impl crate::Sources for App {
        const NAMES: &'static [&'static str] = &[];
        fn artwork(&self) -> Option<&Arc<Artwork>> {
            Some(&self.0)
        }
    }

    #[test]
    fn a_symbol_has_the_drawing_of_its_portable_name() {
        let body = "image \"symbol:plus\" alt=\"Add\" width=20 height=20";
        let plan = contract::compile(&format!("component App:\n  view:\n    {body}\n")).unwrap();
        let line = exact_vector::lower::template("0 0 24 24", "M5 5H19V19Z", false).unwrap();
        let line = exact_vector::record::try_encode(&line).unwrap();
        let symbols = [("add".to_owned(), line)].into();
        let artwork = Artwork::read(Default::default(), &symbols, &Default::default());
        let app = App(artwork.unwrap().into());
        let mut reader = reader(&app.0);
        let display = crate::Display::with_calls(plan, app, (200, 100), 96, || {}).unwrap();
        let (scene, known) = (display.host.snapshot(), uniform::Known::default());
        let sheet = reader.read(scene, None, &known, uniform::Scheme::Light, 1.);
        assert_eq!(sheet.unwrap().page.items.len(), 1);
    }

    #[cfg(feature = "pointers")]
    #[test]
    fn a_box_leaves_the_page_once_its_visibility_hides_it() {
        let source = r#"component App:
  state open = true
  action close:
    open = false
  view:
    column:
      button "Close" testId="close" press=close
      text "Saved" testId="saved" visibility=(open ? "visible" : "hidden") transition="visibility 0s 600ms"
"#;
        let plan = contract::compile(source).unwrap();
        let program = crate::Program::admit(plan, "/").unwrap().with_directwrite();
        let targets = crate::Targets::default();
        let display = crate::Display::start(&program, (), (200, 100), 96, targets, || {});
        let mut display = display.unwrap();
        let time = Rc::new(std::cell::Cell::new(0.));
        let clock = time.clone();
        display.motion_clock(move || clock.get());
        let apart = |display: &mut crate::Display<()>, now| {
            time.set(now);
            display
                .dispatch(crate::Input::Tick, |frame, _| Ok(frame))
                .unwrap();
            let labels = display.view.labels.as_ref().unwrap();
            let made = labels.uniform.as_ref().unwrap().made.as_ref().unwrap();
            (made.revision, made.apart.clone())
        };
        assert!(apart(&mut display, 0.).1.is_empty());
        let close = display.host.find("close").unwrap();
        display.host.press(close).unwrap();
        let (revision, nodes) = apart(&mut display, 599.);
        assert!(nodes.is_empty());
        let saved = display.host.find("saved").unwrap();
        assert_eq!(apart(&mut display, 1200.), (revision, vec![saved]));
    }

    #[cfg(feature = "pointers")]
    #[test]
    fn a_box_that_leaves_the_page_shows_until_its_exit_ends() {
        let source = r##"keyframes leave:
  to opacity=0 scale=0.5
component App:
  state shown = true
  action close:
    shown = false
  view:
    column testId="list":
      button "Close" testId="close" press=close
      if shown:
        box width=40 height=20 background-color="#00ff00" -exact-exit-animation="leave 1s linear"
"##;
        let plan = contract::compile(source).unwrap();
        let program = crate::Program::admit(plan, "/").unwrap().with_directwrite();
        let targets = crate::Targets::default();
        let display = crate::Display::start(&program, (), (200, 100), 96, targets, || {});
        let mut display = display.unwrap();
        let time = Rc::new(std::cell::Cell::new(0.));
        let clock = time.clone();
        display.motion_clock(move || clock.get());
        let [close, list] = ["close", "list"].map(|name| display.host.find(name).unwrap());
        display
            .dispatch(crate::Input::Tick, |frame, _| Ok(frame))
            .unwrap();
        display.host.press(close).unwrap();
        for now in [0., 500., 999., 1100.] {
            time.set(now);
            display
                .dispatch(crate::Input::Tick, |frame, _| Ok(frame))
                .unwrap();
            let labels = display.view.labels.as_ref().unwrap();
            let uniform = labels.uniform.as_ref().unwrap();
            assert_eq!(
                uniform.made.as_ref().unwrap().left.len(),
                usize::from(now < 1000.)
            );
            if now == 500. {
                let (.., scene) = uniform.with.as_ref().unwrap();
                let left = *scene.item(list).unwrap().children.last().unwrap();
                assert!(display.host.snapshot().item(left).is_none());
                assert_eq!(uniform.turned.poses[&left].density(true), 0.75);
                assert_eq!(
                    uniform.turned.played,
                    [Look::played(left, Other::Opacity(0.5))]
                );
            }
        }
        let labels = display.view.labels.as_ref().unwrap();
        assert!(labels.uniform.as_ref().unwrap().with.is_none());
    }

    #[test]
    fn a_sticky_box_stays_on_one_pixel_while_its_scroller_moves() {
        let source = r##"component App:
  view:
    scroll testId="port" width=200 height=60:
      box height=11
      box testId="head" position="sticky" top=0 height=20 background-color="#00ff00"
      box height=400
"##;
        let plan = contract::compile(source).unwrap();
        let program = crate::Program::admit(plan, "/").unwrap().with_directwrite();
        let targets = crate::Targets::default();
        let display = crate::Display::start(&program, (), (300, 150), 144, targets, || {});
        let mut display = display.unwrap();
        let [port, head] = ["port", "head"].map(|name| display.host.find(name).unwrap());
        let mut seen = std::collections::BTreeSet::new();
        for by in [0., 5., 8., 7., 9.] {
            let wheel = crate::Input::Wheel(20, 20, by);
            display.dispatch(wheel, |frame, _| Ok(frame)).unwrap();
            let [_, scrolled] = display.host.scrolled(port);
            seen.insert(scrolled as i32);
            let labels = display.view.labels.as_ref().unwrap();
            let turned = &labels.uniform.as_ref().unwrap().turned;
            if scrolled <= 11. {
                assert!(turned.poses.is_empty());
                continue;
            }
            let [_, by] = turned.poses[&head].at([0.; 2]);
            let top = (11.0_f32 * 1.5).round() - (scrolled * 1.5).round();
            assert_eq!(f64::from(top) + by * 1.5, 0., "{scrolled}");
            assert_eq!(turned.upright[&head], (1.5, [0.; 2]));
        }
        assert!(seen.len() > 3, "{seen:?}");
    }
}
