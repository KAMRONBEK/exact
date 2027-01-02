//! Transitions and keyframes for a window that paints itself, sampled at its own time.
#[cfg(feature = "motion-ends")]
use super::motion_ends::{tracks, Ends};
use super::{Calls, Host, Http};
use crate::paint::{Effect, Pose};
use exact_core_plan::paint::{since_start, Calculation};
use exact_core_plan::{
    binding_closed_values, literal_value, node_bindings,
    presentation::{planar_degrees, transition_text},
    BindingKey,
};
#[cfg(feature = "motion-ends")]
use exact_engine_api::Engine as _;
use exact_motion::{
    engine::TransformTrack,
    transform::{TransformList, IDENTITY},
    Animations, Change, Engine, Property, Transitions, Value,
};
use exact_plan::Plan;
use exact_schema::StyleId;
use std::collections::{BTreeSet, HashMap, HashSet};

/// What a box can play beside its `transform` list.
const SLOTS: [Property; 6] = [
    Property::Visibility,
    Property::Opacity,
    Property::Translate,
    Property::Scale,
    Property::Rotate,
    Property::BackgroundColor,
];

#[cfg(feature = "motion-ends")]
pub mod exits;

/// What a box shows in place of what the scene says while it, or an element around it, is in a state
/// such as `:hover`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stated {
    pub opacity: Option<f32>,
    pub background: Option<u32>,
    pub scale: Option<[f32; 2]>,
}

/// Transforms of the boxes sampled by the player, including those still at the identity.
pub type TargetPoses = std::collections::BTreeMap<(u32, u32), [f64; 6]>;

pub struct Motion {
    #[cfg(feature = "motion-ends")]
    exits: Option<Box<exits::Exits>>,
    engine: Engine,
    /// The session start that each play has joined. Only for a page that declares one.
    starts: Option<Box<HashMap<u64, u32>>>,
    revision: u64,
    /// Only for a page with visibility declarations or keyframes.
    hidden: Option<Box<BTreeSet<u32>>>,
    /// By node. [`Self::follow`] plays the way there and back.
    pub stated: HashMap<u32, Stated>,
    /// The transitions of each declaration that has some. `None` follows the state.
    declared: HashMap<u32, Option<Transitions>>,
    /// The declarations with a `transform` list, which can have no value at times.
    listed: HashSet<u32>,
    /// Each value of `animation` whose keyframes have a `transform` list or `visibility`. Paint rows
    /// omit those properties.
    authored: HashMap<String, Animations>,
    /// The generation of each node that declares motion, and the calculation of its `translate`.
    nodes: HashMap<u32, (u32, Calculation)>,
    /// The `transform` list of each box that has one.
    lists: HashMap<u64, TransformTrack>,
    effects: HashMap<u32, Effect>,
    /// Only for an app with an action that awaits a motion.
    #[cfg(feature = "motion-ends")]
    ends: Option<Box<Ends>>,
}

/// Keep the two numbers of a mounted node in one key, so that a reused number starts afresh.
fn key(node: u32, generation: u32) -> u64 {
    u64::from(generation) << 32 | u64::from(node)
}

/// The whole layout pixels that a pose only moves a box by, when they are whole in the frame too.
fn steps(shift: [f64; 2], density: (f32, f32)) -> Option<[i16; 2]> {
    let whole = |shift: f64, density: f32| {
        let step = shift.round();
        let even = |n: f64| (n - n.round()).abs() < 1e-4;
        let fits = even(shift) && even(step * f64::from(density));
        (fits && step.abs() <= f64::from(i16::MAX)).then_some(step as i16)
    };
    let [x, y] = shift;
    whole(x, density.0)
        .zip(whole(y, density.1))
        .map(|(x, y)| [x, y])
}

/// Whether this style moves a box, or can.
pub(super) fn moves(style: StyleId) -> bool {
    use StyleId::{Animation, Rotate, Scale, Transform, Transition, Translate, TranslatePercent};
    matches!(
        style,
        Translate
            | TranslatePercent
            | Scale
            | Rotate
            | Transform
            | Transition
            | Animation
            | StyleId::ExitAnimation
    )
}

/// Whether `:active` gives a box this style of motion.
pub fn pressed(style: StyleId) -> bool {
    use StyleId::{PressOpacity, PressOpacityTo, PressScale};
    matches!(style, PressOpacity | PressOpacityTo | PressScale)
}

