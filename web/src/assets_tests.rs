use super::*;

#[test]
fn branch_join_keeps_shared_values_and_isolates_changes() {
    let slot = |n| AssetFlow::source(Source::Slot(n));
    let before = vec![slot(1), slot(2)];
    let mut merged = before.clone();
    let incoming = [before[0].clone(), slot(3), slot(4)];
    join_flow_vec(&mut merged, &incoming);
    assert!(Rc::ptr_eq(&merged[0], &before[0]));
    assert_eq!(before[1].sources.len(), 1);
    assert_eq!(merged[1].sources.len(), 2);
    assert_eq!(merged.len(), 3);
    assert!(merged[2].sources == incoming[2].sources);
}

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
    assert!(map_images(&plan).is_empty());
    let mut walker = AssetWalker::new(&plan, &seeds);
    assert!(walker.sources.stores.get().is_none());
    let images = walker.run();
    let writers = &plan.facts.publication_work.asset_writers;
    let reached = writers.get();
    let single = |(code, arm)| literals(&plan, code, arm);
    let mut paths = seeds.into_iter().flat_map(single);
    assert!(paths.all(|path| images.contains(&path)));
    assert_eq!(plan.facts.publication_work.asset_indexes.get(), 1);
    assert_eq!(
        writers.get(),
        reached,
        "each action body is read once across images"
    );
    (images, walker.visits)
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
        // Only the second badge can turn off its tint.
        let original = format!(r#"<image href="/{asset}" crossorigin="""#);
        assert_eq!(html.matches(&original).count(), 1);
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
    let write = |image: &str| {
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
            r#"image (on ? "symbol:add" : "/photo.png") alt="Badge""#.into(),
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
        r#"image name"#.into(),
        r#"image (ready ? "/photo.png" : "stamp")"#.into(),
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
            // The button names the image. A URL needs the empty alternative of a decoration.
            let covered = image == "image name" || image.starts_with("image (ready");
            assert_eq!(page.contains("alt:''"), covered, "{image}: {page}");
            if image.contains("chevron") {
                for way in ["backward", "forward"] {
                    let row = format!(r#""symbol:sf/chevron.{way}":["#);
                    assert!(page.contains(&row), "{page}");
                }
            }
        }
        options.fragment = None;
    }

    write("image \"stamp\"\n        image \"stamp\"");
    let release = crate::Build {
        out: dir.path().join("release"),
        development: false,
        ..options.clone()
    };
    let result = crate::build_unmeasured(&release);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let page = fs::read_to_string(release.out.join("index.html")).unwrap();
    let page = crate::component_factories::component_dom::extract_scripts(&page);
    assert_eq!(page.matches(r"\u003cimage href=").count(), 1);
    assert_eq!(page.matches("center/var(--exact-mask-size)").count(), 1);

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

const SQUARE: &[u8] = include_bytes!("../../layout/corpus/data/flow-square.ttf");

/// `source` with two fonts. The second has another byte in its name.
fn with_fonts(source: &str) -> (tempfile::TempDir, crate::Build) {
    let fonts = "font \"One\" = \"assets/One.ttf\"\nfont \"Two\" = \"assets/Two.ttf\"\n";
    let (temp, request) = crate::regressions_tests::fixture(&format!("{fonts}{source}"));
    let assets = request.app.join("assets");
    fs::create_dir(&assets).unwrap();
    let mut two = SQUARE.to_vec();
    two[1000] ^= 1;
    fs::write(assets.join("One.ttf"), SQUARE).unwrap();
    fs::write(assets.join("Two.ttf"), two).unwrap();
    (temp, request)
}

/// The argument of `Label` excludes its other text, which a build checks apart.
const EXCLUDED: &str = r#"component App:
  view:
    Label(large=true)
component Label:
  props:
    large: bool
  view:
    column:
      if large:
        text "Large" font-family="One"
      else:
        text "Small" font-family="Two"
"#;

#[test]
fn a_fragment_names_the_builds_that_take_a_font() {
    let (_temp, mut request) = with_fonts(EXCLUDED);
    request.fragment = Some("mount".into());
    let refused = crate::build(&request).findings;
    let remedy = "a standalone document or an --embed module for its fonts";
    assert!(
        refused.iter().any(|d| d.message.contains(remedy)),
        "{refused:?}"
    );
}

#[test]
fn only_a_published_site_gets_the_smallest_fonts() {
    let (_temp, mut request) = with_fonts(EXCLUDED);
    let (best, worst) = (brotlic::Quality::best(), brotlic::Quality::worst());
    for (development, check_only, quality) in [
        (false, false, best),
        (true, false, worst),
        (false, true, worst),
    ] {
        request.development = development;
        let mut census = crate::census::Census::default();
        census.check_only = check_only;
        let site = crate::prepare_recorded(&request, &mut census).unwrap();
        for name in ["assets/One.", "assets/Two."] {
            let font = fs::read(request.app.join(format!("{name}ttf"))).unwrap();
            let mut files = site.files.iter();
            let (path, file) = files.find(|(path, _)| path.starts_with(name)).unwrap();
            assert!(path.ends_with(".woff2"), "{path}");
            assert!(*file == crate::woff2::encode(&font, quality).unwrap());
        }
    }
}

#[test]
fn a_page_that_is_emitted_twice_encodes_each_font_once() {
    let mut source = String::from("routes nav:\n  home \"/\"\n");
    for page in 0..8 {
        source += &format!("    page{page} \"/{page}\"\n");
    }
    source += r#"component App:
  state count = 0
  action add:
    count = count + 1
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=top(nav).id.toString() navigate=follow:
      text `${count}` font-family="One"
      button "Add" press=add font-family="Two"
"#;
    let (_temp, mut request) = with_fonts(&source);
    request.development = false;
    let manifest =
        r#"{"app":{"id":"dev.exact.test","name":"Test"},"web_routes":{"client_shell":true}}"#;
    fs::write(request.app.join("app.json"), manifest).unwrap();
    let mut census = crate::census::Census::default();
    crate::prepare_recorded(&request, &mut census).unwrap();
    // This is the work of the second time. The first time also hashed the encoded fonts.
    assert_eq!(census.asset_work, (2, 2 * SQUARE.len()));
}

#[test]
fn an_image_that_becomes_an_icon_is_checked_as_one() {
    let picture = r#"    column:
      image "assets/picture.png" alt="Picture" width=16 height=16
      Label(large=true)"#;
    let (temp, mut request) = with_fonts(&EXCLUDED.replace("    Label(large=true)", picture));
    // The start of a PNG gives its size, so a page can show it. Its pixels are missing.
    let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x10\0\0\0\x10\x08\x06\0\0\0\x1f\xf3\xffa";
    fs::write(request.app.join("assets/picture.png"), png).unwrap();
    let mut session = crate::DevSession::default();
    request.out = temp.path().join("first");
    let first = crate::build_dev(&request, &mut session);
    assert_eq!(first.exit_code, 0, "{:?}", first.findings);
    let manifest =
        r#"{"app":{"id":"dev.exact.test","name":"Test"},"icons":[{"src":"assets/picture.png"}]}"#;
    fs::write(request.app.join("app.json"), manifest).unwrap();
    request.out = temp.path().join("second");
    let second = crate::build_dev(&request, &mut session);
    let refused = |d: &exact_diag::Diagnostic| d.message.contains("cannot be decoded");
    assert!(second.findings.iter().any(refused), "{:?}", second.findings);
}

#[test]
fn an_edit_leaves_the_fonts_that_it_did_not_change_unread() {
    let (temp, mut request) = with_fonts(EXCLUDED);
    let mut session = crate::DevSession::default();
    let mut build = |out: &str, request: &mut crate::Build| {
        request.out = temp.path().join(out);
        let result = crate::build_dev(request, &mut session);
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    };
    build("first", &mut request);
    // A build that read these files again would refuse them. Their time and size say no change.
    for name in ["assets/One.ttf", "assets/Two.ttf"] {
        let path = request.app.join(name);
        let time = fs::metadata(&path).unwrap().modified().unwrap();
        fs::write(&path, vec![0; SQUARE.len()]).unwrap();
        let file = fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(time).unwrap();
    }
    let entry = request.app.join("app.contract");
    let source = fs::read_to_string(&entry).unwrap();
    fs::write(&entry, source.replace("Large", "Larger")).unwrap();
    build("second", &mut request);
}

/// The second build reads no font, and links the files of the first.
#[test]
fn an_edit_keeps_every_piece_of_a_font() {
    let (temp, mut request) = with_fonts(EXCLUDED);
    let inter = include_bytes!("../tests/fixtures/InterVariable.ttf");
    fs::write(request.app.join("assets/One.ttf"), inter).unwrap();
    let mut session = crate::DevSession::default();
    let mut build = |out: &str| {
        request.out = temp.path().join(out);
        let result = crate::build_dev(&request, &mut session);
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        let files = fs::read_dir(request.out.join("assets")).unwrap();
        let names = files.map(|file| file.unwrap().file_name().into_string().unwrap());
        let names: BTreeSet<_> = names.filter(|name| name.starts_with("One.")).collect();
        let page = fs::read_to_string(request.out.join("index.html")).unwrap();
        for name in &names {
            assert!(page.contains(&format!("url(\"/assets/{name}\")")), "{name}");
        }
        names
    };
    let first = build("first");
    let pieces = ["cyrillic", "greek", "other"];
    for piece in pieces {
        let start = format!("One.{piece}.");
        assert!(first.iter().any(|name| name.starts_with(&start)), "{piece}");
    }
    assert_eq!(first.len(), pieces.len() + 1);
    let entry = temp.path().join("app/app.contract");
    let source = fs::read_to_string(&entry).unwrap();
    fs::write(&entry, source.replace("Large", "Larger")).unwrap();
    assert_eq!(build("second"), first);
}

#[test]
fn an_icon_role_draws_from_a_literal_and_a_record() {
    let (_temp, request) = crate::regressions_tests::fixture(
        r#"type Entry = { label: string, icon: string }
component App:
  state entries: Entry[] = [Entry(label="Gestures", icon="symbol:icon.gestures")]
  view:
    column:
      image "symbol:icon.gestures" aria-label="Direct"
      for entry in entries key=entry.label:
        image entry.icon aria-label=entry.label
"#,
    );
    fs::write(
        request.app.join("app.forma"),
        r#"forma editor
icons
  icon.gestures = icon(sf "hand.tap", role "pencil")
"#,
    )
    .unwrap();
    let result = crate::build(&request);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let page = fs::read_to_string(request.out.join("index.html")).unwrap();
    let pencil = exact_kernel_style::symbol_path("pencil").unwrap();
    let path = format!(r#"<path d="{}""#, pencil.d);
    assert_eq!(page.matches(&path).count(), 2, "{page}");
    for label in ["Direct", "Gestures"] {
        assert!(page.contains(&format!(r#"aria-label="{label}""#)));
    }
}

/// Two rows can read their items with the same code. The list around each one gives the choices,
/// so an answer kept for one image must not reach another.
#[test]
fn images_keep_their_own_choices() {
    use crate::projection::props::artwork::{dynamic, template, templated};
    let compiled = contract::compile(
        r#"component App:
  view:
    column:
      for item in ["stamp", "seal"] key=item:
        image item alt="Badge"
      for item in ["/a.png", "/b.png"] key=item:
        image item alt="Photo"
"#,
    )
    .unwrap();
    let mut plan = Plan::new(&compiled);
    plan.facts.data_symbols = true;
    let badge = template("/assets/badge.svg", (8, 8));
    let names = ["stamp", "seal"].map(|name| (name.to_owned(), badge.clone()));
    plan.facts.templates = std::sync::Arc::new(names.into());
    let images: Vec<_> = plan
        .view_nodes()
        .filter(|(_, node)| node.node_type == exact_kernel_style::NodeType::Image as u8)
        .map(|(_, node)| node)
        .collect();
    let code = |node| {
        crate::plan::first_prop(&plan, node, PropId::ImageSource)
            .unwrap()
            .expr
    };
    assert_eq!(code(&images[0]), code(&images[1]));
    for _ in 0..2 {
        assert!(templated(&plan, &images[0]));
        assert!(!templated(&plan, &images[1]));
        assert!(dynamic(&plan, &images[1]));
    }
    assert_eq!(plan.facts.publication_work.live_image_proofs.get(), 1);
    assert_eq!(plan.facts.publication_work.argument_plans.get(), 1);
}

#[test]
fn image_sources_share_one_arithmetic_scan() {
    for (sum, guarded) in [("count + 1", true), ("count", false)] {
        let source = format!(
            r#"component App:
  state count = 0
  derive next = {sum}
  action advance:
    count = 3
  view:
    column:
      button "Next" press=advance
      image (next > 1 ? "/a.png" : "/b.png") alt="First"
      image (next > 2 ? "/c.png" : "/d.png") alt="Second"
      image (next > 3 ? "/e.png" : "/f.png") alt="Third"
"#
        );
        let compiled = contract::compile(&source).unwrap();
        let plan = Plan::new(&compiled);
        let mut route = Plan::for_projection(&plan, &compiled);
        (route.facts.publication_work).clone_from(&plan.facts.publication_work);
        for plan in [&plan, &route] {
            for (site, node) in plan.view_nodes() {
                if node.node_type == exact_kernel_style::NodeType::Image as u8 {
                    let code = crate::plan::first_prop(plan, &node, PropId::ImageSource).unwrap();
                    assert!(crate::projection::props::artwork::address(
                        plan, site, code.expr
                    ));
                }
            }
        }
        assert_eq!(plan.facts.publication_work.arithmetic_scans.get(), 1);
        assert_eq!(plan.facts.artwork_guarded.get(), Some(&guarded));
        assert_eq!(plan.facts.guarded.get(), None);
    }
}

#[test]
fn a_symbol_row_copies_the_authored_attributes_over_its_defaults() {
    crate::tests::run_js(&format!(
        r#"{}
const art=['0 0 24 24','<path/>'];
const attrs=a=>$symbolRow({{key:'n',attrs:Object.freeze({{src:art,...a}})}},false).attrs;
const expect=(a,want)=>{{const got=JSON.stringify(attrs(a));
  if(got!==JSON.stringify({{viewBox:art[0],width:'1em',height:'1em',role:'img',...want,'data-symbol':art[1]}}))throw Error(got);}};
expect({{alt:'Sun',width:'20',style:'a:b'}},{{width:'20',style:'a:b','aria-label':'Sun','aria-hidden':false}});
expect({{alt:''}},{{'aria-label':'','aria-hidden':true}});
expect({{alt:'',role:'button'}},{{role:'button','aria-label':''}});
expect({{alt:'','aria-hidden':false}},{{'aria-hidden':false,'aria-label':''}});"#,
        include_str!("symbol.js")
    ));
}

#[test]
fn shared_action_calls_supply_images_without_component_frames() {
    let source = format!(
        r#"component App:
  state selected = "assets/start"
  action pick(path: string):
{}    selected = path
  action tap:
    pick("assets/chosen")
  view:
    column:
      image selected alt="Choice" width=32 height=32
      button "Pick" press=tap
"#,
        (0..14)
            .map(|n| format!("    let n{n} = {n}\n"))
            .collect::<String>()
    );
    let (mut found, _) = walk_images(&source);
    found.sort();
    assert_eq!(found, ["assets/chosen", "assets/start"]);
}

#[test]
fn finite_font_choices_publish_the_inline_stacks_and_each_declared_file() {
    let publish = |value: &str| {
        let source = format!(
            r#"font "Unused" = "assets/Unused.ttf"
enum Lang = Ar | En
enum Face = *"One, serif" | "Two, sans-serif"
fn face(tag: string) -> Face = tag == "ar" ? "One, serif" : "Two, sans-serif"
fn pick(lang: Lang) -> string = match lang {{ case Ar => "One, serif", case En => "Two, sans-serif" }}
component App:
  state lang = Lang.En
  state tag = "en"
  state chosen: option<string> = none
  action change:
    lang = Lang.Ar
    tag = "ar"
    chosen = some("ar")
  view:
    column:
      {value}
      button "AR" press=change
component Label(family: Face):
  view:
    text "Hello" font-family=family
"#
        );
        let (_temp, mut request) = with_fonts(&source);
        fs::write(request.app.join("assets/Unused.ttf"), SQUARE).unwrap();
        request.development = false;
        crate::prepare_recorded(&request, &mut crate::census::Census::default())
            .unwrap_or_else(|error| panic!("{value}: {error:?}"))
            .files
    };
    let text = |expr: &str| publish(&format!(r#"text "Hello" font-family=({expr})"#));
    let inline = r#"tag == "ar" ? "One, serif" : "Two, sans-serif""#;
    let simple = text(inline);
    let matches = |files: &_, expected: &_, form: &str| {
        assert!(files == expected, "different files for {form}");
    };
    matches(&publish("Label(family=face(tag))"), &simple, "enum prop");
    matches(
        &text(r#"tag == "fr" ? "Two, sans-serif" : face(tag)"#),
        &text(&format!(r#"tag == "fr" ? "Two, sans-serif" : ({inline})"#)),
        "outer choice",
    );
    let option = r#"match chosen { case some(tag) => face(tag), case none => "Two, sans-serif" }"#;
    matches(
        &text(option),
        &text(&option.replace("face(tag)", inline)),
        "option",
    );
    let tagged = text(r#"lang == Lang.Ar ? "One, serif" : "Two, sans-serif""#);
    matches(
        &text(r#"match lang { case Ar => "One, serif", case En => "Two, sans-serif" }"#),
        &tagged,
        "enum",
    );
    matches(&text("pick(lang)"), &tagged, "enum helper");
    let fonts = simple
        .keys()
        .filter(|path| path.ends_with(".woff2"))
        .collect::<Vec<_>>();
    assert_eq!(fonts.len(), 3, "{fonts:?}");
    for family in ["One", "Two", "Unused"] {
        assert!(fonts
            .iter()
            .any(|p| p.starts_with(&format!("assets/{family}."))));
    }
}
