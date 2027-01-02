//! Single `Info.plist`, grant-derived `entitlements.plist`, and `PrivacyInfo.xcprivacy`
//! generator shared by prebuilt development stamping and Apple release builds (`P11`, `LLP 1242` D3).

mod groups;

use crate::host_manifest::{RequiredPrivacyApi, SdkMetadata};
use crate::{SdkTarget, StampError};
use exact_module_schema::local::ios_entitlements;
pub use exact_module_schema::local::{check_mac_containers, info_keys};
pub use exact_module_schema::Target;
use exact_plan::Plan;
pub use groups::share_group;
use groups::{app_groups, declared_app_groups, widgets_group};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

mod keys;

pub use keys::{ios_info_keys, language_keys, languages, swift_code_dict, write_info_keys};

const PLIST_HEADER: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
<plist version=\"1.0\">";

pub fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}

fn valid_labels(id: &str) -> bool {
    id.split('.').all(|label| {
        !label.is_empty()
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    })
}

pub fn bundle_id_override(manifest: &contract::Manifest) -> Option<&str> {
    manifest.json["host"]["ios"]["bundleId"].as_str()
}

/// The identifier that `app.json` gives the iOS app, without the one that a build makes up.
pub fn declared_bundle_id(manifest: &contract::Manifest) -> Option<&str> {
    bundle_id_override(manifest).or(manifest.json["app"]["id"].as_str())
}

pub fn validate_bundle_id(id: &str) -> Result<(), StampError> {
    if id.contains('.') && !id.contains('_') && valid_labels(id) {
        Ok(())
    } else {
        Err(StampError::new(
            "stamp.invalid-bundle-id",
            format!("invalid CFBundleIdentifier {id:?}; use reverse-DNS labels of ASCII letters, digits and hyphens"),
        ))
    }
}

pub fn validate_apple_version(field: &str, raw: &str) -> Result<(), StampError> {
    let parts: Vec<&str> = raw.split('.').collect();
    let ok = (1..=3).contains(&parts.len())
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    if ok {
        Ok(())
    } else {
        Err(StampError::new(
            "stamp.invalid-version",
            format!("invalid {field} {raw:?}; expected 1 to 3 dot-separated numeric components"),
        ))
    }
}

/// The oldest iOS that an app linked from an Exact checkout runs on.
pub const LINKED_MINIMUM: &str = "16.0";

/// Resolve the same deployment requirement for a stamped host and a per-app link.
pub fn minimum_os(
    manifest: &contract::Manifest,
    host_minimum: Option<&str>,
) -> Result<String, StampError> {
    let version = match manifest.json.pointer("/host/ios/minimumOS") {
        Some(value) => value.as_str().ok_or_else(|| {
            StampError::new(
                "stamp.invalid-version",
                "host.ios.minimumOS must be a string",
            )
        })?,
        None => host_minimum.unwrap_or("17.0"),
    };
    validate_apple_version("MinimumOSVersion", version)?;
    if let Some(floor) = host_minimum {
        if parse_ver(version) < parse_ver(floor) {
            return Err(StampError::new(
                "stamp.minimum-os-too-low",
                format!("host.ios.minimumOS {version:?} < host minimum {floor}. Set it to \"{floor}\" or later."),
            ));
        }
    }
    Ok(version.to_owned())
}

pub fn sanitize_bundle_stem(name: &str) -> String {
    let stem: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .collect();
    if stem.is_empty() {
        "ExactApp".into()
    } else {
        stem
    }
}

pub(crate) const RESERVED_BUNDLE_ENTRIES: &[&str] = &[
    "Info.plist",
    "PrivacyInfo.xcprivacy",
    "PkgInfo",
    "_CodeSignature",
    "Assets.car",
    "Frameworks",
    "assets",
    "haptics",
    "preview.now",
    "preview.json",
    "hello.plan",
    "hello.sites",
    "hello.selections",
    "origin.plan",
    "vectors.bin",
    "font-stacks.json",
    "ExactDragReads.json",
    "ExactShareReads.json",
    "default.metallib",
    "launch.exls",
    "fixtures.json",
    "canvas-drawers.json",
    "ExactModules.json",
    "ExactPhone.json",
    "app.ibc",
    "delivery.json",
    "delivery-assets.json",
    "embedded.mobileprovision",
    "PlugIns",
    "Watch",
    "WebViews",
    "AppClips",
    "SC_Info",
];

/// Compare bundle paths under canonical decomposition and case folding.
pub fn apfs_fold(s: &str) -> String {
    if s.is_ascii() {
        return s.to_ascii_lowercase();
    }
    let nfd = icu_normalizer::DecomposingNormalizerBorrowed::new_nfd();
    let fold = icu_casemap::CaseMapper::new();
    nfd.normalize(&fold.fold_string(&nfd.normalize(s)))
        .into_owned()
}

/// Reject characters forbidden in XML 1.0 property lists (P13).
pub fn validate_plist_xml_string(key: &str, value: &str) -> Result<(), String> {
    for code in value.chars().map(u32::from) {
        let allowed = matches!(
            code,
            0x09 | 0x0A | 0x0D | 0x20..=0xD7FF | 0xE000..=0xFFFD | 0x10000..=0x10FFFF
        );
        if !allowed {
            return Err(format!(
                "manifest field `{key}` contains U+{code:04X}, which XML 1.0 forbids in Info.plist; remove non-XML control or noncharacter scalars from `{key}`"
            ));
        }
    }
    Ok(())
}

/// Derive Xcode's `PRODUCT_NAME` for `.app`, `CFBundleName`, and `CFBundleExecutable`.
/// Strips control characters and Apple path/colon separators, bounds filename length for
/// `.app.dSYM` on APFS, disambiguates reserved bundle-root entries using APFS-compatible
/// canonical case folding, and falls back to `"Hello"` when not a single normal component.
pub fn product_name(name: &str) -> String {
    use std::path::{Component, Path};
    let filtered: String = name
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '/' | '\\' | ':' | '$'))
        .collect();
    let trimmed = filtered
        .trim_start_matches(|c: char| c == '.' || c.is_whitespace())
        .trim_end();
    // Leave room for `" App"` (4 bytes) + `.app.dSYM` (9 bytes) within APFS's 255-byte limit.
    let cleaned = trimmed[..trimmed.floor_char_boundary(240)].trim_end();
    let mut components = Path::new(cleaned).components();
    let single_normal =
        matches!(components.next(), Some(Component::Normal(_))) && components.next().is_none();
    if !single_normal {
        return "Hello".into();
    }
    let folded_ext = Path::new(cleaned)
        .extension()
        .and_then(|ext| ext.to_str())
        .map(apfs_fold);
    let has_reserved_suffix = folded_ext
        .as_deref()
        .is_some_and(|ext| ["app", "framework", "appex", "dylib", "bundle"].contains(&ext));
    let folded_name = apfs_fold(cleaned);
    if has_reserved_suffix
        || RESERVED_BUNDLE_ENTRIES
            .iter()
            .any(|reserved| folded_name == apfs_fold(reserved))
    {
        return format!("{cleaned} App");
    }
    cleaned.to_owned()
}

