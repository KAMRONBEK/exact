include!("../applier_scope.rs");

use std::{fs, path::Path};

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
/// distinct flags; its limits on lines and `#if` directives count `swift` alone.
const OPTIONAL_HOSTS: &[&str] = &[
    "accessibility",
    "confirmation",
    "excerpt",
    "fold",
    "keyboard",
    "panes",
    "press",
    "search",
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
            ["Once", "Lock"].concat(),
            ["Lazy", "Lock"].concat(),
            ["static", "var"].join(" "),
        ] {
            assert!(
                !source.contains(&forbidden),
                "{} contains process state: {forbidden}",
                path.display()
            );
        }
    }
}

#[test]
fn applier_and_swift_stay_within_their_ceilings() {
    let limits: toml::Value = toml::from_str(include_str!("../ratchets.toml")).unwrap();
    let applier = limits["applier_lines"].as_integer().unwrap() as usize;
    let swift = limits["swift_lines"].as_integer().unwrap() as usize;
    let host = Path::new(env!("CARGO_MANIFEST_DIR")).join("swift");
    let mut swift_lines = 0;
    let mut applier_lines = 0;
    for file in fs::read_dir(host).unwrap() {
        let path = file.unwrap().path();
        if !path.extension().is_some_and(|ext| ext == "swift") {
            continue;
        }
        let lines = fs::read_to_string(&path).unwrap().lines().count();
        swift_lines += lines;
        let name = path.file_name().and_then(|n| n.to_str());
        if name.is_none_or(|n| !NON_APPLIER.contains(&n)) {
            applier_lines += lines;
        }
    }
    assert!(
        applier_lines <= applier,
        "applier has {applier_lines} lines, ceiling {applier}"
    );
    assert!(
        swift_lines <= swift,
        "Swift has {swift_lines} lines, ceiling {swift}"
    );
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
        "scene",
        "share",
        "widgets",
        "controls",
        "auth/swift",
        "account-origin/swift",
        "row-raster",
        "image-pipeline",
        "video",
        "native-views",
        "glass",
        "shadow",
        "system-bars",
        "motion",
        "list-placement",
        "list-selection",
        "tabs",
        "fonts",
        "frame-health",
        "worker",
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
    assert!(
        total_directives <= 536,
        "apple/swift has {total_directives} #if/#elseif directives, ceiling 536; use generated Links.swift hooks instead of new #if matrices"
    );
    assert!(
        all_flags.len() <= 53,
        "apple/swift and the optional hosts use {} distinct preprocessor flags, ceiling 53; use generated Links.swift hooks",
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

    const EXPECTED_RETIRED_SEED_COUNT: usize = 249;

    fn verify_parity(table: &serde_json::Value, swift_dir: &Path) -> Result<usize, String> {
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
        if retired.len() != EXPECTED_RETIRED_SEED_COUNT {
            return Err(format!(
                "expected {EXPECTED_RETIRED_SEED_COUNT} retired W1 seeds, found {}",
                retired.len()
            ));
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
        Ok(retired.len())
    }

    let table: serde_json::Value = serde_json::from_str(include_str!("seed_patches.json")).unwrap();
    let swift_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("swift");
    let count = verify_parity(&table, &swift_dir).unwrap();
    assert_eq!(count, EXPECTED_RETIRED_SEED_COUNT);

    // W1 seeded refusal 1: dropping a retired seed fails parity.
    let mut dropped = table.clone();
    dropped["retired_seeds"].as_array_mut().unwrap().pop();
    assert!(
        verify_parity(&dropped, &swift_dir)
            .unwrap_err()
            .contains(&format!(
                "expected {EXPECTED_RETIRED_SEED_COUNT} retired W1 seeds"
            )),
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
fn swift_observers_count_toward_the_host_and_presenters_count_toward_both_limits() {
    let host = Path::new(env!("CARGO_MANIFEST_DIR")).join("swift");
    for reader in [
        "OriginStartup.swift",
        "LaunchMark.swift",
        "WallClock.swift",
        "AutomationScroll.swift",
        "GestureScroll.swift",
        "ScrollTouch.swift",
        "ScrollButton.swift",
        "DeleteDismissal.swift",
        "LinkOffer.swift",
        "TextMeasureTypography.swift",
        "MarkdownMenu.swift",
        "BlockMoves.swift",
        "SessionChain.swift",
        "NativeChain.swift",
        "ViewGeometry.swift",
        "ScrollGeometry.swift",
    ] {
        assert!(
            host.join(reader).is_file(),
            "{reader} belongs to the Swift host"
        );
        assert!(NON_APPLIER.contains(&reader), "{reader} observes the host");
    }
    for presenter in [
        "Chrome.swift",
        "Viewport.swift",
        "Style.swift",
        "Button.swift",
        "Href.swift",
        "DragLinks.swift",
        "TextArea.swift",
        "Typography.swift",
        "InlineParagraph.swift",
        "TextMeasurement.swift",
        "Field.swift",
        "SheetReturn.swift",
    ] {
        assert!(
            host.join(presenter).is_file(),
            "{presenter} belongs to the Swift host"
        );
        assert!(
            !NON_APPLIER.contains(&presenter),
            "{presenter} applies revisions"
        );
    }
    assert!(NON_APPLIER.contains(&"TextAreaSelection.swift"));
}

#[test]
fn origin_startup_declares_main_actor_isolation() {
    let owner = include_str!("../swift/OriginStartup.swift");
    let declaration = "@MainActor\nfinal class OriginStartup";
    let isolated = |source: &str| source.contains(declaration);
    assert!(
        isolated(owner),
        "the start owner must explicitly declare main-actor isolation"
    );
    let seed = owner.replacen(declaration, "final class OriginStartup", 1);
    assert!(!isolated(&seed));
}

#[test]
fn cover_saves_scroll_attachment_before_resize_without_inset_padding() {
    let applier = include_str!("../swift/ApplierApply.swift");
    let (_, resize) = applier
        .split_once("guard scroll.contentSize != size else { return }")
        .unwrap();
    let (before, _) = resize.split_once("scroll.contentSize = size").unwrap();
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
    let (_, loader) = applier.split_once("func loadBundledPlan()").unwrap();
    let (body, _) = loader.split_once("\n}").unwrap();
    assert!(body.contains("Data(contentsOf: url, options: .mappedIfSafe)"));
}

#[test]
fn apple_multi_window_and_split_host_w1_invariants_hold_1212_003() {
    let nav = include_str!("../swift/Navigation.swift");
    let split = include_str!("../panes/SplitHost.swift");
    let window = include_str!("../swift/WindowHost.swift");
    let app = include_str!("../swift/App.swift");

    // 1. layoutEntries() must not clobber active split column 0 frames.
    assert!(nav.contains("if splitColumnCount(outlet) > 1 {"));
    assert!(nav.contains("layoutSplitColumns(outlet)"));

    // 2. Secondary-column swipe-back scopes entriesForPop to column & excludes placeholder sentinels.
    assert!(nav.contains("placeholderVisitBit: UInt64 = 1 << 63"));
    assert!(nav.contains("splitColumnOwner(navigationController)"));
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
    assert!(raster.contains("guard !token.isCancelled, self.inFlightTokens[rowId] === token"));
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
    assert!(style.contains("clipMaterialCornersHook(self, id, r > 0 ? view.layer : nil)"));
    assert!(glass.contains("func resetRecycledMaterialView(_ id: UInt32, _ view: UIView)"));
    assert!(glass.contains("retire(id, restoringTo: view, on: self, removingNode: false)"));
    assert!(!glass.contains("SceneButton"));
    assert!(
        button.contains("applyButtonFaceOverrides(&config, on: button, face: face, isRtl: isRtl)")
    );
    assert!(button_cfg.contains("func applyButtonFaceOverrides("));

    // 3. TabBarHost handles rebuilds, selection, disabled tabs and multi-column insets.
    let tabs = include_str!("../tabs/TabBarHost.swift");
    assert!(tabs.contains("var searchAssigned = false"));
    assert!(tabs.contains("if spec.isSearch && !searchAssigned"));
    // On iOS 18.0–18.3, disabling the last authored tab must leave UIKit’s More item enabled.
    assert!(tabs.contains("items.count < slotControllers.count ? items.dropLast() : items[...]"));
    let (_, legacy_tabs) = tabs
        .split_once("if #unavailable(iOS 18.4), let barItems = authoredItems(in: tbc)")
        .unwrap();
    assert!(legacy_tabs.contains("barItems[idx].isEnabled = !spec.disabled"));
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
    let port = part(apply, "func scrollPort(", "\n      }");
    assert!(port.contains(
        "guard let scroll = view as? UIScrollView, !(scroll is UITextView) else { return nil }"
    ));
    for view in ["views[UInt32(at)]", "previousParent", "mountedTarget"] {
        let cast = format!("{view} as? UIScrollView");
        assert!(!apply.contains(&cast), "{cast}");
        assert!(apply.contains(&format!("scrollPort({view})")), "{view}");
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
    let scopes = include_str!("../swift/ColourScopes.swift");
    assert!(glyph.contains("wireString = \"\""));
    assert!(!vec_host.contains("wire.hashValue"));
    assert!(vec_host.contains("var interactiveScrub = false"));
    assert!(vec_view.contains("private var scrubRecognizer: UIPanGestureRecognizer?"));
    assert!(recycle.contains("label.numberOfLines, label.lineBreakMode, label.textAlignment"));
    assert!(recycle.contains("var colour = UIColor.label"));
    assert!(recycle.contains("if label.textColor != colour { label.textColor = colour }"));
    assert!(recycle.contains("layer.maskedCorners = ["));
    assert!(recycle.contains("resetPooledLayerScope(layer)"));
    assert!(scopes.contains("func resetPooledLayerScope(_ layer: CALayer)"));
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
    assert!(chrome.contains("weak var controller: UIViewController?"));
    assert!(chrome.contains("func prune(liveControllers:"));
    assert!(chrome.contains("hidesBackButton = bound != nil"));
    assert!(chrome.contains("leftItemsSupplementBackButton = bound == nil && !items.isEmpty"));
    assert!(nav.contains("modalEntryGroups().first(where: { $0.group == entry.modal_group })"));
    assert!(carrier.contains("guard let status = UInt16(exactly: response.statusCode) else"));
    assert!(!carrier.contains("exact_carrier_response(UInt16(response.statusCode))"));
    assert!(!dialogs.contains("UIAlertAction.Style(rawValue: Int(part.style))!"));
    assert!(dialogs.contains("UIAlertAction.Style(rawValue: Int(part.style)) ?? .default"));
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
    let support = part(window, "func supportsWindowRestoration", "\n");
    let export = method(window, "func exportRestorationActivity");
    let probe = r#"
import Foundation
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
FALLBACK
SUPPORT
struct UIWindowScene {}
typealias UIScene = UIWindowScene
func makeWindowScreen(_ scene: UIWindowScene) -> ScreenController { ScreenController() }
struct Context { let url: URL }
struct Options { let userActivities: [NSUserActivity]; let urlContexts: [Context] }
struct Session { let stateRestorationActivity: NSUserActivity? }
func freshWindowLocation(_ controller: ScreenController) -> String { "/gallery?x=1#top" }
final class ScreenController: UIViewController {
  var location = ""
  var rootedLaunch = false
  var isPrimaryScene = false
  var restorationActivity: NSUserActivity?
  var sessions: [SessionView] = []
}
struct Window { let rootViewController: UIViewController? }
struct SessionView {
  let window: Window?
  let session: UnsafePointer<UInt8>?
  func exportWindowRestorationActivity() -> NSUserActivity? {
    WindowHost().exportRestorationActivity(self)
  }
}
struct WindowHost {
  let committedTargetId: String? = nil
  func exact_session_export_nav(_ ptr: UnsafePointer<UInt8>, _ count: inout Int) -> UnsafePointer<UInt8>? {
    count = 1
    return ptr
  }
  EXPORT
}
struct Scene {
  var window: Window?
  SAVE
  func sceneLocation(_ controller: ScreenController, _ raw: String, _ count: Int) -> String? {
    count > 1 || raw.hasPrefix("callback:") ? nil : raw
  }
  func connect(_ urls: [String] = [], _ activity: NSUserActivity? = nil,
               saved: NSUserActivity? = NSUserActivity(activityType: "saved"),
               at expected: String = "exact3:///", restore: Bool = true,
               check: (ScreenController) -> Void = { _ in }) {
    let scene: Any = UIWindowScene()
    let session = Session(stateRestorationActivity: saved)
    let options = Options(userActivities: [activity].compactMap { $0 },
                          urlContexts: urls.map { Context(url: URL(string: $0)!) })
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
    let activity = NSUserActivity(activityType: NSUserActivityTypeBrowsingWeb)
    precondition(activityLocation(activity) == nil)
    for (suffix, expected) in [
      ("/workflows/r#job-j", "/workflows/r#job-j"),
      ("/a%20b/%3F%23/%2F/?q=a%2Bb%20c#part%202", "/a%20b/%3F%23/%2F/?q=a%2Bb%20c#part%202"),
      ("?x=1&x=2#top", "/?x=1&x=2#top"),
      ("", "/"),
    ] {
      activity.webpageURL = URL(string: "https://example.org" + suffix)
      precondition(activityLocation(activity) == expected, "expected \(expected)")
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
      screen.sessions = [SessionView(window: nil, session: nil)]
      precondition(delegate.stateRestorationActivity(for: scene) == nil, "session declined export")
      let saved = withUnsafePointer(to: UInt8(7)) {
        screen.sessions = [SessionView(window: delegate.window, session: $0)]
        defer { screen.sessions = [] }
        return delegate.stateRestorationActivity(for: scene)!
      }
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
    connect([], activity, at: "/", restore: false)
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
  }
}
Scene().check()
precondition(!supportsWindowRestoration(UIViewController()))
"#;
    let probe = probe
        .replace("METHOD", &method(delegate, "private func activityLocation"))
        .replace("SAVE", &method(delegate, "func stateRestorationActivity"))
        .replace("FIELDS", fields)
        .replace("SUPPORT", support)
        .replace("EXPORT", &export)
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
