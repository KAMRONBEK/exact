//! Committed short sounds (LLP 1096). Keep one voice table per session across reloads.
use super::*;
use exact_plan::{Plan, Value};

#[derive(Debug, PartialEq)]
pub enum Op {
    Play {
        id: u64,
        src: String,
        at: f64,
        gain: f64,
        rate: f64,
        pan: f64,
    },
    Set {
        id: u64,
        gain: Option<f64>,
        rate: Option<f64>,
        pan: Option<f64>,
        ramp: f64,
    },
    End {
        id: u64,
        at: f64,
    },
    Dropped(&'static str),
}

#[derive(Default)]
pub struct Voices {
    next: u64,
    voices: Vec<Voice>,
}

struct Voice {
    id: u64,
    group: String,
    start: f64,
    cut: f64,
    anchor: f64,
    left: f64,
    from: f64,
    rate: f64,
    ramp: f64,
}

impl Voice {
    // The area under the rate curve is elapsed file time, including a partial glide.
    fn position(&self, t: f64) -> (f64, f64) {
        let elapsed = t - self.anchor;
        let linear = elapsed.min(self.ramp);
        let rate = if self.ramp > 0. {
            self.from + (self.rate - self.from) * (linear / self.ramp)
        } else {
            self.rate
        };
        let used = linear * (rate + self.from) / 2. + (elapsed - linear) * self.rate;
        (self.left - used, rate)
    }

    fn active(&self, t: f64) -> bool {
        self.start <= t && t < self.cut && self.position(t).0 > 0.
    }
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// Drain after commit. Keep the table through reload and call [Voices::end] at teardown.
    pub fn take_sounds(&mut self, voices: &mut Voices) -> Vec<Op> {
        let mut ops = Vec::new();
        if let Some(session) = self.session.as_mut() {
            for (name, args) in
                session.drain_matching_commands(|name| exact_plan::SOUND_COMMANDS.contains(&name))
            {
                voices.apply(&self.plan, session.now(), &name, &args, &mut ops);
            }
        }
        ops
    }
}

impl Voices {
    pub fn end(&mut self, now: f64) -> Vec<Op> {
        self.voices
            .drain(..)
            .filter(|v| v.start > now || v.active(now))
            .map(|v| Op::End { id: v.id, at: now })
            .collect()
    }

    // Slowing a clip can fill a slot previously free at a scheduled start.
    fn check_waiting(&mut self, now: f64, ops: &mut Vec<Op>) {
        if self.voices.len() <= 32 {
            return;
        }
        let mut waiting: Vec<_> = self
            .voices
            .iter()
            .filter(|v| v.start > now)
            .map(|v| (v.start, v.id))
            .collect();
        waiting.sort_unstable_by(|a, b| a.partial_cmp(b).unwrap());
        for (at, id) in waiting {
            if self
                .voices
                .iter()
                .filter(|v| (v.start < at || v.id < id) && v.active(at))
                .count()
                >= 32
            {
                self.voices.retain(|v| v.id != id);
                ops.push(Op::End { id, at: now });
                ops.push(Op::Dropped("32 voices sounding"));
            }
        }
    }

