//! The commands of `exact-android-tool`, which the Android build script runs.
use crate::{
    self as host, build, build_game, build_rust_modules, parse_verify_hybrid_args, preflight,
    read_plan, stage_assets, stage_delivery, surfaces, verify_hybrid_apk, Baker, Product, Result,
};
use std::ffi::OsString;
use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "use exact-android-tool preflight, exact-android-tool hybrid-manifest <app-dir> <apk|play>, exact-android-tool stage-icon <app-dir> <res-dir> [play], exact-android-tool record-icons <app-dir> <apk|play>, exact-android-tool package-hybrid <stage> <app-dir> (Windows), exact-android-tool build <hello|reference> <build-directory>, exact-android-tool game <build-directory>, exact-android-tool gen-world-table <app-dir> <plan-file> <out-dir>, exact-android-tool app-code-info <app-dir> <plan-file> <has-collection> <has-pack>, exact-android-tool build-app-code <app-dir> <work-dir> <target> <api-level> <dev|release> <out-so>, exact-android-tool merge-kotlin-aars <kotlin-work> <nv-src> <stage> <base-manifest> <package> <api-level> <abis> <lib-secrets> <lib-bg> <kotlin-stdlib> [<app-dir>], exact-android-tool ibex-links <bytecode>, exact-android-tool ibex-features <bytecode> [<app-dir> <profile>], exact-android-tool bake-surfaces <app-dir> <plan-file> <table-dir> <target-dir>, exact-android-tool event-streams <plan-file> <app-dir>, exact-android-tool gen-launch-exls <plan-file> <out-file> [<event-streams>], exact-android-tool bake-vectors <plan-file> <out-file>, exact-android-tool stage-native-views <plan-file> <app-dir> <out-dir> [<bytecode>] [--dependencies <stage> <work> <profile>] [--offline] [--allow-cleartext], exact-android-tool build-queries <app-dir> <stage> <target-dir> <profile> [--features name]..., exact-android-tool build-rust-modules <plan-file> <app-dir> <cache-dir> <out-dir>, exact-android-tool stage-assets <app-dir> <assets-dir>, exact-android-tool stage-widgets <app-dir> <plan-file> <out-dir> <reason to leave them out, or \"\">, exact-android-tool stage-delivery <app-dir> <stage> <facts-file> <module-sources-dir>, exact-android-tool check-hybrid-entries <apk> | --play-input <stage>, or exact-android-tool verify-hybrid <apk> [--host-dev] [--app-dir <dir>] [--package <pkg>] [--expect-world <name> | --no-world] [--expect-native-views | --no-native-views] [--unstripped-android <so>] [--unstripped-surface <so>] [--allow-cleartext] [--expect-dynamic-colours] [--expect-delivery] [--expect-app-code-dev]";

pub(crate) fn shares_streams(plan: &exact_plan::Plan) -> bool {
    use exact_module_schema::local::{device, provider_interface};
    plan.modules.iter().any(|module| {
        // Android answers exit history once. Only Apple follows later reports.
        exact_core_plan::shares_stream(plan, module)
            && !(provider_interface(plan.str(module.package)) == device::PACKAGE_ID
                && plan.str(module.declared) == device::EXIT_REASONS)
    })
}

