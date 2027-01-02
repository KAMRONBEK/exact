//! The watch app inside the iPhone app (LLP 1126.002 D7, D10).
use super::*;
#[path = "watch_modules.rs"]
mod modules;
use exact_apple_stamp::plist::PlistOptions;
use serde_json::{json, Value};

/// The first watchOS on arm64.
const MINIMUM_OS: &str = "26.0";

/// `Watch/<Name>.app`, from the name of the phone's bundle.
pub(crate) fn path(phone: &Path) -> PathBuf {
    Path::new("Watch").join(phone.file_name().unwrap_or_default())
}

struct Platform {
    sdk: &'static str,
    name: &'static str,
    target: &'static str,
    suffix: &'static str,
}

fn platform(simulator: bool) -> Platform {
    if simulator {
        Platform {
            sdk: "watchsimulator",
            name: "WatchSimulator",
            target: "aarch64-apple-watchos-sim",
            suffix: "-simulator",
        }
    } else {
        Platform {
            sdk: "watchos",
            name: "WatchOS",
            target: "aarch64-apple-watchos",
            suffix: "",
        }
    }
}

fn info(
    phone: &PlistOptions,
    platform: &Platform,
    independent: bool,
    manifest: &contract::Manifest,
) -> Value {
    let mut info = json!({
        "CFBundleIdentifier": manifest.watch_bundle_id(&phone.bundle_id),
        "CFBundleName": phone.bundle_name,
        "CFBundleDisplayName": phone.display_name.as_ref().unwrap_or(&phone.bundle_name),
        "CFBundleExecutable": phone.executable_name,
        "CFBundlePackageType": "APPL",
        "CFBundleShortVersionString": phone.short_version,
        "CFBundleVersion": phone.build_version,
        "CFBundleSupportedPlatforms": [platform.name],
        "DTPlatformName": platform.sdk,
        "MinimumOSVersion": MINIMUM_OS,
        "UIDeviceFamily": [4],
        "WKApplication": true,
        "WKCompanionAppBundleIdentifier": phone.bundle_id,
        "WKRunsIndependentlyOfCompanionApp": independent,
    });
    publication::declare_languages(&mut info, phone);
    if let Ok(extra) =
        exact_apple_stamp::plist::swift_code_dict(&manifest.json, "watchos", "infoPlist")
    {
        if let Some(obj) = info.as_object_mut() {
            for (k, v) in extra {
                match (obj.get_mut(&k), v) {
                    (Some(Value::Array(dst)), Value::Array(src)) => {
                        for item in src {
                            if !dst.contains(&item) {
                                dst.push(item);
                            }
                        }
                    }
                    (_, v) => {
                        obj.insert(k, v);
                    }
                }
            }
        }
    }
    info
}

fn bundle_info(phone: &Path) -> Result<Value> {
    let path = phone.join("Info.plist").display().to_string();
    let read = strings(&["-convert", "json", "-o", "-", &path]);
    let plist: Value = serde_json::from_str(&run("/usr/bin/plutil", &read)?)?;
    Ok(plist)
}

pub(super) fn requirements(
    product: &Product,
    entry: &contract::WatchEntry,
    phone: &PlistOptions,
    manifest: &contract::Manifest,
    simulator: bool,
    entitlements: &mut exact_apple_stamp::plist::Entitlements,
) -> (Value, std::collections::BTreeSet<String>) {
    let platform = platform(simulator);
    let properties = product.properties(phone, &platform, manifest, Some(entry));
    apply_modules(&properties, entitlements);
    let mut grants = exact_apple_stamp::plist::derive_plan_grants(&product.plan);
    for grant in product.modules.grants() {
        if let exact_module_schema::GrantSpec::Capability { name } = grant {
            grants.insert(name.clone());
        }
    }
    (properties, grants)
}

pub(super) fn sign_modules(
    bundle: &Path,
    entitlements: &mut exact_apple_stamp::plist::Entitlements,
) -> Result<()> {
    if bundle.join("watch.plan").is_file() {
        apply_modules(&bundle_info(bundle)?, entitlements);
    }
    Ok(())
}

