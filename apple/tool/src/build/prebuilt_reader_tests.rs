//! A prebuilt host opens apps that its link never saw (LLP 1242 D4).
use super::core_product::Own;
use super::swift_hooks::SwiftHooks;
use super::*;
use exact_apple_stamp::classify::{self, ClassifyRequest, DevelopmentHost};
use exact_apple_stamp::{host_manifest::HostPackManifest, SdkTarget};
use std::collections::{BTreeMap, BTreeSet};

/// Swift that an app's own build links and the device template leaves out, for an app that the
/// template accepts. Each row says why the app does not need it there, or what it goes without.
const OWN_BUILD_ONLY: [(&str, &str); 19] = [
    ("apple/row-raster/", "draws rows ahead of a fast scroll"),
    (
        "apple/controls/SwitchHolder",
        "offers a switch the taps beside its row; the template's styled boxes offer them to any child",
    ),
    (
        "apple/list-placement/",
        "holds rows in place; an app that opens at the end is refused (LLP 1172.002.001)",
    ),
    (
        "apple/worker/",
        "runs the engine of a simple app off the main thread",
    ),
    (
        "apple/panes/SplitHost",
        "shows a split; the template opens its routes as a stack (LLP 1212.000 D2)",
    ),
    ("apple/panes/ContentPane", "holds a pane of a split"),
    ("apple/panes/Inspector", "shows the inspector of a split"),
    ("apple/search/SearchResults", "places results in a split"),
    (
        "apple/selection/GlyphLayout",
        "draws Tier-2 text (LLP 1186.003 D4)",
    ),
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
const STAND_INS: [&str; 5] = [
    "apple/excerpt/Plain.swift",
    "apple/motion/NoReorder.swift",
    "apple/selection/NoParagraphLinks.swift",
    "apple/swift/NoTestIdentifiers.swift",
    "apple/swift/TextMeasureLabel.swift",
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

    fn of(own: Own, options: Options, source: &Path, included: &Included) -> Result<Self> {
        let mut linked = Self {
            out: tempfile::tempdir()?,
            names: BTreeSet::new(),
            links: String::new(),
        };
        let action = BuildAction::ListSwift(own, &mut linked);
        let app = ("readers", source);
        build_at(options, app, true, false, None, action, None)?;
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

/// The names and texts of the Swift files, by their longest line.
type Included = BTreeMap<String, Vec<(String, String)>>;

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

/// Build each fixture that the device template accepts as an app of its own, up to its list of
/// Swift files. The template must link the same readers. A reader that only a plan selects
/// fails here: select it with `enabled`, or refuse its apps in `classify.rs`.
#[test]
fn the_device_template_links_the_readers_of_every_app_it_accepts() {
    let mut included = Included::new();
    for path in files("apple", "swift") {
        let text = fs::read_to_string(&path).unwrap();
        let longest = text.lines().max_by_key(|line| line.len()).unwrap();
        let name = path.strip_prefix(root()).unwrap().display().to_string();
        let same = included.entry(longest.to_owned()).or_default();
        same.push((name, text));
    }
    let placeholder = root().join("apple/development/app.contract");
    let options = Options::development(false);
    let template = Linked::of(Own::DynamicCore, options, &placeholder, &included).unwrap();
    let host = HostPackManifest::default_for(SdkTarget::Device);

    let app = tempfile::tempdir().unwrap();
    let source = app.path().join("app.contract");
    let manifest = r#"{"app":{"id":"org.example.readers","name":"Readers"}}"#;
    fs::write(app.path().join("app.json"), manifest).unwrap();
    let geometry = app.path().join("geometry.contract");
    fs::write(&geometry, GEOMETRY).unwrap();
    let fixtures = ["apple/tool/tests", "contract/corpus", "host/macos/tests"];
    let fixtures = fixtures.iter().flat_map(|dir| files(dir, "contract"));
    let mut left_out = BTreeMap::new();
    for fixture in fixtures.chain([geometry]) {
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
        });
        if !stamp.is_ok_and(|plan| plan.stampable) {
            continue;
        }
        // A fixture can need files beside it, or a host other than iOS.
        if let Ok(own) = Linked::of(Own::Core, Options::release(false), &source, &included) {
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
