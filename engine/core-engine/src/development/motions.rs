//! The motions that an authored test's actions await with `motion("id", then=action)` (LLP 1172.012
//! E13). No host plays them, so the engine that the painted hosts sample times them on the test's
//! clock.
use super::*;
use exact_core::layout_seam::LayoutOutput;
use exact_core::scene_delta::columns::Value as Column;
use exact_core_plan::vocab::{PropId, StyleId};
use exact_core_plan::{node_bindings, presentation, BindingKey};
use exact_kernel_style::svg::path::parse_d_motion;
use exact_motion::engine::{LayoutCause, TransformTrack};
use exact_motion::transform::TransformList;
use exact_motion::{
    Animations, Change, Engine as Player, PathValue, Property, TransitionProperty, Transitions,
    Value as Target,
};
use exact_schema::NodeType;

/// Clock steps are sums of milliseconds, so two that name one instant can differ by rounding.
const SAME_MS: f64 = 1e-6;

/// How many answers can land at one instant. The next one then waits a frame, or two actions that
/// await each other with nothing to play would hold the clock there.
const ANSWERS: u32 = 16;
const FRAME_MS: f64 = 1000. / 60.;

#[derive(Clone, Default)]
pub(crate) struct Motions {
    player: Player,
    /// A browser keeps the time of transitions and keyframes under reduced motion. The other
    /// hosts show their end at once.
    browser: bool,
    viewport: Option<Viewport>,
    /// Each displayed element with an `id`.
    boxes: BTreeMap<Mount, Named>,
    last_key: u64,
    waits: Vec<Wait>,
    /// The instant of the last answer, and how many landed then.
    answered: (f64, u32),
}

#[derive(Clone)]
struct Named {
    key: u64,
    id: String,
    parent: Option<SlotId>,
    exit: Option<Animations>,
    list: Option<TransformTrack>,
    /// The values seen of each style that is no number. The player times a change between two
    /// of them by their places here.
    seen: Vec<(StyleId, Option<Value>)>,
}

/// Something that an element plays and that ends by itself.
#[derive(Clone, PartialEq)]
enum Track {
    Value(Property, Target),
    List(TransformList),
    Path(Arc<PathValue>),
    /// The place counts from the last entry of the name, as the player pairs the entries of an
    /// old list with those of a new one.
    Animation(String, usize),
}

/// What an element plays, each with its end in the session's milliseconds.
type Tracks = Vec<(Track, f64)>;

#[derive(Clone)]
struct Wait {
    ticket: u32,
    /// When the last of `left` ends, in the session's milliseconds.
    end: f64,
    left: Left,
}

#[derive(Clone)]
enum Left {
    Tracks(u64, Vec<Track>),
    Exit { id: String, parent: SlotId },
}

impl Motions {
    pub(super) fn new(browser: bool) -> Self {
        Self {
            browser,
            ..Self::default()
        }
    }

    /// The session opens again and plays its turns from the first.
    pub(super) fn restart(&mut self) {
        *self = Self::new(self.browser);
    }

    /// What the element plays that ends by itself. An animation that has ended stays in its list.
    fn tracks(&self, named: &Named) -> Tracks {
        if self.player.is_still() {
            return Vec::new();
        }
        let player = &self.player;
        let slots = Property::ALL.into_iter();
        let slots = slots.chain([Property::Layout, Property::Visibility]);
        let values = slots.filter_map(|slot| {
            let target = player.target(named.key, slot)?;
            Some((
                Track::Value(slot, target),
                player.transition_end(named.key, slot)?,
            ))
        });
        let list = named.list.as_ref();
        let list = list.and_then(|list| Some((Track::List(list.underway()?.clone()), list.end()?)));
        let path = player.path_ends(named.key).and_then(|(_, to)| {
            let end = player.transition_end(named.key, Property::D)?;
            Some((Track::Path(to), end))
        });
        let plays = player.animation_plays(named.key);
        let clocked = plays.iter().enumerate();
        let clocked = clocked.filter(|(_, play)| play.hold.is_none());
        let animations = clocked.map(|(at, play)| {
            let name = &play.animation.name;
            let later = plays[at + 1..].iter();
            let later = later.filter(|play| play.animation.name == *name).count();
            let track = Track::Animation(name.clone(), later);
            (track, play.end_at(player.now()))
        });
        let tracks = values.chain(list).chain(path).chain(animations);
        let tracks = tracks.map(|(track, end)| (track, end * 1000.));
        tracks.filter(|(_, end)| end.is_finite()).collect()
    }

