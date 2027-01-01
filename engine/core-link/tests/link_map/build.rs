//! Builds the measured products and reads their maps.
use super::*;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

/// The maps of this run by example and plan. Another plan rebuilds the crates that read its
/// links, and several tests read one product.
static MAPS: Mutex<BTreeMap<(String, Vec<u8>), Arc<Map>>> = Mutex::new(BTreeMap::new());

/// Link one fixture product for its plan with a link map, run it and read the map. A seed
/// (`seed_state_clips`) is built for the plan of the product that it changes.
pub(super) fn product(example: &str, plan: &[u8]) -> Arc<Map> {
    let fixture = example.split('_').nth(1).unwrap();
    let links = PRODUCTS.iter().find(|p| p.name == fixture).unwrap().links;
    let path = link_directory().join(format!("{fixture}.rs"));
    write_changed(&path, links.as_bytes());
    selected_product(example, &path, plan)
}

/// Link one engine product for its plan. The build script of `exact-core-products` compiles
/// the plan and writes its links.
pub(super) fn engine_product(example: &str) -> Arc<Map> {
    let (name, variant) = match example {
        "adapter_colour" => ("colour", "links"),
        "adapter_list" => ("list", "links"),
        "adapter_opacity" => ("opacity-only", "links"),
        "adapter_route" => ("route", "links"),
        "adapter_named" => ("named", "with"),
        "adapter_block_option" => ("block-option", "with"),
        "adapter_bound_scroll" => ("bound-overflow", "with"),
        _ => ("hello", "links"),
    };
    let generated = generated_products();
    let plan = std::fs::read(generated.join(format!("{name}.plan"))).unwrap();
    let dir = link_directory().join("engine");
    std::fs::create_dir_all(&dir).unwrap();
    write_changed(&dir.join(format!("{name}.plan")), &plan);
    let links = dir.join(format!("{name}.{variant}.rs"));
    let source = std::fs::read(generated.join(format!("{name}.{variant}.rs"))).unwrap();
    write_changed(&links, &source);
    selected_product(example, &links, &plan)
}

/// The output directory of the build script of `exact-core-products`.
fn generated_products() -> PathBuf {
    let output = Command::new(env!("CARGO"))
        .current_dir(workspace())
        .args(["check", "--quiet", "--message-format=json"])
        .args(["-p", "exact-core-products"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .find(|row| {
            row["reason"] == "build-script-executed"
                && (row["package_id"].as_str()).is_some_and(|id| id.contains("core-products"))
        })
        .and_then(|row| row["out_dir"].as_str().map(PathBuf::from))
        .expect("Cargo did not report the generated products")
}

/// Cargo rebuilds a product when its links file is newer.
fn write_changed(path: &std::path::Path, bytes: &[u8]) {
    if std::fs::read(path).ok().as_deref() != Some(bytes) {
        std::fs::write(path, bytes).unwrap();
    }
}

/// The switches that an app's build takes from its plan. The build scripts read the rest
/// from the links.
fn plan_cfgs(plan: &exact_plan::Plan) -> String {
    let selected = [
        (true, "exact_core_product"),
        (!plan.has_timer_delays(), "exact_literal_timers"),
        (
            !exact_core_plan::needs_system_spacing(plan),
            "exact_no_system_spacing",
        ),
        (
            !exact_core_plan::lists::windows_sections(plan),
            "exact_no_section_rows",
        ),
    ];
    let flags = selected.iter().filter(|(on, _)| *on);
    let flags: Vec<_> = flags.map(|(_, name)| format!("--cfg={name}")).collect();
    flags.join("\x1f")
}

/// Build an example as an app's build does: the plan's links select the code of every crate
/// (`EXACT_CORE_LINKS`). `exact-core-cost` compiles neither the compiler nor the link
/// generator, which need every table.
fn selected_product(example: &str, links: &std::path::Path, plan: &[u8]) -> Arc<Map> {
    let key = (example.to_owned(), plan.to_vec());
    if let Some(map) = MAPS.lock().unwrap().get(&key) {
        return map.clone();
    }
    let flags = plan_cfgs(&exact_plan::Plan::decode(plan).unwrap());
    let mut cargo = Command::new(env!("CARGO"));
    cargo
        .env("EXACT_CORE_LINKS", links)
        .env("CARGO_ENCODED_RUSTFLAGS", flags)
        .env_remove("EXACT_ORIGIN_CODE")
        .arg("rustc")
        .args(["-p", "exact-core-cost", "--features", "link-map"])
        .arg("--target-dir")
        .arg(link_directory().join("target"));
    let map = Arc::new(measured(cargo, &format!("cost_{example}"), plan).0);
    MAPS.lock().unwrap().insert(key, map.clone());
    map
}

/// Measure an example of another package, built with the switches of this test.
pub(super) fn measured_product_in(package: &str, example: &str, plan: &[u8]) -> (Map, u64) {
    let mut cargo = Command::new(env!("CARGO"));
    cargo.args(["rustc", "-p", package]);
    measured(cargo, example, plan)
}

/// The directory of the maps, in the target directory of this test.
fn link_directory() -> PathBuf {
    let target = std::env::current_exe().unwrap();
    let dir = target.parent().unwrap();
    let profile =
        if dir.ends_with("out") && dir.ancestors().nth(3).is_some_and(|p| p.ends_with("build")) {
            dir.ancestors().nth(4).unwrap()
        } else {
            dir.parent().unwrap()
        };
    let dir = profile.parent().unwrap().join("link-map");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Link an example with a link map, run it on its plan and read the map and its size.
fn measured(mut cargo: Command, example: &str, plan: &[u8]) -> (Map, u64) {
    let dir = link_directory();
    let map = dir.join(format!("{example}.map"));
    let exe = cargo_artifacts::artifacts(
        cargo
            .current_dir(workspace())
            .args(["--release", "--quiet"])
            .args(["--message-format=json", "--example", example, "--", "-C"])
            .arg(if cfg!(target_os = "macos") {
                format!("link-arg=-Wl,-map,{}", map.display())
            } else {
                format!("link-arg=-Wl,-Map={}", map.display())
            }),
    )
    .remove(example)
    .unwrap_or_else(|| panic!("Cargo did not report the {example} executable"));
    let plan_path = dir.join(format!("{example}.plan"));
    std::fs::write(&plan_path, plan).unwrap();
    let bytes = exe.metadata().unwrap().len();
    println!("{example}: {bytes} executable bytes");
    let run = Command::new(&exe).arg(&plan_path).output().unwrap();
    assert!(
        run.status.success(),
        "{example} failed: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    (
        read_map(&String::from_utf8_lossy(&std::fs::read(&map).unwrap())),
        bytes,
    )
}
