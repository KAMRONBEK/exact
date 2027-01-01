//! What a box plays, for `motion("id", then=action)` (LLP 1172.012 E13).
use super::{HybridGestureSession, STYLE_PROPERTIES};
use std::fmt::Write;

fn ended(over: bool) -> &'static str {
    if over {
        " ended"
    } else {
        ""
    }
}

impl HybridGestureSession {
    /// One line per property and target or animation name, in list order. The suffix is
    /// ` ended` for a completed track and ` inactive` for one that cannot end by itself.
    /// `starting` replaces the animation list with the one due on the next frame.
    pub fn tracks(&mut self, node: u64, now: f64, starting: Option<&str>) -> String {
        if now > self.engine.now() {
            let _ = self.engine.advance(now);
        }
        let mut out = String::new();
        for (i, &property) in STYLE_PROPERTIES.iter().enumerate() {
            let Some(to) = self.engine.target(node, property) else {
                continue;
            };
            let ended = ended(!self.engine.is_active(node, property));
            let _ = writeln!(out, "{i} {} {} {} {}{ended}", to.x, to.y, to.z, to.w);
        }
        #[cfg(any(test, exact_list_transitions))]
        if let Some((track, target)) = self.transitions.get_mut(&node) {
            track.present(&self.engine);
            let _ = writeln!(
                out,
                "transform {target}{}",
                ended(track.underway().is_none())
            );
        }
        self.write_animations(&mut out, node, starting);
        out
    }

    #[cfg(any(test, exact_android_keyframes))]
    fn write_animations(&self, out: &mut String, node: u64, starting: Option<&str>) {
        let now = self.engine.sample_time();
        let plays = self.engine.animation_plays(node);
        // Paused and endless entries occupy a position when pairing names, but have no answer.
        let mut entry = |name: &str, paused: bool, end: f64, elapsed: f64| {
            let suffix = if paused || !end.is_finite() {
                " inactive"
            } else {
                ended(end <= elapsed)
            };
            let _ = writeln!(out, "@{name}{suffix}");
        };
        let Some(wire) = starting else {
            for play in plays {
                entry(
                    &play.animation.name,
                    play.hold.is_some(),
                    play.end_at(now),
                    now,
                );
            }
            return;
        };
        #[cfg(any(test, exact_android_animation_start))]
        let Some((start, wire)) = crate::keyframes::split_start(wire) else {
            return;
        };
        let Ok(motion) = crate::keyframes::wire::decode_base64_wire(wire) else {
            return;
        };
        if motion.timeline.is_some_and(|t| t.consumer != 0) {
            return;
        }
        for (index, spec) in motion.enter.iter().enumerate() {
            let animation = crate::keyframes::animation(spec);
            #[cfg(any(test, exact_android_animation_start))]
            if let Some((_, age)) = start {
                entry(
                    &spec.name,
                    animation.paused,
                    animation.end_time(),
                    f64::from(age) / 1000.,
                );
                continue;
            }
            let later = motion.enter[index + 1..]
                .iter()
                .filter(|a| a.name == spec.name)
                .count();
            let elapsed = plays
                .iter()
                .rev()
                .filter(|p| p.animation.name == spec.name)
                .nth(later)
                .map_or(0., |play| exact_motion::AnimationPlay::local(play, now));
            entry(&spec.name, animation.paused, animation.end_time(), elapsed);
        }
    }

    #[cfg(not(any(test, exact_android_keyframes)))]
    fn write_animations(&self, _: &mut String, _: u64, _: Option<&str>) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyframes::wire::{encode_base64_motion, WireAnim, WireEasing, WireStop};
    use exact_motion::Property;

    fn row(names: &[(&str, bool, bool)]) -> String {
        let stop = WireStop {
            offset: 1.,
            easing: None,
            opacity: Some(0.),
            translate: None,
            scale: None,
            rotate: None,
            background: None,
        };
        let enter: Vec<_> = names
            .iter()
            .map(|&(name, infinite, paused)| WireAnim {
                name: name.into(),
                duration_ms: 200.,
                delay_ms: 100.,
                iterations: 1.,
                infinite,
                paused,
                direction: 0,
                fill_mode: 0,
                easing: WireEasing::Linear,
                transforms: Vec::new(),
                transform_stops: 0,
                stops: vec![stop.clone()],
            })
            .collect();
        encode_base64_motion(&enter, &[], None).unwrap()
    }

