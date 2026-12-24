use super::{compile, digest, lower, refused, sha, svg};
use exact_kernel_style::PropId;
use exact_plan::BindingKind;

#[test]
fn incompatible_replacements_keep_the_legacy_plan() {
    // These are the legacy digests for spellings whose semantics remain distinct.
    let legacy = [
        (
            "image \"/icon.png\" -exact-tint-color=\"red\"",
            "1d6957044be495d1f16b575f88d9d3f6c436336bc2284085a46541ef9364b20b",
        ),
        (
            "image \"/icon.png\" accent-color=\"red\"",
            "d39f014a52df76b032bd91807d1387a8a7280b82ba4dca3226db69d617423e9c",
        ),
        (
            "image \"/icon.png\" accent-color=\"auto\"",
            "6d0768ed97507cffd128af36a564b5b2c59121c338d9f2aa556752ab0575829f",
        ),
        (
            "image \"symbol:add\" -exact-tint-color=\"red\"",
            "06d06cc2e749f0b90282b823dd2a02b03b8aa3e156fbcae068a672819a0c39cd",
        ),
        (
            "button \"OK\" -exact-tint-color=\"red\"",
            "13197e067c37acb9b98f379afa0bd5645ba352566c37244307c822e4b4409b04",
        ),
        (
            "svg width=32 height=32 -exact-tint-color=\"red\"",
            "7d0b24770459932ef08b04a4ce57db26bae81274e2e37f0ce71fc447170f2156",
        ),
        (
            "button \"OK\" appearance=\"none\" -exact-press-opacity=0.5",
            "e09fe89655343fa004f7a84b1115c4a1af992bb6e7c653855bf8b6b11661f6b9",
        ),
        (
            "video \"/clip.mp4\" preventsDisplaySleepDuringVideoPlayback=true",
            "d0ee69e053bc7a10242e61bc07af09777f1f75c60ac6779decdc767fcdd6effe",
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
            "555b61533dd1015e89878796e79831c2bd9cc6c0e78e3d38a1088c76e24679f4",
        );
    }
}

#[test]
fn svg_names_keep_their_legacy_rows_elsewhere() {
    let text = [
        (
            "feRadius",
            "c453bf184072e5438aaa7fa3f63260aa771f8979f726c44ff4caabfcb9b8f972",
        ),
        (
            "feOrder",
            "34971d6b3a1f30610f6c850562e531113add7f99db78ca65df34e2780ed3e03d",
        ),
        (
            "textX",
            "777958cf0a679de1066277eb052692912c09eb5f4a9995ce47dd0e73fbf8228d",
        ),
        (
            "textY",
            "c2165f30acee66cba37c718e8e773f6ef6294cc8458979d07aa707423b42f1c4",
        ),
        (
            "textDx",
            "7fe994aeaa0f893f6648a3684f3f9922268c9ba4e294dfc5507b356f0950b6c9",
        ),
        (
            "textDy",
            "abf0a2d0b6da2ddc8e450c14d86c2950da5340f356d885e58b9ff1f8c8efa42a",
        ),
    ];
    let lights = [
        (
            "lightX",
            "b9e14bea3c471933ba6ff5571da614453509490a80e994f35579063930f8fead",
        ),
        (
            "lightY",
            "f527b895421fdcab2e2ca19ebc4f58e79590b39f1c3e8de0545138d9ba566cd3",
        ),
        (
            "lightZ",
            "0dc89b1a9ceae732172ea69bdfb38744847eb79bca47ccd7f68d911158bad628",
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
