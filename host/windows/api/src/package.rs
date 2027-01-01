//! `app.exact`: a SHA-256 of the rest, one line of JSON, the plan, its functions, then
//! its pictures and drawings (LLP 1271.000 D2).
use crate::{admit, art, Art, Refusal};
use exact_core_plan::native_tables::plan_uses_menu_placement;
use exact_plan::Plan;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::Path;

#[path = "filename.rs"]
mod filename;

/// What kind of window an app opens.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum WindowKind {
    /// A frame that the person can move and resize.
    #[default]
    #[serde(skip)]
    Framed,
    /// No frame, above every other window and over all displays.
    Overlay,
}

/// The sizes are those of the content of a framed window, in layout units.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct Window {
    #[serde(skip_serializing_if = "framed")]
    pub kind: WindowKind,
    pub width: f64,
    pub height: f64,
    pub min_width: f64,
    pub min_height: f64,
    /// Closing the window hides it, and the app goes on.
    pub keep_running: bool,
}

fn unset(delays: &exact_linux_api::hints::Delays) -> bool {
    *delays == [None; 2]
}

fn framed(kind: &WindowKind) -> bool {
    *kind == WindowKind::Framed
}

impl Default for Window {
    fn default() -> Self {
        Self {
            kind: WindowKind::Framed,
            width: 960.,
            height: 720.,
            min_width: 320.,
            min_height: 240.,
            keep_running: false,
        }
    }
}

impl Window {
    /// Read `host.windows.window`.
    fn read(value: &Value) -> Result<Self, String> {
        let window: Self = serde_json::from_value(value.clone())
            .map_err(|e| format!("host.windows.window: {e}"))?;
        let mut sizes = ["width", "height", "minWidth", "minHeight"].into_iter();
        match sizes.find(|name| !framed(&window.kind) && value.get(name).is_some()) {
            Some(name) => Err(format!(
                "Remove host.windows.window.{name}. A window of the kind `overlay` covers all displays."
            )),
            None => window.checked(),
        }
    }