/// The executable and display names can match modules that the SDK imports indirectly.
/// Use the same private module for Swift compilation and the scene delegate in the plist.
pub const APP_MODULE: &str = "ExactHost";

/// Return the manifest field path (`app.name` or top-level `name`) that supplied `manifest.name`.
pub fn manifest_name_key(manifest: &contract::Manifest) -> &'static str {
    if manifest.json["app"]["name"].is_string() {
        "app.name"
    } else {
        "name"
    }
}

/// Resolve the user-visible display name and its source manifest key (`short_name`,
/// then top-level `name`, then `app.name` / `manifest.name`), skipping blank strings.
pub fn manifest_display_entry(manifest: &contract::Manifest) -> (&'static str, &str) {
    for key in ["short_name", "name"] {
        if let Some(value) = manifest.json[key].as_str().filter(|s| !s.trim().is_empty()) {
            return (key, value);
        }
    }
    (manifest_name_key(manifest), &manifest.name)
}

/// Resolve the user-visible display name from a manifest (`short_name`, then `name`,
/// then `manifest.name`), skipping blank strings.
pub fn manifest_display_name(manifest: &contract::Manifest) -> &str {
    manifest_display_entry(manifest).1
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlternativeName {
    pub name: String,
    pub pronunciation: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlistOptions {
    pub bundle_id: String,
    pub display_name: Option<String>,
    pub alternative_names: Vec<AlternativeName>,
    pub bundle_name: String,
    pub executable_name: String,
    pub module_name: String,
    pub short_version: String,
    pub build_version: String,
    pub minimum_os: String,
    pub device_family: Vec<u8>,
    pub status_bar_hidden: bool,
    pub orientations: Vec<String>,
    pub user_interface_style: Option<String>,
    pub launch_colour: bool,
    pub app_accent: Option<[u32; 2]>,
    pub accent_follows_dial: bool,
    pub category: Option<String>,
    pub query_schemes: Vec<String>,
    pub url_schemes: Vec<String>,
    pub protocol_routes: BTreeMap<String, String>,
    pub webpage_origin: Option<String>,
    pub start_location: Option<String>,
    pub authentication_schemes: Vec<String>,
    pub allows_local_networking: bool,
    pub allows_arbitrary_loads: bool,
    pub allows_arbitrary_loads_in_web_content: bool,
    pub local_network_usage: Option<String>,
    pub high_refresh: bool,
    pub game_mode: bool,
    pub multiple_scenes: bool,
    pub icon_files: Vec<String>,
    pub asset_icon: Option<String>,
    pub alternate_icons: Vec<String>,
    pub app_fonts: Vec<String>,
    pub live_activities: bool,
    /// Keys that a module's device grants set to true.
    pub flags: BTreeSet<&'static str>,
    /// Literal keys from `host.ios.infoPlist`.
    pub info_keys: BTreeMap<String, Value>,
    pub background_modes: Vec<String>,
    pub background_task_identifiers: Vec<String>,
    /// The app's languages, the one it falls back to first.
    pub languages: Vec<String>,
    pub sdk: Option<SdkMetadata>,
    pub usage_descriptions: BTreeMap<String, String>,
}

const PORTRAIT: &str = "UIInterfaceOrientationPortrait";
const UPSIDE_DOWN: &str = "UIInterfaceOrientationPortraitUpsideDown";
const LANDSCAPE_LEFT: &str = "UIInterfaceOrientationLandscapeLeft";
const LANDSCAPE_RIGHT: &str = "UIInterfaceOrientationLandscapeRight";
const ALL_ORIENTATIONS: [&str; 4] = [PORTRAIT, UPSIDE_DOWN, LANDSCAPE_LEFT, LANDSCAPE_RIGHT];

fn phone_orientations(word: Option<&str>) -> &'static [&'static str] {
    match word {
        Some("any") => &ALL_ORIENTATIONS,
        Some("natural" | "portrait-primary") => &[PORTRAIT],
        Some("portrait-secondary") => &[UPSIDE_DOWN],
        Some("portrait") => &[PORTRAIT, UPSIDE_DOWN],
        Some("landscape") => &[LANDSCAPE_LEFT, LANDSCAPE_RIGHT],
        Some("landscape-primary") => &[LANDSCAPE_RIGHT],
        Some("landscape-secondary") => &[LANDSCAPE_LEFT],
        _ => &[],
    }
}

fn entries(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

pub(crate) fn strings(value: &Value) -> impl Iterator<Item = &str> {
    entries(value).iter().filter_map(Value::as_str)
}

fn invalid_manifest(message: impl Into<String>) -> StampError {
    StampError::new("stamp.invalid-manifest", message)
}

impl PlistOptions {
    pub fn for_host(
        root: &std::path::Path,
        manifest: &contract::Manifest,
        plan: &Plan,
        overrides: BundleOverrides<'_>,
        executable: &str,
        sdk: Option<SdkMetadata>,
    ) -> Result<Self, StampError> {
        let mut opts = options_from_manifest(manifest, overrides, executable, sdk)?
            .with_handoff(manifest, plan.publishes_handoff())?
            .with_languages(root, manifest)?
            .with_accent(plan);
        opts.multiple_scenes = supports_multiple_scenes(plan);
        opts.app_fonts = collect_bundled_fonts(root, plan);
        // A prebuilt host opens the location it reads. An app without routes has only the root.
        opts.start_location = opts.start_location.filter(|_| plan.router.is_some());
        Ok(opts)
    }

    pub fn with_accent(mut self, plan: &Plan) -> Self {
        self.app_accent = exact_core_link::app_accent(plan);
        self.accent_follows_dial = exact_core_link::accent_follows_dial(plan);
        self
    }

    /// The client of `exact dev ios --phone` needs the permission for the local network.
    pub fn explain_phone_saves(&mut self) {
        self.local_network_usage.get_or_insert_with(|| {
            "Connect to your Mac to display saved changes during development.".into()
        });
    }

    pub fn with_module_link(mut self, manifest: &contract::Manifest) -> Self {
        self.executable_name = sanitize_bundle_stem(&manifest.name);
        self.url_schemes.clear();
        self.with_url_schemes(manifest)
    }

    pub fn with_handoff(
        mut self,
        manifest: &contract::Manifest,
        publish: bool,
    ) -> Result<Self, StampError> {
        if publish {
            self.webpage_origin = Some(
                manifest
                    .handoff_origin()
                    .map_err(invalid_manifest)?
                    .to_owned(),
            );
        }
        Ok(self)
    }

    /// Apply the manifest settings common to linked apps and stamped hosts.
    pub fn with_manifest(mut self, manifest: &contract::Manifest) -> Result<Self, StampError> {
        let ios = &manifest.json["host"]["ios"];
        self.category = application_category(manifest);
        self.game_mode = ios["gameMode"].as_bool().unwrap_or_else(|| {
            self.category
                .as_deref()
                .is_some_and(|c| c.contains("games"))
        });
        self.high_refresh |= self.game_mode;
        self.device_family = match entries(&ios["deviceFamily"]) {
            [] => self.device_family,
            family => family
                .iter()
                .map(|item| match item.as_str() {
                    Some("iphone") => Ok(1),
                    Some("ipad") => Ok(2),
                    _ => Err(invalid_manifest(
                        "Use iphone or ipad in host.ios.deviceFamily.",
                    )),
                })
                .collect::<Result<_, _>>()?,
        };
        self.info_keys = ios_info_keys(&manifest.json).map_err(invalid_manifest)?;
        let start = manifest.json["start_url"].as_str().unwrap_or("/");
        validate_plist_xml_string("start_url", start).map_err(invalid_manifest)?;
        self.start_location = (!matches!(start, "" | "/")).then(|| start.to_owned());
        let ats = &ios["appTransportSecurity"];
        self.local_network_usage = ios["localNetworking"].as_str().map(str::to_owned);
        if let Some(text) = &self.local_network_usage {
            validate_plist_xml_string("host.ios.localNetworking", text)
                .map_err(invalid_manifest)?;
        }
        self.allows_local_networking = ats["allowsLocalNetworking"]
            .as_bool()
            .unwrap_or(self.local_network_usage.is_some());
        self.allows_arbitrary_loads = ats["allowsArbitraryLoads"].as_bool().unwrap_or(false);
        self.allows_arbitrary_loads_in_web_content = ats["allowsArbitraryLoadsInWebContent"]
            .as_bool()
            .unwrap_or(false);
        self.with_app_preferences(manifest)
            .with_url_schemes(manifest)
            .with_open_url_schemes(manifest)
            .with_background_tasks(manifest)
    }

    /// Read the app's status bar, appearance, orientation and spoken names.
    pub fn with_app_preferences(mut self, manifest: &contract::Manifest) -> Self {
        let ios = &manifest.json["host"]["ios"];
        self.status_bar_hidden = ios["statusBarHidden"].as_bool().unwrap_or(false);
        self.user_interface_style = match manifest.json["userInterfaceStyle"].as_str() {
            Some("light") => Some("Light".into()),
            Some("dark") => Some("Dark".into()),
            _ => None,
        };
        self.orientations = phone_orientations(manifest.json["orientation"].as_str())
            .iter()
            .map(|word| (*word).to_owned())
            .collect();
        self.with_app_names(manifest)
    }

    /// Include the spoken names from a schema-checked app manifest.
    pub fn with_app_names(mut self, manifest: &contract::Manifest) -> Self {
        self.alternative_names = entries(&manifest.json["host"]["ios"]["alternativeNames"])
            .iter()
            .filter_map(|row| {
                Some(AlternativeName {
                    name: row["name"].as_str()?.to_owned(),
                    pronunciation: row["pronunciationHint"].as_str().map(str::to_owned),
                })
            })
            .collect();
        self
    }

    /// Register the schemes a schema-checked app manifest declares in `host.ios.urlSchemes`
    /// after the ones already set, once each (schemes are case-insensitive, RFC 3986 §3.1).
    pub fn with_url_schemes(mut self, manifest: &contract::Manifest) -> Self {
        for scheme in strings(&manifest.json["host"]["ios"]["urlSchemes"]) {
            self.add_url_scheme(scheme);
        }
        self
    }

    /// Register `scheme` after the ones already set unless one of them differs only in case.
    pub fn add_url_scheme(&mut self, scheme: &str) {
        if !self
            .url_schemes
            .iter()
            .any(|s| s.eq_ignore_ascii_case(scheme))
        {
            self.url_schemes.push(scheme.to_owned());
        }
    }

    /// Register each `protocol_handlers` scheme and keep its path template for a development
    /// host, which serves every app and so reads the table from the bundle at launch.
    pub fn with_protocol_routes(mut self, routes: BTreeMap<String, String>) -> Self {
        for scheme in routes.keys() {
            self.add_url_scheme(scheme);
        }
        self.protocol_routes = routes;
        self
    }

    /// Declare the schemes `open_url.schemes` lets `openURL` open. The UIKit opener reads
    /// them back from the bundle, so a stamped host needs no build of its own.
    pub fn with_open_url_schemes(mut self, manifest: &contract::Manifest) -> Self {
        self.query_schemes = strings(&manifest.json["open_url"]["schemes"])
            .map(str::to_owned)
            .collect();
        self
    }

    pub fn add_background_modes(&mut self, modes: impl IntoIterator<Item = String>) {
        self.background_modes.extend(modes);
        self.background_modes.sort_unstable();
        self.background_modes.dedup();
    }

    pub fn with_background_tasks(
        mut self,
        manifest: &contract::Manifest,
    ) -> Result<Self, StampError> {
        let tasks = background_tasks_from_manifest(&self.bundle_id, manifest)?;
        let slots = ios_background_slots(&tasks);
        self.add_background_modes(slots.iter().map(|slot| {
            if slot.processing {
                "processing"
            } else {
                "fetch"
            }
            .to_owned()
        }));
        self.background_task_identifiers = slots.into_iter().map(|s| s.identifier).collect();
        Ok(self)
    }

    pub fn minimal(bundle_id: impl Into<String>, bundle_name: impl Into<String>) -> Self {
        Self {
            bundle_id: bundle_id.into(),
            bundle_name: bundle_name.into(),
            executable_name: "Hello".into(),
            module_name: "ExactHello".into(),
            short_version: "1.0".into(),
            build_version: "1".into(),
            minimum_os: "16.0".into(),
            device_family: vec![1, 2],
            url_schemes: vec!["exact3".into()],
            ..Self::default()
        }
    }
}

struct XmlPlist(String);

impl XmlPlist {
    fn str_entry(&mut self, key: &str, val: &str) {
        let _ = write!(
            self.0,
            "<key>{}</key><string>{}</string>",
            xml_escape(key),
            xml_escape(val)
        );
    }
    fn str_line(&mut self, key: &str, val: &str) {
        self.str_entry(key, val);
        self.nl();
    }
    fn bool_entry(&mut self, key: &str, val: bool) {
        let _ = write!(self.0, "<key>{}</key><{val}/>", xml_escape(key));
    }
    fn str_array(&mut self, key: &str, vals: &[impl AsRef<str>]) {
        if vals.is_empty() {
            return;
        }
        let _ = write!(self.0, "<key>{}</key><array>", xml_escape(key));
        self.strings(vals);
        self.0.push_str("</array>\n");
    }
    fn strings(&mut self, vals: &[impl AsRef<str>]) {
        for v in vals {
            let _ = write!(self.0, "<string>{}</string>", xml_escape(v.as_ref()));
        }
    }
    fn nl(&mut self) {
        self.0.push('\n');
    }
}

/// Write the exceptions of `appTransportSecurity`, if the app sets any.
pub fn write_transport_security(xml: &mut String, local: bool, arbitrary: bool, web: bool) {
    if !(local || arbitrary || web) {
        return;
    }
    xml.push_str("<key>NSAppTransportSecurity</key><dict>");
    // Apple ignores NSAllowsArbitraryLoads if either narrower key is present.
    if arbitrary {
        xml.push_str("<key>NSAllowsArbitraryLoads</key><true/>");
    } else {
        if local {
            xml.push_str("<key>NSAllowsLocalNetworking</key><true/>");
        }
        if web {
            xml.push_str("<key>NSAllowsArbitraryLoadsInWebContent</key><true/>");
        }
    }
    xml.push_str("</dict>");
}

/// Whether a UIKit host can open a second scene of `plan`: a route declares a `window=`
/// policy, an action calls `openWindow`, or a link asks for a new window. Gates
/// `UIApplicationSupportsMultipleScenes` (`LLP 1212.003` D2, `P9`).
pub fn supports_multiple_scenes(plan: &Plan) -> bool {
    // Without a router there is no other URL to root a second scene at. A product links no
    // window host then; a development host does, so the plist holds it to the same answer.
    plan.router.is_some()
        && (!plan.route_windows.is_empty()
            || exact_core_link::plan_uses_open_window(plan)
            || exact_core_plan::native_tables::plan_uses_scene_links(plan))
}

pub fn render_info_plist(opts: &PlistOptions) -> String {
    let mut extra = opts.info_keys.clone();
    let query_schemes = keys::merge_string_array_key(
        &mut extra,
        "LSApplicationQueriesSchemes",
        &opts.query_schemes,
    );
    let app_fonts = keys::merge_string_array_key(&mut extra, "UIAppFonts", &opts.app_fonts);
    let background_modes =
        keys::merge_string_array_key(&mut extra, "UIBackgroundModes", &opts.background_modes);
    let background_task_identifiers = keys::merge_string_array_key(
        &mut extra,
        "BGTaskSchedulerPermittedIdentifiers",
        &opts.background_task_identifiers,
    );

    let mut w = XmlPlist(String::new());
    if !extra.contains_key("CFBundleIdentifier") {
        w.str_line("CFBundleIdentifier", &opts.bundle_id);
    }
    if !extra.contains_key("CFBundleExecutable") {
        w.str_line("CFBundleExecutable", &opts.executable_name);
    }
    if !extra.contains_key("CFBundleName") {
        w.str_entry("CFBundleName", &opts.bundle_name);
    }
    if let Some(d) = &opts.display_name {
        if !extra.contains_key("CFBundleDisplayName") {
            w.str_entry("CFBundleDisplayName", d);
        }
    }
    if !extra.contains_key("CFBundlePackageType") {
        w.str_line("CFBundlePackageType", "APPL");
    }
    if !extra.contains_key("CFBundleVersion") {
        w.str_entry("CFBundleVersion", &opts.build_version);
    }
    if !extra.contains_key("CFBundleShortVersionString") {
        w.str_line("CFBundleShortVersionString", &opts.short_version);
    }
    if !opts.alternative_names.is_empty() && !extra.contains_key("INAlternativeAppNames") {
        w.0.push_str("<key>INAlternativeAppNames</key><array>");
        for entry in &opts.alternative_names {
            w.0.push_str("<dict>");
            w.str_entry("INAlternativeAppName", &entry.name);
            if let Some(hint) = &entry.pronunciation {
                w.str_entry("INAlternativeAppNamePronunciationHint", hint);
            }
            w.0.push_str("</dict>");
        }
        w.0.push_str("</array>\n");
    }
    if !extra.contains_key("MinimumOSVersion") {
        w.str_entry("MinimumOSVersion", &opts.minimum_os);
    }
    if !extra.contains_key("UIDeviceFamily") {
        w.0.push_str("<key>UIDeviceFamily</key><array>");
        for fam in &opts.device_family {
            let _ = write!(w.0, "<integer>{fam}</integer>");
        }
        w.0.push_str("</array>\n");
    }
    if !extra.contains_key("UILaunchScreen") {
        w.0.push_str("<key>UILaunchScreen</key>");
        if opts.launch_colour {
            w.0.push_str("<dict>");
            w.str_entry("UIColorName", crate::icons::LAUNCH_COLOUR);
            w.0.push_str("</dict>");
        } else {
            w.0.push_str("<dict/>");
        }
    }
    if opts.status_bar_hidden {
        if !extra.contains_key("UIStatusBarHidden") {
            w.bool_entry("UIStatusBarHidden", true);
        }
        if !extra.contains_key("UIViewControllerBasedStatusBarAppearance") {
            w.bool_entry("UIViewControllerBasedStatusBarAppearance", false);
        }
    }
    w.nl();
    w.str_array("ExactAuthenticationSchemes", &opts.authentication_schemes);
    if let Some([light, dark]) = opts.app_accent {
        let _ = writeln!(w.0, "<key>ExactAccentColor</key><array><integer>{light}</integer><integer>{dark}</integer></array>");
    }
    if opts.accent_follows_dial {
        w.bool_entry("ExactAccentFollowsDial", true);
    }
    if !opts.url_schemes.is_empty() && !extra.contains_key("CFBundleURLTypes") {
        w.0.push_str(
            "<key>CFBundleURLTypes</key><array><dict><key>CFBundleURLSchemes</key><array>",
        );
        w.strings(&opts.url_schemes);
        w.0.push_str("</array></dict></array>\n");
    }
    if !opts.protocol_routes.is_empty() {
        w.0.push_str("<key>ExactProtocolRoutes</key><dict>");
        for (scheme, template) in &opts.protocol_routes {
            w.str_entry(scheme, template);
        }
        w.0.push_str("</dict>\n");
    }
    if let Some(origin) = &opts.webpage_origin {
        w.str_entry("ExactWebpageOrigin", origin);
    }
    if let Some(start) = &opts.start_location {
        w.str_entry("ExactStartLocation", start);
    }
    let multiple_scenes = opts.multiple_scenes;
    let scene_delegate = format!("{}.SceneDelegate", opts.module_name);
    if !extra.contains_key("UIApplicationSceneManifest") {
        let _ = write!(
            w.0,
            "<key>UIApplicationSceneManifest</key><dict><key>UIApplicationSupportsMultipleScenes</key><{multiple_scenes}/>\n\
             <key>UISceneConfigurations</key><dict><key>UIWindowSceneSessionRoleApplication</key><array><dict>\n\
             <key>UISceneConfigurationName</key><string>Exact</string><key>UISceneClassName</key><string>UIWindowScene</string>\n\
             <key>UISceneDelegateClassName</key><string>{}</string></dict></array></dict></dict>\n",
            xml_escape(&scene_delegate)
        );
    }
    if let Some(sdk) = &opts.sdk {
        if !extra.contains_key("LSRequiresIPhoneOS") {
            w.bool_entry("LSRequiresIPhoneOS", true);
            w.nl();
        }
        if !extra.contains_key("CFBundleSupportedPlatforms") {
            match sdk.platform_name.as_str() {
                "iphoneos" => w.str_array("CFBundleSupportedPlatforms", &["iPhoneOS"]),
                "iphonesimulator" => {
                    w.str_array("CFBundleSupportedPlatforms", &["iPhoneSimulator"])
                }
                _ => {}
            }
        }
        for (k, v) in [
            ("DTSDKName", &sdk.name),
            ("DTSDKBuild", &sdk.build),
            ("DTPlatformName", &sdk.platform_name),
            ("DTPlatformVersion", &sdk.platform_version),
            ("DTXcode", &sdk.xcode),
            ("DTXcodeBuild", &sdk.xcode_build),
        ] {
            if !extra.contains_key(k) {
                w.str_entry(k, v);
            }
        }
        w.nl();
    }
    if !extra.contains_key("UISupportedInterfaceOrientations") {
        w.str_array("UISupportedInterfaceOrientations", &opts.orientations);
    }
    if opts.device_family.contains(&2)
        && (1..ALL_ORIENTATIONS.len()).contains(&opts.orientations.len())
        && !extra.contains_key("UISupportedInterfaceOrientations~ipad")
    {
        w.str_array("UISupportedInterfaceOrientations~ipad", &ALL_ORIENTATIONS);
    }
    if let Some(style) = &opts.user_interface_style {
        if !extra.contains_key("UIUserInterfaceStyle") {
            w.str_line("UIUserInterfaceStyle", style);
        }
    }
    if let Some(category) = &opts.category {
        if !extra.contains_key("LSApplicationCategoryType") {
            w.str_line("LSApplicationCategoryType", category);
        }
    }
    w.str_array("LSApplicationQueriesSchemes", &query_schemes);
    w.str_array("UIAppFonts", &app_fonts);
    if opts.live_activities && !extra.contains_key("NSSupportsLiveActivities") {
        w.bool_entry("NSSupportsLiveActivities", true);
    }
    for flag in &opts.flags {
        if !extra.contains_key(*flag) {
            w.bool_entry(flag, true);
        }
    }
    w.str_array("UIBackgroundModes", &background_modes);
    w.str_array(
        "BGTaskSchedulerPermittedIdentifiers",
        &background_task_identifiers,
    );
    w.str_array("ExactAlternateIcons", &opts.alternate_icons);
    if !extra.contains_key("CFBundleIcons") {
        if let Some(name) = &opts.asset_icon {
            let mut icons = XmlPlist("<dict><key>CFBundlePrimaryIcon</key><dict>".into());
            icons.str_entry("CFBundleIconName", name);
            icons.0.push_str("</dict>");
            if !opts.alternate_icons.is_empty() {
                icons.0.push_str("<key>CFBundleAlternateIcons</key><dict>");
                for alternate in &opts.alternate_icons {
                    let _ = write!(icons.0, "<key>{}</key><dict>", xml_escape(alternate));
                    icons.str_entry("CFBundleIconName", alternate);
                    icons.0.push_str("</dict>");
                }
                icons.0.push_str("</dict>");
            }
            let _ = writeln!(w.0, "<key>CFBundleIcons</key>{}</dict>", icons.0);
            if !opts.alternate_icons.is_empty()
                && opts.device_family.contains(&2)
                && !extra.contains_key("CFBundleIcons~ipad")
            {
                let _ = writeln!(w.0, "<key>CFBundleIcons~ipad</key>{}</dict>", icons.0);
            }
        } else if !opts.icon_files.is_empty() {
            w.0.push_str("<key>CFBundleIcons</key><dict><key>CFBundlePrimaryIcon</key><dict><key>CFBundleIconFiles</key><array>");
            w.strings(&opts.icon_files);
            w.0.push_str("</array></dict></dict>\n");
        }
    }
    if !extra.contains_key("NSAppTransportSecurity") {
        write_transport_security(
            &mut w.0,
            opts.allows_local_networking,
            opts.allows_arbitrary_loads,
            opts.allows_arbitrary_loads_in_web_content,
        );
    }
    let local_network = "NSLocalNetworkUsageDescription";
    // A module's own purpose replaces the one for the app's requests; `code.swift.infoPlist` wins last.
    if let Some(desc) = (opts.local_network_usage.as_ref()).filter(|_| {
        !opts.usage_descriptions.contains_key(local_network) && !extra.contains_key(local_network)
    }) {
        w.str_entry(local_network, desc);
    }
    for (k, v) in &opts.usage_descriptions {
        if !extra.contains_key(k) {
            w.str_entry(k, v);
        }
    }
    if opts.high_refresh && !extra.contains_key("CADisableMinimumFrameDurationOnPhone") {
        w.bool_entry("CADisableMinimumFrameDurationOnPhone", true);
    }
    if opts.game_mode && !extra.contains_key("LSSupportsGameMode") {
        w.bool_entry("LSSupportsGameMode", true);
    }
    let mut lang_keys = language_keys(&opts.languages);
    lang_keys.retain(|k, _| !extra.contains_key(k));
    write_info_keys(&mut w.0, &lang_keys);
    write_info_keys(&mut w.0, &extra);
    format!("{PLIST_HEADER}<dict>\n{}</dict></plist>\n", w.0)
}

pub const APPLE_SIGN_IN: &str = "signin.apple";

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct Entitlements {
    pub application_identifier: String,
    #[serde(rename = "com.apple.developer.team-identifier")]
    team: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    get_task_allow: bool,
    #[serde(rename = "com.apple.developer.associated-domains")]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub associated_domains: Vec<String>,
    #[serde(rename = "com.apple.developer.applesignin")]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    apple_sign_in: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aps_environment: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keychain_access_groups: Vec<String>,
    #[serde(
        rename = "com.apple.security.application-groups",
        default,
        skip_serializing_if = "Vec::is_empty"
    )]
    pub application_groups: Vec<String>,
    /// Lets a person choose the app as their mail app. Only the app itself may carry it.
    #[serde(
        rename = "com.apple.developer.mail-client",
        default,
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub mail_client: bool,
    /// What the app's device grants sign.
    #[serde(flatten)]
    pub devices: BTreeMap<String, Value>,
}