    fn all_tracks(&self) -> BTreeMap<u64, Tracks> {
        let boxes = self.boxes.values();
        boxes.map(|named| (named.key, self.tracks(named))).collect()
    }

    /// The tracks that have yet to end.
    fn under_way<'a>(
        &self,
        tracks: &'a BTreeMap<u64, Tracks>,
        key: u64,
    ) -> impl Iterator<Item = &'a (Track, f64)> + Clone {
        let now = self.player.now() * 1000. + SAME_MS;
        let tracks = tracks.get(&key).map_or(&[][..], Vec::as_slice);
        tracks.iter().filter(move |(_, end)| *end > now)
    }

    /// Follow the ends of the awaited tracks. New timing can move them, also to an instant that
    /// has passed. Returns the tickets of those that a later change took over.
    fn retime(&mut self, tracks: &BTreeMap<u64, Tracks>) -> Vec<u32> {
        let mut cut = Vec::new();
        self.waits.retain_mut(|wait| {
            let Left::Tracks(key, left) = &wait.left else {
                return true;
            };
            let playing = tracks.get(key).map_or(&[][..], Vec::as_slice);
            let mut ends = Vec::new();
            for track in left {
                let Some((_, end)) = playing.iter().find(|(t, _)| t == track) else {
                    cut.push(wait.ticket);
                    return false;
                };
                ends.push(*end);
            }
            wait.end = ends.into_iter().reduce(f64::max).unwrap_or(wait.end);
            true
        });
        cut
    }
}

/// Whether an `svg` draws this element, which has no layout of its own.
fn in_drawing(node_type: u8) -> bool {
    let kind = NodeType::from_wire(node_type);
    kind.is_some_and(|k| k == NodeType::SvgGroup || k.is_svg_shape())
}

/// The slot that times an element's `filter`, which the player has none for: one that the
/// element has no style for.
fn filter_slot(node_type: u8) -> Property {
    match in_drawing(node_type) {
        true => Property::TintColor,
        false => Property::R,
    }
}

/// The player's slot for a style whose change it times without knowing the distance.
fn paint_slot(style: StyleId, filter: Property) -> Option<Property> {
    Some(match style {
        StyleId::TextColor => Property::Color,
        StyleId::BackgroundColor => Property::BackgroundColor,
        StyleId::BorderColorTop => Property::BorderTopColor,
        StyleId::BorderColorRight => Property::BorderRightColor,
        StyleId::BorderColorBottom => Property::BorderBottomColor,
        StyleId::BorderColorLeft => Property::BorderLeftColor,
        StyleId::TintColor => Property::TintColor,
        StyleId::BoxShadow => Property::BoxShadow,
        StyleId::FontWeight => Property::FontWeight,
        StyleId::FontStretch => Property::FontStretch,
        StyleId::FontVariationSettings => Property::FontVariationSettings,
        StyleId::Fill => Property::Fill,
        StyleId::Filter => filter,
        StyleId::Stroke => Property::Stroke,
        StyleId::StrokeDashoffset => Property::StrokeDashoffset,
        StyleId::R => Property::R,
        StyleId::Cx => Property::Cx,
        StyleId::Cy => Property::Cy,
        StyleId::X => Property::X,
        StyleId::Y => Property::Y,
        StyleId::Rx => Property::Rx,
        StyleId::Ry => Property::Ry,
        _ => return None,
    })
}

fn transitions(text: &str, filter: Property) -> Transitions {
    let mut list = Transitions::parse(text).unwrap_or(Transitions::NONE);
    for transition in &mut list.0 {
        if transition.property == TransitionProperty::Filter {
            transition.property = TransitionProperty::Property(filter);
        }
    }
    list
}

/// The `d` of an SVG path, unless its data has an error.
fn path(row: &TextNode) -> Option<PathValue> {
    let columns = row.properties.carried()?;
    match columns.get(PropId::D as u16)? {
        Column::Str(d) => d.with_str(parse_d_motion),
        _ => None,
    }
}

