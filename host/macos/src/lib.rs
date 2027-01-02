//! Native macOS AppKit host and `.app` bundle builder (`LLP 1252`).
//!
//! Host-neutral configuration, plist emission, and Core-product recipe selection run on any
//! platform; `swiftc` linking and `.app` assembly require macOS with the Xcode macOS SDK.

pub mod admit;
#[cfg(test)]
mod admit_tests;
pub mod build;
mod bundle_plan;
pub mod calls;
mod document;
mod launch;
pub mod links;
mod links_desktop;
mod links_materials;
mod links_menus;
mod links_optional;
mod links_router;
mod links_toolbar;
mod links_uniform;
mod links_window;
mod menu_titles;
mod native_views;
pub mod package;
pub mod plist;
mod reader;
mod resources;
pub mod select;
mod workspace;
pub use build::build_app;
pub use document::DocumentConfig;
pub use workspace::WorkspaceConfig;

pub use admit::{admit_plan, refusal_guidance, MacosAdmissionRefusal};

use exact_apple_stamp::plist::{check_mac_containers, info_keys, swift_code_dict, Target};
use exact_apple_tool::reject_if;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Default macOS deployment target when `app.json` omits `host.macos.minimumOS`.
pub const DEFAULT_MIN_OS: &str = "14.0";
const MINIMUM_OS_HELP: &str =
    "The Mac host requires macOS 14.0 or later. Set host.macos.minimumOS to a version string such as \"14.0\" or omit the key.";

/// Default window geometry when `app.json` omits `host.macos.window`.
pub const DEFAULT_WINDOW: WindowConfig = WindowConfig {
    width: 900.0,
    height: 640.0,
    min_width: 320.0,
    min_height: 240.0,
    ideal_width: None,
    ideal_height: None,
    keep_running: false,
    compact_toolbar: false,
    auto_hide_toolbar: false,
    hidden_title: false,
    traffic_lights: true,
    background: None,
};

/// Window options parsed from `app.json` (`host.macos.window`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowConfig {
    pub width: f64,
    pub height: f64,
    pub min_width: f64,
    pub min_height: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ideal_width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ideal_height: Option<f64>,
    #[serde(default)]
    pub keep_running: bool,
    #[serde(default)]
    pub compact_toolbar: bool,
    #[serde(default)]
    pub auto_hide_toolbar: bool,
    #[serde(default)]
    pub hidden_title: bool,
    #[serde(default = "enabled")]
    pub traffic_lights: bool,
    /// Opaque sRGB colors for light and dark appearances, in that order.
    #[serde(default)]
    pub background: Option<[u32; 2]>,
}