fn apply_modules(info: &Value, entitlements: &mut exact_apple_stamp::plist::Entitlements) {
    if let Some(environment) = info["ExactWatchAPNs"].as_str() {
        entitlements.enable_push(environment == "sandbox");
    }
    if info["ExactWatchAppleSignIn"] == true {
        entitlements.enable_apple_sign_in();
    }
    if info.get("NSHealthShareUsageDescription").is_some()
        || info.get("NSHealthUpdateUsageDescription").is_some()
    {
        entitlements.enable_device("device.health-read", None, false);
    }
}

/// What a built iPhone app gives its watch app: the names, the versions and the ID.
pub(crate) fn given(phone: &Path) -> Result<PlistOptions> {
    let plist = bundle_info(phone)?;
    let text = |key: &str| plist[key].as_str().map(str::to_owned);
    let need = |key: &str| text(key).ok_or_else(|| format!("the iPhone app has no {key}"));
    let mut given = PlistOptions::minimal(need("CFBundleIdentifier")?, need("CFBundleName")?);
    given.display_name = text("CFBundleDisplayName");
    given.executable_name = need("CFBundleExecutable")?;
    given.short_version = need("CFBundleShortVersionString")?;
    given.build_version = need("CFBundleVersion")?;
    Ok(given)
}

/// Refuse before the phone's link, which takes minutes.
pub(super) fn require_target(simulator: bool) -> Result<()> {
    let target = platform(simulator).target;
    let library = run(
        "rustc",
        &strings(&["--print", "target-libdir", "--target", target]),
    )?;
    reject_if!(!Path::new(library.trim()).is_dir() =>
        Failure::environment(format!("The watch app needs a Rust target. Run `rustup target add {target}`.")));
    Ok(())
}

fn session(platform: &Platform, product: &Product) -> Result<PathBuf> {
    let target = platform.target;
    let base = Path::new("target/skelios");
    let mut dir = String::from("target/skelios/rust-watch");
    if product.script.is_some() {
        dir += "-ibex";
    }
    if product.app_code {
        dir += "-app";
        dir += &product.services.folder_suffix();
    }
    if product.app_http {
        dir += "-http";
    }
    let mut args = rust_archive_in(target, &dir, "exact-apple-session");
    product.features(&mut args);
    args.push("--message-format=json-render-diagnostics".into());
    let mut cargo = catalogue::device_cargo(&root(), base, &mut args)?;
    cargo.env("WATCHOS_DEPLOYMENT_TARGET", MINIMUM_OS);
    core_product::run_archive(cargo, &args, "exact_apple_session")
}

/// Build the watch app into the phone's bundle, before the phone's signature seals it.
pub(super) fn package(
    ctx: &swift_link::SwiftLinkInputs<'_>,
    phone: &PlistOptions,
    entitlements: &exact_apple_stamp::plist::Entitlements,
) -> Result<()> {
    let_or_return!(Some(entry) = &ctx.own.watch => Ok(()));
    let watch = Watch {
        entry,
        product: &plan(ctx.app_dir, entry, ctx.options.development)?,
        phone,
        entitlements: Some(entitlements),
        simulator: ctx.options.simulator,
        release: !ctx.options.development,
        manifest: ctx.manifest,
        app_dir: Some(ctx.app_dir),
        artwork: true,
    };
    let bundle = ctx.bundle.join(path(ctx.bundle));
    let work = ctx.out.join("watch");
    watch.build(&bundle, &work, ctx.swift_cache_root)
}

pub(crate) struct Script {
    pub bytes: Vec<u8>,
    pub worker: bool,
}