/// The bundler tells the calls of the actor from those of other sources, except in a build with a
/// source map. There the reply pump, which the bundle exports if any source calls, stands for both.
/// Kotlin providers alone say nothing, because Contract can call them too.
fn actor_calls_modules(plan: &Path) -> Result<bool> {
    #[derive(serde::Deserialize)]
    struct Bundle {
        actor_modules: Option<bool>,
        exports: Vec<String>,
    }
    let path = plan.with_file_name("app.bundle.json");
    let bytes = std::fs::read(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let bundle: Bundle =
        serde_json::from_slice(&bytes).map_err(|e| format!("read {}: {e}", path.display()))?;
    let pump = || bundle.exports.iter().any(|name| name == "__exactLocalPump");
    Ok(bundle.actor_modules.unwrap_or_else(pump))
}

fn command(args: Vec<OsString>) -> Result<()> {
    match args.as_slice() {
        [command] if command == "preflight" => {
            preflight()?;
            println!("Android preflight passed");
        }
        [command, directory] if command == "game" => {
            let directory = Path::new(directory);
            let sizes = build_game(directory)?;
            println!("{} {sizes:?}", directory.join("game.apk").display());
        }
        [command, product, directory] if command == "build" => {
            let product = match product.to_str() {
                Some("hello") => Product::Hello,
                Some("reference") => Product::Reference,
                _ => return Err(format!("unsupported Android product {product:?}; {USAGE}")),
            };
            let directory = Path::new(directory);
            let sizes = build(product, directory, &[])?;
            println!("{} {sizes:?}", directory.join(product.apk_name()).display());
        }
        [command, app, mode] if command == "hybrid-manifest" => {
            let play = match mode.to_str() {
                Some("apk") => false,
                Some("play") => true,
                _ => return Err(USAGE.into()),
            };
            println!("{}", host::hybrid_settings(Path::new(app), play)?);
        }
        [command, app, res] if command == "stage-icon" => {
            host::stage_icon(Path::new(app), Path::new(res))?;
        }
        [command, app, res, mode] if command == "stage-icon" && mode == "play" => {
            host::hybrid_verify::stage_play_icons(Path::new(app), Path::new(res))?;
        }
        [command, app, mode] if command == "record-icons" && (mode == "apk" || mode == "play") => {
            host::record_icons(Path::new(app), mode == "play")?;
        }
        [command, app_dir, plan, out_dir] if command == "gen-world-table" => {
            // Only a declared world or surface needs the game workspace.
            let workspace = contract::root::checkout();
            let [app_dir, plan, out_dir] = [app_dir, plan, out_dir].map(Path::new);
            println!("uniform={}", u8::from(host::draws_uniformly(app_dir)?));
            let plan = read_plan(plan)?;
            if surfaces::generate_from_plan(&workspace, app_dir, &plan, out_dir)? {
                println!("surfaces=1");
                if surfaces::only_shaders(app_dir)? {
                    println!("vulkan_optional=1");
                }
                return Ok(());
            }
            let models = crate::world_table::sends_models(&plan)?;
            match crate::world_table::generate(&workspace, app_dir, out_dir, models)? {
                Some(gen) => {
                    let mode = match gen.baker {
                        Baker::Shaders => "shaders",
                        Baker::Assets => "assets",
                        Baker::Standalone => "standalone",
                    };
                    if gen.spec.gles_fallback {
                        println!("vulkan_optional=1");
                    }
                    println!("world_models={}", u8::from(models));
                    println!("world_baker={mode}");
                    println!(
                        "world_manifest={}",
                        gen.package_dir.join("Cargo.toml").display()
                    );
                    println!("world_package={}", gen.spec.package);
                    println!("world_stem={}", gen.spec.stem);
                    println!("world_multi_touch={}", u8::from(gen.spec.multi_touch));
                    println!("manifest={}", gen.manifest.display());
                }
                None => {
                    println!("world_none=1");
                }
            }
        }
        [command, app_dir, plan, table, built] if command == "bake-surfaces" => {
            let workspace = contract::root::checkout();
            let [app_dir, plan, table, built] = [app_dir, plan, table, built].map(Path::new);
            println!(
                "{}",
                surfaces::bake(&workspace, app_dir, plan, table, built)?
            );
        }
        [command, app_dir, plan_file, collection, pack] if command == "app-code-info" => {
            let plan = read_plan(Path::new(plan_file))?;
            let info =
                host::app_code::info(Path::new(app_dir), &plan, collection == "1", pack == "1")?;
            println!("has_app_code={}", u8::from(info.has_app_code));
            println!("is_kotlin={}", u8::from(info.is_kotlin));
            println!("needs_ts={}", u8::from(info.needs_ts));
            println!("sends_http={}", u8::from(info.sends_http));
            println!("plain_http={}", u8::from(info.plain_http));
            println!("uses_timers={}", u8::from(info.services.timers));
            println!("uses_life={}", u8::from(info.services.life));
            println!("keeps_secrets={}", u8::from(info.services.secrets));
            println!("uses_files={}", u8::from(info.services.files));
            println!("has_background={}", u8::from(info.services.background));
            println!("uses_packages={}", u8::from(info.services.packages));
            println!("uses_platform={}", u8::from(info.services.platform));
            println!("uses_streams={}", u8::from(info.services.streams));
            println!("uses_refresh={}", u8::from(info.services.refresh));
            println!("uses_sockets={}", u8::from(info.services.sockets));
            println!("uses_transfers={}", u8::from(info.services.transfers));
        }
        [command, app_dir, work_dir, target, api_level, mode, out_so, rest @ ..]
            if command == "build-app-code" =>
        {
            let unstripped = match rest {
                [] => None,
                [flag, path] if flag == "--unstripped" => Some(Path::new(path)),
                _ => return Err(USAGE.into()),
            };
            let target = target.to_str().ok_or(USAGE)?;
            let api_level: u32 = api_level
                .to_str()
                .ok_or(USAGE)?
                .parse()
                .map_err(|_| USAGE)?;
            let release = match mode.to_str() {
                Some("dev") => false,
                Some("release") => true,
                _ => return Err(USAGE.into()),
            };
            host::app_code::build_unstripped(
                Path::new(app_dir),
                Path::new(work_dir),
                target,
                api_level,
                release,
                Path::new(out_so),
                unstripped,
            )?;
        }
        [command, kotlin_work, nv_src, stage, base_manifest, package, api_level, abis, lib_secrets, lib_bg, kotlin_stdlib, rest @ ..]
            if command == "merge-kotlin-aars" && rest.len() <= 1 =>
        {
            let package = package.to_str().ok_or(USAGE)?;
            let api_level: u32 = api_level
                .to_str()
                .ok_or(USAGE)?
                .parse()
                .map_err(|_| USAGE)?;
            let abis = abis.to_str().ok_or(USAGE)?;
            host::app_code_aars::merge_kotlin_aars(&host::app_code_aars::MergeArgs {
                app_dir: rest.first().map(Path::new),
                kotlin_work: Path::new(kotlin_work),
                nv_src: Path::new(nv_src),
                stage: Path::new(stage),
                base_manifest: Path::new(base_manifest),
                package,
                api_level,
                abis,
                lib_secrets: lib_secrets == "1",
                lib_bg: lib_bg == "1",
                kotlin_stdlib: Path::new(kotlin_stdlib),
            })?;
        }
        [command, file] if command == "ibex-links" => {
            let ibc = std::fs::read(file)
                .map_err(|e| format!("read {}: {e}", Path::new(file).display()))?;
            print!("{}", exact_js_ibex::links::for_module(&ibc));
        }
        [command, file, app @ ..] if command == "ibex-features" && matches!(app.len(), 0 | 2) => {
            let ibc = std::fs::read(file)
                .map_err(|e| format!("read {}: {e}", Path::new(file).display()))?;
            let requests = exact_js_ibex::fetch_grants(&ibc).map_err(|e| e.to_string())?;
            println!("app_http={}", u8::from(!requests.is_empty()));
            // The TypeScript build keeps an `fs.read` line only for a bundle that sends a file, and
            // an `fs.write` line only for one that saves a reply in a file.
            let grants = |line: &str| requests.iter().any(|granted| granted.starts_with(line));
            println!("app_upload={}", u8::from(grants("fs.read ")));
            println!("app_download={}", u8::from(grants("fs.write ")));
            let kept = exact_js_ibex::secret_grants(&ibc).map_err(|e| e.to_string())?;
            // The Keystore store applies no presence policy yet (LLP 1172.009.000 D5). The
            // Contract build refuses one in `app.ts`; this holds a precompiled module to it too.
            if let Some((name, policy)) = kept.iter().find_map(|line| {
                let mut words = line.split_whitespace().skip(1);
                Some((words.next()?, words.next()?))
            }) {
                return Err(format!(
                    "android cannot apply the `{policy}` policy of `{name}` yet. Remove the \
                     policy from its `secret.keep` grant."
                ));
            }
            if let Some(app) = app.first().filter(|_| !kept.is_empty()) {
                let manifest = contract::Manifest::read(Path::new(app))?;
                host::check_secret_owner(Some(&manifest.json))?;
            }
            println!("app_secrets={}", u8::from(!kept.is_empty()));
            let has_direct = exact_js_ibex::has_direct_trailer(&ibc).map_err(|e| e.to_string())?;
            println!("app_direct={}", u8::from(has_direct));
            let streams = exact_js_ibex::IbexAppCarrier::reads_local_streams(&ibc);
            println!("module_streams={}", u8::from(streams));
            let sockets = match app {
                [app, profile] => {
                    host::data_actor::admit(Path::new(app), &ibc, profile == "host-dev")?
                }
                _ => false,
            };
            println!("actor_sockets={}", u8::from(sockets));
        }
        [command, plan_file, app] if command == "event-streams" => {
            let plan = read_plan(Path::new(plan_file))?;
            let manifest = contract::Manifest::read(Path::new(app))?;
            print!("{}", manifest.android_streams(&plan, true)?);
        }
        [command, plan_file, out_file, streams @ ..]
            if command == "gen-launch-exls" && streams.len() <= 1 =>
        {
            let streams = streams.first().map(|s| s.to_string_lossy());
            let plan = std::fs::read(plan_file)
                .map_err(|e| format!("read plan {}: {e}", Path::new(plan_file).display()))?;
            if let Some(exls) =
                exact_loader::exls::encode_without(&plan, streams.as_deref().unwrap_or_default())
            {
                std::fs::write(out_file, &exls)
                    .map_err(|e| format!("write exls {}: {e}", Path::new(out_file).display()))?;
                println!("exls_bytes={}", exls.len());
            } else {
                println!("exls_none=1");
            }
        }
        [command, plan_file, out_file] if command == "bake-vectors" => {
            let plan = read_plan(Path::new(plan_file))?;
            let baked = exact_vector::bake_android(&plan)
                .map_err(|e| format!("bake vectors {}: {e}", Path::new(plan_file).display()))?;
            std::fs::write(out_file, &baked)
                .map_err(|e| format!("write vectors {}: {e}", Path::new(out_file).display()))?;
            println!("vectors_bytes={}", baked.len());
        }
        [command, plan_file, app_dir, out_dir, module @ ..] if command == "stage-native-views" => {
            let plan = read_plan(Path::new(plan_file))?;
            let mut rest = module;
            let allow_cleartext = rest.last().is_some_and(|arg| arg == "--allow-cleartext");
            if allow_cleartext {
                rest = &rest[..rest.len() - 1];
            }
            let offline = rest.last().is_some_and(|arg| arg == "--offline");
            if offline {
                rest = &rest[..rest.len() - 1];
            }
            if let [args @ .., flag, stage, work, profile] = rest {
                if flag == "--dependencies" {
                    exact_library_build::stage_android_dependencies(
                        Path::new(app_dir),
                        Path::new(stage),
                        Path::new(work),
                        &host::app_code_aars::java_bin("jar"),
                        profile != "host-dev",
                    )?;
                    rest = args;
                }
            }
            if rest.len() > 1 {
                return Err(USAGE.into());
            }
            let module = rest.first().map(|file| {
                std::fs::read(file).map_err(|e| format!("read {}: {e}", Path::new(file).display()))
            });
            let (count, min_sdk) = host::native_views::stage_or_check_with_cleartext(
                &plan,
                Path::new(app_dir),
                Some(Path::new(out_dir)),
                module.transpose()?.as_deref(),
                offline,
                allow_cleartext,
            )?;
            println!("staged_native_views={count}");
            println!("min_sdk={min_sdk}");
            let flag = |name: &str, value: bool| println!("{name}={}", u8::from(value));
            let has_app_sources = exact_core_plan::has_app_sources(&plan);
            if has_app_sources {
                let app = Path::new(app_dir);
                let manifest = host::hybrid_verify::app_manifest(app)?;
                if let Some(query) = host::queries::select(app, &manifest, &plan, true, false)? {
                    flag("app_secrets", query.keeps_secrets());
                    flag("query_files", query.keeps_files());
                    flag("rust_queries", true);
                }
            }
            flag("single_line_inputs", host::uses_single_line_inputs(&plan));
            let limited = exact_core_plan::native_tables::uses_field_length(&plan);
            flag("field_length", limited);
            flag("keyboard", host::uses_ime(&plan));
            flag("surface_keyboard", host::plan::surface_keyboard(&plan));
            flag("child_order", host::needs_child_order(&plan));
            flag("image_data", contract::uses_image_data(&plan));
            flag("material_backdrop", host::needs_material_backdrop(&plan));
            flag("gestures", host::needs_gestures(&plan));
            flag("bound_shapes", exact_vector::lower::binds_shapes(&plan));
            flag(
                "bound_dashes",
                exact_vector::has_live_dashes(&plan, exact_vector::Catalogue::Android),
            );
            flag(
                "vector_loops",
                exact_vector::has_loops(&plan, exact_vector::Catalogue::Android),
            );
            flag("bound_outlines", exact_vector::lower::binds_outlines(&plan));
            flag(
                "tap_positions",
                plan.uses_tap_positions()
                    || plan.reads_mouse_record()
                    || exact_core_link::plan_uses_context_menus(&plan)
                    || exact_core_link::android_pointer_events(&plan)
                    || exact_core_plan::pinches(&plan),
            );
            flag("text_root", host::is_fixed_text(&plan));
            flag("viewport_scheme", host::reads_viewport_scheme(&plan));
            flag("offset_wake", host::reads_utc_offset(&plan));
            flag(
                "chosen_hours",
                exact_core_link::plan_uses_format_hours(&plan),
            );
            flag("lossless_changes", exact_core_plan::lossless_changes(&plan));
            flag("shared_streams", shares_streams(&plan));
            let manifest = host::hybrid_verify::app_manifest(Path::new(app_dir))?;
            let sources = manifest.data_actor();
            flag("has_data_actor", !sources.is_empty());
            if !sources.is_empty() {
                println!("actor_sources={}", sources.join(","));
                flag(
                    "actor_modules",
                    has_app_sources && actor_calls_modules(Path::new(plan_file))?,
                );
            }
        }
        [command, app, stage, target, profile, features @ ..] if command == "build-queries" => {
            host::queries::build(
                Path::new(app),
                Path::new(stage),
                Path::new(target),
                profile.to_str().ok_or(USAGE)?,
                features,
            )?;
        }
        [command, plan_file, app_dir, cache, out_dir] if command == "build-rust-modules" => {
            let plan = read_plan(Path::new(plan_file))?;
            let path = |arg| Path::new(arg);
            build_rust_modules(&plan, path(app_dir), path(cache), path(out_dir))?;
        }
        [command, app, stage] if command == "stage-assets" => {
            stage_assets(Path::new(app), Path::new(stage))?;
        }
        [command, app, plan, out, no_widgets] if command == "stage-widgets" => {
            let app = Path::new(app);
            let plan = read_plan(Path::new(plan))?;
            let no_widgets = no_widgets.to_str().ok_or(USAGE)?;
            let staged = if no_widgets.is_empty() {
                host::stage_widgets(app, &plan, Path::new(out))?
            } else {
                if host::leaves_out_widgets(app, &plan, no_widgets)? {
                    eprintln!(
                        "warning: This APK leaves out the `widgets` of app.json: {no_widgets}."
                    );
                }
                host::Staged::default()
            };
            println!(
                "has_widgets={} widget_pictures={} widget_choices={} widget_painters='{}'",
                u8::from(staged.widgets > 0),
                u8::from(staged.pictures),
                u8::from(staged.choices),
                staged.painters.join(" ")
            );
        }
        [command, app, stage, facts, modules] if command == "stage-delivery" => {
            let path = |arg| Path::new(arg);
            stage_delivery(path(app), path(stage), path(facts), path(modules))?;
        }
        #[cfg(windows)]
        [command, stage, app] if command == "package-hybrid" => {
            let stage = Path::new(stage);
            let sizes = host::package_hybrid(stage, Path::new(app))?;
            println!("{} {sizes:?}", stage.join("signed.apk").display());
        }
        [command, flag, stage] if command == "check-hybrid-entries" && flag == "--play-input" => {
            host::check_play_input(Path::new(stage))?;
        }
        [command, apk] if command == "check-hybrid-entries" => {
            host::check_hybrid_entries(Path::new(apk))?;
        }
        [command, rest @ ..] if command == "verify-hybrid" => {
            let opts = parse_verify_hybrid_args(rest, USAGE)?;
            let sizes = verify_hybrid_apk(&opts)?;
            println!("{} {sizes:?}", opts.apk.display());
        }
        _ => return Err(format!("unsupported Android arguments {args:?}; {USAGE}")),
    }
    Ok(())
}

/// Runs the command that the program's arguments name after the first `skip` of them.
pub fn run(skip: usize) -> ExitCode {
    let Err(error) = command(std::env::args_os().skip(skip).collect()) else {
        return ExitCode::SUCCESS;
    };
    eprintln!("exact-android-tool: {error}");
    ExitCode::FAILURE
}