/// Whether a frame shows this property between its two values.
#[cfg(all(target_os = "linux", feature = "frames"))]
pub(super) fn plays(property: Property) -> bool {
    property != Property::Visibility && SLOTS.contains(&property)
}

fn read(value: &exact_plan::Value) -> Result<Transitions, String> {
    let text = transition_text(value).ok_or("transition: not a text")?;
    Transitions::parse(text).map_err(|why| format!("transition: {why:?}"))
}

impl Motion {
    /// Nothing for a plan in which nothing can move. `check` can refuse a transition.
    pub fn of(
        plan: &Plan,
        check: impl Fn(&Transitions) -> Result<(), String>,
    ) -> Result<Option<Self>, String> {
        let moving = |b: exact_plan::BindingsRow| {
            b.style_id()
                .is_some_and(|style| moves(style) || pressed(style) || style == StyleId::Visibility)
        };
        let mut visibility = false;
        #[cfg(feature = "motion-ends")]
        let awaited = exact_core_plan::uses_motion_results(plan);
        #[cfg(not(feature = "motion-ends"))]
        let awaited = false;
        if !awaited && !plan.bindings.iter().any(moving) {
            return Ok(None);
        }
        let read = |value: &_| read(value).and_then(|list| check(&list).map(|()| list));
        let (mut declared, mut listed) = (HashMap::new(), HashSet::new());
        let mut authored = HashMap::new();
        for (declaration, node) in (0..).zip(plan.nodes.iter()) {
            visibility |= node_bindings(plan, &node).any(|b| b.is_style(StyleId::Visibility));
            if node_bindings(plan, &node).any(|b| b.is_style(StyleId::Transform)) {
                listed.insert(declaration);
            }
            for binding in node_bindings(plan, &node).filter(|b| b.is_style(StyleId::Animation)) {
                binding_closed_values(plan, &binding, |value| {
                    let text = transition_text(&value)?;
                    let list = exact_core_plan::named_animations(plan, text)?;
                    let hides = list
                        .0
                        .iter()
                        .any(|a| a.keyframes.properties().contains(&Property::Visibility));
                    visibility |= hides;
                    let mut played = list.0.iter();
                    if hides || played.any(|a| a.keyframes.transforms().next().is_some()) {
                        authored.insert(text.to_owned(), list);
                    }
                    Some(())
                });
            }
            for binding in node_bindings(plan, &node).filter(|b| b.is_style(StyleId::Transition)) {
                let mut refused = None;
                let closed = binding_closed_values(plan, &binding, |value| {
                    refused = read(&value).err();
                    refused.is_none().then_some(())
                });
                if let Some(why) = refused {
                    return Err(why);
                }
                closed.ok_or("write every choice of a transition in the app")?;
                let fixed = literal_value(plan, &binding);
                declared.insert(declaration, fixed.map(|value| read(&value)).transpose()?);
            }
        }
        Ok(Some(Self {
            engine: Engine::new(),
            starts: plan
                .bindings
                .iter()
                .any(|b| b.is_style(StyleId::AnimationStartTime))
                .then(Box::default),
            revision: 0,
            #[cfg(feature = "motion-ends")]
            exits: plan
                .bindings
                .iter()
                .any(|b| b.is_style(StyleId::ExitAnimation))
                .then(Box::default),
            hidden: visibility.then(Box::default),
            stated: HashMap::new(),
            declared,
            listed,
            authored,
            nodes: HashMap::new(),
            lists: HashMap::new(),
            effects: HashMap::new(),
            #[cfg(feature = "motion-ends")]
            ends: awaited.then(Box::default),
        }))
    }

    pub fn advance(&mut self, now_ms: f64) -> Result<(), String> {
        (self.engine.advance(now_ms / 1000.)).map_err(|why| format!("motion: {why:?}"))?;
        #[cfg(feature = "motion-ends")]
        if let Some(ends) = &mut self.ends {
            // What ended by now ended before the targets of a new revision.
            for list in self.lists.values_mut() {
                list.present(&self.engine);
            }
            let (engine, lists) = (&self.engine, &self.lists);
            ends.retire(|key| tracks(engine, key, &SLOTS, lists.get(&key)));
        }
        Ok(())
    }

