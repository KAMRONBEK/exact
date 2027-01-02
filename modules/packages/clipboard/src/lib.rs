//! `@exact/clipboard`: W3C Async Clipboard schema, the shared Rust PNG/APNG and HTML
//! sanitizer link unit, and TTL temp-file cleanup (LLP 1172.008.000 §3.7, LLP 1172.008 E3).
#![deny(unsafe_code)]

#[cfg(any(target_os = "ios", target_os = "macos", test))]
mod apple_writer;
#[cfg(test)]
mod apple_writer_tests;
pub mod ffi;
mod link;
pub mod native;
mod sanitize;
pub mod writer;

#[cfg(test)]
mod native_tests;
#[cfg(test)]
mod tests;

pub use link::link_html;
pub use sanitize::{
    crc32_ieee, sanitize_html, sanitize_png, SanitizeError, ALLOWED_PNG_CHUNKS, ALLOWED_TAGS,
    DROP_BODY_TAGS, MAX_CLIPBOARD_BYTES, MAX_DEPTH,
};

use exact_module_doubles::{L1Reducer, ReducerEffect, ReducerInput, ReducerState, StepEnv};
use exact_module_schema::*;
use serde_json::{json, Value as Json};
use std::collections::BTreeMap;
use std::path::PathBuf;

mod identity;
mod image;
mod items;
use identity::{
    CHANGES, DETECT, EXPIRES_IN, HAS_WEB_URL, IMAGE, ITEMS, KINDS, LINK, LOCAL_ONLY, PASTE,
    READ_IMAGE, READ_TEXT, SENSITIVE, TOO_LARGE, WRITE_ITEMS, WRITE_TEXT,
};
pub use identity::{
    CORE, MAX_PIXELS, MAX_READ_BYTES, PACKAGE_ID, WRITE_HTML, WRITE_IMAGE, WRITE_PNG, WRITE_URL,
};

pub const KOTLIN_PACKAGE: &str = "exact.modules.exact_clipboard";

const INVALID_PNG: &str = "INVALID_PNG";
const WRITE_IMAGE_ERRORS: [&str; 3] = ["UNREADABLE_SOURCE", "INVALID_IMAGE", "PAYLOAD_TOO_LARGE"];

/// Public failure codes for picture writes on hosts that link the clipboard sanitizer.
pub fn picture_write_error(body: &[u8]) -> Option<&'static str> {
    WRITE_IMAGE_ERRORS
        .into_iter()
        .chain([INVALID_PNG])
        .find(|code| body == code.as_bytes())
}

/// The Kotlin that the Android host links for the operations of `linked`, each file with its name.
/// `ExactClipboard.kt` is the session adapter.
pub fn android_sources(linked: &ModuleSchema) -> Vec<(&'static str, &'static str)> {
    let calls = |name: &str| linked.operations.iter().any(|op| op.name == name);
    let mut sources = Vec::new();
    if calls(READ_TEXT) {
        sources.push(("ReadText.kt", include_str!("../android/ReadText.kt")));
    }
    if calls(READ_IMAGE) || calls(WRITE_IMAGE) {
        sources.push(("Picture.kt", include_str!("../android/Picture.kt")));
    }
    if calls(READ_IMAGE) {
        sources.push(("ReadImage.kt", include_str!("../android/ReadImage.kt")));
    }
    let pictures = calls(WRITE_PNG) || calls(WRITE_IMAGE);
    if linked.streams.iter().any(|s| s.name == CHANGES) {
        sources.push((
            "ClipboardKinds.kt",
            include_str!("../android/ClipboardKinds.kt"),
        ));
    }
    if calls(WRITE_URL) {
        sources.push(("WriteUrl.kt", include_str!("../android/WriteUrl.kt")));
    }
    if calls(WRITE_TEXT) || calls(WRITE_HTML) || calls(WRITE_URL) || pictures {
        sources.push(("Write.kt", include_str!("../android/Write.kt")));
        sources.push((
            "WriteOptions.kt",
            include_str!("../android/WriteOptions.kt"),
        ));
        // The host compiles this file too, for `copyText`. Kotlin names the class after the file,
        // so another name keeps the two apart in one app.
        sources.push(("WriteClip.kt", include_str!("../android/ClipboardText.kt")));
    }
    if calls(WRITE_HTML) {
        sources.push(("WriteHtml.kt", include_str!("../android/WriteHtml.kt")));
    }
    if pictures {
        sources.push(("WritePng.kt", include_str!("../android/WritePng.kt")));
    }
    if calls(WRITE_IMAGE) {
        sources.push(("WriteImage.kt", include_str!("../android/WriteImage.kt")));
    }
    if calls(WRITE_HTML) || pictures {
        sources.push(("Sanitizer.kt", include_str!("../android/Sanitizer.kt")));
    }
    sources
}