const APP_PREFIX: &str = "$(AppIdentifierPrefix)";

fn keychain_groups(
    manifest: &contract::Manifest,
    identifier: &str,
    needs_private: bool,
) -> Vec<String> {
    let declared = &manifest.json["host"]["ios"]["keychainGroups"];
    if !needs_private && entries(declared).is_empty() {
        return Vec::new();
    }
    let prefix = if identifier.starts_with(APP_PREFIX) {
        APP_PREFIX
    } else {
        ""
    };
    let shared = strings(declared).map(|name| format!("{prefix}{name}"));
    std::iter::once(identifier.to_owned())
        .chain(shared.filter(|group| group != identifier))
        .collect()
}

impl Entitlements {
    pub fn bundle_id(&self) -> &str {
        self.application_identifier.trim_start_matches(APP_PREFIX)
    }

    pub fn new(
        manifest: &contract::Manifest,
        identifier: &str,
        sdk: SdkTarget,
        development: bool,
        local_modules: bool,
        account_origin: bool,
    ) -> Self {
        let device = sdk == SdkTarget::Device;
        let prefix = if device { APP_PREFIX } else { "" };
        let application_identifier = format!("{prefix}{identifier}");
        let ios = &manifest.json["host"]["ios"];
        let mut ents = Self {
            keychain_access_groups: keychain_groups(
                manifest,
                &application_identifier,
                local_modules || account_origin,
            ),
            application_groups: app_groups(manifest, identifier),
            application_identifier,
            team: "$(TeamIdentifier)".into(),
            get_task_allow: device && development,
            apple_sign_in: Vec::new(),
            mail_client: ios["mailClient"] == true,
            devices: [
                (
                    "extendedVirtualAddressing",
                    "com.apple.developer.kernel.extended-virtual-addressing",
                ),
                (
                    "increasedMemoryLimit",
                    "com.apple.developer.kernel.increased-memory-limit",
                ),
            ]
            .into_iter()
            .filter(|(field, _)| device && ios[*field] == true)
            .map(|(_, key)| (key.to_owned(), Value::Bool(true)))
            .collect(),
            aps_environment: None,
            associated_domains: strings(&ios["associatedDomains"])
                .map(str::to_owned)
                .collect(),
        };
        if let Ok(extra) = swift_code_dict(&manifest.json, "ios", "entitlements") {
            ents.merge_extra(extra);
        }
        ents
    }

