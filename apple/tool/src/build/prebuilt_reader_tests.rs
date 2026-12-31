//! A prebuilt host opens apps that its link never saw (LLP 1242 D4).
use super::core_product::Own;
use super::swift_hooks::SwiftHooks;
use super::*;
use exact_apple_stamp::classify::{self, ClassifyRequest, DevelopmentHost};
use exact_apple_stamp::{host_manifest::HostPackManifest, SdkTarget};
use std::collections::{BTreeMap, BTreeSet};

/// Swift that an app's own build links and the device template leaves out, for an app that the
/// template accepts. Each row says why the app does not need it there, or what it goes without.
const OWN_BUILD_ONLY: [(&str, &str); 20] = [
    (
        "apple/swift/BundledPlan.swift",
        "lends immutable bundle bytes to the decoder where the template owns a copy",
    ),
    ("apple/row-raster/", "draws rows ahead of a fast scroll"),
    (
        "apple/controls/SwitchHolder",
        "offers a switch the taps beside its row; the template's styled boxes offer them to any child",
    ),
    (
        "apple/worker/",
        "runs the engine of a simple app off the main thread",
    ),
    ("apple/panes/Inspector", "shows the inspector of a split"),
    (
        "apple/panes/SplitResize",
        "lets the user drag the divider where the template keeps the plan's column widths",
    ),
    ("apple/search/SearchResults", "places results in a split"),
    (
        "apple/selection/GlyphLayout",
        "draws Tier-2 text (LLP 1186.003 D4)",
    ),
    ("apple/selection/GlyphInks", "colours Tier-2 text"),
    ("apple/selection/MeasuredLines", "selects Tier-2 text"),
    ("apple/selection/MeasuredParagraph", "selects Tier-2 text"),
    ("apple/swift/GlyphTextView", "draws Tier-2 text"),
    (
        "apple/foreground/BlurredGlyphTextView",
        "blurs Tier-2 text; the template blurs a label",
    ),
    (
        "func hasButtonCaptions(",
        "speaks a button once; the template links the accessibility tree, which does the same",
    ),
    // A static build only (LLP 1245.000). The template resizes the page above the keyboard,
    // and these geometry readings are `none`.
    (
        "func keepsViewportHeight(",
        "keeps the page under the keyboard",
    ),
    ("func usesOwnerKeyboard(", "reports the keyboard to a route"),
    ("func followsKeyboardGuide(", "follows an undocked keyboard"),
    (
        "apple/keyboard/KeyboardEdges",
        "reads the edges near a keyboard",
    ),
    (
        "let readsOwnerBand",
        "reads the bars and the keyboard of a route",
    ),
    ("let readsVerticalBarEdge", "reads the side of a bar"),
];

/// Files that stand in for a reader the app does not use.
const STAND_INS: [&str; 15] = [
    "apple/accessibility/FlatAccessibility.swift",
    "apple/excerpt/Plain.swift",
    "apple/fonts/FaceOptionsStub.swift",
    "apple/image-pipeline/SymbolVariantStub.swift",
    "apple/motion/NoPinchFrames.swift",
    "apple/motion/NoReorder.swift",
    "apple/scene/PastePlain.swift",
    "apple/selection/NoParagraphLinks.swift",
    "apple/share-files/NoFiles.swift",
    "apple/share-preview/None.swift",
    "apple/swift/NoLeftwardScrolls.swift",
    "apple/swift/NoTestIdentifiers.swift",
    "apple/swift/ScrollInterruption.swift",
    "apple/swift/TextMeasureLabel.swift",
    "apple/title/NoBackTitle.swift",
];

/// An app that reads the frames of the bars and the keyboard.
const GEOMETRY: &str = r#"
type Rect = { x: number }
type Edges = { bottom: bool }
type Keyboard = { near: Edges?, guide: Rect? }
type Chrome = { verticalBarEdge: string?, sidebarAvailable: bool? }
type Box = { available: bool, keyboard: Keyboard?, chrome: Chrome? }
component App
  resource box = exactGeometry("probe") as shape Box
  view
    main
      text `${box.available}` id="probe"
"#;

const SPLIT: &str = r#"
routes nav:
  home "/":
    detail "/detail"
    info "/info" detents="large"