fn script(
    app: &Path,
    plan: &exact_plan::Plan,
    manifest: &contract::Manifest,
    development: bool,
) -> std::result::Result<Script, String> {
    use exact_js_ts_build::{build_app, compile_to_ibc, BuildMode, BuildRequest, PublicEnv};
    let worker = manifest.placement("typescript", "watchos")? == "worker";
    let settings = manifest.app_settings(app)?;
    // The phone's entries can read the settings that this one does not.
    let names: Vec<_> = settings.keys().cloned().collect();
    let env = PublicEnv::for_app(settings, names);
    let mode = if development {
        BuildMode::Development {
            skip_typecheck: false,
        }
    } else {
        BuildMode::Release
    };
    let built = build_app(
        &BuildRequest {
            app_dir: app,
            entry_file: "watchos.ts",
            contract_dts: &contract::typescript(plan)?,
            expected_sources: &exact_core_plan::app_sources(plan),
            dep_root: None,
            grants: Default::default(),
            mode,
        },
        &env,
    )
    .map_err(|e| format!("watchos.ts: {e}"))?;
    if built.needs_capabilities_beyond_fetch() {
        return Err("watchos.ts supports local calls and exact:http. Move other host calls to app.ts and send their results through watch.sync.".into());
    }
    if let Some(lines) = built.fetch_grants() {
        if lines
            .iter()
            .any(|line| line.split_whitespace().next() != Some("net.fetch"))
        {
            return Err("watchos.ts cannot transfer files. Use an in-memory body or move the transfer to app.ts.".into());
        }
        if lines.is_empty() || exact_grants::GrantSet::parse(&lines.join("\n")).is_err() {
            return Err("For exact:http in watchos.ts, export const grants = \"net.fetch https://api.example.test\" with your server's origin.".into());
        }
    }
    // Stateless fetch waits for URLSession. Keep the watch session responsive.
    let worker = worker || built.fetch_grants().is_some();
    let bytes = compile_to_ibc(&built).map_err(|e| format!("watchos.ts: {e}"))?;
    Ok(Script { bytes, worker })
}

pub struct Product {
    pub(crate) script: Option<Script>,
    independent: bool,
    modules: modules::Modules,
    pub(crate) plan: exact_plan::Plan,
    pub(crate) app_code: bool,
    pub(crate) app_http: bool,
    pub(crate) services: exact_library_build::ServicesNeed,
}

impl Product {
    fn features(&self, args: &mut Vec<String>) {
        self.modules.features(args, &self.plan);
        if self.script.is_some() {
            args.extend(strings(&["--features", "exact-apple-session/ibex-carrier"]));
        }
        let mut flags = Vec::new();
        if self.app_code {
            flags.extend(["--cfg", "exact_app_library"]);
            for cfg in self.services.cfgs() {
                flags.extend(["--cfg", cfg]);
            }
        }
        if self.app_http {
            flags.extend(["--cfg", "exact_app_http"]);
        }
        if self.plan.root_settings_required() {
            flags.extend(["--cfg", "exact_root_settings"]);
        }
        if images::uses_images(&self.plan) {
            flags.extend(["--cfg", "exact_canvas_images", "--cfg", "exact_typography"]);
        }
        push_rustflags(args, &flags);
    }

    /// The C header of the driver, and the conditions that select its calls.
    fn declarations(&self, args: &mut Vec<String>) -> Result<String> {
        let mut header = fs::read_to_string(root().join("apple/include/Session.h"))?;
        header.push_str(native_views::calls::HEADER);
        if self.app_code || self.script.as_ref().is_some_and(|s| s.worker) {
            header.push_str(swift_hooks::row_raster::APP_WORKER_HEADER);
            args.extend(strings(&["-D", "WATCH_APP_CODE"]));
        }
        if let Some(script) = &self.script {
            args.extend(strings(&["-D", "WATCH_IBEX"]));
            if !script.worker {
                header.push_str(swift_hooks::row_raster::IBEX_CARRIER_C_HEADER);
                header.push_str("bool exact_ibex_carrier_pump_session(void *, void *);\n");
            }
        }
        Ok(header)
    }

    pub fn uses_purpose(&self, key: &str) -> bool {
        self.modules.purposes.contains_key(key)
    }

    pub(crate) fn provider_inputs(&self) -> impl Iterator<Item = &PathBuf> {
        self.modules.inputs()
    }

    pub(crate) fn simulator_info(
        &self,
        phone: &PlistOptions,
        manifest: &contract::Manifest,
    ) -> Value {
        self.properties(phone, &platform(true), manifest, None)
    }