    fn checked(mut self) -> Result<Self, String> {
        for (name, value) in [
            ("width", self.width),
            ("height", self.height),
            ("minWidth", self.min_width),
            ("minHeight", self.min_height),
        ] {
            if !(1.0..=16384.0).contains(&value) {
                return Err(format!(
                    "host.windows.window.{name} is a number from 1 to 16384"
                ));
            }
        }
        self.width = self.width.max(self.min_width);
        self.height = self.height.max(self.min_height);
        Ok(self)
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct App {
    pub id: String,
    pub name: String,
    pub version: String,
    /// The route a fresh window opens.
    pub start: String,
    pub window: Window,
    /// Development keeps its data apart from the built app's.
    #[serde(default)]
    pub dev: bool,
    /// What app.json lets the page do outside its window.
    #[serde(default)]
    pub grants: Vec<String>,
    /// Sample rows that the installed copy can edit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local: Option<exact_linux_api::Binding>,
    #[cfg(feature = "picture-cache")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture_cache: Option<Box<exact_linux_api::PictureCache>>,
    /// The streams that `event_streams` declares, as `contract::Manifest::native_streams` gives
    /// them (LLP 1016.000 D11).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub streams: String,
    /// How long the pointer and the focus rest on a button before its hint opens.
    #[serde(default, skip_serializing_if = "unset")]
    pub hints: exact_linux_api::hints::Delays,
    /// The uniform renderer draws the page (LLP 1172.023.007 D19).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub uniform: bool,
    /// The app has functions in app.ts.
    #[serde(default)]
    pub script: bool,
    /// Compiled app code (`app.rs`, `app.c`) packaged beside the executable (LLP 1279).
    #[cfg(feature = "app-code")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_code: Option<crate::AppCode>,
    /// Their bytecode, once the build has compiled them.
    #[serde(skip)]
    pub module: Vec<u8>,
    /// The native modules that this app's own program links (LLP 1271.008).
    #[cfg(feature = "modules")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub providers: Option<String>,
    #[cfg(feature = "surfaces")]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub surfaces: Vec<String>,
}

#[derive(Deserialize, Serialize)]
struct Header {
    protocol: String,
    app: App,
    /// The plan's length.
    plan: usize,
    /// The bytecode's length.
    #[serde(default)]
    module: usize,
    art: art::Index,
}

impl App {
    #[cfg(feature = "picture-cache")]
    pub(crate) fn check_picture_cache(&self, plan: &Plan) -> Result<(), String> {
        let Some(cache) = &self.picture_cache else {
            return Ok(());
        };
        if !valid_id(&self.id) {
            return Err("Set a unique dotted app.id in app.json for pictureCache.".into());
        }
        cache.check(plan)?;
        if self.local.is_some() {
            return Err("Remove `local` or `pictureCache` under `host.windows`. Sample rows answer every declared source, so the app downloads no picture to keep.".into());
        }
        Ok(())
    }

    /// A native module can grant writes outside the app, such as screenshots:/.
    #[cfg(feature = "preview")]
    pub fn capture_write(line: &str) -> bool {
        use exact_grants::{Grant, GrantSet};
        if line.contains(['\n', '\r']) || line.split_whitespace().next() != Some("fs.write") {
            return false;
        }
        GrantSet::parse(line).is_ok_and(|set| {
            set.iter().any(|grant| {
                let Grant::FsWrite(path) = grant else {
                    return false;
                };
                path.components()[0] == "app:"
            })
        })
    }

    /// Use the same read grants for admission and when the worker opens the file.
    #[cfg(feature = "preview")]
    pub fn preview_reads(&self) -> impl Iterator<Item = &str> {
        use exact_grants::{Grant, GrantSet};
        self.grants.iter().map(String::as_str).filter(|line| {
            if line.contains(['\n', '\r']) || line.split_whitespace().next() != Some("fs.read") {
                return false;
            }
            GrantSet::parse(line).is_ok_and(|set| {
                set.iter().any(|grant| {
                    let Grant::FsRead(prefix) = grant else {
                        return false;
                    };
                    let parts = prefix.components();
                    parts[0] == "app:" && parts.get(1).is_none_or(|root| root == "data")
                })
            })
        })
    }

    /// Check again once the script grants and native modules are known.
    pub fn check_id(&self, plan: &Plan) -> Result<(), String> {
        if exact_core_plan::show_file_required(plan) && !valid_id(&self.id) {
            return Err(
                "Set a dotted app.id in app.json so showFile reads only this app's folder.".into(),
            );
        }
        #[cfg(feature = "share")]
        if exact_core_plan::share_required(plan)
            && self.preview_reads().next().is_some()
            && !valid_id(&self.id)
        {
            return Err(
                "Set a dotted app.id in app.json so share reads only this app's folder.".into(),
            );
        }
        if self.id == UNNAMED && keeps(self, plan) {
            return Err("Set app.id in app.json, so that what this app saves is its own.".into());
        }
        Ok(())
    }

    /// The name of the app's program and folder. Windows refuses some
    /// characters, a final dot or space, and the names of devices. An archiver
    /// reads a leading hyphen or at sign as an option.
    pub fn file_name(&self) -> String {
        filename::windows_name(&self.name)
    }

    /// The app's own folder under LOCALAPPDATA.
    pub fn data_dir(&self, base: &Path) -> std::path::PathBuf {
        exact_linux_api::app_dir(&base.join("Exact"), &self.id, self.dev)
    }
}

/// The id of an app without an `app.json`. Many apps can have it.
pub(crate) const UNNAMED: &str = "local.exact.app";

/// Marks a program built only for sharing or refresh. Neither needs a data folder.
#[cfg(feature = "modules")]
pub const WINDOW_ONLY: &str = "share:";

/// Read the app's identity and window from `app.json`.
pub fn describe(root: &Path, dev: bool) -> Result<App, String> {
    let json = exact_linux_api::manifest(root)?;
    let declared = json["app"]["id"].as_str();
    if !json.is_null() && declared.is_none() {
        return Err("set app.id in app.json to a unique dotted id".into());
    }
    let id = declared.unwrap_or(UNNAMED);
    if !valid_id(id) {
        return Err(format!(
            "app.id {id:?} needs letters, digits, dots, hyphens or underscores"
        ));
    }
    #[cfg(feature = "surfaces")]
    let surfaces = json["surfaces"]
        .as_object()
        .into_iter()
        .flat_map(|rows| rows.keys().cloned())
        .collect();
    let name = json["app"]["name"].as_str().unwrap_or("Exact").trim();
    if name.is_empty() || name.len() > 100 || name.chars().any(char::is_control) {
        return Err("app.name needs 1 to 100 printable characters".into());
    }
    let window = match json.pointer("/host/windows/window") {
        Some(value) => Window::read(value)?,
        None => Window::default(),
    };
    let local = match json.pointer("/host/windows/local") {
        Some(_) if declared.is_none() => return Err("local data needs an app.id".into()),
        Some(value) => Some(exact_linux_api::Binding::read(root, value)?),
        None => None,
    };
    let grants = json["grants"].as_array().into_iter().flatten();
    let grants = grants.filter_map(|g| g.as_str().map(str::to_owned));
    Ok(App {
        #[cfg(feature = "picture-cache")]
        picture_cache: exact_linux_api::PictureCache::read(&json["host"]["windows"])?,
        local,
        grants: grants.collect(),
        id: id.into(),
        name: name.into(),
        version: json["app"]["version"].as_str().unwrap_or("0.0.0").into(),
        start: json["start_url"].as_str().unwrap_or("/").into(),
        window,
        hints: exact_linux_api::hints::declared(&json)?,
        dev,
        uniform: json["renderer"] == "uniform",
        script: root.join("app.ts").is_file(),
        #[cfg(feature = "app-code")]
        app_code: None,
        module: Vec::new(),
        streams: String::new(),
        #[cfg(feature = "modules")]
        providers: None,
        #[cfg(feature = "surfaces")]
        surfaces,
    })
}

// The id names a folder, so it cannot be a path or a reserved device name.
fn valid_id(id: &str) -> bool {
    id.len() <= 128
        && id.contains('.')
        && id.split('.').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        })
        && !filename::device(id.split('.').next().unwrap())
}

