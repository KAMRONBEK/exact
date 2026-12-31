use super::{run, Envelope};

const BROWSER: &[&str] = &[
    r#"poster="https://example.com/cover.jpg""#,
    r#"preload="metadata""#,
    r#"crossorigin="anonymous""#,
    r#"controlslist="nodownload""#,
    "disableremoteplayback=true",
    "disablepictureinpicture=off",
    "preservesPitch=false",
    "playbackVisibilityThreshold=0.5",
    "startTime=1",
    "endTime=2",
];

const PLAYER: &[&str] = &[
    "preferredPeakBitRate=2000",
    "preferredForwardBufferDuration=2",
    "automaticallyWaitsToMinimizeStalling=false",
    "requiresLinearPlayback=true",
    "showsTimecodes=off",
    "allowsVideoFrameAnalysis=false",
    "exitsFullScreenWhenPlaybackEnds=true",
    "canStartPictureInPictureAutomaticallyFromInline=true",
    "preventsDisplaySleepDuringVideoPlayback=false",
];

fn check(host: &str, options: &[&str]) -> Envelope {
    let mut source = String::from("component App:\n  state off = false\n  view:\n    column:\n");
    for option in options {
        // A part of the file has no controls.
        let controls = !option.contains("Time=") || option.contains("currentTime");
        source.push_str(&format!(
            "      video src=\"https://example.com/movie.mp4\" controls={controls} width=320 height=180 {option}\n"
        ));
    }
    run(
        &format!("exact check {host} --strict"),
        &[
            ("app.contract", source.as_bytes()),
            (
                "app.json",
                br#"{"app":{"id":"org.example.player","name":"Player"}}"#,
            ),
        ],
    )
    .0
}

fn refused(host: &str, options: &[&str]) {
    let out = check(host, options);
    assert_eq!(out.exit_code, 1, "{host}: {:?}", out.findings);
    assert_eq!(
        out.findings.len(),
        options.len(),
        "{host}: {:?}",
        out.findings
    );
    for (index, option) in options.iter().enumerate() {
        let name = option.split_once('=').unwrap().0;
        let finding = out
            .findings
            .iter()
            .find(|f| f.message.contains(name))
            .unwrap_or_else(|| panic!("{host}: {name}: {:?}", out.findings));
        assert_eq!(
            finding.range.as_ref().unwrap().line,
            index + 5,
            "{finding:?}"
        );
        assert!(
            finding.message.contains("Remove")
                || finding.fixes.iter().any(|fix| fix.title.contains("Remove")),
            "{finding:?}"
        );
    }
}

#[test]
fn native_video_checks_every_unsupported_binding() {
    let options = [BROWSER, PLAYER].concat();
    for host in ["ios", "macos", "android"] {
        let mut options = options.clone();
        options.retain(|option| {
            let part = option.starts_with("startTime") || option.starts_with("endTime");
            let poster = option.starts_with("poster");
            let home = host != "macos" && option.starts_with("canStartPicture");
            !home && !part && !poster && !option.starts_with("disablepicture")
        });
        refused(host, &options);
        let playback = "muted=true loop=true playsinline=true autoplay=true paused=off volume=0.5 playbackRate=1.25 currentTime=2";
        let out = check(host, &[playback]);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
    }
}

