use super::*;

const DRAWING: &str = r##"theme:
  surface="-exact-secondary-grouped-background"
component App:
  view:
    svg width=60 height=20 viewBox="0 0 60 20":
      linearGradient id="g":
        stop stop-color="-exact-system-red"
        stop offset=1 stop-color="surface"
      rect width=20 height=20 fill="surface" stroke="-exact-secondary-label"
      rect x=20 width=20 height=20 fill="canvas"
      rect x=40 width=20 height=20 fill="url(#g)"
"##;

fn role(name: &str) -> u8 {
    roles::role(name).unwrap() + 1
}

#[test]
fn every_role_that_uikit_has_a_colour_for_names_a_property() {
    let all = all();
    for (id, row) in exact_kernel_style::COLOR_ROLES.iter().enumerate() {
        let tint = row.ios.starts_with('@');
        assert_eq!(all.contains(&(id as u8 + 1)), !tint, "{}", row.name);
    }
    let two = swift(&BTreeSet::from([role("Canvas"), role("-exact-system-red")]));
    assert_eq!(two.matches("case ").count(), 2);
    assert!(two.contains(": return .systemBackground\n") && two.contains(": return .systemRed\n"));
}

#[test]
fn a_drawing_names_the_colours_that_it_paints() {
    let plan = contract::compile(DRAWING).unwrap();
    let named = [
        "-exact-secondary-grouped-background",
        "-exact-secondary-label",
        "Canvas",
        "-exact-system-red",
    ]
    .map(role);
    assert_eq!(
        exact_vector::uikit_system_colors(&plan),
        BTreeSet::from(named)
    );
    // A shared host draws the plans of other apps too.
    for (reloadable, expected) in [(false, BTreeSet::from(named)), (true, all())] {
        let (mut hooks, mut sources) = Default::default();
        crate::build::swift_hooks::window_hooks::attach_effect_hosts(
            &mut hooks,
            &plan,
            false,
            reloadable,
            &mut sources,
        );
        assert_eq!(hooks.vector_colours, expected);
    }
    // The uniform renderer asks one function for them, and only while the contrast is raised.
    let mut sources = Vec::new();
    let mut hooks = crate::build::swift_hooks::SwiftHooks {
        uniform: true,
        ..Default::default()
    };
    attach_colours(&mut hooks, &plan, false, false, &mut sources);
    assert_eq!(hooks.background_colours, BTreeSet::from(named));
    assert!(sources.iter().any(|p| p.ends_with("UniformContrast.swift")));

    let plain = contract::compile(include_str!("../../../../apps/apple-vectors/app.contract"));
    assert!(exact_vector::uikit_system_colors(&plain.unwrap()).is_empty());
}

#[test]
fn only_a_system_colour_selects_its_reader() {
    let links = |body: &str, reloadable| {
        let source = format!("theme:\n  card=\"-exact-fill\"\n  -exact-label=\"#112233\"\ncomponent App:\n  state on = false\n  state ink = \"card\"\n  state pick: string? = none\n  action set(next: string):\n    ink = next\n  view:\n    view width=4 height=4 {body}\n");
        let plan = contract::compile(&source).unwrap();
        let (mut hooks, mut sources) = Default::default();
        crate::build::swift_hooks::window_hooks::attach_effect_hosts(
            &mut hooks,
            &plan,
            false,
            reloadable,
            &mut sources,
        );
        let linked = sources
            .iter()
            .any(|p| p.ends_with("SystemBackground.swift"));
        assert_eq!(linked, !hooks.background_colours.is_empty(), "{body}");
        assert!(
            reloadable || !crate::selection::native_hints(&plan),
            "{body}"
        );
        hooks.background_colours
    };
    let [canvas, fill] = ["Canvas", "-exact-fill"].map(role);
    for (body, roles) in [
        ("background-color=\"Canvas\"", vec![canvas]),
        ("background-color=\"card\"", vec![fill]),
        (
            "background-color=(on ? \"card\" : \"Canvas\")",
            vec![canvas, fill],
        ),
        // Only a token of the design can name a role through state.
        ("background-color=ink", vec![fill]),
        ("background-color=(pick ?? \"Canvas\")", vec![canvas, fill]),
        ("background-color=\"-exact-label\"", vec![]),
        ("background-color=\"light-dark(#ffffff, #000000)\"", vec![]),
        ("background-color=\"AccentColor\"", vec![]),
        ("border=\"1px solid Canvas\"", vec![canvas]),
        ("color=\"card\"", vec![fill]),
    ] {
        assert_eq!(links(body, false), BTreeSet::from_iter(roles), "{body}");
        assert_eq!(links(body, true), all());
    }
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app.contract");
    std::fs::write(
        &app,
        "component App:\n  view:\n    text \"Hi\" color=\"brand\"\n",
    )
    .unwrap();
    let design = "forma modes

axes
  look = plain | quiet

theme
  muted = -exact-secondary-label
  brand = #112233
    when look=quiet: muted
";
    std::fs::write(dir.path().join("app.forma"), design).unwrap();
    let plan = contract::compile_path(&app).unwrap();
    assert_eq!(
        exact_core_link::system_backgrounds(&plan),
        BTreeSet::from([role("-exact-secondary-label")])
    );
    let table = backgrounds(&BTreeSet::from([canvas, role("-exact-secondary-label")]));
    let cases = [
        "(0xffffffff, 0x000000ff): return .systemBackground\n",
        "(0x3c3c4399, 0xebebf599): return .secondaryLabel\n",
    ];
    assert!(cases.iter().all(|case| table.contains(case)), "{table}");
}

