include!("../applier_scope.rs");

use std::{fs, path::Path};

#[path = "source_contract/carrier.rs"]
#[cfg(target_os = "macos")]
mod carrier;

#[path = "source_contract/images.rs"]
mod images;

#[path = "source_contract/linked.rs"]
mod linked;

fn sources(directory: &Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path
            .extension()
            .is_some_and(|e| ["rs", "swift", "c", "h"].iter().any(|s| e == *s))
        {
            out.push(path);
        }
    }
}

/// Folders of the UIKit host whose files are compiled only when a feature of the app, or a host
/// that can reload it, selects them. They keep the source rules of `swift` and share its limit on
/// distinct flags; its limit on `#if` directives counts `swift` alone.
const OPTIONAL_HOSTS: &[&str] = &[
    "accessibility",
    "appearance",
    "backdrop",
    "bar-customization",
    "calendar",
    "colours",
    "uniform",
    "confirmation",
    "departure",
    "display-corner",
    "embedding",
    "excerpt",
    "focus",
    "fold",
    "keyboard",
    "page",
    "panes",
    "phone",
    "pointer",
    "press",
    "preview",
    "quick-actions",
    "reader",
    "restart",
    "restoration",
    "reveal",
    "row-cull",
    "screen-turn",
    "scroll",
    "search",
    "select-wheel",
    "share-outcome",
    "sheet-stops",
    "spotlight",
    "tilt",
    "title",
    "toolbar",
    "tooltips",
    "url-result",
];

fn swift_files(folder: &str) -> Vec<std::path::PathBuf> {
    fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join(folder))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "swift"))
        .collect()
}

#[test]
fn source_limits_and_session_ownership_hold() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut paths = Vec::new();
    sources(root, &mut paths);
    sources(&root.join("../scene"), &mut paths);
    for path in paths {
        let source = fs::read_to_string(&path).unwrap();
        assert!(
            source.lines().count() <= 1500,
            "{} exceeds 1500 lines",
            path.display()
        );
        for forbidden in [
            ["static", "mut"].join(" "),
            ["thread", "local!"].join("_"),
            ["lazy", "static!"].join("_"),
            ["static", "var"].join(" "),
        ] {
            assert!(
                !source.contains(&forbidden),
                "{} contains process state: {forbidden}",
                path.display()
            );
        }
        // A session may own such a cell as a field.
        for cell in ["OnceLock", "LazyLock"] {
            let kept = source
                .lines()
                .find(|line| line.contains("static ") && line.contains(cell));
            assert_eq!(kept, None, "{} contains process state", path.display());
        }
    }
}

#[test]
fn the_applier_stays_within_its_ceiling() {
    let limits: toml::Value = toml::from_str(include_str!("../ratchets.toml")).unwrap();
    let limit = limits["applier_lines"].as_integer().unwrap() as usize;
    let files = swift_files_of_host(Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
    assert_eq!(applier_over(&files, limit), None);

    // With no room left, one more line is over the limit in a file that every app links, and in
    // no other.
    let now = applier_lines(&files);
    let over = |file: &str| {
        let mut grown = files.clone();
        grown.entry(file.to_owned()).or_default().push_str("//\n");
        applier_over(&grown, now).is_some()
    };
    for file in LINKED {
        assert!(over(file), "{file}");
    }
    for file in ["swift/Button.swift", "canvas/swift/CanvasView.swift"] {
        assert!(files.contains_key(file), "{file}");
        assert!(!over(file), "{file}");
    }
    let test = |file: &String| file.split('/').any(|folder| folder.ends_with("tests"));
    assert!(!files.keys().any(test));
}

#[test]
fn swift_submit_delegate_is_counted_as_source() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let generator = fs::read_to_string(root.join("tool/src/build/captured_inputs.rs")).unwrap();
    let entry = "func textFieldShouldReturn(";
    assert!(
        !generator.contains(entry),
        "the Return delegate belongs in counted Swift source"
    );
    let source = fs::read_to_string(root.join("swift/FieldSubmit.swift")).unwrap();
    assert_eq!(source.matches(entry).count(), 1);
}

#[test]
fn before_ios_17_identifier_containers_leave_the_voiceover_projection_alone() {
    let identifiers = include_str!("../accessibility/TestIdentifiers.swift");
    let projection = |source: &str| {
        source
            .split_once("func identifiedContainer(")
            .and_then(|(_, body)| body.split_once("\n"))
            .and_then(|(_, body)| body.lines().next())
            .map(str::trim)
            == Some("guard forAutomation, #available(iOS 17.0, *) else { return nil }")
    };
    assert!(
        projection(identifiers),
        "an identifier creates a VoiceOver container before iOS 17"
    );
    let anchor = "guard forAutomation, #available(iOS 17.0, *)";
    assert_eq!(identifiers.matches(anchor).count(), 1);
    let seed = identifiers.replace(anchor, "guard forAutomation");
    assert!(!projection(&seed));
    assert!(identifiers.contains("view.accessibilityIdentifier = identifier"));
    let access = include_str!("../accessibility/Accessibility.swift");
    assert!(access.contains("return [element] + (role.hidesChildren ? [] : children())"));
}

#[test]
fn canvas_swift_preserves_imported_settlement_names() {
    let swift = include_str!("../canvas/swift/ResidentCanvas.swift");
    let tokens: Vec<_> = swift.split_whitespace().collect();
    for symbol in ["exact_session_acknowledge", "exact_session_refuse"] {
        assert!(
            !tokens
                .windows(2)
                .any(|pair| { pair[0] == "func" && pair[1].split('(').next() == Some(symbol) }),
            "the Canvas Swift source shadows imported C function {symbol}"
        );
    }
}

