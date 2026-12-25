#[test]
fn a_document_records_early_media_events_and_an_embed_does_not() {
    let image = r#"image "https://example.com/a.svg" alt="" load=hear"#;
    let video = r#"video src="https://example.com/a.mp4""#;
    let choice = r#"(heard > 0 ? "https://example.com/b.svg" : "https://example.com/a.svg")"#;
    let moved = choice.replace("heard", "at");
    let row = |list: &str| {
        let card = |url| format!("Photo(card=Card(image={url}), loaded=hear)");
        format!(
            r#"if heard > 0:
        text "Loaded"
      for url in {list} key=url:
        {}
      {}"#,
            card("url"),
            card(r#""https://example.com/b.svg""#)
        )
    };
    let still = "Still(start=`https://example.com/${heard}.svg`, loaded=hear)";
    let plays = format!("{video} paused=true play=hear");
    let moves = format!("{video} currentTime=at timeupdate=move");
    let beside = |first: &str, second: &str| format!("{first}\n      {second}");
    let automatic = format!("{video} autoplay=true paused=true");
    let replaced = format!("video src={choice} paused=true");
    let check = |element: &str, types: &str, commands: bool, sources: bool| {
        let (_dir, request) = crate::regressions_tests::fixture(&format!(
            r#"type Card = {{ image: string }}
component App:
  state heard = 0
  state at = 0
  state same = "https://example.com/a.svg"
  action fail(message: string):
    heard = heard + 1
  action hear:
    heard = heard + 1
  action move(currentTime: number):
    at = currentTime
  view:
    column:
      {element}
      text `${{heard}} ${{at}} ${{same}}`
component Photo(card: Card, loaded: action()):
  view:
    column:
      image card.image alt="" load=loaded
component Still(start: string, loaded: action()):
  state source = start
  view:
    image source alt="" load=loaded
"#
        ));
        let site = crate::prepare(&request).unwrap();
        let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
        assert!(
            html.contains("r._media=[];") && html.contains("if(r._media&&!r._media.due)"),
            "{element}"
        );
        assert!(
            html.contains(&format!("for(const type of [{types}])")),
            "{element}"
        );
        assert_eq!(html.contains("_early"), commands, "{element}");
        assert_eq!(html.contains("_load"), commands || sources, "{element}");
        assert_eq!(
            html.contains("new MutationObserver(renew)"),
            sources,
            "{element}"
        );
        assert_eq!(html.contains("r._sources=null;"), sources, "{element}");
        let starts = ["autoplay=true", "heard == 0"].map(|start| element.contains(start));
        let starts = commands && starts.contains(&true) && !element.contains("paused=false");
        for part in ["userActivation", "stopImmediatePropagation"] {
            assert_eq!(html.contains(part), starts, "{element}: {part}");
        }
        let mut census = crate::census::Census::default();
        census.embed = Some(Default::default());
        let site = crate::prepare_recorded(&request, &mut census).unwrap();
        let js = std::str::from_utf8(&site.files["index.js"]).unwrap();
        for recorder in ["r._media", "e._media", "_early", "_load"] {
            assert!(!js.contains(recorder), "{element}: {recorder}");
        }
    };
    let playback = r#""pause", "play""#;
    let video_events = |attrs: &str, types, commands| {
        check(&format!("{video} {attrs}"), types, commands, false);
    };
    for attrs in [
        "paused=true",
        "autoplay=true paused=true",
        "autoplay=true paused=(heard > 0)",
        "autoplay=true paused=false",
        "autoplay=false paused=true",
        "autoplay=(heard == 0) paused=true",
        "autoplay=(heard > 0) paused=true",
    ] {
        video_events(&format!("{attrs} play=hear"), playback, true);
    }
    video_events("play=hear", r#""play""#, false);
    video_events(
        "paused=true canplay=hear",
        r#""canplay", "pause", "play""#,
        true,
    );
    video_events(
        "error=fail timeupdate=move durationchange=move",
        r#""durationchange", "error", "timeupdate""#,
        false,
    );
    let seeking = r#""seeking", "timeupdate""#;
    check(&moves, seeking, true, false);
    let other = format!("video src={moved} currentTime=at");
    check(&beside(&moves, &other), seeking, true, true);
    // An action can also control a player beside the element that reported the event.
    for (player, changes) in [(&automatic, false), (&replaced, true)] {
        check(&beside(&plays, player), playback, true, changes);
        let both = r#""load", "pause", "play""#;
        check(&beside(image, player), both, true, changes);
    }
    // A row keeps its source when its list does, also behind a component's prop.
    let load = |element: &str, changes| check(element, r#""load""#, false, changes);
    load(image, false);
    load(r#"image same alt="" load=hear"#, false);
    load(&format!(r#"image {choice} alt="" load=hear"#), true);
    load(&row(r#"["https://example.com/a.svg"]"#), false);
    load(&row(&format!("[{choice}]")), true);
    load(
        &format!("if heard > 0:\n        {still}\n      {still}"),
        false,
    );
    let later = format!("if heard > 0:\n        {moves}");
    load(&beside(image, &later), false);
    // Their modules send the `load` of a native view and of a frame, and the `error` of a canvas.
    let (_dir, request) = crate::regressions_tests::fixture(
        r#"type Hud = { count: number }
component App:
  resource hud = exactSurface("world") as shape Hud
  state heard = 0
  action hear:
    heard = heard + 1
  action fail(message: string):
    heard = heard + 1
  view:
    column:
      map-view load=hear
      iframe src="https://example.com/a" sandbox="" title="A" load=hear
      canvas surface=world() width=20 height=20 error=fail
      text `${heard} ${hud.count}`
"#,
    );
    let module = "export const abi = 1, roster = {'map-view': {}}, create = (tag, el) => ({el});";
    for (file, text) in [
        (
            "app.json",
            r#"{"name": "Map", "app": {"id": "test.map", "name": "Map"}, "modules": ["map-view"], "web_previews": {"origin": "https://example.com"}, "web_worlds": {"world": {"dir": "preview"}}}"#,
        ),
        ("modules/web/index.js", module),
        ("preview/bridge.json", r#"{"files": ["embed.mjs"]}"#),
        ("preview/embed.mjs", "export const mount = () => ({});"),
    ] {
        let path = request.app.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let site = crate::prepare(&request).unwrap();
    let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
    for sender in ["_modEvents", "gameOpen", "/exact-preview."] {
        assert!(html.contains(sender), "{sender}");
    }
    assert!(!html.contains("r._media"));
}