fn window_background(value: &serde_json::Value) -> Result<[u32; 2], String> {
    let pair = value
        .as_object()
        .ok_or("host.macos.window.background must be an object with light and dark colors")?;
    for key in pair.keys() {
        reject_if!(!matches!(key.as_str(), "light" | "dark") =>
            "unknown host.macos.window.background.{key}, use only light and dark");
    }
    let color = |key: &str| {
        value[key]
            .as_str()
            .and_then(|s| s.strip_prefix('#'))
            .filter(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .and_then(|s| u32::from_str_radix(s, 16).ok())
            .ok_or_else(|| format!("host.macos.window.background.{key} must be #rrggbb"))
    };
    Ok([color("light")?, color("dark")?])
}

impl WindowConfig {
    // Validation pairs the dimensions before the build writes them to the bundle.
    fn named_zoom(&self, name: &str, plan: Option<&exact_plan::Plan>) -> bool {
        self.ideal_width.is_some()
            && plan
                .is_none_or(|plan| exact_core_plan::native_tables::plan_links_to_window(plan, name))
    }

    fn dimensions(&self) -> impl Iterator<Item = (&'static str, f64)> {
        [
            ("width", Some(self.width)),
            ("height", Some(self.height)),
            ("minWidth", Some(self.min_width)),
            ("minHeight", Some(self.min_height)),
            ("idealWidth", self.ideal_width),
            ("idealHeight", self.ideal_height),
        ]
        .into_iter()
        .filter_map(|(name, value)| value.map(|v| (name, v)))
    }

    fn read_dimensions(&mut self, entry: &serde_json::Value, path: &str) -> Result<(), String> {
        for (key, value) in entry
            .as_object()
            .ok_or_else(|| format!("{path} must be an object of window dimensions"))?
        {
            let number = || {
                value
                    .as_f64()
                    .ok_or_else(|| format!("{path}.{key} must be a positive number"))
            };
            match key.as_str() {
                "width" => self.width = number()?,
                "height" => self.height = number()?,
                "minWidth" => self.min_width = number()?,
                "minHeight" => self.min_height = number()?,
                "idealWidth" => self.ideal_width = Some(number()?),
                "idealHeight" => self.ideal_height = Some(number()?),
                _ if path == "host.macos.window" => continue,
                _ => return Err(format!(
                    "unknown {path}.{key}, use width, height, minWidth, minHeight, idealWidth or idealHeight"
                )),
            }
        }
        Ok(())
    }

    /// Check the dimensions and minimum bounds (`P13`).
    pub fn validate(&self) -> Result<(), String> {
        self.validate_at("host.macos.window")
    }

    fn validate_at(&self, path: &str) -> Result<(), String> {
        for (name, value) in self.dimensions() {
            reject_if!(!value.is_finite() || value <= 0.0 =>
                "{path}.{name} must be finite and positive, got {value}; fix app.json");
        }
        reject_if!(self.min_width > self.width || self.min_height > self.height =>
            "{path} minWidth/minHeight ({}x{}) cannot exceed width/height ({}x{}); fix app.json",
            self.min_width, self.min_height, self.width, self.height);
        reject_if!(self.ideal_width.is_some() != self.ideal_height.is_some() =>
            "Set both {path}.idealWidth and {path}.idealHeight for Zoom or omit both.");
        reject_if!(self.ideal_width.is_some_and(|width| width < self.min_width) =>
            "Set {path}.idealWidth to at least minWidth ({}).", self.min_width);
        reject_if!(self.ideal_height.is_some_and(|height| height < self.min_height) =>
            "Set {path}.idealHeight to at least minHeight ({}).", self.min_height);
        Ok(())
    }
}

/// The exceptions in `host.macos.appTransportSecurity`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct TransportSecurity {
    pub allows_local_networking: bool,
    pub allows_arbitrary_loads: bool,
    pub allows_arbitrary_loads_in_web_content: bool,
}

/// Resolved macOS app metadata read from `app.json` (or synthesized cleanly when `app.json`
/// or its `host.macos` section is absent).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MacosAppConfig {
    pub name: String,
    pub bundle_id: String,
    pub version: String,
    pub build_number: String,
    pub minimum_os: String,
    /// The manifest's language, used as the development region when the bundle lists no languages.
    pub lang: String,
    pub start_url: String,
    pub window: WindowConfig,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub named_windows: std::collections::BTreeMap<String, WindowConfig>,
    #[serde(default)]
    pub accessory: bool,
    #[serde(default)]
    pub automatic_activation: bool,
    #[serde(default)]
    pub store: bool,
    /// Bundle the stdio helper for a store that serves local MCP sessions.
    #[serde(default)]
    pub mcp_relay: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rust_package: Option<String>,
    /// `app.rs` lies beside `app.contract`.
    #[serde(default)]
    pub app_code: bool,
    /// Allow the engine worker when the release plan supports it.
    #[serde(default = "enabled")]
    pub worker_engine: bool,
    #[serde(skip)]
    pub(crate) picture_cache: Option<exact_apple_tool::build::images::PictureCache>,
    /// Include buttons and form controls in the Tab order and let Tab leave text areas.
    #[serde(default)]
    pub keyboard_navigation: bool,
    /// Draw the page with the uniform renderer (LLP 1172.023.007).
    #[serde(default)]
    pub uniform: bool,
    /// Prepare one unused local document view after first presentation.
    #[serde(default)]
    pub prewarm_reader: bool,
    /// In a mixed app only these calls run in the native store.
    #[serde(default)]
    pub store_sources: Vec<String>,
    /// Link every expression for signed updates. The build sets it, not `app.json` alone.
    #[serde(skip)]
    pub any_expression: bool,
    /// The world of a `canvas` that names none.
    #[serde(skip)]
    pub default_world: Option<String>,
    #[serde(default)]
    pub transport_security: TransportSecurity,
    /// Literal keys from `host.macos.infoPlist` and `code.swift.infoPlist`.
    #[serde(default)]
    pub info_keys: BTreeMap<String, serde_json::Value>,
    /// Entitlements declared under `code.swift.entitlements` / `code.swift.macos.entitlements`.
    #[serde(default)]
    pub swift_entitlements: BTreeMap<String, serde_json::Value>,
    /// Ordered app-owned modules to start before opening a session.
    #[serde(default)]
    pub launch: Vec<String>,
    pub tooltip_delays: [Option<u16>; 2],
    #[serde(default)]
    pub workspace: Option<WorkspaceConfig>,
    #[serde(default)]
    pub documents: Vec<DocumentConfig>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) viewers: BTreeMap<String, document::Viewer>,
    /// Suppress heuristic OTP AutoFill popup stalls on macOS fields unless an app opts out.
    pub explicit_otp_autofill: bool,
    /// Custom URL schemes declared via `protocol_handlers` in `app.json` (`CFBundleURLTypes`).
    #[serde(default)]
    pub url_schemes: Vec<String>,
    /// Primary macOS App Group identifier from `host.macos.appGroups[0]`, if declared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_group: Option<String>,
    /// Usage descriptions from `apple.permissions` (for compiled app code calling native APIs).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub apple_permissions: BTreeMap<String, String>,
}