/// Whether app.ts needs an HTTP client.
#[cfg(feature = "script")]
pub fn sends(module: &[u8]) -> bool {
    exact_js_ibex::fetch_grants(module).is_ok_and(|lines| !lines.is_empty())
}

/// A download can replace a file below any granted subfolder of app:/data/.
#[cfg(feature = "script")]
fn downloads(module: &[u8]) -> bool {
    use exact_grants::{Grant, GrantSet};
    let Ok(lines) = exact_js_ibex::fetch_grants(module) else {
        return false;
    };
    GrantSet::parse(&lines.join("\n")).is_ok_and(|grants| {
        grants.iter().any(|grant| match grant {
            Grant::FsWrite(prefix) => {
                prefix.covers("app:/data")
                    || matches!(prefix.components(), [ns, dir, ..] if ns == "app:" && dir == "data")
            }
            _ => false,
        })
    })
}

/// Whether the app needs a folder. Its processes then share one at a time. An overlay and a
/// window that a person closed have no taskbar button, so a second start has to find them.
pub fn keeps(app: &App, plan: &Plan) -> bool {
    plan.has_kept_mutations() || keeps_state(app, plan)
}

/// Whether the app needs the saved-state folder as well as its instance lease.
pub fn keeps_state(app: &App, plan: &Plan) -> bool {
    #[cfg(feature = "picture-cache")]
    if app.picture_cache.is_some() {
        return true;
    }
    #[cfg(feature = "app-code")]
    if app.app_code.is_some() && app.dev && plan.router.is_some() {
        return true;
    }
    #[cfg(feature = "script")]
    if !app.module.is_empty() && downloads(&app.module) {
        return true;
    }
    // A native module can write files of its own there.
    #[cfg(feature = "modules")]
    let modules = app
        .providers
        .as_deref()
        .is_some_and(|id| !id.starts_with(WINDOW_ONLY));
    #[cfg(not(feature = "modules"))]
    let modules = false;
    app.window.keep_running
        || !framed(&app.window.kind)
        || plan_uses_menu_placement(plan, "status")
        || app.local.is_some()
        || modules
        || plan.root_settings_required()
        || exact_core_plan::show_file_required(plan)
        || exact_core_plan::uses_canvas_capture(plan)
        || plan.fetches.iter().any(|request| {
            !matches!(plan.str(request.method), "GET" | "socket")
                && !plan.fetch_uses_operation(&request)
        })
}

