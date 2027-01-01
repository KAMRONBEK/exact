//! How an element looks while it plays `-exact-exit-animation` (LLP 1063).
use crate::keyframes::wire::decode_base64_wire;
use exact_motion::{
    Animation, Animations, Change, Direction, Easing, Engine, FillMode, Property, Value,
};

const NODE: u64 = 1;

const CHANNELS: [(Property, usize, usize); 4] = [
    (Property::Translate, 0, 2),
    (Property::Scale, 2, 2),
    (Property::Rotate, 4, 1),
    (Property::Opacity, 5, 1),
];

/// Over a forward entrance only the interval at the turn changes. Otherwise the target is
/// what the live box shows, including the current position of a drag timeline.
struct Return {
    delay: f64,
    duration: f64,
    easing: Easing,
    target: Target,
}

enum Target {
    Live,
    To(Value),
    From { value: Value, skipped: f64 },
}

fn declares(anim: &Animation, property: Property) -> bool {
    anim.keyframes
        .0
        .iter()
        .any(|frame| frame.values.iter().any(|(p, _)| *p == property))
}

fn interval(
    exits: &Animations,
    enters: &[Animation],
    property: Property,
    elapsed: f64,
    left: f64,
) -> Option<Return> {
    let exit = exits
        .0
        .iter()
        .rev()
        .find(|a| declares(a, property) && a.directed(elapsed).is_some())?;
    // Prefer the last animation already in effect, then the earliest one to start.
    let wait = |a: &Animation| {
        if a.directed(0.).is_some() {
            0.
        } else {
            a.delay.max(0.)
        }
    };
    let entry = enters
        .iter()
        .rev()
        .filter(|a| declares(a, property))
        .min_by(|a, b| wait(a).total_cmp(&wait(b)));
    if let Some(a) = entry {
        if a.paused || a.direction != Direction::Normal || a.iterations != 1. {
            return None;
        }
        let track = a
            .keyframes
            .track(property, Value::scalar(0.), false, &a.easing);
        // A negative delay can skip whole intervals. At a shared offset the
        // last stop supplies the easing into the next distinct stop.
        let age = (-a.delay).max(0.);
        let next = track.partition_point(|stop| stop.0 * a.duration <= age);
        let Some(&(offset, _, end)) = track.get(next) else {
            // An instantaneous entrance can still be waiting for its start.
            return (a.delay > 0.).then(|| Return {
                delay: a.delay,
                duration: 0.,
                easing: Easing::Linear,
                target: Target::Live,
            });
        };
        let (previous, easing, from) = track[next - 1];
        let explicit = a.keyframes.0.iter().any(|frame| {
            frame.offset == offset && frame.values.iter().any(|(p, _)| *p == property)
        });
        return Some(Return {
            delay: a.delay.max(0.),
            duration: offset * a.duration - age,
            easing: easing.clone(),
            target: if explicit {
                Target::To(end)
            } else {
                Target::From {
                    value: from,
                    skipped: age - previous * a.duration,
                }
            },
        });
    }
    let start = match exit.direction {
        Direction::Reverse | Direction::AlternateReverse => 1.,
        Direction::Normal | Direction::Alternate => 0.,
    };
    let first =
        exit.keyframes.0.iter().find(|frame| {
            frame.offset == start && frame.values.iter().any(|(p, _)| *p == property)
        });
    let delay = if first.is_some() && matches!(exit.fill, FillMode::Backwards | FillMode::Both) {
        exit.delay.min(0.)
    } else {
        exit.delay
    };
    Some(Return {
        delay: 0.,
        duration: exit.duration.min(left + (elapsed - delay).max(0.)),
        easing: first
            .and_then(|f| f.easing.clone())
            .unwrap_or_else(|| exit.easing.clone()),
        target: Target::Live,
    })
}

/// One element on its way out, or coming back from an interrupted exit.
pub(crate) struct Exit {
    engine: Engine,
    size: [f64; 2],
    end: f64,
    pub address: Option<Vec<u8>>,
    exits: Animations,
    start: [f64; 6],
    remaining: [f64; 4],
    returning: [Option<Return>; 4],
}

