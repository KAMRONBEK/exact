use crate::*;

pub const PACKAGE_ID: &str = "@exact/webview";

/// Implementation files of each native slice, relative to the package directory and
/// declared in the slice's `AdapterSources`. Both slices of a target share its profile
/// helpers, so a standalone build of either slice compiles them.
pub const ANDROID_EMBED_SOURCES: [&str; 2] = [
    "android/ExactWebView.kt",
    "android/ExactWebViewProfileHelpers.kt",
];
pub const ANDROID_PARTITIONED_SOURCES: [&str; 2] = [
    "android/ExactWebViewPartitioned.kt",
    "android/ExactWebViewProfileHelpers.kt",
];
pub const IOS_EMBED_SOURCES: [&str; 3] = [
    "swift/ExactWebView.swift",
    "swift/ExactWebViewEmbed.swift",
    "swift/ExactWebViewProfileHelpers.swift",
];
pub const IOS_PARTITIONED_SOURCES: [&str; 2] = [
    "swift/ExactWebViewPartitioned.swift",
    "swift/ExactWebViewProfileHelpers.swift",
];

fn adapter_sources(target: Target, paths: &[&str]) -> BundleContribution {
    BundleContribution::AdapterSources {
        target,
        paths: paths.iter().map(|p| (*p).into()).collect(),
    }
}
pub const GRANT_ATTACH: &str = "webview.partition.attach";
pub const GRANT_ADMIN: &str = "webview.partition.admin";

/// Declared refusal of the `partitioned` slice on Web (LLP 1209.003 D1 row 8,
/// LLP 1172.008.000 §3.1). The `embed` slice stays supported there.
pub const WEB_PARTITIONED_REFUSAL: &str = "Web sandboxed iframes expose no persistent storage partitions or partition administration (LLP 1209.003 D1).";

const BROWSER_REFUSAL: &str = "Use the browser panel in a standalone macOS app.";

fn support(target: Target) -> TargetSupport {
    let binding = match target {
        Target::Ios | Target::Macos => Some("WKWebView"),
        Target::Android => Some("AndroidXWebViewProfileStore"),
        Target::Web => Some("SandboxedIframe"),
        _ => None,
    };
    // One reason covers both slices that Web leaves out.
    let web = format!("{WEB_PARTITIONED_REFUSAL} {BROWSER_REFUSAL}");
    let reason = match target {
        Target::Windows => {
            Some("Embedded WebView2 cell is gated on LLP 1185.003 E1 DirectComposition settlement.")
        }
        Target::Linux => Some(
            "Embedded WebKitGTK cell is gated on LLP 1185.003 E1 GTK 4 Ink composition settlement.",
        ),
        Target::Tvos => Some("WKWebView is unavailable on tvOS."),
        Target::Web => Some(web.as_str()),
        Target::Ios | Target::Android => Some(BROWSER_REFUSAL),
        Target::Macos => None,
    };
    let allowed = match target {
        Target::Web => vec!["embed".into()],
        Target::Ios | Target::Android => vec!["embed".into(), "partitioned".into()],
        _ => vec![],
    };
    TargetSupport {
        target,
        supported: binding.is_some(),
        binding: binding.map(String::from),
        min_os: None,
        refusal_reason: reason.map(String::from),
        predicates: if allowed.is_empty() {
            vec![]
        } else {
            vec![SupportPredicate {
                field: SLICE_PREDICATE.into(),
                allowed_values: allowed,
            }]
        },
        receipt_class: ReceiptClass::Unattended,
    }
}

fn string(max: u32) -> TypeRef {
    TypeRef::String {
        max_bytes: Some(max),
    }
}

fn field(name: &str, max: u32, doc: &str) -> FieldDecl {
    FieldDecl {
        name: name.into(),
        ty: string(max),
        optional: false,
        doc: doc.into(),
    }
}

fn grant(name: &str) -> GrantSpec {
    GrantSpec::Capability { name: name.into() }
}