    fn properties(
        &self,
        phone: &PlistOptions,
        platform: &Platform,
        manifest: &contract::Manifest,
        entry: Option<&contract::WatchEntry>,
    ) -> Value {
        let mut properties = info(phone, platform, self.independent, manifest);
        self.modules.properties(&mut properties);
        if let Some(entry) = entry.filter(|entry| entry.syncs()) {
            properties["ExactSend"] = json!(entry.watch_state);
            properties["ExactReceive"] = json!(entry.sync);
            properties["ExactApp"] = json!(self.plan.app_id);
        }
        properties
    }
}

/// The standalone build and the simulator host use the same watch admission.
pub fn compile(
    app: &Path,
    entry: &contract::WatchEntry,
    development: bool,
) -> std::result::Result<Product, Vec<contract::CompileError>> {
    let mut modules = modules::Modules::default();
    modules.development = development;
    let mut script_module = None;
    let mut app_code = false;
    let mut app_http = false;
    let mut services = exact_library_build::ServicesNeed::default();
    contract::watch::compile_with_providers(
        app,
        entry,
        |plan| {
            let manifest = contract::Manifest::read(app).map_err(|why| why.to_string())?;
            if app.join("watchos.ts").is_file() {
                let built = script(app, plan, &manifest, development).map_err(|why| {
                    match app_code::detect_all_for(app, app_code::Host::Watchos).as_deref() {
                        Ok([(lang, _), ..]) => format!(
                            "{why}\nWith a watchos.ts, the watch entry takes all its sources from it and none from {}.",
                            lang.file_name()
                        ),
                        _ => why,
                    }
                })?;
                app_http = http_links::app_http(Some(&built.bytes));
                script_module = Some(built);
                return Ok(());
            }
            let langs = app_code::detect_all_for(app, app_code::Host::Watchos)?;
            let Some(&(lang, _)) = langs.first() else {
                return Err(
                    "To answer locally on Apple Watch, export the watch sources from watchos.ts or compiled app code (app.rs, app.c, app.cpp, app.zig, app.lsr, app.blood, app.swift, or app.kt)."
                        .into(),
                );
            };
            let file = lang.file_name();
            exact_library_build::grants(&manifest.json)?;
            exact_library_build::check_service_grants(
                app,
                &manifest.json,
                app_code::Host::Watchos,
            )?;
            let needed = exact_core_plan::app_sources(plan);
            let exported: Vec<String> = app_code::check_all_sources(app, app_code::Host::Watchos, &needed)?
                .into_iter()
                .flat_map(|(_, srcs)| srcs)
                .collect();
            if let Some(missing) = needed.iter().find(|name| !exported.contains(name)) {
                return Err(format!(
                    "The watch entry cannot run app.ts to answer `{missing}`. Export `{missing}` from {file}."
                ));
            }
            app_code = true;
            app_http = app_code::sends(&manifest.json);
            services = exact_library_build::services_need(app, &manifest.json, app_code::Host::Watchos);
            // With no provider, the carrier answers package calls with E_UNSUPPORTED.
            services.packages &= !plan.modules.is_empty();
            Ok(())
        },
        |plan, id| modules.select(app, plan, id),
    )
    .map(|(plan, _)| Product {
        script: script_module,
        independent: entry.independent,
        plan,
        app_code,
        app_http,
        services,
        modules,
    })
}

pub(crate) fn plan(app: &Path, entry: &contract::WatchEntry, development: bool) -> Result<Product> {
    compile(app, entry, development)
        .map_err(|errors| Failure::check(contract::format_compile_errors(&errors)))
}

/// Build the watch app of an iPhone app on a simulator that does not carry it.
pub(crate) fn for_host(
    app: Option<&Path>,
    manifest: &contract::Manifest,
    entry: &contract::WatchEntry,
    product: &Product,
    phone: &PlistOptions,
    out: &Path,
) -> Result<PathBuf> {
    require_target(true)?;
    let out = std::path::absolute(out)?;
    let watch = Watch {
        entry,
        product,
        phone,
        entitlements: None,
        simulator: true,
        release: false,
        manifest,
        app_dir: app,
        artwork: false,
    };
    let bundle = out.join("Watch.app");
    if bundle.exists() {
        fs::remove_dir_all(&bundle)?;
    }
    watch.build(&bundle, &out.join("work"), &out)?;
    Ok(bundle)
}

