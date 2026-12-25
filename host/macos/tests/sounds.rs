//! AppKit sound selection (LLP 1096 D8).
use exact_macos::{
    build::{emit_links, preview_recipe_args},
    MacosAppConfig,
};
use std::path::Path;

fn plan(path: &str) -> exact_plan::Plan {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    contract::compile_path(&root.join(path)).unwrap()
}

#[test]
fn macos_links_the_player_only_for_sounds() {
    let config = MacosAppConfig::defaults_for("Pad");
    for (path, sounds) in [
        ("apps/hello/app.contract", false),
        ("semantics/corpus/actions/play-sound.contract", true),
    ] {
        for release in [true, false] {
            let plan = plan(path);
            let (product, args) = preview_recipe_args(&plan, &config, release).unwrap();
            assert_eq!(args.iter().any(|a| a.contains("exact_sounds")), sounds);
            assert!(!sounds || product.clock, "voices end on the engine's clock");
            let (header, swift) = emit_links(&product);
            assert_eq!(header.contains("_take_sounds("), sounds);
            assert_eq!(swift.contains("let takeSounds = "), sounds);
            assert_eq!(
                swift.contains("func drainSounds(_: SessionView) {}"),
                !sounds
            );
        }
    }
}

#[test]
fn macos_origins_and_worlds_refuse_sounds() {
    let plan = plan("semantics/corpus/actions/play-sound.contract");
    let app = tempfile::tempdir().unwrap();
    let keys = |origin| {
        let refusals = exact_macos::admit::check_macos_plan(&plan, app.path(), None, origin, false);
        let refusals = refusals.err().unwrap_or_default();
        refusals
            .into_iter()
            .filter_map(|r| r.key)
            .collect::<Vec<_>>()
    };
    let manifest = |worlds: &str| {
        let json = format!(r#"{{"app":{{"id":"dev.exact.pad","name":"Pad"}}{worlds}}}"#);
        std::fs::write(app.path().join("app.json"), json).unwrap();
    };
    manifest("");
    assert!(keys(false).is_empty());
    assert_eq!(keys(true), ["table.sounds"]);
    manifest(r#","worlds":{"world":"exact-game-vector-swarm"}"#);
    assert_eq!(keys(false), ["table.sounds"]);
}