    fn apply(&mut self, plan: &Plan, now: f64, name: &str, args: &[Value], ops: &mut Vec<Op>) {
        if let ("playSounds", [Value::List(hits)]) = (name, args) {
            for hit in hits.as_slice() {
                if let Value::Record(fields) = hit {
                    self.apply(plan, now, "playSound", fields.as_slice(), ops);
                }
            }
            return;
        }
        if args
            .iter()
            .any(|v| matches!(v, Value::Number(n) if !n.is_finite()))
        {
            ops.push(Op::Dropped("Nonfinite sound parameter"));
            return;
        }
        let number = |i: usize| args.get(i).and_then(Value::as_number);
        let text = |i: usize| args.get(i).and_then(Value::as_str);
        let play = name == "playSound";
        let group = text(if play { 3 } else { 0 });
        let gain = number(if play { 2 } else { 1 }).map(|n| n.clamp(0., 1.));
        let rate = number(if play { 4 } else { 2 }).map(|n| n.clamp(0.25, 4.));
        let pan = number(if play { 5 } else { 3 }).map(|n| n.clamp(-1., 1.));
        self.voices.retain(|v| v.start > now || v.active(now));
        if !play {
            self.voices.retain_mut(|v| {
                if group.is_some_and(|g| g != v.group) {
                    return true;
                }
                let id = v.id;
                if name == "stopSounds" {
                    ops.push(Op::End { id, at: now });
                    return false;
                }
                let ramp = if v.start > now {
                    0.
                } else {
                    number(4).unwrap_or(20.).max(0.)
                };
                if let Some(target) = rate {
                    let t = now.max(v.start);
                    (v.left, v.from) = v.position(t);
                    v.anchor = t;
                    v.rate = target;
                    v.ramp = ramp;
                }
                ops.push(Op::Set {
                    id,
                    gain,
                    rate,
                    pan,
                    ramp,
                });
                true
            });
            if rate.is_some() {
                self.check_waiting(now, ops);
            }
            return;
        }
        let src = text(0).unwrap_or_default();
        let Some(file) = plan.sounds.iter().find(|row| plan.str(row.src) == src) else {
            ops.push(Op::Dropped("Undeclared sound"));
            return;
        };
        let at = number(1).unwrap_or(now).max(now);
        let group = group.unwrap_or_default();
        let same = |w: &Voice| !group.is_empty() && w.group == group;
        if at > now && self.voices.iter().filter(|w| w.start > now).count() >= 256 {
            ops.push(Op::Dropped("256 voices waiting"));
            return;
        }
        let cut = self
            .voices
            .iter()
            .filter(|w| same(w) && w.start > at)
            .map(|w| w.start)
            .fold(f64::INFINITY, f64::min);
        let id = self.next + 1;
        let rate = rate.unwrap_or(1.);
        let v = Voice {
            id,
            group: group.into(),
            start: at,
            cut,
            anchor: at,
            left: 1000. * file.frames as f64 / file.rate as f64,
            from: rate,
            rate,
            ramp: 0.,
        };
        // Check every start the new clip spans before committing any group cuts.
        for t in core::iter::once(at).chain(self.voices.iter().map(|w| w.start)) {
            if v.active(t)
                && self
                    .voices
                    .iter()
                    .filter(|w| !same(w) && w.active(t))
                    .count()
                    >= 32
            {
                ops.push(Op::Dropped("32 voices sounding"));
                return;
            }
        }
        self.voices.retain_mut(|w| {
            if same(w) && w.start <= at && at < w.cut {
                w.cut = at;
                ops.push(Op::End { id: w.id, at });
                return w.start < at;
            }
            true
        });
        self.next = id;
        ops.push(Op::Play {
            id,
            src: src.into(),
            at,
            gain: gain.unwrap_or(1.),
            rate,
            pan: pan.unwrap_or(0.),
        });
        if cut.is_finite() {
            ops.push(Op::End { id, at: cut });
        }
        self.voices.push(v);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Op::*;
    use Value::Number as N;

    fn send() -> impl FnMut(f64, &str, &[Value]) -> Vec<Op> {
        let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
        b.sound("a", 48000, 48000, 1, "");
        let mut voices = Voices::default();
        move |now, name, args| {
            let mut out = vec![];
            voices.apply(b.plan(), now, name, args, &mut out);
            out
        }
    }

    #[test]
    fn only_committed_sounds_leave_the_engine_once_in_order() {
        use crate::failure_tests::{Host, Op as Input};
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../semantics/corpus/actions/play-sound.contract");
        let plan = contract::compile_path(&path).unwrap();
        let host = crate::failure_tests::test_host(DEFAULT_VIEWPORT);
        let links = Links {
            native: Some(&exact_core_plan::native_tables::NativeTables::COMMAND_OBSERVER),
            ..exact_core_link::dynamic(host.column)
        };
        let mut h = Host {
            engine: CoreEngine::selected(&plan, 7, host, links).unwrap(),
            scene: Default::default(),
            last: None,
        };
        let mut voices = Voices::default();
        for input in [Input::Open("/"), Input::Present, Input::Press("broken")] {
            h.apply(&input);
        }
        assert!(h.engine.take_sounds(&mut voices).is_empty());
        h.apply(&Input::Press("tick"));
        h.apply(&Input::Press("stop"));
        let ops = h.engine.take_sounds(&mut voices);
        assert!(
            matches!(
                ops[..],
                [
                    Play { id: 1, .. },
                    Play {
                        id: 2,
                        at: 100.,
                        gain: 0.5,
                        ..
                    },
                    Play {
                        id: 3,
                        rate: 2.,
                        pan: -0.5,
                        ..
                    },
                    End { id: 2, .. },
                    End { id: 1, .. },
                    End { id: 3, .. }
                ]
            ),
            "{ops:?}"
        );
        assert!(h.engine.take_sounds(&mut voices).is_empty());
    }

    #[test]
    fn reloading_the_plan_keeps_voices_until_session_end() {
        let mut voices = Voices::default();
        let mut ops = vec![];
        let mut old = exact_plan::builder::PlanBuilder::new(0, 0);
        old.sound("a", 48000, 48000, 1, "");
        for t in [0., 100.] {
            voices.apply(
                old.plan(),
                0.,
                "playSound",
                &[Value::str("a"), N(t)],
                &mut ops,
            );
        }
        let new = exact_plan::builder::PlanBuilder::new(0, 0);
        ops.clear();
        voices.apply(
            new.plan(),
            10.,
            "setSounds",
            &[Value::NONE, N(0.)],
            &mut ops,
        );
        assert!(matches!(
            ops[..],
            [
                Set {
                    id: 1,
                    ramp: 20.,
                    ..
                },
                Set {
                    id: 2,
                    ramp: 0.,
                    ..
                }
            ]
        ));
        assert_eq!(
            voices.end(20.),
            [End { id: 1, at: 20. }, End { id: 2, at: 20. }]
        );
        assert!(voices.end(20.).is_empty());
    }

    #[test]
    fn clock_bounds_and_bad_values() {
        let mut run = send();
        let mut hit = [Value::str("a"), N(-1.), N(2.), Value::NONE, N(9.), N(-3.)];
        for i in [1, 2, 4, 5] {
            let good = core::mem::replace(&mut hit[i], N(f64::NAN));
            assert!(matches!(run(30., "playSound", &hit)[..], [Dropped(_)]));
            hit[i] = good;
        }
        assert_eq!(
            run(30., "playSound", &hit),
            [Play {
                id: 1,
                src: "a".into(),
                at: 30.,
                gain: 1.,
                rate: 4.,
                pan: -1.
            }]
        );
        assert!(matches!(
            run(30., "playSound", &[Value::str("missing")])[..],
            [Dropped(_)]
        ));
        assert!(matches!(
            run(
                30.,
                "setSounds",
                &[Value::NONE, N(-1.), N(0.), N(2.), Value::NONE]
            )[..],
            [Set {
                id: 1,
                gain: Some(0.),
                rate: Some(0.25),
                pan: Some(1.),
                ramp: 20.
            }]
        ));
    }

    #[test]
    fn scheduled_group_cuts_and_live_changes() {
        let mut run = send();
        let group = Value::str("pad");
        let hit = |t| Value::record(vec![Value::str("a"), N(t), N(1.), group.clone()]);
        let ops = run(
            0.,
            "playSounds",
            &[Value::list(vec![hit(200.), hit(0.), hit(100.)])],
        );
        assert!(ops.contains(&End { id: 2, at: 100. }) && ops.contains(&End { id: 3, at: 200. }));
        run(10., "playSound", &[Value::str("a")]);
        let ops = run(
            110.,
            "setSounds",
            &[group.clone(), N(0.), Value::NONE, Value::NONE, N(40.)],
        );
        assert!(matches!(
            ops[..],
            [
                Set {
                    id: 1,
                    ramp: 0.,
                    ..
                },
                Set {
                    id: 3,
                    ramp: 40.,
                    ..
                }
            ]
        ));
        assert_eq!(
            run(110., "stopSounds", &[group]),
            [End { id: 1, at: 110. }, End { id: 3, at: 110. }]
        );
        assert_eq!(run(110., "stopSounds", &[]), [End { id: 4, at: 110. }]);
        assert!(run(111., "stopSounds", &[]).is_empty());
    }

    /// The web player answers to the same table (`web/tests/sounds-browser.test.mjs`).
    #[test]
    fn capacity_and_groups_match_the_shared_table() {
        fn value(json: &serde_json::Value) -> Value {
            match json {
                serde_json::Value::Null => Value::NONE,
                serde_json::Value::String(s) if s == "NaN" => N(f64::NAN),
                serde_json::Value::String(s) => Value::str(s),
                serde_json::Value::Array(hits) => Value::list(
                    hits.iter()
                        .map(|hit| {
                            Value::record(hit.as_array().unwrap().iter().map(value).collect())
                        })
                        .collect(),
                ),
                n => N(n.as_f64().unwrap()),
            }
        }
        let cases: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/sounds.json")).unwrap();
        for case in cases.as_array().unwrap() {
            let mut run = send();
            let (mut plays, mut drops) = (std::collections::BTreeMap::new(), 0);
            for step in case["steps"].as_array().unwrap() {
                let command = step["command"].as_array().unwrap();
                let mut args: Vec<_> = command[1..].iter().map(value).collect();
                for _ in 0..step["times"].as_u64().unwrap_or(1) {
                    let now = step["now"].as_f64().unwrap();
                    for op in run(now, command[0].as_str().unwrap(), &args) {
                        match op {
                            Play { id, at, .. } => _ = plays.insert(id, (at, None)),
                            End { id, at } => plays.get_mut(&id).unwrap().1 = Some(at),
                            Dropped(_) => drops += 1,
                            Set { .. } => {}
                        }
                    }
                    if let (Some(every), Some(N(at))) = (step["every"].as_f64(), args.get_mut(1)) {
                        *at += every;
                    }
                }
            }
            let name = &case["name"];
            assert_eq!(
                (plays.len() as u64, drops),
                (
                    case["plays"].as_u64().unwrap(),
                    case["drops"].as_u64().unwrap()
                ),
                "{name}"
            );
            if let Some(ends) = case["ends"].as_array() {
                let mut ended: Vec<_> = plays
                    .values()
                    .filter_map(|&(at, end)| Some([at, end?]))
                    .collect();
                ended.sort_by(|a, b| a.partial_cmp(b).unwrap());
                let ends: Vec<_> = ends
                    .iter()
                    .map(|e| [e[0].as_f64().unwrap(), e[1].as_f64().unwrap()])
                    .collect();
                assert_eq!(ended, ends, "{name}");
            }
        }
    }
}
