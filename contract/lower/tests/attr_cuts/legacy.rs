use super::{compile, digest, lower, refused, sha, svg};
use exact_kernel_style::PropId;
use exact_plan::BindingKind;

#[test]
fn incompatible_replacements_keep_the_legacy_plan() {
    // These are the legacy digests for spellings whose semantics remain distinct.
    let legacy = [
        (
            "image \"/icon.png\" -exact-tint-color=\"red\"",
            "88538511522744849e15ff6861bc2e17403d4288e1d99ef1436de17e32bbe611",
        ),
        (
            "image \"/icon.png\" accent-color=\"red\"",
            "a64e512a1db8bfe72a31ed8b14570a8c978df2aa0cbd63c166e6fcd906281722",
        ),
        (
            "image \"/icon.png\" accent-color=\"auto\"",
            "b2135a81acc78547ff96f99c3d88f1a25eeebc9968596fc76dd144662582b507",
        ),
        (
            "image \"symbol:add\" -exact-tint-color=\"red\"",
            "5f4d3eb0fb9acc9fc6cc0b5f8bcce141ef032fba9788818a1789c3e474817c05",
        ),
        (
            "button \"OK\" -exact-tint-color=\"red\"",
            "084f1f1252c6d823d679ece5813f1c968b428f0ed2a787481d687252dc093f13",
        ),
        (
            "svg width=32 height=32 -exact-tint-color=\"red\"",
            "e83970acdf37cefae2764e8694f23a2b036d4165b806a3c4368d934c62427a67",
        ),
        (
            "button \"OK\" appearance=\"none\" -exact-press-opacity=0.5",
            "9b0d77bb676398722e6733a7ef1b9854e862350560f06248e5985731e9d432e5",
        ),
        (
            "video \"/clip.mp4\" preventsDisplaySleepDuringVideoPlayback=true",
            "4dc4ccb93a8354a176ea0bc5d886dfdbe892aef91d443019b46a25e1810b3a0e",
        ),
    ];
    for mapped in [false, true] {
        let outcomes: Vec<_> = legacy
            .iter()
            .filter_map(|(view, expected)| match lower(view, mapped) {
                Ok(plan) if sha(&plan) == *expected => None,
                Ok(plan) => Some(format!("{view}: {} != {expected}", sha(&plan))),
                Err(errors) => Some(format!("{view}: {errors:?}")),
            })
            .collect();
        assert!(outcomes.is_empty(), "{}", outcomes.join("\n"));
        refused(
            "button \"OK\" -exact-press-opacity-to=0.5",
            "`:active`",
            mapped,
        );
    }
}

#[test]
fn grouped_list_requires_list_style_directly() {
    for style in ["inset-grouped", "grouped", "plain"] {
        let view = format!("list listStyle=\"{style}\"");
        for mapped in [false, true] {
            let plan = lower(&view, mapped).unwrap();
            let row = plan
                .nodes
                .iter()
                .flat_map(|node| node.bindings.iter())
                .map(|id| plan.binding(id))
                .find(|row| row.kind == BindingKind::Prop && row.id == PropId::ListStyle as u16)
                .unwrap();
            assert!(row.written, "{view}");
        }
    }
}

#[test]
fn proposed_replacements_select_different_bindings() {
    for (old, new) in [
        (
            "image \"/icon.png\" -exact-tint-color=\"red\"",
            "image \"/icon.png\" accent-color=\"red\"",
        ),
        (
            "image \"symbol:add\" -exact-tint-color=\"red\"",
            "image \"symbol:add\" color=\"red\"",
        ),
        (
            "button \"OK\" -exact-tint-color=\"red\"",
            "button \"OK\" accent-color=\"red\"",
        ),
        (
            "svg width=32 height=32 -exact-tint-color=\"red\"",
            "svg width=32 height=32 color=\"red\"",
        ),
        (
            "button \"OK\" appearance=\"none\" -exact-press-opacity=0.5",
            "button \"OK\" appearance=\"none\"\n      :active\n        opacity=0.5",
        ),
        (
            "video \"/clip.mp4\" preventsDisplaySleepDuringVideoPlayback=true",
            "video \"/clip.mp4\" wakelock=\"screen\"",
        ),
    ] {
        for mapped in [false, true] {
            assert_ne!(digest(old, mapped), digest(new, mapped), "{old}\n{new}");
        }
    }
}

#[test]
fn tint_keeps_motion_and_the_shared_and_disabled_values() {
    let source = r#"keyframes Tint
  from -exact-tint-color="red"
  to -exact-tint-color="blue"

style Ink
  -exact-tint-color="red"

component App
  state muted = true
  view
    image "/icon.png" class=Ink disabled=muted transition="-exact-tint-color 1s" animation="Tint 1s"
      :disabled
        -exact-tint-color="gray"
"#;
    for mapped in [false, true] {
        assert_eq!(
            sha(&compile(source, mapped).unwrap()),
            "7780d8fdb646288b668bd61f7a01a5205d69dfdcfcfd5a7f84265ef91be109cf",
        );
    }
}

#[test]
fn svg_names_keep_their_legacy_rows_elsewhere() {
    let text = [
        (
            "feRadius",
            "af73e8fea43a73f7b02bea80715c9b2808f1fcc1db4314059806d6239356e5b3",
        ),
        (
            "feOrder",
            "94cef751e121f8e2ae7e0806c578ba2552ebb80d601cc26e46e1453ecf8e6d88",
        ),
        (
            "textX",
            "eaeb79bb27464ab4d07c886c3f427869daf32726df2c8693acabdb835329f05b",
        ),
        (
            "textY",
            "1684971c61a721c7c9e594654d324e2733fc1a1c7971ec83aa150c51f9a8fff0",
        ),
        (
            "textDx",
            "22d0527a720f4189a4130ca695d8536d1784423ca9972270a8772ec7644a3548",
        ),
        (
            "textDy",
            "dcc5eab23bd65f8bc864730dacdbaeac5641a74cc0c5689db0dd2242708775e2",
        ),
    ];
    let lights = [
        (
            "lightX",
            "28503a8a0f8abd4b73769787da8eaadfa4b292a9a5cb65d904af4c83be155579",
        ),
        (
            "lightY",
            "491d2227c686d1a9624e6b8b5d04bf9e0ddbb6cda52eb69557eafe6a35fcff37",
        ),
        (
            "lightZ",
            "f2fe10680bceb0bb438a480c303f4dfcc371b32d133500612958b61739a82b36",
        ),
    ];
    for mapped in [false, true] {
        for (old, prior) in text {
            assert_eq!(
                digest(&format!("text \"Words\" {old}=\"2\""), mapped),
                prior,
                "{old}"
            );
        }
        for (old, prior) in lights {
            assert_eq!(digest(&svg("feOffset", old, "2"), mapped), prior, "{old}");
        }
    }
}