// A client_mode list uses the first recognized preference.
fn launches_documents(manifest: &serde_json::Value) -> bool {
    let mode = &manifest["launch_handler"]["client_mode"];
    let list = mode.as_array().map(Vec::as_slice);
    for value in list.unwrap_or_else(|| std::slice::from_ref(mode)) {
        match value.as_str() {
            Some("navigate-new") => return true,
            Some("auto" | "navigate-existing" | "focus-existing") => return false,
            _ => {}
        }
    }
    false
}

fn enabled() -> bool {
    true
}

impl MacosAppConfig {
    fn has_ideal_size(&self, plan: Option<&exact_plan::Plan>) -> bool {
        self.window.ideal_width.is_some()
            || self
                .named_windows
                .iter()
                .any(|(name, w)| w.named_zoom(name, plan))
    }

    fn uses_uniform(value: &serde_json::Value) -> bool {
        value["renderer"] == "uniform"
    }

    /// Load and validate macOS app configuration from `app_dir/app.json`, falling back to
    /// deterministic defaults derived from the directory name when `app.json` is absent.
    pub fn load(app_dir: &Path) -> Result<Self, String> {
        Self::load_mapped(app_dir, None).map_err(|r| r.message)
    }

    fn load_mapped(
        app_dir: &Path,
        map: Option<&contract::SourceMap>,
    ) -> Result<Self, MacosAdmissionRefusal> {
        let mut config = Self::load_manifest(app_dir, map)?;
        config.app_code = exact_apple_tool::build::app_code::file(
            app_dir,
            exact_apple_tool::build::app_code::Host::Macos,
        )
        .is_some();
        Ok(config)
    }

    fn load_manifest(
        app_dir: &Path,
        map: Option<&contract::SourceMap>,
    ) -> Result<Self, MacosAdmissionRefusal> {
        let fallback_slug = app_dir
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("exact-app");
        if let Some((manifest, _)) = map.and_then(|m| m.admitted_manifest()) {
            return Self::from_value(&manifest.json, fallback_slug);
        }
        let manifest_path = app_dir.join("app.json");
        if !manifest_path.is_file() {
            return Self::parse_manifest("{}", fallback_slug);
        }
        let text = std::fs::read_to_string(&manifest_path).map_err(|e| {
            admit::keyed(
                "host.macos.manifest",
                format!("read {}: {e}", manifest_path.display()),
            )
        })?;
        Self::parse_manifest(&text, fallback_slug)
    }

    /// Parse `app.json` contents with deterministic defaults for omitted fields.
    pub fn parse_json(text: &str, fallback_slug: &str) -> Result<Self, String> {
        Self::parse_manifest(text, fallback_slug).map_err(|r| r.message)
    }

    fn parse_manifest(text: &str, fallback_slug: &str) -> Result<Self, MacosAdmissionRefusal> {
        let mut value = serde_json::from_str(text)
            .map_err(|e| admit::keyed("host.macos.manifest", format!("parse app.json: {e}")))?;
        contract::apply_variant(&mut value).map_err(|e| admit::keyed("host.macos.manifest", e))?;
        Self::from_value(&value, fallback_slug)
    }

    fn from_value(
        value: &serde_json::Value,
        fallback_slug: &str,
    ) -> Result<Self, MacosAdmissionRefusal> {
        let mut config = Self::settings(value, fallback_slug)
            .map_err(|e| admit::keyed("host.macos.manifest", e))?;
        config
            .read_viewers(value)
            .map_err(|e| admit::keyed("file_handlers", e))?;
        Ok(config)
    }

