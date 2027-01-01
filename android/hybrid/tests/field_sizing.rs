//! Hostless admission, layout, wire, and P9 Hello-isolation tests for Android
//! `field-sizing="content"` (`LLP 1245.001`).

#[cfg(all(exact_android_canvas, exact_native, exact_field_sizing))]
mod wire;

use exact_core_plan::{AdmissionHost, StyleColumn};
use std::fs;
use std::path::PathBuf;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn composer() -> exact_plan::Plan {
    contract::compile(
        r#"component App:
  state draft = ""
  action edit(v: string):
    draft = v
  view:
    textarea aria-label="Composer" field-sizing="content" value=draft input=edit
"#,
    )
    .expect("compile valid content-sized textarea")
}

#[test]
fn android_canvas_admits_controlled_content_sizing_and_refuses_invalid_or_portable() {
    let valid = composer();
    let links = exact_core_link::dynamic(StyleColumn::Web);
    let android = links
        .admit_on(AdmissionHost::AndroidCanvas, &valid, |_, _| {})
        .expect("admit on AndroidCanvas");
    assert!(
        android.missing.is_empty(),
        "AndroidCanvas must admit valid field-sizing=\"content\", missing: {:?}",
        android.missing
    );
    let portable = links
        .admit_on(AdmissionHost::Portable, &valid, |_, _| {})
        .expect("admit on Portable");
    assert!(
        portable.missing.contains_key("style.field_sizing"),
        "Portable host must continue refusing style.field_sizing: {:?}",
        portable.missing
    );

    // D1: dynamic mode, missing value, change-only draft, and single-line <input> are refused.
    for declaration in [
        r#"textarea aria-label="Draft" field-sizing="content" value=draft change=edit"#,
        r#"textarea aria-label="Draft" field-sizing="content" input=edit"#,
        r#"textarea aria-label="Draft" field-sizing=mode value=draft input=edit"#,
        r#"input aria-label="Draft" field-sizing="content" value=draft input=edit"#,
    ] {
        let source = format!(
            r#"component App:
  state draft = ""
  state mode = "content"
  action edit(v: string):
    draft = v
  view:
    {declaration}
"#
        );
        let plan = contract::compile(&source).expect("compile invalid declaration");
        let adm = links
            .admit_on(AdmissionHost::AndroidCanvas, &plan, |_, _| {})
            .expect("inspect invalid declaration");
        assert!(
            adm.missing.contains_key("value.style.field_sizing"),
            "AndroidCanvas must refuse `{declaration}` with value.style.field_sizing, got {:?}",
            adm.missing
        );
    }
}

fn address() -> exact_plan::Plan {
    contract::compile(
        r#"component App:
  state address = ""
  state applied = ""
  action apply:
    applied = address
  view:
    column width="100%":
      input testId="address" aria-label="Address" bind=address -exact-text-axis="vertical" field-sizing="content" width="100%" max-height="5rem" enterkeyhint="done" submit=apply box-sizing="border-box" flex="none" border-width=0 padding=0 font-size=16 line-height="20px"
      text "Footer" testId="footer"
      text applied testId="applied"
"#,
    )
    .expect("compile a vertical input")
}

#[test]
fn explicit_fixed_sizing_keeps_a_single_line_editor() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("app.contract");
    fs::write(
        &file,
        r#"component App:
  view:
    input aria-label="Search" field-sizing="fixed" placeholder="Search by title or author":
      ::placeholder:
        font-size=16
"#,
    )
    .unwrap();
    let contract::PortCompiled::Ordinary(plan, _) =
        contract::compile_path_ported_for_target(&file, "android").unwrap()
    else {
        panic!("expected an ordinary plan")
    };
    let links = exact_core_link::dynamic(StyleColumn::Web);
    for host in [
        AdmissionHost::AndroidCanvas,
        AdmissionHost::UIKit,
        AdmissionHost::AppKit,
    ] {
        let admission = links.admit_on(host, &plan, |_, _| {}).unwrap();
        assert!(admission.missing.is_empty(), "{:?}", admission.missing);
    }
    assert!(!exact_core_link::plan_uses_growing_textarea(&plan));
    assert!(!exact_core_link::plan_uses_vertical_input(&plan));
}

