//! Every UIKit app links the same few Swift files. What they call has a definition in each app.

use std::{collections::BTreeMap, fs, path::Path};

/// The files that `apple/tool/src/build.rs` links into every UIKit app.
const LINKED: [&str; 6] = [
    "swift/App.swift",
    "swift/Applier.swift",
    "swift/ApplierTake.swift",
    "swift/ApplierApply.swift",
    "swift/Snapshot.swift",
    "scene/SceneReads.swift",
];

/// Compilation flags that are set only in an app that links the file.
const FLAGS: [(&str, &str); 5] = [
    ("APPEARANCE", "swift/Style.swift"),
    ("CANVAS", "canvas/swift/ResidentCanvas.swift"),
    ("CLOCK", "swift/Wake.swift"),
    ("NAVIGATION", "swift/Navigation.swift"),
    ("VIEWPORT", "swift/Viewport.swift"),
];

fn is_name(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The names before `(`, unless a dot makes them members or `func` declares them.
fn calls(line: &str) -> impl Iterator<Item = &str> {
    line.match_indices('(').filter_map(move |(end, _)| {
        let head = &line[..end];
        let name = &head[head.trim_end_matches(is_name).len()..];
        let before = &head[..head.len() - name.len()];
        (!name.is_empty() && !before.ends_with('.') && !before.ends_with("func ")).then_some(name)
    })
}

fn declared(line: &str) -> Option<&str> {
    let (_, rest) = line.split_once("func ")?;
    rest.split(|c| !is_name(c)).next()
}

/// Calls whose only definition is a free function of a file that some apps do not link.
/// `build` is the source that writes the stand-ins of `Links.swift`.
fn unlinked(files: &BTreeMap<String, String>, build: &str) -> Vec<String> {
    let generated = |name: &str| {
        build.contains(&format!("func {name}(")) || build.contains(&format!("\"{name}("))
    };
    let here: Vec<&str> = LINKED
        .iter()
        .flat_map(|file| files[*file].lines().filter_map(declared))
        .collect();
    let mut optional: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (file, source) in files {
        for line in source.lines().filter(|l| !l.starts_with(' ')) {
            if let Some(name) = declared(line).filter(|name| !here.contains(name)) {
                optional.entry(name).or_default().push(file);
            }
        }
    }
    let mut found = Vec::new();
    for file in LINKED {
        let mut conditions: Vec<&str> = Vec::new();
        for (at, line) in files[file].lines().enumerate() {
            let line = line.split("//").next().unwrap().trim();
            if let Some(condition) = line.strip_prefix("#if ") {
                conditions.push(condition);
            } else if line.starts_with("#else") {
                *conditions.last_mut().unwrap() = "";
            } else if line == "#endif" {
                conditions.pop();
            }
            for name in calls(line) {
                let Some(owners) = optional.get(name) else {
                    continue;
                };
                let linked = FLAGS.iter().any(|(flag, owner)| {
                    owners.contains(owner)
                        && conditions
                            .iter()
                            .any(|c| c.split(" && ").any(|t| t == *flag))
                });
                if !linked && !generated(name) {
                    found.push(format!("{file}:{}: {name}, only in {owners:?}", at + 1));
                }
            }
        }
    }
    found
}

fn build_source(root: &Path) -> String {
    let mut out = fs::read_to_string(root.join("tool/src/build.rs")).unwrap();
    for entry in fs::read_dir(root.join("tool/src/build")).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap();
        if name.ends_with(".rs") && !name.ends_with("tests.rs") {
            out += &fs::read_to_string(&path).unwrap();
        }
    }
    out
}

fn swift(folder: &Path, root: &Path, out: &mut BTreeMap<String, String>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let name = path.strip_prefix(root).unwrap().to_str().unwrap();
        let name = name.replace('\\', "/");
        if path.is_dir() {
            if !name.ends_with("tests") && name != "target" {
                swift(&path, root, out);
            }
        } else if name.ends_with(".swift") {
            out.insert(name, fs::read_to_string(&path).unwrap());
        }
    }
}

#[test]
fn every_app_links_what_the_applier_calls() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = BTreeMap::new();
    swift(root, root, &mut files);
    let build = build_source(root);
    assert_eq!(unlinked(&files, &build), [] as [&str; 0]);

    // A stand-in that only apps with scroll reports link is no definition for the others.
    let stand_in = "func syncListSelection(_: some UIView, _: Set<UInt32>, _: Set<UInt32>) {}\n";
    let applier = files.get_mut("swift/Applier.swift").unwrap();
    assert!(applier.contains(stand_in));
    *applier = applier.replace(stand_in, "");
    files
        .get_mut("swift/Reports.swift")
        .unwrap()
        .push_str(stand_in);
    let found = unlinked(&files, &build);
    assert!(
        matches!(&found[..], [one] if one.contains("syncListSelection")),
        "{found:?}"
    );
}