    fn settings(value: &serde_json::Value, fallback_slug: &str) -> Result<Self, String> {
        let mut config = Self::defaults_for(fallback_slug);
        config.rust_package = value["rust"]["module"]["package"]
            .as_str()
            .map(str::to_owned);
        let tips = contract::TooltipSettings::from_manifest(value)
            .map_err(|why| format!("Check web_tooltips in app.json. {why}"))?;
        config.tooltip_delays = [tips.hover_delay_ms, tips.focus_delay_ms];
        config.uniform = Self::uses_uniform(value);
        config.picture_cache = exact_apple_tool::build::images::PictureCache::read(value, "macos")?;
        // The build refuses an invalid `worlds`.
        let worlds = exact_apple_tool::build::worlds(value).unwrap_or_default();
        config.default_world = exact_apple_tool::build::default_world(&worlds).map(str::to_owned);
        let app = &value["app"];
        let macos = &value["host"]["macos"];
        let field = |key: &str| app.get(key).unwrap_or_else(|| &value[key]);
        let build_number = field("buildNumber");
        for (source, target) in [
            (field("name"), &mut config.name),
            (field("id"), &mut config.bundle_id),
            (field("version"), &mut config.version),
            (build_number, &mut config.build_number),
            (&value["lang"], &mut config.lang),
        ] {
            if let Some(text) = source.as_str().filter(|s| !s.trim().is_empty()) {
                *target = text.to_owned();
            }
        }
        if let Some(version) = macos.get("minimumOS") {
            config.minimum_os = version.as_str().ok_or(MINIMUM_OS_HELP)?.to_owned();
        }
        if let Some(number) = build_number.as_u64() {
            config.build_number = number.to_string();
        }
        for handler in value["protocol_handlers"].as_array().into_iter().flatten() {
            let Some(protocol) = handler["protocol"].as_str() else {
                continue;
            };
            let protocol = protocol.trim();
            let scheme = protocol.trim_end_matches(':');
            if !protocol.is_empty() && !config.url_schemes.iter().any(|s| s == scheme) {
                config.url_schemes.push(scheme.to_owned());
            }
        }
        if let Some(start) = value["start_url"].as_str().filter(|s| !s.is_empty()) {
            config.start_url = start.to_owned();
        }
        let names = |value: &serde_json::Value, key: &str| {
            Vec::<String>::deserialize(value).map_err(|e| format!("invalid {key}: {e}"))
        };
        for launch in [value, macos].into_iter().filter_map(|v| v.get("launch")) {
            config.launch.extend(names(launch, "launch")?);
        }
        if let Some(policy) = macos.get("activationPolicy") {
            let policy = policy.as_str();
            reject_if!(!matches!(policy, Some("regular" | "accessory" | "automatic")) =>
                "host.macos.activationPolicy must be regular, accessory or automatic");
            config.automatic_activation = policy == Some("automatic");
            config.accessory = config.automatic_activation || policy == Some("accessory");
            reject_if!(!config.automatic_activation && config.accessory && launches_documents(value) =>
                "manifest-accessory-documents: accessory apps cannot use navigate-new");
        }
        for (path, flag) in [
            ("/keyboardNavigation", &mut config.keyboard_navigation),
            ("/prewarmReader", &mut config.prewarm_reader),
            ("/workerEngine", &mut config.worker_engine),
            ("/store", &mut config.store),
            ("/mcpRelay", &mut config.mcp_relay),
            ("/window/trafficLights", &mut config.window.traffic_lights),
            ("/window/hiddenTitle", &mut config.window.hidden_title),
            ("/window/keepRunning", &mut config.window.keep_running),
            ("/window/compactToolbar", &mut config.window.compact_toolbar),
            (
                "/window/autoHideToolbar",
                &mut config.window.auto_hide_toolbar,
            ),
        ] {
            if let Some(value) = macos.pointer(path) {
                *flag = value.as_bool().ok_or_else(|| {
                    format!("host.macos{} must be a boolean", path.replace('/', "."))
                })?;
            }
        }
        reject_if!(macos.get("mcpHttp").is_some() && !config.store =>
            "host.macos.mcpHttp requires host.macos.store. Supply a store.rs that opens LocalMcpHttp or remove mcpHttp.");
        if let Some(exceptions) = macos.get("appTransportSecurity") {
            config.transport_security = TransportSecurity::deserialize(exceptions)
                .map_err(|e| format!("invalid host.macos.appTransportSecurity: {e}"))?;
        }
        config.info_keys = info_keys(value, Target::Macos)?;
        if let Some(perms) = value
            .pointer("/apple/permissions")
            .and_then(|v| v.as_object())
        {
            for (k, v) in perms {
                if let Some(desc) = v.as_str().filter(|s| !s.trim().is_empty()) {
                    config.apple_permissions.insert(k.clone(), desc.to_owned());
                }
            }
        }
        for (k, v) in swift_code_dict(value, "macos", "infoPlist")? {
            config.info_keys.insert(k, v);
        }
        config.swift_entitlements = swift_code_dict(value, "macos", "entitlements")?;
        if let Some(store) = macos.get("storeSources") {
            config.store_sources = names(store, "host.macos.storeSources")?;
            reject_if!(config.store_sources.is_empty() =>
                "List the native sources or omit host.macos.storeSources");
        }
        config.workspace = macos
            .get("workspace")
            .map(WorkspaceConfig::deserialize)
            .transpose()
            .map_err(|e| format!("invalid host.macos.workspace: {e}"))?;
        if let Some(value) = macos.get("document") {
            let rows = value
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_else(|| std::slice::from_ref(value));
            reject_if!(rows.is_empty() => "List at least one host.macos.document type or omit document.");
            config.documents = rows
                .iter()
                .map(DocumentConfig::deserialize)
                .collect::<Result<_, _>>()
                .map_err(|e| format!("invalid host.macos.document: {e}"))?;
        }
        if let Some(win) = macos.get("window") {
            let w = &mut config.window;
            w.read_dimensions(win, "host.macos.window")?;
            if let Some(named) = win.get("named") {
                for (name, entry) in named
                    .as_object()
                    .ok_or("host.macos.window.named must map window names to dimensions")?
                {
                    let path = format!("host.macos.window.named.{name}");
                    reject_if!(name == "main" =>
                        "{path} cannot size the main window. For its dimensions use host.macos.window.");
                    reject_if!(!exact_core_plan::native_tables::appkit_window_name(name) || name.chars().any(char::is_control) =>
                        "{path} needs a valid named link target");
                    let mut sizes = *w;
                    if name == "settings" {
                        sizes.ideal_width = None;
                        sizes.ideal_height = None;
                    }
                    sizes.read_dimensions(entry, &path)?;
                    config.named_windows.insert(name.clone(), sizes);
                }
            }
            w.background = win.get("background").map(window_background).transpose()?;
        }
        config.app_group = macos
            .get("appGroups")
            .and_then(|v| v.as_array())
            .and_then(|arr| arr.first())
            .and_then(|entry| {
                entry
                    .as_str()
                    .or_else(|| entry.get("id").and_then(|id| id.as_str()))
            })
            .map(str::to_owned);
        config.validate()?;
        Ok(config)
    }

