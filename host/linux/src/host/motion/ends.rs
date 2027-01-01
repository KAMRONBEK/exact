//! Tells the app when a motion that `motion("id", then=action)` awaits has ended (LLP 1172.012
//! E13).
use exact_motion::{
    engine::TransformTrack, transform::TransformList, AnimationPlay, Engine, Property, Value,
};

/// Something that a box plays and that ends by itself.
#[derive(Clone, PartialEq)]
pub(crate) enum Track {
    Value(Property, Value),
    List(TransformList),
    /// Two entries of an `animation` can have one name. The place counts from the last of them, as
    /// the engine pairs the entries of an old list with those of a new one. What goes back from
    /// an exit has no name, and its place is that of its property.
    Animation {
        name: String,
        exit: bool,
        place: usize,
    },
}

/// What a box plays, without paused, endless and dragged animations.
#[derive(Default)]
pub(crate) struct Tracks {
    under_way: Vec<Track>,
    /// An animation that has ended stays in the list of its box. New timing can also end it at
    /// once.
    over: Vec<Track>,
}

/// What the box plays now.
pub(crate) fn tracks(
    engine: &Engine,
    key: u64,
    slots: &[Property],
    list: Option<&TransformTrack>,
) -> Tracks {
    let slots = slots.iter().filter(|&&slot| engine.is_active(key, slot));
    let values = slots.filter_map(|&slot| Some(Track::Value(slot, engine.target(key, slot)?)));
    let list = list.and_then(TransformTrack::underway).cloned();
    let mut tracks = Tracks {
        under_way: values.chain(list.map(Track::List)).collect(),
        over: Vec::new(),
    };
    let now = engine.sample_time();
    let all = engine.animation_plays(key);
    for (at, play) in all.iter().enumerate().filter(|(_, play)| clocked(play)) {
        let (name, exit) = (&play.animation.name, play.exits());
        let place = if name.is_empty() {
            let set = play.animation.keyframes.properties();
            set.first().map_or(0, |&property| property as usize + 1)
        } else {
            let same = |p: &&AnimationPlay| p.animation.name == *name && p.exits() == exit;
            all[at + 1..].iter().filter(same).count()
        };
        let name = name.clone();
        let track = Track::Animation { name, exit, place };
        if play.end_at(now) > now {
            tracks.under_way.push(track);
        } else {
            tracks.over.push(track);
        }
    }
    tracks
}

/// Whether an animation ends by itself.
fn clocked(play: &AnimationPlay) -> bool {
    play.hold.is_none() && play.animation.end_time().is_finite()
}

/// The end of a motion that an action awaits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Ended {
    pub ticket: u32,
    /// False when another change took the motion over or removed the element.
    pub finished: bool,
    /// The revision that the window showed then.
    pub revision: u64,
}

impl Ended {
    pub fn event(self) -> exact_engine_api::Event {
        exact_engine_api::Event::MotionEnd {
            revision: self.revision,
            ticket: self.ticket,
            finished: self.finished,
        }
    }
}

/// What one frame started on one box.
struct Started {
    key: u64,
    /// The revision of that frame, once all of it is in.
    revision: Option<u64>,
    /// The actions that wait. The worker names them once the frame is on the screen, and one
    /// that no action awaits goes with the next frame.
    tickets: Vec<u32>,
    left: Vec<Track>,
    /// A later change took one of the tracks over, or removed the box.
    cut: bool,
}

#[derive(Default)]
pub(crate) struct Ends {
    /// The revision of the last frame.
    revision: u64,
    started: Vec<Started>,
    /// The answers that `report` hands on.
    ended: Vec<Ended>,
}

