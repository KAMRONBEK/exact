use super::{compile, digest, lower, refused, sha, svg};
use exact_kernel_style::PropId;
use exact_plan::BindingKind;

#[test]
fn incompatible_replacements_keep_the_legacy_plan() {
    // These are the legacy digests for spellings whose semantics remain distinct.
    let legacy = [
        (
            "image \"/icon.png\" -exact-tint-color=\"red\"",
            "104cc45e7250348347dd30ddd798a52c8f4e2c2106dcde7bb60baaaeaea6aa0f",
        ),
        (
            "image \"/icon.png\" accent-color=\"red\"",
            "451dd8517d2697ae97f220bb021db3a4b9fc02c46e5f41f6f6d8542d58ceeaab",
        ),
        (
            "image \"/icon.png\" accent-color=\"auto\"",
            "c834ba92a817539b21d96dcd947d4245b4393ce063a773f88cc96ca61318901d",
        ),
        (
            "image \"symbol:add\" -exact-tint-color=\"red\"",
            "fc85e62778a4f64738f0cd89497fc6efea95764c152d3efe787f1ddb446f3137",
        ),
        (
            "button \"OK\" -exact-tint-color=\"red\"",
            "46079a9ef359d9f0ddf1f6360e05723620c26fc9a0d50ecfefcbddbb4e9986e9",
        ),
        (
            "svg width=32 height=32 -exact-tint-color=\"red\"",
            "582054e376c251bc111b3755bbcff39ed11c5271f031055ef7b22fdd1f5ed345",
        ),
        (
            "button \"OK\" appearance=\"none\" -exact-press-opacity=0.5",
            "f44896c948c6b6c31120016f01819f692408e5f40700e87ed50e19dccfc7e448",
        ),
        (
            "video \"/clip.mp4\" preventsDisplaySleepDuringVideoPlayback=true",
            "35b803d769a052c2512877e7ae30a0f22611a42b9be3ead536117ea1579cbcd3",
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
            "f41c8a4be388105a2db0e31d95755ff1fd281f167b8b41f53f591072d0632e28",
        );
    }
}

#[test]
fn svg_names_keep_their_legacy_rows_elsewhere() {
    let text = [
        (
            "feRadius",
            "8ccfdb57b9dfcd1a2ab12b5735b4c8d11cc538e01c42cd885af23c342344c8c4",
        ),
        (
            "feOrder",
            "e6f080194a4faa9ca87a67c9cdfa6b29f1e5f151aaff35164212d8a607f9504a",
        ),
        (
            "textX",
            "12830c26021ffc8ffe3248f20ef8c5ba373606f98814f27906038e8c1743f44a",
        ),
        (
            "textY",
            "a97ba907ad7c9c26fe7dbbc926c099b90f8a5c183ee517ace2b8a1931bbc125a",
        ),
        (
            "textDx",
            "beb7f51355e05169428ac1a6da9ef409a70730baffffc6b119ec49795f077b07",
        ),
        (
            "textDy",
            "bbb8956b28001319d0cb773826f4510302d780e2a1d0bbeca3b26d45b5f14f14",
        ),
    ];
    let lights = [
        (
            "lightX",
            "aa7c288e80ceff60b7401134b9f4f97a3f0b6333412b6359ac3e500201808b55",
        ),
        (
            "lightY",
            "72ed83937e1d483bed5836bd33a26aa91a7dda6aa95558b95d96e5483c7fb43d",
        ),
        (
            "lightZ",
            "85594073c8bafac8a03e01bc5b979912784585ee191b8e10d2b9eb02ea753266",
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