/// The provider of `WritePng.kt`. Android lends the address of a copied picture to the app that pastes it.
pub fn android_pictures() -> exact_module_schema::android::Component {
    let attributes = [
        ("authorities", "${applicationId}.exact-clipboard"),
        ("exported", "false"),
        ("grantUriPermissions", "true"),
    ];
    exact_module_schema::android::Component {
        element: "provider".into(),
        name: format!("{KOTLIN_PACKAGE}.ClipboardPictures"),
        attributes: attributes.map(|(k, v)| (k.into(), v.into())).into(),
        metadata: BTreeMap::new(),
        properties: BTreeMap::new(),
        filters: vec![],
    }
}

/// Manages clipboard spill temp files cleaned on TTL expiry and `destroy()` (LLP 1172.008.000 §3.7).
#[derive(Default)]
pub struct ClipboardTempTracker {
    entries: BTreeMap<PathBuf, u64>,
}

impl ClipboardTempTracker {
    pub fn track(&mut self, path: PathBuf, expires_at_ms: u64) {
        self.entries.insert(path, expires_at_ms);
    }

    pub fn sweep_expired(&mut self, now_ms: u64) -> usize {
        let expired: Vec<PathBuf> = self
            .entries
            .iter()
            .filter(|(_, &exp)| exp <= now_ms)
            .map(|(p, _)| p.clone())
            .collect();
        for p in &expired {
            self.entries.remove(p);
            let _ = std::fs::remove_file(p);
        }
        expired.len()
    }

    /// Stops tracking `path` and unlinks it; false when it was not tracked.
    pub fn discard(&mut self, path: &std::path::Path) -> bool {
        let tracked = self.entries.remove(path).is_some();
        if tracked {
            let _ = std::fs::remove_file(path);
        }
        tracked
    }

    pub fn paths(&self) -> Vec<PathBuf> {
        self.entries.keys().cloned().collect()
    }

    pub fn destroy(&mut self) -> usize {
        let all = std::mem::take(&mut self.entries);
        let n = all.len();
        for (p, _) in all {
            let _ = std::fs::remove_file(p);
        }
        n
    }
}

/// The options that both writes take.
fn write_options() -> [FieldDecl; 3] {
    [
        FieldDecl {
            name: SENSITIVE.into(),
            ty: TypeRef::Bool,
            optional: true,
            doc: "Hide the Android preview, keep the copy local on iOS or mark it as concealed on macOS.".into(),
        },
        FieldDecl {
            name: EXPIRES_IN.into(),
            ty: TypeRef::Float {
                min: None,
                max: None,
            },
            optional: true,
            doc: "Milliseconds until the system removes the content.".into(),
        },
        FieldDecl {
            name: LOCAL_ONLY.into(),
            ty: TypeRef::Bool,
            optional: true,
            doc: "Keep the content off the person's other devices.".into(),
        },
    ]
}

/// A host links only the files its calls need (`exact_module_schema::local::clipboard_provider`).
fn apple_sources(files: &[&str]) -> Vec<BundleContribution> {
    [Target::Ios, Target::Macos]
        .map(|target| BundleContribution::AdapterSources {
            target,
            paths: files
                .iter()
                .map(|name| format!("swift/{name}.swift"))
                .collect(),
        })
        .into()
}