    /// The share extension uses the app group for text delivery.
    pub fn share_extension(&self, manifest: &contract::Manifest) -> Self {
        let widgets = self.widgets_group(manifest);
        let id = self.bundle_id();
        let share = share_group(id);
        let bundle = format!("{id}.share");
        let declared = declared_app_groups(manifest, Some(&bundle), true)
            .filter(|group| *group != share && Some(*group) != widgets.as_deref());
        let own = self
            .application_groups
            .contains(&share)
            .then_some(share.clone());
        let groups = own.into_iter().chain(declared.map(str::to_owned));
        self.extension(manifest, "share", groups.collect())
    }

    fn widgets_group(&self, manifest: &contract::Manifest) -> Option<String> {
        let identifier = self.application_identifier.trim_start_matches(APP_PREFIX);
        widgets_group(manifest, identifier)
    }

    pub fn widget_extension(&self, manifest: &contract::Manifest) -> Self {
        let own = self.widgets_group(manifest);
        let shared = |group: &&str| own.as_deref() == Some(*group);
        let id = self.bundle_id();
        let bundle = format!("{id}.widgets");
        let declared =
            declared_app_groups(manifest, Some(&bundle), true).filter(|group| !shared(group));
        let groups = own.iter().cloned().chain(declared.map(str::to_owned));
        self.extension(manifest, "widgets", groups.collect())
    }

