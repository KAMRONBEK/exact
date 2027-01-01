use super::is_outside;

#[test]
fn a_literal_file_outside_assets_is_refused_and_urls_and_bundled_paths_are_not() {
    for outside in [
        "public/logo.png",
        "logo.png",
        "./public/logo.png",
        "images/a/b.jpg",
        "assets/../public/logo.png",
        "../logo.png",
        "src/assets/logo.png",
        "public/clip.mp4",
        "assets\\logo.png",
        "assets/..",
    ] {
        assert!(is_outside(outside), "{outside} ships");
    }
    for fine in [
        "assets/logo.png",
        "./assets/logo.png",
        "assets/icons/star.svg",
        "deck/slide.png",
        "https://example.com/logo.png",
        "http://example.com/a.png",
        "symbol:heart",
        "symbol:sf/heart.text.square",
        "data:image/png;base64,iVBORw0",
        "app:/tmp/frame.jpg",
        "blob:abc",
        "/assets/photo.jpg",
        "gear",
        "",
    ] {
        assert!(!is_outside(fine), "{fine} is refused");
    }
}

#[test]
fn svg_sources_survive_substitution() {
    for (source, expected) in [
        (
            r#"component App:
  state picked = ""
  action choose():
    picked = "assets/action.svg"
  view:
    column:
      image picked
      button "Work" press=choose"#,
            "assets/action.svg",
        ),
        (
            r#"component App:
  state picked = ""
  action choose(value: string):
    let path = value
    picked = path == "" ? picked : path
  view:
    column:
      image picked
      for name in ["assets/work.svg"] key=name:
        button "Work" press=choose(name)"#,
            "assets/work.svg",
        ),
        (
            r#"component App:
  view:
    Logo()
component Logo(ext: string = "vG"):
  view:
    image `assets/sign.S${ext}`"#,
            "assets/sign.SvG",
        ),
        (
            r#"component App:
  view:
    Logo(base="deck/sign.sv")
component Logo(base: string):
  view:
    image `${base}g`"#,
            "deck/sign.svg",
        ),
        (
            r#"routes nav:
  home "/" ?photo: string = "assets/default.svg" Photo
component App:
  view:
    outlet
component Photo(photo: string):
  view:
    image photo"#,
            "assets/default.svg",
        ),
    ] {
        let file = contract_syntax::parse(source).unwrap();
        assert_eq!(super::image_svg_paths(&file), [expected]);
    }
}

#[test]
fn action_arguments_use_the_callers_bindings() {
    let file = contract_syntax::parse(
        r#"component App:
  state picked = ""
  state a = "assets/work.svg"
  action pick(a: string, b: string):
    picked = b
  view:
    column:
      image picked alt=""
      button "Work" press=pick("x", a)"#,
    )
    .unwrap();
    assert_eq!(super::image_svg_paths(&file), ["assets/work.svg"]);
}

#[test]
fn match_payload_hides_an_outer_path() {
    let file = contract_syntax::parse(
        r#"enum Choice = Home | Work(path: string)
component App:
  state picked = "assets/label.svg"
  state other = ""
  state choice = Choice.Home
  action pick():
    match choice:
      case Work(picked):
        other = picked
      case Home:
        other = "assets/home.svg"
  view:
    column:
      image other alt=""
      button picked press=pick"#,
    )
    .unwrap();
    assert_eq!(super::image_svg_paths(&file), ["assets/home.svg"]);
}