/// Mac Catalyst runs the UIKit view itself without a simulator.
#[cfg(target_os = "macos")]
#[test]
fn a_drawing_follows_the_appearance_and_the_contrast_of_its_view() {
    use crate::root;
    use std::{fs, process::Command};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let drawing = DRAWING.replace("  view:", "  state on = true\n  view:")
        + "      rect width=20 height=20 fill=(on ? \"-exact-secondary-label\" : \"#abcdef\")\n";
    let plan = contract::compile(&drawing).unwrap();
    let embedded = crate::build::native_session::Host::default()
        .appearance()
        .visual_effects()
        .native_hints()
        .accessibility()
        .emit(&plan)
        .unwrap();
    let bytes = embedded.vectors.unwrap();
    assert_eq!(bytes, exact_vector::bake_uikit(&plan).unwrap());
    fs::write(path.join("drawing"), &bytes[12..]).unwrap();
    let colours = swift(&vectors(&plan));
    assert!(embedded.swift.contains(&colours));
    fs::write(path.join("colours.swift"), colours).unwrap();
    let sdk = Command::new("xcrun")
        .args(["--sdk", "macosx", "--show-sdk-path"])
        .output()
        .unwrap();
    let sdk = String::from_utf8(sdk.stdout).unwrap();
    let sdk = sdk.trim();
    let support = format!("{sdk}/System/iOSSupport");
    let arch = if cfg!(target_arch = "x86_64") {
        "x86_64"
    } else {
        "arm64"
    };
    let build = |out: &str, flags: &[&str]| {
        assert!(Command::new("xcrun")
            .args(["--sdk", "macosx", "swiftc", "-sdk", sdk, "-target"])
            .arg(format!("{arch}-apple-ios17.0-macabi"))
            .args(["-F", &format!("{support}/System/Library/Frameworks")])
            .args(["-L", &format!("{support}/usr/lib")])
            .args([
                "-suppress-warnings",
                "-swift-version",
                "5",
                "-parse-as-library"
            ])
            .args(["-D", "VECTOR_GRADIENTS"])
            .args(flags)
            .args(
                ["VectorRecord", "VectorView", "VectorGradients"]
                    .map(|n| root().join(format!("apple/vectors/swift/{n}.swift")))
            )
            .arg(root().join("apple/tool/tests/vectors/SystemColours.swift"))
            .args(["colours.swift", "-o", out])
            .current_dir(path)
            .status()
            .unwrap()
            .success());
        let run = Command::new(path.join(out)).current_dir(path).status();
        assert!(run.unwrap().success(), "{out}");
    };
    build("draw", &["-D", "VECTOR_SYSTEM_COLOURS"]);
    // A reader without the colours refuses the drawing.
    build("refuse", &[]);
}