    pub fn compiled_extension(
        &self,
        manifest: &contract::Manifest,
        id: &str,
        sdk: SdkTarget,
    ) -> Self {
        let mut extension = Self::new(
            &Default::default(),
            id,
            sdk,
            self.get_task_allow,
            false,
            false,
        );
        extension.application_groups = declared_app_groups(manifest, Some(id), false)
            .map(str::to_owned)
            .collect();
        extension
    }

    pub fn alarm_extension(&self, manifest: &contract::Manifest) -> Self {
        Self {
            keychain_access_groups: Vec::new(),
            ..self.extension(manifest, "widgets", Vec::new())
        }
    }

    /// The watch app keeps its state in its own container.
    pub fn watch_app(&self, manifest: &contract::Manifest) -> Self {
        let mut watch = Self {
            keychain_access_groups: Vec::new(),
            ..self.extension(manifest, manifest.watch_bundle_id_suffix(), Vec::new())
        };
        if let Ok(extra) = swift_code_dict(&manifest.json, "watchos", "entitlements") {
            watch.merge_extra(extra);
        }
        watch
    }

    /// The widgets in the watch app, which saves no values for them.
    pub fn watch_widget_extension(&self, manifest: &contract::Manifest) -> Self {
        let watch = self.watch_app(manifest);
        let bundle = format!("{}.widgets", watch.bundle_id());
        let groups = declared_app_groups(manifest, Some(&bundle), false).map(str::to_owned);
        Self {
            keychain_access_groups: Vec::new(),
            ..watch.extension(manifest, "widgets", groups.collect())
        }
    }

