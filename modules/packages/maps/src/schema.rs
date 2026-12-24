use crate::*;

pub const PACKAGE_ID: &str = "@exact/maps";
pub fn web(layers: bool) -> String {
    // The installed view uses every block. Camera builds skip each marked pair.
    include_str!("../../../schema/src/local/install/maps/index.mjs")
        .split("/*layers*/")
        .step_by(if layers { 1 } else { 2 })
        .collect()
}

pub const CAMERA: &str = "local/@exact/maps:camera:";
pub const OVERLAYS: &str = "local/@exact/maps:layers:";

pub fn has_layers(plan: &exact_plan::Plan) -> bool {
    plan.views.iter().any(|v| {
        plan.str(v.package) == super::MAPS_PROVIDER && plan.str(v.extension).starts_with(OVERLAYS)
    })
}

pub const PROVIDER: &str = "mapkit";
pub const EVENT: &str = "onregionchange";
pub(super) const LAYERS: &[u8] = include_bytes!("../swift/MapLayers.swift");
pub(super) const SWIFT: &[u8] = include_bytes!("../swift/MapProvider.swift");

fn field(name: &str, ty: TypeRef) -> FieldDecl {
    FieldDecl {
        name: name.into(),
        ty,
        optional: false,
        doc: String::new(),
    }
}

fn number(min: f64, max: f64) -> TypeRef {
    TypeRef::Float {
        min: Some(min),
        max: Some(max),
    }
}

fn named(name: &str) -> TypeRef {
    TypeRef::Named { name: name.into() }
}

fn target_support(target: Target) -> TargetSupport {
    let reason = match target {
        Target::Ios | Target::Macos => None,
        Target::Android => Some("MapLibre requires native libraries in Android packages."),
        Target::Web => Some("MapKit requires an Apple host."),
        Target::Tvos => Some("The MapKit camera has no tvOS focus and remote binding."),
        Target::Linux | Target::Windows => {
            Some("This host cannot embed a MapLibre Native surface.")
        }
    };
    TargetSupport {
        target,
        supported: reason.is_none(),
        min_os: None,
        refusal_reason: reason.map(|why| format!("{why} Use the map on iOS, macOS or web.")),
        binding: reason.is_none().then(|| "MKMapView".into()),
        predicates: vec![],
        receipt_class: ReceiptClass::Unattended,
    }
}

fn maplibre(target: Target) -> TargetSupport {
    let mut row = target_support(target);
    if target == Target::Web {
        row.supported = true;
        row.refusal_reason = None;
        row.binding = Some("maplibre-gl".into());
    } else if row.supported {
        row.supported = false;
        row.refusal_reason = Some("Use the MapKit provider on Apple hosts.".into());
        row.binding = None;
    }
    row
}

pub fn schema() -> ModuleSchema {
    projected(true)
}

pub fn projected(layers: bool) -> ModuleSchema {
    let apple = [Target::Ios, Target::Macos];
    let latitude = number(-90., 90.);
    let longitude = number(-180., 180.);
    let center = field("center", named("MapCenter"));
    let zoom = field("zoom", number(0., 22.));
    let mut paths = vec!["swift/MapProvider.swift".into()];
    if layers {
        paths.push("swift/MapLayers.swift".into());
    }
    let mut schema = ModuleSchema {
        package_id: PACKAGE_ID.into(),
        kind: ModuleKind::FirstParty,
        version: env!("CARGO_PKG_VERSION").into(),
        doc: "Interactive map with a camera and visible bounds.".into(),
        allowed_profiles: vec![],
        coordinators: vec![],
        shapes: vec![
            ShapeDecl {
                name: "MapCenter".into(),
                fields: vec![
                    field("latitude", latitude.clone()),
                    field("longitude", longitude.clone()),
                ],
                doc: "Geographic coordinates in degrees.".into(),
            },
            ShapeDecl {
                name: "MapBounds".into(),
                fields: vec![
                    field("north", latitude.clone()),
                    field("south", latitude),
                    field("east", longitude.clone()),
                    field("west", longitude),
                ],
                doc:
                    "The east longitude is smaller than the west longitude across the antimeridian."
                        .into(),
            },
            ShapeDecl {
                name: "MapRegion".into(),
                fields: vec![
                    center.clone(),
                    zoom.clone(),
                    field("bounds", named("MapBounds")),
                ],
                doc: "Settled camera and visible bounds.".into(),
            },
        ],
        enums: vec![],
        slices: vec![SliceDecl {
            name: "core".into(),
            link_unit: String::new(),
            shared_rust_core: None,
            host_services: vec![],
            grants: vec![],
            contributions: apple
                .into_iter()
                .map(|target| BundleContribution::AdapterSources {
                    target,
                    paths: paths.clone(),
                })
                .collect(),
            required_config_keys: vec![],
            doc: "MapKit view.".into(),
        }],
        providers: vec![ProviderDecl {
            name: PROVIDER.into(),
            default_for_targets: apple.to_vec(),
            targets: Target::ALL.into_iter().map(target_support).collect(),
            contributions: vec![],
            required_config_keys: vec![],
        }],
        operations: vec![],
        published_values: vec![],
        streams: vec![],
        views: vec![ViewDecl {
            name: "Map".into(),
            slice: "core".into(),
            props: vec![
                center,
                zoom,
                FieldDecl {
                    name: "cameraPaddingBottom".into(),
                    ty: TypeRef::Option {
                        inner: Box::new(TypeRef::Float {
                            min: Some(0.),
                            max: None,
                        }),
                    },
                    optional: true,
                    doc: "Space above the map’s bottom safe edge in CSS pixels.".into(),
                },
            ],
            commands: vec![],
            events: vec![ViewEventDecl {
                name: EVENT.into(),
                payload: named("MapRegion"),
                doc: "Reports the viewport after a move settles.".into(),
            }],
            grants: vec![],
            doc: "A pan and zoom map.".into(),
        }],
        activation_roots: vec![],
    };
    schema.providers.push(ProviderDecl {
        name: "maplibre".into(),
        default_for_targets: vec![Target::Web],
        targets: Target::ALL.into_iter().map(maplibre).collect(),
        contributions: vec![],
        required_config_keys: vec!["styleUrl".into()],
    });
    // The installed web view calls the same point a MapCoordinate.
    let source = include_str!("../../../schema/src/local/install/maps/module.contract")
        .replace("MapCoordinate", "MapCenter");
    let (interface, _) = super::parse::read(&source, "local/maps").expect("maps interface");
    let overlay = interface.schema.views.into_iter().next().unwrap();
    let view = &mut schema.views[0];
    view.events.extend(
        overlay
            .events
            .into_iter()
            .filter(|e| layers || e.name == "unavailable"),
    );
    if !layers {
        return schema;
    }
    view.props.extend(
        overlay
            .props
            .into_iter()
            .filter(|p| p.optional && p.name != "cameraPaddingBottom"),
    );
    schema.shapes.extend(
        interface
            .schema
            .shapes
            .into_iter()
            .filter(|s| s.name != "MapCenter"),
    );
    schema
}
