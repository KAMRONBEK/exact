//! Unsaid type under the Material look is Material's type scale (LLP 1115.001
//! D4): a text style's size, line height and weight are its role's.
use super::material_tests::{id, material_process};
use super::*;
use std::fmt::Write;

fn boot(source: &str) -> Presenter<()> {
    let (p, error) = Presenter::boot_with_fixture_fonts(
        &crate::test_plan(source),
        (),
        (400., 600.),
        2.4375,
        PathBuf::new(),
        PainterChoice::Cpu,
    )
    .unwrap();
    assert!(error.is_none(), "{error:?}");
    p
}

#[test]
fn measured_material_sizes_and_line_heights_apply_at_the_device_root() {
    if !material_process() {
        return;
    }
    let source = r#"component App
  view
    column align-items="flex-start"
      text "Title" role="heading" aria-level=1 testId="title"
      text "Large" font="-exact-large-title" testId="large"
      text "Today" role="heading" aria-level=3 testId="third"
      text "Cap" font-size="min(-exact-title1, 40px)" testId="cap"
      text "Small" font-size="-exact-caption2" line-height=2 testId="small"
      text "Root" font-size="1rem" testId="root"
      text "Fixed" font-size=16 testId="fixed"
"#;
    let mut p = boot(source);
    let size = |p: &Presenter<()>, name: &str| {
        p.host()
            .kernel()
            .node(id(p, name))
            .unwrap()
            .text_style()
            .font_size
    };
    let large = Device::large_text();
    let sp = large.material_sp.as_ref().unwrap();
    for style in exact_kernel::TEXT_STYLES {
        for value in [style.material_size, style.material_line] {
            assert!(value.fract() == 0. && (value as usize) < sp.len());
        }
    }
    let height = |p: &mut Presenter<()>, name: &str| p.rect_of(id(p, name)).unwrap().3;
    assert_eq!(p.set_device(&large), None);
    assert_eq!(size(&p, "title"), sp[28]);
    let headline = height(&mut p, "title");
    assert!(
        (headline - sp[36]).abs() < 0.01,
        "28/36 sp headline height {headline}"
    );
    assert_eq!(size(&p, "third"), 35.);
    assert_eq!(size(&p, "large"), sp[36]);
    assert!((height(&mut p, "large") - 50.4).abs() < 0.01);
    assert_eq!(size(&p, "cap"), sp[28]);
    assert_eq!(size(&p, "small"), 22.);
    assert_eq!(p.rect_of(id(&p, "small")).unwrap().3, 44.);
    assert_eq!(size(&p, "root"), 28.);
    assert_eq!(size(&p, "fixed"), 16.);

    // The 44 sp line changes while every font size stays the same.
    let mut changed = large.clone();
    std::sync::Arc::make_mut(changed.material_sp.as_mut().unwrap())[44] = 51.;
    assert_eq!(p.set_device(&changed), None);
    assert_eq!(size(&p, "large"), sp[36]);
    let updated = height(&mut p, "large");
    assert!(
        (updated - 51.).abs() < 0.01,
        "updated line height {updated}"
    );
    assert_eq!(
        p.set_device(&Device {
            material_sp: None,
            ..large.clone()
        }),
        None
    );
    assert_eq!(size(&p, "title"), 49.);
    assert!((height(&mut p, "title") - 63.).abs() < 0.01);
    assert_eq!(size(&p, "cap"), 40.);
    assert_eq!(p.set_device(&large), None);
    assert_eq!(size(&p, "title"), sp[28]);
    let edit = crate::test_plan(&source.replace("Title", "Reload"));
    assert_eq!(p.reload(&edit, ()).unwrap(), ReloadResult::Applied(None));
    assert_eq!(size(&p, "title"), sp[28]);
    assert!((height(&mut p, "title") - sp[36]).abs() < 0.01);
    assert_eq!(p.set_root_font_size(16.), None);
    assert_eq!(size(&p, "title"), 28.);
    assert_eq!(height(&mut p, "title"), 36.);
    assert_eq!(p.set_root_font_size(28.), None);
    assert!((height(&mut p, "title") - sp[36]).abs() < 0.01);
    let kernel = p.host_mut().runner_mut().kernel_mut();
    let mut invalid = kernel.env();
    std::sync::Arc::make_mut(invalid.material_sp.as_mut().unwrap())[44] = f32::NAN;
    assert!(kernel.set_env(invalid).is_err());
    assert_eq!(kernel.env().material_sp, large.material_sp);
}