    fn extension(
        &self,
        manifest: &contract::Manifest,
        suffix: &str,
        application_groups: Vec<String>,
    ) -> Self {
        let application_identifier = format!("{}.{suffix}", self.application_identifier);
        Self {
            // The app's own ID can also be an explicitly declared group.
            keychain_access_groups: keychain_groups(manifest, &application_identifier, false),
            application_identifier,
            team: self.team.clone(),
            get_task_allow: self.get_task_allow,
            application_groups,
            associated_domains: Vec::new(),
            apple_sign_in: Vec::new(),
            mail_client: false,
            devices: BTreeMap::new(),
            aps_environment: None,
        }
    }

    /// Lets an extension read what the app keeps. Its own group stays first, as its default.
    pub fn read_keychain_of(&mut self, app: &Self) {
        for id in [&self.application_identifier, &app.application_identifier] {
            if !self.keychain_access_groups.contains(id) {
                self.keychain_access_groups.push(id.clone());
            }
        }
    }

    pub fn enable_push(&mut self, development: bool) {
        let environment = if development {
            "development"
        } else {
            "production"
        };
        self.aps_environment = Some(environment.into());
    }

    /// The system asks this domain whether the app may use its passkeys.
    pub fn enable_passkeys(&mut self, domain: &str) {
        let entry = format!("webcredentials:{domain}");
        if !self.associated_domains.contains(&entry) {
            self.associated_domains.push(entry);
        }
    }

