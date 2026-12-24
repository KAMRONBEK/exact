use super::{compile, digest, lower, refused, sha, svg};
use exact_kernel_style::PropId;
use exact_plan::BindingKind;

#[test]
fn incompatible_replacements_keep_the_legacy_plan() {
    // These are the legacy digests for spellings whose semantics remain distinct.
    let legacy = [
        (
            "image \"/icon.png\" -exact-tint-color=\"red\"",
            "42c9bde8f346437d07e469d2411dbf699ae4cfd23a8594fde39fe7a6895692a3",
        ),
        (
            "image \"/icon.png\" accent-color=\"red\"",
            "458c91250fc3ef5eb7c3955b5073be91676c4ed2e6d1d496419cdf16592d0533",
        ),
        (
            "image \"/icon.png\" accent-color=\"auto\"",
            "d04397747c110319ba1d3c512e9c39dc8d07df9f1d5cbceae6597eda3d198ef7",
        ),
        (
            "image \"symbol:add\" -exact-tint-color=\"red\"",
            "7b3ccc31084126af860ce433bd37c3e2d321e42c18cc024730ab6a9e819d485b",
        ),
        (
            "button \"OK\" -exact-tint-color=\"red\"",
            "f2f52269478973aa855d5f2c220164fcdf144efac167e739db2e9c52855d947b",
        ),
        (
            "svg width=32 height=32 -exact-tint-color=\"red\"",
            "6193cae0ef064471189f1eade5064c8c8716685bc64448deefeb58e6a5b0694f",
        ),
        (
            "button \"OK\" appearance=\"none\" -exact-press-opacity=0.5",
            "8c9934f8c5f02bf37eaf2252d65288db135cdded962dbc7ce489f39cb806f324",
        ),
        (
            "video \"/clip.mp4\" preventsDisplaySleepDuringVideoPlayback=true",
            "f1233d970827fb37e032533b273e922d10c40ad7a8c42f6dfd96d6139b234902",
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
            "fdf47e634a7f0c3eab218510003386c297faaabfe6d1091293a761add69c8bcf",
        );
    }
}

#[test]
fn svg_names_keep_their_legacy_rows_elsewhere() {
    let text = [
        (
            "feRadius",
            "ff2b0ca4ff6e253e1b8f8c12be845fddd40cf3fd9b8cb9ac527b5a9c95db5275",
        ),
        (
            "feOrder",
            "03591293a73f18a9b7a814e4099baac808421a912c895d63bb910a2fb1463bca",
        ),
        (
            "textX",
            "0b30d38cd81d0bae376a4362ea2b6ec873fe6e836ad4c5d91f634110c6752a9f",
        ),
        (
            "textY",
            "bd0e03e0ceaa081fdb64346049c7d40b9d4f45fe3d4aacf97b69274aa0cff9c0",
        ),
        (
            "textDx",
            "4de4ecc5468f4e3f74a303654244761251135e29708194026d09044df71f0b61",
        ),
        (
            "textDy",
            "826aa4eeefb4adcd37cba27c7b5bc3659dd1792c8b4c12b27431ea2993043458",
        ),
    ];
    let lights = [
        (
            "lightX",
            "8e0ef96b4b3a486b500b0c808dd50cb6af31074c8be6da9c0822a3198e8c69d3",
        ),
        (
            "lightY",
            "8703242aa9b7cb392589e01b26fdeb58557b1b04addea38a0bdadf2c0f3206d4",
        ),
        (
            "lightZ",
            "837991560340666ebfcf82b8f9a05718a58398cd4d268db835dea80fd8b04255",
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