    /// When a frame can differ from the last sample, in milliseconds. This is the time of that
    /// sample while something moves, and nothing at rest.
    pub fn next_change(&self) -> Option<f64> {
        let lists = self.lists.iter();
        let lists = lists.filter_map(|(key, list)| list.next_change(&self.engine, *key));
        let next = self.engine.next_change().into_iter().chain(lists);
        #[cfg(feature = "motion-ends")]
        let next = next.chain(self.ends.as_ref().and_then(|e| e.next(&self.engine)));
        #[cfg(feature = "motion-ends")]
        let next = next.chain(self.exits.as_ref().and_then(|e| e.next()));
        next.reduce(f64::min).map(|at| at * 1000.)
    }

    /// Run the actions that wait for a motion which the shown frame has ended, and say whether
    /// there were any.
    #[cfg(feature = "motion-ends")]
    pub fn finish<
        C: Calls,
        H: Http,
        const DATA: bool,
        const EDITS: bool,
        const ROUTES: bool,
        const SELECT: u32,
    >(
        &mut self,
        host: &mut Host<C, H, DATA, EDITS, ROUTES, SELECT>,
    ) -> Result<bool, String> {
        let Some(ends) = &mut self.ends else {
            return Ok(false);
        };
        ends.follow(host.engine.take_awaited_motions());
        let (engine, lists) = (&self.engine, &self.lists);
        let over = ends.report(|key| tracks(engine, key, &SLOTS, lists.get(&key)));
        for ended in &over {
            host.engine.post(ended.event());
        }
        if !over.is_empty() {
            host.settle()?;
        }
        Ok(!over.is_empty())
    }

    /// Take up the motions that an action awaits, and say whether [`Self::finish`] can answer one
    /// without more time.
    #[cfg(feature = "motion-ends")]
    pub fn over<
        C: Calls,
        H: Http,
        const DATA: bool,
        const EDITS: bool,
        const ROUTES: bool,
        const SELECT: u32,
    >(
        &mut self,
        host: &mut Host<C, H, DATA, EDITS, ROUTES, SELECT>,
    ) -> bool {
        self.ends.as_mut().is_some_and(|ends| {
            ends.follow(host.engine.take_awaited_motions());
            ends.over()
        })
    }

    /// Show the end of each transition and finite animation at once, or play them again.
    pub fn still(&mut self, still: bool) {
        #[cfg(feature = "motion-ends")]
        if let Some(ends) = self.ends.as_mut().filter(|_| still) {
            ends.finish();
        }
        self.engine.set_still(still);
    }

    pub fn target_poses(&self) -> TargetPoses {
        self.effects
            .iter()
            .map(|(&node, effect)| {
                let shift = [1., 0., 0., 1., effect.dx.into(), effect.dy.into()];
                let generation = self.nodes[&node].0;
                ((node, generation), effect.pose.map_or(shift, Pose::matrix))
            })
            .collect()
    }

    pub fn effect(&self, node: u32) -> Effect {
        self.effects.get(&node).copied().unwrap_or_default()
    }