    pub fn defaults_for(slug: &str) -> Self {
        let clean = contract::macos_name(slug, '.', "app");
        Self {
            name: slug.to_owned(),
            bundle_id: format!("com.exact.{clean}"),
            version: "1.0.0".to_owned(),
            build_number: "1".to_owned(),
            minimum_os: DEFAULT_MIN_OS.to_owned(),
            lang: "en".to_owned(),
            start_url: "/".to_owned(),
            window: DEFAULT_WINDOW,
            named_windows: Default::default(),
            accessory: false,
            automatic_activation: false,
            store: false,
            mcp_relay: false,
            rust_package: None,
            app_code: false,
            store_sources: Vec::new(),
            any_expression: false,
            default_world: None,
            transport_security: TransportSecurity::default(),
            info_keys: BTreeMap::new(),
            swift_entitlements: BTreeMap::new(),
            launch: Vec::new(),
            tooltip_delays: [None; 2],
            workspace: None,
            documents: Vec::new(),
            viewers: BTreeMap::new(),
            worker_engine: enabled(),
            picture_cache: None,
            uniform: false,
            keyboard_navigation: false,
            prewarm_reader: false,
            explicit_otp_autofill: true,
            url_schemes: Vec::new(),
            app_group: None,
            apple_permissions: BTreeMap::new(),
        }
    }

    /// Executable filename inside `Contents/MacOS/` (ASCII alphanumeric/dash/underscore only).
    pub fn executable_name(&self) -> String {
        contract::macos_name(&self.name, '_', "ExactApp")
    }