#[test]
fn apple_and_android_admit_a_vertical_input() {
    let plan = address();
    let links = exact_core_link::dynamic(StyleColumn::Web);
    let missing = |host| links.admit_on(host, &plan, |_, _| {}).unwrap().missing;
    let android = missing(AdmissionHost::AndroidCanvas);
    assert!(android.is_empty(), "{android:?}");
    for host in [AdmissionHost::UIKit, AdmissionHost::AppKit] {
        let absent = missing(host);
        assert!(absent.is_empty(), "{absent:?}");
    }
    for host in [AdmissionHost::Portable, AdmissionHost::Gtk] {
        assert!(missing(host).contains_key("prop.textAxis"));
    }
    assert!(exact_core_link::plan_uses_vertical_input(&plan));
    assert!(exact_core_link::plan_uses_growing_textarea(&plan));
    assert!(!exact_core_link::plan_uses_vertical_input(&composer()));
}

#[test]
fn only_content_sizing_selects_the_growing_editor_without_expanding_paged_code() {
    let root = repo();
    let hello =
        contract::compile_path(&root.join("apps/hello/app.contract")).expect("compile apps/hello");
    assert!(
        !exact_core_link::plan_uses_growing_textarea(&hello),
        "apps/hello must not select Android field-sizing (P9)"
    );

    let fixed = contract::compile(
        r#"component App:
  state draft = ""
  action edit(v: string):
    draft = v
  view:
    textarea aria-label="Notes" field-sizing="fixed" rows=3 value=draft input=edit
"#,
    )
    .expect("compile fixed textarea");
    assert!(
        !exact_core_link::plan_uses_growing_textarea(&fixed),
        "field-sizing=\"fixed\" must not select growing textarea support (P9)"
    );

    let growing = composer();
    assert!(exact_core_link::plan_uses_growing_textarea(&growing));

    if exact_plan::code_pool::PAGING_AVAILABLE {
        use exact_plan::{table_id, Opcode, Plan};
        for (mut plan, selected) in [(fixed, false), (growing, true)] {
            plan.code_mut().resize(65_537, Opcode::Return as u8);
            let paged = Plan::decode_admitted::<{ table_id::ALL_MASK }>(&plan.encode()).unwrap();
            assert!(paged.is_code_paged());
            assert_eq!(
                exact_core_link::plan_uses_growing_textarea(&paged),
                selected
            );
            assert!(!paged.is_code_materialized());
        }
    }

    // The D8 build removes the stub facade before packaging.
    let stub = fs::read_to_string(
        root.join("android/hybrid/app/src/main/java/exact/android/GrowingFieldStub.kt"),
    )
    .unwrap();
    assert!(stub.contains("EXACT_FIELD_SIZING_ENABLED: Boolean = false"));
    for line in stub.lines().map(str::trim) {
        assert!(
            !line.contains("fun ") || line.contains("inline fun "),
            "{line}"
        );
        assert!(
            !line.starts_with("class ") && !line.starts_with("internal class "),
            "{line}"
        );
    }
    let build_sh = [
        "build.sh",
        "host-sources.sh",
        "plan-features.sh",
        "compile/compile-only.txt",
    ]
    .map(|file| fs::read_to_string(root.join("android/hybrid").join(file)).unwrap())
    .concat();
    for needle in [
        "--has-field-sizing",
        "rustflags=\"--cfg exact_field_sizing $rustflags\"",
        "GrowingFieldStub.kt",
        "fields/GrowingField.kt",
        "GrowingFieldStubKt.class",
        "--has-vertical-input",
        "rustflags=\"--cfg exact_vertical_input $rustflags\"",
        "fields/VerticalInput.kt",
        "VerticalInputStubKt.class",
    ] {
        assert!(build_sh.contains(needle), "host recipe missing `{needle}`");
    }
}

#[cfg(all(not(exact_core_product), not(all(exact_native, exact_field_sizing))))]
#[test]
fn non_product_session_without_exact_field_sizing_refuses_growing_textarea_fail_closed() {
    let plan = composer().encode();
    let vp = exact_engine_api::Viewport {
        width: 360.0,
        height: 800.0,
        font: 16.0,
    };
    let err = exact_android::Session::boot(
        &plan,
        1,
        vp,
        exact_engine_api::SafeAreaInsets::default(),
        exact_android::FixedMeasure,
    )
    .err()
    .expect("missing exact_field_sizing must fail closed");
    assert!(
        err.contains("exact_field_sizing"),
        "expected exact_field_sizing refusal, got: {err}"
    );
}

#[cfg(all(exact_android_canvas, exact_native, exact_field_sizing))]
mod live_layout {
    use super::wire::Mirror;
    use exact_android::{AndroidMeasure, Session};
    use exact_engine_api::{Metrics, SafeAreaInsets, Viewport};

