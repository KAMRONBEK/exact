use super::*;
#[test]
fn journal_lifetime_state_and_listener_refusal() {
    let mut w = World::new(60, 0);
    w.sounds([("chime", Synth::sine(880.0).seconds(0.25))]);
    let e = w.spawn_named("lantern-3", ());
    w.play("chime").at(e).gain(0.8).start();
    let j = w.journal();
    assert_eq!(
        j.last().unwrap().line,
        "t=0 tick=0 sfx chime at lantern-3 gain 0.80"
    );
    assert_eq!(w.resource::<Voices>().voices[0].ends, 15);
    assert!(state(&w).contains("\"at\":\"lantern-3\""));
    w.spawn(AudioListener);
    w.spawn_named("second", AudioListener);
    step(&mut w);
    step(&mut w);
    assert_eq!(w.query::<&AudioListener>().iter().count(), 1);
    assert_eq!(
        w.journal()
            .iter()
            .filter(|e| e.line.contains("second AudioListener"))
            .count(),
        1
    );
    for _ in 0..14 {
        w.step_clock();
    }
    step(&mut w);
    assert_eq!(w.resource::<Voices>().voices.len(), 1);
    w.step_clock();
    step(&mut w);
    assert!(w.resource::<Voices>().voices.is_empty());
}
#[test]
fn resident_voice_constructor_matches_world_play_timing_and_sanitizes_inputs() {
    let definition = Definition::new(Synth::sine(880.0).seconds(0.25));
    let voice = Voice::new(7, "chime", At::Ui, 0.8, 2.0, definition.clone(), 11, 60);
    assert_eq!(voice.id, 7);
    assert_eq!(voice.began, 11);
    assert_eq!(voice.gain, 0.8);
    assert_eq!(voice.pitch, 2.0);
    assert_eq!(voice.integrated_pitch, 2.0);
    assert_eq!(voice.ends, 19);
    assert_eq!(voice.playback, None);
    let clamped = Voice::new(0, "chime", At::Ui, f32::NAN, 99.0, definition, 0, 60);
    assert_eq!(clamped.gain, 0.0);
    assert_eq!(clamped.pitch, 16.0);
    assert_eq!(clamped.integrated_pitch, 16.0);
    let mut w = World::new(60, 0);
    w.sounds([("chime", Synth::sine(880.0).seconds(0.25))]);
    w.play("chime").gain(0.8).pitch(2.0).start();
    let played = &w.resource::<Voices>().voices[0];
    let built = Voice::new(
        played.id,
        "chime",
        At::Ui,
        0.8,
        2.0,
        played.definition.clone(),
        played.began,
        w.hz(),
    );
    assert_eq!(crate::bin::to_vec(played), crate::bin::to_vec(&built));

    // Looped definitions keep u64::MAX end tick; boundary/non-finite inputs sanitize safely.
    let looped = Voice::new(
        9,
        "hum",
        At::Ui,
        1.0,
        1.0,
        Definition::new(Synth::sine(220.0).seconds(0.5).looped()),
        42,
        60,
    );
    assert_eq!(looped.ends, u64::MAX);
    let def = Definition::new(Synth::sine(440.0).seconds(0.25));
    let neg_gain = Voice::new(1, "a", At::Ui, -5.0, 0.0, def.clone(), 0, 60);
    assert_eq!(neg_gain.gain, 0.0);
    assert_eq!(neg_gain.pitch, 0.01);
    assert_eq!(neg_gain.integrated_pitch, 0.01);
    let hi_gain = Voice::new(2, "a", At::Ui, 9.0, f32::NAN, def.clone(), u64::MAX, 60);
    assert_eq!(hi_gain.gain, 4.0);
    assert_eq!(hi_gain.pitch, 1.0);
    assert_eq!(hi_gain.integrated_pitch, 1.0);
    assert_eq!(hi_gain.ends, u64::MAX);
    let inf = Voice::new(
        3,
        "a",
        At::Ui,
        f32::INFINITY,
        f32::NEG_INFINITY,
        def.clone(),
        0,
        60,
    );
    assert_eq!(inf.gain, 0.0);
    assert_eq!(inf.pitch, 1.0);

    // Stepping a Voice::new voice creates no spurious Playback checkpoint, expires at ends,
    // and supports audio::pitch retargeting.
    let mut sim = World::new(60, 0);
    sim.sounds([("chime", Synth::sine(440.0).seconds(0.25))]);
    let staged = Voice::new(50, "chime", At::Ui, 0.5, 1.0, def, 0, sim.hz());
    assert_eq!(staged.ends, 15);
    sim.resource_mut::<Voices>().voices.push(staged);
    step(&mut sim);
    assert_eq!(sim.resource::<Voices>().voices.len(), 1);
    assert_eq!(sim.resource::<Voices>().voices[0].playback, None);
    pitch(&mut sim, 50, 2.0);
    for _ in 0..5 {
        sim.step_clock();
    }
    step(&mut sim);
    assert!(sim.resource::<Voices>().voices[0].playback.is_some());
    for _ in 0..10 {
        sim.step_clock();
    }
    step(&mut sim);
    assert!(sim.resource::<Voices>().voices.is_empty());
}
#[test]
#[should_panic(expected = "unknown sound `missing`")]
fn unknown_sound_names_itself() {
    World::new(60, 0).play("missing").start();
}

