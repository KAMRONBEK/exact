use sha2::{Digest, Sha256};
use std::{fs, path::Path};

#[test]
#[ignore = "Publishes the drawing fixture for the browser commit-window check"]
fn publish_commit_window_drawing() {
    let output = std::env::var_os("EXACT_COMMIT_WINDOWS_DRAWING")
        .expect("Set EXACT_COMMIT_WINDOWS_DRAWING to a fresh output directory");
    let output = Path::new(&output);
    publish(
        output,
        include_str!("commit-windows/drawing/app.contract"),
        BLANK,
    );
}

const BLANK: &str = r#"(func (export "draw_run") (param i32 i32 i32) (result i32) i32.const 0)"#;

/// The home page publishes without the drawing, so its field needs no writer.
#[test]
fn a_static_page_keeps_the_readonly_warning_of_a_page_that_draws() {
    let temp = tempfile::tempdir().unwrap();
    let source = r#"routes nav
  home "/" render=build
  draw "/items/:id" render=request
component App
  view
    column
      if top(nav).name == "home"
        text "Home"
      if top(nav).name == "draw"
        canvas surface=paint(0) width=120 height=64
        input value=top(nav).url aria-label="Address"
"#;
    let [release, _] = publish(temp.path(), source, BLANK);
    let ids: Vec<_> = release.findings.iter().map(|f| f.id.as_str()).collect();
    assert_eq!(ids, ["web.control-readonly"]);
}

pub(super) const PIXELS: &str = r#"(func (export "draw_rgba") (param $input i32) (param i32) (param $out i32) (param $bytes i32) (result i32)
    (local $at i32) (local $param i32)
    (local.set $param (i32.trunc_f64_u (f64.load offset=24 (local.get $input))))
    (loop $next
        (i32.store (i32.add (local.get $out) (local.get $at))
            (i32.or (i32.const 0xff000000) (i32.add (local.get $at) (local.get $param))))
        (local.set $at (i32.add (local.get $at) (i32.const 4)))
        (br_if $next (i32.lt_u (local.get $at) (local.get $bytes))))
    (i32.sub (local.get $bytes) (i32.eq (local.get $param) (i32.const 2))))"#;

#[test]
fn publish_pixel_drawer() {
    let temp = tempfile::tempdir().unwrap();
    let output = std::env::var_os("EXACT_PIXEL_DRAWING");
    publish(
        output.as_deref().map(Path::new).unwrap_or(temp.path()),
        include_str!("commit-windows/drawing/pixels.contract"),
        PIXELS,
    );
}

/// The module of a drawer whose surface takes one number.
pub(super) fn drawer(draw: &str) -> Vec<u8> {
    let signature = r#"{"version":3,"args":[{"Scalar":"Number"}]}"#;
    let mut hash = Sha256::new();
    hash.update(b"exact-rectangle-drawer\0");
    hash.update(signature);
    let id = u32::from_le_bytes(hash.finalize()[..4].try_into().unwrap());
    let signature = signature
        .bytes()
        .map(|byte| format!("\\{byte:02x}"))
        .collect::<String>();
    wat::parse_str(format!(
        r#"(module
            (@custom "exact.drawer.layout" "{signature}")
            (memory (export "memory") 1 1)
            (global (export "__heap_base") i32 (i32.const 256))
            (func (export "draw_layout") (result i32) i32.const {id})
            {draw})"#
    ))
    .unwrap()
}

fn publish(output: &Path, source: &str, draw: &str) -> [exact_op::Envelope; 2] {
    let app = output.join("app");
    fs::create_dir_all(&app).unwrap();
    fs::write(
        app.join("app.json"),
        include_str!("commit-windows/drawing/app.json"),
    )
    .unwrap();
    fs::write(app.join("app.contract"), source).unwrap();
    fs::write(app.join("paint.wasm"), drawer(draw)).unwrap();
    [("release", false), ("development", true)].map(|(mode, development)| {
        let result = exact_static_web::build(&exact_static_web::Build {
            app: app.clone(),
            out: output.join(mode),
            development,
            fragment: None,
        });
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        result
    })
}
