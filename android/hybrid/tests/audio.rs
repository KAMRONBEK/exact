//! What Android receives for the scene's `audio` elements (`EXAU`).

mod wire;

use exact_android::{FixedMeasure, Session};
use exact_engine_api::{SafeAreaInsets, Viewport};

fn boot(source: &str) -> Result<Session, String> {
    let viewport = Viewport {
        width: 390.0,
        height: 844.0,
        font: 16.0,
    };
    let plan = contract::compile(source).unwrap().encode();
    let insets = SafeAreaInsets::default();
    Session::boot(&plan, 1, viewport, insets, FixedMeasure).map_err(|error| error.to_string())
}

#[cfg(not(exact_audio))]
#[test]
fn a_library_without_the_player_refuses_audio() {
    let error = boot("component App\n  view\n    audio \"assets/song.mp3\"\n").err();
    let error = error.expect("a build without the player starts no app that needs it");
    assert!(error.contains("node.Audio"), "{error}");
}

#[cfg(all(exact_native, exact_audio))]
#[test]
fn the_player_takes_no_handler_and_no_position() {
    let app = |rest: &str| {
        boot(&format!(
            "component App\n  state at = 0\n  action moved(t: number)\n    at = t\n  action failed(message: string)\n    at = 1\n  view\n    audio \"assets/song.mp3\" {rest}\n"
        ))
        .map(|_| ())
    };
    assert_eq!(app("playbackRate=1.5"), Ok(()));
    for rest in ["timeupdate=moved", "error=failed", "currentTime=at"] {
        let error = app(rest).unwrap_err();
        assert!(error.contains("node.Audio"), "{rest}: {error}");
    }
}

#[cfg(all(exact_native, exact_audio))]
#[test]
fn the_list_follows_each_sound_and_its_page() {
    use exact_android::audio::AUDIO_COVERED;
    use wire::{Audio, Mirror};

    const PAUSED: u32 = 1;
    const LOOP: u32 = 1 << 1;
    const MUTED: u32 = 1 << 2;
    const BUNDLED: u32 = 1 << 4;
    const APP: &str = r##"
routes nav
  home "/" Home
    detail "/detail" Detail
    sheet "/sheet" modal Sheet
    full "/full" fullscreen Sheet
  notfound NotFound

component App
  view
    main width="100%" height="100%"
      outlet

component Home
  state stopped = true
  state quiet = 1
  state shown = true
  action play
    stopped = false
    quiet = 0.5
  action remove
    shown = false
  view
    column width="100%" height="100%"
      video "assets/clip.mp4" width=320 height=180
      if shown
        audio "assets/song.mp3" paused=stopped volume=quiet
      audio "https://example.com/wind.ogg" autoplay=true loop=true muted=true playbackRate=1.5
      button press=play testId="play"
        text "Play"
      button press=remove testId="remove"
        text "Remove"

component Detail
  view
    text "Detail"

component Sheet
  view
    text "Sheet"

component NotFound
  props
    url: string
  view
    text url
"##;
    let clip = "      video \"assets/clip.mp4\" width=320 height=180\n";
    assert!(APP.contains(clip));
    let app = if cfg!(exact_video) {
        APP.to_owned()
    } else {
        APP.replace(clip, "")
    };
    let mut session = boot(&app).unwrap();
    let mut mirror = Mirror::default();
    let mut next = |session: &mut Session| {
        let delta = session.take_and_acknowledge_delta().unwrap().to_vec();
        let applied = mirror.apply(&delta);
        #[cfg(exact_video)]
        if let Some(tail) = &applied.video {
            assert!(tail.upserts.iter().all(|row| row.src == "assets/clip.mp4"));
        }
        let button = |id: &str| {
            let node = mirror.by_test_id(id)?;
            Some((mirror.revision, node, mirror.nodes[&node].generation))
        };
        (applied.audio, button("play"), button("remove"))
    };

    let (first, play, _) = next(&mut session);
    let first = first.expect("a whole frame carries the list");
    let [song, wind] = &first[..] else {
        panic!("{first:?}")
    };
    assert_eq!(
        (song.flags, song.volume, song.rate),
        (PAUSED | BUNDLED, 1.0, 1.0)
    );
    assert_eq!(song.src, "assets/song.mp3");
    assert_eq!(
        (wind.flags, wind.volume, wind.rate),
        (LOOP | MUTED, 1.0, 1.5)
    );
    assert_eq!(wind.src, "https://example.com/wind.ogg");

    let (revision, node, generation) = play.unwrap();
    assert!(session.press(revision, node, generation, 10));
    let playing = Audio {
        flags: BUNDLED,
        volume: 0.5,
        ..song.clone()
    };
    assert_eq!(
        next(&mut session).0,
        Some(vec![playing.clone(), wind.clone()])
    );

    // A sheet leaves the page under it on screen.
    assert!(session.open_url_at("/sheet", 20));
    assert_eq!(next(&mut session).0, None, "nothing changed for the sounds");
    assert!(session.back(30));
    assert_eq!(next(&mut session).0, None, "nothing changed for the sounds");

    let covered = |row: &Audio| Audio {
        flags: row.flags | AUDIO_COVERED,
        ..row.clone()
    };
    let hidden = vec![covered(&playing), covered(wind)];
    let shown = vec![playing, wind.clone()];
    let mut remove = None;
    for page in ["/full", "/detail"] {
        assert!(session.open_url_at(page, 40));
        let list = next(&mut session).0;
        assert_eq!(list.as_ref(), Some(&hidden), "{page} hides both");
        assert!(session.back(50));
        let (list, _, button) = next(&mut session);
        assert_eq!(list.as_ref(), Some(&shown), "back from {page}");
        remove = button;
    }

    let (revision, node, generation) = remove.unwrap();
    assert!(session.press(revision, node, generation, 60));
    assert_eq!(next(&mut session).0, Some(vec![wind.clone()]));

    // A whole frame repeats the list although no sound changed.
    assert!(session.set_dark(true));
    assert_eq!(next(&mut session).0, Some(vec![wind.clone()]));
}