    #[test]
    fn awning_reverses_at_the_displayed_angle_and_finishes_at_the_shortened_time() {
        let mut player = HybridGestureSession::new(8.);
        let timing = exact_motion::Transitions::parse("transform 1s linear")
            .unwrap()
            .0
            .remove(0);
        let set = |player: &mut HybridGestureSession, text: &str, now| {
            assert!(player.set_list(2, text.into(), Some(timing.clone()), now));
        };
        set(&mut player, "none", 0.);
        set(&mut player, "skewX(60deg) scaleY(2)", 0.);
        // Lower left of a 100 by 40 box with a top hinge, sampled in Chrome.
        for (time, x, y) in [
            (0., 0., 40.),
            (0.25, 13.39746, 50.),
            (0.5, 34.64102, 60.),
            (0.75, 13.39746, 50.),
            (1., 0., 40.),
        ] {
            if time == 1. {
                assert_eq!(player.tracks(2, time, None), "transform none ended\n");
            }
            assert_eq!(player.sample_transform(2, time).1, time < 1.);
            let corner = |player: &HybridGestureSession| {
                let m = player.sample_list(2).unwrap_or([1., 0., 0., 1., 0., 0.]);
                (40. * m[2], 40. * m[3])
            };
            let (u, v) = corner(&player);
            assert!(
                (u - x).abs() < 0.001 && (v - y).abs() < 0.001,
                "{time}: {u} {v}"
            );
            if time == 0.5 {
                set(&mut player, "none", time);
                assert_eq!(corner(&player), (u, v));
                assert_eq!(player.tracks(2, time, None), "transform none\n");
            }
        }
        assert_eq!(player.tracks(2, 1., None), "transform none ended\n");
        set(&mut player, "skewX(45deg)", 1.);
        player.sample_transform(2, 2.);
        set(&mut player, "scaleY(2)", 2.);
        assert!(player.sample_transform(2, 2.5).1);
        let matrix = player.sample_list(2).unwrap();
        assert!((matrix[2] - 0.75).abs() < 1e-5 && matrix[3] == 1.5);
        player.detach_node(2);
        assert!(player.tracks(2, 1., None).is_empty());
    }

    #[test]
    fn removing_a_list_leaves_the_fade_running() {
        let mut player = HybridGestureSession::new(8.);
        let timing = exact_motion::Transitions::parse("transform 1s linear")
            .unwrap()
            .0
            .remove(0);
        for (opacity, text) in [(1., "none"), (0., "skewX(60deg)")] {
            assert!(player.set_style(
                2,
                Property::Opacity,
                [opacity, 0., 0., 0.],
                (0., 0.),
                0,
                1.,
                0.,
                [0.; 4],
                0.
            ));
            assert!(player.set_list(2, text.into(), Some(timing.clone()), 0.));
        }
        assert_eq!(player.sample_transform(2, 0.5).0[4], 0.5);
        assert!(player.sample_list(2).is_some());
        assert!(player.set_list(2, String::new(), None, 0.5));
        assert!(player.sample_list(2).is_none());
        assert_eq!(player.tracks(2, 0.5, None), "3 0 0 0 0\n");
        assert_eq!(player.sample_transform(2, 0.75).0[4], 0.25);
        assert_eq!(player.tracks(2, 1., None), "3 0 0 0 0 ended\n");
    }

    #[test]
    fn a_transition_is_a_track_until_it_ends_and_a_new_target_is_another() {
        let mut session = HybridGestureSession::new(8.);
        let mut fade = |session: &mut HybridGestureSession, to: f64, curve: i32, now: f64| {
            let row = [to, 0., 0., 0.];
            let set = session.set_style(
                2,
                Property::Opacity,
                row,
                (0., 0.),
                curve,
                1.,
                0.,
                [0.; 4],
                now,
            );
            assert!(set);
        };
        fade(&mut session, 1., 0, 0.);
        assert_eq!(session.tracks(2, 0., None), "3 1 0 0 0 ended\n");
        fade(&mut session, 0., 0, 1.);
        assert_eq!(session.tracks(2, 1.5, None), "3 0 0 0 0\n");
        assert_eq!(session.tracks(3, 1.5, None), "");
        // Turned around half way.
        fade(&mut session, 1., 0, 1.5);
        assert_eq!(session.tracks(2, 1.6, None), "3 1 0 0 0\n");
        assert_eq!(session.tracks(2, 2.6, None), "3 1 0 0 0 ended\n");
        // Without time it is at its value at once.
        fade(&mut session, 0., -1, 3.);
        assert_eq!(session.tracks(2, 3., None), "3 0 0 0 0 ended\n");
    }