pub fn schema() -> ModuleSchema {
    let slice = |name: &str, link_unit: &str, doc: &str| SliceDecl {
        name: name.into(),
        link_unit: link_unit.into(),
        shared_rust_core: None,
        host_services: vec![],
        grants: vec![],
        contributions: vec![],
        required_config_keys: vec![],
        doc: doc.into(),
    };
    let kind = |name: &str, doc: &str| FieldDecl {
        name: name.into(),
        ty: TypeRef::Bool,
        optional: false,
        doc: doc.into(),
    };
    ModuleSchema {
        package_id: PACKAGE_ID.into(),
        kind: ModuleKind::FirstParty,
        version: "0.1.0".into(),
        doc: "W3C Async Clipboard with shared Rust HTML and PNG/APNG sanitization.".into(),
        allowed_profiles: vec![],
        coordinators: vec![],
        shapes: vec![items::shape(), image::shape(), ShapeDecl {
            name: "ClipboardText".into(),
            fields: vec![FieldDecl {
                name: "text".into(),
                ty: TypeRef::Option {
                    inner: Box::new(TypeRef::String { max_bytes: None }),
                },
                optional: false,
                doc: "Plain text read from the clipboard, or none when empty.".into(),
            }],
            doc: "Result record for reading plain text from the clipboard.".into(),
        },
        ShapeDecl {
            name: "ClipboardKinds".into(),
            fields: vec![
                kind("text", "Plain text."),
                kind("url", "An address or a list of files."),
                kind("html", "HTML."),
                kind("image", "A picture."),
            ],
            doc: "The kinds of content on the clipboard.".into(),
        }],
        enums: vec![],
        slices: vec![SliceDecl {
            name: "core".into(),
            link_unit: "exact_clipboard_core".into(),
            shared_rust_core: Some("exact_pkg_clipboard".into()),
            host_services: vec![],
            grants: vec![],
            // The Apple hosts write plain text themselves.
            contributions: apple_sources(&["Module", "ReadText", "Sanitizer", "Write", "WriteHtml", "WritePng", "WriteText"]),
            required_config_keys: vec![],
            doc: "Text, sanitized HTML, and sanitized PNG/APNG clipboard read/write.".into(),
        },
        SliceDecl {
            contributions: apple_sources(&["ClipboardItems", "Write"]),
            ..slice(ITEMS, "exact_clipboard_items", "Copy ordered items with private representations.")
        },
        SliceDecl {
            contributions: apple_sources(&["Module", "Address", "Write", "WriteUrl"]),
            ..slice(LINK, "exact_clipboard_link", "Write an address.")
        },
        SliceDecl {
            contributions: apple_sources(&["Module", "Kinds"]),
            ..slice(KINDS, "exact_clipboard_kinds", "Follow the kinds of content on the clipboard.")
        },
        SliceDecl {
            contributions: apple_sources(&["Module", "WebURL"]),
            ..slice(DETECT, "exact_clipboard_detect", "What the clipboard probably holds, without its contents.")
        },
        SliceDecl {
            contributions: apple_sources(&["Module", "Sanitizer", "Write", "PicturePNG", "WriteImage"]),
            ..slice(IMAGE, "exact_clipboard_image", "Copy a picture by its address.")
        },
        SliceDecl {
            contributions: apple_sources(&["Module", "Sanitizer", "PicturePNG", "ReadImage"]),
            ..slice(PASTE, "exact_clipboard_paste", "Paste a picture into a temporary file.")
        }],
        providers: vec![ProviderDecl {
            name: "default".into(),
            default_for_targets: vec![
                Target::Ios,
                Target::Macos,
                Target::Android,
                Target::Web,
                Target::Linux,
                Target::Windows,
            ],
            targets: Target::ALL
                .into_iter()
                .map(|t| {
                    let supported = t != Target::Tvos;
                    let (served, refusal) = match t {
                        Target::Tvos => (None, Some("tvOS has no system pasteboard")),
                        Target::Android | Target::Linux | Target::Windows => (
                            Some(vec![CORE, LINK, KINDS, IMAGE, PASTE]),
                            Some("hasProbableWebURL works on iOS and macOS. On Android, Linux and Windows, clipboardKinds tells what the clipboard holds."),
                        ),
                        Target::Web => (
                            Some(vec![CORE, LINK, IMAGE, PASTE]),
                            Some("A page cannot see what the clipboard holds without asking to read it."),
                        ),
                        Target::Ios | Target::Macos => (None, None),
                    };
                    TargetSupport {
                        target: t,
                        supported,
                        min_os: None,
                        refusal_reason: refusal.map(str::to_owned),
                        binding: supported.then(|| format!("clipboard_{}", t.as_str())),
                        predicates: served
                            .map(|slices| SupportPredicate {
                                field: SLICE_PREDICATE.into(),
                                allowed_values: slices.into_iter().map(str::to_owned).collect(),
                            })
                            .into_iter()
                            .collect(),
                        receipt_class: ReceiptClass::Unattended,
                    }
                })
                .collect(),
            contributions: vec![],
            required_config_keys: vec![],
        }],
        operations: vec![
            items::write(),
            image::write(),
            image::read(),
            OperationDecl {
                name: READ_TEXT.into(),
                slice: "core".into(),
                affinity: ExecutionAffinity::Pool,
                sync_from_owner: false,
                args: vec![],
                result: TypeRef::Named {
                    name: "ClipboardText".into(),
                },
                // Older web builds use the second spelling. Tests can inject either.
                errors: vec!["PermissionDenied".into(), "PERMISSION_DENIED".into()],
                resources: vec![ResourceKey::new(PACKAGE_ID, "pasteboard")],
                coordinators: vec![],
                contention: ContentionPolicy::Queue,
                retain_lease_across_callbacks: false,
                callbacks: vec![],
                durable: None,
                grants: vec![GrantSpec::Capability {
                    name: "clipboard.read".into(),
                }],
                read_only: false,
                requires_user_activation: true,
                requires_foreground: true,
                doc: "Read plain text from clipboard.".into(),
            },
            OperationDecl {
                name: HAS_WEB_URL.into(),
                slice: DETECT.into(),
                affinity: ExecutionAffinity::Pool,
                sync_from_owner: false,
                args: vec![],
                result: TypeRef::Bool,
                errors: vec![],
                resources: vec![],
                coordinators: vec![],
                contention: ContentionPolicy::Queue,
                retain_lease_across_callbacks: false,
                callbacks: vec![],
                durable: None,
                grants: vec![GrantSpec::Capability {
                    name: "clipboard.read".into(),
                }],
                read_only: false,
                requires_user_activation: false,
                requires_foreground: true,
                doc: "Whether the clipboard probably holds a web address.".into(),
            },
            OperationDecl {
                name: WRITE_TEXT.into(),
                slice: "core".into(),
                affinity: ExecutionAffinity::Pool,
                sync_from_owner: false,
                args: [FieldDecl {
                    name: "text".into(),
                    ty: TypeRef::String { max_bytes: None },
                    optional: false,
                    doc: "UTF-8 text.".into(),
                }]
                .into_iter()
                .chain(write_options())
                .collect(),
                result: TypeRef::Unit,
                errors: vec!["PAYLOAD_TOO_LARGE".into(), TOO_LARGE.into()],
                resources: vec![ResourceKey::new(PACKAGE_ID, "pasteboard")],
                coordinators: vec![],
                contention: ContentionPolicy::Queue,
                retain_lease_across_callbacks: false,
                callbacks: vec![],
                durable: None,
                grants: vec![GrantSpec::Capability {
                    name: "clipboard.write".into(),
                }],
                read_only: false,
                requires_user_activation: false,
                requires_foreground: true,
                doc: "Write plain text to clipboard.".into(),
            },
            OperationDecl {
                name: WRITE_HTML.into(),
                slice: "core".into(),
                affinity: ExecutionAffinity::Pool,
                sync_from_owner: false,
                args: [
                    FieldDecl {
                        name: "html".into(),
                        ty: TypeRef::String { max_bytes: None },
                        optional: false,
                        doc: "HTML markup sanitized before writing.".into(),
                    },
                    FieldDecl {
                        name: "text".into(),
                        ty: TypeRef::String { max_bytes: None },
                        optional: true,
                        doc: "What a plain-text field gets. Without it, the text of the HTML."
                            .into(),
                    },
                ]
                .into_iter()
                .chain(write_options())
                .collect(),
                result: TypeRef::String { max_bytes: None },
                errors: vec!["PAYLOAD_TOO_LARGE".into(), TOO_LARGE.into()],
                resources: vec![ResourceKey::new(PACKAGE_ID, "pasteboard")],
                coordinators: vec![],
                contention: ContentionPolicy::Queue,
                retain_lease_across_callbacks: false,
                callbacks: vec![],
                durable: None,
                grants: vec![GrantSpec::Capability {
                    name: "clipboard.write".into(),
                }],
                read_only: false,
                requires_user_activation: false,
                requires_foreground: true,
                doc: "Sanitize and write HTML to clipboard.".into(),
            },
            OperationDecl {
                name: WRITE_URL.into(),
                slice: LINK.into(),
                affinity: ExecutionAffinity::Pool,
                sync_from_owner: false,
                args: vec![
                    FieldDecl {
                        name: "url".into(),
                        ty: TypeRef::String { max_bytes: None },
                        optional: false,
                        doc: "Absolute address.".into(),
                    },
                    FieldDecl {
                        name: "title".into(),
                        ty: TypeRef::String { max_bytes: None },
                        optional: true,
                        doc: "Name that formatted text shows for the address.".into(),
                    },
                ],
                result: TypeRef::Unit,
                errors: vec!["INVALID_URL".into(), "PAYLOAD_TOO_LARGE".into(), TOO_LARGE.into()],
                resources: vec![ResourceKey::new(PACKAGE_ID, "pasteboard")],
                coordinators: vec![],
                contention: ContentionPolicy::Queue,
                retain_lease_across_callbacks: false,
                callbacks: vec![],
                durable: None,
                grants: vec![GrantSpec::Capability {
                    name: "clipboard.write".into(),
                }],
                read_only: false,
                requires_user_activation: false,
                requires_foreground: true,
                doc: "Write an address that other apps take as a link.".into(),
            },
            OperationDecl {
                name: WRITE_PNG.into(),
                slice: "core".into(),
                affinity: ExecutionAffinity::Pool,
                sync_from_owner: false,
                args: vec![FieldDecl {
                    name: "png".into(),
                    ty: TypeRef::Bytes {
                        max_bytes: Some(MAX_CLIPBOARD_BYTES as u32),
                    },
                    optional: false,
                    doc: "PNG or APNG bytes sanitized before writing.".into(),
                }],
                result: TypeRef::Unit,
                errors: vec![
                    "PAYLOAD_TOO_LARGE".into(),
                    INVALID_PNG.into(),
                    "SPILL_FAILED".into(),
                ],
                resources: vec![ResourceKey::new(PACKAGE_ID, "pasteboard")],
                coordinators: vec![],
                contention: ContentionPolicy::Queue,
                retain_lease_across_callbacks: false,
                callbacks: vec![],
                durable: None,
                grants: vec![GrantSpec::Capability {
                    name: "clipboard.write".into(),
                }],
                read_only: false,
                requires_user_activation: false,
                requires_foreground: true,
                doc: "Sanitize a PNG/APNG and write it to clipboard.".into(),
            },
        ],
        published_values: vec![],
        streams: vec![StreamDecl {
            name: CHANGES.into(),
            slice: KINDS.into(),
            args: vec![],
            item: TypeRef::Named {
                name: "ClipboardKinds".into(),
            },
            contract: StreamContract::LatestValue { window_ms: 16 },
            grants: vec![],
            doc: "The kinds of content on the clipboard, never the content.".into(),
        }],
        views: vec![],
        activation_roots: vec![],
    }
}

