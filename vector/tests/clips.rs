use exact_vector::lower::lower_plan;

const DRAWING: &str = include_str!("clips/app.contract");

#[test]
fn only_uikit_bakes_static_clips() {
    let plan = contract::compile(DRAWING).unwrap();
    let (records, issues) = lower_plan(&plan, None);
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(records[0].record.nodes.len(), 4);
    assert_eq!(records[0].record.rows.len(), 1);
    let bytes = exact_vector::bake_uikit(&plan).unwrap();
    assert!(!bytes.windows(6).any(|w| w == b"window"));
    let renamed = contract::compile(&DRAWING.replace("window", "another")).unwrap();
    assert_eq!(bytes, exact_vector::bake_uikit(&renamed).unwrap());
    assert!(exact_vector::record::decode_runtime(&bytes[12..]).is_err());
    for bake in [exact_vector::bake, exact_vector::bake_android, exact_vector::bake_appkit] {
        assert!(bake(&plan).unwrap_err().contains("only on UIKit"));
    }
}

#[test]
fn rejected_clips_name_the_site_and_publish_nothing() {
    let cases = [
        (
            r#" clip-path="url(#slot)""#,
            r#" clip-path=(hot ? "url(#slot)" : "url(#window)")"#,
            "dynamic reference",
            true,
        ),
        ("id=\"slot\"", "", "literal id", false),
        ("url(#window)", "url(#missing)", "missing", true),
        ("id=\"slot\"", "id=\"window\"", "duplicate", true),
        ("id=\"slot\"", "id=\"slot\" clip-path=\"url(#slot)\"", "nested", true),
        ("userSpaceOnUse", "objectBoundingBox", "objectBoundingBox", true),
        ("rect x=8 y=1 width=4 height=6", "use href=\"#window\"", "plain shapes", false),
        ("rect x=8", "rect clip-path=\"url(#slot)\" x=8", "nested", true),
        ("rect x=8", "rect x=(hot ? 1 : 8)", "dynamic x", true),
        ("defs:", "defs\n        defs:", "empty <defs>", false),
        ("defs:", "defs:\n          rect width=1 height=1", "<defs>", false),
        ("defs:", "defs:\n          clipPath id=\"other\"", "unused", true),
        ("defs:", "mask id=\"fade\"\n        defs:", "unused <mask>", true),
        ("clip-path=\"url(#slot)\"", "mask=\"url(#slot)\"", "missing mask", true),
    ];
    for (from, to, expected, bound) in cases {
        let plan = contract::compile(&DRAWING.replace(from, to)).unwrap();
        let (records, issues) = lower_plan(&plan, None);
        assert!(records.is_empty(), "{to}");
        assert!(
            issues.iter().any(|r| r.what.contains(expected) && (!bound || r.binding.is_some()) && !r.fix.is_empty()),
            "{to}: {issues:?}"
        );
        assert!(exact_vector::bake_uikit(&plan).is_err());
    }
    for (from, to) in [("url(#slot)", "url(https://example.org/icon.svg#slot)"), ("rect x=8 y=1 width=4 height=6", "g")]
    {
        let text = DRAWING.replace(from, to);
        assert!(contract::compile(&text).is_err(), "{to}");
    }
}

#[test]
fn an_unclipped_drawing_keeps_the_plain_record() {
    let plan = contract::compile(include_str!("../../apps/apple-vectors/app.contract")).unwrap();
    let plain = exact_vector::bake_appkit(&plan).unwrap();
    assert_eq!(plain, exact_vector::bake_uikit(&plan).unwrap());
    let (records, issues) = lower_plan(&plan, None);
    assert!(issues.is_empty());
    assert!(records.iter().all(|r| r.clips.is_empty()));
}