component App:
  view:
    main navigationBack="back" navigationKey=`${top(nav).id}`:
      for e in stack(nav) key=e.id:
        if e.name == "home":
          column navigationKey=`${e.id}` navigationSplit="split":
            header:
              input type="search" aria-label="Find" aria-controls="matches" searchResultsPlacement="detail"
            column id="matches":
              text "Results"
        if e.name == "info":
          column navigationKey=`${e.id}` navigationPresentation="modal" navigationInspector=true:
            text "Info"
"#;

/// What one build compiles: files of the repository, Swift conditions, and `Links.swift`,
/// which includes further files whole and turns readers of the host on.
pub(super) struct Linked {
    pub(super) out: tempfile::TempDir,
    names: BTreeSet<String>,
    links: String,
}

impl Linked {
    pub(super) fn record(
        &mut self,
        sources: &[PathBuf],
        hooks: &SwiftHooks,
        flags: &swift_link::SwiftFlags,
        own: &core_product::Selected,
    ) -> Result<()> {
        self.links = fs::read_to_string(self.out.path().join("Links.swift"))?;
        let files = sources.iter().filter_map(|p| p.strip_prefix(root()).ok());
        self.names = files.map(|p| p.display().to_string()).collect();
        assert_eq!(
            own.config.uikit.title_group,
            self.names.contains("apple/title/TitleGroup.swift")
        );
        let elsewhere = [
            (flags.field_change, "FIELD_CHANGE"),
            (own.config.geometry_observers, "EXACT_GEOMETRY_OBSERVERS"),
        ];
        let conditions = swift_link::host_defines(hooks, flags);
        for (used, name) in conditions.into_iter().chain(elsewhere) {
            if used {
                self.names.insert(format!("-D {name}"));
            }
        }
        Ok(())
    }

    pub(super) fn of(
        build: BuildAction<'_>,
        options: Options,
        source: &Path,
        included: &Included,
    ) -> Result<Self> {
        let mut linked = Self::select(build, options, source, None)?;
        for line in linked.links.lines() {
            for (name, text) in included.get(line).into_iter().flatten() {
                if linked.links.contains(text) {
                    linked.names.insert(name.clone());
                }
            }
            linked.names.extend(switch(line).map(str::to_owned));
        }
        Ok(linked)
    }

    fn select(
        build: BuildAction<'_>,
        options: Options,
        source: &Path,
        canvas: Option<&canvas::CanvasProduct>,
    ) -> Result<Self> {
        let mut linked = Self {
            out: tempfile::tempdir()?,
            names: BTreeSet::new(),
            links: String::new(),
        };
        let action = BuildAction::ListSwift(&build, &mut linked);
        let app = ("readers", source);
        build_at(options, app, true, false, None, action, canvas)?;
        Ok(linked)
    }
}

/// The start of a line of `Links.swift` that turns a reader of the host on.
fn switch(line: &str) -> Option<&str> {
    if line.starts_with("let ") && line.ends_with(" = true") {
        return Some(line);
    }
    let line = line.strip_suffix("-> Bool { true }")?;
    let declaration = &line[line.find("func ")?..];
    declaration.split_inclusive('(').next()
}

/// The functions of `Links.swift` with a body of several lines or a call. The body of a hook that
/// a host leaves out is `{}` or one value. `switch` finds the hooks that answer `true`.
fn hooks(links: &str) -> BTreeSet<&str> {
    links
        .lines()
        .filter_map(|line| {
            let (name, body) = line[line.find("func ")?..].split_once(" {")?;
            (body.is_empty() || body.contains('(')).then(|| name.split('(').next())?
        })
        .collect()
}

/// The names and texts of the Swift files, by their longest line.
pub(super) type Included = BTreeMap<String, Vec<(String, String)>>;

fn files(dir: &str, extension: &str) -> Vec<PathBuf> {
    let (mut dirs, mut found) = (vec![root().join(dir)], Vec::new());
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|e| e == extension) {
                found.push(path);
            }
        }
    }
    found
}

fn included_sources() -> Included {
    let mut included = Included::new();
    for path in files("apple", "swift") {
        let text = fs::read_to_string(&path).unwrap();
        let longest = text.lines().max_by_key(|line| line.len()).unwrap();
        let name = path.strip_prefix(root()).unwrap().display().to_string();
        let same = included.entry(longest.to_owned()).or_default();
        same.push((name, text));
    }
    included
}