/// The sanitized HTML, and the text that a plain-text field gets.
pub fn rich_html(html: &str, text: Option<&str>) -> Result<(String, String), SanitizeError> {
    let clean = sanitize_html(html)?;
    let text = match text {
        Some(text) => {
            sanitize::check_cap(text.len())?;
            text.to_owned()
        }
        None => sanitize::plain_text(&clean),
    };
    Ok((clean, text))
}

/// Text representations of the current item, also stored in the test double's session.
#[derive(Default, serde::Serialize)]
struct ClipboardItem {
    text: Option<String>,
    html: Option<String>,
}

impl ClipboardItem {
    fn text(value: &str) -> Self {
        Self {
            text: Some(value.to_owned()),
            html: None,
        }
    }

    fn html(clean: &str, text: Option<&str>) -> Self {
        Self {
            text: Some(text.map_or_else(|| sanitize::plain_text(clean), str::to_owned)),
            html: Some(clean.to_owned()),
        }
    }
}

/// Pure package-owned L1 reducer for `@exact/clipboard` (`Binding::Double`, E12).
pub struct ClipboardReducer;

impl L1Reducer for ClipboardReducer {
    fn initial_state(&self) -> ReducerState {
        ReducerState {
            session: json!(ClipboardItem::default()),
            durable: json!({}),
        }
    }

