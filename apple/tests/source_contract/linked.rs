//! Every UIKit app links the same few Swift files. What they use has a definition in each app.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

/// The files that `apple/tool/src/build.rs` links into every UIKit app.
const LINKED: [&str; 6] = [
    "swift/App.swift",
    "swift/Applier.swift",
    "swift/ApplierTake.swift",
    "swift/ApplierApply.swift",
    "swift/Snapshot.swift",
    "scene/SceneReads.swift",
];

/// Compilation flags that are set only in an app that links the file. `native_session.rs` in the
/// build names more of them. Add the pair for a new use.
const FLAGS: [(&str, &str); 22] = [
    ("ACCESSIBILITY_HIDDEN", "accessibility/Accessibility.swift"),
    ("AUTHORED_INERT", "accessibility/Accessibility.swift"),
    ("CANVAS", "canvas/swift/CanvasView.swift"),
    ("CANVAS", "canvas/swift/ResidentCanvas.swift"),
    ("CANVAS_DEVELOPMENT", "canvas/swift/CanvasView.swift"),
    ("COLOUR_SCOPES", "swift/ColourScopes.swift"),
    ("FIELD_CHANGE", "swift/Field.swift"),
    ("HOVER", "swift/Style.swift"),
    ("IMAGES", "swift/ImageLoader.swift"),
    ("IMAGES", "swift/ImageView.swift"),
    ("NAVIGATION", "swift/ModalPresent.swift"),
    ("NAVIGATION", "swift/Navigation.swift"),
    ("NAV_CHROME", "swift/Chrome.swift"),
    ("OBSERVATION", "swift/Observation.swift"),
    ("RESIDENT", "development/Input.swift"),
    ("RESIDENT", "development/Listener.swift"),
    ("ROUTED_PAINT", "swift/Navigation.swift"),
    ("SELECT_CONTROL", "swift/Select.swift"),
    ("SNAP", "swift/SnapAreas.swift"),
    ("STATUS_ANNOUNCEMENTS", "accessibility/Accessibility.swift"),
    ("TRANSPORT", "transport/TransportHost.swift"),
    ("VECTORS", "vectors/Host.swift"),
];

const DECLARATIONS: [&str; 9] = [
    "actor",
    "class",
    "enum",
    "func",
    "let",
    "protocol",
    "struct",
    "typealias",
    "var",
];

fn in_string(before: &str) -> bool {
    before.matches('"').count() % 2 == 1
}

/// The line up to its comment. A URL in a string literal starts none.
fn code(line: &str) -> &str {
    let mut slashes = line.match_indices("//").map(|(at, _)| at);
    let comment = slashes.find(|at| !in_string(&line[..*at]));
    &line[..comment.unwrap_or(line.len())]
}

/// The words of the code in a line, each with the text before it.
fn words(line: &str) -> impl Iterator<Item = (&str, &str)> {
    let code = code(line);
    let gap = |c: char| !c.is_alphanumeric() && c != '_';
    let mut end = 0;
    code.split_inclusive(gap).filter_map(move |word| {
        let before = &code[..end];
        end += word.len();
        let word = word.trim_end_matches(gap);
        (!word.is_empty()).then_some((before, word))
    })
}

/// Each declaration in a line, as its last keyword and its name.
fn declared(line: &str) -> impl Iterator<Item = (&str, &str)> {
    let mut before = "";
    words(line).filter_map(move |(_, word)| {
        let keyword = std::mem::replace(&mut before, word);
        (DECLARATIONS.contains(&keyword) && !DECLARATIONS.contains(&word))
            .then_some((keyword, word))
    })
}

/// Whether a declaration gives the name. A local does not stand for a function of its name.
fn defines(all: &BTreeSet<(&str, &str)>, keyword: &str, name: &str) -> bool {
    let by = if keyword == "func" {
        &["func"][..]
    } else {
        &DECLARATIONS
    };
    by.iter().any(|keyword| all.contains(&(*keyword, name)))
}

/// The names that other files use without a dot: what a file declares outside any type, and
/// what it adds to one of `types`. The formatter indents each level by two spaces, also in `#if`.
fn exported<'a>(source: &'a str, types: &BTreeSet<(&str, &str)>) -> Vec<(&'a str, &'a str)> {
    let (mut conditions, mut extends) = (0, false);
    let mut names = Vec::new();
    for line in source.lines() {
        let code = line.trim_start();
        conditions -= usize::from(code.starts_with("#endif"));
        let level = (line.len() - code.len()).checked_sub(2 * conditions);
        conditions += usize::from(code.starts_with("#if"));
        if level == Some(0) && code.starts_with(|c: char| c.is_alphabetic() || c == '@') {
            let mut after = words(line).skip_while(|(_, word)| *word != "extension");
            extends = after
                .nth(1)
                .is_some_and(|(_, word)| defines(types, "class", word));
        }
        if level == Some(0) || extends && level == Some(2) {
            names.extend(declared(line).next().filter(|_| !line.contains("private ")));
        }
    }
    names
}

/// Whether an app that meets a condition of `#if` links the file. No UIKit app runs on macOS.
fn links(condition: &str, file: &str, build: &str) -> bool {
    let sets = |flag| {
        FLAGS.contains(&(flag, file)) || build.contains(&format!("\"apple/{file} with {flag}"))
    };
    condition.split(" && ").any(|part| {
        let mut cases = part.split(" || ").filter(|case| *case != "os(macOS)");
        cases.all(sets)
    })
}

