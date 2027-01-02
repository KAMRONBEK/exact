//! The guides install every presenter and every part of one that a build asks for.
use super::programs::{closure, host};
use std::{collections::BTreeSet, fs, path::Path};

/// The text of each Markdown file below `folder`.
fn pages(folder: &Path, text: &mut String) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            pages(&path, text);
        } else if path.extension().is_some_and(|e| e == "md") {
            text.push_str(&fs::read_to_string(path).unwrap());
        }
    }
}

/// An install command of a guide.
struct Install {
    line: String,
    features: BTreeSet<String>,
    programs: Vec<String>,
}

fn installs(host: &toml::Value, text: &str) -> Vec<Install> {
    let lines = text
        .lines()
        .filter(|line| line.starts_with("cargo install ") && line.contains(" --path host/linux "));
    let read = |line: &str| {
        let words: Vec<_> = line.split(' ').collect();
        let after = |flag| {
            let pairs = words.windows(2).filter(move |pair| pair[0] == flag);
            pairs.map(|pair| pair[1])
        };
        let named: Vec<_> = after("--features")
            .flat_map(|list| list.split(','))
            .collect();
        let features = closure(host, &named);
        let programs = match words.contains(&"--bins") {
            true => programs(host).filter(|(_, needs)| needs.is_subset(&features)),
            false => {
                let named: Vec<_> = after("--bin").collect();
                let all: Vec<_> = programs(host).collect();
                let installed = named.iter().map(|name| {
                    let found = all.iter().find(|(bin, _)| bin == name);
                    let (_, needs) = found.unwrap_or_else(|| panic!("no program: {line}"));
                    assert!(needs.is_subset(&features), "{line} lacks {needs:?}");
                    name.to_string()
                });
                return Install {
                    line: line.into(),
                    programs: installed.collect(),
                    features,
                };
            }
        };
        let programs = programs.map(|(name, _)| name).collect();
        Install {
            line: line.into(),
            programs,
            features,
        }
    };
    lines.map(read).collect()
}

/// Each program of the host, and the features that it is built with.
fn programs(host: &toml::Value) -> impl Iterator<Item = (String, BTreeSet<String>)> + '_ {
    host["bin"].as_array().unwrap().iter().map(|bin| {
        let needs = bin["required-features"].as_array().unwrap().iter();
        let needs = needs.map(|f| f.as_str().unwrap().to_owned()).collect();
        (bin["name"].as_str().unwrap().to_owned(), needs)
    })
}

/// The features that a refusal of a build tells the reader to install.
fn asked(root: &Path) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for entry in fs::read_dir(root.join("host/linux/api/src")).unwrap() {
        let path = entry.unwrap().path();
        if path.is_file() {
            let source = fs::read_to_string(path).unwrap();
            let repairs = source.split("Install it again with the `").skip(1);
            found.extend(repairs.map(|rest| rest.split('`').next().unwrap().to_owned()));
        }
    }
    // The build compiles the programs of Rust queries itself, with the features they need.
    found.retain(|feature| !feature.starts_with("query-"));
    assert!(found.contains("collection-windows") && found.contains("script-actor"));
    found
}

#[test]
fn seeded_the_guides_install_what_a_build_asks_for() {
    let root = contract::root::checkout();
    let host = host();
    let mut text = String::new();
    for folder in ["docs/site/pages", "contract/reference/docs"] {
        pages(&root.join(folder), &mut text);
    }
    let installs = installs(&host, &text);
    assert!(installs.len() > 20, "{}", installs.len());
    let named = |feature: &str| {
        installs.iter().any(|i| i.features.contains(feature))
            || text.contains(&format!("`{feature}`"))
    };
    for feature in asked(&root) {
        assert!(named(&feature), "no guide names the feature {feature}");
    }
    for (program, needs) in programs(&host) {
        let installed = installs.iter().any(|i| i.programs.contains(&program));
        let told = needs.iter().all(|feature| named(feature));
        assert!(installed || told, "no guide installs {program}");
    }
    // Each kind of app over a collection can open several windows.
    for (program, _) in programs(&host).filter(|(name, _)| name.starts_with("exact-linux-origin")) {
        let shares = installs
            .iter()
            .any(|i| i.programs.contains(&program) && i.features.contains("collection-windows"));
        let lines: Vec<_> = installs.iter().map(|i| &i.line).collect();
        assert!(
            shares,
            "no command installs {program} for several windows: {lines:#?}"
        );
    }
}
