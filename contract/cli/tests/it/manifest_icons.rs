//! The PNG that a host takes from `icons` as the app's icon.
use contract::Manifest;
use std::fs;

/// The start of a PNG, up to the width in its first chunk.
fn png(width: u32) -> Vec<u8> {
    let start = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".as_slice();
    [start, &width.to_be_bytes()].concat()
}

#[test]
fn a_host_takes_the_largest_png_for_its_purpose() {
    let dir = std::env::temp_dir().join(format!("contract-manifest-icons-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let app = dir.join("app");
    fs::create_dir_all(app.join("assets")).unwrap();
    for width in [192, 512, 1024] {
        fs::write(app.join(format!("assets/{width}.png")), png(width)).unwrap();
    }
    fs::write(app.join("assets/text.png"), "text").unwrap();
    fs::write(dir.join("outside.png"), png(64)).unwrap();
    let pick = |icons: &str, purpose: &str| {
        let app_json = format!(r#"{{"app":{{"id":"test.icons","name":"Icons"}},"icons":{icons}}}"#);
        fs::write(app.join("app.json"), app_json).unwrap();
        Manifest::read(&app).unwrap().png_icon(&app, purpose)
    };

    let sizes = r#"[{"src":"assets/192.png"},{"src":"/assets/512.png"},{"src":"assets/logo.svg"},
        {"src":"assets/1024.png","purpose":"monochrome"}]"#;
    assert_eq!(pick(sizes, "any").unwrap(), Some(png(512)));
    let purposes = r#"[{"src":"assets/192.png","purpose":"maskable"},{"src":"assets/512.png","purpose":"any"}]"#;
    assert_eq!(pick(purposes, "maskable").unwrap(), Some(png(192)));
    assert_eq!(pick(purposes, "any").unwrap(), Some(png(512)));
    assert_eq!(pick(r#"[{"src":"assets/logo.svg"}]"#, "any").unwrap(), None);

    for (src, reason) in [
        ("assets/none.png", "cannot be read"),
        ("assets/text.png", "is not a PNG"),
        ("../outside.png", "is outside the app's folder"),
    ] {
        let error = pick(&format!(r#"[{{"src":"{src}"}}]"#), "any").unwrap_err();
        assert!(error.contains(src) && error.contains(reason), "{error}");
    }
    fs::remove_dir_all(dir).unwrap();
}