impl Ends {
    /// The revision of the last frame.
    #[cfg(feature = "motion-ends")]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// A change of the box ended or started tracks.
    pub fn change(&mut self, key: u64, before: Tracks, after: Tracks) {
        for started in self.started.iter_mut().filter(|s| s.key == key) {
            started.left.retain(|track| !before.over.contains(track));
            let plays = |track| after.under_way.contains(track) || after.over.contains(track);
            started.cut |= !started.left.iter().all(plays);
            started.left.retain(|track| !after.over.contains(track));
        }
        let mut left = after.under_way;
        left.retain(|track| !before.under_way.contains(track));
        if !left.is_empty() {
            self.started.push(Started {
                key,
                revision: None,
                tickets: Vec::new(),
                left,
                cut: false,
            });
        }
    }

    /// Forget the tracks that ended by themselves. `playing` gives those that a box still plays.
    #[cfg(feature = "motion-ends")]
    pub fn retire(&mut self, playing: impl Fn(u64) -> Tracks) {
        for started in self.started.iter_mut().filter(|s| !s.left.is_empty()) {
            let playing = playing(started.key).under_way;
            started.left.retain(|track| playing.contains(track));
        }
    }

    /// Every motion under way ends now.
    #[cfg(feature = "motion-ends")]
    pub fn finish(&mut self) {
        self.started.iter_mut().for_each(|s| s.left.clear());
    }

    /// Whether [`Self::report`] has an answer without more time.
    #[cfg(feature = "motion-ends")]
    pub fn over(&self) -> bool {
        let mut started = self.started.iter();
        let over = |s: &Started| !s.tickets.is_empty() && (s.cut || s.left.is_empty());
        !self.ended.is_empty() || started.any(over)
    }

    /// The box is gone, or it leaves. A motion that has ended by then is not cut.
    pub fn cut(&mut self, key: u64) {
        let gone = self.started.iter_mut().filter(|s| s.key == key);
        gone.for_each(|started| started.cut |= !started.left.is_empty());
    }

    /// Every change of the frame is in.
    pub fn commit(&mut self, revision: u64) {
        self.revision = revision;
        self.started.retain_mut(|s| {
            let new = s.revision.is_none();
            s.revision.get_or_insert(revision);
            new || !s.tickets.is_empty()
        });
    }

    /// Wait for what the last frame started on these elements.
    pub fn follow(&mut self, motions: Vec<(u32, u32)>) {
        let last = Some(self.revision);
        for (ticket, node) in motions {
            let mut started = self.started.iter_mut();
            match started.find(|s| s.key as u32 == node && s.revision == last) {
                Some(started) => started.tickets.push(ticket),
                None => self.answer(ticket, true),
            }
        }
    }

    fn answer(&mut self, ticket: u32, finished: bool) {
        self.ended.push(Ended {
            ticket,
            finished,
            revision: self.revision,
        });
    }

    /// The answer for each motion that is over. `playing` gives the tracks of a box.
    pub fn report(&mut self, playing: impl Fn(u64) -> Tracks) -> Vec<Ended> {
        let mut started = std::mem::take(&mut self.started);
        // What starts between two frames belongs to no update, so no action awaits it.
        started.retain(|s| s.revision.is_some());
        started.retain_mut(|s| {
            if !s.cut && !s.left.is_empty() {
                let playing = playing(s.key).under_way;
                s.left.retain(|track| playing.contains(track));
            }
            let over = s.cut || s.left.is_empty();
            if !over || s.tickets.is_empty() {
                // The worker can still name an action for a short motion that is over.
                return true;
            }
            for ticket in s.tickets.drain(..) {
                self.answer(ticket, !s.cut);
            }
            false
        });
        self.started = started;
        std::mem::take(&mut self.ended)
    }

    #[cfg(all(target_os = "linux", feature = "desktop"))]
    pub fn waits(&self) -> bool {
        self.started.iter().any(|s| !s.left.is_empty())
    }

    /// When an animation ends. It can end after its last visible change.
    pub fn next(&self, engine: &Engine) -> Option<f64> {
        let waits = self.started.iter().filter(|s| !s.left.is_empty());
        let plays = waits.flat_map(|s| engine.animation_plays(s.key));
        let now = engine.sample_time();
        let ends = plays.filter(|play| clocked(play)).map(|p| p.end_at(now));
        ends.filter(|end| *end > now).reduce(f64::min)
    }
}