/// The parameters and loop variables in a line, each as a `let`.
fn bound(line: &str) -> impl Iterator<Item = (&str, &str)> {
    let mut before = "";
    words(line).filter_map(move |(text, word)| {
        let keyword = std::mem::replace(&mut before, word);
        let rest = &line[text.len() + word.len()..];
        (keyword == "for" || rest.starts_with(':')).then_some(("let", word))
    })
}

/// What a linked file uses without a dot, and only a file that some apps do not link declares.
/// Whose member follows a dot takes the types of a compiler to tell, so those are not seen. Nor
/// is what a string literal interpolates. `build` is the source that writes the stand-ins of
/// `Links.swift`. One that it writes for some apps counts for all.
fn unlinked(files: &BTreeMap<String, String>, build: &str) -> Vec<String> {
    let own = LINKED.iter().flat_map(|file| files[*file].lines());
    let own: BTreeSet<_> = own
        .flat_map(|line| declared(line).chain(bound(line)))
        .collect();
    // `let` is left out, because the build's own Rust locals have it too.
    let stand_ins = build.lines().flat_map(declared);
    let stand_ins = stand_ins.filter(|(keyword, _)| *keyword != "let").collect();
    let mut optional: BTreeMap<&str, Vec<(&str, &str)>> = BTreeMap::new();
    for (file, source) in files {
        for (keyword, name) in exported(source, &own) {
            let always = [&own, &stand_ins]
                .iter()
                .any(|all| defines(all, keyword, name));
            // The names of C functions are in a header that each app includes.
            if !always && !name.starts_with("exact_") {
                optional.entry(name).or_default().push((keyword, file));
            }
        }
    }
    let mut found = Vec::new();
    for file in LINKED {
        let mut conditions: Vec<&str> = Vec::new();
        for (at, line) in files[file].lines().enumerate() {
            let line = code(line).trim();
            if let Some(condition) = line.strip_prefix("#if ") {
                conditions.push(condition);
            } else if let Some(condition) = line.strip_prefix("#elseif ") {
                *conditions.last_mut().unwrap() = condition;
            } else if line == "#else" {
                *conditions.last_mut().unwrap() = "#else";
            } else if line == "#endif" {
                conditions.pop();
            }
            for (before, name) in words(line) {
                let rest = &line[before.len() + name.len()..];
                let member = before.ends_with('.')
                    && !before.ends_with("self.")
                    && !before.ends_with("self?.");
                let called = |keyword| keyword != "func" || rest.starts_with('(');
                let declares = optional.get(name).into_iter().flatten();
                let owners: Vec<&str> = declares
                    .filter(|(keyword, _)| called(*keyword))
                    .map(|(_, file)| *file)
                    .collect();
                let linked = |file: &&str| conditions.iter().any(|c| links(c, file, build));
                if !owners.is_empty()
                    && !member
                    && !in_string(before)
                    && !rest.starts_with(':')
                    && !owners.iter().any(linked)
                    && !build.contains(&format!("\"{name}("))
                {
                    found.push(format!("{file}:{}: {name}, only in {owners:?}", at + 1));
                }
            }
        }
    }
    found
}

/// The build's own source, with the file that it copies for an app without test identifiers.
fn build_source(root: &Path) -> String {
    let mut out = fs::read_to_string(root.join("tool/src/build.rs")).unwrap();
    out += &fs::read_to_string(root.join("swift/NoTestIdentifiers.swift")).unwrap();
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
    let mut moved = files.clone();
    let applier = moved.get_mut("swift/Applier.swift").unwrap();
    assert!(applier.contains(stand_in));
    *applier = applier.replace(stand_in, "");
    moved
        .get_mut("swift/Reports.swift")
        .unwrap()
        .push_str(stand_in);
    let found = unlinked(&moved, &build);
    assert!(
        matches!(&found[..], [one] if one.contains("syncListSelection")),
        "{found:?}"
    );

    // A type, a method and a property, each outside the condition that links its file.
    for (name, line) in [
        ("FieldChangeDraft", "var draft: FieldChangeDraft?\n"),
        ("settleFields", "settleFields()\n"),
        ("viewportCover", "if self.viewportCover {}\n"),
        ("viewportCover", "if self?.viewportCover == true {}\n"),
        ("rect", "let box = rect(view)\n"),
        ("settleFields", "open(\"exact3:///\"); settleFields()\n"),
        ("settleFields", "#if FIELD\n#else\nsettleFields()\n#endif\n"),
    ] {
        let mut used = files.clone();
        used.get_mut("swift/App.swift").unwrap().push_str(line);
        let found = unlinked(&used, &build);
        assert!(
            matches!(&found[..], [one] if one.contains(name)),
            "{found:?}"
        );
    }
    for line in [
        "NSLog(\"settleFields() failed\")\n",
        "#if HOVER\nvar hover: SceneHover?\n#endif\n",
        "func cover(_ viewportCover: Bool) { if viewportCover {} }\n",
        "#if CANVAS\n#elseif FIELD\nsettleFields()\n#endif\n",
    ] {
        let mut used = files.clone();
        used.get_mut("swift/App.swift").unwrap().push_str(line);
        assert_eq!(unlinked(&used, &build), [] as [&str; 0]);
    }
}