    /// Deterministic multiline measurer mirroring Android `TextMeasurer` (`Native.kt`):
    /// splits on `\n`, treats `\u{200b}` as zero-width caret placeholder, wraps at `max_width`
    /// with 10 dp per visible glyph, and returns `lines * line_height`.
    struct MultilineMeasure;

    impl AndroidMeasure for MultilineMeasure {
        fn measure(
            &self,
            text: &str,
            font_size: f32,
            _font_weight: u16,
            line_height: f32,
            _tabular_nums: bool,
            max_width: f32,
        ) -> Metrics {
            let lh = if line_height > 0.0 {
                line_height
            } else {
                font_size * 1.25
            };
            let char_w = 10.0f32;
            let mut total_lines = 0usize;
            let mut widest = 0.0f32;
            for raw_line in text.split('\n') {
                let visible = raw_line.chars().filter(|&c| c != '\u{200b}').count();
                let line_w = visible as f32 * char_w;
                if max_width.is_finite() && max_width > 0.0 && line_w > max_width {
                    let per_line = (max_width / char_w).floor().max(1.0) as usize;
                    let wrapped = visible.div_ceil(per_line).max(1);
                    total_lines += wrapped;
                    widest = widest.max(max_width);
                } else {
                    total_lines += 1;
                    widest = widest.max(line_w);
                }
            }
            let lines = total_lines.max(1) as f32;
            Metrics {
                width: widest,
                height: lines * lh,
                baseline: (font_size * 0.8).min(lh),
            }
        }
    }

    fn vp(width: f32) -> Viewport {
        Viewport {
            width,
            height: 800.0,
            font: 16.0,
        }
    }