#[test]
fn discarding_play_never_commits_a_voice_or_journal_line() {
    let mut w = World::new(60, 0);
    w.sounds([("chime", Synth::sine(880.0))]);
    let before = w.journal();
    {
        let _pending = w.play("chime").gain(0.5);
    }
    assert_eq!(w.journal().len(), before.len());
    assert!(w.resource::<Voices>().voices.is_empty());
    let id = w.play("chime").start();
    assert_eq!(w.resource::<Voices>().voices.len(), 1);
    assert_eq!(w.resource::<Voices>().voices[0].id, id);
}

#[test]
#[should_panic(expected = "AudioSource `orphan` requires sounds")]
fn r14_audio_source_requires_sound_definitions() {
    let mut w = World::new(60, 0);
    w.spawn_named("orphan", AudioSource::new("wind"));
    step(&mut w);
}

#[test]
fn listener_refusals_keep_entity_order_and_do_not_repeat() {
    let mut w = World::new(60, 0);
    w.sounds([("wind", Synth::noise().looped())]);
    let first = w.spawn_named("first", AudioListener);
    w.spawn_named("second", AudioListener);
    w.spawn_named("third", AudioListener);
    let before = w.journal().len();
    step(&mut w);
    let lines: Vec<_> = w
        .journal()
        .iter()
        .skip(before)
        .map(|e| e.line.clone())
        .collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].ends_with("refusal: second AudioListener at second"));
    assert!(lines[1].ends_with("refusal: second AudioListener at third"));
    assert_eq!(w.query::<&AudioListener>().iter().next().unwrap().0, first);
    step(&mut w);
    assert_eq!(w.journal().len(), before + lines.len());
    w.despawn(first);
    let replacement = w.spawn_named("replacement", AudioListener);
    w.spawn_named("extra", AudioListener);
    step(&mut w);
    assert_eq!(w.query::<&AudioListener>().iter().count(), 1);
    assert_eq!(
        w.query::<&AudioListener>().iter().next().unwrap().0,
        replacement
    );
    assert!(w
        .journal()
        .last()
        .unwrap()
        .line
        .ends_with("AudioListener at extra"));
}