/// The system controls show the title, and the player opens only the source before it.
#[cfg(all(exact_native, exact_audio, exact_now_playing))]
#[test]
fn a_sound_sends_its_title_after_its_source() {
    let mut session = boot(
        r#"component App
  view
    audio "assets/song.mp3" autoplay=true
      metadata=MediaMetadata(title="Chapter one", artist="Reader", album="Stories", artwork="")
"#,
    )
    .unwrap();
    let frame = session.take_and_acknowledge_delta().unwrap();
    let list = wire::Mirror::default().apply(&frame).audio.unwrap();
    assert_eq!(
        list[0].src,
        "assets/song.mp3\0Chapter one\0Reader\0Stories\0"
    );
    assert_eq!(list[0].flags & exact_android::audio::AUDIO_COVERED, 0);
}

/// A frame that only moves nodes has a short form without the list.
#[cfg(all(exact_native, exact_audio))]
#[test]
fn a_move_never_hides_a_change_of_the_sound() {
    let mut session = boot(
        r#"component App
  state step = 0
  action go
    step = step + 1
  view
    column width="100%" height="100%"
      audio "assets/song.mp3" volume=(step / 10)
      view position="absolute" left=(step * 10) top=200 width=20 height=20
      button press=go testId="go"
        text "Go"
"#,
    )
    .unwrap();
    let mut mirror = wire::Mirror::default();
    mirror.apply(&session.take_and_acknowledge_delta().unwrap());
    let button = mirror.by_test_id("go").unwrap();
    let generation = mirror.nodes[&button].generation;
    for step in 1..=3 {
        assert!(session.press(mirror.revision, button, generation, step * 10));
        let list = mirror
            .apply(&session.take_and_acknowledge_delta().unwrap())
            .audio;
        let volume = list.expect("the list follows its sound")[0].volume;
        assert_eq!(volume, step as f32 / 10.0);
    }
}

