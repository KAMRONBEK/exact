/// A preview takes the app's design and assets, whether the app or the screen's own file is named.
#[test]
fn previews_draw_the_apps_icons_and_tokens_from_either_file() {
    let dir = std::env::temp_dir().join(format!("exact3-preview-design-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("assets/icons")).unwrap();
    let write = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
    write(
        "assets/icons/paddle.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M4 4h16v16H4Z"/></svg>"#,
    );
    write(
        "app.json",
        r#"{"app": {"id": "dev.test.previews", "name": "Previews"}}"#,
    );
    write(
        "app.forma",
        "forma t\n\ntheme\n  ball.fill = #c8460b\n\nicons\n  icon.paddle = icon(svg \"icons/paddle.svg\")\n",
    );
    write(
        "app.contract",
        "use Home from \"./screens.contract\"\n\ncomponent App:\n  view:\n    Home()\n",
    );
    write(
        "screens.contract",
        r#"component Home():
  view:
    column background-color="ball.fill":
      image "symbol:icon.paddle" alt="Paddle" width=24 height=24

preview "Home":
  Home()
"#,
    );
    for file in ["app.contract", "screens.contract"] {
        let said = contract::verify_previews_path_json(&dir.join(file), None, None).unwrap();
        assert_eq!(said["previews"][0]["name"], "Home", "{file}: {said}");
        assert_eq!(said["ok"], true, "{file}: {said}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}
