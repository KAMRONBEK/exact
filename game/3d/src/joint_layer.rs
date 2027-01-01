//! What a producer lays over the sampled clips, and the first such layer: joint
//! turns, linked only by a producer whose layer is [`Turned`].

use super::*;
use crate::{JointTurn, JointTurns};
use exact_game_asset::animation::AnimatedModel;
use exact_game_core::math::{Lerp, Quat, Vec3};

pub(super) type Key = (Option<ViewId>, Owner);
pub(super) type At<'a> = (Option<ViewId>, &'a Owner);

/// What the evaluator asks of the looks laid over the clips. The unit layer has
/// none, and its calls compile to nothing.
pub trait Layer: Clone + Default + 'static {
    const ENABLED: bool = false;
    /// Whether models have morph weights, in the matrix rows after their joints.
    const MORPHS: bool = false;
    /// The targets of a checked model. Only a layer with `MORPHS` is given any.
    type Opened;
    fn register(&self, _: &mut Registrar<'_>) {}
    /// Takes the changed looks.
    fn sync(&mut self, _: &Changes<'_>, _: Option<ViewId>) {}
    /// The owners whose looks the last sync took.
    fn synced(&self) -> &[Key] {
        &[]
    }
    /// Finds the named nodes in the owner's model.
    fn resolve(&mut self, _: At<'_>, _model: usize, _: Option<AnimatedModel<'_>>) {}
    /// Retires an interval that ended before the tick. `None` without turns, else
    /// whether one was retired and whether one is still moving. Tick 0 retires none.
    fn turn(&mut self, _: At<'_>, _: Tick) -> Option<[bool; 2]> {
        None
    }
    fn apply(&mut self, _: At<'_>, _phase: f32, _: &mut [Pose]) {}
    /// The joints' matrices and the morph weights after them.
    fn split<'a>(
        rows: &'a mut [Matrix],
        _: AnimatedModel<'_>,
    ) -> (&'a mut [Matrix], &'a mut [Matrix]) {
        (rows, &mut [])
    }
    /// Lays out the targets of the catalogued models, each with its weights and
    /// device words, from the storage word `first`. Returns the matrix rows an
    /// instance's weights take and the word after the last.
    fn reserve(&mut self, _: &[[u32; 2]], first: u32) -> Option<(u32, u32)> {
        Some((0, first))
    }
    /// The matrix rows that [`Self::reserve`] added for an instance's weights.
    fn own_rows(&self) -> u32 {
        0
    }
    fn admit(&self, a: &mut Arrival, digest: u64, bytes: Vec<u8>) -> Result<(), Missed> {
        a.animated_record(digest, bytes)
    }
    /// Checks a model that arrived and takes its targets out, leaving the
    /// animated record in `bytes`. Returns the default weights and the targets,
    /// which [`Self::hold`] takes once nothing can refuse the model.
    fn open(&self, _model: usize, _: &mut Vec<u8>) -> Result<(Vec<Matrix>, Self::Opened), Refused> {
        Err(Refused::Version)
    }
    /// Holds a model's targets and writes what the device reads of them into
    /// `storage`: `row` is that of an instance's first weight.
    fn hold(&mut self, _model: usize, _: Self::Opened, _row: u32, _storage: &mut [u8]) {}
    /// Lets go of a model's targets, for one with these weights and device words
    /// to take its place.
    fn replace(&mut self, _model: usize, _counts: [u32; 2]) {}
    /// Mixes the clips' weights and the owner's at the phase into `rows`.
    fn weigh(&self, _: At<'_>, _model: usize, _phase: f32, _: &[InPlay<'_>], _: &mut [Matrix]) {}
    /// The storage word of the targets of a part's vertices, or zero for none.
    fn targets(&self, _model: usize, _vertices: [u32; 2], _storage: &[u8]) -> u32 {
        0
    }
    /// A geometry vertex moved by its targets.
    fn moved(
        &self,
        (_model, _vertex): (usize, u32),
        _weights: &[Matrix],
        _storage: &[u8],
        at: Vec3,
    ) -> Vec3 {
        at
    }
    /// Changes the shader of the animated vertex, the last text added.
    #[cfg(not(exact_baked_shaders))]
    fn text(_: &mut String) {}
    fn errors(&self, _: At<'_>, _arrived: bool) -> impl Iterator<Item = &'static str> {
        std::iter::empty()
    }
}
impl Layer for () {
    type Opened = ();
}

#[derive(Clone)]
struct Turn {
    look: JointTurn,
    /// The node of that name once looked up in the model, `None` inside if absent.
    node: Option<Option<u32>>,
}
impl Turn {
    fn valid(&self) -> bool {
        let squared = self.look.rotation.dot(self.look.rotation);
        squared.is_finite()
            && squared >= Quat::MIN_UNIT_SQUARED
            && (0.0..=1.0).contains(&self.look.weight)
    }
    fn node(&self) -> Option<usize> {
        self.node
            .flatten()
            .filter(|_| self.valid())
            .map(|n| n as usize)
    }
    fn over(&self, base: Quat) -> Quat {
        let rotation = self.look.rotation.unit();
        let whole = if self.look.replaces {
            rotation
        } else {
            base * rotation
        };
        base.lerp(whole, self.look.weight)
    }
}

/// What an interval starts from.
#[derive(Clone)]
pub(super) enum Before<T> {
    /// Nothing: the look was added, or the history started over.
    Cut,
    /// What it ends at.
    Same,
    Other(T),
}
impl<T> Before<T> {
    pub(super) fn other(&self) -> Option<&T> {
        match self {
            Self::Other(before) => Some(before),
            _ => None,
        }
    }
}

/// A look at the last two ticks.
#[derive(Clone)]
pub(super) struct Interval<T> {
    pub(super) before: Before<T>,
    pub(super) now: T,
    tick: Tick,
}
impl<T> Interval<T> {
    pub(super) fn new(now: T, tick: Tick) -> Self {
        Self {
            before: Before::Cut,
            now,
            tick,
        }
    }
    /// Takes the look of a tick. `same` tells looks that need no interval.
    pub(super) fn set(&mut self, now: T, tick: Tick, restart: bool, same: fn(&T, &T) -> bool) {
        let old = std::mem::replace(&mut self.now, now);
        if restart || tick < self.tick {
            self.before = Before::Cut;
        } else if tick > self.tick || matches!(self.before, Before::Same) {
            self.before = Before::Other(old);
        }
        if self.before.other().is_some_and(|b| same(b, &self.now)) {
            self.before = Before::Same;
        }
        self.tick = tick;
    }
    /// Retires an interval that ended before the tick, and answers as
    /// [`Layer::turn`] does.
    pub(super) fn turn(&mut self, tick: Tick) -> [bool; 2] {
        let mut retired = false;
        if tick > self.tick {
            self.tick = tick;
            retired = std::mem::replace(&mut self.before, Before::Same)
                .other()
                .is_some();
        }
        [retired, self.before.other().is_some()]
    }
}

/// An owner's turns at the last two ticks.
#[derive(Clone)]
struct Row {
    key: Key,
    turns: Interval<Vec<Turn>>,
    model: usize,
    motion: bool,
}

/// The layer of a producer that draws [`JointTurns`], from [`Solids::turned_models`]
/// or [`Solids::turned_socket_models`].
#[derive(Clone, Default)]
pub struct Turned {
    rows: Vec<Row>,
    synced: Vec<Key>,
    from: Vec<Quat>,
}

impl Turned {
    fn at(&self, key: At<'_>) -> Result<usize, usize> {
        self.rows
            .binary_search_by(|row| (row.key.0, &row.key.1).cmp(&key))
    }
    fn set(&mut self, key: Key, look: &JointTurns, tick: Tick, restart: bool) {
        let at = self.at((key.0, &key.1));
        let old = at.ok().map_or(&[][..], |i| &self.rows[i].turns.now);
        let now: Vec<_> = look
            .0
            .iter()
            .map(|turn| Turn {
                look: turn.clone(),
                node: old
                    .iter()
                    .find(|old| old.look.joint == turn.joint)
                    .and_then(|old| old.node),
            })
            .collect();
        match at {
            Err(at) => self.rows.insert(
                at,
                Row {
                    key,
                    turns: Interval::new(now, tick),
                    model: usize::MAX,
                    motion: false,
                },
            ),
            Ok(at) => {
                let same = |a: &Vec<Turn>, b: &Vec<Turn>| {
                    a.iter().map(|t| &t.look).eq(b.iter().map(|t| &t.look))
                };
                self.rows[at].turns.set(now, tick, restart, same);
            }
        }
    }
}

impl Layer for Turned {
    const ENABLED: bool = true;
    type Opened = ();
    fn register(&self, r: &mut Registrar<'_>) {
        r.look::<JointTurns>();
    }
    fn sync(&mut self, c: &Changes<'_>, scope: Option<ViewId>) {
        self.synced.clear();
        for (owner, look) in c.of::<JointTurns>() {
            let key = (scope, owner.clone());
            self.synced.push(key.clone());
            match (look, self.at((scope, owner))) {
                (Some(look), _) => self.set(key, look, c.tick(), c.starts_over()),
                (None, Ok(at)) => drop(self.rows.remove(at)),
                (None, Err(_)) => {}
            }
        }
    }
    fn synced(&self) -> &[Key] {
        &self.synced
    }
    fn resolve(&mut self, key: At<'_>, model: usize, record: Option<AnimatedModel<'_>>) {
        let Ok(at) = self.at(key) else { return };
        let row = &mut self.rows[at];
        let kept = std::mem::replace(&mut row.model, model) == model;
        row.motion = record.is_some();
        let before = match &mut row.turns.before {
            Before::Other(turns) => &mut turns[..],
            _ => &mut [],
        };
        for turn in before.iter_mut().chain(&mut row.turns.now) {
            if !kept || record.is_none() {
                turn.node = None;
            }
            if let (None, Some(record)) = (turn.node, record) {
                turn.node = Some(
                    (0..record.node_count())
                        .find(|&n| record.node(n).is_some_and(|n| n.name == turn.look.joint)),
                );
            }
        }
    }
    fn turn(&mut self, key: At<'_>, tick: Tick) -> Option<[bool; 2]> {
        let at = self.at(key).ok()?;
        Some(self.rows[at].turns.turn(tick))
    }
    fn apply(&mut self, key: At<'_>, phase: f32, poses: &mut [Pose]) {
        let Ok(at) = self.at(key) else { return };
        let row = &self.rows[at].turns;
        let before = row.before.other().filter(|_| phase < 1.0);
        if let Some(before) = before {
            self.from.clear();
            self.from.extend(poses.iter().map(|pose| pose.rotation));
            for (turn, node) in before.iter().filter_map(|t| Some((t, t.node()?))) {
                self.from[node] = turn.over(self.from[node]);
            }
        }
        for (turn, node) in row.now.iter().filter_map(|t| Some((t, t.node()?))) {
            poses[node].rotation = turn.over(poses[node].rotation);
        }
        for node in before
            .into_iter()
            .flatten()
            .chain(&row.now)
            .filter_map(Turn::node)
            .filter(|_| before.is_some())
        {
            poses[node].rotation = self.from[node].lerp(poses[node].rotation, phase);
            // A joint named again is already mixed.
            self.from[node] = poses[node].rotation;
        }
    }
    fn errors(&self, key: At<'_>, arrived: bool) -> impl Iterator<Item = &'static str> {
        let row = self.at(key).ok().map(|at| &self.rows[at]);
        let motion = row.is_some_and(|row| row.motion);
        let any =
            |fault: fn(&Turn) -> bool| motion && row.is_some_and(|r| r.turns.now.iter().any(fault));
        [
            (row.is_some() && !motion && arrived, "A-joint-motion"),
            (any(|turn| turn.node == Some(None)), "A-joint-name"),
            (any(|turn| !turn.valid()), "A-joint-value"),
        ]
        .into_iter()
        .filter_map(|(found, code)| found.then_some(code))
    }
}

impl Solids {
    /// [`Self::animated_models`] that also draws the models' [`JointTurns`] looks.
    /// List [`crate::joint_list`] in the game's registration.
    pub fn turned_models<A: Into<ModelAssets>>(
        self,
        assets: A,
        instances: u32,
        rows: u32,
    ) -> Result<(Solids<crate::Animated>, AnimationState<Turned>), &'static str> {
        self.build_models(assets.into(), instances, rows, |p| p)
    }
}

impl<L: Layer> Palettes<L> {
    /// Turns the rest pose of an instance whose clips give it none. `phase_key`
    /// tells the phases of its interval apart, as the evaluator's does.
    pub(super) fn turn_rest(&mut self, i: usize, phase: f32, phase_key: u32) {
        let instance = self.instances[i].as_mut().expect("live instance");
        let key = (instance.revision, phase_key);
        let Some(record) = &self.models[instance.model].record else {
            return;
        };
        if instance.sampled == Some(key) {
            return;
        }
        let model = record.view();
        self.scratch
            .resize(model.node_count() as usize, Pose::IDENTITY);
        let (worlds, palette) = instance.rows.split_at_mut(model.node_count() as usize);
        let (palette, weights) = L::split(palette, model);
        let result = sample_nodes(model, &[], 0, &mut self.scratch).and_then(|_| {
            let key = (instance.scope, &instance.owner);
            self.turns.apply(key, phase, &mut self.scratch);
            self.turns.weigh(key, instance.model, phase, &[], weights);
            compose(model, &self.scratch, worlds, palette)
        });
        if result.is_err() {
            instance.rows.clone_from(&self.models[instance.model].rest);
        }
        instance.sampled = Some(key);
        #[cfg(debug_assertions)]
        {
            self.work.composed += u64::from(model.joint_count());
            self.work.nodes += u64::from(model.node_count());
        }
        self.dirty(i);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_listed_name_keeps_its_node_when_an_earlier_one_leaves() {
        let look = |names: &[&'static str]| {
            JointTurns(
                names
                    .iter()
                    .map(|&n| JointTurn::add(n, Quat::IDENTITY))
                    .collect(),
            )
        };
        let mut turns = Turned::default();
        let arm = exact_game_core::Entity {
            index: 0,
            generation: 0,
        };
        let key = (None, Owner::Entity(arm));
        turns.set(key.clone(), &look(&["neck", "head"]), Tick(1), false);
        turns.rows[0].turns.now[1].node = Some(Some(4));
        turns.set(key, &look(&["head", "jaw"]), Tick(2), false);
        let nodes = turns.rows[0].turns.now.iter().map(|turn| turn.node);
        assert!(nodes.eq([Some(Some(4)), None]));
    }
}