#[test]
fn a_video_can_float_by_itself_everywhere_but_on_macos() {
    let home = "canStartPictureInPictureAutomaticallyFromInline=true";
    for host in ["android", "web"] {
        let out = check(host, &[home]);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
    }
    for (host, reason) in [("ios", "backgroundModes"), ("macos", "no automatic entry")] {
        let out = check(host, &[home]);
        assert_eq!(out.exit_code, 1, "{:?}", out.findings);
        assert!(
            out.findings.iter().any(|f| f.message.contains(reason)),
            "{:?}",
            out.findings
        );
    }
    let source =
        format!("component App\n  view\n    video \"https://example.com/movie.mp4\" {home}\n");
    let manifest = br#"{"app":{"id":"org.example.player","name":"Player"},"host":{"ios":{"backgroundModes":["audio"]}}}"#;
    let run_ios = |json: &[u8]| {
        run(
            "exact check ios --strict",
            &[("app.contract", source.as_bytes()), ("app.json", json)],
        )
        .0
    };
    let ios = run_ios(manifest);
    assert_eq!(ios.exit_code, 0, "{:?}", ios.findings);
    let shared = run_ios(br#"{"app":{"id":"org.example.player","name":"Player"},"host":{"ios":{"backgroundModes":["audio"]}},"worlds":{"world":"exact-game-plant-life"}}"#);
    assert!(
        shared.findings.iter().any(|f| f.actual.as_deref()
            == Some("video.canStartPictureInPictureAutomaticallyFromInline")
            && f.message.contains("standalone")),
        "{:?}",
        shared.findings
    );
}

#[test]
fn a_video_can_keep_the_system_from_floating_it() {
    for host in ["ios", "macos", "android"] {
        for value in ["true", "false", "off"] {
            let out = check(host, &[&format!("disablepictureinpicture={value}")]);
            assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
        }
    }
}

#[test]
fn an_app_hears_the_speed_that_a_person_chose() {
    let run = |host: &str, player: &str, action: &str| {
        let source = format!(
            "component App:\n  state speed = 1\n  {action}\n  view:\n    column:\n      {player} playbackRate=speed ratechange=changed\n      text `${{speed}}`\n"
        );
        run(
            &format!("exact check {host} --strict"),
            &[("app.contract", source.as_bytes()), POSTER[1]],
        )
        .0
    };
    let video = r#"video "https://example.com/lesson.mp4" controls=true width=320 height=180"#;
    let audio = r#"audio "https://example.com/lesson.mp3""#;
    let takes = "action changed(rate: number):\n    speed = rate";
    let leaves = "action changed:\n    speed = 2";
    for action in [takes, leaves] {
        for (host, player) in [
            ("web", video),
            ("web", audio),
            ("ios", video),
            ("macos", video),
        ] {
            let out = run(host, player, action);
            assert_eq!(out.exit_code, 0, "{host} {player}: {:?}", out.findings);
        }
        for (host, player, repair) in [
            ("android", video, "has no speed menu"),
            ("ios", audio, "Put `ratechange` on a `video`"),
            ("macos", audio, "Put `ratechange` on a `video`"),
        ] {
            let out = run(host, player, action);
            assert_eq!(out.exit_code, 1, "{host} {player}");
            let mut found = out.findings.iter();
            assert!(
                found.any(|f| f.range.is_some() && f.message.contains(repair)),
                "{:?}",
                out.findings
            );
        }
    }
    let wrong = run(
        "ios",
        video,
        "action changed(a: number, b: number):\n    speed = a",
    );
    assert!(
        wrong.findings[0].message.ends_with("calls `changed` with the media's `playbackRate` (number) when the action takes it; declare `action changed` or `action changed(playbackRate: number)`"),
        "{:?}",
        wrong.findings
    );
}

#[test]
fn a_video_can_show_a_poster() {
    for host in ["ios", "macos", "android", "web"] {
        let out = check(host, &BROWSER[..1]);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
    }
}

#[test]
fn a_video_plays_a_part_of_its_file_on_apple_and_android() {
    for host in ["ios", "macos", "android"] {
        for options in [
            "startTime=1",
            "endTime=2.5",
            "startTime=1 endTime=2 loop=true",
        ] {
            let out = check(host, &[options]);
            assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
        }
    }
}

/// Checks an app for Linux whose view holds `player`.
fn linux(player: &str) -> Envelope {
    let app = format!(
        r#"component App:
  state second = 0
  state clips: Picked[] = []
  action loaded(files: Picked[]):
    clips = files
  action tick(t: number):
    second = t
  view:
    column:
      {player} width=320 height=180
"#
    );
    let manifest = br#"{"app":{"id":"org.example.player","name":"Player"}}"#;
    let files: super::Files = &[
        ("app.contract", app.as_bytes()),
        ("app.json", manifest),
        ("assets/clip.mp4", b"clip"),
    ];
    run("exact check linux --strict", files).0
}

#[test]
fn windows_plays_parts_of_a_packaged_video() {
    let page = br#"component App:
  state start = 0
  state stop = 2.5
  action next:
    start = 2.5
    stop = 4
  action jump:
    fastSeek("clip", 3)
  view:
    column:
      video "assets/numbers.mp4" id="clip" muted=true autoplay=true startTime=start endTime=stop ended=next width=128 height=32
      button "Jump" press=jump
"#;
    let files: &[(&str, &[u8])] = &[
        ("app.contract", page),
        (
            "assets/numbers.mp4",
            include_bytes!("../../../web/tests/fixtures/video-part/assets/numbers.mp4"),
        ),
    ];
    let out = run("exact check windows --strict", files).0;
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
}

#[test]
fn linux_video_refusals_name_what_to_change() {
    let refused = |out: Envelope, name: &str, line: usize| {
        let found = out.findings.iter().any(|f| {
            f.message.contains(name)
                && (f.message.contains("Remove") || f.message.contains("Give it"))
                && f.range.as_ref().is_some_and(|r| r.line == line)
        });
        assert!(found, "{name}: {:?}", out.findings);
    };
    let out = check("linux", &["startTime=1"]);
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
    let part = r#"video "assets/clip.mp4" startTime=1 endTime=2 loop=true timeupdate=tick"#;
    let out = linux(part);
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
    refused(
        linux(&format!("{part} controls=true").replace(" startTime=1 endTime=2", "")),
        "controls",
        10,
    );
    refused(linux(&format!("{part} ratechange=tick")), "ratechange", 10);
}

#[test]
fn a_linux_window_plays_the_addresses_of_a_feed() {
    let feed = |request: &str, video: &str| {
        let app = format!(
            r#"type Clip = {{ id: string, url: string, cover: string }}
{request}  state speed = 1
  action faster:
    speed = 2
  view:
    column:
      button "Faster" press=faster
      list virtualized=true height=400 estimated-item-height=180:
        for clip in clips key=clip.id:
          {video} playbackRate=speed width=320 height=180
"#
        );
        let files: super::Files = &[("app.contract", app.as_bytes()), POSTER[1]];
        run("exact check linux --strict", files).0
    };
    let named = "source feed() -> Clip[]:
  url \"https://example.com/feed.json\"
component App:
  resource clips = feed()
";
    let unnamed = "component App:
  state clips: Clip[] = []
";
    let video = "video clip.url poster=clip.cover";
    let out = feed(named, video);
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
    let out = feed(unnamed, "video clip.url");
    assert_eq!(out.exit_code, 1, "{:?}", out.findings);
    let mut found = out.findings.iter();
    assert!(
        found.any(|f| f.message.contains("Read the list that has the address")
            && f.range.as_ref().is_some_and(|r| r.line == 12)),
        "{:?}",
        out.findings
    );
}

#[test]
fn a_linux_window_plays_only_the_files_that_the_app_holds() {
    // The person chooses this file while the app runs.
    let picked = r#"input type="file" change=loaded aria-label="Import"
      for clip in clips key=clip.path:
        video clip.path"#;
    for (out, reason, line) in [
        (
            linux(r#"video "assets/none.mp4""#),
            "no file `assets/none.mp4`",
            10,
        ),
        (linux(picked), "app's own files", 12),
    ] {
        assert_eq!(out.exit_code, 1, "{:?}", out.findings);
        let found = out.findings.iter().find(|f| f.message.contains(reason));
        assert_eq!(found.unwrap().range.as_ref().unwrap().line, line);
    }
}

#[test]
fn a_linux_app_that_reads_the_clock_plays_a_video() {
    let clock = r#"time datetime=1700000300000 format="countdown""#;
    let out = linux(&format!("{clock}\n      video \"assets/clip.mp4\""));
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
}

const NOTES: &str = "type Note = { id: string }
collection notes: Note key id origin:
  order (id)
";
const ROWS: &str = "      list virtualized=true height=200 estimated-item-height=48:
        for note in notes:
          text note.id height=48
";

/// An app for Linux with a video that hears, repeats and moves.
fn player(head: &str, actions: &str, view: &str) -> String {
    format!(
        r#"{head}component App:
  state at = 0
{actions}  action seen:
    at = 0
  action told(second: number):
    at = second
  action again:
    fastSeek("clip", 1)
  view:
    column:
      video "assets/clip.mp4" id="clip" startTime=1 endTime=2 loop=true ended=seen timeupdate=told width=320 height=180
      button "Again" press=again
{view}"#
    )
}

#[test]
fn seeded_a_linux_app_plays_a_video_beside_its_data_and_modules() {
    let notes = player(NOTES, "", ROWS);
    let account = include_str!("../../../apps/notes/release/app.contract").replacen(
        "          button \"Add note\"",
        "          video \"assets/clip.mp4\" ended=add width=320 height=180\n          button \"Add note\"",
        1,
    );
    let meter = player(
        "use read from \"local/meter\"\n",
        "  mutation reading as shape string\n  action measure:\n    send reading = read(name=\"a\")\n",
        "      button \"Measure\" press=measure\n",
    );
    let app = r#"{"app":{"id":"org.example.player","name":"Player"}"#;
    for (name, source, manifest) in [
        ("collection", notes, format!("{app}}}")),
        (
            "account",
            account,
            include_str!("../../../apps/notes/release/app.json").into(),
        ),
        (
            "module",
            meter,
            format!(r#"{app},"packages":["local/meter"]}}"#),
        ),
    ] {
        let files: super::Files = &[
            ("app.contract", source.as_bytes()),
            ("app.json", manifest.as_bytes()),
            ("assets/clip.mp4", b"clip"),
            (
                "modules/meter/module.contract",
                b"module:\n  async read(name: string) -> string\n",
            ),
            ("modules/meter/linux/lib.rs", b"// boundary double"),
        ];
        let (out, _) = run("exact check linux --strict", files);
        assert_eq!(out.exit_code, 0, "{name}: {:?}", out.findings);
    }
}

const CLIP: &str = "video \"assets/clip.mp4\" id=\"clip\" width=320 height=180";

/// Puts a video on the line before `place` of an app in the repository.
fn beside(app: &str, place: &str) -> String {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/..");
    let source = std::fs::read_to_string(format!("{root}/{app}/app.contract")).unwrap();
    let line = source.lines().find(|line| line.contains(place)).unwrap();
    let indent = &line[..line.len() - line.trim_start().len()];
    source.replacen(line, &format!("{indent}{CLIP}\n{line}"), 1)
}

fn check_app(app: &str, source: &str) -> Envelope {
    let folder = format!("{}/../{app}", env!("CARGO_MANIFEST_DIR"));
    let read = |file: &str| std::fs::read(format!("{folder}/{file}")).unwrap_or_default();
    let (manifest, placement) = (read("app.json"), read("activities.contract"));
    let files: super::Files = &[
        ("app.contract", source.as_bytes()),
        ("app.json", &manifest),
        ("assets/clip.mp4", b"clip"),
        ("activities.contract", &placement),
    ];
    let files = &files[..files.len() - usize::from(placement.is_empty())];
    run("exact check linux", files).0
}

#[test]
fn seeded_a_linux_app_plays_a_video_beside_its_activities_or_regions() {
    let trip = "host/linux/trials/gtk/departure";
    let tracked = beside(trip, "text \"Mountain View\"").replacen(
        "      delay = 0\n",
        "      delay = 0\n      fastSeek(\"clip\", 0)\n",
        1,
    );
    assert!(tracked.contains("fastSeek"));
    for (app, source) in [
        (trip, tracked),
        ("apps/sdui-demo", beside("apps/sdui-demo", "header:")),
    ] {
        let out = check_app(app, &source);
        assert_eq!(out.exit_code, 0, "{app}: {:?}", out.findings);
    }
}

#[test]
fn a_linux_window_that_plays_no_video_names_what_is_left() {
    let game = "apps/chronobounce";
    let game = check_app(game, &beside(game, "row position=\"absolute\" bottom=12"));
    let (source, manifest, placement) = super::authored::drawing_sample();
    let drawing = source.replacen(
        "canvas surface=chart",
        &format!("{CLIP}\n      canvas surface=chart"),
        1,
    );
    assert_ne!(drawing, source);
    let own = "An app plays none with a drawing of its own Rust or a game.";
    let ordinary = format!("component App:\n  view:\n    column:\n      {CLIP}\n");
    let uniform = r#"{"app":{"id":"org.example.player","name":"Player"},"renderer":"uniform"}"#;
    let run = |source: &str, manifest: &str| {
        let mut files = super::authored::live_files(source.as_bytes(), manifest.as_bytes());
        let logic = files
            .iter_mut()
            .find(|(path, _)| *path == "logic/src/lib.rs");
        logic.unwrap().1 = b"exact_logic_abi::export!(sample_data::Queries,sample_data::Queries); exact_logic_abi::export_draw!(sample_data::Queries);";
        files.extend([
            ("activities.contract", placement),
            ("projector/src/lib.rs", b"".as_slice()),
            ("assets/clip.mp4", b"clip"),
        ]);
        run("exact check linux", &files).0
    };
    let drawn = run(&ordinary, uniform);
    assert_eq!(drawn.exit_code, 0, "{:?}", drawn.findings);
    for (out, reason) in [(game, own), (run(&drawing, &manifest), own)] {
        let mut messages = out.findings.iter().map(|f| &f.message);
        assert!(messages.any(|m| m.contains(reason)), "{:?}", out.findings);
    }
}

#[test]
fn web_video_checks_player_options_and_keeps_browser_attributes() {
    let mut player = PLAYER.to_vec();
    player.retain(|option| !option.starts_with("canStartPicture"));
    refused("web", &player);
    let out = check("web", BROWSER);
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
}

const POSTER: super::Files = &[
    (
        "app.contract",
        br#"component App:
  view:
    video src="https://example.com/movie.mp4" poster="https://example.com/cover.jpg" controls=true width=320 height=180
"#,
    ),
    ("app.json", br#"{"app":{"id":"org.example.player","name":"Player"}}"#),
];

#[test]
fn ios_video_stamp_separates_player_settings_from_host_support() {
    let source = std::str::from_utf8(POSTER[0].1).unwrap();
    for sdk in ["simulator", "device"] {
        let command = format!("exact build ios --sdk {sdk} --plan");
        for (option, repair) in [
            ("", None),
            ("disablepictureinpicture=true", None),
            ("disablepictureinpicture=false", None),
            (BROWSER[1], Some("Remove `preload`")),
        ] {
            let video = source.replace(BROWSER[0], option);
            let (plan, _) = run(&command, &[("app.contract", video.as_bytes()), POSTER[1]]);
            assert_eq!(plan.exit_code, 0, "{:?}", plan.findings);
            assert_eq!(
                plan.result["stampable"],
                sdk == "simulator" && repair.is_none()
            );
            let reasons = plan.result["native_reasons"].as_array().unwrap();
            let missing_player = reasons.iter().filter(|r| r["kind"] == "video_unsupported");
            assert_eq!(
                missing_player.count(),
                usize::from(sdk == "device"),
                "{reasons:?}"
            );
            assert!(!plan.text.contains("does not yet link"), "{}", plan.text);
            if let Some(repair) = repair {
                let setting = reasons
                    .iter()
                    .find(|r| r["kind"] == "video_setting_unsupported")
                    .unwrap_or_else(|| panic!("{reasons:?}"));
                let detail = setting["detail"].as_str().unwrap();
                assert!(detail.starts_with("app.contract:3:47: "), "{detail}");
                assert!(
                    detail.contains(repair) && plan.text.contains(detail),
                    "{detail}"
                );
            } else {
                assert!(!plan.text.contains("Remove"), "{}", plan.text);
            }
        }
    }
}

#[test]
fn a_shared_ios_player_names_its_poster_beside_background_audio() {
    let shared = r#"{"app":{"id":"org.example.player","name":"Player"},"worlds":{"world":"exact-game-plant-life"}HOST}"#;
    for host in ["", r#","host":{"ios":{"backgroundModes":["audio"]}}"#] {
        let app = shared.replace("HOST", host);
        let files = &[POSTER[0], ("app.json", app.as_bytes())];
        let (out, _) = run("exact check ios", files);
        let named = |key: &str| {
            let of = out
                .findings
                .iter()
                .filter(|f| f.actual.as_deref() == Some(key));
            of.count()
        };
        assert_eq!(named("video.poster"), 1, "{:?}", out.findings);
        let mode = usize::from(!host.is_empty());
        assert_eq!(
            named("host.ios.backgroundModes"),
            mode,
            "{:?}",
            out.findings
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn macos_video_build_keeps_the_binding_and_product_refusals() {
    let pruned = br#"component App:
  view:
    column:
      Episode(show=false)
component Episode:
  props:
    show: bool
  view:
    if show:
      video src="https://example.com/movie.mp4" preload="metadata"
    else:
      text "Episode"
"#;
    let initial = std::str::from_utf8(POSTER[0].1)
        .unwrap()
        .replace(BROWSER[0], BROWSER[1]);
    for source in [pruned.as_slice(), initial.as_bytes()] {
        let files = &[("app.contract", source), POSTER[1]];
        let (check, _) = run("exact check macos", files);
        let (build, _) = run("exact build macos --unsigned", files);
        assert_eq!(build.exit_code, 1, "{:?}", build.findings);
        let refused = super::finding(&build, "video.preload")
            .unwrap_or_else(|| panic!("{:?}", build.findings));
        let expected = super::finding(&check, "video.preload").unwrap();
        assert!(refused.range.is_some());
        assert_eq!(refused.range, expected.range);
        assert_eq!(refused.message, expected.message);
        for f in &build.findings {
            assert!(f.fixes.iter().any(|fix| matches!(&fix.action,
                exact_diag::Action::Command { argv } if argv == &["exact", "check", "macos", "--json"]
            )), "{f:?}");
        }
    }
}

#[test]
fn an_audio_preloads_everywhere_and_android_names_what_it_refuses() {
    let check = |host: &str, options: &str| {
        let source = format!(
            "component App:\n  state n = 0\n  action f:\n    n = 1\n  view:\n    column:\n      audio \"assets/a.mp3\" {options}\n"
        );
        let manifest = br#"{"app":{"id":"org.example.player","name":"Player"}}"#;
        let files: &[(&str, &[u8])] = &[
            ("app.contract", source.as_bytes()),
            ("app.json", manifest),
            ("assets/a.mp3", b"sound"),
        ];
        run(&format!("exact check {host}"), files).0
    };
    for preload in ["none", "metadata", "auto"] {
        for host in ["ios", "macos", "android"] {
            let out = check(host, &format!("paused=true preload={preload:?}"));
            assert_eq!(out.exit_code, 0, "{host} {preload}: {:?}", out.findings);
        }
    }
    let out = check("android", "preload=\"none\" currentTime=3 controls=true");
    assert_eq!(out.findings.len(), 1, "{:?}", out.findings);
    let finding = &out.findings[0];
    let repair = "Remove `controls` from the audio.";
    assert!(finding.message.contains(repair), "{}", finding.message);
    assert!(finding.range.is_some());
    let out = check("android", "volumechange=f");
    let mut repairs = out.findings.iter().filter_map(|f| f.expected.as_deref());
    let handlers = "On Android, omit the event handlers that this check refuses.";
    assert!(repairs.any(|repair| repair.ends_with(handlers)));
}

#[test]
fn standalone_apple_apps_admit_an_audio_range() {
    let source = r#"component App:
  view:
    audio "https://example.com/lesson.mp3" startTime=12.4 endTime=13.05 playbackRate=0.5
"#;
    for host in ["ios", "web", "android", "macos", "linux", "windows"] {
        let (out, _) = run(
            &format!("exact check {host} --strict"),
            &[
                ("app.contract", source.as_bytes()),
                (
                    "app.json",
                    br#"{"app":{"id":"org.example.player","name":"Player"}}"#,
                ),
            ],
        );
        if matches!(host, "ios" | "macos") {
            assert_eq!(out.exit_code, 0, "{:?}", out.findings);
        } else {
            assert_eq!(out.exit_code, 1, "{host}");
            for name in ["startTime", "endTime"] {
                assert!(
                    out.findings.iter().any(|f| f.message.contains(name)
                        && (f.message.contains("Remove")
                            || f.fixes.iter().any(|fix| fix.title.contains("Remove")))),
                    "{host}: {:?}",
                    out.findings
                );
            }
        }
    }
}

#[test]
fn best_start_is_a_native_video_preference() {
    for host in ["ios", "macos", "android", "web", "linux", "windows"] {
        let out = check(host, &[r#"-exact-video-start="best""#]);
        if matches!(host, "ios" | "macos" | "android") {
            assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
        } else {
            assert_eq!(out.exit_code, 1);
            assert!(
                out.findings
                    .iter()
                    .any(|f| f.message.contains("-exact-video-start")
                        && f.message.contains("Remove")),
                "{host}: {:?}",
                out.findings
            );
            let reason = "The browser chooses the rendition";
            let mut messages = out.findings.iter().map(|f| &f.message);
            assert_eq!(messages.any(|m| m.contains(reason)), host == "web");
        }
    }
}

#[test]
fn best_start_on_linux_needs_a_stream() {
    let run = |source: &str| {
        let source = format!(
            "component App:\n  view:\n    column:\n      video {source} -exact-video-start=\"best\" width=320 height=180\n"
        );
        run(
            "exact check linux --strict",
            &[("app.contract", source.as_bytes()), POSTER[1]],
        )
        .0
    };
    let out = run(r#""https://example.com/clip/master.m3u8""#);
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
    let out = run(r#""https://example.com/clip.mp4""#);
    assert_eq!(out.exit_code, 1);
    let repair = "Remove `-exact-video-start`";
    let mut messages = out.findings.iter().map(|f| &f.message);
    assert!(messages.any(|m| m.contains(repair)), "{:?}", out.findings);
}

#[test]
fn windows_accepts_a_granted_feed_and_checks_every_literal() {
    let check = |server: &str| {
        let page = format!(
            r#"component App:
  state url = "https://example.com/intro.mp4"
  view:
    column:
      video url poster="https://example.com/cover.jpg" autoplay=true width=320 height=180
      video "https://{server}/master.m3u8" -exact-video-start="best" playsinline=true muted=true width=640 height=360 object-fit="cover"
"#
        );
        run("exact check windows --strict", &[
            ("app.contract", page.as_bytes()),
            ("app.json", br#"{"app":{"id":"org.example.player","name":"Player"},"grants":["net.fetch https://example.com"]}"#)
        ]).0
    };
    let out = check("example.com");
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
    let out = check("example.org");
    assert_eq!(out.exit_code, 1);
    assert!(
        out.findings.iter().any(|f| f.message.contains("net.fetch")),
        "{:?}",
        out.findings
    );
}

#[test]
fn video_cuts_refuse_remote_files() {
    let mut missed = Vec::new();
    for host in ["ios", "macos", "android", "linux", "windows", "web"] {
        for prefix in ["", "src="] {
            let app = format!("component App:\n  view:\n    video {prefix}\"https://example.com/a.mp4\" -exact-video-cuts=\"1:5,7:10\"\n");
            let out = run(
                &format!("exact check {host} --strict"),
                &[("app.contract", app.as_bytes()), POSTER[1]],
            )
            .0;
            if out.exit_code != 1
                || !out.findings.iter().any(|f| {
                    f.message
                        .contains("local video file with `-exact-video-cuts`")
                })
            {
                missed.push((host, prefix, out.findings));
            }
        }
    }
    assert!(missed.is_empty(), "{missed:?}");
}

#[test]
fn shared_ios_names_video_cuts_beside_background_audio() {
    let app = br#"component App:
  view:
    video "assets/clip.mp4" -exact-video-cuts="1:5,7:10"
"#;
    let manifest = br#"{"app":{"id":"org.example.player","name":"Player"},"host":{"ios":{"backgroundModes":["audio"]}},"worlds":{"world":"exact-game-plant-life"}}"#;
    let out = run(
        "exact check ios",
        &[
            ("app.contract", app),
            ("app.json", manifest),
            (
                "assets/clip.mp4",
                include_bytes!("../../../web/tests/fixtures/video-part/assets/numbers.mp4"),
            ),
        ],
    )
    .0;
    for key in ["host.ios.backgroundModes", "video.-exact-video-cuts"] {
        assert!(
            out.findings
                .iter()
                .any(|f| f.actual.as_deref() == Some(key)),
            "{:?}",
            out.findings
        );
    }
}

#[test]
fn video_cuts_play_on_all_six_targets() {
    for host in ["ios", "macos", "android", "linux", "windows", "web"] {
        let out = run(
            &format!("exact check {host} --strict"),
            &[
                ("app.contract", b"component App:\n  view:\n    video \"assets/character.mp4\" -exact-video-cuts=\"0:0.5,1:1.5,3:4\" autoplay=true width=320 height=180\n"),
                ("app.json", br#"{"app":{"id":"org.example.player","name":"Player"}}"#),
                ("assets/character.mp4", include_bytes!("../../../web/tests/fixtures/video-part/assets/numbers.mp4")),
            ],
        ).0;
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
    }
}