    /// Read the targets of the applied revision, and say whether anything is drawn elsewhere
    /// or otherwise than before.
    /// A layout pixel is `density` pixels of the frame.
    pub fn follow<
        C: Calls,
        H: Http,
        const DATA: bool,
        const EDITS: bool,
        const ROUTES: bool,
        const SELECT: u32,
    >(
        &mut self,
        host: &Host<C, H, DATA, EDITS, ROUTES, SELECT>,
        density: (f32, f32),
    ) -> Result<bool, String> {
        let refused = |why| format!("motion: {why:?}");
        #[cfg(feature = "motion-ends")]
        let previous = self.exits.as_ref().map_or(0, |exits| exits.count());
        #[cfg(feature = "motion-ends")]
        let mut addresses = HashMap::new();
        let skip = crate::skip_transitions(&host.companion, self.revision);
        let mut hidden = BTreeSet::new();
        let mut effects = HashMap::with_capacity(self.effects.len());
        let mut nodes = HashMap::with_capacity(self.nodes.len());
        let mut rest = host.snapshot.roots().to_vec();
        while let Some(item) = rest.pop().and_then(|id| host.snapshot.item(id)) {
            // As in CSS, motion starts afresh when a hidden box or a closed dialog is shown.
            if host.snapshot.display_none(item.node.node)
                || host.companion.closed_dialog(item.node.node)
            {
                continue;
            }
            rest.extend(&item.children);
            let node = &item.node;
            let (id, generation) = (node.node, node.generation);
            let key = key(id, generation);
            let size = [node.width, node.height];
            let style = self
                .hidden
                .as_ref()
                .and_then(|_| host.companion.node(id)?.motion.as_deref());
            let visible = style.and_then(|s| s.visible);
            if visible == Some(false) {
                hidden.insert(id);
            }
            let Some((declaration, paint)) = host.engine.painted_motion(id, size) else {
                continue;
            };
            let transitions = self.declared.get(&declaration);
            let stated = self.stated.get(&id).copied();
            let paint = match paint {
                Some(paint) => paint,
                // It has nothing of its own, but a state can give it something.
                None if transitions.is_some() || stated.is_some() => Default::default(),
                None => continue,
            };
            let stated = stated.unwrap_or_default();
            let [px, percent] =
                [paint.translate, paint.translate_percent].map(Option::unwrap_or_default);
            let scale = stated.scale.or(paint.scale).unwrap_or([1.; 2]);
            let turn = paint.rotation.map(|r| r.transform());
            let degrees = turn.and_then(planar_degrees).unwrap_or_default();
            let [entering, _] = paint.animations;
            let written = (!self.authored.is_empty() && !entering.is_empty())
                .then(|| host.engine.painted_style(id, StyleId::Animation))
                .flatten();
            let authored = written.and_then(|v| self.authored.get(transition_text(&v)?).cloned());
            #[cfg(feature = "motion-ends")]
            let has_exit = self.exits.is_some() && exits::name(&host.companion, id).is_some();
            #[cfg(not(feature = "motion-ends"))]
            let has_exit = false;
            let listed = has_exit || self.listed.contains(&declaration) || authored.is_some();
            let list = match paint.transform_list {
                Some(list) => TransformList::parse(&list.text)
                    .ok_or_else(|| format!("motion: cannot read transform {:?}", list.text))
                    .map(Some)?,
                None => listed.then(TransformList::default),
            };
            let still = transitions.is_none() && entering.is_empty();
            let at_rest = [px, percent, scale] == [[0.; 2], [0.; 2], [1.; 2]] && degrees == 0.;
            let before = self.nodes.get(&id).filter(|(held, _)| *held == generation);
            // The uniform renderer shows a state's opacity at once without a transition.
            let fades = !cfg!(feature = "drawn-elsewhere") && stated.opacity.is_some();
            if still && at_rest && !fades && list.is_none() && before.is_none() {
                continue;
            }
            let calculation = paint.calculation();
            #[cfg(feature = "motion-ends")]
            let new = before.is_none();
            let same = before.is_some_and(|(_, held)| calculation.stays(*held));
            nodes.insert(id, (generation, calculation));
            let transitions = match transitions {
                Some(_) if skip => Transitions::initial(),
                Some(Some(fixed)) => fixed.clone(),
                Some(None) => host
                    .engine
                    .painted_style(id, StyleId::Transition)
                    .map_or(Ok(Transitions::default()), |value| read(&value))?,
                None => Transitions::default(),
            };
            #[cfg(feature = "motion-ends")]
            let played = self.ends.as_ref().map(|_| self.tracks(key));
            self.engine
                .set_transitions(key, transitions)
                .map_err(refused)?;
            let palette = host.palette_at(id);
            // A playing animation keeps the colours that it started with.
            self.engine.set_node_dark(key, Some(palette.dark), false);
            let at_once = self.engine.is_still();
            let mut animations = authored
                .unwrap_or_else(|| Animations(entering.iter().map(|e| e.animation()).collect()));
            if at_once {
                crate::end_at_once(&mut animations);
            }
            match (&mut self.starts, paint.animation_start) {
                (Some(starts), Some(start)) => {
                    let now = self.engine.sample_time() * 1000.;
                    let elapsed = since_start(now, start) / 1000.;
                    let restart = starts.insert(key, start) != Some(start);
                    self.engine
                        .set_animations_at(key, &animations, elapsed, restart)
                }
                (starts, _) => {
                    if let Some(starts) = starts {
                        starts.remove(&key);
                    }
                    self.engine.set_animations(key, &animations)
                }
            }
            .map_err(refused)?;
            let [width, height] = size.map(f64::from);
            self.engine.set_translate_box(key, Some((width, height)));
            let own = || host.companion.node(id).map_or(1., |meta| meta.opacity);
            let opacity = stated.opacity.unwrap_or_else(own);
            let fill = palette.box_paint(&host.snapshot, id);
            let fill = fill.map_or(0, |paint| paint.background_light);
            let [r, g, b, a] = stated.background.unwrap_or(fill).to_be_bytes();
            let [x, y, z, w] = [px[0], px[1], percent[0], percent[1]].map(f64::from);
            let visibility = self.hidden.as_ref().map(|_| {
                (
                    Property::Visibility,
                    Value::scalar(f64::from(visible.unwrap_or(true))),
                )
            });
            for (property, value) in [
                (Property::Opacity, Value::scalar(opacity.into())),
                (Property::Translate, Value::four(x, y, z, w)),
                (
                    Property::Scale,
                    Value::new(scale[0].into(), scale[1].into()),
                ),
                (Property::Rotate, Value::scalar(degrees.into())),
                (Property::BackgroundColor, Value::rgba8(r, g, b, a)),
            ]
            .into_iter()
            .chain(visibility)
            {
                let change = Change {
                    node: key,
                    property,
                    value,
                    velocity: None,
                };
                // The viewport or the box moved the node, and not the app.
                let resized = same
                    && property == Property::Translate
                    && self.engine.target(key, property) != Some(value);
                self.engine.observe(change).map_err(refused)?;
                if at_once || resized {
                    // A transition that ran before stops too.
                    (self.engine.snap(key, property, value)).map_err(refused)?;
                }
            }
            if let Some(list) = list {
                match self.lists.get_mut(&key) {
                    Some(track) => track.observe(&mut self.engine, key, list),
                    None => drop(self.lists.insert(key, TransformTrack::new(list))),
                }
            } else {
                self.lists.remove(&key);
            }
            #[cfg(feature = "motion-ends")]
            if let Some(exits) = self.exits.as_ref().filter(|_| has_exit) {
                let same = self.revision == host.companion.revision;
                let read = || host.engine.exit_address(id, generation);
                if let Some(address) = exits.address(key, same, read) {
                    if new {
                        self.turn(&host.snapshot, key, &address, previous);
                    }
                    addresses.insert(key, address);
                }
            }
            let list = self.lists.get_mut(&key).map(|track| {
                if at_once {
                    track.snap();
                }
                track.present(&self.engine);
                track.sample(&self.engine, key).matrix()
            });
            #[cfg(feature = "motion-ends")]
            if let Some(played) = played {
                let after = self.tracks(key);
                if let Some(ends) = &mut self.ends {
                    ends.change(key, played, after);
                }
            }
            let sample = |property| self.engine.sampled_value(key, property).unwrap_or_default();
            if self.hidden.is_some() {
                if sample(Property::Visibility).x > 0. {
                    hidden.remove(&id);
                } else {
                    hidden.insert(id);
                }
            }
            let origin = exact_core_engine::pose_origin(&paint, size);
            let base = stated.background.is_none().then_some(fill);
            let effect = sample_effect(&self.engine, key, size, origin, base, list, density);
            #[cfg(feature = "motion-ends")]
            if let Some(exits) = self.exits.as_mut().filter(|_| has_exit) {
                exits.remember(key, origin, size, fill);
            }
            effects.insert(id, effect);
        }
        // An ancestor can hide on this very frame. Sample it before admitting or retiring a picture.
        #[cfg(feature = "motion-ends")]
        let leaving = if self.exits.is_some() {
            let changed = self.hidden.as_ref().is_some_and(|last| **last != hidden);
            let sampled = (changed
                || !hidden.is_empty()
                    && (host.stale() || self.revision != host.companion.revision))
                .then(|| {
                    let mut navigation = host.navigation.clone();
                    if let Some(sample) = navigation.hidden.sample(&host.snapshot, &hidden) {
                        navigation = crate::navigation::Navigation::read_with_hidden(
                            &host.snapshot,
                            &host.companion,
                            host.palette(),
                            sample,
                        );
                    }
                    navigation
                });
            let navigation = sampled.as_ref().unwrap_or(&host.navigation);
            let shown = |id| {
                !std::iter::successors(Some(id), |&n| host.snapshot.parent(n)).any(|n| {
                    host.snapshot.display_none(n)
                        || host.companion.closed_dialog(n)
                        || navigation.hidden.contains(&n)
                }) && !host.menus.hidden(&host.snapshot, &host.companion, id)
            };
            let leaving =
                self.leave(&host.snapshot, shown, host.engine.plan(), density, previous)?;
            if let Some(exits) = &mut self.exits {
                exits.addresses = addresses;
                exits.save(&host.view(), navigation, &effects, host.stale() || changed);
            }
            leaving
        } else {
            false
        };
        #[cfg(not(feature = "motion-ends"))]
        let leaving = false;
        for (&id, &(generation, _)) in &self.nodes {
            if nodes.get(&id).is_none_or(|(held, _)| *held != generation) {
                #[cfg(feature = "motion-ends")]
                if self.leaving().iter().any(|l| l.key == key(id, generation)) {
                    continue;
                }
                self.engine.remove(key(id, generation));
                if let Some(starts) = &mut self.starts {
                    starts.remove(&key(id, generation));
                }
                self.lists.remove(&key(id, generation));
                #[cfg(feature = "motion-ends")]
                if let Some(ends) = &mut self.ends {
                    ends.cut(key(id, generation));
                }
            }
        }
        #[cfg(feature = "motion-ends")]
        if let Some(ends) = &mut self.ends {
            let revision = host.snapshot.header.revision;
            if ends.revision() != revision {
                ends.commit(revision);
            }
        }
        self.revision = host.companion.revision;
        self.nodes = nodes;
        let mut moved = leaving || effects != self.effects;
        if let Some(last) = &mut self.hidden {
            moved |= **last != hidden;
            **last = hidden;
        }
        self.effects = effects;
        Ok(moved)
    }

