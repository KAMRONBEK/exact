use crate::Build;
use exact_module_schema::local::shader::PACKAGE_ID;
use std::fs;

const FOG: &str = "struct Uniforms { time: f32, level: f32, tint: vec3f }
@group(0) @binding(0) var<uniform> u: Uniforms;
@fragment fn main() -> @location(0) vec4f { return vec4f(u.tint * u.level, u.time); }
";

/// Build one shader canvas, on line 6 of the app, and return its first finding.
fn finding(args: &str, wgsl: &str) -> Option<exact_diag::Diagnostic> {
    build(
        &format!("component App:\n  state level = 1\n  view:\n    column:\n      canvas surface=shader(src=\"assets/fog.wgsl\"{args}) height=80\n  derive double = 2\n  derive back = 0 - double\n"),
        wgsl,
    )
}

fn build(contract: &str, wgsl: &str) -> Option<exact_diag::Diagnostic> {
    let temp = tempfile::tempdir().unwrap();
    let built = crate::build(&options(temp.path(), contract, wgsl));
    built.findings.into_iter().next()
}

/// Write an app with the shader and return how to build it.
fn options(temp: &std::path::Path, contract: &str, wgsl: &str) -> Build {
    let app = temp.join("app");
    fs::create_dir_all(app.join("assets")).unwrap();
    fs::write(app.join("assets/fog.wgsl"), wgsl).unwrap();
    fs::write(
        app.join("app.json"),
        format!(r#"{{"name":"Fog","app":{{"id":"dev.exact.fog","name":"Fog"}},"packages":["{PACKAGE_ID}"]}}"#),
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        format!("use shader, ShaderState from \"{PACKAGE_ID}\"\n{contract}"),
    )
    .unwrap();
    Build {
        app,
        out: temp.join("out"),
        development: false,
        fragment: None,
    }
}

#[test]
fn an_embedded_shader_loads_from_the_folder_of_its_module() {
    let temp = tempfile::tempdir().unwrap();
    let contract = "component App:\n  view:\n    column:\n      canvas surface=shader(src=\"assets/fog.wgsl\", level=1, tint=[1, 1, 1]) height=80\n";
    let options = options(temp.path(), contract, FOG);
    let built = crate::build_embed(&options, &Default::default());
    assert!(built.findings.is_empty(), "{:?}", built.findings);
    let script = fs::read_to_string(options.out.join("index.js")).unwrap();
    // The runtime, and the shader's source in the markup and in the live view.
    assert_eq!(script.matches("worlds/").count(), 3);
    assert_eq!(script.matches("__BESIDE+\"worlds/").count(), 3);
    assert!(!script.contains("startWorker"), "a shader starts no worker");
}

#[test]
fn a_shaders_uniforms_are_held_to_the_canvas_arguments_at_its_line() {
    assert!(finding(
        ", level=level, tint=[1, 0.5, 0], playbackRate=double, renderScale=1 / double",
        FOG
    )
    .is_none());
    let second = format!("{FOG}@fragment fn other() -> @location(0) vec4f {{ return vec4f(); }}");
    let all = ", level=1, tint=[1, 1, 1]";
    for (args, wgsl, expected) in [
        (", level=1", FOG, "declares the uniform `tint`: write `tint=…`"),
        (", level=1, tint=[1, 1]", FOG, "`tint: vec3f` takes a list of 3 numbers"),
        (", level=\"high\", tint=[1, 1, 1]", FOG, "`level: f32` takes a number"),
        (", level=true, tint=[1, 1, 1]", FOG, "`level: f32` takes a number"),
        (", level=1, tint=[true, true, true]", FOG, "`tint: vec3f` takes a list of 3 numbers"),
        (&format!("{all}, renderScale=double"), FOG, "renderScale: expected a number above 0 and at most 1"),
        (&format!("{all}, renderScale=true"), FOG, "renderScale: expected a number above 0 and at most 1"),
        (&format!("{all}, maxFps=1.5 + 1"), FOG, "maxFps: expected a whole number of at least 0"),
        (&format!("{all}, playbackRate=back"), FOG, "playbackRate: expected a number of at least 0"),
        (", level=1, tint=[1, 1, 1], haze=1", FOG, "has no uniform `haze`; its uniforms are: time, level, tint"),
        (", level=1, tint=[1, 1, 1], time=1", FOG, "`time` is filled in by the canvas"),
        (all, &second, "assets/fog.wgsl:4:14: expected one @fragment entry and no other; found `main`, `other`"),
        (all, "nonsense", "assets/fog.wgsl:1:1:"),
    ] {
        let finding = finding(args, wgsl).expect(expected);
        assert!(finding.message.contains(expected), "{expected}: {finding:?}");
        let range = finding.range.expect("a place in the app");
        assert!(range.file.ends_with("app.contract"), "{range:?}");
        assert_eq!(range.line, 6, "{expected}");
    }
}

#[test]
fn a_shader_canvas_whose_state_is_read_has_one_place() {
    let app = |reader: &str, view: &str| {
        build(
            &format!("component App:\n{reader}  view:\n    column:\n{view}component Fog:\n  view:\n    canvas id=\"fog\" surface=shader(src=\"assets/fog.wgsl\", level=1, tint=[1, 1, 1]) height=80\n"),
            FOG,
        )
    };
    let reader = "  resource fx = exactSurface(\"fog\") as shape ShaderState\n";
    let repeated = "      for n in [1, 2] key=n:\n        Fog()\n";
    let twice = "      Fog()\n      Fog()\n";
    for view in [repeated, twice] {
        let finding = app(reader, view).expect(view);
        let expected = "one canvas outside a repeated region";
        assert!(finding.message.contains(expected), "{view}: {finding:?}");
        assert_eq!(app("", view), None, "{view}");
    }
    assert_eq!(app(reader, "      Fog()\n"), None);
}