/// Build each fixture that the device template accepts as an app of its own, up to its list of
/// Swift files. The template must link the same readers. A reader that only a plan selects
/// fails here: select it with `enabled`, or refuse its apps in `classify.rs`.
#[test]
fn the_device_template_links_the_readers_of_every_app_it_accepts() {
    let included = included_sources();
    let placeholder = root().join("apple/development/app.contract");
    let options = Options::development(false);
    let template = BuildAction::LinkOwn(Own::DynamicCore);
    let template = Linked::of(template, options, &placeholder, &included).unwrap();
    for reader in [
        "apple/panes/SplitHost.swift",
        "apple/panes/ContentPane.swift",
        "apple/share-files/ShareFiles.swift",
        "apple/swift/Reports.swift",
        "apple/list-placement/ListPlacement.swift",
        "apple/list-placement/AppliedPlacement.swift",
    ] {
        assert!(template.names.contains(reader), "{reader}");
    }
    let host = HostPackManifest::default_for(SdkTarget::Device);

    let app = tempfile::tempdir().unwrap();
    let source = app.path().join("app.contract");
    let manifest = r#"{"app":{"id":"org.example.readers","name":"Readers"}}"#;
    fs::write(app.path().join("app.json"), manifest).unwrap();
    let geometry = app.path().join("geometry.contract");
    fs::write(&geometry, GEOMETRY).unwrap();
    let split = app.path().join("split.contract");
    fs::write(&split, SPLIT).unwrap();
    let paged = app.path().join("paged.contract");
    let mut body = String::from("component App\n  state n = 0\n  view\n    column\n");
    for i in 0..6000 {
        body.push_str(&format!("      text (n + {i})\n"));
    }
    fs::write(&paged, body).unwrap();
    let fixtures = ["apple/tool/tests", "contract/corpus", "host/macos/tests"];
    let fixtures = fixtures.iter().flat_map(|dir| files(dir, "contract"));
    let mut left_out = BTreeMap::new();
    for fixture in fixtures.chain([geometry, split, paged]) {
        fs::copy(&fixture, &source).unwrap();
        let stamp = classify::classify(&ClassifyRequest {
            app_dir: app.path(),
            overrides: Default::default(),
            sdk: SdkTarget::Device,
            host_target: classify::Target::MacArm64,
            host_env: Default::default(),
            development_host: Some(DevelopmentHost {
                manifest: &host,
                part_pin: None,
            }),
            keeps_secrets: false,
        });
        if !stamp.is_ok_and(|plan| plan.stampable) {
            continue;
        }
        // A fixture can need files beside it, or a host other than iOS.
        let own = BuildAction::LinkOwn(Own::Core);
        if let Ok(own) = Linked::of(own, Options::release(false), &source, &included) {
            for name in own.names.difference(&template.names) {
                // The template can ask the loaded plan where an own build answers `true`.
                if !template.links.contains(name) {
                    left_out.entry(name.clone()).or_insert(fixture.clone());
                }
            }
        }
    }
    for (path, reason) in OWN_BUILD_ONLY {
        let rows = left_out.len();
        left_out.retain(|name, _| !name.starts_with(path));
        assert_ne!(
            left_out.len(),
            rows,
            "no accepted app uses {path}: {reason}"
        );
    }
    left_out.retain(|name, _| !STAND_INS.contains(&&**name));
    assert!(left_out.is_empty(), "{left_out:#?}");
}

/// Both hosts open plans that their link never saw. The module SDK is a release build, so a hook
/// that asks for a development build is empty in it.
#[test]
fn the_module_sdk_links_the_hooks_of_the_device_template() {
    let link = |build, options, app| {
        Linked::of(build, options, &root().join(app), &Included::new()).unwrap()
    };
    let template = BuildAction::LinkOwn(Own::DynamicCore);
    let development = Options::development(false);
    let template = link(template, development, "apple/development/app.contract");
    let kit = BuildAction::ModuleHost(Path::new("kit"), false);
    let kit = link(kit, Options::release(false), "apps/frame/app.contract");
    let (filled, in_kit) = (hooks(&template.links), hooks(&kit.links));
    let mut left_out = Vec::from_iter(filled.difference(&in_kit).copied());
    left_out.extend(template.names.difference(&kit.names).map(String::as_str));
    let expected = [
        // A development build keeps these records for its tools.
        "func clearTextInputPrivateCapture",
        "func keepTurnRecords",
        "func recordTextInputSink",
    ];
    assert_eq!(left_out, expected);
}

