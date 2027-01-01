use super::{check_stage, is_host_asset};
use sha2::Digest;
use std::fs;

#[test]
fn seeded_a_play_stage_holds_exactly_the_assets_of_its_libraries() {
    let digest = |data: &[u8]| format!("{:x}", sha2::Sha256::digest(data));
    let files = serde_json::json!({
        "assets/map/style.json": digest(b"style"),
        "assets/sign.html": digest(b"page"),
        "librender.so": digest(b"code"),
    });
    let both = serde_json::to_vec(&serde_json::json!(["digest", [], [], files])).unwrap();
    let stage = tempfile::tempdir().unwrap();
    let assets = stage.path().join("assets");
    fs::create_dir_all(assets.join("map")).unwrap();
    for (name, data) in [
        ("map/style.json", "style"),
        ("sign.html", "page"),
        ("app.plan", "plan"),
    ] {
        fs::write(assets.join(name), data).unwrap();
    }
    check_stage(stage.path(), Some(&both), None).unwrap();
    let mut kotlin = crate::native_views::packaged(Some(&both), true).unwrap();
    check_stage(stage.path(), None, Some(&kotlin)).unwrap();
    kotlin.insert("assets/sign.html".into(), digest(b"other"));
    assert!(check_stage(stage.path(), Some(&both), Some(&kotlin)).is_err());
    for (receipt, name) in [
        (None, "assets/map/style.json"),
        (Some(&both[..]), "assets/sign.html"),
    ] {
        fs::write(assets.join("sign.html"), "other").unwrap();
        let error = check_stage(stage.path(), receipt, None).unwrap_err();
        assert!(
            error.contains(&format!("unexpected hybrid APK entry {name}")),
            "{error}"
        );
    }
}

#[test]
fn seeded_no_library_can_name_a_file_of_the_host() {
    for own in [
        "assets/app.plan",
        "assets/App.PLAN",
        "assets/exactkeep.json",
        "assets/delivery.json",
        "assets/app_assets/photo.png",
        "assets/App_Assets/photo.png",
        "assets/app_assets",
        "assets/ExactImages",
        "assets/exactimages/icons/badge.svg.png",
        "assets/world.shaders",
        "assets/world.Assets",
    ] {
        assert!(is_host_asset(own), "{own}");
    }
    assert!(!is_host_asset("assets/map/app.plan"));
    assert!(!is_host_asset("assets/ExactImagesBackup"));
}

#[test]
fn apk_rejects_case_conflicts_between_library_receipts() {
    let digest = format!("{:x}", sha2::Sha256::digest(b"style"));
    let module = serde_json::to_vec(&serde_json::json!([
        "digest", [], [], {"assets/map/style.json": digest}
    ]))
    .unwrap();
    let kotlin = std::collections::BTreeMap::from([("assets/map/Style.json".into(), digest)]);
    let files = std::collections::BTreeMap::from([
        ("assets/map/style.json", b"style"),
        ("assets/map/Style.json", b"style"),
    ]);
    let error = super::check_with_extra(files, Some(&module), Some(&kotlin), |data, hash| {
        hash.update(data);
        Ok(())
    })
    .unwrap_err();
    assert!(error.contains("case"), "{error}");
}