#[test]
fn swift_files_are_formatted() {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let format = |text: &str| -> Option<String> {
        let mut child = Command::new("xcrun")
            .args(["swift-format", "format"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .ok()?;
        child.stdin.take()?.write_all(text.as_bytes()).ok()?;
        let output = child.wait_with_output().ok()?;
        output
            .status
            .success()
            .then(|| String::from_utf8(output.stdout).unwrap())
    };
    let seeded = "func f(){if let x=y{a();b()}}\n";
    let Some(formatted_seed) = format(seeded) else {
        #[cfg(target_os = "macos")]
        panic!("xcrun swift-format must be available on macOS");
        #[cfg(not(target_os = "macos"))]
        return;
    };
    assert_ne!(
        formatted_seed, seeded,
        "seeded compressed Swift must differ from swift-format output"
    );
    let mut unformatted = Vec::new();
    let folders = [
        "swift",
        "intents",
        "scene",
        "share",
        "share-files",
        "widgets",
        "controls",
        "auth/swift",
        "account-origin/swift",
        "row-raster",
        "selection",
        "vertical",
        "image-pipeline",
        "video",
        "native-views",
        "glass",
        "shadow",
        "system-bars",
        "motion",
        "streams",
        "list-placement",
        "list-selection",
        "tabs",
        "fonts",
        "frame-health",
        "worker",
        "watch",
        "tvos",
        "world/swift",
    ];
    for path in (folders.iter().chain(OPTIONAL_HOSTS)).flat_map(|folder| swift_files(folder)) {
        let source = fs::read_to_string(&path).unwrap();
        let formatted = format(&source).expect("swift-format should parse every swift source");
        if formatted != source {
            unformatted.push(path.display().to_string());
        }
    }
    assert!(
        unformatted.is_empty(),
        "run `xcrun swift-format format -i` on: {}",
        unformatted.join(", ")
    );
}

#[test]
fn swift_preprocessor_flags_do_not_grow() {
    use std::collections::BTreeSet;

    fn extract_flags(source: &str) -> (usize, BTreeSet<String>) {
        let mut directives = 0;
        let mut flags = BTreeSet::new();
        for line in source.lines() {
            let trimmed = line.trim();
            if !(trimmed.starts_with("#if ") || trimmed.starts_with("#elseif ")) {
                continue;
            }
            directives += 1;
            let mut token = String::new();
            for ch in trimmed.chars().chain(std::iter::once(' ')) {
                if ch.is_ascii_uppercase() || ch.is_ascii_digit() || ch == '_' {
                    token.push(ch);
                } else {
                    if token.len() >= 3
                        && token.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                    {
                        flags.insert(std::mem::take(&mut token));
                    } else {
                        token.clear();
                    }
                }
            }
        }
        (directives, flags)
    }

    let mut total_directives = 0;
    let mut all_flags = BTreeSet::new();
    let optional = OPTIONAL_HOSTS.iter().flat_map(|folder| swift_files(folder));
    let host = swift_files("swift").into_iter().map(|path| (path, true));
    for (path, counted) in host.chain(optional.map(|path| (path, false))) {
        let name = path.file_name().unwrap().to_str().unwrap();
        let source = fs::read_to_string(&path).unwrap();
        let (directives, flags) = extract_flags(&source);
        let forbidden: Vec<_> = flags
            .iter()
            .filter(|f| f.ends_with("_ACCEPTANCE") || f.ends_with("_FIXTURE"))
            .cloned()
            .collect();
        assert!(
            forbidden.is_empty(),
            "{name} must route acceptance hooks through Links.swift instead of {forbidden:?}"
        );
        if counted {
            total_directives += directives;
        }
        all_flags.extend(flags);
    }
    // Eleven choose what the uniform renderer draws in place of the applier's views.
    assert!(
        total_directives <= 535,
        "apple/swift has {total_directives} #if/#elseif directives, ceiling 535; use generated Links.swift hooks instead of new #if matrices"
    );
    assert!(
        all_flags.len() <= 54,
        "apple/swift and the optional hosts use {} distinct preprocessor flags, ceiling 54; use generated Links.swift hooks",
        all_flags.len()
    );
    // W1 seeded refusal: an added acceptance flag in ApplierTake is detected.
    let (_, seeded_flags) = extract_flags("#if SAMPLE_ACCEPTANCE\n  let _ = 1\n#endif\n");
    assert!(
        seeded_flags
            .iter()
            .any(|f| f.ends_with("_ACCEPTANCE") || f.ends_with("_FIXTURE")),
        "seeded acceptance flag must be detected"
    );
}

#[test]
fn production_seeded_faults_do_not_grow() {
    fn count_runtime_seeds(source: &str) -> usize {
        let mut count = 0;
        for line in source.lines() {
            let bytes = line.as_bytes();
            let mut i = 0;
            while let Some(pos) = line[i..].find("seeded(") {
                let start = i + pos;
                let prev = start.checked_sub(1).map(|idx| bytes[idx]);
                let boundary = prev.is_none_or(|b| !(b.is_ascii_alphanumeric() || b == b'_'));
                if boundary {
                    count += 1;
                }
                i = start + "seeded(".len();
            }
            for pattern in [
                "seed ==",
                "seed !=",
                ".contains(seed)",
                "var seed",
                "\"--applier-seed\"",
                "\"--host-seed\"",
                "EXACT_APPLE_SEED",
            ] {
                count += line.matches(pattern).count();
            }
        }
        count
    }

    let mut offenders = Vec::new();
    let mut total = 0;
    for path in (["swift"].iter().chain(OPTIONAL_HOSTS)).flat_map(|folder| swift_files(folder)) {
        let hits = count_runtime_seeds(&fs::read_to_string(&path).unwrap());
        if hits > 0 {
            offenders.push(format!("{}: {hits}", path.display()));
        }
        total += hits;
    }
    const CEILING: usize = 0;
    assert_eq!(
        total,
        CEILING,
        "the UIKit host has {total} runtime seed branches/declarations (ceiling {CEILING}): {}; keep W1 seeded mutations out-of-band in apple/tests/seed_patches.json",
        offenders.join(", ")
    );
    // W1 seeded refusals: adding any runtime seed branch or declaration crosses CEILING = 0.
    for sample in [
        "if seeded(\"extra-fault\") { return }\n",
        "func seeded(_ name: String) -> Bool { false }\n",
        "if seed == \"extra-fault\" { return }\n",
        "if seed != \"extra-fault\" { return }\n",
        "if [\"extra-fault\"].contains(seed) { return }\n",
        "var seed = \"\"\n",
        "var seedOverride: String?\n",
        "if argument(\"--applier-seed\") == \"extra-fault\" { return }\n",
        "if argument(\"--host-seed\") == \"extra-fault\" { return }\n",
        "let _ = ProcessInfo.processInfo.environment[\"EXACT_APPLE_SEED\"]\n",
    ] {
        assert!(
            count_runtime_seeds(sample) > CEILING,
            "seeded runtime fault sample must be refused: {sample:?}"
        );
    }
}

#[test]
fn retired_swift_seeds_have_full_out_of_band_parity() {
    use std::collections::{BTreeMap, BTreeSet};

    fn verify_parity(table: &serde_json::Value, swift_dir: &Path) -> Result<(), String> {
        let retired: Vec<String> = table["retired_seeds"]
            .as_array()
            .ok_or("missing retired_seeds array")?
            .iter()
            .map(|v| {
                v.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| "non-string retired_seeds entry".to_owned())
            })
            .collect::<Result<_, _>>()?;
        let mut sorted = retired.clone();
        sorted.sort();
        sorted.dedup();
        if sorted != retired {
            return Err("retired_seeds must be strictly sorted and deduplicated".into());
        }

        let patches = table["patches"].as_array().ok_or("missing patches array")?;
        let mut by_file: BTreeMap<String, Vec<(&str, &str, Vec<&str>)>> = BTreeMap::new();
        let mut covered = BTreeSet::new();
        for patch in patches {
            let file = patch["file"].as_str().ok_or("missing patch file")?;
            let find = patch["find"].as_str().ok_or("missing patch find")?;
            let replace = patch["replace"].as_str().ok_or("missing patch replace")?;
            let seeds: Vec<&str> = patch["seeds"]
                .as_array()
                .ok_or("missing patch seeds")?
                .iter()
                .map(|s| s.as_str().ok_or("non-string patch seed"))
                .collect::<Result<_, _>>()?;
            for &s in &seeds {
                covered.insert(s.to_owned());
            }
            by_file
                .entry(file.to_owned())
                .or_default()
                .push((find, replace, seeds));
        }
        let retired_set: BTreeSet<String> = retired.iter().cloned().collect();
        if covered != retired_set {
            let missing: Vec<_> = retired_set.difference(&covered).collect();
            let extra: Vec<_> = covered.difference(&retired_set).collect();
            return Err(format!(
                "seed parity mismatch: missing={missing:?}, extra={extra:?}"
            ));
        }

        for (file, hunks) in &by_file {
            let mut text = fs::read_to_string(swift_dir.join(file))
                .map_err(|e| format!("read {file}: {e}"))?;
            let mut expected_in_file = BTreeSet::new();
            for (find, replace, seeds) in hunks {
                let matches = text.matches(find).count();
                if matches != 1 {
                    return Err(format!(
                        "{file} patch anchor for {seeds:?} expected 1 match, found {matches}"
                    ));
                }
                text = text.replacen(find, replace, 1);
                for &s in seeds {
                    expected_in_file.insert(s);
                }
            }
            for seed in expected_in_file {
                if !text.contains(seed) {
                    return Err(format!(
                        "patched {file} did not restore seed identifier {seed:?}"
                    ));
                }
            }
        }
        Ok(())
    }

    let table: serde_json::Value = serde_json::from_str(include_str!("seed_patches.json")).unwrap();
    let swift_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("swift");
    verify_parity(&table, &swift_dir).unwrap();

    // W1 seeded refusal 1: dropping a retired seed fails parity.
    let mut dropped = table.clone();
    dropped["retired_seeds"].as_array_mut().unwrap().pop();
    assert!(
        verify_parity(&dropped, &swift_dir)
            .unwrap_err()
            .contains("seed parity mismatch: missing=[]"),
        "dropping a retired seed must fail parity"
    );

    // W1 seeded refusal 2: drifting a patch anchor fails parity.
    let mut broken = table.clone();
    broken["patches"].as_array_mut().unwrap()[0]["find"] =
        serde_json::Value::String("nonexistent-anchor-sentinel".into());
    assert!(
        verify_parity(&broken, &swift_dir)
            .unwrap_err()
            .contains("expected 1 match, found 0"),
        "broken patch anchor must fail parity"
    );
}

#[test]
fn origin_startup_declares_main_actor_isolation() {
    let owner = include_str!("../swift/OriginStartup.swift");
    let declaration = "@MainActor\nclass OriginStartup";
    let isolated = |source: &str| source.contains(declaration);
    assert!(
        isolated(owner),
        "the start owner must explicitly declare main-actor isolation"
    );
    let seed = owner.replacen(declaration, "class OriginStartup", 1);
    assert!(!isolated(&seed));
}

#[test]
fn cover_saves_scroll_attachment_before_resize_without_inset_padding() {
    let applier = include_str!("../swift/ApplierApply.swift");
    let before = part(
        applier,
        "guard scroll.contentSize != size",
        "scroll.contentSize = size",
    );
    let guard = concat!(
        "if positions[id] == nil, scrollInsets.cover || usesScrollPadding(self) { ",
        "positions[id] = .init(scroll, sameChildren: oldChildren[id] == nil) }"
    );
    let captures = |s: &str| {
        s.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .contains(guard)
    };
    assert!(captures(before));
    assert!(!captures(&before.replace("scrollInsets.cover || ", "")));
    assert!(!captures(&before.replace("oldChildren[id] == nil", "true")));
}

#[test]
fn chat_list_recycling_ime_keyboard_and_live_region_guards_hold() {
    let recycle = include_str!("../swift/RowRecycle.swift");
    let field = include_str!("../swift/Field.swift");
    let viewport = include_str!("../swift/Viewport.swift");
    let app = include_str!("../swift/App.swift");
    let access = include_str!("../accessibility/Accessibility.swift");
    let vectors = include_str!("../vectors/Host.swift");

    for (name, src, needle) in [
        ("RowRecycle.swift", recycle, "resetRecycledVector("),
        ("RowRecycle.swift", recycle, "resetRecycledInput("),
        ("RowRecycle.swift", recycle, "poolRemovedView("),
        ("RowRecycle.swift", recycle, "takePooledView("),
        ("Host.swift", vectors, "func resetRecycledVector("),
        ("Field.swift", field, "func resetRecycledInput("),
        ("Field.swift", field, "markedTextRange != nil"),
        (
            "Viewport.swift",
            viewport,
            "let never = cover && !hasScrollInsetBar(route)",
        ),
        ("App.swift", app, "keyboardLayoutGuide"),
        ("Accessibility.swift", access, "shouldAnnounceLiveText("),
    ] {
        assert!(
            src.contains(needle),
            "{name} missing required S1 guard `{needle}`"
        );
        let mutated = src.replace(needle, "removed_guard");
        assert!(
            !mutated.contains(needle),
            "W1 seed check for {name}:{needle}"
        );
    }
}

#[test]
fn bundled_plan_requests_safe_mapping() {
    let applier = include_str!("../swift/Applier.swift");
    let retained = include_str!("../swift/BundledPlan.swift");
    assert!(retained.contains("NSData(contentsOf: url, options: .mappedIfSafe)"));
    let (_, loader) = applier.split_once("func loadBundledPlan()").unwrap();
    let (body, _) = loader.split_once("\n}").unwrap();
    assert!(body.contains("Data(contentsOf: url, options: .mappedIfSafe)"));
}

#[test]
fn apple_multi_window_and_split_host_w1_invariants_hold_1212_003() {
    let nav = include_str!("../swift/Navigation.swift");
    let back = include_str!("../swift/BackStack.swift");
    let split = include_str!("../panes/SplitHost.swift");
    let window = include_str!("../swift/WindowHost.swift");
    let app = include_str!("../swift/App.swift");

    // 1. layoutEntries() must not clobber active split column 0 frames.
    assert!(nav.contains("if splitColumnCount(outlet) > 1 {"));
    assert!(nav.contains("layoutSplitColumns(outlet)"));

    // 2. Secondary-column swipe-back scopes entriesForPop to column & excludes placeholder sentinels.
    assert!(nav.contains("placeholderVisitBit: UInt64 = 1 << 63"));
    assert!(back.contains("splitColumnOwner(navigationController)"));
    assert!(nav.contains("splitColumnNav(entry.outlet, entry.column)"));
    assert!(split.contains("makeNavController: (UInt32) -> UINavigationController"));
    assert!(!split.contains("defaultSidebarWidth"));

    // 3. Retired ModalOnCompact groups are dismissed & cleared before column sync.
    let method = |signature: &str| {
        let (_, body) = nav.split_once(signature).unwrap();
        body.split_once("\n  }").unwrap().0
    };
    let present = method("func presentEntries(");
    let (before_sync, _) = present.split_once("syncSplitColumns(").unwrap();
    assert!(before_sync.contains("retireModals(keeping: desiredModalGroups,"));
    let retire = method("private func retireModals(");
    let (before_dismiss, arguments) = retire.split_once("modals.retire(").unwrap();
    assert!(before_dismiss.contains("clearModalInteractiveState(group, nav)"));
    assert!(arguments.trim_start().starts_with("keeping: keeping,"));

    // 4. WindowHost tracks committedScene, rejects exact:new:*, uses exact.window.open, and
    // defers single-window fallback via DispatchQueue.main.async.
    assert!(window.contains("committedScene"));
    assert!(window.contains("NOT (self BEGINSWITH %@)"));
    assert!(window.contains("exact.window.open"));
    assert!(window.contains("DispatchQueue.main.async"));

    // 5. AppDelegate owns exactApp per-instance; SceneDelegate wires restoration & lifecycle.
    assert!(app.contains("private var exactApp: UnsafeMutableRawPointer?"));
    assert!(app.contains("func stateRestorationActivity(for scene: UIScene)"));
    assert!(app.contains("func scene(_ scene: UIScene, continue userActivity: NSUserActivity)"));
    assert!(app.contains("func sceneDidDisconnect(_ scene: UIScene)"));
    assert!(app.contains("func sceneWillEnterForeground(_ scene: UIScene)"));
}

#[test]
fn worker_coretext_measurer_whitespace_enum_matches_kernel_schema() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let schema_text = fs::read_to_string(root.join("kernel/tables/schema.json")).unwrap();
    let schema: serde_json::Value = serde_json::from_str(&schema_text).unwrap();
    let values: Vec<&str> = schema["enums"]["WhiteSpace"]["values"]
        .as_array()
        .expect("WhiteSpace values")
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(values, ["normal", "pre-wrap", "nowrap", "pre-line", "pre"]);

    let swift = include_str!("../worker/CoreTextMeasure.swift");
    let pre_wrap = values.iter().position(|&v| v == "pre-wrap").unwrap();
    let nowrap = values.iter().position(|&v| v == "nowrap").unwrap();
    let pre_line = values.iter().position(|&v| v == "pre-line").unwrap();
    let pre = values.iter().position(|&v| v == "pre").unwrap();
    assert!(swift.contains(&format!("whiteSpacePreWrap: UInt32 = {pre_wrap}")));
    assert!(swift.contains(&format!("whiteSpaceNoWrap: UInt32 = {nowrap}")));
    assert!(swift.contains(&format!("whiteSpacePreLine: UInt32 = {pre_line}")));
    assert!(swift.contains(&format!("whiteSpacePre: UInt32 = {pre}")));
    assert!(
        swift.contains("whitespace == Self.whiteSpacePreWrap || whitespace == Self.whiteSpacePre")
    );
    assert!(swift.contains("let nowrap = paragraph.whitespace == Self.whiteSpaceNoWrap"));
    assert!(swift.contains("let preserveNoWrap = paragraph.whitespace == Self.whiteSpacePre"));
    assert!(!swift.contains("whitespace == 2 || whitespace == 4"));
    assert!(!swift.contains("paragraph.whitespace == 1 ? 1"));
}

