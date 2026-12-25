//! What a split publication weighs, holds and refuses.
use super::*;

/// The split publication transfers less in all than the monolithic one: the runtime is
/// published once, not repeated in each route's module. A runtime repeated in each is refused.
#[test]
fn split_notes_publishes_fewer_bytes_than_the_monolithic_one() {
    let (_, whole) = publish(NOTES, ColdEntries::Full, Default::default());
    let whole = publication_bytes(&site(&whole));
    for (work, smaller) in [
        (PublicationWork::default(), true),
        (
            PublicationWork {
                duplicate_data_runtime: true,
                ..Default::default()
            },
            false,
        ),
    ] {
        let (_, split) = publish(NOTES, ColdEntries::Automatic, work);
        let split = publication_bytes(&site(&split));
        assert_eq!(
            split < whole,
            smaller,
            "split {split} B, monolithic {whole} B"
        );
        println!("split {split} B, monolithic {whole} B");
    }
}

#[test]
fn the_check_refuses_each_seed() {
    let seeds = [
        (
            PublicationWork {
                exclude_data_regions: true,
                ..Default::default()
            },
            "the data split did not apply",
        ),
        (
            PublicationWork {
                omit_data_integrity: true,
                ..Default::default()
            },
            "omits integrity for /regions/",
        ),
        (
            PublicationWork {
                evaluate_in_data_module: true,
                ..Default::default()
            },
            "evaluates text",
        ),
        (
            PublicationWork {
                duplicate_data_runtime: true,
                ..Default::default()
            },
            "repeats the shared runtime",
        ),
    ];
    for (work, reason) in seeds {
        let (result, temp) = publish(NOTES, ColdEntries::Automatic, work);
        let failures = data_split_failures(&result, &site(&temp))
            .expect_err("the check accepted a seeded publication");
        assert!(
            failures.iter().any(|failure| failure.contains(reason)),
            "{reason}: {failures:?}"
        );
        println!("seed refused: {}", failures.join("; "));
    }
}

/// `apps/shop` (tabbed app with `showModal("cart-alert")` in an async reply turn) splits cleanly
/// into authenticated shared modules (`LLP 1243.001` D2/D4), with every tab route drawing its
/// view from its own module and cold `/` well under 350 KB raw.
#[test]
fn shop_splits_into_authenticated_modules_and_stays_compact() {
    let temp = tempfile::tempdir().unwrap();
    let out = site(&temp);
    let result = crate::build_unmeasured(&Build {
        app: Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("apps/shop"),
        out: out.clone(),
        development: false,
        fragment: None,
    });
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let reading = data_split_failures(&result, &out)
        .unwrap_or_else(|failures| panic!("apps/shop: {}", failures.join("\n")));
    assert_eq!(reading.documents, 5, "apps/shop: {reading:?}");
    assert_eq!(reading.modules, 6, "apps/shop: {reading:?}");
    let expected: BTreeSet<String> = ["home", "collection", "product", "search", "cart"]
        .into_iter()
        .map(String::from)
        .collect();
    assert_eq!(reading.views, expected, "apps/shop route views");
    let app: serde_json::Value =
        serde_json::from_str(include_str!("../../../../apps/shop/app.json")).unwrap();
    assert_eq!(
        app["web_routes"]["separate"],
        serde_json::json!(["product"])
    );
    let loading = &result.result["route_loading"];
    assert_eq!(
        loading["separate"].as_array().unwrap().len(),
        5,
        "{loading}"
    );
    let regions = &result.result["regions"];
    let runtime = out.join(
        regions["continuation"]
            .as_str()
            .unwrap()
            .trim_start_matches('/'),
    );
    let startup = std::fs::read_to_string(&runtime).unwrap();
    assert!(
        startup.contains("regionLibrary.start="),
        "the route modules share one activation"
    );
    assert!(
        startup.contains("__exactLoaded.has("),
        "Shop must defer the unopened tab panels"
    );
    let home = out.join(
        regions["templates"]["home"]
            .as_str()
            .unwrap()
            .trim_start_matches('/'),
    );
    let html = std::fs::read_to_string(out.join("index.html")).unwrap();
    let cold_bytes = html.len() as u64
        + std::fs::metadata(&runtime).unwrap().len()
        + std::fs::metadata(&home).unwrap().len();
    assert!(
        cold_bytes <= 350 * 1024,
        "apps/shop cold / exceeded 350 KB: {cold_bytes} B"
    );
    // Also verify `apps/shop` emits compiled-once `_cN` factories and passes chunk ratchets.
    let mut modules = Vec::new();
    for entry in std::fs::read_dir(out.join("regions")).unwrap().flatten() {
        let p = entry.path();
        if matches!(p.extension().and_then(|e| e.to_str()), Some("mjs" | "js")) {
            let text = std::fs::read_to_string(&p).unwrap();
            let spans = crate::component_factories::tests::collect_function_spans(&text);
            crate::chunk_api::check_chunk_ratchets(text.len(), &spans)
                .unwrap_or_else(|e| panic!("ratchet failed on {}: {e:?}", p.display()));
            modules.push((p, text));
        }
    }
    assert!(
        (0..10).any(|i| {
            let name = format!("function _c{i}(");
            modules.iter().any(|(_, text)| text.contains(&name))
        }),
        "expected compiled-once component factories (_cN) in apps/shop modules"
    );
    let in_script = |marker: &str| {
        modules.iter().any(|(path, text)| {
            path.extension().is_some_and(|ext| ext == "js") && text.contains(marker)
        })
    };
    assert!(
        !html.contains("exact:kept:v1:"),
        "the inline document must omit the repeat-visit storage key"
    );
    for marker in ["exact:kept:v1:", "keptPersist(", "keptHydrate("] {
        assert!(in_script(marker), "Shop modules omitted {marker}");
    }
    for hint in ["fetchpriority:\"high\"", "loading:\"eager\""] {
        assert!(
            html.contains(hint) || in_script(hint),
            "Shop’s featured hero banner omitted {hint}"
        );
    }
}