#[test]
fn materials_text_styles_are_its_type_scale() {
    if !material_process() {
        return;
    }
    let styles = [
        ("large-title", 36., 44., 400),
        ("title1", 28., 36., 400),
        ("title2", 24., 32., 400),
        ("title3", 22., 28., 400),
        ("headline", 16., 24., 500),
        ("body", 16., 24., 400),
        ("callout", 16., 24., 400),
        ("subheadline", 14., 20., 400),
        ("footnote", 12., 16., 400),
        ("caption1", 12., 16., 500),
        ("caption2", 11., 16., 500),
    ];
    let mut source = String::from("component App\n  view\n    column align-items=\"flex-start\"\n");
    for (name, ..) in styles {
        writeln!(
            source,
            r#"      text "{name}" font="-exact-{name}" testId="{name}""#
        )
        .unwrap();
    }
    let mut p = boot(&source);
    let mut differences = Vec::new();
    for scale in [1., 1.25] {
        assert_eq!(p.set_text_scale(scale), None);
        let root = p.host().kernel().root_font_size();
        assert_eq!(root, 16. * scale);
        for (name, size, line, weight) in styles {
            let node = id(&p, name);
            let style = p.host().kernel().node(node).unwrap().text_style();
            let height = p.rect_of(node).unwrap().3;
            let expected = (size * scale, line * scale, weight);
            let actual = (style.font_size, height, style.font_weight);
            if actual.0 == expected.0
                && (actual.1 - expected.1).abs() < 0.01
                && actual.2 == expected.2
            {
                continue;
            }
            differences.push(format!(
                "{name} at root {root}: expected {expected:?}, got {actual:?}"
            ));
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn material_type_bindings_and_text_share_the_styles_line_height() {
    if !material_process() {
        return;
    }
    let dir = crate::TestDir::new("exact-painted-material-type");
    std::fs::write(
        dir.join("app.forma"),
        "forma t\n\ntheme\n  type.label = -exact-body system-ui\n  type.heading = -exact-title1 system-ui\n  type.normal = -exact-body/normal system-ui\n",
    )
    .unwrap();
    let plan = contract::compile_path_source(
        &dir.join("app.contract"),
        r#"component App
  view
    column
      text "Heading" font="type.heading"
      text "Label" font="type.label" testId="label"
      text "Normal" font="type.normal"
"#,
    )
    .unwrap()
    .encode();
    let (mut p, error) = Presenter::boot_with_fixture_fonts(
        &plan,
        (),
        (400., 600.),
        2.4375,
        PathBuf::new(),
        PainterChoice::Cpu,
    )
    .unwrap();
    assert!(error.is_none(), "{error:?}");
    let label = id(&p, "label");
    let (_, _, _, height) = p.rect_of(label).unwrap();
    let mut forma = p.host_mut().runner_mut().forma();
    let font = forma.font("type.label", exact_runner::Place::Root).unwrap();
    assert_eq!(font.line_height, Some(f64::from(height)));
    assert_eq!(font.line_height, Some(24.));
    let normal = forma
        .font("type.normal", exact_runner::Place::Root)
        .unwrap();
    assert_eq!(normal.line_height, None);
    assert_eq!(p.set_device(&Device::large_text()), None);
    let height = p.rect_of(label).unwrap().3;
    let mut forma = p.host_mut().runner_mut().forma();
    let font = forma.font("type.label", exact_runner::Place::Root).unwrap();
    assert_eq!(font.size, 28.);
    assert_eq!(font.line_height, Some(36.));
    assert_eq!(height, 36.);
    let title = forma
        .font("type.heading", exact_runner::Place::Root)
        .unwrap();
    assert!((title.size - 37.333).abs() < 0.01);
    assert!((title.line_height.unwrap() - 43.314).abs() < 0.01);
}
