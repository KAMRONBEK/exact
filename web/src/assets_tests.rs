use super::*;

#[test]
fn conditional_photos_visit_each_instruction_once() {
    let compiled = contract::compile(
        r#"component App:
  state dark = false
  state v = 1
  derive photos = [
    dark ? "assets/a" : "assets/b",
    `assets/c${`${(dark ? "?v=" : "assets/b?v=")}${v}`}`,
    `assets/d${`${(dark ? "assets/a?v=" : "?v=")}${v}`}`
  ]
  view:
    column:
      for photo in photos key=photo:
        image photo alt=photo width=40 height=40
"#,
    )
    .unwrap();
    let plan = Plan::new(&compiled);
    let flow = analyze_flow(&plan, plan.derives[0].body).unwrap();
    assert_eq!(
        flow.returned.strings,
        ["assets/a", "assets/b", "assets/c", "assets/d"]
            .map(String::from)
            .into()
    );
}

#[derive(Debug, Default, PartialEq)]
pub(super) struct Visits {
    pub(super) handlers: usize,
    pub(super) action_slots: usize,
    pub(super) uses: usize,
}

fn walk_images(source: &str) -> (Vec<String>, Visits) {
    let compiled = contract::compile_at_tier(source, contract::ComponentTier::Frames).unwrap();
    let plan = Plan::new(&compiled);
    let seeds: Vec<_> = plan
        .view_bindings()
        .filter(|b| b.kind == BindingKind::Prop && b.id == PropId::ImageSource as u16)
        .map(|b| (b.expr, None))
        .collect();
    let mut walker = AssetWalker::new(&plan, &seeds);
    (walker.run(), walker.visits)
}

#[test]
fn action_params_visit_only_their_own_handlers() {
    const N: usize = 200;
    let mut source = String::from("component App:\n  state selected = \"assets/none.svg\"\n");
    for i in 0..N {
        source += &format!("  action pick{i}(next: string):\n    selected = next\n");
    }
    source += "  view:\n    column:\n      image selected alt=\"Selected\" width=32 height=32\n";
    for i in 0..N {
        source += &format!(
            "      button press=pick{i}(\"assets/p{i}.svg\"):\n        text \"Pick {i}\"\n"
        );
    }
    let (found, visits) = walk_images(&source);
    let mut expected: Vec<_> = (0..N).rev().map(|i| format!("assets/p{i}.svg")).collect();
    expected.push("assets/none.svg".into());
    assert_eq!(found, expected);
    assert_eq!(visits.handlers, N);
}

#[test]
fn repeated_calls_keep_asset_order_and_skip_unrelated_uses() {
    // A record field keeps Card compiled once. A bare image prop would inline each use.
    let (found, visits) = walk_images(
        r#"type Photo = { file: string }
component App:
  state selected = "assets/start"
  state caption = ""
  action pick(next: string):
    selected = next
  action label(next: string):
    caption = next
  view:
    column:
      image selected alt=caption width=32 height=32
      button "One" press=pick("assets/one")
      Card(photo=Photo(file="assets/a"), tap=pick("assets/first"))
      Label(tap=label("assets/unused"))
      button "Two" press=pick("assets/two")
      Card(photo=Photo(file="assets/b"), tap=pick("assets/second"))
      Label(tap=label("assets/other"))

component Card(photo: Photo, tap: action()):
  view:
    button press=tap:
      image photo.file alt="Card" width=32 height=32

component Label(tap: action()):
  view:
    button "Label" press=tap
"#,
    );
    assert_eq!(
        found,
        [
            "assets/b",
            "assets/a",
            "assets/second",
            "assets/first",
            "assets/two",
            "assets/one",
            "assets/start",
        ]
    );
    assert_eq!(
        visits,
        Visits {
            handlers: 2,
            action_slots: 2,
            uses: 2,
        }
    );
}

#[test]
fn a_slot_and_its_writers_keep_each_field_and_case_selection() {
    let (found, _) = walk_images(
        r#"type Photo = { caption: string, file: string }
component App:
  state selected = Photo(caption="assets/unused", file="assets/Initial")
  action pick(next: Photo):
    selected = next
  view:
    column:
      image selected.file alt="Original" width=32 height=32
      image selected.file.toLowerCase() alt="Lower" width=32 height=32
      button "Pick" press=pick(Photo(caption="assets/ignored", file="assets/Next"))
"#,
    );
    assert_eq!(
        found,
        [
            "assets/next",
            "assets/initial",
            "assets/Next",
            "assets/Initial"
        ]
    );
}

