//! Compiled app code (`app.rs`, `app.c`) packaged beside a Linux GTK presenter (LLP 1279).
use super::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

/// The shared library beside the Linux app executable that exports `exact_app_libraries`.
pub const FILE: &str = "libexact_app_code.so";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppCode {
    /// Lowercase hex SHA-256 of [`FILE`], sealed at build time.
    pub sha256: String,
    /// Whether `app.json` grants `net.fetch` so the presenter links an HTTP sender.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub http: bool,
    /// Plan sources owned by the compiled library. Remaining plan sources belong to `app.ts`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<String>,
    /// Optional Step 5d desktop services linked by this app (`timers`, `life`, `secrets`, `files`,
    /// `background`). Empty when unused so `apps/hello` links zero service bytes (P9).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub services: Vec<String>,
}

fn digest(file: &Path) -> Result<String, String> {
    let bytes = fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

impl AppCode {
    pub fn new(http: bool, sources: Vec<String>) -> Self {
        Self {
            sha256: String::new(),
            http,
            sources,
            services: Vec::new(),
        }
    }

    pub fn with_services(mut self, services: Vec<String>) -> Self {
        self.services = services;
        self
    }

    /// Ties the package to the compiled shared library placed beside it.
    pub fn seal(&mut self, file: &Path) -> Result<(), String> {
        self.sha256 = digest(file)?;
        Ok(())
    }

    /// Parses the sealed hex digest into 32 raw bytes.
    pub fn digest_bytes(&self) -> Result<[u8; 32], String> {
        if self.sha256.len() != 64 {
            return Err("Invalid compiled app-code digest in package".into());
        }
        let mut out = [0u8; 32];
        for (i, chunk) in self.sha256.as_bytes().chunks_exact(2).enumerate() {
            let text = std::str::from_utf8(chunk)
                .map_err(|_| "Invalid compiled app-code digest in package")?;
            out[i] = u8::from_str_radix(text, 16)
                .map_err(|_| "Invalid compiled app-code digest in package")?;
        }
        Ok(out)
    }

    /// Refuses a shared library from another build.
    pub fn check(&self, file: &Path) -> Result<(), String> {
        if digest(file)? != self.sha256 {
            return Err(format!(
                "{} is of another build of this app",
                file.display()
            ));
        }
        Ok(())
    }
}

/// Describes a standalone Linux app whose application sources are answered by compiled app code.
pub fn describe(root: &Path, plan: &Plan, dev: bool, code: AppCode) -> Result<App, Refusals> {
    describe_with_app_code(root, plan, dev, None, Some(code))
}

/// Describes a Linux app whose sources are split between compiled app code and `app.ts` (including
/// direct functions via `exact:app` and `exact:table`).
#[cfg(feature = "script")]
pub fn describe_script(
    root: &Path,
    plan: &Plan,
    dev: bool,
    code: AppCode,
    module: Vec<u8>,
) -> Result<App, Refusals> {
    let app = describe_with_app_code(root, plan, dev, Some(Payload::Script(module)), Some(code))?;
    if let (Some(Payload::Script(module)), Some(code)) = (&app.payload, &app.app_code) {
        verify_script(plan, module, &code.sources, script::keeps_client(&app))?;
    }
    Ok(app)
}

/// Describes a Linux document-store app (`host.linux.store`) whose remaining sources are answered
/// by compiled app code, optionally split with `app.ts`.
#[cfg(feature = "documents")]
pub fn describe_documents(
    root: &Path,
    plan: &Plan,
    dev: bool,
    code: AppCode,
    binding: documents::Binding,
    module: Vec<u8>,
) -> Result<App, Refusals> {
    let app = describe_with_app_code(
        root,
        plan,
        dev,
        Some(Payload::Documents(Box::new(binding), module)),
        Some(code),
    )?;
    #[cfg(feature = "script")]
    if let (Some(Payload::Documents(binding, module)), Some(code)) = (&app.payload, &app.app_code) {
        if !module.is_empty() {
            let mut native = binding.sources.clone();
            native.extend(code.sources.iter().cloned());
            verify_script(plan, module, &native, script::keeps_client(&app))?;
        }
    }
    Ok(app)
}

#[cfg(feature = "script")]
pub(super) fn verify_script(
    plan: &Plan,
    module: &[u8],
    native: &[String],
    keeps: bool,
) -> Result<(), String> {
    #[cfg(feature = "script-app-code")]
    {
        exact_js_ibex::IbexAppCarrier::verify_sending_with_direct(plan, module, native, keeps)
    }
    #[cfg(not(feature = "script-app-code"))]
    {
        match keeps {
            true => exact_js_ibex::IbexAppCarrier::verify_sending_and_keeping(plan, module, native),
            false => exact_js_ibex::IbexAppCarrier::verify_sending(plan, module, native),
        }
    }
}

pub(super) fn validate(app: &App, p: &Plan) -> Result<(), String> {
    let Some(code) = &app.app_code else {
        return Ok(());
    };
    #[cfg(feature = "account")]
    if matches!(&app.payload, Some(Payload::Account(_))) {
        return Ok(());
    }
    let is_device = matches!(&app.payload, Some(Payload::Device(_)));
    #[cfg(feature = "script")]
    let is_device = is_device || matches!(&app.payload, Some(Payload::DeviceScript(_, _)));
    if app.world.is_some()
        || app.regions.is_some()
        || app.binding.is_some()
        || app.images.remote()
        || (!is_device && !streams::only(app, p))
        || !exact_core_plan::has_app_sources(p)
        || p.sources.iter().any(|s| {
            let name = p.str(s.name);
            exact_plan::host_owned_source(name)
                && !matches!(name, "exactPage" | "exactGeometry" | exact_plan::FRAMES)
                && !(is_device && matches!(name, "exactTime" | "exactViewport"))
                && !(app.surfaces.is_some() && super::surfaces::answers(name))
                && !p.split_source(s.name)
        })
    {
        return Err(
            "Linux compiled app code requires a window with supported application calls".into(),
        );
    }
    #[cfg(feature = "documents")]
    if let Some(Payload::Documents(binding, module)) = &app.payload {
        binding.validate(p)?;
        if let Some(overlap) = code
            .sources
            .iter()
            .find(|name| binding.sources.iter().any(|s| s == *name))
        {
            return Err(format!(
                "Compiled app code and host.linux.store both answer `{overlap}`"
            ));
        }
        if !module.is_empty() {
            #[cfg(feature = "script")]
            {
                let mut native = binding.sources.clone();
                native.extend(code.sources.iter().cloned());
                return verify_script(p, module, &native, script::keeps_client(app));
            }
            #[cfg(not(feature = "script"))]
            return Err("Linux document app code with app.ts requires the script feature".into());
        }
        if let Some(missing) = exact_core_plan::app_source_names(p).find(|name| {
            !binding.sources.iter().any(|s| s == name) && !code.sources.iter().any(|s| s == name)
        }) {
            return Err(format!(
                "Linux compiled app code package does not list declared source `{missing}`"
            ));
        }
        return Ok(());
    }
    #[cfg(feature = "script")]
    if let Some(Payload::Script(module) | Payload::DeviceScript(_, module)) = &app.payload {
        return verify_script(p, module, &code.sources, script::keeps_client(app));
    }
    if let Some(missing) =
        exact_core_plan::app_source_names(p).find(|name| !code.sources.iter().any(|s| s == name))
    {
        return Err(format!(
            "Linux compiled app code package does not list declared source `{missing}`"
        ));
    }
    Ok(())
}

/// Decodes a standalone compiled-app-code package for `Provider::AppCode` or `Provider::AppCodeHttp`.
pub fn decode_window<const MOTION: bool>(
    bytes: &[u8],
    presenter: Provider,
) -> Result<(App, Plan), String> {
    let (header, plan) = unpack_plan(bytes)?;
    if !header.protocol.starts_with(&presenter.protocol()) || header.app.app_code.is_none() {
        return Err("Wrong Linux presenter for compiled app code".into());
    }
    Ok((validate_header::<MOTION, true>(header, &plan)?, plan))
}

#[cfg(feature = "documents")]
fn split_payload(payload: &[u8]) -> Result<(&[u8], &[u8]), String> {
    let (length, body) = payload
        .split_first_chunk::<8>()
        .ok_or("Missing app call plan")?;
    let length =
        usize::try_from(u64::from_le_bytes(*length)).map_err(|_| "Invalid app call length")?;
    body.split_at_checked(length)
        .ok_or_else(|| "Truncated app call plan".into())
}

/// Decodes a Linux document-store package with compiled app code (and optional `app.ts`).
#[cfg(feature = "documents")]
pub fn decode_documents_window<const MOTION: bool>(
    bytes: &[u8],
    presenter: Provider,
    http: bool,
) -> Result<(App, Plan), String> {
    let (mut header, payload) = unpack(bytes)?;
    if !header.protocol.starts_with(&presenter.protocol())
        || MOTION != matches!(presenter, Provider::MotionWindow(_))
        || header.app.app_code.is_none()
    {
        return Err("Wrong Linux document presenter for compiled app code".into());
    }
    let end = payload
        .iter()
        .position(|&b| b == b'\n')
        .ok_or("Missing document binding")?;
    let binding: Box<documents::Binding> = serde_json::from_slice(&payload[..end])
        .map_err(|e| format!("Invalid document binding: {e}"))?;
    let (plan_bytes, module) = split_payload(&payload[end + 1..])?;
    let plan = Plan::decode(plan_bytes).map_err(|e| format!("{e:?}"))?;
    if !http && header.app.app_code.as_ref().is_some_and(|c| c.http) {
        return Err("Wrong Linux document presenter for outbound HTTP".into());
    }
    header.app.payload = Some(Payload::Documents(binding, module.to_owned()));
    Ok((validate_header::<MOTION, true>(header, &plan)?, plan))
}

/// Decodes a combined compiled-app-code + `app.ts` package for `Provider::ScriptAppCode` or
/// `Provider::ScriptAppCodeHttp`.
#[cfg(feature = "script")]
pub fn decode_script_window<const MOTION: bool>(
    bytes: &[u8],
    presenter: Provider,
    http: bool,
) -> Result<(App, Plan), String> {
    let (mut header, payload) = unpack(bytes)?;
    if !header.protocol.starts_with(&presenter.protocol()) || header.app.app_code.is_none() {
        return Err("Wrong Linux presenter for compiled app code and app.ts".into());
    }
    let (plan_bytes, module) = script::split_module(payload)?;
    let plan = Plan::decode(plan_bytes).map_err(|e| format!("{e:?}"))?;
    if !http && (header.app.app_code.as_ref().is_some_and(|c| c.http) || script::sends(module)) {
        return Err("Wrong Linux presenter for outbound HTTP".into());
    }
    header.app.payload = Some(Payload::Script(module.to_owned()));
    Ok((validate_header::<MOTION, true>(header, &plan)?, plan))
}

/// Verifies `app.exact` integrity and extracts `(app.id, app.dev)` for `--clean-background`
/// without decoding any presenter-specific payload or initializing GTK (LLP 1279 step 5d).
pub fn decode_background_identity(bytes: &[u8]) -> Result<(String, bool), String> {
    let (header, _) = unpack(bytes)?;
    Ok((header.app.id, header.app.dev))
}

fn split_len_prefixed(payload: &[u8]) -> Result<(&[u8], &[u8]), String> {
    let (length, body) = payload
        .split_first_chunk::<8>()
        .ok_or("Missing app call plan")?;
    let length =
        usize::try_from(u64::from_le_bytes(*length)).map_err(|_| "Invalid app call length")?;
    body.split_at_checked(length)
        .ok_or_else(|| "Truncated app call plan".into())
}

fn skip_json_line(payload: &[u8]) -> Result<(&[u8], &[u8]), String> {
    let end = payload
        .iter()
        .position(|&b| b == b'\n')
        .ok_or("Missing package metadata line")?;
    Ok((&payload[..end], &payload[end + 1..]))
}

fn decode_activity_owner_plan(payload: &[u8]) -> Result<Plan, String> {
    let (desc_line, rest) = skip_json_line(payload)?;
    let desc: serde_json::Value =
        serde_json::from_slice(desc_line).map_err(|e| format!("Invalid activity header: {e}"))?;
    let skip: usize = match desc {
        serde_json::Value::Array(items) => items
            .iter()
            .map(|item| item.get("bytes").and_then(|v| v.as_u64()).unwrap_or(0) as usize)
            .sum(),
        serde_json::Value::Object(map) => {
            map.get("bytes").and_then(|v| v.as_u64()).unwrap_or(0) as usize
        }
        _ => return Err("Invalid activity header".into()),
    };
    let owner = rest
        .get(skip..)
        .ok_or("Truncated activity placement plans")?;
    Plan::decode(owner).map_err(|e| format!("{e:?}"))
}

fn decode_collection_plan(bytes: &[u8]) -> Result<Plan, String> {
    exact_plan::collection::CollectionPlan::decode_with_account(
        bytes,
        exact_plan::collection::Admission::Open,
        exact_plan::collection::CollectionPlan::decode,
    )
    .or_else(|_| {
        exact_plan::collection::CollectionPlan::decode_with_account(
            bytes,
            exact_plan::collection::Admission::Open,
            exact_plan::collection::CollectionPlan::decode_extended,
        )
    })
    .map(|cp| cp.plan().clone())
    .map_err(|e| format!("{e:?}"))
}

/// Verifies `app.exact` integrity and extracts `(App, Plan)` for headless `--background <source>`
/// runs across every Linux presenter package format (standalone, script, origin collection,
/// documents, queries, activities, providers, account, and signed updates).
pub fn decode_background(bytes: &[u8]) -> Result<(App, Plan), String> {
    let (header, payload) = unpack(bytes)?;
    if header.app.app_code.is_none() {
        return Err("This app has no compiled app code for --background".into());
    }
    let after = header
        .protocol
        .rsplit_once('/')
        .map_or(header.protocol.as_str(), |(_, r)| r);
    let flavor = after.split_once('+').map_or(after, |(b, _)| b);
    let dec = |b: &[u8]| Plan::decode(b).map_err(|e| format!("{e:?}"));

    let plan = if flavor.starts_with("script-") {
        dec(split_len_prefixed(payload)?.0)?
    } else if flavor.starts_with("documents-") {
        dec(split_len_prefixed(skip_json_line(payload)?.1)?.0)?
    } else if flavor.starts_with("origin-script-") {
        decode_collection_plan(split_len_prefixed(payload)?.0)?
    } else if flavor.starts_with("origin-") {
        decode_collection_plan(payload)?
    } else if flavor.starts_with("local-activities-") {
        decode_activity_owner_plan(payload)?
    } else if flavor.starts_with("activity-queries-") || flavor.starts_with("drawing-activities-") {
        decode_activity_owner_plan(skip_json_line(payload)?.1)?
    } else if flavor.starts_with("rust-module-") {
        let (_, rest) = payload
            .split_at_checked(32)
            .ok_or("Truncated providers package")?;
        let (&kind, rest) = rest.split_first().ok_or("Truncated providers package")?;
        let (_, body) = split_len_prefixed(rest)?;
        match kind {
            0 => dec(body)?,
            1 => decode_collection_plan(body)?,
            2 => dec(skip_json_line(body)?.1)?,
            _ => return Err("Unknown providers package payload kind".into()),
        }
    } else if flavor.starts_with("account-script-") {
        decode_collection_plan(split_len_prefixed(skip_json_line(payload)?.1)?.0)?
    } else if flavor.starts_with("account-") {
        decode_collection_plan(skip_json_line(payload)?.1)?
    } else if [
        "rust-queries-",
        "timed-rust-queries-",
        "query-commands-",
        "embedded-facts-",
        "timed-facts-",
        "timed-commands-",
        "signed-live-",
    ]
    .iter()
    .any(|p| flavor.starts_with(p))
    {
        dec(skip_json_line(payload)?.1)?
    } else {
        dec(payload)?
    };
    Ok((header.app, plan))
}

#[cfg(test)]
mod background_decode_tests {
    use super::*;

    fn sample_plan() -> Plan {
        contract::compile(
            "component App:\n  resource g = bgTask() as shape string\n  view:\n    text g\n",
        )
        .unwrap()
    }

    fn base_app(id: &str, dev: bool) -> App {
        let mut code = AppCode::new(false, vec!["bgTask".into()]);
        code.sha256 = "a".repeat(64);
        App {
            id: id.into(),
            name: "BgTest".into(),
            dev,
            world: None,
            surfaces: None,
            app_code: Some(code),
            streams: String::new(),
            #[cfg(feature = "data-actor")]
            data_actor: Vec::new(),
            drag_reads: String::new(),
            regions: None,
            workspace: None,
            binding: None,
            payload: None,
            images: Images::default(),
            vectors: Default::default(),
            hint_delays: Default::default(),
            uniform: false,
            updated_ranges: false,
        }
    }

    #[test]
    fn decode_background_supports_every_linux_presenter_package_format() {
        let plan = sample_plan();
        // 1. Standalone AppCode (prod and dev).
        for dev in [false, true] {
            let app = base_app("org.example.standalone", dev);
            let bytes = encode(&app, &plan).unwrap();
            assert_eq!(
                decode_background_identity(&bytes).unwrap(),
                ("org.example.standalone".into(), dev)
            );
            let (dec_app, dec_plan) = decode_background(&bytes).unwrap();
            assert_eq!(dec_app.id, "org.example.standalone");
            assert_eq!(dec_app.dev, dev);
            assert_eq!(dec_plan.sources.len(), plan.sources.len());
        }

        // 2. Origin collection (`Payload::Device`).
        {
            let tmp = tempfile::tempdir().unwrap();
            let col_contract = "type Item = { id: string, title: string }\n\
                collection items: Item key id origin:\n  order (id)\n\
                component App:\n  resource g = bgTask() as shape string\n  view:\n    column:\n      text g\n      list virtualized=true height=160 estimated-item-height=40:\n        for item in items:\n          text item.title height=40\n";
            fs::write(tmp.path().join("app.contract"), col_contract).unwrap();
            let compiled = contract::CompileSession::new()
                .compile_path_ported_for_target(&tmp.path().join("app.contract"), "linux")
                .unwrap();
            let contract::PortCompiled::Collection(c) = compiled else {
                panic!("expected collection");
            };
            let mut app = base_app("org.example.origin", false);
            app.payload = Some(Payload::Device(c.envelope));
            let bytes = encode(&app, c.plan.plan()).unwrap();
            let (dec_app, dec_plan) = decode_background(&bytes).unwrap();
            assert_eq!(dec_app.id, "org.example.origin");
            assert_eq!(dec_plan.sources.len(), c.plan.plan().sources.len());
        }

        // 3. Facts / signed updates (`Payload::Facts`).
        #[cfg(feature = "facts")]
        {
            let mut app = base_app("org.example.facts", false);
            app.payload = Some(Payload::Facts(None));
            let bytes = encode(&app, &plan).unwrap();
            let (dec_app, dec_plan) = decode_background(&bytes).unwrap();
            assert_eq!(dec_app.id, "org.example.facts");
            assert_eq!(dec_plan.sources.len(), plan.sources.len());
        }

        // 4. Queries (`Payload::Queries`).
        #[cfg(feature = "queries")]
        {
            let tmp = tempfile::tempdir().unwrap();
            let worker = tmp.path().join(live::FILE);
            fs::write(&worker, b"dummy-worker").unwrap();
            let mut app = base_app("org.example.queries", true);
            app.payload = Some(Payload::Queries(live::Receipt::new("demo_pkg", None)));
            live::seal(&mut app, &plan, &worker).unwrap();
            let bytes = encode(&app, &plan).unwrap();
            let (dec_app, dec_plan) = decode_background(&bytes).unwrap();
            assert_eq!(dec_app.id, "org.example.queries");
            assert!(dec_app.dev);
            assert_eq!(dec_plan.sources.len(), plan.sources.len());
        }
    }
}