#[test]
fn a_bound_fill_keeps_the_role_even_when_a_literal_has_the_same_pair() {
    use exact_core_engine::{CoreEngine, HostInputs};
    use exact_core_plan::{native_tables::NativeTables, StyleColumn};
    use exact_engine_api::{
        Acknowledgement, Answered, Engine, Event, Measurement, Metrics, Question, StyledPlatform,
        Verdict, Viewport,
    };
    struct Text;
    impl StyledPlatform for Text {
        fn measure(&self, _: &Measurement<'_>) -> Metrics {
            Metrics::new(40., 20., 15.)
        }
    }
    let plan = contract::compile(r##"theme:
  ink="-exact-secondary-label"
component App:
  state system = false
  action toggle:
    system = !system
  view:
    column:
      svg width=20 height=20:
        rect testId="sample" width=20 height=20 fill=(system ? "ink" : "light-dark(#3c3c4399, #ebebf599)")
      button "Toggle" press=toggle testId="toggle"
"##).unwrap();
    let id = role("-exact-secondary-label");
    let product = exact_core_link::emit_uikit(&plan, false, false, true, false).unwrap();
    assert!(product.contains(&format!("VectorColor::Role({id})")));
    let inputs = HostInputs {
        viewport: Viewport {
            width: 390.,
            height: 844.,
            font: 17.,
        },
        platform: Box::new(Text),
        column: StyleColumn::Ios,
    };
    let mut links = exact_core_link::dynamic_images(inputs.column);
    links.native = Some(&NativeTables::UIKIT_TEST);
    let mut engine = CoreEngine::selected(plan.clone(), 1, inputs, links).unwrap();
    engine.open("/").unwrap();
    let mut find = |id: &str| {
        let Ok(Answered::Node(Some(node))) = engine.sync(Question::Find { test_id: id.into() })
        else {
            panic!("{id}")
        };
        node
    };
    let (sample, toggle) = (find("sample"), find("toggle"));
    let literal = (1, 0x3c3c4399, 0xebebf599);
    for (step, expected) in [literal, (2, id.into(), id.into()), literal]
        .into_iter()
        .enumerate()
    {
        if step != 0 {
            assert_eq!(engine.post(Event::Press { node: toggle }), Verdict::Queued);
            assert_eq!(engine.run(), Verdict::Accepted);
        }
        if let Some(revision) = engine.take_revision().unwrap() {
            let header = &revision.header;
            let seen = Acknowledgement::new(header.session, header.revision, header.generation);
            assert_eq!(engine.acknowledge(seen), Verdict::Accepted);
        }
        let rows = engine.image_and_vector_rows().unwrap().1;
        assert_eq!(
            rows.iter().find(|row| row.node == sample).unwrap().fill,
            expected
        );
    }
    assert_eq!(vectors(&plan), BTreeSet::from([id]));
}

#[test]
fn only_backdrops_naming_a_colour_for_this_host_link_the_lookup() {
    for color in [
        "#ff00ff",
        "veil",
        "-exact-platform-color(ios systemTealColor, #ff00ff)",
    ] {
        let plan = contract::compile(&format!(
            r#"theme:
  veil="-exact-platform-color(ios tintColor, #ff00ff)"
component App:
  view:
    dialog aria-label="Grid":
      ::backdrop:
        background-color="{color}"
      text "Grid"
"#
        ))
        .unwrap();
        for (mac, host) in [(true, "macos"), (false, "ios")] {
            let named = exact_core_plan::backdrops::names_colour(&plan, host);
            assert_eq!(named, !mac && color != "#ff00ff");
            let mut swift = String::new();
            if named {
                emit_backdrop_colours(mac, &mut swift);
            }
            assert_eq!(swift.contains("exact_snapshot_backdrop_colour"), named);
            assert_eq!(swift.contains("systemTealColor"), named);
        }
    }
}

#[test]
fn platform_paint_links_only_the_host_and_properties_that_use_it() {
    let plan = |view| {
        contract::compile(&format!(
            r#"theme:
  dot="-exact-platform-color(ios systemTealColor, #ff00ff)"
component Board:
  view:
    {view}
"#
        ))
        .unwrap()
    };
    for (view, ios, mac) in [
        (r##"text "Dot" color="#112233""##, false, false),
        (r#"text "Dot" color="dot""#, true, false),
        (r#"text "Dot" text-decoration="underline dot""#, true, false),
        (r#"box background-color="dot""#, true, false),
        (
            r#"text "Grid" text-decoration-line="underline" text-decoration-color="dot""#,
            true,
            false,
        ),
        (
            r#"box background-image="linear-gradient(dot, transparent)""#,
            true,
            false,
        ),
        (
            r#"box background-image="radial-gradient(red, blue)""#,
            false,
            false,
        ),
        (
            r#"box background-image="radial-gradient(-exact-platform-color(macos systemTealColor, red), blue)""#,
            false,
            true,
        ),
        (
            r#"box background-color="-exact-platform-color(macos systemOrangeColor, #ff00ff)""#,
            false,
            true,
        ),
    ] {
        let plan = plan(view);
        for (host, expected) in [("ios", ios), ("macos", mac)] {
            assert_eq!(
                exact_core_plan::uses_platform_paint(&plan, host),
                expected,
                "{host}: {view}"
            );
        }
    }
    let mut swift = String::new();
    emit_backdrop_colours(false, &mut swift);
    emit_platform_paint(false, true, true, false, &mut swift);
    assert_eq!(swift.matches("private let backdropClasses").count(), 1);
    assert!(swift.contains("exact_snapshot_platform_paint"));
    assert!(!swift.contains("exact_uniform_platform_paint"));
}

#[test]
fn only_a_platform_gradient_links_the_mixer_in_apps_and_embedded_views() {
    for (image, named, layers) in [
        ("linear-gradient(dot, transparent)", true, false),
        ("linear-gradient(red, blue)", false, false),
        ("radial-gradient(0px 10px, red, dot)", true, true),
    ] {
        let plan = contract::compile(&format!(
            r#"theme:
  dot="-exact-platform-color(ios systemTealColor, red)"
component Board:
  view:
    box width=40 height=20 background-color="dot" background-image="{image}"
"#
        ))
        .unwrap();
        let embedded = crate::build::native_session::Host::default()
            .appearance()
            .visual_effects()
            .native_hints()
            .emit(&plan)
            .unwrap();
        let mut hooks = crate::build::swift_hooks::SwiftHooks {
            platform_paint: true,
            ..Default::default()
        };
        let mut app = Vec::new();
        crate::build::swift_hooks::window_hooks::attach_effect_hosts(
            &mut hooks, &plan, false, false, &mut app,
        );
        assert_eq!(
            embedded
                .required_sources
                .iter()
                .any(|p| p.ends_with("BackgroundLayers.swift")),
            layers
        );
        let mut uniform = Vec::new();
        hooks.uniform = true;
        crate::build::swift_hooks::window_hooks::attach_gradients(
            &hooks,
            &plan,
            false,
            &mut uniform,
        );
        for files in [embedded.required_sources, app, uniform] {
            let has = |name: &str| files.iter().any(|p| p.ends_with(name));
            assert_eq!(has("GradientPaint.swift"), named, "{image}");
            assert!(
                has("NativeGradient.swift") && has("UIKitGradient.swift"),
                "{image}"
            );
        }
        assert_eq!(
            embedded.required_cfgs.contains(&"exact_background_layers"),
            layers
        );
    }
}

#[test]
fn a_balanced_paragraph_with_named_lines_links_the_run_reader() {
    let plan = contract::compile(
        r#"theme:
  dot="-exact-platform-color(ios systemTealColor, magenta)"
  edge="-exact-platform-color(ios systemOrangeColor, magenta)"
component Board:
  state swap = false
  view:
    text width=300 text-wrap-style="balance":
      text "Grid "
      text "colour" text-decoration-line="underline" text-decoration-color=(swap ? "edge" : "dot")
"#,
    )
    .unwrap();
    let (_, _, _, _, mut sources) = crate::build::core_product_tier2_plan_check(&plan);
    crate::build::swift_link::text_sources(&mut sources, true, true, &plan, None);
    for name in ["GlyphTextView.swift", "InlineParagraph.swift"] {
        assert!(sources.iter().any(|path| path.ends_with(name)), "{name}");
    }
}

#[test]
fn balanced_text_without_styling_links_the_paint_fallback_once() {
    for appearance in [false, true] {
        let mut swift = String::new();
        crate::build::swift_hooks::SwiftHooks {
            tier2_text: true,
            appearance,
            ..Default::default()
        }
        .emit(&mut swift);
        // Style.swift brings its own.
        assert_eq!(swift.contains("func platformPair<"), !appearance);
    }
}
