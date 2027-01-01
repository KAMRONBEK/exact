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

#[test]
fn image_paths_in_top_level_declarations() {
    for (declaration, source) in [
        (
            r#"fn at(x: string, y: string) -> string = "assets/work.svg""#,
            r#"at("a", "b")"#,
        ),
        (r#"fn mark() -> string = "assets/work.svg""#, "mark()"),
        (r#"data mark: string = "assets/work.svg""#, "mark"),
    ] {
        let file = contract_syntax::parse(&format!(
            "{declaration}\ncomponent App:\n  view:\n    image {source} alt=\"\"\n"
        ))
        .unwrap();
        let images = super::SvgImages::collect(&file);
        assert_eq!(images.paths, ["assets/work.svg"], "{source}");
        assert!(
            !images.direct(std::path::Path::new("assets/work.svg")),
            "{source}"
        );
    }
}

#[test]
fn function_results_keep_file_data_and_caller_arguments_in_scope() {
    let file = contract_syntax::parse(
        r#"data home: string = "assets/home.svg"
fn selectMark(active: bool, mark: string) -> string = active ? mark : home
component App:
  state home = "assets/work.svg"
  view:
    column:
      image selectMark(true, home) alt=""
      image selectMark(false, "assets/other.svg") alt="""#,
    )
    .unwrap();
    assert_eq!(
        super::image_svg_paths(&file),
        ["assets/work.svg", "assets/home.svg", "assets/other.svg"]
    );
}

#[test]
fn shared_and_recursive_image_helpers_visit_each_result_once() {
    for declarations in [
        r#"fn leaf() -> string = "assets/work.svg"
fn pair(b: bool) -> string = b ? leaf() : leaf()
fn root(b: bool) -> string = b ? pair(b) : pair(b)"#,
        r#"fn root(b: bool) -> string = b ? root(b) : (b ? root(b) : "assets/work.svg")"#,
    ] {
        let file = contract_syntax::parse(&format!(
            "{declarations}\ncomponent App:\n  view:\n    image root(true) alt=\"\"\n"
        ))
        .unwrap();
        let mut paths = vec![];
        super::Scope::collect(&file, &file.components[0], &mut |expr, _| {
            paths.extend(super::literal(expr));
        });
        assert_eq!(paths, ["assets/work.svg"]);
    }
}

#[test]
fn recursive_calls_do_not_cache_partial_image_results() {
    let file = contract_syntax::parse(
        r#"fn first(x: string) -> string = true ? second(x) : x
fn second(x: string) -> string = first(x)
component App:
  view:
    column:
      image first("assets/home.svg")
      image second("assets/work.svg")"#,
    )
    .unwrap();
    assert_eq!(
        super::image_svg_paths(&file),
        ["assets/home.svg", "assets/work.svg"]
    );
}

#[test]
fn image_paths_keep_each_instances_writes_after_call_sharing_starts() {
    let padding = "      text \"\"\n".repeat(8_200);
    let file = contract_syntax::parse(&format!(
        r#"component App:
  view:
    column:
{padding}      Picker(path="assets/a.svg")
      image "assets/middle.svg"
      Picker(path="assets/b.svg")
component Picker(path: string):
  state picked = ""
  action choose:
    picked = path
  view:
    column:
      image picked
      button "Choose" press=choose
"#
    ))
    .unwrap();
    let mut separate = Vec::new();
    super::visit_svg_images(&file, |_, path, _, direct| {
        assert_eq!(direct, path == "assets/middle.svg");
        separate.push(path.to_owned());
    });
    assert_eq!(
        separate,
        ["assets/a.svg", "assets/middle.svg", "assets/b.svg"]
    );
    assert_eq!(super::image_svg_paths(&file), separate);
}