#[test]
fn a_press_can_read_elapsed_time_without_a_wake() {
    let app = tempfile::tempdir().unwrap();
    let source = app.path().join("app.contract");
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"id":"org.example.clock","name":"Clock"}}"#,
    )
    .unwrap();
    let wall = "resource time = exactTime()";
    let timer = "task tick mount:\n    every(1000, sample)";
    for (resource, read, task, elapsed_only) in [
        (wall, "time.epochAtZero + performanceNow()", "", true),
        ("", "performanceNow()", "", true),
        (wall, "time.epochAtZero", "", false),
        ("", "performanceNow()", timer, false),
    ] {
        fs::write(
            &source,
            format!(
                r#"component App:
  {resource}
  state sampled = 0
  action sample:
    sampled = {read}
  {task}
  view:
    column:
      button "Read clock" press=sample
      text sampled
"#
            ),
        )
        .unwrap();
        let build = BuildAction::LinkOwn(Own::Core);
        let linked = Linked::of(build, Options::release(true), &source, &Included::new()).unwrap();
        assert_eq!(
            linked
                .links
                .contains("exact_session_install_elapsed_clock(session)"),
            elapsed_only,
            "{read} {task}"
        );
        assert_eq!(
            linked.names.contains("apple/swift/Wake.swift"),
            !task.is_empty()
        );
    }
}

/// @ref LLP 1016.004 D8
#[test]
fn an_app_that_signs_in_reads_a_replys_protocol_only_for_a_live_read() {
    let release = root().join("apps/notes/release");
    let app = tempfile::tempdir().unwrap();
    let source = app.path().join("app.contract");
    fs::copy(release.join("app.json"), app.path().join("app.json")).unwrap();
    let page = fs::read_to_string(release.join("app.contract")).unwrap();
    let token = "  header \"Authorization\" \"Bearer {secret:auth.access_token}\"\n";
    assert_eq!(page.matches(token).count(), 1);
    for live in ["", "  live\n"] {
        fs::write(&source, page.replace(token, &format!("{token}{live}"))).unwrap();
        let linked = Linked::of(
            BuildAction::Link,
            Options::release(true),
            &source,
            &Included::new(),
        )
        .unwrap();
        for file in [
            "apple/account-origin/swift/AccountOriginProtocol.swift",
            "apple/transport/ReplyProtocol.swift",
        ] {
            assert_eq!(linked.names.contains(file), !live.is_empty(), "{file}");
        }
    }
}

#[test]
fn each_control_alone_links_the_input_that_it_sends() {
    let app = tempfile::tempdir().unwrap();
    let source = app.path().join("app.contract");
    let manifest = r#"{"app":{"id":"org.example.controls","name":"Controls"}}"#;
    fs::write(app.path().join("app.json"), manifest).unwrap();
    for control in [
        r#"type="range""#,
        r#"type="range" appearance="-exact-stepper""#,
        r#"type="checkbox" switch"#,
        r#"type="date""#,
        r#"type="time""#,
        r#"type="file""#,
    ] {
        let page = format!(
            "component App:\n  view:\n    column:\n      input {control} aria-label=\"Choice\"\n"
        );
        fs::write(&source, page).unwrap();
        let own = BuildAction::LinkOwn(Own::Core);
        let own = Linked::of(own, Options::release(true), &source, &Included::new()).unwrap();
        assert!(
            own.names.contains("apple/swift/NativeInput.swift"),
            "{control}"
        );
    }
}

#[test]
fn notes_without_scroll_still_links_scroll_extents_and_reading_position() {
    let mut files = Vec::new();
    files.applier_sources(&SwiftHooks::default(), true);
    for file in [
        "scroll/ScrollExtents.swift",
        "list-placement/ReadingPosition.swift",
    ] {
        assert!(files.contains(&root().join("apple").join(file)), "{file}");
    }
}