    #[test]
    fn growing_textarea_measures_grows_clamps_shrinks_and_projects_insets_on_android_wire() {
        let src = r#"component App:
  state draft = ""
  state padded = true
  action edit(v: string):
    draft = v
  action clear:
    draft = ""
  action togglePad:
    padded = !padded
  view:
    column width="100%" align-items="flex-start":
      textarea testId="composer" aria-label="Composer"
        field-sizing="content"
        value=draft
        input=edit
        placeholder="Write..."
        width="100%"
        box-sizing="border-box"
        flex="none"
        border-width=0
        font-size=16
        line-height="20px"
        padding-top=(padded ? 3 : 0)
        padding-right=(padded ? 8 : 0)
        padding-bottom=(padded ? 7 : 0)
        padding-left=(padded ? 8 : 0)
        min-height=30
        max-height=90
      text "Footer" testId="footer"
      textarea testId="fixed" aria-label="Fixed" rows=3 width="100%" value=draft input=edit
      button "Clear" testId="clear" press=clear
      button "Pad" testId="pad" press=togglePad
"#;
        let plan = contract::compile(src)
            .expect("compile growing composer")
            .encode();
        let mut session = Session::boot(
            &plan,
            1,
            vp(116.0),
            SafeAreaInsets::default(),
            MultilineMeasure,
        )
        .expect("boot growing composer on Android");
        let mut mirror = Mirror::default();
        mirror.apply(&session.take_and_acknowledge_delta().expect("initial delta"));

        let composer = mirror.by_test_id("composer").expect("composer mounted");
        let footer = mirror.by_test_id("footer").expect("footer mounted");
        let fixed = mirror.by_test_id("fixed").expect("fixed textarea mounted");
        let fixed_height = mirror.nodes[&fixed].frame[3];
        let clear_btn = mirror.by_test_id("clear").expect("clear button");
        let pad_btn = mirror.by_test_id("pad").expect("pad button");

        // Only the composer grows, even though both textareas share the same draft.
        let check_composer_wire = |m: &Mirror| -> Result<(), String> {
            let hints = m.nodes[&composer]
                .field_hints
                .ok_or("composer missing FieldHints")?;
            if !hints.content_sizing {
                return Err("composer missing CONTENT_SIZING_BIT".into());
            }
            let fixed_hints = m.nodes[&fixed]
                .field_hints
                .ok_or("fixed textarea missing FieldHints")?;
            if fixed_hints.content_sizing {
                return Err("fixed textarea must not set CONTENT_SIZING_BIT".into());
            }
            Ok(())
        };
        check_composer_wire(&mirror).unwrap();
        assert_eq!(
            mirror.nodes[&composer].frame[3], 30.0,
            "1-line initial height"
        );
        assert_eq!(
            mirror.nodes[&footer].frame[1], 30.0,
            "sibling placed below 1-line composer"
        );
        assert_eq!(
            mirror.nodes[&composer].field_insets,
            [3.0, 8.0, 7.0, 8.0],
            "asymmetric FieldInsets carried in FieldHints"
        );

        // W1 negative control: clearing CONTENT_SIZING_BIT fails wire check.
        let mut seeded = mirror.clone();
        seeded
            .nodes
            .get_mut(&composer)
            .unwrap()
            .field_hints
            .as_mut()
            .unwrap()
            .content_sizing = false;
        assert!(check_composer_wire(&seeded)
            .unwrap_err()
            .contains("CONTENT_SIZING_BIT"));

        let gen = mirror.nodes[&composer].generation;
        assert!(session.text(mirror.revision, composer, gen, "one\ntwo\nthree".into(), 10));
        mirror.apply(&session.take_and_acknowledge_delta().expect("3-line delta"));
        assert_eq!(mirror.nodes[&composer].frame[3], 70.0, "3-line height");
        assert_eq!(mirror.nodes[&footer].frame[1], 70.0, "sibling shifts to 70");

        assert!(session.text(mirror.revision, composer, gen, "one\n".into(), 15));
        mirror.apply(
            &session
                .take_and_acknowledge_delta()
                .expect("trailing newline delta"),
        );
        assert_eq!(
            mirror.nodes[&composer].frame[3], 50.0,
            "trailing newline caret line"
        );
        assert_eq!(mirror.nodes[&footer].frame[1], 50.0);

        // The inner 100 dp holds ten glyphs per line.
        assert!(session.text(
            mirror.revision,
            composer,
            gen,
            "abcdefghijklmnopqrstuvwxy".into(),
            20
        ));
        mirror.apply(
            &session
                .take_and_acknowledge_delta()
                .expect("soft-wrap delta"),
        );
        assert_eq!(
            mirror.nodes[&composer].frame[3], 70.0,
            "25 chars at 100dp inner -> 3 lines"
        );

        // The fixed field receives the same six lines and keeps its three-row height.
        assert!(session.text(
            mirror.revision,
            composer,
            gen,
            "1\n2\n3\n4\n5\n6".into(),
            30
        ));
        mirror.apply(&session.take_and_acknowledge_delta().expect("clamped delta"));
        assert_eq!(mirror.nodes[&fixed].frame[3], fixed_height);
        assert_eq!(
            mirror.nodes[&composer].frame[3], 90.0,
            "clamped at max-height=90"
        );
        assert_eq!(
            mirror.nodes[&footer].frame[1], 90.0,
            "sibling stops at max-height"
        );

        let clear_gen = mirror.nodes[&clear_btn].generation;
        assert!(session.press(mirror.revision, clear_btn, clear_gen, 40));
        mirror.apply(&session.take_and_acknowledge_delta().expect("clear delta"));
        assert_eq!(mirror.nodes[&composer].text, "");
        assert_eq!(
            mirror.nodes[&composer].frame[3], 30.0,
            "shrunk back to 1 line on clear"
        );
        assert_eq!(
            mirror.nodes[&footer].frame[1], 30.0,
            "sibling returns to 30"
        );

        // A narrower viewport must invalidate wrapping without an intervening edit.
        assert!(session.text(mirror.revision, composer, gen, "123456789012".into(), 50));
        mirror.apply(&session.take_and_acknowledge_delta().expect("12-char delta"));
        assert_eq!(
            mirror.nodes[&composer].frame[3], 50.0,
            "12 chars at 100dp inner -> 2 lines"
        );
        let _ = session.resize(vp(66.0), SafeAreaInsets::default(), 60);
        mirror.apply(&session.take_and_acknowledge_delta().expect("resize delta"));
        assert_eq!(
            mirror.nodes[&composer].frame[3], 70.0,
            "narrowing viewport re-wraps identical text to 3 lines"
        );

        // Removing padding widens the inner box from 50 to 66 dp.
        let pad_gen = mirror.nodes[&pad_btn].generation;
        assert!(session.press(mirror.revision, pad_btn, pad_gen, 70));
        mirror.apply(
            &session
                .take_and_acknowledge_delta()
                .expect("zero-pad delta"),
        );
        assert_eq!(
            mirror.nodes[&composer].field_insets, [0.; 4],
            "zeroed padding clears all four edges"
        );
        assert_eq!(
            mirror.nodes[&composer].frame[3], 40.0,
            "2 lines with zero padding = 40"
        );
    }