impl Exit {
    /// Start from the element's size and from the place, scale, angle and opacity that it has.
    pub fn play(wire: &str, size: [f64; 2], look: [f64; 6]) -> Option<Self> {
        let motion = decode_base64_wire(wire).ok()?;
        let exit = Animations(
            motion
                .exit
                .iter()
                .map(crate::keyframes::animation)
                .collect(),
        );
        let [x, y, scale_x, scale_y, rotate, opacity] = look;
        let mut engine = Engine::new();
        engine.set_translate_box(NODE, Some((size[0], size[1])));
        for (property, value) in [
            (Property::Translate, Value::new(x, y)),
            (Property::Scale, Value::new(scale_x, scale_y)),
            (Property::Rotate, Value::scalar(rotate)),
            (Property::Opacity, Value::scalar(opacity)),
        ] {
            let change = Change {
                node: NODE,
                property,
                value,
                velocity: None,
            };
            engine.observe(change).ok()?;
        }
        let end = engine.play_exit(NODE, &exit).ok()?;
        Some(Self {
            engine,
            size,
            end,
            address: motion.exit_address,
            exits: exit,
            start: look,
            remaining: [0.; 4],
            returning: Default::default(),
        })
    }

    /// The place, scale, angle and opacity after `seconds`, or none once the element is gone.
    pub fn sample(&mut self, seconds: f64) -> Option<[f64; 6]> {
        if seconds >= self.end {
            return None;
        }
        self.engine.advance(seconds).ok()?;
        let value = |property| self.engine.sampled_value(NODE, property);
        let at = value(Property::Translate)?;
        let scale = value(Property::Scale)?;
        Some([
            at.x + at.z / 100. * self.size[0],
            at.y + at.w / 100. * self.size[1],
            scale.x,
            scale.y,
            value(Property::Rotate)?.x,
            value(Property::Opacity)?.x,
        ])
    }

    pub fn carry(&mut self, prior: &Self, age: f64) {
        for (left, leg) in self.remaining.iter_mut().zip(&prior.returning) {
            if let Some(leg) = leg {
                *left = (leg.delay + leg.duration - age).max(0.);
            }
        }
    }

    pub fn turn(&mut self, wire: Option<&str>, seconds: f64) -> bool {
        let mut enters = Vec::new();
        if let Some(wire) = wire {
            let Ok(motion) = decode_base64_wire(wire) else {
                return false;
            };
            if self.address.is_none() || self.address != motion.exit_address {
                return false;
            }
            if !motion.timeline.is_some_and(|t| t.consumer != 0) {
                enters.extend(motion.enter.iter().map(crate::keyframes::animation));
            }
        }
        let Some(start) = self.sample(seconds) else {
            return false;
        };
        self.start = start;
        self.returning = std::array::from_fn(|i| {
            interval(
                &self.exits,
                &enters,
                CHANNELS[i].0,
                seconds,
                self.remaining[i],
            )
        });
        self.returning
            .iter()
            .flatten()
            .any(|track| track.delay + track.duration > 0.)
    }

