use super::{build, fs, hourly, json, root, Options, Result, Simulator, Value};
use exact_apple_tool::build::Product;
use std::{
    collections::{BTreeMap, BTreeSet},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
    time::Instant,
};

#[test]
fn row_recycle_seed_wrapper_refuses_missing_anchor() -> Result<()> {
    let scratch = root()
        .join("target/row-recycle-unit")
        .join(format!("pid-{}", std::process::id()));
    let _ = fs::remove_dir_all(&scratch);
    fs::create_dir_all(scratch.join("out")).map_err(|e| e.to_string())?;
    let links = scratch.join("Links.swift");
    let recycle = scratch.join("RowRecycle.swift");
    fs::write(&links, "func attachAcceptanceSuites() {}\n").map_err(|e| e.to_string())?;
    fs::write(&recycle, "struct Dummy {}\n").map_err(|e| e.to_string())?;
    let fixtures = root().join("apple/tool/tests/list/row_recycle");
    let output = Command::new("python3")
        .arg(fixtures.join("xcrun.py"))
        .args([
            "--sdk",
            "iphonesimulator",
            "swiftc",
            links.to_str().unwrap(),
            recycle.to_str().unwrap(),
            "-o",
            scratch.join("out/Hello").to_str().unwrap(),
        ])
        .env("EXACT_ROW_RECYCLE_TOOL_PATH", "/usr/bin:/bin")
        .env("EXACT_ROW_RECYCLE_FIXTURES", &fixtures)
        .output()
        .map_err(|e| e.to_string())?;
    let _ = fs::remove_dir_all(&scratch);
    assert!(
        !output.status.success(),
        "wrapper must fail loudly when an anchor is missing"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("expected one row-recycle anchor"),
        "expected missing-anchor refusal, got: {stderr}"
    );
    Ok(())
}

#[test]
fn row_recycle_seed_wrapper_anchors_match_current_swift_sources() -> Result<()> {
    let scratch = root()
        .join("target/row-recycle-anchors")
        .join(format!("pid-{}", std::process::id()));
    let _ = fs::remove_dir_all(&scratch);
    let bin = scratch.join("bin");
    fs::create_dir_all(&bin).map_err(|e| e.to_string())?;
    fs::create_dir_all(scratch.join("out")).map_err(|e| e.to_string())?;
    let fake_xcrun = bin.join("xcrun");
    fs::write(&fake_xcrun, "#!/bin/sh\nexit 0\n").map_err(|e| e.to_string())?;
    fs::set_permissions(&fake_xcrun, fs::Permissions::from_mode(0o755))
        .map_err(|e| e.to_string())?;
    let links = scratch.join("Links.swift");
    fs::write(
        &links,
        "@inline(__always) func attachAcceptanceSuites() {}\n",
    )
    .map_err(|e| e.to_string())?;

    let swift_dir = root().join("apple/swift");
    let sources = [
        links.clone(),
        swift_dir.join("RowRecycle.swift"),
        swift_dir.join("Applier.swift"),
        swift_dir.join("ApplierApply.swift"),
        swift_dir.join("ApplierMount.swift"),
        root().join("apple/list-placement/PageReuse.swift"),
        swift_dir.join("Typography.swift"),
        swift_dir.join("TextMeasurement.swift"),
        swift_dir.join("ApplierTake.swift"),
        swift_dir.join("Reports.swift"),
        root().join("apple/hover/Hover.swift"),
        swift_dir.join("ImageView.swift"),
        swift_dir.join("ImageHost.swift"),
    ];
    let fixtures = root().join("apple/tool/tests/list/row_recycle");
    let cases = [
        ("", ""),
        ("pager", ""),
        ("tablist", ""),
        ("no-recycle", ""),
        ("field-pair", ""),
        ("", "press"),
        ("", "highlight"),
        ("", "access"),
        ("", "blur-order"),
        ("", "blur-pair"),
        ("", "adopt-rebuilt"),
        ("", "unchecked-index"),
        ("", "early-mutation"),
        ("", "scroll"),
        ("", "hover"),
        ("", "image"),
        ("", "image-asks"),
    ];
    for (mode, seed) in cases {
        let mut cmd = Command::new("python3");
        cmd.arg(fixtures.join("xcrun.py"))
            .args(["--sdk", "iphonesimulator", "swiftc"]);
        for src in &sources {
            cmd.arg(src);
        }
        cmd.args(["-o", scratch.join("out/Hello").to_str().unwrap()])
            .env("EXACT_ROW_RECYCLE_TOOL_PATH", &bin)
            .env("EXACT_ROW_RECYCLE_FIXTURES", &fixtures)
            .env("EXACT_ROW_RECYCLE_MODE", mode)
            .env("EXACT_ROW_RECYCLE_SEED", seed);
        let output = cmd.output().map_err(|e| e.to_string())?;
        assert!(
            output.status.success(),
            "xcrun.py anchor check failed for mode={mode:?} seed={seed:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        if ["pager", "tablist"].contains(&mode) {
            continue;
        }
        let reports = fs::read_to_string(scratch.join("row-recycle-probe/Reports.swift"))
            .map_err(|e| e.to_string())?;
        let (_, reset) = reports
            .split_once("  func resetRecycledScroll(")
            .expect("resetRecycledScroll");
        let (reset, _) = reset
            .split_once("\n  }")
            .expect("end of resetRecycledScroll");
        let hook = "rowRecycleChecks?.recordAfterScrollReset(scroll)";
        assert!(
            reset.trim_end().ends_with(hook) && reports.matches(hook).count() == 1,
            "expected one probe at the end of resetRecycledScroll for mode={mode:?} seed={seed:?}"
        );
    }
    let _ = fs::remove_dir_all(&scratch);
    Ok(())
}

