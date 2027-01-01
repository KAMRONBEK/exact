//! Still image recognition (LLP 1172.008.000 §3.5).
use super::*;

pub const PACKAGE_ID: &str = "@exact/vision";
pub const WATCHOS: (&str, &[&str]) = (PACKAGE_ID, &["cropImage", "resizeImage"]);
pub(super) const CALLS: &[(&str, &[&str])] = &[
    ("barcodes", &["detectBarcodes"]),
    ("crop", &["cropImage"]),
    ("faces", &["detectFaces"]),
    ("resize", &["resizeImage"]),
    ("text", &["detectText"]),
];

pub fn schema() -> ModuleSchema {
    let (interface, _) =
        parse::read(include_str!("../module.contract"), PACKAGE_ID).expect("vision interface");
    let mut schema = interface.schema;
    schema.doc = "Crop or resize a still image, read barcodes and text, or find faces.".into();
    native_targets(
        &mut schema,
        |target| match target {
            Target::Ios | Target::Macos => Some(("Vision", None)),
            Target::Android => Some(("com.google.mlkit.vision.face.FaceDetection", None)),
            Target::Web => Some(("createImageBitmap", None)),
            _ => None,
        },
        "Use @exact/vision on iOS or macOS, detectFaces, cropImage or resizeImage on Android, or cropImage or resizeImage on the web.",
    );
    for row in &mut schema.providers[0].targets {
        let (slices, remedy) = match row.target {
            Target::Android => (
                vec!["faces".into(), "crop".into(), "resize".into()],
                "Android supports detectFaces, cropImage and resizeImage. Use detectBarcodes and detectText on iOS or macOS.",
            ),
            Target::Web => (
                vec!["crop".into(), "resize".into()],
                "The web supports cropImage and resizeImage. Use detectBarcodes and detectText on iOS or macOS, and detectFaces on iOS, macOS or Android.",
            ),
            _ => continue,
        };
        row.predicates.push(SupportPredicate {
            field: SLICE_PREDICATE.into(),
            allowed_values: slices,
        });
        row.refusal_reason = Some(remedy.into());
    }
    let apple = [Target::Ios, Target::Macos];
    let core = schema.slices.pop().unwrap();
    for op in &mut schema.operations {
        let &(slice, _) = CALLS
            .iter()
            .find(|(_, names)| names.contains(&op.name.as_str()))
            .unwrap();
        op.slice = slice.into();
        let name = codegen::pascal_slug(slice);
        let copies = matches!(slice, "crop" | "resize");
        let mut swift = vec!["swift/Picture.swift".into(), format!("swift/{name}.swift")];
        let mut kotlin = vec!["android/Picture.kt".into(), format!("android/{name}.kt")];
        if copies {
            swift.push("swift/Copies.swift".into());
            kotlin.extend(["android/Copies.kt".into(), "android/Region.kt".into()]);
        }
        if slice != "crop" {
            kotlin.push("android/Decode.kt".into());
        }
        schema.slices.push(SliceDecl {
            name: slice.into(),
            link_unit: format!("exact_pkg_vision_{slice}"),
            contributions: apple
                .into_iter()
                .map(|target| BundleContribution::AdapterSources {
                    target,
                    paths: swift.clone(),
                })
                .chain((copies || slice == "faces").then_some({
                    BundleContribution::AdapterSources {
                        target: Target::Android,
                        paths: kotlin,
                    }
                }))
                .chain(copies.then(|| BundleContribution::AdapterSources {
                    target: Target::Web,
                    paths: vec!["web/vision.mjs".into()],
                }))
                .collect(),
            ..core.clone()
        });
    }
    schema
}

pub fn linked(plan: &exact_plan::Plan, id: &str) -> Result<ModuleSchema, String> {
    linked_slice(
        plan,
        id,
        schema(),
        CALLS,
        include_bytes!("../../../registry/declarations/vision.json"),
    )
}

pub fn folders(app: &Path) -> Result<BTreeSet<String>, String> {
    let mut folders = BTreeSet::new();
    use exact_grants::{Grant, GrantSet};
    let manifest = release::read_manifest(app)?;
    for line in grant_lines(&manifest).filter(|line| !line.contains(['\r', '\n'])) {
        let Ok(set) = GrantSet::parse(line) else {
            continue;
        };
        for grant in set.iter() {
            let Grant::FsRead(prefix) = grant else {
                continue;
            };
            let parts = prefix.components();
            if parts[0] == "app:" {
                folders.insert(parts.join("/"));
            }
        }
    }
    Ok(folders)
}
