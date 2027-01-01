//! The CLI and the installed program agree on the movies inside app.exact.
#![cfg(feature = "video")]
use exact_windows_api::{admit, decode, encode, App, Art};

const MOVIE: &[u8] = include_bytes!("../../tests/player/lines.mp4");

fn page(leaf: &str) -> exact_plan::Plan {
    contract::compile(&format!(
        "component App:\n  state a = 1\n  action sample(t: number):\n    a = t\n  action failed(reason: string):\n    a = 0\n  action next:\n    a = 0\n  view:\n    column:\n      {leaf}\n"
    )).unwrap()
}

#[test]
fn seeded_a_local_video_travels_with_the_plan() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("assets/clip.mp4");
    std::fs::create_dir(file.parent().unwrap()).unwrap();
    let plan = page(
        r#"video "assets/clip.mp4" startTime=a endTime=2 muted=true autoplay=true loop=false ended=next"#,
    );
    let app = App::default();
    let runner = admit(&plan, &app).unwrap();
    assert_eq!(runner.name(), "video");
    assert!(Art::collect(root.path(), &plan).is_err());
    assert!(encode(&app, &plan, &Art::default()).is_err());
    std::fs::write(&file, MOVIE).unwrap();
    let art = Art::collect(root.path(), &plan).unwrap();
    let package = encode(&app, &plan, &art).unwrap();
    std::fs::remove_file(file).unwrap();
    let (_, _, copy) = decode(&package, runner).unwrap();
    assert_eq!(art, copy);
    assert_eq!(copy.videos["assets/clip.mp4"], MOVIE);
}

#[test]
fn seeded_a_clip_needs_a_granted_address_or_the_packaged_mp4() {
    for leaf in [
        r#"video "https://example.com/film.mp4" startTime=0"#,
        r#"video "assets/../secret.mp4" endTime=3"#,
        r#"video "assets/sound.wav" startTime=2"#,
        r#"video " assets/clip.mp4" startTime=2"#,
        r#"video "assets/clip.mp4" controls=true"#,
        r#"video "assets/clip.mp4" poster="symbol:star""#,
        r#"video "assets/clip.mp4" -exact-video-start="best""#,
        r#"audio "assets/clip.mp4" endTime=3"#,
    ] {
        assert!(admit(&page(leaf), &App::default()).is_err(), "{leaf}");
    }
}

#[test]
fn each_branch_and_component_brings_its_own_movie() {
    let plan = contract::compile(
        r#"component App:
  state first = true
  action next:
    first = !first
  view:
    column:
      button "Next" press=next
      if first:
        video "assets/b.mp4"
      else:
        video (first ? "assets/a.mp4" : "assets/c.mp4")
      Clip(name="assets/b.mp4")
      Clip(name="assets/d.mp4")

component Clip(name: string):
  view:
    video name
"#,
    )
    .unwrap();
    let (app, root) = (App::default(), tempfile::tempdir().unwrap());
    let runner = admit(&plan, &app).unwrap();
    std::fs::create_dir(root.path().join("assets")).unwrap();
    let names = ["a", "b", "c", "d"].map(|name| format!("assets/{name}.mp4"));
    for name in &names {
        let bytes = [MOVIE, name.as_bytes()].concat();
        std::fs::write(root.path().join(name), bytes).unwrap();
    }
    let art = Art::collect(root.path(), &plan).unwrap();
    assert!(art.videos.keys().eq(&names));
    let package = encode(&app, &plan, &art).unwrap();
    assert_eq!(decode(&package, runner).unwrap().2, art);

    let mut short = art.clone();
    short.videos.remove(&names[3]);
    assert!(encode(&app, &plan, &short).is_err());

    // Together the files may hold 64 MiB. A sparse file has a length and no contents.
    let size = |name: &str, bytes: u64| {
        let file = std::fs::File::create(root.path().join(name)).unwrap();
        file.set_len(bytes).unwrap();
    };
    size(&names[0], 40 << 20);
    size(&names[1], 30 << 20);
    let errors = Art::collect(root.path(), &plan).unwrap_err();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].message.starts_with("`assets/b.mp4`"));
    assert!(errors[0].message.contains("64 MiB"), "{errors:?}");
}

#[test]
fn seeded_audio_after_video_names_the_audio() {
    let plan = page("video \"assets/a.mp4\"\n      audio \"assets/b.mp4\"");
    let errors = admit(&plan, &App::default()).unwrap_err();
    assert!(errors[0].message.contains("`audio`"), "{errors:?}");
}

#[test]
fn seeded_invalid_video_does_not_hide_an_unsupported_handler() {
    let plan = page("video \"assets/a.wav\" ended=next");
    let errors = admit(&plan, &App::default()).unwrap_err();
    assert!(
        errors.iter().any(|e| e.message.contains("MP4")),
        "{errors:?}"
    );
    assert!(
        errors.iter().any(|e| e.message.contains("`ended`")),
        "{errors:?}"
    );
}