#[test]
fn definitions_are_local_to_one_drawing() {
    let other = r##"      svg width=1 height=1:
        circle r=1 clip-path="url(#slot)"
"##;
    let plan = contract::compile(&format!("{DRAWING}{other}")).unwrap();
    assert!(exact_vector::bake_uikit(&plan).unwrap_err().contains("missing clipPath"));
    let own = format!("{DRAWING}{other}        clipPath id=\"slot\":\n          circle r=1\n");
    let plan = contract::compile(&own).unwrap();
    let (records, issues) = lower_plan(&plan, None);
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(records.len(), 2);
    assert_eq!(records[1].clips[&0].len(), 1);
}

#[test]
fn mask_paint_must_be_equivalent_to_a_silhouette() {
    let src = include_str!("clips/masks.contract");
    let baked = |source: &str| exact_vector::bake_uikit(&contract::compile(source).unwrap());
    let mask = baked(src).unwrap();
    for (from, to, reason) in [
        ("#fff", "#000", "opaque white"),
        ("#fff", "#ffffff80", "opaque white"),
        ("fill-rule", "opacity=0.5 fill-rule", "opaque white"),
        ("fill-rule", "stroke=\"white\" fill-rule", "opaque white"),
        ("fill-rule", "fill-opacity=0.5 fill-rule", "opaque white"),
        ("userSpaceOnUse", "objectBoundingBox", "MaskContentUnits"),
        ("mask id=\"slot\"", "mask width=4 id=\"slot\"", "width"),
        ("fill=\"lime\"", "fill=\"lime\" stroke=\"red\"", "stroke inside"),
        ("mask=\"url(#slot)\"", "clip-path=\"url(#slot)\"", "missing clipPath"),
        ("mask id=\"slot\"", "mask id=\"window\"", "duplicate"),
    ] {
        let error = baked(&src.replace(from, to)).unwrap_err();
        assert!(error.contains(reason), "{to}: {error}");
    }
    assert_ne!(baked(&src.replace("fill-rule", "clip-rule")).unwrap(), mask);
}

#[test]
fn each_reference_counts_toward_the_expanded_segment_limit() {
    let source = format!(
        r##"component App:
  view:
    svg width=24 height=24:
      clipPath id="half":
        path d="M0 0{}"
      rect width=24 height=24 clip-path="url(#half)"
"##,
        "l1 0".repeat(32_767)
    );
    let second = "      circle r=10 clip-path=\"url(#half)\"\n";
    let bake = |text: &str| exact_vector::bake_uikit(&contract::compile(text).unwrap());
    assert!(bake(&source).is_ok());
    let err = bake(&(source + second)).unwrap_err();
    assert!(err.contains("expansion exceeds 65,535"), "{err}");
}

#[test]
fn an_empty_outline_still_clips_its_target() {
    for effect in ["clip-path", "mask"] {
        let tag = if effect == "mask" { "mask" } else { "clipPath" };
        for body in ["", ":\n        rect width=0 height=8 fill=\"white\""] {
            let source = format!(
                r##"component App:
  view:
    svg width=8 height=8:
      {tag} id="none"{body}
      rect width=8 height=8 {effect}="url(#none)"
"##
            );
            let plan = contract::compile(&source).unwrap();
            let (records, issues) = lower_plan(&plan, None);
            assert!(issues.is_empty(), "{source}: {issues:?}");
            assert!(records[0].clips[&0].is_empty(), "{source}");
            assert_eq!(exact_vector::bake_uikit(&plan).unwrap()[12] & 8, 8, "{source}");
        }
    }
}

#[test]
fn a_zero_width_stroke_does_not_affect_masks() {
    let source = include_str!("clips/masks.contract");
    for (from, unpainted, painted) in [
        ("fill=\"#fff\"", "fill=\"#fff\" stroke=\"red\" stroke-width=0", "opaque white"),
        ("fill=\"lime\"", "fill=\"lime\" stroke=\"red\" stroke-width=0", "stroke inside"),
    ] {
        let bake = |to: &str| exact_vector::bake_uikit(&contract::compile(&source.replace(from, to)).unwrap());
        assert_eq!(bake(unpainted), exact_vector::bake_uikit(&contract::compile(source).unwrap()));
        assert!(bake(&unpainted.replace("width=0", "width=1")).unwrap_err().contains(painted));
    }
}
