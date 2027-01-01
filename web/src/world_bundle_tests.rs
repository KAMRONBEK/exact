use super::*;
use std::fs;

#[test]
fn world_prefix_stays_on_origin_and_inside_the_deployment() {
    assert_eq!(url_prefix("/").unwrap(), "");
    for path in ["/games/vfx", "/games/vfx/"] {
        assert_eq!(url_prefix(path).unwrap(), "/games/vfx");
    }
    for path in [
        "", "vfx", "//host", "/a//b", "/.", "/a/..", "/%2e%2e", "/a?b", "/a#b", r"/\host",
    ] {
        assert!(url_prefix(path).is_err(), "{path}");
    }
}

#[test]
fn listed_game_files_share_an_address_and_remain_inside_the_bundle() {
    let app = tempfile::tempdir().unwrap();
    let dir = app.path().join("preview");
    fs::create_dir_all(dir.join("chunks")).unwrap();
    fs::write(
        dir.join("embed.mjs"),
        b"export { mount } from './chunks/game.mjs'",
    )
    .unwrap();
    fs::write(dir.join("chunks/game.mjs"), b"first").unwrap();
    fs::write(dir.join("unused"), b"unlisted").unwrap();
    let manifest = |list: &[&str]| {
        fs::write(
            dir.join("bridge.json"),
            serde_json::json!({"files":list}).to_string(),
        )
        .unwrap();
    };
    let stage = || {
        let (mut inputs, mut assets) = (Files::new(), Files::new());
        let url = publish(app.path(), "preview", false, &mut inputs, &mut assets)?;
        Ok::<_, String>((url.url, inputs, assets))
    };
    manifest(&["embed.mjs", "chunks/game.mjs", "bridge.json"]);
    let (url, inputs, assets) = stage().unwrap();
    let prefix = url.strip_suffix("embed.mjs").unwrap();
    assert_eq!(assets.len(), 3);
    assert_eq!(assets[&format!("{prefix}chunks/game.mjs")], b"first");
    assert!(inputs.contains_key("preview/bridge.json"));
    assert!(!inputs.contains_key("preview/unused"));
    fs::write(dir.join("chunks/game.mjs"), b"second").unwrap();
    assert_ne!(stage().unwrap().0, url);
    fs::remove_file(dir.join("chunks/game.mjs")).unwrap();
    assert!(stage().is_err());
    let late = || {
        let mut assets = Files::new();
        let delivery = publish(app.path(), "preview", true, &mut Files::new(), &mut assets)?;
        Ok::<_, String>((delivery.url, assets))
    };
    let (marker, pending) = late().unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[&marker], b"null");
    fs::write(dir.join("chunks/game.mjs"), b"ready").unwrap();
    let (ready, assets) = late().unwrap();
    let digest: String = serde_json::from_slice(&assets[&marker]).unwrap();
    assert_eq!(ready, format!("worlds/{digest}/embed.mjs"));
    manifest(&["absent", "embed.mjs", "../app.json"]);
    assert!(late().unwrap_err().contains("../app.json"));
    manifest(&["embed.mjs", "../app.json"]);
    assert!(stage().unwrap_err().contains("../app.json"));
    manifest(&["chunks/game.mjs"]);
    assert!(stage().unwrap_err().contains("embed.mjs"));
}
