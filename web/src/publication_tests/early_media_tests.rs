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
        let time = ["timeupdate", "playing"].map(|event| types.contains(event));
        assert_eq!(
            html.contains("e._media={currentTime"),
            time.contains(&true),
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
    video_events(
        "playing=move durationchange=move",
        r#""durationchange", "playing""#,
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
    load(&beside(still, still), false);
    // The body that both calls share begins again in the arm, with another source.
    load(
        &format!("if heard > 0:\n        {still}\n      {still}"),
        true,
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

/// A split page's script is in modules, so the preview script can mount a frame first.
#[test]
fn only_a_preview_with_a_message_action_keeps_messages() {
    let publish = |attrs: &str, head: serde_json::Value, development| {
        let source = format!(
            r#"routes nav:
  home "/" render=build
  page "/page/:slug" render=build pages=["one", "two"]
  notfound render=build
component App:
  state heard = ""
  action loaded:
    heard = "load"
  action hear(value: string):
    heard = value
  view:
    column:
      iframe src="https://example.com/a" sandbox="allow-scripts allow-same-origin" title="A" {attrs}
      text heard
      button "Hear" press=loaded
"#
        );
        let (_dir, mut request) = crate::regressions_tests::fixture(&source);
        request.development = development;
        let manifest = serde_json::json!({
            "app": {"id": "test.previews", "name": "Previews"},
            "web_previews": {"origin": "https://example.com"},
            "host": {"web": {"head": head}},
        });
        std::fs::write(request.app.join("app.json"), manifest.to_string()).unwrap();
        let files = crate::prepare(&request).unwrap().files;
        let text = |name: &str| {
            let named = |(path, _): &(&String, &Vec<u8>)| path.starts_with(name);
            let files = files.iter().filter(named);
            files
                .map(|(_, bytes)| String::from_utf8_lossy(bytes))
                .collect::<String>()
        };
        (text("exact-preview."), text("index.html"), text("regions/"))
    };
    let none = || serde_json::json!([]);
    let (preview, page, regions) = publish("load=loaded", none(), false);
    assert!(!preview.contains("_hears") && !preview.contains("/*preview."));
    assert!(!page.contains("_hears") && !regions.contains("_hears"));
    let (preview, page, regions) = publish("load=loaded message=hear", none(), false);
    assert!(preview.contains("_hears") && !preview.contains("/*preview."));
    assert!(!preview.contains("console.warn"));
    assert!(!page.contains("_hears") && regions.contains("n._hears?.()"));
    let (preview, page, _) = publish("message=hear", none(), true);
    assert!(preview.contains("console.warn") && page.contains("n._hears?.()"));

    // Firefox refuses an import map that follows a module script.
    let map = serde_json::json!([
        {"meta": {"name": "first", "content": "1"}},
        {"script": {"type": "importmap", "text": {"imports": {"lib": "/lib.js"}}}},
    ]);
    for (head, site) in [(none(), false), (map, true)] {
        let (_, page, _) = publish("message=hear", head, false);
        let maps: Vec<_> = page.match_indices(r#"type="importmap""#).collect();
        assert_eq!(maps.len(), 1);
        assert!(maps[0].0 < page.find("data-preview-origins").unwrap());
        assert_eq!(page.contains(r#""lib":"/lib.js""#), site);
    }
}