pub fn schema() -> ModuleSchema {
    let list = OperationDecl {
        name: "listPartitions".into(),
        slice: "partitioned".into(),
        affinity: ExecutionAffinity::Pool,
        sync_from_owner: false,
        args: vec![],
        result: TypeRef::List {
            item: Box::new(TypeRef::Named {
                name: "PartitionSummary".into(),
            }),
            max_len: Some(1024),
        },
        errors: vec!["GrantDenied".into()],
        resources: vec![],
        coordinators: vec![],
        contention: ContentionPolicy::Queue,
        retain_lease_across_callbacks: false,
        callbacks: vec![],
        durable: None,
        grants: vec![grant(GRANT_ADMIN)],
        read_only: false,
        requires_user_activation: false,
        requires_foreground: false,
        doc: "List persistent partitions owned by calling appId on disk.".into(),
    };
    let delete = OperationDecl {
        name: "deletePartition".into(),
        args: vec![field(
            "partitionId",
            128,
            "Persistent partition ID to remove.",
        )],
        result: TypeRef::Unit,
        errors: vec![
            "GrantDenied".into(),
            "EphemeralAdminRefused".into(),
            "PartitionDeleteRefused".into(),
        ],
        resources: vec![ResourceKey::new(PACKAGE_ID, "partition-store")],
        doc: "Delete a persistent partition owned by calling appId.".into(),
        ..list.clone()
    };
    let mut schema = browser_schema(&Target::ALL);
    schema.operations = vec![list, delete];
    schema.shapes.push(ShapeDecl {
        name: "PartitionSummary".into(),
        fields: vec![field("partitionId", 128, "Partition ID within this app.")],
        doc: "Persistent WebView partition summary.".into(),
    });
    schema.slices.splice(
        ..0,
        [
            SliceDecl {
                name: "embed".into(),
                link_unit: "exact_pkg_webview_embed".into(),
                shared_rust_core: Some("exact-pkg-webview".into()),
                host_services: vec![],
                grants: vec![],
                contributions: vec![
                    BundleContribution::AndroidPermission {
                        name: "android.permission.INTERNET".into(),
                    },
                    adapter_sources(Target::Android, &ANDROID_EMBED_SOURCES),
                    adapter_sources(Target::Ios, &IOS_EMBED_SOURCES),
                ],
                required_config_keys: vec![],
                doc: "Basic embedded WebView surface.".into(),
            },
            SliceDecl {
                name: "partitioned".into(),
                link_unit: "exact_pkg_webview_partitioned".into(),
                shared_rust_core: Some("exact-pkg-webview".into()),
                host_services: vec![],
                grants: vec![grant(GRANT_ATTACH), grant(GRANT_ADMIN)],
                contributions: vec![
                    adapter_sources(Target::Android, &ANDROID_PARTITIONED_SOURCES),
                    adapter_sources(Target::Ios, &IOS_PARTITIONED_SOURCES),
                ],
                required_config_keys: vec![],
                doc: "Persistent (appId, partitionId) storage and cross-session partition admin."
                    .into(),
            },
        ],
    );
    schema.views.insert(
        0,
        ViewDecl {
            name: "WebView".into(),
            slice: "embed".into(),
            props: vec![
                field("src", 4096, "Initial URL to navigate to."),
                FieldDecl {
                    name: "partition".into(),
                    ty: TypeRef::Option {
                        inner: Box::new(string(128)),
                    },
                    optional: true,
                    doc: "Optional persistent partition ID (ephemeral when omitted).".into(),
                },
            ],
            commands: vec![
                ViewCommandDecl {
                    name: "navigate".into(),
                    args: vec![field("url", 4096, "Destination URL.")],
                    replay: ViewReplayPolicy::CoalesceLatest,
                    doc: "Navigate WebView to a URL.".into(),
                },
                ViewCommandDecl {
                    name: "postMessage".into(),
                    args: vec![field("channel", 128, "Isolated-world message channel.")],
                    replay: ViewReplayPolicy::Once,
                    doc: "Send an isolated-world message to the guest frame.".into(),
                },
            ],
            events: vec![ViewEventDecl {
                name: "load".into(),
                payload: string(4096),
                doc: "Fired when navigation commits or finishes loading.".into(),
            }],
            grants: vec![],
            doc: "Embedded native WebView element.".into(),
        },
    );
    schema
}

fn browser_schema(targets: &[Target]) -> ModuleSchema {
    let (surface, _) =
        super::parse::read(include_str!("../browser.contract"), super::BROWSER_PROVIDER)
            .expect("browser interface");
    let mut tab = surface.schema;
    tab.package_id = PACKAGE_ID.into();
    tab.kind = ModuleKind::FirstParty;
    tab.version = "0.1.0".into();
    tab.doc = "Embedded WebView with app-scoped partitions and private browser tabs.".into();
    let provider = &mut tab.providers[0];
    provider.targets = targets.iter().copied().map(support).collect();
    provider.default_for_targets = provider
        .targets
        .iter()
        .filter(|t| t.supported)
        .map(|t| t.target)
        .collect();
    let slice = &mut tab.slices[0];
    slice.name = BROWSER.into();
    slice.link_unit = "exact_pkg_webview_browser".into();
    slice.contributions.push(adapter_sources(
        Target::Macos,
        &["swift/ExactWebView.swift", "swift/BrowserProvider.swift"],
    ));
    let view = &mut tab.views[0];
    view.name = VIEW.into();
    view.slice = BROWSER.into();
    tab
}

pub const BROWSER: &str = "browser";
pub const BROWSER_SCHEMA: &str = "schema:browser:";
pub const VIEW: &str = "Browser";

pub(super) fn provider(plan: &exact_plan::Plan, target: Target) -> Result<ModuleSchema, String> {
    use super::{view_tag, BROWSER_PROVIDER};
    use sha2::{Digest, Sha256};
    let bytes = include_bytes!("../../../registry/declarations/webview.json");
    let expected = format!("{BROWSER_SCHEMA}{:x}", Sha256::digest(bytes));
    let linked = |id| plan.str(id) == BROWSER_PROVIDER;
    let mut views = plan.views.iter().filter(|v| linked(v.package));
    if target != Target::Macos
        || views.next().is_none_or(|v| {
            plan.str(v.extension) != expected || plan.str(v.tag) != view_tag(BROWSER_PROVIDER, VIEW)
        })
        || views.next().is_some()
        || plan
            .modules
            .iter()
            .filter(|m| linked(m.package))
            .any(|m| plan.str(m.request) != expected || !m.send || m.live)
    {
        return Err(
            "Recompile the browser panel for macOS with the installed @exact/webview schema."
                .into(),
        );
    }
    Ok(browser_schema(&[target]))
}
