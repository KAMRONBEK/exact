//! What the Android build links for a pan and a viewport scheme, and the events of a pan.
use super::*;

#[test]
fn preview_and_product_select_pan_and_viewport_scheme() {
    // Exercise the plan-to-host branch used to build the Android library and its Kotlin facade.
    let script = include_str!("../../build.sh");
    let start = script.find("links=\"\"\n").unwrap();
    let end = script[start..].find("sysroot=\"\"\n").unwrap();
    let cases = script
        .split_once("case \"$base\" in")
        .unwrap()
        .1
        .split_once("esac")
        .unwrap()
        .0;
    let select = format!(
        r#"{}
host_dir=host
base=WindowSchemeStub.kt
f=$base
case "$base" in
{cases}
esac
printf '%s\n' "$has_pan" "$f" "$rustflags""#,
        &script[start..start + end]
    );
    // A release with signed updates takes other plans, so it links what a preview links.
    for (profile, delivery, product) in [
        ("host-dev", "0", false),
        ("release", "0", true),
        ("release", "1", false),
    ] {
        for (pan, scheme) in [(false, false), (false, true), (true, false), (true, true)] {
            let bit = |value: bool| if value { "1" } else { "0" };
            let out = Command::new("sh")
                .args(["-eu", "-c", &select])
                .env("stage", ".")
                .env("use_core", "1")
                .env("profile", profile)
                .env("has_delivery", delivery)
                .env("has_native_views", "1")
                .env("has_local_calls", "0")
                .env("has_ibc", "0")
                .env("has_markdown", "0")
                .env("text_root", "0")
                .env("gestures", "0")
                .env("field_length", "0")
                .env("installed", "1")
                .env("export_kit", "")
                .env("rustflags", "")
                .env("has_pan", bit(pan))
                .env("viewport_scheme", bit(scheme))
                .output()
                .unwrap();
            assert!(out.status.success(), "{:?}", out.stderr);
            let output = String::from_utf8(out.stdout).unwrap();
            let mut lines = output.lines();
            assert_eq!(lines.next(), Some(bit(!product || pan)));
            let file = if !product || scheme {
                "host/scheme/WindowScheme.kt"
            } else {
                "WindowSchemeStub.kt"
            };
            assert_eq!(lines.next(), Some(file));
            let flags = lines.next().unwrap();
            let includes = |cfg| flags.split_ascii_whitespace().any(|flag| flag == cfg);
            assert_eq!(includes("exact_core_product"), product);
            assert_eq!(includes("exact_canvas_pans"), product && pan);
            assert_eq!(includes("exact_viewport_scheme"), product && scheme);
        }
    }
}

#[test]
fn android_pan_delivery_matches_the_native_event_table() {
    let pan = include_str!("../../app/src/main/java/exact/android/pan/LayoutPan.kt");
    let names = [(pan, "PAN"), (pan, "PAN_RELEASE"), (pan, "PAN_CANCEL")];
    for ((source, name), tag) in names.into_iter().zip(native_event_tags()) {
        let constant = format!("const val {name} = {tag}");
        assert!(
            source.lines().any(|line| line.ends_with(&constant)),
            "missing {constant}"
        );
    }
}
