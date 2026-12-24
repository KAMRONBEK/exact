//! One reading of the device's position while the app is open (LLP 1209.003 D1).
#![forbid(unsafe_code)]

pub use exact_module_schema::local::location::*;
use exact_module_schema::*;

pub const ANDROID_SOURCE: &str = include_str!("../android/Location.kt");
pub const KOTLIN_PACKAGE: &str = "exact.modules.exact_location";
pub const ANDROID_PERMISSION: &str = "android.permission.ACCESS_COARSE_LOCATION";

fn field(name: &str, ty: TypeRef, optional: bool, doc: &str) -> FieldDecl {
    FieldDecl {
        name: name.into(),
        ty,
        optional,
        doc: doc.into(),
    }
}

fn named(name: &str) -> TypeRef {
    TypeRef::Named { name: name.into() }
}

fn degrees(bound: f64) -> TypeRef {
    TypeRef::Float {
        min: Some(-bound),
        max: Some(bound),
    }
}

fn enumeration(name: &str, members: &[&str], doc: &str) -> EnumDecl {
    EnumDecl {
        name: name.into(),
        members: members.iter().map(|&m| m.into()).collect(),
        doc: doc.into(),
    }
}

fn shape(name: &str, fields: Vec<FieldDecl>, doc: &str) -> ShapeDecl {
    ShapeDecl {
        name: name.into(),
        fields,
        doc: doc.into(),
    }
}

fn operation(name: &str, result: &str, contention: ContentionPolicy, doc: &str) -> OperationDecl {
    OperationDecl {
        name: name.into(),
        slice: CORE.into(),
        affinity: ExecutionAffinity::Main,
        sync_from_owner: false,
        read_only: false,
        args: vec![],
        result: named(result),
        errors: vec!["Cancelled".into()],
        resources: vec![],
        coordinators: vec![],
        contention,
        retain_lease_across_callbacks: false,
        callbacks: vec![],
        durable: None,
        grants: vec![],
        requires_user_activation: false,
        requires_foreground: true,
        doc: doc.into(),
    }
}

pub fn schema() -> ModuleSchema {
    let mut supported = Vec::new();
    let mut contributions = vec![
        BundleContribution::InfoPlist {
            key: "NSLocationWhenInUseUsageDescription".into(),
            value: "Shows what is near you.".into(),
        },
        BundleContribution::AndroidPermission {
            name: ANDROID_PERMISSION.into(),
        },
    ];
    let targets = Target::ALL
        .into_iter()
        .map(|target| {
            let adapter = match target {
                Target::Ios => Some(("CLLocationManager", "swift/Location.swift")),
                Target::Android => Some(("LocationManager", "android/Location.kt")),
                Target::Web => Some(("Geolocation", "web/location.mjs")),
                Target::Macos | Target::Linux | Target::Windows | Target::Tvos => None,
            };
            if let Some((_, path)) = adapter {
                supported.push(target);
                contributions.push(BundleContribution::AdapterSources {
                    target,
                    paths: vec![path.into()],
                });
            }
            TargetSupport {
                target,
                supported: adapter.is_some(),
                min_os: None,
                refusal_reason: adapter
                    .is_none()
                    .then(|| "Let the person choose a place instead.".into()),
                binding: adapter.map(|(binding, _)| binding.into()),
                predicates: vec![],
                receipt_class: ReceiptClass::Unattended,
            }
        })
        .collect();
    ModuleSchema {
        package_id: PACKAGE_ID.into(),
        kind: ModuleKind::FirstParty,
        version: env!("CARGO_PKG_VERSION").into(),
        doc: "Find where the device is while the app is open.".into(),
        allowed_profiles: vec![],
        coordinators: vec![],
        shapes: vec![
            shape(
                "GeolocationCoordinates",
                vec![
                    field("latitude", degrees(90.0), false, "Degrees north."),
                    field("longitude", degrees(180.0), false, "Degrees east."),
                    field(
                        "accuracy",
                        TypeRef::Float {
                            min: Some(0.0),
                            max: None,
                        },
                        false,
                        "Radius of uncertainty in metres.",
                    ),
                ],
                "A position on the ground.",
            ),
            shape(
                "GeolocationResult",
                vec![
                    field("status", named("GeolocationStatus"), false, "The outcome."),
                    field(
                        "coords",
                        named("GeolocationCoordinates"),
                        true,
                        "The position when `status` is `located`.",
                    ),
                ],
                "The answer to one request.",
            ),
            shape(
                "GeolocationPermission",
                vec![field(
                    "state",
                    named("GeolocationPermissionState"),
                    false,
                    "Whether a request would ask, succeed or be refused.",
                )],
                "The person's current choice.",
            ),
        ],
        enums: vec![
            enumeration(
                "GeolocationStatus",
                &["located", "prompt", "denied", "unavailable", "timeout"],
                "How a request ended.",
            ),
            enumeration(
                "GeolocationPermissionState",
                &["prompt", "granted", "denied"],
                "The Permissions API's states.",
            ),
        ],
        slices: vec![SliceDecl {
            name: CORE.into(),
            link_unit: "exact_pkg_location_core".into(),
            shared_rust_core: None,
            host_services: vec![],
            grants: vec![GrantSpec::Capability {
                name: "geolocation".into(),
            }],
            contributions,
            required_config_keys: vec![],
            doc: "Read the position once.".into(),
        }],
        providers: vec![ProviderDecl {
            name: "default".into(),
            default_for_targets: supported,
            targets,
            contributions: vec![],
            required_config_keys: vec![],
        }],
        operations: vec![
            operation(
                POSITION,
                "GeolocationResult",
                ContentionPolicy::Queue,
                "Ask for permission if needed, then read the position.",
            ),
            operation(
                PERMISSION,
                "GeolocationPermission",
                ContentionPolicy::Queue,
                "Read the permission without asking for it.",
            ),
        ],
        published_values: vec![],
        streams: vec![],
        views: vec![],
        activation_roots: vec![],
    }
}

#[cfg(test)]
mod tests;