#[test]
fn seeded_a_video_stays_out_of_what_the_player_cannot_follow() {
    let refused = |plan: &exact_plan::Plan, app: &App| {
        let errors = admit(plan, app).unwrap_err();
        errors.into_iter().map(|e| e.message).collect::<String>()
    };
    let turned = page("row rotate=5:\n        video \"assets/a.mp4\"");
    assert!(refused(&turned, &App::default()).contains("a `video`"));

    let clip = page("video \"assets/a.mp4\" poster=\"assets/a.png\" ended=next");
    let mut app = App::default();
    for uniform in [false, true] {
        app.uniform = uniform;
        assert_eq!(admit(&clip, &app).unwrap().name(), "video");
    }
}

#[test]
fn seeded_a_media_event_belongs_on_the_video() {
    let plan = page("video \"assets/a.mp4\" ended=next\n      button \"Go\" ended=next");
    let errors = admit(&plan, &App::default()).unwrap_err();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0]
            .message
            .contains("`ended` only from the app's `video`"),
        "{errors:?}"
    );
    assert_eq!(errors[0].sites.len(), 1);
}

#[test]
fn video_with_pictures_and_playback_handlers() {
    let app = App::default();
    let photo = r#"image "assets/a.png" alt="""#;
    assert_eq!(admit(&page(photo), &app).unwrap().name(), "standard");
    for extra in [
        "\n      image \"assets/a.png\" alt=\"\"",
        "\n      svg viewBox=\"0 0 16 16\":\n        path d=\"M2 2H14V10H2Z\"",
        " play=next",
        " playing=next",
        " pause=next",
        " seeked=next",
    ] {
        let plan = page(&format!("video \"assets/clip.mp4\"{extra}"));
        assert_eq!(admit(&plan, &app).unwrap().name(), "video", "{extra}");
    }
}