/// Whether the plan sends anything that a server could act on.
pub fn writes(plan: &Plan) -> bool {
    let mut requests = plan.fetches.iter();
    requests.any(|request| !matches!(plan.str(request.method), "GET" | "socket"))
}

fn first(refusals: Vec<Refusal>) -> String {
    refusals.into_iter().next().map_or_else(
        || "the plan was refused without a reason".into(),
        |r| r.message,
    )
}

fn event_facts(plan: &Plan) -> bool {
    plan.reads_event_facts()
        || plan
            .optional_fields("PointerEvent")
            .any(|field| field != "isPrimary")
}

pub fn encode(app: &App, plan: &Plan, art: &Art) -> Result<Vec<u8>, String> {
    let runner = admit(plan, app).map_err(first)?;
    #[cfg(feature = "video")]
    art.check_video(plan)?;
    #[cfg(feature = "sounds")]
    art.check_sounds(plan)?;
    if app.id == UNNAMED && exact_core_link::reader::web_pages(plan) {
        return Err("Set app.id in app.json, so that the cookies of the web pages in this app's iframe are its own.".into());
    }
    let encoded = plan.encode();
    let header = Header {
        protocol: crate::package_protocol(
            runner,
            exact_core_plan::field_decorations(plan),
            event_facts(plan),
        ),
        app: app.clone(),
        plan: encoded.len(),
        module: app.module.len(),
        art: art.index(),
    };
    let mut bytes = vec![0; 32];
    serde_json::to_writer(&mut bytes, &header).map_err(|e| e.to_string())?;
    bytes.push(b'\n');
    bytes.extend_from_slice(&encoded);
    bytes.extend_from_slice(&app.module);
    art.write(&mut bytes);
    let digest = Sha256::digest(&bytes[32..]);
    bytes[..32].copy_from_slice(&digest);
    Ok(bytes)
}

/// Whether a build wrote these bytes, for any program.
pub fn is_package(bytes: &[u8]) -> bool {
    bytes
        .split_at_checked(32)
        .is_some_and(|(digest, body)| digest == &Sha256::digest(body)[..])
}

/// Check the digest, then the protocol, and only then the plan.
pub fn decode(bytes: &[u8], runner: crate::Runner) -> Result<(App, Plan, Art), String> {
    if !is_package(bytes) {
        return Err("app.exact is damaged. Build the app again.".into());
    }
    let body = &bytes[32..];
    let split = body
        .iter()
        .position(|&b| b == b'\n')
        .ok_or("app.exact has no header")?;
    let mut header: Header =
        serde_json::from_slice(&body[..split]).map_err(|e| format!("app.exact: {e}"))?;
    let events = header.protocol.ends_with(crate::EVENT_FACTS);
    let decorated = header.protocol != crate::package_protocol(runner, false, events);
    if decorated
        && (runner == crate::Runner::Plain
            || header.protocol != crate::package_protocol(runner, true, events))
    {
        return Err("app.exact was built for another version of this program. Build the app again with the installed toolchain.".into());
    }
    let (plan, rest) = body[split + 1..]
        .split_at_checked(header.plan)
        .ok_or("app.exact is incomplete. Build the app again.")?;
    let (module, rest) = rest
        .split_at_checked(header.module)
        .ok_or("app.exact is incomplete. Build the app again.")?;
    header.app.module = module.into();
    let art = Art::read(header.art, rest).ok_or("app.exact is incomplete. Build the app again.")?;
    let plan = Plan::decode(plan).map_err(|e| format!("app.exact: {e:?}"))?;
    if event_facts(&plan) != events {
        return Err(
            "The event fields disagree with the package protocol. Build the app again.".into(),
        );
    }
    if exact_core_plan::field_decorations(&plan) != decorated {
        return Err(
            "The field decorations disagree with the package protocol. Build the app again.".into(),
        );
    }
    if admit(&plan, &header.app).map_err(first)? != runner {
        return Err("app.exact names the wrong program for its plan".into());
    }
    #[cfg(feature = "video")]
    art.check_video(&plan)?;
    #[cfg(feature = "sounds")]
    art.check_sounds(&plan)?;
    Ok((header.app, plan, art))
}