    /// Request what a device grant signs. `development` is the kind of signature.
    /// Two iCloud grants share a list, which then holds the values of both.
    pub fn enable_device(&mut self, name: &str, container: Option<&str>, development: bool) {
        let id = &self.application_identifier;
        let id = id.strip_prefix(APP_PREFIX).unwrap_or(id);
        Self::add_grant(&mut self.devices, name, id, container, development);
    }

    pub fn add_grant(
        devices: &mut BTreeMap<String, Value>,
        name: &str,
        id: &str,
        container: Option<&str>,
        development: bool,
    ) {
        for (key, value) in ios_entitlements(name, id, container, development) {
            let signed = devices.entry(key).or_insert_with(|| value.clone());
            if let (Value::Array(all), Value::Array(more)) = (signed, value) {
                all.extend(more);
                all.sort_by(|a, b| a.as_str().cmp(&b.as_str()));
                all.dedup();
            }
        }
    }

    pub fn enable_apple_sign_in(&mut self) {
        self.apple_sign_in = vec!["Default".into()];
    }

    // The device profile supplies the two identity entitlements. Simulator
    // Keychain clients need their unprefixed identifier in the linker sections.
    pub fn plist(&self, simulator_link: bool) -> String {
        let mut w = XmlPlist(String::new());
        if simulator_link && !self.keychain_access_groups.is_empty() {
            w.str_entry("application-identifier", &self.application_identifier);
        } else if self.get_task_allow {
            w.0.push_str("  <key>get-task-allow</key>\n  <true/>\n");
        }
        w.str_array(
            "com.apple.developer.associated-domains",
            &self.associated_domains,
        );
        if let Some(environment) = &self.aps_environment {
            w.str_entry("aps-environment", environment);
        }
        w.str_array("com.apple.developer.applesignin", &self.apple_sign_in);
        w.str_array("keychain-access-groups", &self.keychain_access_groups);
        w.str_array(
            "com.apple.security.application-groups",
            &self.application_groups,
        );
        if self.mail_client {
            w.bool_entry("com.apple.developer.mail-client", true);
        }
        write_info_keys(&mut w.0, &self.devices);
        format!("{PLIST_HEADER}\n<dict>\n{}</dict>\n</plist>\n", w.0)
    }
}

/// Discover bundled `.ttf`/`.otf` fonts under `<app_dir>/assets/fonts/` and declared
/// `plan.faces`, returning deterministic sorted relative bundle paths (`assets/...`) for `UIAppFonts`.
pub fn collect_bundled_fonts(app_dir: &std::path::Path, plan: &Plan) -> Vec<String> {
    use crate::fs_confined::join_confined;
    let mut found = BTreeSet::new();
    let mut add = |source: &str| {
        let lower = source.to_ascii_lowercase();
        if (lower.ends_with(".ttf") || lower.ends_with(".otf"))
            && exact_plan::is_portable_asset_path(source)
            && join_confined(app_dir, source)
                .is_ok_and(|path| path.symlink_metadata().is_ok_and(|m| m.is_file()))
        {
            found.insert(source.to_owned());
        }
    };
    for face in &plan.faces {
        add(plan.str(face.source).trim());
    }
    let mut pending = vec![std::path::PathBuf::from("assets/fonts")];
    while let Some(relative) = pending.pop() {
        let Ok(dir) = join_confined(app_dir, &relative) else {
            continue;
        };
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let name = entry.file_name();
            let path = relative.join(&name);
            if kind.is_dir() {
                pending.push(path);
            } else if kind.is_file() && !name.as_encoded_bytes().starts_with(b".") {
                if let Some(source) = path.to_str() {
                    add(&source.replace('\\', "/"));
                }
            }
        }
    }
    found.into_iter().collect()
}

/// Serialize custom font stacks (`index >= 8`) and declared family face records from `plan`
/// into the shared `font-stacks.json` document (`exact_core_link::serialize_custom_font_stacks`, `P11`).
pub use exact_core_link::serialize_custom_font_stacks;

pub fn derive_plan_grants(plan: &Plan) -> BTreeSet<String> {
    let mut grants = BTreeSet::new();
    for fetch in &plan.fetches {
        let origin = plan.str(fetch.origin);
        if !origin.is_empty() {
            grants.insert(format!("net.fetch {origin}"));
        }
    }
    if plan.slots.iter().any(|s| s.persist) || plan.chooses_locale() {
        grants.insert("storage.persist".into());
    }
    if exact_core_plan::clipboard_writer_required(plan) {
        grants.insert("clipboard.write".into());
    }
    for module in &plan.modules {
        let pkg = plan.str(module.package);
        if !pkg.is_empty() {
            grants.insert(format!("module.{pkg}"));
        }
    }
    grants
}