fn part<'a>(source: &'a str, from: &str, to: &str) -> &'a str {
    let tail = &source[source.find(from).unwrap()..];
    &tail[..tail.find(to).unwrap()]
}

#[test]
fn apple_ios_host_lifecycle_safety_and_parity_contracts_hold() {
    // 1. RowRasterHost checks traits, draft keys, pending removals and painting.
    let raster = include_str!("../row-raster/RowRasterHost.swift");
    let painter = include_str!("../row-raster/RowRasterPainter.swift");
    let applier = include_str!("../swift/Applier.swift");
    assert!(applier.contains("refreshRowRasterTraits(self)"));
    assert!(raster.contains("static func refreshTraits(_ view: SessionView)"));
    assert!(raster.contains("traits.legibilityWeight.rawValue"));
    assert!(raster.contains("traits.accessibilityContrast.rawValue"));
    assert!(raster.contains("traits.layoutDirection.rawValue"));
    assert!(raster.contains("traits.displayGamut.rawValue"));
    assert!(raster.contains("private static func clampedPixelDimension("));
    assert!(
        raster.contains("pending.captured.subtree.contains(where: { removedSet.contains($0) })")
    );
    assert!(raster.contains("let current = self.inFlightTokens[rowId] === token"));
    assert!(raster.contains("current && !token.isCancelled"));
    assert!(raster.contains("row.owner.matches(rowId, $0)"));
    assert!(raster.contains("self.shelf.envEpoch == expectedEpoch"));
    assert!(raster.contains("private func draftKey(for snap: RowRasterSnapshot) -> RowRasterKey"));
    assert!(painter.contains("case pushClip(rect: CGRect, cornerRadius: CGFloat)"));
    assert!(painter.contains("case 4: dx = 0"));
    assert!(painter.contains("case 4: ctAlign = .left"));

    // 2. GlassHost & Button: solidDirect corners, recycle reparenting, unified ButtonFace config.
    let style = include_str!("../swift/Style.swift");
    let glass = include_str!("../glass/GlassHost.swift");
    let button = include_str!("../swift/Button.swift");
    let button_cfg = include_str!("../glass/ButtonConfiguration.swift");
    assert!(
        style.contains("clipMaterialCornersHook(self, id, r > 0 ? boxEdgeFace(view).layer : nil)")
    );
    assert!(glass.contains("func resetRecycledMaterialView(_ id: UInt32, _ view: UIView)"));
    assert!(glass
        .contains("retire(id, restoringTo: boxEdgeContent(view), on: self, removingNode: false)"));
    assert!(!glass.contains("SceneButton"));
    assert!(
        button.contains("applyButtonFaceOverrides(&config, on: button, face: face, isRtl: isRtl)")
    );
    assert!(button_cfg.contains("func applyButtonFaceOverrides("));

    // 3. TabBarHost handles rebuilds, selection, disabled tabs and multi-column insets.
    let tabs = concat!(
        include_str!("../tabs/TabBarHost.swift"),
        include_str!("../tabs/TabAccessory.swift")
    );
    assert!(tabs.contains("where tbc.tabs[index] is UISearchTab"));
    assert!(tabs.contains("if spec.isSearch && !searchAssigned"));
    // On iOS 18.0–18.3, disabling the last authored tab must leave UIKit’s More item enabled.
    assert!(tabs.contains("items.count < slotControllers.count ? items.dropLast() : items[...]"));
    let (_, legacy_tabs) = tabs
        .split_once("if #unavailable(iOS 18.4), let barItems = authoredItems(in: tbc)")
        .unwrap();
    assert!(legacy_tabs.contains("barItems[idx]?.isEnabled = !spec.disabled"));
    assert!(tabs.contains("view.autoresizingMask = []"));
    assert!(tabs.contains("layer.removeFromSuperlayer()"));
    assert!(tabs.contains("multiColumn = session.splitColumnCount(outletNode) > 1"));
    let fallback = part(tabs, "private func activeContainerController(", "\n  }").trim_end();
    assert!(fallback.contains("if slotControllers.indices.contains(selectedTabIndex)"));
    assert!(fallback.contains("return slotControllers[selectedTabIndex]"));
    assert!(fallback.ends_with("return slotControllers.first"));

    // 4. SceneTextArea: FieldCompletion + FieldKeys support, UIScrollView exclusions, recycle reset.
    let area = include_str!("../swift/TextArea.swift");
    let comp = include_str!("../swift/FieldCompletion.swift");
    let apply = include_str!("../swift/ApplierApply.swift");
    let viewport = include_str!("../swift/Viewport.swift");
    assert!(area.contains("func textInputResetRecycled()"));
    assert!(area.contains("contentOffset = .zero"));
    assert!(include_str!("../keyboard/FieldKeys.swift").contains("any TextInputView"));
    assert!(comp.contains("func fieldCompletion(_ field: any TextInputView"));
    let extents = include_str!("../scroll/ScrollExtents.swift");
    let port = part(extents, "func scrollPort(", "\n  }");
    assert!(port.contains(
        "guard let scroll = view as? UIScrollView, !(scroll is UITextView) else { return nil }"
    ));
    for (source, view) in [
        (extents, "views[UInt32(at)]"),
        (extents, "views[extent.node]"),
        (apply, "previousParent"),
        (apply, "mountedTarget"),
    ] {
        let cast = format!("{view} as? UIScrollView");
        assert!(!source.contains(&cast), "{cast}");
        assert!(source.contains(&format!("scrollPort({view})")), "{view}");
    }
    assert!(viewport.contains(
        "guard let scroll = views[id] as? UIScrollView, !(scroll is UITextView) else { return }"
    ));

    // 5. WindowHost: never uses withContiguousStorageIfAvailable on bridged Strings.
    let window = include_str!("../swift/WindowHost.swift");
    assert!(!window.contains("withContiguousStorageIfAvailable"));
    assert!(window.contains("origin.withUTF8"));
    assert!(window.contains("copy.withUTF8"));

    // 6. AccountOriginHost & Hooks: main queue observers and no baseAddress! force-unwrap.
    let apple_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let read = |path: &str| fs::read_to_string(apple_dir.join(path)).unwrap();
    assert!(!read("account-origin/swift/AccountOriginHost.swift").contains("queue: nil"));
    assert!(!read("account-origin/swift/Hooks.swift").contains("baseAddress!"));

    // 7. WorldAudio: no DispatchQueue.main.async in RT callback; lock-serialized configure & release.
    let audio = read("world/swift/WorldAudio.swift");
    assert!(!audio.contains("DispatchQueue.main.async"));
    assert!(audio.contains("final class AudioMismatchSignal"));
    assert!(audio.contains("func configureAndReplaceEngine("));

    // 8. DeliveryHost: locked FileHandle close & close() cancellation propagation.
    let delivery = read("delivery/swift/DeliveryHost.swift");
    assert!(delivery.contains("final class DeliveryCancelGate"));
    assert!(delivery.contains("private func closeSinkLocked()"));
    assert!(delivery.contains("cancelGate.cancelAll()"));

    // 9. Check vector scrubbing, cache keys and state reset on reuse.
    let glyph = include_str!("../swift/GlyphTextView.swift");
    let vec_host = read("vectors/Host.swift");
    let vec_view = read("vectors/swift/VectorView.swift");
    let recycle = include_str!("../swift/RowRecycle.swift");
    assert!(glyph.contains("wireString = \"\""));
    assert!(!vec_host.contains("wire.hashValue"));
    assert!(vec_host.contains("var interactiveScrub = false"));
    assert!(vec_view.contains("private var scrubRecognizer: UIPanGestureRecognizer?"));
    assert!(recycle.contains("label.numberOfLines, label.lineBreakMode, label.textAlignment"));
    assert!(recycle.contains("var colour = UIColor.label"));
    assert!(recycle.contains("if label.textColor != colour { label.textColor = colour }"));
    assert!(recycle.contains("layer.maskedCorners = ["));
    assert!(button.contains("button.slop = .zero"));

    // 10. ImageLoader, ImageView, ImageDecodeScheduler, ImageDiskCache, VideoView, Wake.
    let loader = include_str!("../swift/ImageLoader.swift");
    let img_view = include_str!("../swift/ImageView.swift");
    let sched = include_str!("../image-pipeline/ImageDecodeScheduler.swift");
    let disk = include_str!("../image-pipeline/ImageDiskCache.swift");
    let video = include_str!("../video/VideoView.swift");
    let wake = include_str!("../swift/Wake.swift");
    assert!(sched.contains("scheduler.updatePriority(jobId, to: nextPriority)"));
    assert!(loader.contains("let traits = UITraitCollection.current"));
    assert!(loader.contains("compatibleWith: traits"));
    assert!(img_view.contains("if Thread.isMainThread { cancel() }"));
    assert!(!disk.contains("pixels.width / scale"));
    assert!(disk.contains("let safeScale = (scale.isFinite && scale > 0) ? scale : 1.0"));
    assert!(video.contains("hasClipRect: Bool = false"));
    assert!(wake.contains("private func clampedUptimeNanoseconds("));
    assert!(wake.contains("private func clampedLeewayMicroseconds("));

    // 11. Chrome, Navigation, Carrier, Dialogs.
    let chrome = include_str!("../swift/Chrome.swift");
    let nav = include_str!("../swift/Navigation.swift");
    let carrier = include_str!("../transport/Carrier.swift");
    let dialogs = include_str!("../swift/Dialogs.swift");
    let alerts = include_str!("../swift/AlertUpdate.swift");
    assert!(chrome.contains("weak var controller: UIViewController?"));
    assert!(chrome.contains("func prune(liveControllers:"));
    assert!(chrome.contains("hidesBackButton = bound != nil"));
    assert!(chrome.contains("leftItemsSupplementBackButton = bound == nil && !items.isEmpty"));
    assert!(nav.contains("modalEntryGroups().first(where: { $0.group == entry.modal_group })"));
    assert!(carrier.contains("guard let status = UInt16(exactly: response.statusCode) else"));
    assert!(!carrier.contains("exact_carrier_response(UInt16(response.statusCode))"));
    assert!(!alerts.contains("UIAlertAction.Style(rawValue: Int(part.style))!"));
    assert!(alerts.contains("UIAlertAction.Style(rawValue: Int(part.style)) ?? .default"));
    let dismiss = part(dialogs, "private func dismiss(", "let visibleView =");
    let (_, body) = dismiss
        .split_once("|| dismissing != nil")
        .expect("LLP 1172.007 E6 requires waiting for UIKit to finish dismissal");
    assert!(body.contains("dismissing?.transitionCoordinator"));
    let defers = |s: &str| {
        let code = s.lines().map(|line| line.split("//").next().unwrap());
        let mut words = code.flat_map(str::split_whitespace);
        words.any(|word| word == "return")
            && words.collect::<String>().replace(",)", ")") == "waitAndRetry(coordinator)}"
    };
    assert!(defers(body));
    assert!(defers("return waitAndRetry(\n  coordinator,\n)\n\n}"));
    assert!(!defers("waitAndRetry(coordinator)\n}"));
    assert!(!defers("// return waitAndRetry(coordinator)\n}"));
    assert!(!defers(
        "waitAndRetry(coordinator)  // return waitAndRetry(coordinator)\n}"
    ));
    assert!(applier.contains(
        "alongsideTransition: nil, completion: { _ in DispatchQueue.main.async { retry() } }"
    ));
}