    #[cfg(all(exact_hint_size, exact_typography, exact_material_type))]
    #[test]
    fn growing_hints_resolve_the_editors_line_rule_at_their_own_size() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("app.contract");
        let source = r#"component App:
  state draft = ""
  view:
    column:
      textarea bind=draft testId="body" aria-label="Body" font="-exact-body" width=120 padding=0 border-width=0 field-sizing="content" placeholder="A\nB\nC":
        ::placeholder:
          font-size=16
      textarea bind=draft testId="multiple" aria-label="Relative" font-size="1rem" line-height=1.5 width=120 padding=0 border-width=0 field-sizing="content" placeholder="A\nB\nC":
        ::placeholder:
          font-size=12
      textarea bind=draft testId="fixed" aria-label="Absolute" font-size="1rem" line-height="24px" width=120 padding=0 border-width=0 field-sizing="content" placeholder="A\nB\nC":
        ::placeholder:
          font-size=12
"#;
        std::fs::write(&path, source).unwrap();
        let plan = contract::CompileSession::for_target(Some("android"))
            .compile_path(&path)
            .unwrap();
        let large = [
            22., 24., 26., 28., 34., 35., 36., 37.333332, 39.771427, 43.314285, 50.4,
        ];
        let normal = exact_core::style_ir::named::MATERIAL_SP.map(f32::from);
        for (scale, body_pitch) in [(large, 16. * 36. / 28.), (normal, 24.)] {
            let body = exact_core::style_ir::BodyFont::material(scale).unwrap();
            let mut session = Session::boot_with_inputs(
                &plan.encode(),
                1,
                Viewport {
                    font: body.points(),
                    ..vp(320.)
                },
                SafeAreaInsets::default(),
                MultilineMeasure,
                exact_android::BootInputs {
                    material: Some(body),
                    ..Default::default()
                },
            )
            .unwrap();
            let mut mirror = Mirror::default();
            mirror.apply(&session.take_and_acknowledge_delta().unwrap());
            for (name, pitch) in [("body", body_pitch), ("multiple", 18.), ("fixed", 24.)] {
                let field = &mirror.nodes[&mirror.by_test_id(name).unwrap()];
                assert!(
                    (field.hint_line - pitch).abs() < 0.001,
                    "{name}: {}",
                    field.hint_line
                );
                let height = field.frame[3];
                assert!(
                    (height - 3. * pitch).abs() < 0.02,
                    "{name} is {height}, expected three lines at {pitch}"
                );
            }
            // A window without the Material scale returns to the font's natural line.
            let id = mirror.by_test_id("body").unwrap();
            session.resize(
                Viewport {
                    font: 20.,
                    ..vp(320.)
                },
                SafeAreaInsets::default(),
                1,
            );
            mirror.apply(&session.take_and_acknowledge_delta().unwrap());
            assert_eq!(mirror.nodes[&id].hint_line, 0.);
            assert_eq!(mirror.nodes[&id].frame[3], 60.);
        }
    }

    #[test]
    fn a_vertical_input_wraps_one_value_up_to_its_cap() {
        let mut session = Session::boot(
            &super::address().encode(),
            1,
            vp(400.0),
            SafeAreaInsets::default(),
            MultilineMeasure,
        )
        .expect("boot a vertical input on Android");
        let mut mirror = Mirror::default();
        mirror.apply(&session.take_and_acknowledge_delta().unwrap());
        let [field, footer, applied] =
            ["address", "footer", "applied"].map(|id| mirror.by_test_id(id).unwrap());
        let gen = mirror.nodes[&field].generation;
        let turn = |session: &mut Session, mirror: &mut Mirror, at, value: &str, height: f32| {
            assert!(session.text(mirror.revision, field, gen, value.into(), at));
            mirror.apply(&session.take_and_acknowledge_delta().unwrap());
            assert_eq!(mirror.nodes[&field].frame[3], height, "{value}");
            assert_eq!(mirror.nodes[&footer].frame[1], height, "{value}");
        };
        assert!(mirror.nodes[&field].field_hints.unwrap().content_sizing);
        assert_eq!(mirror.nodes[&field].frame[3], 20.0);

        // 40 glyphs fit on a line.
        let url = format!("https://example.com/feeds/{}", "a".repeat(76));
        turn(&mut session, &mut mirror, 10, &"word ".repeat(10), 40.0);
        turn(&mut session, &mut mirror, 20, &url, 60.0);
        assert!(session.submit(mirror.revision, field, gen, 100));
        mirror.apply(&session.take_and_acknowledge_delta().unwrap());
        assert_eq!(mirror.nodes[&applied].text, url);

        // The address needs six lines, and the cap allows four.
        let _ = session.resize(vp(200.0), SafeAreaInsets::default(), 110);
        mirror.apply(&session.take_and_acknowledge_delta().unwrap());
        assert_eq!(mirror.nodes[&field].frame[3], 80.0);
        let _ = session.resize(vp(400.0), SafeAreaInsets::default(), 120);
        mirror.apply(&session.take_and_acknowledge_delta().unwrap());
        assert_eq!(mirror.nodes[&field].frame[3], 60.0);

        // A line break is not part of an `input`'s value, so it adds no line.
        turn(&mut session, &mut mirror, 130, "one\r\ntwo\n", 20.0);
        turn(&mut session, &mut mirror, 140, "", 20.0);
    }

    #[test]
    fn growing_textarea_enforces_min_height_floor_above_one_line_and_removes_insets_on_unmount() {
        let src = r#"component App:
  state draft = ""
  state shown = true
  action edit(v: string):
    draft = v
  action clear:
    draft = ""
  action hide:
    shown = false
  view:
    column width="100%" align-items="flex-start":
      if shown:
        textarea testId="composer" aria-label="Composer"
          field-sizing="content"
          value=draft
          input=edit
          width="100%"
          box-sizing="border-box"
          flex="none"
          border-width=0
          font-size=16
          line-height="20px"
          padding-top=3
          padding-right=8
          padding-bottom=7
          padding-left=8
          min-height=54
          max-height=90
      text "Footer" testId="footer"
      button "Clear" testId="clear" press=clear
      button "Hide" testId="hide" press=hide
"#;
        let plan = contract::compile(src)
            .expect("compile min-height + unmount composer")
            .encode();
        let mut session = Session::boot(
            &plan,
            1,
            vp(116.0),
            SafeAreaInsets::default(),
            MultilineMeasure,
        )
        .expect("boot min-height composer");
        let mut mirror = Mirror::default();
        mirror.apply(&session.take_and_acknowledge_delta().expect("initial delta"));

        let composer = mirror.by_test_id("composer").expect("composer mounted");
        let footer = mirror.by_test_id("footer").expect("footer mounted");
        let clear_btn = mirror.by_test_id("clear").expect("clear button");
        let hide_btn = mirror.by_test_id("hide").expect("hide button");

        // Natural 1-line height is 20 + 3 + 7 = 30, strictly below min-height = 54.
        assert_eq!(
            mirror.nodes[&composer].frame[3], 54.0,
            "min-height floor strictly > 1-line height holds at initial mount"
        );
        assert_eq!(mirror.nodes[&footer].frame[1], 54.0);
        assert_eq!(
            mirror.nodes[&composer].field_insets,
            [3.0, 8.0, 7.0, 8.0],
            "mounted composer carries FieldInsets"
        );

        // 3 lines (3 * 20 + 10 = 70) grows past min-height = 54.
        let gen = mirror.nodes[&composer].generation;
        assert!(session.text(mirror.revision, composer, gen, "a\nb\nc".into(), 10));
        mirror.apply(&session.take_and_acknowledge_delta().expect("3-line delta"));
        assert_eq!(mirror.nodes[&composer].frame[3], 70.0);
        assert_eq!(mirror.nodes[&footer].frame[1], 70.0);

        // Clearing returns to the min-height floor (54), not the smaller 1-line height (30).
        let clear_gen = mirror.nodes[&clear_btn].generation;
        assert!(session.press(mirror.revision, clear_btn, clear_gen, 20));
        mirror.apply(&session.take_and_acknowledge_delta().expect("clear delta"));
        assert_eq!(
            mirror.nodes[&composer].frame[3], 54.0,
            "clear shrinks back to min-height floor 54"
        );
        assert_eq!(mirror.nodes[&footer].frame[1], 54.0);

        let hide_gen = mirror.nodes[&hide_btn].generation;
        assert!(session.press(mirror.revision, hide_btn, hide_gen, 30));
        let unmount_delta = session.take_and_acknowledge_delta().expect("unmount delta");
        mirror.apply(&unmount_delta);
        assert!(mirror.by_test_id("composer").is_none());
        assert!(!mirror.nodes.contains_key(&composer));
        assert_eq!(mirror.nodes[&footer].frame[1], 0.0);
    }
}