    pub fn back(&self, seconds: f64, size: [f64; 2], mut live: [f64; 6]) -> Option<[f64; 6]> {
        let mut active = false;
        for ((_, at, len), track) in CHANNELS.into_iter().zip(&self.returning) {
            let Some(track) = track else { continue };
            if seconds >= track.delay + track.duration {
                continue;
            }
            active = true;
            let p = if seconds <= track.delay {
                0.
            } else {
                track
                    .easing
                    .progress((seconds - track.delay) / track.duration)
            };
            for axis in 0..len {
                let i = at + axis;
                let resolve = |v: Value| [v.x, v.y][axis] + [v.z, v.w][axis] * size[axis] / 100.;
                let start = self.start[i];
                live[i] = match track.target {
                    Target::Live => start + p * (live[i] - start),
                    Target::To(end) => start + p * (resolve(end) - start),
                    Target::From { .. } if seconds <= track.delay => start,
                    // An implicit end is the underlying style. The live player is already
                    // interpolating toward it, possibly further along after a negative delay.
                    Target::From { value, skipped } => {
                        let from = resolve(value);
                        if skipped == 0. {
                            live[i] + (1. - p) * (start - from)
                        } else {
                            let phase = (skipped + seconds) / (skipped + track.duration);
                            let progress = track.easing.progress(phase);
                            let end = if progress == 0. {
                                live[i]
                            } else {
                                from + (live[i] - from) / progress
                            };
                            start + p * (end - start)
                        }
                    }
                };
            }
        }
        active.then_some(live)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyframes::wire::{WireAnim, WireEasing, WireStop};

    const EMPTY: WireStop = WireStop {
        offset: 1.,
        easing: None,
        opacity: None,
        translate: None,
        scale: None,
        rotate: None,
        background: None,
    };

    fn animation(stop: WireStop) -> WireAnim {
        WireAnim {
            name: "leave".into(),
            duration_ms: 200.,
            delay_ms: 100.,
            iterations: 1.,
            infinite: false,
            paused: false,
            direction: 0,
            fill_mode: 0,
            easing: WireEasing::Linear,
            transforms: Vec::new(),
            transform_stops: 0,
            stops: vec![stop],
        }
    }

    fn exit(stop: WireStop, infinite: bool) -> Option<Exit> {
        let anim = WireAnim {
            infinite,
            ..animation(stop)
        };
        let wire = crate::keyframes::wire::encode_base64_motion(&[], &[anim], None).unwrap();
        Exit::play(&wire, [100., 40.], [10., 0., 1., 1., 0., 0.8])
    }

    #[test]
    fn an_exit_starts_from_the_look_that_the_element_had() {
        let stop = WireStop {
            opacity: Some(0.),
            translate: Some([0., 0., 0., 50.]),
            ..EMPTY
        };
        let mut exit = exit(stop, false).unwrap();
        let mut look = |at: f64| {
            let look = exit.sample(at)?;
            Some(look.map(|n| (n * 100.).round() / 100.))
        };
        for waiting in [0., 0.1] {
            assert_eq!(look(waiting), Some([10., 0., 1., 1., 0., 0.8]));
        }
        assert_eq!(look(0.2), Some([5., 10., 1., 1., 0., 0.4]));
        assert_eq!(look(0.31), None);
    }

    #[test]
    fn a_reversed_exit_holds_its_last_stop_during_the_delay() {
        let rest = [0., 0., 1., 1., 0., 1.];
        let size = [80., 32.];
        for direction in [Direction::Reverse, Direction::AlternateReverse] {
            let leave = WireAnim {
                direction: direction as u8,
                fill_mode: FillMode::Backwards as u8,
                ..animation(WireStop {
                    opacity: Some(0.),
                    ..EMPTY
                })
            };
            let wire = crate::keyframes::wire::encode_base64_motion(&[], &[leave], None).unwrap();
            let mut exit = Exit::play(&wire, size, rest).unwrap();
            assert_eq!(exit.sample(0.08).unwrap()[5], 0.);
            assert!(exit.turn(None, 0.08));
            assert_eq!(exit.back(0.04, size, rest).unwrap()[5], 0.5);
            assert_eq!(exit.back(0.08, size, rest), None);
        }
    }

    #[test]
    fn every_exit_ends() {
        let mut still = exit(EMPTY, false).unwrap();
        assert!(still.sample(0.29).is_some() && still.sample(0.31).is_none());
        assert!(exit(EMPTY, true).is_none());
    }

    #[test]
    fn an_exit_turns_at_its_sample_and_carries_the_unfinished_time() {
        let leave = WireAnim {
            name: "leave".into(),
            duration_ms: 2000.,
            delay_ms: 0.,
            iterations: 1.,
            fill_mode: 3,
            ..animation(WireStop {
                opacity: Some(0.),
                translate: Some([100., 0., 0., 0.]),
                scale: Some([0.5; 2]),
                rotate: Some(30.),
                ..EMPTY
            })
        };
        let size = [80., 32.];
        let rest = [0., 0., 1., 1., 0., 1.];
        let wire = |enter: &[WireAnim]| {
            crate::keyframes::wire::encode_base64_addressed(
                enter,
                std::slice::from_ref(&leave),
                None,
                Some(b"tip"),
            )
            .unwrap()
        };
        let mut first = Exit::play(&wire(&[]), size, rest).unwrap();
        let at = [40., 0., 0.8, 0.8, 12., 0.6];
        assert_eq!(first.sample(0.8), Some(at));
        assert!(first.turn(None, 0.8));
        let mut moving = rest;
        moving[0] = 20.;
        assert_eq!(first.back(0.4, size, moving).unwrap()[0], 30.);
        assert_eq!(first.back(0., size, rest), Some(at));
        let half = [20., 0., 0.9, 0.9, 6., 0.8];
        assert_eq!(first.back(0.4, size, rest), Some(half));
        assert_eq!(first.back(0.8, size, rest), None);

        let mut next = Exit::play(&wire(&[]), size, half).unwrap();
        next.carry(&first, 0.4);
        assert_eq!(next.sample(0.), Some(half));
        assert!(next.turn(None, 0.1));
        assert!(next.back(0.49, size, rest).is_some());
        assert!(next.back(0.5, size, rest).is_none());

        let appear = WireAnim {
            duration_ms: 300.,
            delay_ms: 100.,
            fill_mode: 0,
            stops: vec![WireStop {
                opacity: Some(1.),
                ..EMPTY
            }],
            ..leave.clone()
        };
        let mut delayed = Exit::play(&wire(&[]), size, rest).unwrap();
        assert!(delayed.turn(Some(&wire(&[appear])), 0.8));
        assert_eq!(delayed.back(0.1, size, rest).unwrap()[5], 0.6);
        assert_eq!(delayed.back(0.25, size, rest).unwrap()[5], 0.8);
        assert_eq!(
            delayed.back(0.4, size, rest),
            Some([20., 0., 0.9, 0.9, 6., 1.])
        );

        let from = animation(WireStop {
            offset: 0.,
            opacity: Some(0.),
            ..EMPTY
        });
        let mut implicit = Exit::play(&wire(&[]), size, rest).unwrap();
        assert!(implicit.turn(Some(&wire(&[from.clone()])), 0.8));
        let mut live = rest;
        live[5] = 0.5;
        assert_eq!(implicit.back(0.2, size, live).unwrap()[5], 0.8);

        let mut late = Exit::play(&wire(&[]), size, rest).unwrap();
        let entry = WireAnim {
            delay_ms: -500.,
            duration_ms: 1000.,
            ..from
        };
        assert!(late.turn(Some(&wire(&[entry.clone()])), 0.8));
        assert_eq!(late.back(0., size, live).unwrap()[5], 0.6);
        live[5] = 0.75;
        assert_eq!(late.back(0.25, size, live).unwrap()[5], 0.8);

        let mut held = Exit::play(&wire(&[]), size, rest).unwrap();
        let steps = WireAnim {
            delay_ms: -100.,
            easing: WireEasing::Steps {
                count: 2,
                position: 1,
            },
            ..entry
        };
        assert!(held.turn(Some(&wire(&[steps])), 0.8));
        live[5] = 0.;
        assert_eq!(held.back(0.2, size, live).unwrap()[5], 0.6);
    }

    #[test]
    fn a_return_uses_the_time_left_to_the_next_entrance_stop() {
        let stop = |offset, opacity| WireStop {
            opacity: Some(opacity),
            offset,
            ..EMPTY
        };
        let leave = WireAnim {
            delay_ms: 0.,
            duration_ms: 2000.,
            ..animation(stop(1., 0.))
        };
        let wire = |enter: &[WireAnim]| {
            crate::keyframes::wire::encode_base64_addressed(
                enter,
                std::slice::from_ref(&leave),
                None,
                Some(b"tip"),
            )
            .unwrap()
        };
        let rest = [0., 0., 1., 1., 0., 1.];
        let size = [80., 32.];
        let back = |delay_ms, duration_ms, stops| {
            let mut exit = Exit::play(&wire(&[]), size, rest).unwrap();
            let enter = WireAnim {
                delay_ms,
                duration_ms,
                stops,
                ..animation(EMPTY)
            };
            assert!(exit.turn(Some(&wire(&[enter])), 0.8));
            move |at| exit.back(at, size, rest).map(|pose| pose[5])
        };
        let to = stop(1., 1.);
        let instant = back(100., 0., vec![to.clone()]);
        assert_eq!(instant(0.099), Some(0.6));
        assert_eq!(instant(0.1), None);
        assert_eq!(instant(0.101), None);
        let mut first = stop(0., 0.);
        first.easing = Some(WireEasing::EaseIn);
        let duplicate = back(0., 1000., vec![first, stop(0., 0.25), to.clone()]);
        assert_eq!(duplicate(0.), Some(0.6));
        assert_eq!(duplicate(0.5), Some(0.8));
        for stops in [vec![to.clone()], vec![stop(0.25, 0.), to.clone()]] {
            let elapsed = back(-500., 1000., stops);
            assert_eq!(elapsed(0.), Some(0.6));
            assert_eq!(elapsed(0.25), Some(0.8));
            assert_eq!(elapsed(0.5), None);
        }
    }
}
