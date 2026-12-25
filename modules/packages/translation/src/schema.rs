//! On-device translation on Apple hosts (LLP 1172.008.000 §3.7).
use super::*;

pub const PACKAGE_ID: &str = "@exact/translation";
pub(super) const CALLS: &[(&str, &[&str])] = &[
    ("status", &["translationStatus"]),
    ("prepare", &["prepareTranslation"]),
    ("translate", &["translate"]),
];

pub fn schema() -> ModuleSchema {
    let (interface, _) =
        parse::read(include_str!("../module.contract"), PACKAGE_ID).expect("translation interface");
    let mut schema = interface.schema;
    schema.kind = ModuleKind::FirstParty;
    schema.version = env!("CARGO_PKG_VERSION").into();
    schema.doc = "Check language pairs, prepare downloads and translate offline.".into();
    let apple = [Target::Ios, Target::Macos];
    let provider = &mut schema.providers[0];
    provider.default_for_targets = apple.to_vec();
    provider.targets = Target::ALL.into_iter().map(|target| {
        let supported = apple.contains(&target);
        TargetSupport {
            target,
            supported,
            min_os: supported.then(|| "26.0".into()),
            binding: supported.then(|| "Translation".into()),
            refusal_reason: (!supported).then(|| "Use @exact/translation on iOS or macOS 26 or later. On this host, show the original text.".into()),
            predicates: vec![],
            receipt_class: ReceiptClass::Unattended,
        }
    }).collect();
    let core = schema.slices.pop().unwrap();
    for op in &mut schema.operations {
        let &(slice, _) = CALLS
            .iter()
            .find(|(_, names)| names.contains(&op.name.as_str()))
            .unwrap();
        op.slice = slice.into();
        let source = format!("swift/{}.swift", codegen::pascal_slug(slice));
        schema.slices.push(SliceDecl {
            name: slice.into(),
            link_unit: format!("exact_pkg_translation_{slice}"),
            contributions: apple
                .into_iter()
                .map(|target| BundleContribution::AdapterSources {
                    target,
                    paths: vec!["swift/Pair.swift".into(), source.clone()],
                })
                .collect(),
            ..core.clone()
        });
    }
    schema
}