/// Hello and Notes both use the flat list. An alert links the accessibility tree instead.
#[test]
fn unrelated_apps_share_only_the_files_that_every_app_links() {
    let link = |app: &str| {
        let source = root().join(format!("apps/{app}/app.contract"));
        let build = BuildAction::LinkOwn(Own::Core);
        let linked = Linked::of(build, Options::release(false), &source, &Included::new()).unwrap();
        let flag = |name| linked.names.contains(&format!("-D {name}"));
        for (file, selected) in [
            ("accessibility/FlatAccessibility", !flag("ACCESSIBILITY")),
            ("accessibility/NavigationAccessibility", flag("NAVIGATION")),
            ("appearance/SessionAppearance", flag("APPEARANCE")),
            ("scroll/ScrollExtents", flag("SCROLL") || flag("NOTES")),
        ] {
            let path = format!("apple/{file}.swift");
            assert_eq!(linked.names.contains(&path), selected, "{app} {file}");
        }
        linked
            .names
            .into_iter()
            .filter(|name| name.ends_with(".swift"))
            .collect::<BTreeSet<_>>()
    };
    let shared = &link("hello") & &link("notes");
    let mut every = BTreeSet::from(crate::ratchets::LINKED.map(|file| format!("apple/{file}")));
    assert_eq!(&shared & &link("apple-alerts"), every);
    every.insert("apple/accessibility/FlatAccessibility.swift".to_owned());
    assert_eq!(shared, every);
}

pub(super) fn split_header(detail: &str, body: &str) -> String {
    let child = if detail == "empty=Decks" {
        "Library"
    } else {
        "Decks"
    };
    let body = body.replace('\n', "\n      ");
    format!(
        r#"routes nav:
  library "/" split Library width=240 minWidth=600 {detail}:
    all "/all" {child}
component App:
  view:
    main navigationKey=`${{top(nav).id}}`:
      outlet
component Library:
  view:
    text "Library"
component Decks:
  view:
    column:
      {body}
"#
    )
}

#[test]
fn a_split_detail_alone_selects_its_native_title_and_controls() {
    let app = tempfile::tempdir().unwrap();
    let source = app.path().join("app.contract");
    let body = r#"header:
  row:
    image "assets/logo.png" alt=""
    h2 "All Decks"
  select aria-label="Mode":
    option "One" value="one""#;
    for (detail, page, grouped, projected) in [
        ("default=all", body, false, true),
        ("empty=Decks", body, false, true),
        ("default=all", body, true, true),
        ("empty=Decks", body, true, true),
        (
            "empty=Decks",
            "column:\n  header:\n    h2 \"Nested\"",
            false,
            false,
        ),
    ] {
        let mut fixture = split_header(detail, page);
        if grouped {
            fixture = fixture.replace(
                r#"text "Library""#,
                r#"column navigationScroll="decks":
      list id="decks" listStyle="inset-grouped":
        section:
          link href="/all":
            text "Library"
            Count(value=3)"#,
            );
            fixture.insert_str(0, "use Count from \"exact:content\"\n");
        }
        fs::write(&source, fixture).unwrap();
        let build = BuildAction::LinkOwn(Own::Core);
        let linked = Linked::of(build, Options::release(false), &source, &Included::new()).unwrap();
        assert_eq!(linked.links.contains("func toolbarPage("), projected);
        for name in ["SidebarList", "SidebarCount", "SidebarSelection"] {
            assert!(
                !linked.names.contains(&format!("apple/panes/{name}.swift")),
                "{detail} {name}"
            );
        }
        for file in [
            "swift/Chrome",
            "title/Wordmark",
            "controls/BarSelect",
            "panes/Inspector",
        ] {
            assert_eq!(
                linked.names.contains(&format!("apple/{file}.swift")),
                projected,
                "{detail} {file}"
            );
        }
    }
}

#[test]
fn only_a_decorative_title_image_links_the_wordmark() {
    let app = tempfile::tempdir().unwrap();
    let source = app.path().join("app.contract");
    for (src, alt, heading, nested, selected) in [
        ("assets/logo.png", "", "h2", false, true),
        ("assets/logo.png", "Profile", "h2", false, false),
        ("symbol:add", "", "h2", false, false),
        ("assets/logo.png", "", "h1", false, false),
        ("assets/logo.png", "", "h2", true, false),
    ] {
        let group = if nested {
            "column:\n              row:"
        } else {
            "row:"
        };
        let indent = if nested { "  " } else { "" };
        fs::write(
            &source,
            format!(
                r#"routes nav:
  home "/"
component App:
  view:
    main:
      for e in stack(nav) key=e.id:
        column navigationKey=`${{e.id}}`:
          header:
            {group}
              {indent}image "{src}" alt="{alt}" height=24
              {indent}{heading} "Library"
"#
            ),
        )
        .unwrap();
        let build = BuildAction::LinkOwn(Own::Core);
        let linked = Linked::of(build, Options::release(false), &source, &Included::new()).unwrap();
        assert_eq!(
            linked.names.contains("apple/title/Wordmark.swift"),
            selected,
            "{src} {alt} {heading} nested={nested}"
        );
        if selected {
            for file in ["title/TitleView", "swift/Chrome", "swift/ImageHost"] {
                assert!(
                    linked.names.contains(&format!("apple/{file}.swift")),
                    "{file}"
                );
            }
        }
    }
}