#[test]
fn a_feed_plays_only_from_its_servers() {
    let plan = contract::compile(r#"type Clip = { id: string, url: string, cover: string }

source feed() -> Clip[]:
  url "https://example.com/feed.json"

component App:
  resource clips = feed()
  view:
    list virtualized=true height=720 estimated-item-height=360:
      for clip in clips key=clip.id:
        video clip.url poster=clip.cover -exact-video-start="best" autoplay=true muted=true playsinline=true width=640 height=360 object-fit="cover"
"#).unwrap();
    let app = App::default();
    let runner = admit(&plan, &app).unwrap();
    let videos = exact_windows_api::Videos::read(&plan, &app)
        .unwrap()
        .unwrap();
    assert!(videos.permits("https://example.com/film.mp4"));
    assert!(videos.permits("https://example.com/live.m3u8?token=1"));
    for url in [
        "https://example.com:8443/film.mp4",
        "https://example.com@other.example.com/film.mp4",
        "https://example.com.other.example.com/film.mp4",
        "http://example.com/film.mp4",
        "file:///film.mp4",
        "assets/clip.mp4",
    ] {
        assert!(!videos.permits(url), "{url}");
    }
    assert_eq!(runner.name(), "video");
    let root = tempfile::tempdir().unwrap();
    let art = Art::collect(root.path(), &plan).unwrap();
    let package = encode(&app, &plan, &art).unwrap();
    assert!(decode(&package, runner).unwrap().2.videos.is_empty());
}

#[test]
fn a_literal_remote_movie_needs_no_bundled_bytes() {
    let plan = page(
        r#"video "https://example.com/film.mp4" autoplay=true durationchange=sample timeupdate=sample play=next pause=next error=failed"#,
    );
    let app = App {
        grants: vec!["net.fetch https://example.com".into()],
        ..App::default()
    };
    let runner = admit(&plan, &app).unwrap();
    let package = encode(&app, &plan, &Art::default()).unwrap();
    assert!(decode(&package, runner).unwrap().2.videos.is_empty());
}

#[test]
fn a_clip_starts_at_what_the_last_ones_measured() {
    use exact_linux_api::videos::rendition::{best, most, renditions, Rates, Room};
    use std::time::{Duration, Instant};
    let low =
        "#EXT-X-STREAM-INF:CODECS=\"avc1,mp4a\",BANDWIDTH=900000,RESOLUTION=640x360\nlow.m3u8\n";
    let high = "#EXT-X-STREAM-INF:RESOLUTION=1920x1080,AVERAGE-BANDWIDTH=5500000,BANDWIDTH=6000000\nhigh.m3u8\n";
    for entries in [[low, high], [high, low]] {
        let all = renditions(&format!("#EXTM3U\n{}", entries.concat()));
        let (rates, start) = (Rates::default(), Instant::now());
        let after = |seconds| start + Duration::from_secs(seconds);
        // `AdaptiveMediaSource` knows each rendition by its `BANDWIDTH`.
        let first = |size, fit, second| {
            best(&all, Room { size, fit }, rates.budget(after(second))).map(|r| r.peak)
        };
        let large = (1920, 1080);
        assert_eq!(first(large, 2, 0), Some(6_000_000));
        assert_eq!(first((1080, 1920), 2, 0), Some(900_000));
        assert_eq!(first((1080, 1920), 3, 0), Some(6_000_000));
        assert_eq!(first((0, 0), 2, 0), None);
        // A segment of 500 kB takes two seconds, and a later one half a second.
        rates.transfer(after(1), 500_000, Duration::from_secs(2));
        assert_eq!(first(large, 2, 2), Some(900_000));
        rates.transfer(after(3), 500_000, Duration::from_millis(500));
        assert_eq!(first(large, 2, 4), Some(6_000_000));
        rates.transfer(after(20), 500_000, Duration::from_secs(2));
        assert_eq!(first(large, 2, 34), Some(900_000));
        assert_eq!(first(large, 2, 51), Some(6_000_000));

        let limit = |size| most(&all, Room { size, fit: 2 }, |r| r.peak);
        assert_eq!(limit((640, 360)), Some(900_000));
        assert_eq!(limit((641, 361)), Some(6_000_000));
        assert_eq!(limit((0, 0)), None);
    }
}

#[test]
fn an_empty_source_leaves_the_other_choices_intact() {
    let app = App {
        grants: vec!["net.fetch https://example.com".into()],
        ..App::default()
    };
    for leaf in [
        r#"video (a == 1 ? "https://example.com/a.mp4" : "")"#,
        r#"video """#,
    ] {
        let plan = page(leaf);
        let runner = admit(&plan, &app).unwrap();
        let package = encode(&app, &plan, &Art::default()).unwrap();
        assert!(decode(&package, runner).unwrap().2.videos.is_empty());
    }
    let app = App::default();
    let local = page(r#"video (a == 1 ? "" : "assets/a.mp4")"#);
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("assets")).unwrap();
    std::fs::write(root.path().join("assets/a.mp4"), MOVIE).unwrap();
    let art = Art::collect(root.path(), &local).unwrap();
    assert_eq!(art.videos["assets/a.mp4"], MOVIE);
    let runner = admit(&local, &app).unwrap();
    let package = encode(&app, &local, &art).unwrap();
    assert_eq!(decode(&package, runner).unwrap().2, art);
    let denied = page(r#"video (a == 1 ? "" : "https://elsewhere.example.com/a.mp4")"#);
    assert!(admit(&denied, &app).is_err());
}

#[test]
fn only_reads_grant_their_server_to_videos() {
    let feed = contract::compile(
        r#"source feed() -> string:
  url "https://example.com/feed"
  method "POST"
  body json
  readonly

component App:
  resource clip = feed()
  view:
    video clip
"#,
    )
    .unwrap();
    assert_eq!(admit(&feed, &App::default()).unwrap().name(), "video");

    for method in ["PATCH", "POST"] {
        let plan = contract::compile(&format!(
            r#"source save(name: string) -> string:
  url "https://example.com/save"
  method "{method}"
  body json

component App:
  mutation saved as shape string
  action sendName:
    send saved = save("clip")
  view:
    column:
      button "Save" press=sendName
      video "https://example.com/a.mp4"
"#
        ))
        .unwrap();
        let app = App {
            grants: vec!["net.fetch https://example.com".into()],
            ..App::default()
        };
        assert_eq!(admit(&plan, &app).unwrap().name(), "video");
        assert!(admit(&plan, &App::default()).is_err(), "{method}");
    }
}

#[test]
fn cuts_need_a_bundled_movie_even_with_a_network_grant() {
    let app = App {
        grants: vec!["net.fetch https://example.com".into()],
        ..App::default()
    };
    let preview = |src: &str| {
        page(&format!(
            r#"video {src} -exact-video-cuts="1:5,7:10" autoplay=true timeupdate=sample ended=next"#
        ))
    };
    let local = preview(r#"(a == 1 ? "assets/a.mp4" : "assets/b.mp4")"#);
    assert_eq!(admit(&local, &app).unwrap().name(), "video");
    for src in [
        r#"(a == 1 ? "assets/a.mp4" : "https://example.com/a.mp4")"#,
        r#"`assets/${a}.mp4`"#,
    ] {
        let errors = admit(&preview(src), &app).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|e| e.message.contains("-exact-video-cuts") && e.message.contains("assets/")),
            "{errors:?}"
        );
    }
}