#[test]
fn action_prop_calls_supply_the_bound_images() {
    let (mut found, _) = walk_images(
        r#"component App:
  state selected = "assets/start"
  state label = ""
  action pick(path: string):
    selected = path
  action rename(path: string):
    label = path
  view:
    column:
      image selected alt=label width=32 height=32
      Card(path="assets/chosen", choose=pick)
      Card(path="assets/unused", choose=rename)
component Card(path: string, choose: action(string)):
  action tap:
    choose(path)
  view:
    button "Pick" press=tap
"#,
    );
    found.sort();
    assert_eq!(found, ["assets/chosen", "assets/start"]);
}

#[test]
fn template_images_publish_closed_masks_and_keep_the_original() {
    let source = r##"style Ink:
  -exact-tint-color="currentColor"
component App:
  state colored = false
  action flip:
    colored = !colored
  view:
    column:
      image "stamp" alt="Stamp" width=32 height=16 object-fit="contain" color="#008000" -exact-tint-color="currentColor"
      image (colored ? "seal" : "stamp") alt="Choice" width=32 height=16 object-fit="contain" color="#008000" style=[colored ? none : Ink]
      button "Change" press=flip
"##;
    let (dir, mut options) = crate::regressions_tests::fixture(source);
    let app = &options.app;
    let path = app.join("assets");
    fs::create_dir_all(&path).unwrap();
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="16"><circle cx="8" cy="8" r="7" fill="#ff0000"/></svg>"##;
    fs::write(path.join("badge.svg"), svg).unwrap();
    let manifest = r#"{"app":{"name":"Badges","id":"dev.exact.badges"},"web_image_templates":{"stamp":"assets/badge.svg","seal":"assets/badge.svg"}}"#;
    fs::write(app.join("app.json"), manifest).unwrap();
    let asset = hashed_path("assets/badge.svg", &format!("{:x}", Sha256::digest(svg)));
    for development in [false, true] {
        options.development = development;
        options.out = dir.path().join(format!("site-{development}"));
        let result = crate::build(&options);
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        let html = fs::read_to_string(options.out.join("index.html")).unwrap();
        assert_eq!(fs::read_to_string(options.out.join(&asset)).unwrap(), svg);
        assert!(html.contains(r#"aria-label="Stamp""#));
        assert!(html.contains(&format!(
            r#"mask="url(/{asset}) center/var(--exact-mask-size) no-repeat""#
        )));
        assert!(html.contains(&format!(r#"<image href="/{asset}""#)));
        assert!(!html.contains("<circle"));
    }
    options.out = dir.path().join("refused");
    for (from, to) in [
        ("assets/badge.svg", "assets/../badge.svg"),
        ("assets/badge.svg", "https://example.com/badge.svg"),
        ("assets/badge.svg", "assets/badge.gif"),
        ("stamp", "__proto__"),
    ] {
        fs::write(app.join("app.json"), manifest.replace(from, to)).unwrap();
        let refused = crate::build(&options);
        assert!(
            refused
                .findings
                .iter()
                .any(|d| d.id == "manifest-value" && d.message.contains("web_image_templates")),
            "{to}: {:?}",
            refused.findings
        );
        assert!(!options.out.exists());
    }
    fs::write(app.join("app.json"), manifest).unwrap();
    fs::write(path.join("badge.svg"), svg.replace("width=", "x=")).unwrap();
    let refused = crate::build(&options);
    assert!(
        refused.findings[0]
            .message
            .contains("needs a width and height in pixels"),
        "{:?}",
        refused.findings
    );
}

#[test]
fn a_template_reaches_modules_pointer_tints_and_leaves_posters_alone() {
    const BADGE: &str = r#"      image "assets/poster.svg" alt="Badge" width=8 height=8"#;
    let source = |test: &str| {
        format!(
            r##"type Device = {{pointer: string, width: number}}
component App:
  resource device = exactViewport() as shape Device
  view:
    column:
{BADGE} -exact-tint-color=({test} ? "#ff0000" : "#0000ff")
      video src="https://example.com/film.mp4" poster="assets/poster.svg" aria-label="Film"
"##
        )
    };
    let (dir, mut options) = crate::regressions_tests::fixture(&source("device.width >= 600"));
    fs::create_dir_all(options.app.join("assets")).unwrap();
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"/>"#;
    let hashed = |name: &str, bytes: &str| {
        let path = format!("assets/{name}.svg");
        fs::write(options.app.join(&path), bytes).unwrap();
        hashed_path(&path, &format!("{:x}", Sha256::digest(bytes)))
    };
    let poster = hashed("poster", &svg.replace('8', "9"));
    let badge = hashed("badge", svg);
    fs::write(
        options.app.join("app.json"),
        r#"{"app":{"name":"Badges","id":"dev.exact.badges"},"web_image_templates":{"assets/poster.svg":"assets/badge.svg"}}"#,
    )
    .unwrap();
    let published = |out: &Path, page: &str| {
        let page = fs::read_to_string(out.join(page)).unwrap();
        assert!(page.contains(&badge) && out.join(&badge).is_file());
        assert!(page.contains("--exact-template:"), "{page}");
        page
    };
    options.development = false;
    for test in ["device.width >= 600", "device.pointer == \"coarse\""] {
        fs::write(options.app.join("app.contract"), source(test)).unwrap();
        options.out = dir.path().join(format!("tint-{}", test.len()));
        let result = crate::build(&options);
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        let page = published(&options.out, "index.html");
        assert!(page.contains(&poster) && options.out.join(&poster).is_file());
    }

    let image =
        format!("component App:\n  view:\n    column:\n{BADGE} -exact-tint-color=\"red\"\n");
    fs::write(options.app.join("app.contract"), image).unwrap();
    options.out = dir.path().join("module");
    let result = crate::build_embed(&options, &Default::default());
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    published(&options.out, "index.js");
    options.out = dir.path().join("fragment");
    options.fragment = Some("App".into());
    let result = crate::build(&options);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    published(&options.out, "index.html");

    // A path with a query is no template name.
    let source = r#"component App:
  state path = "assets/poster.svg"
  action change:
    path = "assets/badge.svg"
  view:
    column:
      image (path + "?v=1") alt="Poster"
      button "Change" press=change
"#;
    fs::write(options.app.join("app.contract"), source).unwrap();
    options.out = dir.path().join("query");
    options.fragment = None;
    let result = crate::build(&options);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let page = fs::read_to_string(options.out.join("index.html")).unwrap();
    assert!(page.contains(&format!("{poster}?v=1")), "{page}");
    assert!(options.out.join(&poster).is_file());
    fs::remove_file(options.app.join("assets/poster.svg")).unwrap();
    options.out = dir.path().join("missing");
    let refused = crate::build(&options);
    assert!(
        refused
            .findings
            .iter()
            .any(|d| d.message.contains("assets/poster.svg")),
        "{:?}",
        refused.findings
    );
    assert!(!options.out.exists());
}

#[test]
fn seeded_template_names_keep_the_image_checks() {
    let (dir, mut options) =
        crate::regressions_tests::fixture("component App:\n  view: text \"\"\n");
    let app = options.app.clone();
    fs::create_dir_all(app.join("assets")).unwrap();
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"/>"#;
    fs::write(app.join("assets/badge.svg"), svg).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"name":"Badges","id":"dev.exact.badges"},"web_image_templates":{"stamp":"assets/badge.svg","assets/seal":"assets/badge.svg","assets/badge":"assets/badge.svg","assets/plain":"assets/badge.svg"}}"#,
    )
    .unwrap();
    let mut write = |image: &str| {
        let source = format!(
            r#"component App:
  state on = false
  state ready = false
  state name = "stamp"
  state listed = "stamp"
  state photo = "/photo.png"
  action arrive:
    ready = true
  action flip:
    on = !on
    listed = "assets/seal"
    photo = "/other.png"
  action edit(value: string):
    name = value
  task arrival mount:
    after(1000, arrive)
  view:
    column:
      input value=name input=edit aria-label="Name"
      button aria-label="Change" press=flip:
        {image}
component Badge(source: string):
  view:
    image source alt="Badge" -exact-tint-color="currentColor"
"#
        );
        fs::write(app.join("app.contract"), source).unwrap();
    };
    const TINT: &str = r#"-exact-tint-color="currentColor""#;
    for (image, why) in [
        (
            r#"image (on ? "symbol:add" : "symbol:sf/missing-glyph")"#.into(),
            "no licensed portable web glyph",
        ),
        (
            r#"image (on ? "stamp" : "symbol:sf/missing-glyph") alt="Badge""#.into(),
            "no licensed portable web glyph",
        ),
        (
            r#"image (on ? "stamp" : "symbol:sf/missing-glyph")"#.into(),
            "no text alternative",
        ),
        (
            r#"image (on ? "symbol:add" : "/photo.png") alt="Badge""#.into(),
            "separate image nodes",
        ),
        (
            r#"image (on ? "symbol:add" : photo) alt="Badge""#.into(),
            "separate image nodes",
        ),
        (
            format!(r#"image (on ? "stamp" : "/photo.png") alt="Badge" {TINT}"#),
            "template image mask",
        ),
        (
            format!(r#"image (on ? "stamp" : photo) alt="Badge" {TINT}"#),
            "template image mask",
        ),
        (
            format!(r#"image ("assets/" + (on ? "photo.png" : "seal")) alt="Badge" {TINT}"#),
            "template image mask",
        ),
        (
            format!(r#"image name alt="Badge" {TINT}"#),
            "template image mask",
        ),
        (r#"image name"#.into(), "no text alternative"),
        (
            r#"image (ready ? "/photo.png" : "stamp")"#.into(),
            "no text alternative",
        ),
        (
            "Badge(source=\"stamp\")\n        Badge(source=(on ? \"stamp\" : \"/photo.png\"))"
                .into(),
            "template image mask",
        ),
    ] {
        write(&image);
        let refused = crate::build(&options);
        assert!(
            refused.findings.iter().any(|d| d.message.contains(why)),
            "{image}: {:?}",
            refused.findings
        );
        assert!(!options.out.exists());
    }
    let mut built = 0;
    for image in [
        r#"image (on ? "stamp" : "assets/seal")"#.to_owned(),
        format!(r#"image ("assets/" + (on ? "badge" : "seal")) alt="Badge" {TINT}"#),
        r#"image name alt="Badge""#.into(),
        r#"image listed"#.into(),
        format!(r#"image listed alt="Badge" {TINT}"#),
        format!(r#"image (on ? "stamp" : listed) alt="Badge" {TINT}"#),
        "Badge(source=listed)\n        Badge(source=(on ? \"stamp\" : \"assets/seal\"))".into(),
        r#"image (on ? "stamp" : "symbol:sf/chevron." + (ready ? "backward" : "forward"))"#.into(),
        r#"image "assets/plain" alt="Badge""#.into(),
        r#"image (on ? "assets/plain" : "stamp") alt="Badge""#.into(),
        r#"image (on ? "stamp" : "/photo.png") alt="Badge""#.into(),
    ] {
        write(&image);
        for fragment in [None, Some("App".to_owned())] {
            options.fragment = fragment;
            options.out = dir.path().join(format!("site-{built}"));
            built += 1;
            let result = crate::build(&options);
            assert_eq!(result.exit_code, 0, "{image}: {:?}", result.findings);
            let page = fs::read_to_string(options.out.join("index.html")).unwrap();
            // The browser can ask for a template again when it comes back online.
            assert!(page.contains("retryMasks"), "{image}: {page}");
            if image.contains("chevron") {
                for way in ["backward", "forward"] {
                    let row = format!(r#""symbol:sf/chevron.{way}":["#);
                    assert!(page.contains(&row), "{page}");
                }
            }
        }
        options.fragment = None;
    }

    // An icon lets the page check a name from live data. A URL written in the choice is known now.
    fs::create_dir_all(app.join("assets/icons")).unwrap();
    let sun = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M2 2H22V22H2Z"/></svg>"#;
    fs::write(app.join("assets/icons/sun.svg"), sun).unwrap();
    fs::write(
        app.join("app.forma"),
        "forma badges\nicons\n  icon.sun = icon(sf \"sunrise.fill\", svg \"icons/sun.svg\")\n",
    )
    .unwrap();
    write(&format!(
        r#"image (on ? "/photo.png" : name) alt="Badge" {TINT}"#
    ));
    options.out = dir.path().join("icons");
    let refused = crate::build(&options);
    assert!(
        refused
            .findings
            .iter()
            .any(|d| d.message.contains("template image mask")),
        "{:?}",
        refused.findings
    );
}