struct Watch<'a> {
    entry: &'a contract::WatchEntry,
    product: &'a Product,
    phone: &'a PlistOptions,
    entitlements: Option<&'a exact_apple_stamp::plist::Entitlements>,
    simulator: bool,
    release: bool,
    manifest: &'a contract::Manifest,
    app_dir: Option<&'a Path>,
    artwork: bool,
}

fn compile_icon(
    app: &Path,
    manifest: &contract::Manifest,
    platform: &Platform,
    bundle: &Path,
    properties: &mut Value,
) -> Result<()> {
    let mut options = PlistOptions {
        minimum_os: MINIMUM_OS.into(),
        device_family: vec![4],
        ..Default::default()
    };
    fs::create_dir_all(bundle)?;
    module_pack::compile_icon(manifest, app, platform.sdk, bundle, &mut options, false)?;
    if let Some(name) = options.asset_icon {
        properties["CFBundleIcons"] = json!({"CFBundlePrimaryIcon": {"CFBundleIconName": name}});
    }
    Ok(())
}

impl Watch<'_> {
    /// The release app and the simulator suite use the same SDK, providers and service hooks.
    fn driver_sources(
        &self,
        work: &Path,
        swift_cache_root: &Path,
        platform: &Platform,
    ) -> Result<(Vec<String>, String, String)> {
        let product = self.product;
        let entry = self.entry;
        let Product { plan, modules, .. } = product;
        let images = images::uses_images(plan);
        let (header, swift) = scene_headers(false, false, false, images, images, false);
        fs::write(work.join("Scene.h"), header)?;
        let scene = work.join("Scene.swift");
        fs::write(&scene, swift)?;

        let sdk = sdk_tool(
            "xcrun",
            &strings(&["--sdk", platform.sdk, "--show-sdk-path"]),
        )?;
        let triple = format!("arm64-apple-watchos{MINIMUM_OS}{}", platform.suffix);

        let mut args = strings(&["--sdk", platform.sdk]);
        args.extend(swift_link::optimized_module(
            "ExactWatch",
            "5",
            &sdk,
            &triple,
        ));
        modules.link(work, swift_cache_root, &sdk, &triple, &mut args)?;
        let header = work.join("Watch.h");
        let mut declarations = product.declarations(&mut args)?;
        let services = product.services;
        let app_services = product.app_code && services.any();
        let mut links = String::new();
        if product.app_code {
            declarations.push_str(app_code::HEADER);
            if product.app_http {
                declarations.push_str(http_links::LIBRARY_HTTP_HEADER);
            }
            if services.sockets {
                declarations.push_str(http_links::LIBRARY_SOCKETS_HEADER);
                args.extend(strings(&["-D", "WATCH_APP_SOCKETS"]));
            }
            if services.streams {
                declarations.push_str(http_links::library_streams_header(false));
                args.extend(strings(&["-D", "WATCH_APP_STREAMS"]));
            }
            if services.transfers {
                declarations.push_str(http_links::LIBRARY_TRANSFER_WAKE_HEADER);
                args.extend(strings(&["-D", "WATCH_APP_TRANSFERS"]));
                links.push_str(http_links::LIBRARY_TRANSFER_EVENTS);
                links.push_str(
                    "func loadAppCodeLibraries() -> UnsafeRawPointer? { exact_app_libraries() }\n",
                );
            } else if product.app_http {
                links.push_str(http_links::LIBRARY_TRANSFERS_STUB);
            }
            if app_services {
                declarations.push_str(http_links::LIBRARY_SERVICES_HEADER);
            }
        }
        if product.app_http && product.script.is_some() {
            declarations.push_str(http_links::APP_HTTP_HEADER);
            let links = work.join("Links.swift");
            fs::write(
                &links,
                [
                    http_links::http_reader_link(false),
                    http_links::APP_UPLOAD_STUB,
                    http_links::APP_DOWNLOAD_STUB,
                ]
                .concat(),
            )?;
            args.push(links.display().to_string());
            args.push(
                root()
                    .join("apple/native-views/HttpSender.swift")
                    .display()
                    .to_string(),
            );
        }
        fs::write(&header, declarations)?;
        let mut sources = vec!["WatchDriver"];
        if images {
            args.extend(strings(&["-D", "WATCH_IMAGES"]));
        }
        if product.app_http {
            args.extend(strings(&["-D", "WATCH_APP_HTTP"]));
        }
        if app_services {
            args.extend(strings(&["-D", "WATCH_APP_SERVICES"]));
            if product.services.background {
                args.extend(strings(&["-D", "WATCH_APP_BACKGROUND"]));
                let run = http_links::emit_library_background_run_call(
                    product.app_http,
                    services.sockets,
                    "p, pLen, libs, n, nLen, a, aLen, 15_000, cancel.pointer, folders, nil, 0",
                    "nil, nil",
                );
                links.push_str(&format!(
                    r#"
func runWatchBackground(
  _ p: UnsafePointer<UInt8>?, _ pLen: Int, _ libs: UnsafeRawPointer?,
  _ n: UnsafePointer<UInt8>?, _ nLen: Int, _ a: UnsafePointer<UInt8>?, _ aLen: Int,
  _ cancel: ExactBgCancel
) -> Int32 {{
  {run}
}}
"#
                ));
            }
        }
        if entry.syncs() {
            args.extend(strings(&["-D", "WATCH_SYNC"]));
            sources.push("PhoneLink");
        }
        args.extend([
            "-I".into(),
            work.display().to_string(),
            "-import-objc-header".into(),
            header.display().to_string(),
            scene.display().to_string(),
        ]);
        args.extend(sources.iter().map(|name| {
            let file = root().join(format!("apple/watch/{name}.swift"));
            file.display().to_string()
        }));
        if !links.is_empty() {
            let file = work.join("LibraryLinks.swift");
            fs::write(&file, links)?;
            args.push(file.display().to_string());
        }
        for (enabled, source) in [
            (
                product.app_code && product.app_http,
                "transport/RequestProof",
            ),
            (
                product.app_code && product.app_http,
                "native-views/LibraryHttp",
            ),
            (services.transfers, "native-views/LibraryHttpTransfers"),
            (services.sockets, "native-views/LibrarySockets"),
            (app_services, "native-views/LibraryServices"),
        ] {
            if enabled {
                args.push(
                    root()
                        .join(format!("apple/{source}.swift"))
                        .display()
                        .to_string(),
                );
            }
        }
        Ok((args, sdk, triple))
    }

    fn build(&self, bundle: &Path, work: &Path, swift_cache_root: &Path) -> Result<()> {
        let Self {
            entry,
            product,
            phone,
            ..
        } = self;
        exact_apple_stamp::plist::swift_code_dict(&self.manifest.json, "watchos", "infoPlist")
            .map_err(Failure::check)?;
        exact_apple_stamp::plist::swift_code_dict(&self.manifest.json, "watchos", "entitlements")
            .map_err(Failure::check)?;
        let platform = platform(self.simulator);
        let Product { plan, modules, .. } = product;
        let archive = session(&platform, product)?;
        let mut properties = product.properties(phone, &platform, self.manifest, Some(entry));
        if let Some(app) = self.app_dir.filter(|_| self.artwork) {
            compile_icon(app, self.manifest, &platform, bundle, &mut properties)?;
        }
        publication::prepare_extension(bundle, &properties)?;
        fs::write(bundle.join("watch.plan"), plan.encode())?;
        if product.app_code && product.services.files {
            if let Some(app_dir) = self.app_dir {
                let assets_src = app_dir.join("assets");
                if assets_src.is_dir() {
                    copy_dir_all(&assets_src, &bundle.join("assets"))?;
                }
            }
        }
        if let Some(script) = &product.script {
            fs::write(bundle.join("watch.ibc"), &script.bytes)?;
        }
        fs::create_dir_all(work)?;
        let has_watch_widgets = self
            .app_dir
            .filter(|dir| dir.join("app.contract").is_file())
            .is_some()
            && widgets::declared::watch_manifest(self.manifest).is_some();
        let watch_widgets_need_code = if has_watch_widgets {
            let app_dir = self.app_dir.unwrap();
            let filtered = widgets::declared::watch_manifest(self.manifest).unwrap();
            let entries = widgets::declared::entries(app_dir, &filtered)?;
            !widgets::declared::library_refreshes(app_dir, &entries, app_code::Host::Watchos)?
                .is_empty()
        } else {
            false
        };
        let app_code_built = if product.app_code || watch_widgets_need_code {
            let app_dir = self
                .app_dir
                .ok_or("compiled app code on watchOS needs the app directory")?;
            let code = app_code::Build {
                app: app_dir,
                manifest: &self.manifest.json,
                work: work.join("app-code"),
                target: platform.target,
                minimum: MINIMUM_OS,
                plan: Some(plan),
            };
            Some(
                code.objects_with_flags(self.release)
                    .map_err(Failure::check)?,
            )
        } else {
            None
        };
        let executable = bundle.join(&phone.executable_name);
        let (mut args, sdk, triple) = self.driver_sources(work, swift_cache_root, &platform)?;
        args.push(
            root()
                .join("apple/watch/WatchApp.swift")
                .display()
                .to_string(),
        );
        args.push(archive.display().to_string());
        if product.app_code {
            if let Some((objects, flags)) = &app_code_built {
                args.extend(objects.iter().map(|path| path.display().to_string()));
                args.extend(flags.iter().cloned());
            }
        }
        args.extend([
            "-Xlinker".into(),
            "-dead_strip".into(),
            "-o".into(),
            executable.display().to_string(),
        ]);
        let default_entitlements = exact_apple_stamp::plist::Entitlements::new(
            self.manifest,
            &phone.bundle_id,
            if self.simulator {
                exact_apple_stamp::SdkTarget::Simulator
            } else {
                exact_apple_stamp::SdkTarget::Device
            },
            false,
            false,
            false,
        );
        let phone_entitlements = self.entitlements.unwrap_or(&default_entitlements);
        let sections = if self.simulator {
            let empty_manifest = contract::Manifest::default();
            let mut watch = exact_apple_stamp::plist::Entitlements::new(
                &empty_manifest,
                &phone.bundle_id,
                exact_apple_stamp::SdkTarget::Simulator,
                false,
                false,
                false,
            )
            .watch_app(self.manifest);
            if product.services.secrets {
                let own = watch.application_identifier.clone();
                if !watch.keychain_access_groups.contains(&own) {
                    watch.keychain_access_groups.push(own);
                }
            }
            sign_modules(bundle, &mut watch)?;
            // Keep the linker's input files outside the signed phone bundle.
            if !modules.purposes.is_empty()
                || exact_module_schema::local::uses_sign_in(&product.plan, "apple")
                || !watch.devices.is_empty()
                || !watch.application_groups.is_empty()
                || !watch.associated_domains.is_empty()
                || !watch.keychain_access_groups.is_empty()
                || watch.aps_environment.is_some()
            {
                Some(swift_link::entitle_simulator(
                    &mut args,
                    &work.join("Watch.app"),
                    true,
                    &watch,
                )?)
            } else {
                None
            }
        } else {
            None
        };
        run_swift(&args, swift_cache_root)?;
        if let Some(sections) = sections {
            sections.remove()?;
        }
        if has_watch_widgets {
            widgets::declared::package_watch(
                self.app_dir.unwrap(),
                self.manifest,
                bundle,
                phone,
                phone_entitlements,
                self.simulator,
                platform.sdk,
                platform.name,
                &sdk,
                &triple,
                MINIMUM_OS,
                work,
                swift_cache_root,
                app_code_built
                    .as_ref()
                    .map(|(objects, flags)| (objects.as_slice(), flags.as_slice())),
            )?;
        }
        publication::finish_extension(bundle, &executable, self.simulator)
    }
}

fn copy_dir_all(src: &Path, dst: &Path) -> Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let dest_path = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_all(&entry.path(), &dest_path)?;
        } else {
            fs::copy(entry.path(), dest_path)?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "watch_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "watch_langs_tests.rs"]
mod langs_tests;

#[cfg(test)]
#[path = "watch_services_tests.rs"]
mod services_tests;