fn frame(layout: &LayoutOutput) -> Target {
    let rect = &layout.rect;
    let [x, y, w, h] = [rect.x, rect.y, rect.width, rect.height].map(|v| f64::from(v) / 64.);
    Target::four(x, y, w, h)
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// When the next motion that an action of the authored test awaits has ended.
    pub fn next_motion_end(&self) -> Option<f64> {
        let motions = self.inspect.dev.as_ref()?.motions.as_ref()?;
        motions.waits.iter().map(|w| w.end).reduce(f64::min)
    }

    /// The report of the awaited motion that ended first, if one has ended by now.
    pub fn ended_motion(&self) -> Option<Event> {
        let motions = self.inspect.dev.as_ref()?.motions.as_ref()?;
        let now = self.now_ms() + SAME_MS;
        let ended = motions.waits.iter().filter(|wait| wait.end <= now);
        let first = ended.min_by(|a, b| a.end.total_cmp(&b.end))?;
        Some(Event::MotionEnd {
            revision: 0,
            ticket: first.ticket,
            finished: true,
        })
    }

    /// Stop waiting for this motion of an authored test. False for a motion that a host plays.
    pub(crate) fn end_test_motion(&mut self, ticket: u64) -> bool {
        let now = self.now_ms();
        let dev = self.inspect.dev.as_mut();
        let Some(motions) = dev.and_then(|dev| dev.motions.as_mut()) else {
            return false;
        };
        let found = motions.waits.iter();
        let Some(at) = found.map(|w| u64::from(w.ticket)).position(|t| t == ticket) else {
            return false;
        };
        motions.waits.remove(at);
        let (last, count) = motions.answered;
        let same = now - last < SAME_MS;
        motions.answered = (now, if same { count + 1 } else { 1 });
        true
    }

    /// Play what this turn or viewport sample changed on the named elements, and wait for the
    /// motions that the turn's actions await.
    pub(crate) fn play_motions(&mut self) {
        if self.session.is_none() {
            return;
        }
        let dev = self.inspect.dev.as_mut();
        let Some(mut motions) = dev.and_then(|dev| dev.motions.take()) else {
            return;
        };
        for ticket in self.follow_motions(&mut motions) {
            self.session.as_mut().unwrap().forget_motion(ticket);
        }
        self.inspect.dev.as_mut().unwrap().motions = Some(motions);
    }

    /// Returns the tickets of the motions that this turn stopped.
    fn follow_motions(&mut self, motions: &mut Motions) -> Vec<u32> {
        let now = self.now_ms();
        let reduced = exact_plan_analysis::viewport::Preferences::from_bits(
            self.viewport_sample().preferences,
        )
        .reduced_motion;
        let session = self.session.as_mut().expect("open test");
        let commands = session.drain_command_overloads(|name, n| {
            name == "motion" && n == 1 || name.starts_with(exact_plan::MOTION_THEN)
        });
        // `motion(transition="none")` skips the transitions of this update.
        let skip = commands.iter().any(|(name, _)| name == "motion");
        let session = self.session.as_ref().expect("open test");
        let reader = session.reader();

        let _ = motions.player.advance(now / 1000.);
        for named in motions.boxes.values_mut() {
            if let Some(list) = &mut named.list {
                list.present(&motions.player);
            }
        }
        // What has ended by now ended before this turn's changes.
        motions.player.set_still(reduced && !motions.browser);
        let before = motions.all_tracks();
        let mut waits = std::mem::take(&mut motions.waits);
        for wait in &mut waits {
            match &mut wait.left {
                Left::Tracks(key, left) => {
                    let playing = motions.under_way(&before, *key);
                    let played = !left.is_empty();
                    left.retain(|track| playing.clone().any(|(t, _)| t == track));
                    if played && left.is_empty() {
                        wait.end = wait.end.min(now);
                    }
                }
                Left::Exit { .. } if motions.player.is_still() => wait.end = wait.end.min(now),
                Left::Exit { .. } => {}
            }
        }
        motions.waits = waits;

        let viewport = Some(self.current_viewport());
        let cause = if motions.viewport == viewport {
            LayoutCause::Application
        } else {
            LayoutCause::Environment
        };
        motions.viewport = viewport;
        let shown = crate::wake::Shown::new(session.open_modals().unwrap_or(&[]));
        let mut gone = std::mem::take(&mut motions.boxes);
        for slot in self.mounted_slots(&reader) {
            let Some(row) = reader.get(slot) else {
                continue;
            };
            let Ok(Some(id)) = row.properties.owned(StringProperty::Id) else {
                continue;
            };
            let displayed = self.judge_wake(&reader, &shown, self.drawn_by(slot));
            // As in CSS, motion starts afresh when a hidden element is shown.
            if !displayed.is_some_and(|row| row.eligible) {
                continue;
            }
            let at = mount(&row, &session.style_reader());
            let mut named = gone.remove(&at).unwrap_or_else(|| {
                motions.last_key += 1;
                Named {
                    key: motions.last_key,
                    id: String::new(),
                    parent: None,
                    exit: None,
                    list: None,
                    seen: Vec::new(),
                }
            });
            named.id = id;
            named.parent = row.layout.as_ref().and_then(|layout| layout.parent);
            self.observe_named(&mut motions.player, &mut named, &row, skip, cause);
            motions.boxes.insert(at, named);
        }
        for named in gone.values() {
            motions.player.remove(named.key);
        }
        gone.retain(|&(slot, generation), _| {
            let row = reader.get(slot);
            !row.is_some_and(|row| mount(&row, &session.style_reader()).1 == generation)
        });

        let after = motions.all_tracks();
        let mut stopped = motions.retime(&after);
        motions.waits.retain(|wait| {
            let Left::Exit { id, parent } = &wait.left else {
                return true;
            };
            // Another card with the id takes its place, or its parent leaves with it.
            let over = wait.end <= now + SAME_MS;
            let stays = over
                || !motions.boxes.values().any(|named| named.id == *id)
                    && reader.get(*parent).is_some();
            if !stays {
                stopped.push(wait.ticket);
            }
            stays
        });
        let (last, count) = motions.answered;
        let busy = now - last < SAME_MS && count >= ANSWERS;
        let at_once = if busy { now + FRAME_MS } else { now };
        for (_, args) in commands {
            let [ticket, id] = args.as_slice() else {
                continue;
            };
            let (Some(ticket), Some(id)) = (ticket.as_number(), id.as_str()) else {
                continue;
            };
            let (end, left) = match self.awaited(motions, id) {
                Some(key) => {
                    let had = motions.under_way(&before, key);
                    let new = motions.under_way(&after, key);
                    let new = new.filter(|(track, _)| !had.clone().any(|(t, _)| t == track));
                    let new: Vec<_> = new.cloned().collect();
                    let ends = new.iter().map(|track| track.1);
                    let end = ends.reduce(f64::max).unwrap_or(at_once);
                    let left = new.into_iter().map(|track| track.0).collect();
                    (end, Left::Tracks(key, left))
                }
                None => {
                    let mut exits = gone.values().filter(|named| named.id == id);
                    let exit = exits.next().filter(|_| exits.next().is_none());
                    let exit = exit
                        .filter(|_| !motions.player.is_still())
                        .and_then(|named| {
                            let parent = named.parent.filter(|&at| reader.get(at).is_some())?;
                            Some((named.exit.as_ref()?.end_time() * 1000., parent))
                        });
                    match exit {
                        Some((ms, parent)) => {
                            let id = id.to_owned();
                            ((now + ms).max(at_once), Left::Exit { id, parent })
                        }
                        None => (at_once, Left::Tracks(0, Vec::new())),
                    }
                }
            };
            motions.waits.push(Wait {
                ticket: ticket as u32,
                end,
                left,
            });
        }
        stopped
    }

    /// The element that shows this one: the `svg` around a shape.
    fn drawn_by(&self, slot: SlotId) -> SlotId {
        let core = self.session.as_ref().expect("open test").core();
        let reader = core.reader();
        let mut at = slot;
        while let Some((_, site)) = self.view.sites.site(core, at) {
            let row = reader.get(at).filter(|_| in_drawing(site.node_type));
            match row.and_then(|row| row.layout?.parent) {
                Some(parent) => at = parent,
                None => break,
            }
        }
        at
    }

    /// The only displayed element with this id, or the only one of the page in front.
    fn awaited(&self, motions: &Motions, id: &str) -> Option<u64> {
        let named = || motions.boxes.iter().filter(|(_, named)| named.id == id);
        let only = |mut found: Vec<u64>| found.pop().filter(|_| found.is_empty());
        only(named().map(|(_, named)| named.key).collect()).or_else(|| {
            let front =
                named().filter(|((slot, _), _)| self.visible_mount(self.drawn_by(*slot)).is_some());
            only(front.map(|(_, named)| named.key).collect())
        })
    }

    /// Tell the player the element's styles after this turn.
    fn observe_named(
        &self,
        player: &mut Player,
        named: &mut Named,
        row: &TextNode,
        skip: bool,
        cause: LayoutCause,
    ) {
        let (session, plan) = (self.session.as_ref().expect("open test"), &*self.plan);
        let Some((_, site)) = self.view.sites.site(session.core(), row.id) else {
            return;
        };
        if site.declaration == exact_core_plan::lists::VIEW {
            return;
        }
        let node = plan.node(exact_plan::NodesId(site.declaration));
        let styles: BTreeMap<u16, StyleId> = node_bindings(plan, &node)
            .filter_map(|binding| binding.style_id())
            .map(|style| (style as u16, style))
            .collect();
        let has = |style: StyleId| styles.contains_key(&(style as u16));
        let value = |style: StyleId| session.mounted_style(row.id, style).filter(|_| has(style));
        let text = |style| {
            let value = value(style)?;
            presentation::transition_text(&value).map(str::to_owned)
        };
        let play = |style| exact_core_plan::named_animations(plan, &text(style)?);
        let key = named.key;
        let filter = filter_slot(site.node_type);
        // As on a host, an element leaves at once with an exit that is empty or never ends.
        named.exit = play(StyleId::ExitAnimation)
            .filter(|exit| !exit.0.is_empty() && exit.validate_ending().is_ok());

        let list = match text(StyleId::Transition) {
            _ if skip => Transitions::initial(),
            Some(text) => transitions(&text, filter),
            None => Transitions::initial(),
        };
        let _ = player.set_transitions(key, list);
        player.observe_path(key, path(row));
        let [_, _, width, height] = row.frame();
        let paint = session.style_reader();
        let paint = paint.paint(site.declaration, row, [width, height]);
        let paint = paint.unwrap_or_default();
        // A scroller or a finger drives an animation on a timeline, not the clock.
        let clocked = text(StyleId::AnimationTimeline)
            .is_none_or(|timeline| timeline == "auto" || timeline.starts_with("clock("));
        let animations = play(StyleId::Animation).filter(|_| clocked);
        let animations = animations.unwrap_or(Animations(Vec::new()));
        let _ = match paint.animation_start {
            Some(start) => {
                let elapsed = exact_core_plan::paint::since_start(player.now() * 1000., start);
                player.set_animations_at(key, &animations, elapsed / 1000., false)
            }
            None => player.set_animations(key, &animations),
        };

        player.set_translate_box(key, Some((width.into(), height.into())));
        let mut observe = |property, value| {
            let change = Change {
                node: key,
                property,
                value,
                velocity: None,
            };
            let _ = player.observe(change);
        };
        let [x, y] = paint.translate.unwrap_or_default().map(f64::from);
        let [across, down] = paint.translate_percent.unwrap_or_default().map(f64::from);
        observe(Property::Translate, Target::four(x, y, across, down));
        let [wide, high] = paint.scale.unwrap_or([1.; 2]).map(f64::from);
        observe(Property::Scale, Target::new(wide, high));
        let turn = paint.rotation.map(|turn| turn.transform());
        let degrees = turn.and_then(presentation::planar_degrees).unwrap_or(0.);
        observe(Property::Rotate, Target::scalar(degrees.into()));
        let opacity = paint.opacity.unwrap_or(1.);
        observe(Property::Opacity, Target::scalar(opacity.into()));
        if has(StyleId::Visibility) {
            let hidden = text(StyleId::Visibility).is_some_and(|word| word == "hidden");
            observe(Property::Visibility, Target::scalar(f64::from(!hidden)));
        }
        for &style in styles.values() {
            let Some(slot) = paint_slot(style, filter) else {
                continue;
            };
            let now = (style, value(style));
            let place = named.seen.iter().position(|seen| *seen == now);
            let place = place.unwrap_or_else(|| {
                named.seen.push(now);
                named.seen.len() - 1
            });
            // No place lies halfway between two others, where a transition would seem to have
            // arrived. These sines are linearly independent.
            observe(slot, Target::scalar((place as f64).sin()));
        }
        // As in CSS, a change to or from `auto` plays no transition.
        match value(StyleId::Height).and_then(|height| height.as_number()) {
            Some(height) => observe(Property::Height, Target::scalar(height)),
            None => drop(player.remove_property(key, Property::Height)),
        }
        if has(StyleId::Transform) {
            let list = paint.transform_list.map(|list| &list.text);
            let list = list.and_then(|text| TransformList::parse(text));
            let list = list.unwrap_or_default();
            match &mut named.list {
                Some(track) => track.observe(player, key, list),
                None => named.list = Some(TransformTrack::new(list)),
            }
        }
        if let Some(timing) = text(StyleId::LayoutTransition) {
            let timing = match skip {
                true => Transitions::initial(),
                false => Transitions::parse(&timing).unwrap_or(Transitions::NONE),
            };
            let _ = player.set_layout_transition(key, &timing);
            if let Some(layout) = session.core().layout_output(row.id) {
                let change = Change {
                    node: key,
                    property: Property::Layout,
                    value: frame(&layout),
                    velocity: None,
                };
                let _ = player.observe_with_cause(change, cause);
            }
        }
    }
}