pub fn render_privacy_manifest(
    grants: &[&str],
    host_required_apis: &[RequiredPrivacyApi],
) -> String {
    render_host_privacy_manifest(grants, host_required_apis, false)
}

pub(crate) fn render_host_privacy_manifest(
    grants: &[&str],
    host_required_apis: &[RequiredPrivacyApi],
    images: bool,
) -> String {
    let mut merged: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    if images {
        merged
            .entry("NSPrivacyAccessedAPICategorySystemBootTime".into())
            .or_default()
            .insert("35F9.1".into());
    }
    if images
        || grants
            .iter()
            .any(|g| g.starts_with("storage.") || g.starts_with("fs."))
    {
        merged
            .entry("NSPrivacyAccessedAPICategoryFileTimestamp".into())
            .or_default()
            .insert("C617.1".into());
    }
    if grants.iter().any(|g| {
        g.starts_with("secret.")
            || g.starts_with("auth.")
            || *g == exact_module_schema::local::ALARMS
    }) {
        merged
            .entry("NSPrivacyAccessedAPICategoryUserDefaults".into())
            .or_default()
            .insert("CA92.1".into());
    }
    for api in host_required_apis {
        merged
            .entry(api.category.clone())
            .or_default()
            .extend(api.reasons.iter().cloned());
    }
    if merged.is_empty() {
        return exact_toolchain_api::generate_privacy_manifest(&[]);
    }
    let mut entries = String::new();
    for (cat, reasons) in merged {
        let _ = writeln!(
            entries,
            "    <dict>\n      <key>NSPrivacyAccessedAPIType</key>\n      <string>{}</string>\n      <key>NSPrivacyAccessedAPITypeReasons</key>\n      <array>",
            xml_escape(&cat)
        );
        for r in reasons {
            let _ = writeln!(entries, "        <string>{}</string>", xml_escape(&r));
        }
        entries.push_str("      </array>\n    </dict>\n");
    }
    format!(
        "{PLIST_HEADER}\n<dict>\n  <key>NSPrivacyTracking</key>\n  <false/>\n  \
         <key>NSPrivacyTrackingDomains</key>\n  <array/>\n  \
         <key>NSPrivacyCollectedDataTypes</key>\n  <array/>\n  \
         <key>NSPrivacyAccessedAPITypes</key>\n  <array>\n{entries}  </array>\n</dict>\n</plist>\n"
    )
}

#[derive(Clone, Copy, Default)]
pub struct BundleOverrides<'a> {
    pub bundle_id: Option<&'a str>,
    pub version: Option<&'a str>,
    pub build_number: Option<&'a str>,
}

impl BundleOverrides<'_> {
    pub fn versions(self, manifest: &contract::Manifest) -> Result<(String, String), StampError> {
        let version = self.version.or(manifest.version()).unwrap_or("1.0.0");
        let build = self
            .build_number
            .or(manifest.build_number("ios"))
            .unwrap_or("1");
        validate_apple_version("CFBundleShortVersionString", version)?;
        validate_apple_version("CFBundleVersion", build)?;
        Ok((version.into(), build.into()))
    }
}

pub(crate) fn options_from_manifest(
    manifest: &contract::Manifest,
    overrides: BundleOverrides<'_>,
    executable_name: &str,
    sdk: Option<SdkMetadata>,
) -> Result<PlistOptions, StampError> {
    let bundle_id = overrides
        .bundle_id
        .or_else(|| bundle_id_override(manifest))
        .unwrap_or(&manifest.id);
    validate_bundle_id(bundle_id)?;
    let (short_version, build_version) = overrides.versions(manifest)?;

    let (display_key, display_raw) = manifest_display_entry(manifest);
    validate_plist_xml_string(display_key, display_raw).map_err(invalid_manifest)?;
    validate_plist_xml_string(manifest_name_key(manifest), &manifest.name)
        .map_err(invalid_manifest)?;
    validate_plist_xml_string("CFBundleExecutable", executable_name).map_err(invalid_manifest)?;
    let host_minimum = sdk.as_ref().map(|s| s.minimum_os_version.as_str());

    PlistOptions {
        display_name: Some(display_raw.to_owned()),
        executable_name: executable_name.into(),
        short_version,
        build_version,
        minimum_os: minimum_os(manifest, host_minimum)?,
        sdk,
        ..PlistOptions::minimal(bundle_id, &manifest.name)
    }
    .with_manifest(manifest)
}

fn parse_ver(s: &str) -> [u32; 3] {
    let mut out = [0; 3];
    for (i, part) in s.split('.').take(3).enumerate() {
        out[i] = part.parse().unwrap_or(0);
    }
    out
}

/// The first category that has an Apple application type.
pub fn application_category(manifest: &contract::Manifest) -> Option<String> {
    strings(&manifest.json["categories"]).find_map(apple_category)
}

fn apple_category(raw: &str) -> Option<String> {
    const DIRECT: &[&str] = &[
        "business",
        "developer-tools",
        "education",
        "entertainment",
        "finance",
        "games",
        "graphics-design",
        "lifestyle",
        "medical",
        "music",
        "news",
        "productivity",
        "reference",
        "sports",
        "travel",
        "utilities",
        "video",
        "weather",
        "action-games",
        "adventure-games",
        "arcade-games",
        "board-games",
        "card-games",
        "casino-games",
        "dice-games",
        "educational-games",
        "family-games",
        "kids-games",
        "music-games",
        "puzzle-games",
        "racing-games",
        "role-playing-games",
        "simulation-games",
        "sports-games",
        "strategy-games",
        "trivia-games",
        "word-games",
    ];
    let suffix = match raw {
        "fitness" | "health" => "healthcare-fitness",
        "photo" => "photography",
        "social" => "social-networking",
        other if DIRECT.contains(&other) => other,
        _ => return None,
    };
    Some(format!("public.app-category.{suffix}"))
}

mod background;
pub use background::{
    background_tasks_from_manifest, ios_background_slots, physical_slot_suffix, BackgroundTaskSpec,
    IosBackgroundSlot,
};

#[cfg(test)]
#[path = "plist_product_tests.rs"]
mod product_name_tests;
