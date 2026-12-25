use super::{check_simulator_probe, fs, repo_root};

/// The player and its view, without the scene that configures them.
fn player() -> String {
    let (view, _) = include_str!("../../../video/Audio.swift")
        .split_once("extension SessionView {")
        .unwrap();
    let player = include_str!("../../../video/AudioPlayer.swift");
    format!("enum SceneNativeEvent {{ case play, pause, ended, mediaerror, timeupdate, durationchange }}\n{player}\n{view}")
}

#[test]
fn foreground_audio_loops_pauses_and_releases_on_retirement() {
    let view = player();
    let files = include_str!("../../../image-pipeline/ExactAppFiles.swift");
    let probe = include_str!("../AudioPlayback.swift");
    let policy = exact_apple_tool::admit::Playback {
        audio_reports: true,
        audio_ticks: true,
        ..Default::default()
    }
    .swift();
    check_simulator_probe(
        &format!("{policy}{view}\n{files}\n{probe}"),
        "audio playback passed",
    );
}

#[test]
#[ignore = "links three release products with the iOS Simulator SDK"]
fn foreground_audio_symbols_are_absent_from_hello() {
    use exact_apple_tool::build::{build_app_core_from, Options};
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("app.contract");
    fs::write(
        &source,
        "component App\n  view\n    audio \"app:/assets/quiet.wav\" paused=true\n",
    )
    .unwrap();
    let restored = dir.path().join("restored.contract");
    fs::write(
        &restored,
        "component App:\n  state top = 0\n  action rolled(x: number, y: number):\n    top = y\n  view:\n    scroll height=200 scroll=rolled:\n      audio \"app:/assets/quiet.wav\" currentTime=15\n      text `${top}`\n",
    )
    .unwrap();
    let hello = repo_root().join("apps/hello/app.contract");
    for (app, entry, selected) in [
        ("audio-control", hello, false),
        ("audio-player", source, true),
        ("audio-restored", restored, true),
    ] {
        let options = Options {
            simulator: true,
            development: false,
            reference: false,
        };
        let product = build_app_core_from(options, app, &entry).unwrap();
        let symbols =
            fs::read_to_string(product.bundle.parent().unwrap().join("symbols.txt")).unwrap();
        for token in ["SceneAudioView", "OBJC_CLASS_$_AVPlayer", "ExactAppFiles"] {
            assert_eq!(symbols.contains(token), selected, "{app}: {token}");
        }
        let reports = app == "audio-restored";
        for token in ["reportAudio", "AudioPlayerC4seek"] {
            assert_eq!(symbols.contains(token), reports, "{app}: {token}");
        }
        assert!(!symbols.contains("SceneVideoView"));
    }
}

#[test]
fn only_audible_players_continue_and_a_system_pause_survives_foregrounding() {
    let policy = exact_apple_tool::admit::Playback {
        audio: true,
        audio_reports: true,
        audio_ticks: false,
        video_seek: false,
        video_reports: false,
        video_ticks: false,
        video_policy: true,
        background: true,
        exclusive: true,
        artwork: true,
    }
    .swift();
    let files = include_str!("../../../image-pipeline/ExactAppFiles.swift");
    let audio = player();
    let video = include_str!("../../../video/VideoView.swift")
        .split_once("extension SessionView {")
        .unwrap()
        .0;
    let controls = include_str!("../../../video/PlaybackControls.swift");
    let clip = include_bytes!("../../../../host/macos/tests/mail/clip.mp4");
    let probe =
        include_str!("../BackgroundPlayback.swift").replace("CLIP_BYTES", &format!("{clip:?}"));
    let host = format!("{policy}{files}\n{audio}\n{video}\n{controls}")
        .replace(".setActive(true)", ".recordActivation()")
        .replace("MPNowPlayingInfoCenter.default()", "checkedCenter()")
        .replace(".removeTarget(self)", ".unregister(self)");
    check_simulator_probe(&format!("{host}\n{probe}"), "background playback passed");
}