#[test]
fn only_an_editable_title_links_rename() {
    for (app, editor) in [
        ("apple-navigation", false),
        ("apple-navigation/title-editor", true),
    ] {
        let source = root().join("apps").join(app).join("app.contract");
        let build = BuildAction::LinkOwn(Own::Core);
        let linked = Linked::of(build, Options::release(false), &source, &Included::new()).unwrap();
        assert_eq!(
            linked.names.contains("apple/title/TitleEditor.swift"),
            editor
        );
    }
}

#[test]
fn only_segmented_controls_link_repeat_taps() {
    let tests = root().join("apple/tool/tests");
    for (source, radio, title) in [
        (root().join("apps/hello/app.contract"), false, false),
        (tests.join("accessibility/radio.contract"), true, false),
        (
            tests.join("navigation/title_segments.contract"),
            false,
            true,
        ),
    ] {
        let build = BuildAction::LinkOwn(Own::Core);
        let linked = Linked::of(build, Options::release(false), &source, &Included::new()).unwrap();
        for (file, selected) in [
            ("controls/RadioSegments", radio),
            ("title/TitleSegments", title),
            ("controls/RepeatTap", radio || title),
        ] {
            let name = format!("apple/{file}.swift");
            assert_eq!(linked.names.contains(&name), selected, "{source:?} {name}");
        }
    }
}