#[cfg(all(exact_native, exact_audio))]
#[test]
fn a_sound_in_another_tab_is_covered() {
    use exact_android::audio::AUDIO_COVERED;

    let mut session = boot(
        r#"routes nav
  tab home "/"
  tab other "/other"
  tab compose "/compose" modal

component App
  view
    main width="100%" height="100%"
      for t in nav.tabs key=t.name
        column position="absolute" inset=0
          for e in t.stack key=e.id
            column navigationKey=`${e.id}` position="absolute" inset=0
              if e.name == "home"
                audio "assets/song.mp3" autoplay=true
              else
                text e.name
"#,
    )
    .unwrap();
    let mut mirror = wire::Mirror::default();
    let mut covered = |session: &mut Session| {
        let delta = session.take_and_acknowledge_delta().unwrap();
        let list = mirror
            .apply(&delta)
            .audio
            .expect("the tab changes the list");
        list[0].flags & AUDIO_COVERED != 0
    };
    assert!(!covered(&mut session), "the first tab");
    for (time, tab, hidden) in [
        (10, "/other", true),
        (20, "/", false),
        (30, "/compose", true),
        (40, "/", false),
    ] {
        assert!(session.open_url_at(tab, time));
        assert_eq!(covered(&mut session), hidden, "{tab}");
    }
}

#[cfg(all(exact_native, exact_audio))]
#[test]
fn an_inspector_leaves_the_sound_under_it_playing() {
    let mut session = boot(
        r#"routes nav
  home "/"
    detail "/detail"
      info "/detail/info"

component App
  action follow(url: string)
    nav = push(nav, url)
  view
    main navigationKey=`${top(nav).id}` navigationBack="back" navigate=follow width="100%" height="100%"
      for e in stack(nav) key=e.id
        if e.name == "home"
          column navigationKey=`${e.id}` navigationSplit="split" position="absolute" inset=0
            text "Library"
        if e.name == "detail"
          column navigationKey=`${e.id}` position="absolute" inset=0
            audio "assets/song.mp3" autoplay=true
        if e.name == "info"
          column navigationKey=`${e.id}` navigationPresentation="modal" navigationInspector=true position="absolute" inset=0
            text "Information"
"#,
    )
    .unwrap();
    let mut mirror = wire::Mirror::default();
    let mut list = |session: &mut Session| {
        let delta = session.take_and_acknowledge_delta().unwrap();
        mirror.apply(&delta).audio
    };
    list(&mut session);
    let wide = Viewport {
        width: 1024.0,
        height: 810.0,
        font: 16.0,
    };
    assert!(session.resize(wide, SafeAreaInsets::default(), 10));
    assert!(session.open_url_at("/detail", 20));
    assert_eq!(list(&mut session).expect("the sound mounts").len(), 1);
    assert!(session.open_url_at("/detail/info", 30));
    assert_eq!(list(&mut session), None, "nothing changed for the sound");
    let entries = session.snapshot().entries();
    let inspector = exact_scene::Presentation::Inspector as u32;
    assert!(
        entries.iter().any(|(e, _)| e.presentation == inspector),
        "{entries:?}"
    );
}

#[cfg(all(exact_native, exact_audio, exact_dialogs))]
#[test]
fn a_sound_in_a_dialog_plays_while_the_dialog_is_open() {
    use exact_android::audio::AUDIO_COVERED;

    let mut session = boot(
        r#"component App
  view
    column
      button commandfor="player" command="show-modal" testId="open"
        text "Open"
      dialog id="player"
        audio "assets/song.mp3" autoplay=true
        button commandfor="player" command="close" testId="close"
          text "Close"
"#,
    )
    .unwrap();
    let mut mirror = wire::Mirror::default();
    let first = mirror.apply(&session.take_and_acknowledge_delta().unwrap());
    let covered = |list: Option<Vec<wire::Audio>>| {
        list.expect("the list follows the dialog")[0].flags & AUDIO_COVERED != 0
    };
    assert!(covered(first.audio), "the dialog starts closed");
    for (time, id, hidden) in [
        (10, "open", false),
        (20, "close", true),
        (30, "open", false),
    ] {
        let button = mirror.any_by_test_id(id)[0];
        let generation = mirror.nodes[&button].generation;
        assert!(session.press(mirror.revision, button, generation, time));
        let delta = session.take_and_acknowledge_delta().unwrap();
        assert_eq!(
            covered(mirror.apply(&delta).audio),
            hidden,
            "after {id} at {time}"
        );
    }
}