    /// Refuse an iCloud container in `infoPlist` that the signed app would not have.
    pub fn check_containers(&self, app_dir: &Path) -> Result<(), String> {
        if self.info_keys.is_empty() {
            return Ok(());
        }
        let manifest = contract::Manifest::read(app_dir)?;
        check_mac_containers(&manifest.json, &self.bundle_id)
    }

    pub(crate) fn deployment_target(&self) -> Result<[u32; 3], String> {
        let mut version = [0; 3];
        for (i, part) in self.minimum_os.split('.').enumerate() {
            reject_if!(!part.bytes().all(|c| c.is_ascii_digit()) => "{MINIMUM_OS_HELP}");
            let slot = version.get_mut(i).ok_or(MINIMUM_OS_HELP)?;
            *slot = part.parse().map_err(|_| MINIMUM_OS_HELP)?;
        }
        reject_if!(version[0] < 14 => "{MINIMUM_OS_HELP}");
        Ok(version)
    }

    pub fn validate(&self) -> Result<(), String> {
        self.deployment_target()?;
        reject_if!(self.name.trim().is_empty() =>
            "app name must be nonempty; set `name` in app.json");
        let valid = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
        reject_if!(self.bundle_id.trim().is_empty() || !self.bundle_id.chars().all(valid) =>
            "invalid CFBundleIdentifier `{}`; use ASCII letters, digits, `.`, `-`, or `_`",
            self.bundle_id);
        launch::validate(&self.launch)?;
        reject_if!(self.mcp_relay && !self.store =>
            "host.macos.mcpRelay requires host.macos.store. Supply a store.rs that opens LocalMcp or remove mcpRelay.");
        reject_if!(self.mcp_relay && matches!(self.bundle_id.as_str(), "." | "..") =>
            "Set an app.id that names a private directory for host.macos.mcpRelay.");
        let mut seen = std::collections::BTreeSet::new();
        for name in &self.store_sources {
            reject_if!(!self.store
                || name.is_empty()
                || name.contains(char::is_whitespace)
                || !seen.insert(name.as_str()) =>
                "host.macos.storeSources requires store=true and distinct, nonempty names");
        }
        if let Some(workspace) = &self.workspace {
            workspace.validate()?;
        }
        let mut types = std::collections::BTreeSet::new();
        let mut extensions = std::collections::BTreeSet::new();
        for document in &self.documents {
            document.validate()?;
            reject_if!(!types.insert(document.identifier.to_ascii_lowercase()) =>
                "Declare host.macos.document type {:?} only once.", document.identifier);
            reject_if!(!extensions.insert(document.extension.to_ascii_lowercase()) =>
                "Declare host.macos.document extension {:?} only once.", document.extension);
        }
        for (name, sizes) in &self.named_windows {
            reject_if!(name == "settings" && (sizes.ideal_width.is_some() || sizes.ideal_height.is_some()) =>
                "Settings disables Zoom. Remove idealWidth and idealHeight from host.macos.window.named.settings.");
            sizes.validate_at(&format!("host.macos.window.named.{name}"))?;
        }
        self.window.validate()
    }
}

/// Options for building a native macOS `.app` bundle.
#[derive(Clone, Debug, Default)]
pub struct MacosBuildOptions {
    /// Source builds use direct distribution unless the caller selects another profile.
    pub profile: Option<exact_toolchain_api::DistributionProfile>,
    pub release: bool,
    pub unsigned: bool,
    pub out_dir: Option<PathBuf>,
    pub bundle_id_override: Option<String>,
    pub version_override: Option<String>,
    pub build_number_override: Option<String>,
    /// Optional code-signing identity for hardened-runtime `--release` signing (`LLP 1258.002` D3).
    pub signing_identity: Option<String>,
    pub provisioning_profiles: Vec<PathBuf>,
}

/// Output record of a completed macOS `.app` build.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MacosProduct {
    pub bundle: PathBuf,
    pub executable: PathBuf,
    pub identifier: String,
    pub catalogue: String,
    pub piece: String,
    pub no_std: bool,
    pub signed: bool,
    pub hardened_runtime: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entitlements_path: Option<PathBuf>,
    pub dsym_archive: Option<PathBuf>,
    /// Where the build compiled, which `--out` does not choose.
    pub compiler_work: PathBuf,
    pub executable_bytes: u64,
    pub bundle_bytes: u64,
    pub plan_digest: String,
}