    /// Reapply the current sample after a revision rebuilt the page's navigation.
    pub fn apply_visibility<
        C: Calls,
        H: Http,
        const DATA: bool,
        const EDITS: bool,
        const ROUTES: bool,
        const SELECT: u32,
    >(
        &self,
        host: &mut Host<C, H, DATA, EDITS, ROUTES, SELECT>,
    ) {
        let Some(hidden) = &self.hidden else {
            return;
        };
        if let Some(sample) = host.navigation.hidden.sample(&host.snapshot, hidden) {
            let navigation = crate::navigation::Navigation::read_with_hidden(
                &host.snapshot,
                &host.companion,
                host.palette(),
                sample,
            );
            host.install_navigation(navigation);
        }
        if host
            .focus
            .is_some_and(|id| host.navigation.covered(&host.snapshot, id))
        {
            host.set_focus(None);
        }
    }

    #[cfg(feature = "motion-ends")]
    fn tracks(&self, key: u64) -> super::motion_ends::Tracks {
        tracks(&self.engine, key, &SLOTS, self.lists.get(&key))
    }
}

fn sample_effect(
    engine: &Engine,
    key: u64,
    size: [f32; 2],
    origin: [f64; 2],
    base: Option<u32>,
    list: Option<exact_motion::transform::Affine>,
    density: (f32, f32),
) -> Effect {
    let [width, height] = size.map(f64::from);
    let sample = |property| engine.sampled_value(key, property).unwrap_or_default();
    let at = sample(Property::Translate);
    let shown = u32::from_be_bytes(sample(Property::BackgroundColor).to_rgba8());
    let scale = sample(Property::Scale);
    let shift = [at.x + at.z * width / 100., at.y + at.w * height / 100.];
    let degrees = sample(Property::Rotate).x;
    let list = list.filter(|m| *m != IDENTITY);
    let upright = scale.x == 1. && scale.y == 1. && degrees % 360. == 0. && list.is_none();
    let whole = steps(shift, density).filter(|_| upright);
    let pose = || {
        Pose(exact_core_engine::compose_pose(
            shift,
            degrees,
            [scale.x, scale.y],
            origin,
            list,
        ))
    };
    let [dx, dy] = whole.unwrap_or_default();
    Effect {
        dx,
        dy,
        pose: whole.is_none().then(pose),
        background: (Some(shown) != base).then_some(shown),
        opacity: Some(sample(Property::Opacity).x as f32),
    }
}

#[cfg(test)]
#[path = "motion/stated_tests.rs"]
mod stated_tests;