#[test]
#[ignore = "exercises row recycling, 200-item tree equality, refusal invariance, and all 7 reset surfaces with W1 seeds in development and release on a simulator"]
fn row_recycle_resets_all_surfaces_and_matches_fresh_trees_in_dev_and_release() -> Result<()> {
    if std::env::var_os("EXACT_TEST_BOOTED_SIMULATOR").is_some() {
        return Err("unset EXACT_TEST_BOOTED_SIMULATOR so the test owns its simulator".into());
    }
    let fixtures = root().join("apple/tool/tests/list/row_recycle");
    let Some(config_path) = std::env::var_os("EXACT_ROW_RECYCLE_CONFIG") else {
        let scratch = root()
            .join("target/row-recycle")
            .join(format!("run-{}", std::process::id()));
        let _ = fs::remove_dir_all(&scratch);
        let bin = scratch.join("bin");
        fs::create_dir_all(&bin).map_err(|e| e.to_string())?;
        let shim = bin.join("xcrun");
        fs::copy(fixtures.join("xcrun.py"), &shim).map_err(|e| e.to_string())?;
        fs::set_permissions(&shim, fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
        let orig_path = std::env::var_os("PATH").unwrap_or_default();
        let mut new_path = std::ffi::OsString::from(&bin);
        new_path.push(":");
        new_path.push(&orig_path);
        let config = scratch.join("probe.json");
        fs::write(&config, "{}").map_err(|e| e.to_string())?;
        let mut command = Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
        command
            .args([
                "--ignored",
                "--exact",
                "--nocapture",
                "row_recycle::row_recycle_resets_all_surfaces_and_matches_fresh_trees_in_dev_and_release",
            ])
            .env("PATH", new_path)
            .env("EXACT_ROW_RECYCLE_TOOL_PATH", orig_path)
            .env("EXACT_ROW_RECYCLE_FIXTURES", &fixtures)
            .env("EXACT_ROW_RECYCLE_CONFIG", &config)
            .env("EXACT_ROW_RECYCLE_SCRATCH", &scratch);
        if std::env::var_os("EXACT_HOURLY_PRODUCTS").is_none() {
            command.env("EXACT_HOURLY_PRODUCTS", scratch.join("products"));
        }
        let status = command.status().map_err(|e| e.to_string())?;
        let _ = fs::remove_dir_all(&scratch);
        assert!(status.success(), "row recycle simulator suite failed");
        return Ok(());
    };

    hourly::catalogue(true)?;
    let config_path = PathBuf::from(config_path);
    let scratch = PathBuf::from(
        std::env::var_os("EXACT_ROW_RECYCLE_SCRATCH").ok_or("missing EXACT_ROW_RECYCLE_SCRATCH")?,
    );
    let started = Instant::now();
    let mut device =
        Simulator::named_for_automation(&format!("row-recycle-{}", std::process::id()))?;
    let result = run_suite(&fixtures, &config_path, &scratch, &mut device);
    let deleted = device.delete();
    eprintln!("Row recycle simulator suite: {:.2?}", started.elapsed());
    result?;
    deleted
}

fn stage_fixture(scratch: &Path, fixtures: &Path, name: &str, contract: &str) -> Result<PathBuf> {
    let dir = scratch.join("fixtures").join(name);
    if !dir.exists() {
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        fs::copy(fixtures.join("app.json"), dir.join("app.json")).map_err(|e| e.to_string())?;
        fs::copy(fixtures.join(contract), dir.join("app.contract")).map_err(|e| e.to_string())?;
        std::os::unix::fs::symlink(fixtures.join("assets"), dir.join("assets"))
            .map_err(|e| e.to_string())?;
    }
    Ok(dir.join("app.contract"))
}

fn build_probe(
    config_path: &Path,
    development: bool,
    app_name: &str,
    source: &Path,
    mode: &str,
    seed: &str,
) -> Result<Product> {
    let payload = json!({ "mode": mode, "seed": seed });
    fs::write(config_path, payload.to_string()).map_err(|e| e.to_string())?;
    build::build_app_from(
        Options {
            simulator: true,
            development,
            reference: false,
        },
        app_name,
        source,
    )
}

fn run_check(device: &mut Simulator, product: &Product, check: &str) -> Result<Value> {
    let report = device.documents(product)?.join("recycle.json");
    let _ = fs::remove_file(&report);
    let mut args = vec!["--recycle-check", check];
    let pair;
    if check == "blur" {
        pair = paired_blur()?.to_string();
        args.extend(["--paired-row", &pair]);
    }
    let pid = device.start(product, &args)?;
    let reading = device.tree(product, "recycle.json", pid);
    let _ = device.stop(pid);
    reading
}

/// The row gains blur in a new generation. A changed child list would restore order on its own.
fn paired_blur() -> Result<Value> {
    use exact_scene::{
        flag, row_pairs, Acknowledgement, Authored, Item, Kind, Node, Producer, Replace, Role,
        Tables, Text,
    };
    let mut scene = Tables {
        roots: vec![1],
        items: vec![
            Item {
                node: Node::new(1, 1, Kind::Box as u32, flag::SCROLLS, 0., 0., 180., 96.),
                children: vec![2],
            },
            Item {
                node: Node::new(2, 1, Kind::Box as u32, 0, 0., 0., 180., 32.),
                children: vec![3, 4, 5],
            },
        ],
        ..Tables::default()
    };
    scene.sides.roles.insert(
        2,
        (Authored::new(2, Role::Listitem as u32, 0, 0), String::new()),
    );
    for (id, label) in [(3, "Left"), (4, "Lake"), (5, "Right")] {
        let x = (id - 3) as f32 * 60.;
        scene.items.push(Item {
            node: Node::new(id, 1, Kind::Text as u32, 0, x, 0., 60., 32.),
            children: vec![],
        });
        scene
            .sides
            .texts
            .insert(id.into(), (Text::new(id), label.into()));
    }
    let mut producer = Producer::new(1, 1)?;
    let whole = producer.next(scene.clone())?.ok_or("no whole revision")?;
    producer.acknowledge(&Acknowledgement::new(1, whole.header.revision, 1))?;
    let mut next = scene.clone();
    for child in &mut next.items[1..] {
        child.node.generation += 1;
    }
    let mut delta = producer.next(next)?.ok_or("no change")?;
    delta.replaces = row_pairs::collect_from_revision(&scene, &delta, &[1], None);
    assert_eq!(delta.replaces, [Replace::new(2, 2)]);

    // The host reads the native catalogue. A zero mask asks it to read every table.
    let schema: Value =
        serde_json::from_str(include_str!("../../../../scene/tables/scene.json")).unwrap();
    let mut pair = json!({"whole": whole, "delta": delta});
    for revision in pair.as_object_mut().unwrap().values_mut() {
        revision["header"]["schema"] = schema["native_version"].clone();
        revision["header"]["tables"] = json!(0);
        for table in schema["tables"].as_array().unwrap() {
            let rows = table["rows"].as_str().unwrap();
            if (table["feature"] == "native" || rows == "typography")
                && revision.get(rows).is_none()
            {
                revision[rows] = json!([]);
            }
        }
        for text in revision["texts"].as_array_mut().unwrap() {
            text["selectable"] = json!(0);
        }
    }
    pair["delta"]["foreground_blurs"] = json!([{"node": 4, "radius": 2.0}]);
    Ok(pair)
}

/// A whole revision holding a row, then the change that replaces it with another: one
/// replacement, one removal, and two records for the entering node. The C consumer
/// refuses the change for its duplicate record.
fn malformed_delta() -> Result<Value> {
    use exact_scene_images::{Acknowledgement, Item, Kind, Node, Producer, Replace, Tables};
    let tree = |row: u32| Tables {
        roots: vec![1],
        items: vec![
            Item {
                node: Node::new(1, 1, Kind::Box as u32, 0, 0., 0., 200., 200.),
                children: vec![row],
            },
            Item {
                node: Node::new(row, 1, Kind::Box as u32, 0, 0., 0., 200., 32.),
                children: vec![],
            },
        ],
        ..Tables::default()
    };
    let mut producer = Producer::new(1, 1)?;
    let whole = producer.next(tree(2))?.ok_or("no whole revision")?;
    producer.acknowledge(&Acknowledgement::new(1, whole.header.revision, 1))?;
    let mut delta = producer.next(tree(3))?.ok_or("no change")?;
    let record = *delta
        .nodes
        .iter()
        .find(|n| n.node == 3)
        .ok_or("no entering record")?;
    delta.nodes.push(record);
    delta.replaces = vec![Replace::new(3, 2)];
    let mut held = exact_scene_images::Snapshot::default();
    held.apply(&whole)?;
    let refusal = held
        .apply(&delta)
        .expect_err("the duplicate record is refused");
    assert!(refusal.contains("two records"), "{refusal}");
    Ok(json!({ "whole": whole, "delta": delta }))
}

fn read_report(device: &Simulator, product: &Product) -> Result<Value> {
    let report = device.documents(product)?.join("recycle.json");
    let text = fs::read_to_string(&report)
        .map_err(|e| format!("missing {} after XCTest: {e}", report.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("invalid {}: {e}", report.display()).into())
}

fn failures_of(reading: &Value) -> Vec<String> {
    reading["failures"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|v| v.as_str().map(ToOwned::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn compare_tree_maps(label: &str, fresh: &Value, recycled: &Value) -> Result<(usize, usize)> {
    let a = fresh.as_object().ok_or("fresh tree map missing")?;
    let b = recycled.as_object().ok_or("recycled tree map missing")?;
    let keys_a: BTreeSet<&String> = a.keys().collect();
    let keys_b: BTreeSet<&String> = b.keys().collect();
    if keys_a != keys_b {
        return Err(format!("{label}: item key sets differ ({} vs {})", a.len(), b.len()).into());
    }
    let mut paired_nodes = 0usize;
    let mut diffs: BTreeMap<(usize, String), (usize, String)> = BTreeMap::new();
    for item in keys_a {
        let nodes_a = a[item].as_array().ok_or("fresh item nodes not array")?;
        let nodes_b = b[item].as_array().ok_or("recycled item nodes not array")?;
        if nodes_a.len() != nodes_b.len() {
            return Err(format!(
                "{label}: item {item} node count {} vs {}",
                nodes_a.len(),
                nodes_b.len()
            )
            .into());
        }
        for (i, (na, nb)) in nodes_a.iter().zip(nodes_b.iter()).enumerate() {
            paired_nodes += 1;
            let map_a = na.as_object().ok_or("fresh node not object")?;
            let map_b = nb.as_object().ok_or("recycled node not object")?;
            let prop_keys: BTreeSet<&String> = map_a.keys().chain(map_b.keys()).collect();
            for prop in prop_keys {
                if map_a.get(prop) != map_b.get(prop) {
                    let entry = diffs.entry((i, prop.clone())).or_insert_with(|| {
                        (
                            0,
                            format!(
                                "item {item}: {:?} vs {:?}",
                                map_a.get(prop),
                                map_b.get(prop)
                            ),
                        )
                    });
                    entry.0 += 1;
                }
            }
        }
    }
    if !diffs.is_empty() {
        let mut lines = Vec::new();
        for ((idx, prop), (count, sample)) in diffs {
            lines.push(format!("node[{idx}].{prop}: {count} diffs ({sample})"));
        }
        return Err(format!("{label}: property differences:\n{}", lines.join("\n")).into());
    }
    Ok((a.len(), paired_nodes))
}

fn run_suite(
    fixtures: &Path,
    config_path: &Path,
    scratch: &Path,
    device: &mut Simulator,
) -> Result<()> {
    let cards = stage_fixture(scratch, fixtures, "cards", "cards.contract")?;
    let hover = stage_fixture(scratch, fixtures, "hover", "hover.contract")?;
    let field = stage_fixture(scratch, fixtures, "field", "field.contract")?;
    let press = stage_fixture(scratch, fixtures, "press", "press.contract")?;
    let scroll = stage_fixture(scratch, fixtures, "scroll", "scroll.contract")?;

    let access = stage_fixture(scratch, fixtures, "access", "access.contract")?;
    let blur = stage_fixture(scratch, fixtures, "blur", "blur.contract")?;
    let mut xctest_products: Vec<(&str, bool, bool, Product)> = Vec::new();
    let mut request_mismatches: Vec<String> = Vec::new();

    for development in [true, false] {
        let flavor = if development {
            "development"
        } else {
            "release"
        };
        eprintln!("=== Row recycling suite ({flavor}) ===");

        // 1. Fresh vs recycled 200-item tree comparison (forward + reverse).
        let fresh_app = build_probe(
            config_path,
            development,
            "row-recycle-fresh",
            &cards,
            "no-recycle",
            "",
        )?;
        let recycle_app = build_probe(
            config_path,
            development,
            "row-recycle-cards",
            &cards,
            "",
            "",
        )?;
        device.install(&fresh_app)?;
        device.install(&recycle_app)?;

        let fresh_tree = run_check(device, &fresh_app, "tree")?;
        let recycled_tree = run_check(device, &recycle_app, "tree")?;
        assert!(
            failures_of(&fresh_tree).is_empty(),
            "{flavor} fresh tree failures: {:?}",
            failures_of(&fresh_tree)
        );
        assert!(
            failures_of(&recycled_tree).is_empty(),
            "{flavor} recycled tree failures: {:?}",
            failures_of(&recycled_tree)
        );
        assert_eq!(fresh_tree["evidence"]["totalAdopted"], 0);
        assert_eq!(fresh_tree["evidence"]["recycledTrees"], 0);
        assert_eq!(
            recycled_tree["evidence"]["recycledTrees"], 200,
            "{flavor} recycled build must recycle all 200 items in trees: {}",
            recycled_tree["evidence"]
        );
        assert!(
            recycled_tree["evidence"]["recycledForward"]
                .as_u64()
                .unwrap_or(0)
                >= 182,
            "{flavor} forward walk recycled fewer than 182 cards: {}",
            recycled_tree["evidence"]
        );
        assert!(
            recycled_tree["evidence"]["recycledReverse"]
                .as_u64()
                .unwrap_or(0)
                >= 182,
            "{flavor} reverse walk recycled fewer than 182 cards: {}",
            recycled_tree["evidence"]
        );
        let (items, nodes) = compare_tree_maps(
            &format!("{flavor} all-200"),
            &fresh_tree["trees"],
            &recycled_tree["trees"],
        )?;
        assert_eq!(items, 200, "{flavor}: expected 200 items");
        assert_eq!(nodes, 1200, "{flavor}: expected 1200 paired scene nodes");
        let (rev_items, rev_nodes) = compare_tree_maps(
            &format!("{flavor} reverse"),
            &fresh_tree["reverseTrees"],
            &recycled_tree["reverseTrees"],
        )?;
        assert!(
            rev_items >= 182,
            "{flavor}: expected >=182 reverse items, got {rev_items}"
        );
        let (asked, differing) =
            compare_requests(&fresh_tree["requests"], &recycled_tree["requests"])?;
        eprintln!(
            "  [{flavor}] image requests over {items} items: fresh {} recycled {}; items that differ: {differing:?}",
            asked.0, asked.1
        );
        if !differing.is_empty() || asked.0 != asked.1 {
            request_mismatches.push(format!("{flavor}: {asked:?} {differing:?}"));
        }
        eprintln!(
            "  [{flavor}] tree: {items} items ({} recycled), {nodes} paired scene nodes (reverse: {rev_items} items, {rev_nodes} nodes), 0 property differences, totalAdopted={}",
            recycled_tree["evidence"]["recycledTrees"],
            recycled_tree["evidence"]["totalAdopted"]
        );
        // Seed: the host reports each adoption, then mounts a freshly made view.
        let rebuilt_app = build_probe(
            config_path,
            development,
            "row-recycle-seed-adopt-rebuilt",
            &cards,
            "",
            "adopt-rebuilt",
        )?;
        device.install(&rebuilt_app)?;
        let rebuilt = run_check(device, &rebuilt_app, "tree")?;
        eprintln!(
            "  [{flavor}] tree seed(adopt-rebuilt): recycledTrees={} totalAdopted={} failures={:?}",
            rebuilt["evidence"]["recycledTrees"],
            rebuilt["evidence"]["totalAdopted"],
            failures_of(&rebuilt)
        );
        assert!(
            rebuilt["evidence"]["totalAdopted"].as_u64().unwrap_or(0) > 0
                && rebuilt["evidence"]["recycledTrees"].as_u64() == Some(0),
            "{flavor} tree seed(adopt-rebuilt) escaped: {}",
            rebuilt["evidence"]
        );

        // Seed: the reset keeps the leaving item's frame, so a recycled picture first asks at
        // the leaving item's size where a newly made one asks at none.
        let asks_app = build_probe(
            config_path,
            development,
            "row-recycle-seed-image-asks",
            &cards,
            "",
            "image-asks",
        )?;
        device.install(&asks_app)?;
        let asks = run_check(device, &asks_app, "tree")?;
        let (seeded_asked, seeded_differing) =
            compare_requests(&fresh_tree["requests"], &asks["requests"])?;
        eprintln!(
            "  [{flavor}] image requests seed(image-asks): fresh {} recycled {}; {} items differ, first: {:?}",
            seeded_asked.0,
            seeded_asked.1,
            seeded_differing.len(),
            seeded_differing.first()
        );
        assert!(
            !seeded_differing.is_empty(),
            "{flavor} image requests seed(image-asks) escaped: {}",
            asks["evidence"]
        );

        // 2. Refusal (wrong-base) and aborted revision invariance.
        let refusal = run_check(device, &recycle_app, "refusal")?;
        assert!(
            failures_of(&refusal).is_empty(),
            "{flavor} refusal failures: {:?}\n{refusal}",
            failures_of(&refusal)
        );
        assert!(
            refusal["evidence"]["replacesCount"].as_u64().unwrap_or(0) > 0,
            "{flavor} refusal saw empty replaces"
        );
        assert_eq!(refusal["evidence"]["wrongBaseRefused"], true);
        assert_eq!(refusal["evidence"]["wrongBaseStateUnchanged"], true);
        assert_eq!(refusal["evidence"]["abortAccepted"], true);
        assert_eq!(refusal["evidence"]["abortStateUnchanged"], true);
        assert_eq!(refusal["evidence"]["recovered"], true);
        assert_eq!(refusal["evidence"]["recycledAfterRecovery"], true);
        eprintln!("  [{flavor}] refusal: {}", refusal["evidence"]);
        // Seed: blank the leaving pictures before the snapshot refuses the wrong base.
        let early_app = build_probe(
            config_path,
            development,
            "row-recycle-seed-early-mutation",
            &cards,
            "",
            "early-mutation",
        )?;
        device.install(&early_app)?;
        let early = run_check(device, &early_app, "refusal")?;
        eprintln!(
            "  [{flavor}] refusal seed(early-mutation): failures={:?}",
            failures_of(&early)
        );
        assert!(
            early["evidence"]["wrongBaseStateUnchanged"] == false
                && failures_of(&early)
                    .iter()
                    .any(|f| f.contains("wrong-base refusal mutated")),
            "{flavor} refusal seed(early-mutation) escaped: {early}"
        );
        // The seed mutates at the wrong base only: the abort after it is not blamed for it.
        assert!(
            early["evidence"]["abortStateUnchanged"] == true
                && !failures_of(&early)
                    .iter()
                    .any(|f| f.contains("aborted revision mutated")),
            "{flavor} refusal seed(early-mutation) blamed the abort: {early}"
        );

        // A malformed paired revision is refused before any view moves.
        let malformed = device.documents(&recycle_app)?.join("malformed.json");
        fs::write(&malformed, malformed_delta()?.to_string()).map_err(|e| e.to_string())?;
        let reading = run_check(device, &recycle_app, "malformed")?;
        eprintln!(
            "  [{flavor}] malformed: passed={} failures={:?} evidence={}",
            reading["passed"],
            failures_of(&reading),
            reading["evidence"]
        );
        assert!(
            reading["passed"] == true
                && reading["evidence"]["records"] == 3
                && reading["evidence"]["replacesCount"] == 1
                && reading["evidence"]["refusal"]
                    .as_str()
                    .is_some_and(|r| r.contains("two records")),
            "{flavor} malformed: {reading}"
        );
        // Seed: the records indexed unchecked, as a plain dictionary build does. The duplicate
        // record traps before the snapshot can refuse it: the app ends and writes no report.
        let unchecked_app = build_probe(
            config_path,
            development,
            "row-recycle-seed-unchecked-index",
            &cards,
            "",
            "unchecked-index",
        )?;
        device.install(&unchecked_app)?;
        let documents = device.documents(&unchecked_app)?;
        fs::write(
            documents.join("malformed.json"),
            malformed_delta()?.to_string(),
        )
        .map_err(|e| e.to_string())?;
        let _ = fs::remove_file(documents.join("recycle.json"));
        let _ = fs::remove_file(documents.join("unchecked-index.json"));
        let pid = device.start(&unchecked_app, &["--recycle-check", "malformed"])?;
        let reading = device.tree(&unchecked_app, "recycle.json", pid);
        // Written by the seeded code immediately before the unchecked insertion.
        let marker = fs::read_to_string(documents.join("unchecked-index.json"))
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok());
        let running = Command::new("kill")
            .args(["-0", &pid.to_string()])
            .status()
            .is_ok_and(|s| s.success());
        let _ = device.stop(pid);
        eprintln!(
            "  [{flavor}] malformed seed(unchecked-index): report={} running={running} marker={marker:?}",
            match &reading {
                Ok(value) => value.to_string(),
                Err(error) => format!("none ({error})"),
            }
        );
        assert!(
            reading.is_err()
                && !running
                && marker.as_ref().is_some_and(|m| m["records"] == 3 && m["distinct"] == 2),
            "{flavor} malformed seed(unchecked-index) escaped: the app wrote a report, kept running, or died before the duplicate insertion"
        );

        // 3. In-process reset surfaces (highlight, image, access, hover), a list whose plan
        //    reads accessibility state, and a row with fields, which the engine never pairs.
        let in_process: &[(&str, &str, &Path, &str, &str, &str)] = &[
            ("highlight", "row-recycle-cards", &cards, "", "", ""),
            (
                "highlight",
                "row-recycle-seed-highlight",
                &cards,
                "",
                "highlight",
                "isHighlighted",
            ),
            ("image", "row-recycle-cards", &cards, "", "", ""),
            (
                "image",
                "row-recycle-seed-image",
                &cards,
                "",
                "image",
                "stale image completion",
            ),
            ("access", "row-recycle-cards", &cards, "", "", ""),
            ("access", "row-recycle-access", &access, "", "", ""),
            ("blur", "row-recycle-blur", &blur, "", "", ""),
            (
                "blur",
                "row-recycle-seed-blur-order",
                &blur,
                "",
                "blur-order",
                "the replacement label lost its position",
            ),
            (
                "blur",
                "row-recycle-seed-blur-pair",
                &blur,
                "",
                "blur-pair",
                "the paired row changed child order",
            ),
            (
                "access",
                "row-recycle-seed-access",
                &cards,
                "",
                "access",
                "retained accessibilityElements",
            ),
            ("hover", "row-recycle-hover", &hover, "", "", ""),
            (
                "hover",
                "row-recycle-seed-hover",
                &hover,
                "",
                "hover",
                "retained entered = true",
            ),
            ("field", "row-recycle-field", &field, "", "", ""),
            ("pins", "row-recycle-pins", &field, "", "", ""),
            (
                "field",
                "row-recycle-seed-field-pair",
                &field,
                "field-pair",
                "",
                "a field row was recycled",
            ),
        ];

        for &(check, app_name, contract_path, mode, seed, expect_failure) in in_process {
            let built;
            let product = if app_name == "row-recycle-cards" {
                &recycle_app
            } else {
                built = build_probe(
                    config_path,
                    development,
                    app_name,
                    contract_path,
                    mode,
                    seed,
                )?;
                device.install(&built)?;
                &built
            };
            let reading = run_check(device, product, check)?;
            let failures = failures_of(&reading);
            let label = if expect_failure.is_empty() {
                format!("{check} control")
            } else {
                format!("{check} seed({seed}{mode})")
            };
            eprintln!(
                "  [{flavor}] {label}: passed={} failures={failures:?}",
                reading["passed"]
            );
            if expect_failure.is_empty() {
                assert!(
                    failures.is_empty() && reading["passed"] == true,
                    "{flavor} {label} failed: {reading}"
                );
            } else {
                assert!(
                    reading["passed"] == false
                        && failures.iter().any(|f| f.contains(expect_failure)),
                    "{flavor} {label} escaped (expected {expect_failure:?}): {reading}"
                );
            }
        }

        // 4. Build & install XCTest apps (press control/seed, scroll control/seed).
        for (kind, is_seed, app_name, contract_path, seed) in [
            ("press", false, "row-recycle-press", &press, ""),
            ("press", true, "row-recycle-press-seed", &press, "press"),
            ("scroll", false, "row-recycle-scroll", &scroll, ""),
            ("scroll", true, "row-recycle-scroll-seed", &scroll, "scroll"),
        ] {
            let built = build_probe(config_path, development, app_name, contract_path, "", seed)?;
            device.install(&built)?;
            let report = device.documents(&built)?.join("recycle.json");
            let _ = fs::remove_file(report);
            xctest_products.push((kind, is_seed, development, built));
        }
    }

    // 5. Run real UIKit XCTest touch (press tracking) and fling (inner scroller deceleration)
    //    across all 8 products (dev + release × control + seed).
    run_xctest(fixtures, scratch, &device.id)?;

    for (kind, is_seed, development, product) in &xctest_products {
        let flavor = if *development {
            "development"
        } else {
            "release"
        };
        let reading = read_report(device, product)?;
        let failures = failures_of(&reading);
        let label = if *is_seed {
            format!("{kind} seed({kind})")
        } else {
            format!("{kind} control")
        };
        eprintln!(
            "  [{flavor}] XCTest {label}: passed={} failures={failures:?} evidence={}",
            reading["passed"], reading["evidence"]
        );
        assert_eq!(
            reading["evidence"]["reused"], true,
            "{flavor} {label} did not reuse view: {reading}"
        );
        match (*kind, *is_seed) {
            ("press", false) => {
                assert!(
                    failures.is_empty() && reading["passed"] == true,
                    "{flavor} {label}: {reading}"
                );
                assert_eq!(reading["evidence"]["wasTrackingAtDown"], true);
                assert_eq!(reading["evidence"]["cancels"], 1);
                assert_eq!(reading["evidence"]["touchUps"], 0);
                assert_eq!(reading["evidence"]["picked"], "Picked -1");
            }
            ("press", true) => {
                // The held touch fires on the item the recycled control now shows.
                let shown = reading["evidence"]["newIdentifier"]
                    .as_str()
                    .and_then(|id| id.strip_prefix("card-"))
                    .and_then(|n| n.parse::<u64>().ok())
                    .filter(|&n| n != 67)
                    .ok_or_else(|| format!("{flavor} {label}: no entering card: {reading}"))?;
                assert!(
                    reading["passed"] == false
                        && reading["evidence"]["cancels"] == 0
                        && reading["evidence"]["touchUps"] == 1
                        && reading["evidence"]["picked"] == format!("Picked {}", shown - 1),
                    "{flavor} {label} escaped: {reading}"
                );
            }
            ("scroll", false) => {
                assert!(
                    failures.is_empty() && reading["passed"] == true,
                    "{flavor} {label}: {reading}"
                );
                assert_eq!(reading["evidence"]["beforeDecelerating"], true);
                assert_eq!(reading["evidence"]["afterPairDeceleration"], false);
                assert_eq!(reading["evidence"]["finalDecelerating"], false);
                assert_eq!(
                    reading["evidence"]["nonzeroOffsetsFromOldMotion"],
                    json!([])
                );
            }
            ("scroll", true) => {
                assert_eq!(reading["evidence"]["beforeDecelerating"], true);
                assert!(
                    reading["passed"] == false
                        && failures
                            .iter()
                            .any(|f| f.contains("decelerating") || f.contains("offset"))
                        && failures.iter().any(|f| f.contains("right inset")),
                    "{flavor} {label} escaped: {reading}"
                );
            }
            _ => unreachable!(),
        }
    }

    // A recycled picture asks as a newly made one asks: the same pixel sizes, in order.
    assert!(
        request_mismatches.is_empty(),
        "recycled pictures asked otherwise than fresh ones: {request_mismatches:?}"
    );
    Ok(())
}

/// Each item's picture requests in the fresh and the recycled walk: the total each made, and
/// the items whose sequences of pixel sizes differ.
fn compare_requests(fresh: &Value, recycled: &Value) -> Result<((usize, usize), Vec<String>)> {
    let a = fresh.as_object().ok_or("fresh request map missing")?;
    let b = recycled.as_object().ok_or("recycled request map missing")?;
    let count = |v: &Value| v.as_array().map_or(0, Vec::len);
    let totals = (a.values().map(count).sum(), b.values().map(count).sum());
    let differing = a
        .iter()
        .filter(|(item, asked)| b.get(*item) != Some(*asked))
        .map(|(item, asked)| format!("item {item}: fresh {asked} recycled {:?}", b.get(item)))
        .collect();
    Ok((totals, differing))
}

fn run_xctest(fixtures: &Path, scratch: &Path, simulator_id: &str) -> Result<()> {
    let xctest_dir = scratch.join("xctest");
    let project = xctest_dir.join("Observe.xcodeproj");
    let scheme = "xcshareddata/xcschemes/Observe.xcscheme";
    fs::create_dir_all(project.join(scheme).parent().unwrap()).map_err(|e| e.to_string())?;
    let template = root().join("apple/tool/tests/dialog_access/Observe.xcodeproj");
    for file in ["project.pbxproj", scheme] {
        fs::copy(template.join(file), project.join(file)).map_err(|e| e.to_string())?;
    }
    fs::copy(
        fixtures.join("Observe.swift"),
        xctest_dir.join("Observe.swift"),
    )
    .map_err(|e| e.to_string())?;
    let log = xctest_dir.join("xctest.log");
    let output = fs::File::create(&log).map_err(|e| e.to_string())?;
    let status = Command::new("xcodebuild")
        .env(
            "PATH",
            std::env::var_os("EXACT_ROW_RECYCLE_TOOL_PATH").unwrap_or_default(),
        )
        .args([
            "-project",
            project.to_str().unwrap(),
            "-scheme",
            "Observe",
            "-derivedDataPath",
            xctest_dir.join("build").to_str().unwrap(),
            "-destination",
            &format!("id={simulator_id}"),
            "-jobs",
            "6",
            "-parallel-testing-enabled",
            "NO",
            "-test-timeouts-enabled",
            "NO",
            "ARCHS=arm64",
            "CODE_SIGNING_ALLOWED=NO",
            "test",
        ])
        .stdout(output.try_clone().map_err(|e| e.to_string())?)
        .stderr(output)
        .status()
        .map_err(|e| e.to_string())?;
    let report = fs::read_to_string(&log).map_err(|e| e.to_string())?;
    for line in report.lines().filter(|line| {
        line.starts_with("Test Case ") || line.contains("failed:") || line.contains("Executed ")
    }) {
        eprintln!("{line}");
    }
    if !status.success() {
        return Err(format!("row recycle XCTest exited {status}; see {}", log.display()).into());
    }
    let passed = report
        .lines()
        .filter(|line| line.starts_with("Test Case ") && line.contains(" passed ("))
        .count();
    assert_eq!(
        passed,
        8,
        "expected all 8 XCTest cases (press + scroll, control + seed, dev + release) to pass; see {}",
        log.display()
    );
    Ok(())
}

fn build_list_probe(mode: &str) -> Result<(tempfile::TempDir, Product)> {
    let scratch = tempfile::tempdir_in(root().join("target"))?;
    let fixtures = root().join("apple/tool/tests/list/row_recycle");
    let source = stage_fixture(scratch.path(), &fixtures, mode, &format!("{mode}.contract"))?;
    let shim = scratch.path().join("xcrun");
    fs::copy(fixtures.join("xcrun.py"), &shim)?;
    fs::set_permissions(&shim, fs::Permissions::from_mode(0o755))?;
    let search = std::env::var_os("PATH").unwrap();
    let mut path = scratch.path().as_os_str().to_owned();
    path.push(":");
    path.push(&search);
    let output = Command::new(env!("CARGO_BIN_EXE_exact-apple-tool"))
        .args(["build", "simulator"])
        .args((mode == "tablist").then_some("core"))
        .arg("--app")
        .arg(source)
        .env("PATH", path)
        .env("EXACT_ROW_RECYCLE_TOOL_PATH", search)
        .env("EXACT_ROW_RECYCLE_FIXTURES", fixtures)
        .env("EXACT_ROW_RECYCLE_MODE", mode)
        .env("EXACT_HOURLY_PRODUCTS", scratch.path().join("products"))
        .output()?;
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    let row: Value = serde_json::from_slice(&output.stdout)?;
    let product: Product = serde_json::from_value(row["result"].clone())?;
    Ok((scratch, product))
}

#[test]
#[ignore = "counts native objects and compares every page on an iOS simulator"]
fn pager_reuses_the_departing_day() -> Result<()> {
    let (_scratch, product) = build_list_probe("pager")?;
    let mut device = Simulator::named(&format!("pager-{}", std::process::id()))?;
    device.install(&product)?;
    let mut failures = vec![];
    for mode in ["--dense", "--late"] {
        let mut reference = vec![];
        for kind in ["--original", "--reuse"] {
            let report = device.documents(&product)?.join("pager.json");
            if report.exists() {
                fs::remove_file(report)?;
            }
            let pid = device.start(&product, &[mode, kind])?;
            let reading = device.tree(&product, "pager.json", pid);
            device.stop(pid)?;
            let reading = reading?;
            eprintln!("{mode} {kind} {reading}");
            assert_eq!(reading["faults"], json!([]));
            let rows = reading["rows"].as_array().unwrap();
            let dense = mode == "--dense";
            assert_eq!(rows.len(), if dense { 95 } else { 188 });
            let turn = &rows.last().unwrap()["work"];
            assert!(turn["width"].as_u64().unwrap() > turn["height"].as_u64().unwrap());
            let pixels = rows
                .iter()
                .map(|r| r["pixels"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>();
            let days = (0..91)
                .map(|i| &pixels[if dense { i } else { 2 * i + 1 }])
                .collect::<BTreeSet<_>>();
            assert_eq!(days.len(), 91);
            if kind == "--original" {
                reference = pixels;
                continue;
            }
            assert_eq!(reading["checked"], true, "no outgoing list to test");
            for (i, (a, b)) in reference.iter().zip(&pixels).enumerate() {
                if a != b {
                    failures.push(format!("{mode} different pixels at step {i}"));
                }
            }
            // The first day grows the band to three. The last day shrinks it to two.
            for day in 2..90 {
                let refill = &rows[if dense { day } else { 2 * day + 1 }];
                let work = &refill["work"];
                let native = &refill["objects"];
                assert_eq!(refill["page"], day);
                if work["recycled"].as_u64().unwrap_or(0) < 33
                    || work["removed"].as_u64().unwrap_or(0) > 73
                    || work["parented"].as_u64().unwrap_or(0) > 74
                    || work["newView"].as_u64().unwrap_or(0) != 0
                    || work["newLayer"].as_u64().unwrap_or(0) != 0
                    || native["gesture"] != json!([0, 0, 0])
                    || native["view"][0] != 0
                    || native["layer"][0].as_u64().unwrap() > 4
                {
                    failures.push(format!("{mode} dismantled the day: {refill}"));
                    break;
                }
            }
            let second = &rows[rows.len() - 2];
            assert_eq!(second["page"], 87);
            assert_eq!(second["objects"]["gesture"], json!([0, 0, 0]));
            assert!(second["work"]["recycled"].as_u64().unwrap() >= if dense { 33 } else { 66 });
        }
    }
    device.delete()?;
    assert!(failures.is_empty(), "{failures:#?}");
    Ok(())
}

#[test]
#[ignore = "samples a keyed word moving in a UIKit list"]
fn kana_move() -> Result<()> {
    let (_scratch, product) = build_list_probe("kana")?;
    let mut device = Simulator::named(&format!("apple-motion-{}", std::process::id()))?;
    device.install(&product)?;
    for check in ["height", "discard-placement"] {
        let report = run_check(&mut device, &product, check)?;
        eprintln!("{check} {report}");
        let gap = if check == "height" { 8. } else { 38. };
        for (name, expected) in [("height", 70.), ("gap", gap)] {
            assert!(
                (report[name].as_f64().unwrap() - expected).abs() < 0.5,
                "{name}"
            );
        }
        for name in ["independent", "pool", "pair"] {
            assert_eq!(report[name], true, "{name}");
        }
    }
    for check in ["kana", "discard-origin"] {
        let report = run_check(&mut device, &product, check)?;
        eprintln!("{check} {report}");
        let slides = |part: &str, slides: bool| {
            let part = &report[part];
            assert_eq!(part["slides"], slides, "{part}");
            assert_eq!(part["steady"], true, "{part}");
            let gap = part["end"].as_f64().unwrap() - part["model"].as_f64().unwrap();
            assert!(gap.abs() < 0.01, "{part}");
        };
        for part in ["move", "enter", "correctedSlide"] {
            slides(part, check == "kana");
        }
        for part in ["jump", "correction", "afterRefusal", "anchor"] {
            slides(part, false);
        }
        for fact in ["scroll", "scrollBack", "refused", "selected"] {
            assert_eq!(report[fact], true, "{fact}");
        }
        assert_eq!(
            (&report["start"], &report["clip"]),
            (&40.into(), &(-9).into())
        );
    }
    device.delete()?;
    Ok(())
}

#[test]
#[ignore = "compares UIKit control identities across screen and list replacements"]
fn tablist_reuse() -> Result<()> {
    let (_scratch, product) = build_list_probe("tablist")?;
    let mut device = Simulator::named(&format!("tablist-{}", std::process::id()))?;
    device.install(&product)?;
    let report = run_check(&mut device, &product, "tablist")?;
    device.delete()?;
    eprintln!("{report}");
    assert!(report.get("failure").is_none(), "{report}");
    for key in ["leaving", "entering", "pairedIn", "pairedOut"] {
        assert_eq!(report[key], 0, "{report}");
    }
    for key in [
        "retainedIn",
        "retainedOut",
        "textIn",
        "textOut",
        "pooledWrapper",
    ] {
        assert_eq!(report[key], false, "{report}");
    }
    for key in [
        "focused",
        "fieldOut",
        "fieldIn",
        "mounted",
        "unnamed",
        "newImage",
        "flattened",
    ] {
        assert_eq!(report[key], true, "{report}");
    }
    assert!(report["plain"].as_u64().unwrap() >= 3);
    assert_eq!(report["tabs"], report["plain"]);
    assert_eq!(report["reusedTabs"], report["tabs"]);
    assert_eq!(report["reused"], report["plain"]);
    Ok(())
}
