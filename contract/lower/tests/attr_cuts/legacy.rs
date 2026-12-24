use super::{compile, digest, lower, refused, sha, svg};
use exact_kernel_style::PropId;
use exact_plan::BindingKind;

#[test]
fn incompatible_replacements_keep_the_legacy_plan() {
    // These are the legacy digests for spellings whose semantics remain distinct.
    let legacy = [
        (
            "image \"/icon.png\" -exact-tint-color=\"red\"",
            "495821a761fca79ffe6b6f9b072c220547362241c52bf82c87489f72eb344b30",
        ),
        (
            "image \"/icon.png\" accent-color=\"red\"",
            "413ecdbb5c75213a54f10a0f13cc294660975cc38b4f1fa0ec8a0873402b3a12",
        ),
        (
            "image \"/icon.png\" accent-color=\"auto\"",
            "fe2508b9e17221c2f6f91bc50a379aa3db460cbd255abe554600e0464b80e37b",
        ),
        (
            "image \"symbol:add\" -exact-tint-color=\"red\"",
            "e3748a4939d6ceb7a38e62a50b0f083bcd45b00955fadb3935a0e54ba4b25dbb",
        ),
        (
            "button \"OK\" -exact-tint-color=\"red\"",
            "19c1136208ef27b1fb4aa82a31a8e93676f8a06c4b66f974147afc95a5e31f84",
        ),
        (
            "svg width=32 height=32 -exact-tint-color=\"red\"",
            "a4c459370623ceaf52d00a6b27cb7aacc263ec80d5ca9da02f9e63dbf8a2cfc0",
        ),
        (
            "button \"OK\" appearance=\"none\" -exact-press-opacity=0.5",
            "fce2c67bbb837a4248500fc033dd92adf0912f9b107e0094f1b63275dc1b71a6",
        ),
        (
            "video \"/clip.mp4\" preventsDisplaySleepDuringVideoPlayback=true",
            "074eed259799e78f1c03b30d4d2bb6eff36bc00a59415ca26e2ec634a477c578",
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
            "81af65c851e42a64922d38c93a7224d441b178c46ceb0e7929892c1262e76345",
        );
    }
}

#[test]
fn svg_names_keep_their_legacy_rows_elsewhere() {
    let text = [
        (
            "feRadius",
            "9790b63ca461bc06be10dafcc679e5589c87005d20a83cd1bbb659bb5ea68cb5",
        ),
        (
            "feOrder",
            "903f5f944f98c2ef948f0fe4c628d8f12116765d52464123cde0bfa8c2b90ce1",
        ),
        (
            "textX",
            "71cc416914e661a1780ef4e6ecae969eec526ba6c46fddabab6f53bcd679c029",
        ),
        (
            "textY",
            "fd67132f2d6bcf568e4899fc9377b94cdef3e1a9be6839156513edcafe16030f",
        ),
        (
            "textDx",
            "cdb28e6c39eb4e786ea8524d8ffa953d075f94e9dc848c28460147f935b72bb7",
        ),
        (
            "textDy",
            "579b76b1be248ba90a1c65e9f8beeaa18ff126cf95c802510956faf16f1ef7b9",
        ),
    ];
    let lights = [
        (
            "lightX",
            "500cf05ae64d831d713b61984f0ed016e1e559d2649642d60395c08d1f3ef446",
        ),
        (
            "lightY",
            "227ce264e57a956932887359699d911803b0699ebb28a262d29f9f2d683e9c57",
        ),
        (
            "lightZ",
            "df02d4c7ff0e4520a5a18b5eb927f4d69a3b8f616c9e157eb06f3d92377aa23b",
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