    fn step(
        &self,
        state: &ReducerState,
        input: &ReducerInput,
        _env: &StepEnv,
    ) -> (ReducerState, Vec<ReducerEffect>) {
        let mut next = state.clone();
        let ReducerInput::Call {
            request_id,
            operation,
            args,
        } = input
        else {
            return (next, Vec::new());
        };
        let result = match operation.as_str() {
            WRITE_ITEMS => items::copy(args.get("items")).map(|copy| {
                next.session = copy;
                Json::Bool(true)
            }),
            WRITE_TEXT => {
                let text = args.get("text").and_then(Json::as_str).unwrap_or("");
                if text.len() > MAX_CLIPBOARD_BYTES {
                    Err("PAYLOAD_TOO_LARGE".into())
                } else {
                    next.session = json!(ClipboardItem::text(text));
                    Ok(Json::Null)
                }
            }
            READ_IMAGE => Ok(json!({"path":null,"type":null,"width":null,"height":null})),
            READ_TEXT => Ok(json!({ "text": next.session["text"] })),
            WRITE_HTML => {
                let raw = args.get("html").and_then(Json::as_str).unwrap_or("");
                let text = args.get("text").and_then(Json::as_str);
                rich_html(raw, text)
                    .map(|(clean, text)| {
                        next.session = json!(ClipboardItem::html(&clean, Some(&text)));
                        Json::String(clean)
                    })
                    .map_err(|error| error.code().to_owned())
            }
            WRITE_URL => {
                let url = args.get("url").and_then(Json::as_str).unwrap_or("");
                let title = args.get("title").and_then(Json::as_str);
                link_html(url, title)
                    .map(|html| {
                        let text = Some(url.to_owned());
                        next.session = json!(ClipboardItem { text, html });
                        Json::Null
                    })
                    .map_err(str::to_owned)
            }
            WRITE_IMAGE => {
                next.session = json!(ClipboardItem::default());
                Ok(Json::Null)
            }
            WRITE_PNG => {
                let bytes: Option<Vec<u8>> =
                    args.get("png").and_then(Json::as_array).and_then(|values| {
                        values
                            .iter()
                            .map(|v| v.as_u64().and_then(|n| u8::try_from(n).ok()))
                            .collect()
                    });
                match bytes.as_deref().map(sanitize_png) {
                    Some(Ok(_)) => {
                        next.session = json!(ClipboardItem::default());
                        Ok(Json::Null)
                    }
                    Some(Err(SanitizeError::PayloadTooLarge { .. })) => {
                        Err("PAYLOAD_TOO_LARGE".into())
                    }
                    _ => Err("INVALID_PNG".into()),
                }
            }
            _ => return (next, Vec::new()),
        };
        (
            next,
            vec![ReducerEffect::Reply {
                request_id: *request_id,
                result,
            }],
        )
    }
}

/// Linux and Windows offer both HTML and plain text to the system clipboard.
pub fn desktop_html(fields: &BTreeMap<String, Json>) -> Result<(String, String), String> {
    if fields.get(EXPIRES_IN).is_some_and(|v| !v.is_null()) {
        return Err("This clipboard cannot expire a copy. Omit expiresIn.".into());
    }
    if fields.get(LOCAL_ONLY).and_then(Json::as_bool) == Some(true) {
        return Err("This clipboard cannot prevent synchronization. Omit localOnly.".into());
    }
    let text = |name| fields.get(name).and_then(Json::as_str);
    rich_html(text("html").unwrap_or_default(), text("text")).map_err(|e| e.code().to_owned())
}