#[test]
fn source_changes_preserve_order_across_holes_and_recycled_entities() {
    let mut w = World::new(60, 0);
    w.sounds([
        ("wind", Synth::noise().looped()),
        ("tone", Synth::sine(440.)),
    ]);
    let first = w.spawn_named("first", AudioSource::new("wind"));
    let second = w.spawn_named("second", AudioSource::new("wind"));
    let third = w.spawn_named("third", AudioSource::new("wind"));
    step(&mut w);
    w.remove::<AudioSource>(first);
    w.despawn(second);
    let replacement = w.spawn_named("replacement", AudioSource::new("tone").gain(0.5));
    assert_eq!(replacement.index(), second.index());
    w.get_mut::<AudioSource>(third).unwrap().gain = f32::NAN;
    let before = w.journal().len();
    step(&mut w);
    let lines: Vec<_> = w
        .journal()
        .iter()
        .skip(before)
        .map(|e| e.line.clone())
        .collect();
    assert_eq!(
        lines,
        [
            "t=0 tick=0 loop wind off",
            "t=0 tick=0 loop wind off",
            "t=0 tick=0 loop tone on gain 0.50",
            "t=0 tick=0 refusal: invalid AudioSource gain at third",
            "t=0 tick=0 loop wind on gain 0.00",
        ]
    );
    w.insert(first, AudioSource::new("wind").gain(0.2));
    let before = w.journal().len();
    step(&mut w);
    assert_eq!(w.journal().len(), before + 1);
    assert!(w
        .journal()
        .last()
        .unwrap()
        .line
        .ends_with("loop wind on gain 0.20"));
    for entity in [first, replacement, third] {
        w.remove::<AudioSource>(entity);
    }
    let before = w.journal().len();
    step(&mut w);
    let lines: Vec<_> = w
        .journal()
        .iter()
        .skip(before)
        .map(|e| e.line.clone())
        .collect();
    assert_eq!(
        lines,
        [
            "t=0 tick=0 loop wind off",
            "t=0 tick=0 loop tone off",
            "t=0 tick=0 loop wind off"
        ]
    );
    let before = w.journal().len();
    step(&mut w);
    assert_eq!(w.journal().len(), before);
    w.insert(third, AudioSource::new("wind").gain(f32::NAN));
    step(&mut w);
    assert_eq!(
        w.journal()
            .iter()
            .filter(|e| e.line.contains("invalid AudioSource gain at third"))
            .count(),
        2
    );
    w.despawn(third);
    let recycled = w.spawn_named("third", AudioSource::new("wind").gain(f32::NAN));
    assert_eq!(recycled.index(), third.index());
    step(&mut w);
    assert_eq!(
        w.journal()
            .iter()
            .filter(|e| e.line.contains("invalid AudioSource gain at third"))
            .count(),
        3
    );
}

// Synth-only sound definitions, voices and world hashes retain their encoding.
#[test]
fn synth_definitions_and_voices_keep_their_encoding() {
    let mut w = World::new(60, 3);
    w.sounds([(
        "chime",
        Synth::sine(880.0)
            .decay(0.6)
            .seconds(0.8)
            .layer(Synth::sine(1320.0).gain(0.4)),
    )]);
    let e = w.spawn_named("lantern", crate::Transform::at(1.0, 0.0, 0.0));
    w.play("chime").at(e).pitch(1.03).gain(0.7).start();
    w.play("chime").ui().start();
    let definition = crate::hash::of(&w.resource::<Sounds>().0["chime"]);
    let voices = crate::hash::of(&*w.resource::<Voices>());
    // The save envelope is versioned independently of the synth payloads.
    let saved = w.save();
    assert!(saved.starts_with(b"EXGAME\0\x06"));
    let save = crate::hash::of(&saved);
    let mut v4 = saved;
    v4[7] = 4;
    let pins: BTreeMap<String, String> =
        crate::json::from_str(include_str!("../tests/pins.json")).unwrap();
    for (name, got) in [
        ("definition", definition),
        ("voices", voices),
        ("save", save),
        ("save-v4", crate::hash::of(&v4)),
        ("world", w.hash()),
    ] {
        let pin = &pins[&format!("synth-only-{name}")];
        assert_eq!(
            &format!("0x{got:016x}"),
            pin,
            "synth-only {name} encoding changed"
        );
    }
}