    /// As on Linux, a new value that a finger keeps from showing is not at its end.
    #[test]
    fn a_change_under_a_finger_ends_after_the_finger_lets_go() {
        let mut session = HybridGestureSession::new(8.);
        let mut set = |session: &mut HybridGestureSession, x: f64, now: f64| {
            let row = [x, 0., 0., 0.];
            assert!(session.set_style(
                2,
                Property::Translate,
                row,
                (0., 0.),
                0,
                1.,
                0.,
                [0.; 4],
                now
            ));
        };
        set(&mut session, 0., 0.);
        let hold = (session.engine)
            .begin_hold(2, Property::Translate, 1., None)
            .unwrap()
            .unwrap();
        set(&mut session, 240., 1.1);
        assert_eq!(session.tracks(2, 9., None), "0 240 0 0 0\n");
        assert!(session
            .engine
            .end_hold(hold.token, 9., exact_motion::HoldEnd::Cancel)
            .is_ok());
        assert_eq!(session.tracks(2, 60., None), "0 240 0 0 0 ended\n");
    }

    #[test]
    fn pending_entries_pair_from_the_end_and_use_the_new_timing() {
        let mut session = HybridGestureSession::new(8.);
        let pulse = ("pulse", false, false);
        let single = row(&[pulse]);
        let both = row(&[pulse, pulse]);
        session.play_keyframes(2, &single, 0., false).unwrap();
        assert_eq!(
            session.tracks(2, 0.4, Some(&both)),
            "@pulse\n@pulse ended\n"
        );
        session.play_keyframes(2, &both, 0.4, false).unwrap();
        assert_eq!(session.tracks(2, 0.5, None), "@pulse\n@pulse ended\n");
        assert_eq!(session.tracks(2, 0.5, Some(&single)), "@pulse ended\n");
        let mut faster = crate::keyframes::wire::decode_base64_wire(&both).unwrap();
        faster.enter[0].duration_ms = 20.;
        let wire = encode_base64_motion(&faster.enter, &[], None).unwrap();
        assert_eq!(
            session.tracks(2, 0.55, Some(&wire)),
            "@pulse ended\n@pulse ended\n"
        );
    }

    #[test]
    fn pending_entries_use_the_session_age_even_before_the_first_frame() {
        let mut session = HybridGestureSession::new(8.);
        let wire = row(&[("flash", false, false), ("pulse", false, false)]);
        for (age, expected) in [
            (250, "@flash\n@pulse\n"),
            (450, "@flash ended\n@pulse ended\n"),
        ] {
            let timed = format!("@1000:{age}:{wire}");
            assert_eq!(session.tracks(2, 0., Some(&timed)), expected);
            session.play_keyframes(2, &timed, 0., false).unwrap();
            assert_eq!(session.tracks(2, 0., None), expected);
        }
    }

    #[test]
    fn resuming_with_the_same_start_catches_up_to_the_session() {
        let mut session = HybridGestureSession::new(8.);
        for (paused, age, expected) in [
            (true, 100, "@pulse inactive\n"),
            (true, 400, "@pulse inactive\n"),
            (false, 450, "@pulse ended\n"),
        ] {
            let wire = row(&[("pulse", false, paused)]);
            let timed = format!("@1000:{age}:{wire}");
            assert_eq!(session.tracks(2, 0., Some(&timed)), expected);
            session.play_keyframes(2, &timed, 0., false).unwrap();
            assert_eq!(session.tracks(2, 0., None), expected);
        }
    }

    #[test]
    fn entries_without_an_end_are_inactive() {
        let mut session = HybridGestureSession::new(8.);
        let wire = row(&[
            ("enter", false, false),
            ("spin", true, false),
            ("wait", false, true),
        ]);
        // The box starts them with its next frame.
        assert_eq!(
            session.tracks(2, 0., Some(&wire)),
            "@enter\n@spin inactive\n@wait inactive\n"
        );
        assert!(session.play_keyframes(2, &wire, 0., false).is_some());
        assert_eq!(
            session.tracks(2, 0.25, None),
            "@enter\n@spin inactive\n@wait inactive\n"
        );
        // The next row keeps one animation, and has one more that is yet to start.
        let next = row(&[("enter", false, false), ("leave", false, false)]);
        assert_eq!(session.tracks(2, 0.25, Some(&next)), "@enter\n@leave\n");
        assert_eq!(
            session.tracks(2, 0.31, None),
            "@enter ended\n@spin inactive\n@wait inactive\n"
        );
        assert_eq!(
            session.tracks(2, 0.31, Some(&next)),
            "@enter ended\n@leave\n"
        );
        assert_eq!(session.tracks(2, 0.31, Some("")), "");
    }
}
