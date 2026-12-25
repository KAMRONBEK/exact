use super::*;
use crate::build::{core_archive_recipe, core_product::Own, BuildAction, CoreArchivePlan};
use serde_json::json;

const PAD: &str = "semantics/corpus/actions/play-sound.contract";

fn plan(path: &str) -> Plan {
    contract::compile_path(&crate::root().join(path)).unwrap()
}

fn select(plan: &Plan, action: BuildAction<'_>, standalone: bool) -> Result<Selected, String> {
    let mut product = Selected::of(&action);
    product.select_app_providers(plan, &json!(null), standalone)?;
    Ok(product)
}

fn linked(product: &Selected, plan: &Plan, session: &str) -> (String, String, Vec<PathBuf>) {
    let mut out = <(String, String, Vec<PathBuf>)>::default();
    let manifest = json!({"audio_session": session});
    product.link_sounds(
        "exact_worker_",
        plan,
        &manifest,
        &mut out.0,
        &mut out.1,
        &mut out.2,
    );
    out
}

#[test]
fn only_an_app_with_sounds_links_the_player() {
    let (hello, pad) = (plan("apps/hello/app.contract"), plan(PAD));
    for (plan, sounds) in [(&hello, false), (&pad, true)] {
        let product = select(plan, BuildAction::LinkOwn(Own::Core), true).unwrap();
        assert_eq!(product.config.sounds, sounds);
        let recipe = CoreArchivePlan {
            sounds: product.config.sounds,
            target: "aarch64-apple-ios".into(),
            catalogue: "rust-native".into(),
            piece: "inputs".into(),
            ..Default::default()
        };
        assert_eq!(core_archive_recipe("out", &recipe, None).is_err(), sounds);
        let args = core_archive_recipe("out", &recipe, Some("links.rs")).unwrap();
        assert_eq!(args.iter().any(|a| a.contains("exact_sounds")), sounds);
        let (header, registry, sources) = linked(&product, plan, "ambient");
        assert_eq!(sources.len(), if sounds { 2 } else { 0 });
        assert_eq!(header.contains("exact_worker_take_sounds("), sounds);
        assert_eq!(
            registry.contains(r#"let soundFiles: [String] = ["assets/tick.wav"]"#),
            sounds
        );
    }
    // Voices start and end on the engine's clock, so the host must run it.
    assert!(crate::selection::clock(&pad));
}

#[test]
fn the_manifest_chooses_the_audio_session() {
    let pad = plan(PAD);
    let product = select(&pad, BuildAction::Link, true).unwrap();
    for (session, playback, mixes) in [
        ("ambient", false, false),
        ("playback", true, false),
        ("playback-mix", true, true),
    ] {
        let expected = format!("let soundSession = (playback: {playback}, mixes: {mixes})");
        assert!(linked(&product, &pad, session).1.contains(&expected));
    }
}

/// The check refuses sounds in the same products that the build does.
#[test]
fn shared_hosts_and_worlds_refuse_sounds() {
    let pad = plan(PAD);
    let message = exact_apple_stamp::classify::unlinked_sounds(&pad)
        .unwrap()
        .1;
    for (action, standalone) in [
        (BuildAction::Link, false),
        (BuildAction::LinkOwn(Own::Seed), true),
    ] {
        assert_eq!(
            select(&pad, action, standalone).map(drop).unwrap_err(),
            message
        );
    }
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let keys = |worlds: serde_json::Value, origin| {
        let manifest = json!({"app": {"id": "dev.exact.pad", "name": "Pad"}, "worlds": worlds});
        std::fs::write(app.join("app.json"), manifest.to_string()).unwrap();
        let refusals = crate::admit::check_ios_plan(&pad, app, origin, true);
        let refusals = refusals.err().unwrap_or_default();
        refusals
            .into_iter()
            .filter_map(|r| r.key)
            .filter(|key| key.contains("sound") || key.contains("Sound"))
            .collect::<Vec<_>>()
    };
    assert!(keys(json!({}), false).is_empty());
    assert_eq!(keys(json!({}), true), ["table.sounds"]);
    let world = json!({"world": "exact-game-vector-swarm"});
    assert_eq!(keys(world, false), ["table.sounds"]);
}