#[cfg(target_os = "macos")]
#[test]
fn scene_activity_preserves_url_components_and_window_precedence() {
    let delegate = include_str!("../swift/App.swift");
    let window = include_str!("../swift/WindowHost.swift");
    let app = |from, to| part(delegate, from, to);
    let method = |source, from| part(source, from, "\n  }").to_owned() + "\n  }";
    let fields = app("private var nextSessionId", "func sharedExactApp");
    let scene = app("willConnectTo session:", "prepareAppTransport(");
    let connect = scene.split_once('{').unwrap().1;
    let fallback = app("private func supportsWindowRestoration", "\n");
    let record = include_str!("../restoration/SceneRecord.swift");
    let support = part(record, "func supportsWindowRestoration", "\n");
    let export = method(record, "static func export(");
    let restore = method(record, "static func restore(");
    let canvas = include_str!("../restoration/CanvasLaunch.swift");
    let launch = app("launchWhenMounted(self, session)", "#endif");
    let applier = include_str!("../swift/Applier.swift");
    let mounted = part(
        applier,
        "let raw = try makeMountedCanvasSession()",
        "} catch",
    );
    assert!(mounted
        .split_once("session = raw")
        .unwrap()
        .1
        .contains("resumeCanvasLaunch(self)"));
    let probe = r#"
import Foundation
SPOTLIGHT
let savedID = "a:7/notes?x=%20#café"
var selections: [String] = []
func appSpotlightRoute(_ id: String) -> String {
  selections.append(id)
  if id == "external" { return "//example.org" }
  return id == savedID ? "/article/7" : "/"
}
func selection(_ value: Any) -> NSUserActivity {
  let item = NSUserActivity(activityType: CSSearchableItemActionType)
  item.userInfo = [CSSearchableItemActivityIdentifier: value]
  return item
}
var cli: String?
func argument(_ name: String) -> String? { name == "--url" ? cli : nil }
final class AppDelegate {
  FIELDS
}
final class UIApplication {
  static let shared = UIApplication()
  var delegate: Any? = AppDelegate()
  let connectedScenes = [1]
}
class UIViewController {}
class UIView {}
MOUNT_FALLBACK
RESUME_FALLBACK
CANVAS
func readyForClicks(_: SessionView) {}
FALLBACK
SUPPORT
struct UIWindowScene {}
typealias UIScene = UIWindowScene
func makeWindowScreen(_ scene: UIWindowScene) -> ScreenController { ScreenController() }
struct Context: Hashable { let url: URL }
typealias UIOpenURLContext = Context
struct Options { let userActivities: [NSUserActivity]; let urlContexts: [Context]; let row: String? }
func reminderLocation(_: UIWindowScene, _: Options) -> String? { nil }
func quickActionLocation(_: ScreenController, _ options: Options) -> String? { options.row }
struct Session { let stateRestorationActivity: NSUserActivity? }
func freshWindowLocation(_ controller: ScreenController) -> String { "/gallery?x=1#top" }
final class ScreenController: UIViewController {
  var location = ""
  var rootedLaunch = false
  var isPrimaryScene = false
  var restorationActivity: NSUserActivity?
  var sessions: [SessionView] = []
  var soleSession: SessionView? { sessions.count == 1 ? sessions.first : nil }
  var opened: [String] = []
  PRESS_ROUTE
  func handled(_ route: String) { opened.append(route) }
  @MainActor func mount(_ session: SessionView, _ i: Int, _ location: String) {
    LAUNCH
  }
}
struct Window { let rootViewController: UIViewController? }
final class SessionView: UIView {
  var opened: [String] = []
  func open(_: String) {}
  func open(_ location: String, launching: Bool) {
    precondition(launching && session != nil)
    opened.append(location)
  }
  func restoreWindowActivity(_ activity: NSUserActivity) -> Bool {
    precondition(opened == ["/"])
    let accepted = SceneRecord.restore(self, activity)
    precondition(accepted)
    return accepted
  }
  var takes = 0
  func take() { takes += 1 }
  func sessionError() -> String { "wrong record" }
  init(window: Window?, session: UnsafePointer<UInt8>?) {
    self.window = window
    self.session = session
  }
  let window: Window?
  var session: UnsafePointer<UInt8>?
  func syncWindowAuthFence() {}
  func isWindowAtURL(_ path: String) -> Bool { false }
  func exportWindowRestorationActivity() -> NSUserActivity? {
    SceneRecord.export(self)
  }
}
enum SceneRecord {
  static func exact_session_export_nav(_ ptr: UnsafePointer<UInt8>, _ count: inout Int) -> UnsafePointer<UInt8>? {
    count = 1
    return ptr
  }
  static func exact_session_restore_nav(
    _ session: UnsafePointer<UInt8>, _ bytes: UnsafePointer<UInt8>?, _ count: Int
  ) -> Bool {
    count == 1 && bytes?.pointee == session.pointee
  }
  EXPORT
  RESTORE
}
struct WindowHost {
  OPENING
}
@MainActor struct Scene {
  var window: Window?
  CONTINUE
  PRESS_URL
  SAVE
  func sceneLocation(_ controller: ScreenController, _ raw: String, _ count: Int) -> String? {
    count > 1 || raw.hasPrefix("callback:") ? nil : raw
  }
  func connect(_ urls: [String] = [], _ activity: NSUserActivity? = nil,
               other: NSUserActivity? = nil,
               saved: NSUserActivity? = NSUserActivity(activityType: "saved"),
               row: String? = nil,
               at expected: String = "exact3:///", restore: Bool = true,
               check: (ScreenController) -> Void = { _ in }) {
    let scene: Any = UIWindowScene()
    let session = Session(stateRestorationActivity: saved)
    let options = Options(userActivities: [activity, other].compactMap { $0 },
                          urlContexts: urls.map { Context(url: URL(string: $0)!) }, row: row)
    CONNECT
    precondition(controller.location == expected, "expected \(expected), got \(controller.location)")
    let delegate = Scene(window: Window(rootViewController: controller))
    let pending = restore ? saved : nil
    precondition(delegate.stateRestorationActivity(for: scene) === pending, "save before first layout")
    precondition(controller.restorationActivity === pending, "save consumed the pending activity")
    check(controller)
  }
  METHOD
  func check() {
    let opening = WindowHost().openingActivity(
      "/draft/1", webURL: URL(string: "https://example.org/draft/1"), reuse: true, epoch: 7)
    precondition(!opening.isEligibleForHandoff, "window opening must stay local")
    precondition(activityLocation(opening) == "/draft/1")
    let activity = NSUserActivity(activityType: NSUserActivityTypeBrowsingWeb)
    precondition(activityLocation(activity) == nil)
    for suffix in ["/a%20b/%3F%23/%2F/?q=a%2Bb%20c#part%202", "?x=1&x=2#top", ""] {
      let address = "https://example.org" + suffix
      activity.webpageURL = URL(string: address)
      precondition(activityLocation(activity) == address, "expected \(address)")
    }
    activity.userInfo = ["exactUrl": "/window?x=2#state"]
    precondition(activityLocation(activity) == "/window?x=2#state")
    cli = "exact3:///cli"
    UIApplication.shared.delegate = AppDelegate()
    connect(["exact3:///context"], activity, at: "exact3:///context", restore: false)
    func roundTrip(_ screen: ScreenController, rooted: Bool) {
      precondition(screen.rootedLaunch == rooted)
      let delegate = Scene(window: Window(rootViewController: screen))
      let scene = UIWindowScene()
      screen.restorationActivity = nil
      screen.sessions = [SessionView(window: nil, session: nil)]
      precondition(delegate.stateRestorationActivity(for: scene) == nil, "session declined export")
      let saved = withUnsafePointer(to: UInt8(7)) {
        screen.sessions = [SessionView(window: delegate.window, session: $0)]
        defer { screen.sessions = [] }
        return delegate.stateRestorationActivity(for: scene)!
      }
      withUnsafePointer(to: UInt8(7)) { pointer in
        for delayed in [true, false] {
          let view = SessionView(window: nil, session: delayed ? nil : pointer)
          screen.sessions = [view]
          screen.restorationActivity = saved
          screen.mount(view, 0, "/")
          if delayed {
            precondition(delegate.stateRestorationActivity(for: scene) === saved)
            view.session = pointer
            resumeCanvasLaunch(view)
          }
          resumeCanvasLaunch(view)
          precondition(screen.restorationActivity == nil)
          precondition(view.opened == ["/"] && view.takes == 1)
          screen.sessions = []
        }
        let view = SessionView(window: nil, session: pointer)
        let corrupt = NSUserActivity(activityType: saved.activityType)
        corrupt.userInfo = ["nav": Data([8])]
        precondition(!SceneRecord.restore(view, corrupt) && view.takes == 0)
      }
      precondition(!saved.isEligibleForHandoff)
      precondition(saved.requiredUserInfoKeys == ["nav", "rooted"])
      connect(saved: saved) {
        precondition($0.rootedLaunch == rooted)
        precondition($0.isPrimaryScene != rooted)
      }
      if rooted {
        connect(["exact3:///"], saved: saved, restore: false) { precondition(!$0.rootedLaunch) }
      }
    }
    connect { roundTrip($0, rooted: false) }
    connect([], activity, at: "/window?x=2#state", restore: false) { roundTrip($0, rooted: true) }
    activity.userInfo = nil
    connect([], activity, at: "https://example.org", restore: false)
    connect(row: "/review", at: "/review", restore: false)
    connect(["callback:///done"])
    connect(["exact3:///a", "exact3:///b"])
    UIApplication.shared.delegate = AppDelegate()
    connect(at: "exact3:///cli", restore: false)
    connect()
    cli = "exact3:///"
    UIApplication.shared.delegate = AppDelegate()
    connect(restore: false)
    connect()
    cli = ""
    UIApplication.shared.delegate = AppDelegate()
    connect()
    connect(saved: nil, at: "/gallery?x=1#top")
    connect(["exact3:///"], saved: nil)
    connect(["callback:///done"], saved: nil)
    connect(["exact3:///context"], selection(savedID), at: "exact3:///context", restore: false)
    connect([], selection(42))
    connect([], selection(""))
    precondition(selections.isEmpty)
    let invalid = selection("external")
    invalid.webpageURL = URL(string: "https://example.org/bypass")
    connect([], invalid)
    activity.userInfo = ["exactUrl": "/window"]
    connect([], activity, other: selection(savedID), at: "/article/7", restore: false) { screen in
      precondition(!screen.rootedLaunch)
      let delegate = Scene(window: Window(rootViewController: screen))
      screen.sessions = [SessionView(window: nil, session: nil)]
      delegate.scene(UIWindowScene(), continue: selection("deleted"))
      delegate.scene(UIWindowScene(), continue: selection(savedID))
      delegate.scene(UIWindowScene(), continue: invalid)
      precondition(screen.opened == ["/", "/article/7"])
    }
    // Each press reaches a window that connected without an address and has no page yet.
    let page = NSUserActivity(activityType: NSUserActivityTypeBrowsingWeb)
    page.webpageURL = URL(string: "https://example.org/teal")
    let rooted = NSUserActivity(activityType: "saved")
    rooted.userInfo = ["rooted": true]
    let link = Set([Context(url: URL(string: "exact3:///teal")!)])
    let presses: [(String, (Scene) -> Void)] = [
      ("exact3:///teal", { $0.scene(UIWindowScene(), openURLContexts: link) }),
      ("https://example.org/teal", { $0.scene(UIWindowScene(), continue: page) }),
      ("/article/7", { $0.scene(UIWindowScene(), continue: selection(savedID)) }),
    ]
    for (address, press) in presses {
      connect(saved: rooted) { screen in
        press(Scene(window: Window(rootViewController: screen)))
        precondition(screen.location == address, "\(address) opened \(screen.location)")
        precondition(screen.restorationActivity == nil, "\(address) waits behind the saved page")
        precondition(!screen.rootedLaunch && screen.opened.isEmpty)
      }
    }
    precondition(selections == ["external", savedID, "deleted", savedID, "external", savedID])
  }
}
MainActor.assumeIsolated { Scene().check() }
precondition(!supportsWindowRestoration(UIViewController()))
"#;
    let probe = probe
        .replace(
            "SPOTLIGHT",
            &format!(
                "{}\n{}",
                include_str!("../spotlight/Spotlight.swift"),
                include_str!("../spotlight/SceneSpotlight.swift")
            ),
        )
        .replace(
            "CONTINUE",
            &method(delegate, "func scene(_ scene: UIScene, continue"),
        )
        .replace(
            "PRESS_URL",
            &method(delegate, "func scene(_ scene: UIScene, openURLContexts"),
        )
        .replace(
            "PRESS_ROUTE",
            &method(delegate, "func open(_ location: String)"),
        )
        .replace("METHOD", &method(delegate, "private func activityLocation"))
        .replace("SAVE", &method(delegate, "func stateRestorationActivity"))
        .replace("FIELDS", fields)
        .replace("SUPPORT", support)
        .replace("OPENING", &method(window, "func openingActivity"))
        .replace("EXPORT", &export)
        .replace("RESTORE", &restore)
        .replace("CANVAS", canvas.trim_start_matches("import UIKit"))
        .replace(
            "MOUNT_FALLBACK",
            app(
                "@MainActor @inline(__always) private func launchWhenMounted",
                "@MainActor private func readyForClicks",
            ),
        )
        .replace(
            "RESUME_FALLBACK",
            part(applier, "@MainActor private func resumeCanvasLaunch", "\n"),
        )
        .replace("LAUNCH", launch)
        .replace("FALLBACK", fallback)
        .replace("CONNECT", connect);
    let result = std::process::Command::new("xcrun")
        .args(["swift", "-e", &probe])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn page_focus_does_not_infer_a_bar_button_from_screen_coordinates() {
    let focus = include_str!("../accessibility/AccessFocus.swift");
    let chrome = include_str!("../swift/Chrome.swift");
    assert!(!focus.contains("projectedBarItems"));
    assert!(!chrome.contains("element.accessibilityFrame"));
}

#[test]
fn activity_observation_follows_the_session() {
    let applier = include_str!("../swift/Applier.swift");
    for start in [
        "(session, committed) = (raw, true)",
        "let raw = try makeMountedCanvasSession()",
    ] {
        assert!(part(applier, start, "attachRangeReader").contains("followActivities(self)"));
    }
    assert!(part(applier, "func dispose() {", "\n  }").contains("closeActivities(self)"));
    let take = include_str!("../swift/ApplierTake.swift");
    assert!(part(take, "func take(resizingDialog:", "\n  }").contains("sendActivities(self)"));
    let bridge = include_str!("../activities/Activities.swift");
    assert!(part(bridge, "func closeActivities(", "\n}").contains("live.dispose()"));
    let cancel = part(bridge, "func dispose() {", "\n  }");
    assert!(cancel.contains("for task in following { task.cancel() }"));
    assert!(cancel.contains("for tasks in followed.values { for task in tasks { task.cancel() } }"));
    let start = part(bridge, "private func start(", "\n  }");
    assert!(start.contains("pushed.contains(entry.kind) ? .token : nil"));
    assert!(start.contains("pushType: pushType"));
    let follow = part(bridge, "private func follow(", "\n  }");
    let pushed = part(
        follow,
        "if pushed.contains(activity.attributes.kind)",
        "\n    }",
    );
    assert!(pushed.contains("followed[activity.id]?.append("));
    assert!(pushed.contains("activity.pushTokenUpdates"));
    let row = part(bridge, "private func row(", "\n  }");
    assert!(row.contains("!status.finished"));
    assert!(row.contains("tokens[activity.id] ?? activity.pushToken"));
}

#[test]
fn swift_reads_sparse_tables_only_through_accessors() {
    fn reads(source: &str, name: &str) -> bool {
        source.match_indices(name).any(|(at, _)| {
            let rest = &source[at + name.len()..];
            !rest.starts_with(|c: char| c.is_alphanumeric() || c == '_')
        })
    }
    assert!(reads("scene.row(id, .suggestion)", ".suggestion"));
    assert!(!reads("field.suggestionsTable", ".suggestion"));
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../../scene/tables/scene.json")).unwrap();
    let names: Vec<_> = schema["tables"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["sparse_extension"] == true)
        .map(|row| format!(".{}", row["name"].as_str().unwrap().to_lowercase()))
        .collect();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut paths = Vec::new();
    sources(root, &mut paths);
    sources(&root.join("../host/macos"), &mut paths);
    for path in paths.iter().filter(|p| p.extension().unwrap() == "swift") {
        let source = fs::read_to_string(path).unwrap();
        for name in &names {
            assert!(
                !reads(&source, name),
                "{} reads {name} by number",
                path.display()
            );
        }
    }
}

#[test]
fn reader_restoration_checks_the_fence_and_waits_for_placement() {
    let app = include_str!("../swift/App.swift");
    let host = include_str!("../restoration/RestoringWindowHost.swift");
    let take = include_str!("../swift/ApplierTake.swift");
    let ordered = |source: &str, steps: &[&str]| {
        let mut rest = source;
        for step in steps {
            rest = rest
                .split_once(step)
                .unwrap_or_else(|| panic!("missing or early {step}"))
                .1;
        }
    };
    ordered(
        part(
            app,
            "func sceneWillEnterForeground",
            "func sceneDidDisconnect",
        ),
        &["syncWindowAuthFence()", "resumeRestoration(screen, scene)"],
    );
    ordered(
        host,
        &[
            "guard super.restoreActivity(view, activity)",
            "interval.prepareForReturn()",
            "screen.restorationActivity != nil",
            "screen.view.layoutIfNeeded()",
            "syncWindowAuthFence()",
            "host.interval.enter(",
            "exact_session_restoration_ticket(session)",
            "scene.extendStateRestoration()",
            "scene.completeStateRestoration()",
        ],
    );
    ordered(
        take,
        &[
            "guard let raw = taken else",
            "settleRestoration(self)",
            "try apply(revision)",
            "refuse(message)",
            "if retry",
            "else {",
            "settleRestoration(self)",
            "self.layoutIfNeeded()",
            "applyListPlacementsHook(self)",
            "self.acknowledgement = nil",
            "if !tookOwnerLayout && !flushedButtonFaces",
            "else if self.acknowledgement == nil",
            "settleRestoration(self)",
        ],
    );
}