#[test]
fn tab_menu_readers_follow_the_presentation_and_action() {
    let app = tempfile::tempdir().unwrap();
    let source = app.path().join("app.contract");
    let readers = |contract: &str| {
        fs::write(&source, contract).unwrap();
        let build = BuildAction::LinkOwn(Own::Core);
        let linked = Linked::of(build, Options::release(false), &source, &Included::new()).unwrap();
        ["swift/ButtonMenu", "swift/LinkMenu", "tabs/TabMenus"]
            .map(|file| linked.names.contains(&format!("apple/{file}.swift")))
    };
    let native = include_str!("../../tests/navigation/tab_menu.contract");
    let drawn = native.replace(
        r#"toolbarPlacement="sidebar-adaptable""#,
        r#"appearance="none""#,
    );
    let both = drawn.replace("contextPopover=", "contextmenu=settings contextPopover=");
    assert_eq!(readers(native), [true; 3]);
    assert_eq!(readers(&drawn), [true, false, false]);
    assert_eq!(readers(&both), [true, true, false]);

    let empty = native
        .replace(r#"contextPopover="options""#, r#"contextPopover="""#)
        .lines()
        .filter(|line| !line.contains("popover"))
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(readers(&empty), [false; 3]);

    let template = Linked::of(
        BuildAction::LinkOwn(Own::DynamicCore),
        Options::development(false),
        &root().join("apple/development/app.contract"),
        &Included::new(),
    )
    .unwrap();
    for file in ["swift/ButtonMenu", "swift/LinkMenu", "tabs/TabMenus"] {
        assert!(
            template.names.contains(&format!("apple/{file}.swift")),
            "{file}"
        );
    }
}

#[path = "../../tests/appearance/hit.rs"]
mod hit;

#[test]
fn only_a_restore_with_transitions_links_the_motion_transaction() {
    let app = tempfile::tempdir().unwrap();
    let source = app.path().join("app.contract");
    for (command, timing) in [(true, true), (true, false), (false, true)] {
        let policy = if command {
            "motion(transition=\"none\")\n    "
        } else {
            ""
        };
        let style = if timing {
            "scale=(picked ? 1.2 : 1) transition=\"scale 200ms ease\""
        } else {
            ""
        };
        fs::write(
            &source,
            format!(
                r#"component App:
  state picked = false
  action restore:
    {policy}picked = true
  view:
    column:
      button "Restore" press=restore
      box width=48 height=48 {style}
"#
            ),
        )
        .unwrap();
        let build = BuildAction::LinkOwn(Own::Core);
        let linked = Linked::of(build, Options::release(false), &source, &Included::new()).unwrap();
        assert_eq!(
            linked
                .names
                .contains("apple/transform/MotionTransaction.swift"),
            command && timing,
        );
    }
}

#[test]
fn only_motion_actions_override_vector_timing_after_creation() {
    let app = tempfile::tempdir().unwrap();
    let source = app.path().join("app.contract");
    let host = include_str!("../../../vectors/Host.swift");
    let (creation, update) = host.split_once("guard let vector = view.vector").unwrap();
    assert_eq!(creation.matches("vector.animation =").count(), 1);
    assert!(!update.contains("vector.animation ="));
    for policy in ["", "motion(transition=\"none\")\n    "] {
        fs::write(
            &source,
            format!(
                r#"component App:
  state radius = 2
  action grow:
    {policy}radius = 4
  view:
    column:
      button "Grow" press=grow
      svg width=9 height=9:
        circle r=radius transition="r 1s"
"#
            ),
        )
        .unwrap();
        let linked = Linked::of(
            BuildAction::LinkOwn(Own::Core),
            Options::release(false),
            &source,
            &Included::new(),
        )
        .unwrap();
        assert!(linked.names.contains("apple/vectors/Timing.swift"));
        assert_eq!(
            linked.links.contains("vector.animation ="),
            !policy.is_empty()
        );
        // A build with the image archive reads the policy from that archive's revision.
        let link = BuildAction::LinkOwn(Own::Seed);
        let linked = Linked::of(link, Options::release(false), &source, &Included::new()).unwrap();
        let reader = "let exact_revision_still = exact_images_revision_still";
        assert_eq!(linked.links.contains(reader), !policy.is_empty());
    }
}

#[path = "../../../../kernel/schema/tests/support/title_groups.rs"]
mod title_groups;

#[test]
fn title_buttons_link_only_for_a_group_with_an_inline_heading() {
    let app = tempfile::tempdir().unwrap();
    let source = app.path().join("app.contract");
    title_groups::cases(|app, selected| {
        // UIKit admission refuses an empty target before linking.
        if app.contains(r#"popovertarget="""#) {
            let plan = contract::compile(app).unwrap();
            assert_eq!(
                crate::selection::headers::controls(&plan).title_group,
                selected
            );
            return;
        }
        fs::write(&source, app).unwrap();
        let linked = Linked::of(
            BuildAction::LinkOwn(Own::Core),
            Options::release(false),
            &source,
            &Included::new(),
        )
        .unwrap();
        assert_eq!(
            linked.names.contains("apple/title/TitleGroup.swift"),
            selected,
            "{app}"
        );
        if selected {
            assert!(linked.names.contains("apple/title/TitleView.swift"));
        }
    });
}

#[test]
fn only_a_title_links_pointer_tips() {
    let app = tempfile::tempdir().unwrap();
    let source = app.path().join("app.contract");
    for (element, tips) in [
        (r#"text "13""#, false),
        (r#"button "12" aria-description="Opens details""#, false),
        (r#"text "13" title="No activity""#, true),
        (
            r#"button "12" title="18 minutes" aria-description="Opens details""#,
            true,
        ),
    ] {
        fs::write(&source, format!("component App:\n  view:\n    {element}\n")).unwrap();
        let linked = Linked::of(
            BuildAction::LinkOwn(Own::Core),
            Options::release(true),
            &source,
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(
            linked.names.contains("apple/tooltips/PointerTips.swift"),
            tips,
            "{element}"
        );
    }
}

#[test]
fn scene_record_follows_the_session_that_opens_the_plan() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("app.contract");
    fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"org.example.scene","name":"Scene"}}"#,
    )
    .unwrap();
    let check = |build, text: &str, canvas, record, worker| {
        fs::write(&source, text).unwrap();
        let selected = Linked::select(build, Options::release(false), &source, canvas).unwrap();
        assert_eq!(
            selected
                .names
                .contains("apple/restoration/SceneRecord.swift"),
            record,
            "{text}"
        );
        assert_eq!(
            selected
                .names
                .contains("apple/restoration/CanvasLaunch.swift"),
            canvas.is_some() && record
        );
        assert_eq!(selected.links.contains("SceneRecord.restore("), record);
        assert_eq!(selected.links.contains("SceneRecord.export("), record);
        assert_eq!(
            selected
                .links
                .contains("exact_worker_create_styled_ctx_inputs"),
            worker,
            "{text}"
        );
        assert!(!selected.names.contains("apple/swift/WindowHost.swift"));
    };
    let core = || BuildAction::LinkOwn(Own::Core);
    let plain = r#"component App:
  state selection = "" restore
  view:
    text selection
"#;
    check(core(), plain, None, true, false);
    check(core(), &plain.replace(" restore", ""), None, false, false);
    let button = r#"component App:
  state count = 1
  action more:
    count = 2
  view:
    column:
      text count.toString() font-size=20
      button "More" appearance="auto" -exact-control-size="regular" press=more
"#;
    check(core(), button, None, false, true);
    check(
        core(),
        &button.replace("count = 1", "count = 1 restore"),
        None,
        true,
        false,
    );
    let canvas = canvas::CanvasProduct {
        drawers: vec!["bar".into()],
        ..Default::default()
    };
    let drawing = include_str!("../../tests/canvas/workspace/app.contract");
    check(core(), drawing, Some(&canvas), false, false);
    let marked = drawing.replace("presses = 0", "presses = 0 restore");
    check(core(), &marked, Some(&canvas), true, false);
    let notes = include_str!("../../tests/origin/default-order/app.contract");
    let marked = notes.replace("state opened = \"\"", "state opened = \"\" restore");
    assert_ne!(marked, notes);
    check(BuildAction::Link, &marked, None, true, false);
}

#[test]
fn only_writing_mode_links_vertical_columns() {
    let app = tempfile::tempdir().unwrap();
    let source = app.path().join("app.contract");
    for (mode, vertical) in [("", false), (r#" writing-mode="vertical-rl""#, true)] {
        fs::write(
            &source,
            format!("component App:\n  view:\n    text \"今日\" user-select=\"text\" height=130{mode}\n"),
        )
        .unwrap();
        let linked = Linked::of(
            BuildAction::LinkOwn(Own::Core),
            Options::release(true),
            &source,
            &BTreeMap::new(),
        )
        .unwrap();
        for name in [
            "VerticalText",
            "UIKitColumns",
            "ColumnSelection",
            "ColumnReader",
        ] {
            assert_eq!(
                linked
                    .names
                    .contains(&format!("apple/vertical/{name}.swift")),
                vertical
            );
        }
    }
}

#[test]
fn concentric_list_keeps_its_worker() {
    let app = tempfile::tempdir().unwrap();
    let source = app.path().join("app.contract");
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"id":"org.example.readers","name":"Readers"}}"#,
    )
    .unwrap();
    for control in [
        r#"list height=200:
        for i in range(80) key=i:
          row height=40:
            text "Message" font-size=17"#,
        r#"button "More" appearance="auto" -exact-control-size="regular" press=more"#,
    ] {
        fs::write(
            &source,
            format!(
                r#"component App:
  state count = 1
  action more:
    count = 2
  view:
    column:
      text count.toString() font-size=20
      {control}
      column border-radius=24 padding=8:
        view height=80 border-radius="-exact-concentric"
"#
            ),
        )
        .unwrap();
        let linked = Linked::select(
            BuildAction::LinkOwn(Own::Core),
            Options::release(false),
            &source,
            None,
        )
        .unwrap();
        assert!(
            linked
                .links
                .contains("exact_worker_create_styled_ctx_inputs"),
            "{control}"
        );
        assert!(!linked
            .names
            .contains("apple/display-corner/WindowCorners.swift"));
    }
}

#[test]
fn the_uniform_renderer_refuses_a_caption_stroke_at_check_and_build() {
    let app = tempfile::tempdir().unwrap();
    let source = app.path().join("app.contract");
    let caption =
        "component App:\n  view:\n    text \"Outline\" -webkit-text-stroke=\"2px black\"\n";
    fs::write(&source, caption).unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"name":"Caption", "renderer":"uniform",
            "app":{"id":"dev.exact.caption","name":"Caption"}}"#,
    )
    .unwrap();
    let plan = contract::compile(caption).unwrap();
    let errors =
        crate::admit::check_ios_product(&plan, app.path(), false, false, true, true).unwrap_err();
    assert!(errors
        .iter()
        .any(|r| r.key.as_deref() == Some("style.text_stroke")));
    let build = BuildAction::LinkOwn(Own::Core);
    let linked = Linked::select(build, Options::release(false), &source, None);
    let resident = resident::Resident::preflight("caption", app.path());
    for (path, error) in [("standalone", linked.err()), ("resident", resident.err())] {
        let Some(error) = error else {
            panic!("{path} admitted the stroke")
        };
        assert!(
            error.to_string().contains("-webkit-text-stroke"),
            "{path}: {error}"
        );
    }
}
