//! Portable checkout-free unsigned iOS development-host stamper (`LLP 1242` D3, D6).

use crate::classify::{compile_selection, ClassifyRequest, DevelopmentHost, PlanClassification};
use crate::fs_confined::{
    copy_dir_confined, dir_bytes, join_confined, read_no_follow, write_file_mode,
};
use crate::host_manifest::{HostPackManifest, HostPartPin};
use crate::plist::{render_info_plist, sanitize_bundle_stem, BundleOverrides};
pub use crate::publication::Staged;
use crate::{SdkTarget, StampError, StepEvent};
use exact_session_host::{BuildPublication, BuildRecord, BuildStatus, BuildStep};
use exact_toolchain_api::{HostEnvironment, Target};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

pub const WIDGET_EXTENSION: &str = "PlugIns/ExactWidgets.appex";
pub const WIDGET_ENTITLEMENTS: &str = "widgets-entitlements.plist";

pub struct StampRequest<'a> {
    pub app_dir: &'a Path,
    pub host_pack_dir: &'a Path,
    pub out_dir: &'a Path,
    pub sdk: SdkTarget,
    pub host_target: Target,
    pub host_env: HostEnvironment,
    pub expected_commit: Option<&'a str>,
    pub allow_unpinned_host_pack: bool,
    pub bundle_id_override: Option<&'a str>,
    pub version_override: Option<&'a str>,
    pub build_number_override: Option<&'a str>,
    pub part_pin: Option<&'a HostPartPin>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CohortStamp {
    pub flavor: String,
    pub distributable: bool,
    pub bundle_id: String,
    pub version: String,
    pub build_number: String,
    pub sdk: SdkTarget,
    pub host_id: String,
    pub engine: String,
    pub style_column: String,
    pub commit: String,
    pub executable_sha256: String,
    pub plan_digest: String,
    pub unpinned_host_pack: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StampedProduct {
    pub bundle: PathBuf,
    pub executable: PathBuf,
    pub identifier: String,
    pub version: String,
    pub build_number: String,
    pub flavor: String,
    pub distributable: bool,
    pub signed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signing_inputs: Option<SigningInputs>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ipa: Option<PathBuf>,
    pub unpinned_host_pack: bool,
    pub executable_bytes: u64,
    pub bundle_bytes: u64,
    pub ledger: BTreeMap<String, u64>,
}

#[derive(Clone, Debug)]
pub struct StampResult {
    /// The fixture and its Contract location stay with the launcher.
    pub preview_setup: Option<(String, String)>,
    pub bundle_path: PathBuf,
    pub executable_path: PathBuf,
    pub entitlements_path: PathBuf,
    pub cohort_path: PathBuf,
    pub product_path: PathBuf,
    pub build_record_path: PathBuf,
    pub product: StampedProduct,
    pub cohort: CohortStamp,
    pub classification: PlanClassification,
    pub build_record: BuildRecord,
}

fn start_step<'a>(
    steps: &'a mut Vec<BuildStep>,
    on_step: &'a mut impl FnMut(StepEvent),
    name: &'static str,
) -> impl FnOnce(BuildStatus, String) + 'a {
    on_step(StepEvent::start(name));
    let started = Instant::now();
    move |status, reason| {
        let ms = started.elapsed().as_millis() as u64;
        let tag = match status {
            BuildStatus::Reused => "reused",
            BuildStatus::Rebuilt => "rebuilt",
        };
        on_step(StepEvent::done(name, tag, ms));
        steps.push(BuildStep {
            name: name.into(),
            status,
            reason: Some(reason),
            inputs: Vec::new(),
            #[cfg(not(target_os = "ios"))]
            elapsed_ms: Some(ms),
        });
    }
}

fn write_json(path: &Path, value: &impl Serialize) -> Result<Vec<u8>, StampError> {
    let bytes = serde_json::to_vec_pretty(value)
        .map_err(|e| StampError::new("stamp.json", e.to_string()))?;
    write_file_mode(path, &bytes, false)?;
    Ok(bytes)
}

pub fn stamp(
    req: &StampRequest<'_>,
    on_step: impl FnMut(StepEvent),
) -> Result<StampResult, StampError> {
    assemble(req, on_step, Tools::default())
}

pub type SignBundle = dyn Fn(&Path, &str) -> Result<(), StampError>;
pub type PrepareSigner<'a> =
    dyn Fn(&crate::plist::Entitlements) -> Result<Box<SignBundle>, StampError> + 'a;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SigningInputs {
    pub entitlements: crate::plist::Entitlements,
    pub nested_code: Vec<PathBuf>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extensions: BTreeMap<PathBuf, crate::plist::Entitlements>,
}

/// Sign sibling frameworks and Swift runtime libraries before the app.
pub fn nested_code(bundle: &Path) -> Result<Vec<PathBuf>, StampError> {
    let root = join_confined(bundle, Path::new("Frameworks"))?;
    if !root
        .try_exists()
        .map_err(|e| StampError::new("stamp.io", e.to_string()))?
    {
        return Ok(Vec::new());
    }
    let mut code = Vec::new();
    for entry in crate::fs_confined::sorted_entries(&root)? {
        let path = entry.path();
        let framework = path.is_dir() && path.extension().is_some_and(|e| e == "framework");
        let runtime = path.is_file()
            && entry
                .file_name()
                .to_str()
                .is_some_and(|name| name.starts_with("libswift") && name.ends_with(".dylib"));
        let widget_reload = bundle.ends_with("Contents")
            && entry.file_name() == "ExactWidgetReload.dylib"
            && path.is_file();
        if path.is_symlink() || !(framework || runtime || widget_reload) {
            return Err(StampError::new(
                "stamp.unexpected-code",
                "expected only frameworks and Swift runtime libraries in Frameworks",
            ));
        }
        code.push(Path::new("Frameworks").join(entry.file_name()));
    }
    Ok(code)
}

pub struct LinkInput<'a> {
    pub request: &'a StampRequest<'a>,
    pub host: &'a HostPackManifest,
    pub plan: &'a exact_plan::Plan,
    pub map: &'a contract::SourceMap,
    pub manifest: &'a contract::Manifest,
    pub bundle: &'a Path,
    pub plist: &'a mut crate::plist::PlistOptions,
    pub entitlements: &'a crate::plist::Entitlements,
}

pub type LinkModules<'a> = dyn Fn(LinkInput<'_>) -> Result<(), StampError> + 'a;

#[derive(Default)]
pub struct Tools<'a> {
    pub link: Option<&'a LinkModules<'a>>,
    pub icons: Option<
        fn(
            &StampRequest,
            &contract::Manifest,
            &Path,
            &mut crate::plist::PlistOptions,
        ) -> Result<(), StampError>,
    >,
    pub prepare_signer: Option<&'a PrepareSigner<'a>>,
    /// Put an IPA of the bundle beside it.
    pub archive: bool,
}

/// Host-specific operations see only the staged bundle. No partial product replaces a good build.
pub fn assemble(
    req: &StampRequest<'_>,
    on_step: impl FnMut(StepEvent),
    tools: Tools<'_>,
) -> Result<StampResult, StampError> {
    assemble_for_launch(req, on_step, tools, None)
}

/// Only the phone launcher supplies pairing data. A receipt records its file by
/// name and size, and the host pack never holds it.
pub fn assemble_for_launch(
    req: &StampRequest<'_>,
    on_step: impl FnMut(StepEvent),
    tools: Tools<'_>,
    pairing: Option<&[u8]>,
) -> Result<StampResult, StampError> {
    assemble_inner(req, on_step, tools, pairing, None)
}

pub fn assemble_selection(
    req: &StampRequest<'_>,
    tools: Tools<'_>,
    preview: Option<&str>,
) -> Result<StampResult, StampError> {
    assemble_inner(req, |_| {}, tools, None, preview)
}

fn assemble_inner(
    req: &StampRequest<'_>,
    mut on_step: impl FnMut(StepEvent),
    tools: Tools<'_>,
    pairing: Option<&[u8]>,
    preview: Option<&str>,
) -> Result<StampResult, StampError> {
    let mut steps = Vec::with_capacity(4);

    let finish = start_step(&mut steps, &mut on_step, "verify-host");
    let mut verified = HostPackManifest::verify_for_launch(
        req.host_pack_dir,
        req.expected_commit,
        req.allow_unpinned_host_pack,
        req.sdk,
        pairing.is_some(),
    )?;
    finish(
        BuildStatus::Reused,
        format!(
            "verified prebuilt host `{}` ({})",
            verified.template.id, verified.manifest.target
        ),
    );

    let finish = start_step(&mut steps, &mut on_step, "compile");
    let mut compiled = compile_selection(
        &ClassifyRequest {
            app_dir: req.app_dir,
            overrides: BundleOverrides {
                bundle_id: req.bundle_id_override,
                version: req.version_override,
                build_number: req.build_number_override,
            },
            sdk: req.sdk,
            host_target: req.host_target,
            host_env: req.host_env,
            development_host: Some(DevelopmentHost {
                manifest: &verified.manifest,
                part_pin: req.part_pin,
            }),
            keeps_secrets: false,
        },
        preview,
    )?;
    let preview_setup = compiled
        .map
        .preview_setup()
        .map(str::to_owned)
        .zip(compiled.map.preview_setup_location());
    if preview.is_some() && (preview_setup.is_none() || !compiled.classification.module_link) {
        return Err(StampError::new("stamp.not-stampable", "A Swift preview needs setup and a provider supported by the Simulator module SDK. Restore the preview or restart exact dev."));
    }
    let countdown = compiled
        .classification
        .grants
        .iter()
        .any(|g| g == exact_module_schema::local::ALARMS);
    if countdown && req.sdk == SdkTarget::Device && tools.prepare_signer.is_some() {
        return Err(StampError::new(
            "stamp.extension-signing",
            "The alarm widget needs a separate provisioning profile. Build with --unsigned and sign the extension with widgets-entitlements.plist before signing the app.",
        ));
    }
    let signer = tools
        .prepare_signer
        .map(|prepare| prepare(&compiled.entitlements))
        .transpose()?;
    let link = tools.link.filter(|_| compiled.classification.module_link);
    if link.is_none() && !compiled.classification.stampable {
        let summary = compiled
            .classification
            .native_reasons
            .iter()
            .map(|r| format!("{}: {}", r.kind, r.detail))
            .collect::<Vec<_>>()
            .join("; ");
        return Err(StampError::new(
            "stamp.not-stampable",
            format!("app requires a per-app native build: {summary}"),
        ));
    }
    verified
        .manifest
        .plan_format_contract
        .admits_plan(&compiled.plan)?;
    finish(
        BuildStatus::Rebuilt,
        "compiled app.contract and admitted plan".into(),
    );

    let finish = start_step(&mut steps, &mut on_step, "vectors");
    let interim = link.is_none() && verified.template.engine == "interim";
    let vector_data = if crate::vectors::needed(&compiled.plan) {
        let bytes = crate::vectors::bake(&compiled.plan).map_err(|e| {
            StampError::new("stamp.svg-bake-failed", format!("SVG bake failed: {e}"))
        })?;
        finish(BuildStatus::Rebuilt, "baked SVG vectors.bin".into());
        bytes
    } else {
        // The reader opens the catalogue before applying the first frame.
        let bytes = if verified.template.has_vector_reader() || link.is_some() {
            0u32.to_le_bytes().to_vec()
        } else {
            Vec::new()
        };
        finish(BuildStatus::Reused, "no SVG nodes in plan".into());
        bytes
    };

    let finish = start_step(&mut steps, &mut on_step, "bundle-assembly");
    let output = Staged::new(req.out_dir, req.sdk, signer.is_some())?;
    let stem = sanitize_bundle_stem(&compiled.manifest.name);
    let bundle_name = format!("{stem}.app");
    let bundle_path = output.path().join(&bundle_name);
    let mut plist_opts = compiled.plist;
    if let Some(linker) = link {
        fs::create_dir(&bundle_path).map_err(|e| StampError::new("stamp.io", e.to_string()))?;
        plist_opts = plist_opts.with_module_link(&compiled.manifest);
        linker(LinkInput {
            request: req,
            host: &verified.manifest,
            plan: &compiled.plan,
            map: &compiled.map,
            manifest: &compiled.manifest,
            bundle: &bundle_path,
            plist: &mut plist_opts,
            entitlements: &compiled.entitlements,
        })?;
        let bytes = read_no_follow(&bundle_path.join(&plist_opts.executable_name))?;
        read_no_follow(&bundle_path.join("ExactModules.json"))?;
        if countdown {
            use exact_toolchain_api::macho::{self, MachoPolicy};
            let widget = join_confined(&bundle_path, WIDGET_EXTENSION)?;
            let code = read_no_follow(&widget.join("ExactWidgets"))?;
            // The simulator signs the extension at link time. A device build leaves it unsigned.
            if req.sdk == SdkTarget::Device {
                let policy = MachoPolicy::IosTemplate { simulator: false };
                macho::verify_slice(macho::CPU_TYPE_ARM64, &code, "ExactWidgets", policy)
                    .map_err(|e| StampError::new("stamp.module-link", e.to_string()))?;
            }
            if code.is_empty()
                || read_no_follow(&widget.join("Info.plist"))?.is_empty()
                || !plist_opts.flags.contains("ExactAlarmCountdown")
                || !plist_opts.live_activities
                || !plist_opts
                    .usage_descriptions
                    .get("NSAlarmKitUsageDescription")
                    .is_some_and(|s| !s.trim().is_empty())
            {
                return Err(StampError::new(
                    "stamp.module-link",
                    "Rebuild the alarm countdown with its WidgetKit extension and NSAlarmKitUsageDescription.",
                ));
            }
        }
        let template = &mut verified.template;
        template.id = format!("modules-{}", req.sdk.as_str());
        template.engine = "core".into();
        template.executable_sha256 = crate::host_manifest::sha256_hex(&bytes);
        template.host_bytes = bytes.len() as u64;
        verified.ledger = BTreeMap::from([("linked-executable".into(), template.host_bytes)]);
        compiled.classification.symbol_archive = None;
        if let Some(host) = &mut compiled.classification.host {
            host.host_id = template.id.clone();
            host.engine = template.engine.clone();
            host.host_digest = template.executable_sha256.clone();
            host.core_admission_digest = None;
        }
    } else {
        // Compilation can outlive the pack we opened. Stage the exact bytes we checked.
        verified.stage_resources(Some(&bundle_path))?;
        plist_opts.executable_name = verified.stamped_executable;
        let executable = bundle_path.join(&plist_opts.executable_name);
        write_file_mode(&executable, &verified.executable, true)?;
    }
    drop(verified.executable);
    let alternates = crate::icons::has_alternates(&compiled.manifest.json);
    // Only Xcode compiles a colour. Without it the app keeps the launch screen iOS draws.
    let colour = req.host_target == Target::MacArm64
        && req.host_env.has_xcode
        && !plist_opts.launch_colour
        && crate::icons::launch_colour(&compiled.manifest.json).is_some();
    if let Some(compile) = tools.icons.filter(|_| alternates || colour) {
        compile(req, &compiled.manifest, &bundle_path, &mut plist_opts)?;
    } else if alternates {
        return Err(StampError::new(
            "stamp.not-stampable",
            "Build alternate_icons on macOS with Xcode or remove alternate_icons.",
        ));
    }
    if plist_opts.asset_icon.is_none() {
        plist_opts.icon_files = copy_dev_png_icons(req.app_dir, &compiled.manifest, &bundle_path)?;
    }

    let write = |name: &str, bytes: &[u8]| write_file_mode(&bundle_path.join(name), bytes, false);
    if let Some(pairing) = pairing {
        if plist_opts.multiple_scenes || link.is_some() {
            return Err(StampError::new("stamp.not-stampable",
                "For phone saves use one window and a Contract app that runs on the device template."));
        }
        plist_opts.local_network_usage.get_or_insert_with(|| {
            "Connect to your Mac to display saved changes during development.".into()
        });
        write("ExactPhone.json", pairing)?;
    }
    write("Info.plist", render_info_plist(&plist_opts).as_bytes())?;
    write(
        "PrivacyInfo.xcprivacy",
        compiled.classification.privacy_manifest.as_bytes(),
    )?;
    if let Some(launch) = compiled.map.preview_launch() {
        if let Some(now) = launch.now {
            write("preview.now", now.to_string().as_bytes())?;
        }
        write_json(&bundle_path.join("preview.json"), &launch.display)?;
    }
    write("hello.plan", &compiled.plan_bytes)?;
    crate::drag_files::stage_ios_file_reads(&bundle_path, &compiled.plan, &compiled.map)
        .map_err(|e| StampError::new("stamp.drag-files", e))?;
    if let Some(stacks_json) = crate::plist::serialize_custom_font_stacks(&compiled.plan) {
        write("font-stacks.json", &stacks_json)?;
    }
    if !vector_data.is_empty() {
        write("vectors.bin", &vector_data)?;
    }
    let sites = compiled
        .map
        .development_table(&compiled.plan_bytes, req.app_dir)
        .map_err(|e| StampError::new("stamp.sites-failed", e))?;
    write("hello.sites", &sites)?;
    if interim {
        let sel = compiled
            .map
            .selection_table(&compiled.plan_bytes, req.app_dir)
            .map_err(|e| StampError::new("stamp.selections-failed", e))?;
        write("hello.selections", &sel)?;
    }
    let assets = req.app_dir.join("assets");
    if assets.is_dir() {
        copy_dir_confined(&assets, Some(&bundle_path.join("assets")), None)?;
        let manifest = &compiled.manifest;
        (manifest.omit_assets(req.app_dir, "ios", &bundle_path, &compiled.plan))
            .map_err(|e| StampError::new("stamp.assets-failed", e))?;
        bake_svg_images(&bundle_path, &compiled.plan, &compiled.map)?;
    }
    ios_resources(req.app_dir, &compiled.manifest, Some(&bundle_path))
        .map_err(|(_, error)| error)?;

    let cohort = CohortStamp {
        flavor: "development".into(),
        distributable: false,
        bundle_id: plist_opts.bundle_id.clone(),
        version: plist_opts.short_version.clone(),
        build_number: plist_opts.build_version.clone(),
        sdk: req.sdk,
        host_id: verified.template.id.clone(),
        engine: verified.template.engine.clone(),
        style_column: verified.template.style_column.clone(),
        commit: verified.manifest.commit.clone(),
        executable_sha256: verified.template.executable_sha256.clone(),
        plan_digest: compiled.classification.plan_digest.clone(),
        unpinned_host_pack: verified.unpinned_host_pack,
    };
    let cohort_bytes = write_json(&bundle_path.join("exact-cohort.json"), &cohort)?;
    let publish =
        |name: &str, bytes: &[u8]| write_file_mode(&output.path().join(name), bytes, false);
    publish("exact-cohort.json", &cohort_bytes)?;
    publish(
        "entitlements.plist",
        compiled.classification.entitlements.as_bytes(),
    )?;

    finish(
        BuildStatus::Rebuilt,
        format!(
            "{} unsigned `{stem}.app`",
            if link.is_some() { "linked" } else { "stamped" }
        ),
    );
    if let Some(sign) = &signer {
        let finish = start_step(&mut steps, &mut on_step, "signing");
        sign(&bundle_path, &plist_opts.executable_name)?;
        finish(
            BuildStatus::Rebuilt,
            format!("signed the {} bundle", req.sdk.as_str()),
        );
    }
    let ipa = if tools.archive {
        let name = format!("{stem}.ipa");
        crate::ipa::write(&bundle_path, &output.path().join(&name))?;
        Some(req.out_dir.join(name))
    } else {
        None
    };
    let executable_path = bundle_path.join(&plist_opts.executable_name);
    let executable_bytes = fs::metadata(&executable_path)
        .map_err(|e| StampError::new("stamp.io", format!("stat executable: {e}")))?
        .len();
    let (bundle_bytes, bundle_files) = dir_bytes(&bundle_path)?;
    let mut ledger = verified.ledger;
    for (rel, bytes) in bundle_files {
        if rel != plist_opts.executable_name {
            ledger.insert(format!("resource:{rel}"), bytes);
        }
    }
    if signer.is_some() && executable_bytes > verified.template.host_bytes {
        ledger.insert(
            "code-signature".into(),
            executable_bytes - verified.template.host_bytes,
        );
    }
    let signing_inputs = if req.sdk == SdkTarget::Device {
        let mut extensions = BTreeMap::new();
        if countdown {
            let widget = compiled.entitlements.alarm_extension(&compiled.manifest);
            publish(WIDGET_ENTITLEMENTS, widget.plist(false).as_bytes())?;
            extensions.insert(PathBuf::from(WIDGET_EXTENSION), widget);
        }
        Some(SigningInputs {
            entitlements: compiled.entitlements,
            nested_code: nested_code(&bundle_path)?,
            extensions,
        })
    } else {
        None
    };
    let bundle_path = req.out_dir.join(bundle_name);
    let executable_path = bundle_path.join(&plist_opts.executable_name);
    let product = StampedProduct {
        bundle: bundle_path.clone(),
        executable: executable_path.clone(),
        identifier: plist_opts.bundle_id,
        version: plist_opts.short_version,
        build_number: plist_opts.build_version,
        flavor: "development".into(),
        distributable: false,
        signed: signer.is_some(),
        signing_inputs,
        ipa,
        unpinned_host_pack: verified.unpinned_host_pack,
        executable_bytes,
        bundle_bytes,
        ledger,
    };
    let product_path = req.out_dir.join("product.json");
    write_json(&output.path().join("product.json"), &product)?;

    let selection = BTreeMap::from([
        ("flavor".into(), "development".into()),
        ("distributable".into(), "false".into()),
        ("sdk".into(), req.sdk.as_str().into()),
        ("host_id".into(), verified.template.id),
        ("engine".into(), verified.template.engine),
        ("style_column".into(), verified.template.style_column),
        (
            "unpinned_host_pack".into(),
            verified.unpinned_host_pack.to_string(),
        ),
    ]);
    let build_record = BuildRecord {
        target: format!("ios/{}", req.sdk.as_str()),
        key: compiled.classification.plan_digest.clone(),
        previous_key: None,
        steps,
        publication: Some(BuildPublication {
            selection,
            cache_key: verified.template.executable_sha256,
            executable_bytes,
            bundle_bytes,
            open_reused: None,
            reinstalled: false,
            plan_replaced_in_place: None,
            live_plan_revision: None,
        }),
    };
    let build_record_path = req.out_dir.join("build-record.json");
    write_json(&output.path().join("build-record.json"), &build_record)?;
    output.publish()?;
    let cohort_path = req.out_dir.join("exact-cohort.json");
    let entitlements_path = req.out_dir.join("entitlements.plist");

    Ok(StampResult {
        preview_setup,
        bundle_path,
        executable_path,
        entitlements_path,
        cohort_path,
        product_path,
        build_record_path,
        product,
        cohort,
        classification: compiled.classification,
        build_record,
    })
}

/// The literal image sources under `assets/` that name an SVG file.
fn svg_images(map: &contract::SourceMap) -> impl Iterator<Item = &Path> {
    map.bundled_svg_images().filter(|p| p.starts_with("assets"))
}

struct Drawing {
    tree: resvg::usvg::Tree,
    size: resvg::tiny_skia::IntSize,
    scale: u32,
    suffix: &'static str,
}

fn svg_failure(path: &Path, reason: impl std::fmt::Display) -> StampError {
    let file = path.display();
    StampError::new(
        "stamp.svg-bake-failed",
        format!("Cannot draw {file} ({reason}). Use static SVG shapes or a PNG."),
    )
}

/// The drawing to bake for an image source, or nothing where the app loads the file itself.
fn svg_drawing(
    path: &Path,
    data: &[u8],
    direct: bool,
    load_sizes: bool,
) -> Result<Option<Drawing>, StampError> {
    use resvg::usvg;
    // The compiler also accepts raster files with an SVG extension.
    let xml = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data);
    if !xml.trim_ascii_start().starts_with(b"<") {
        return Ok(None);
    }
    let resolvers = usvg::Resolvers {
        image_href: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _, _| None),
            resolve_string: Box::new(|_, _, _| None),
        },
    };
    let tree = match usvg::Tree::from_data(xml, &usvg::Options::default(), &resolvers) {
        Ok(tree) => tree,
        Err(_) if !direct => return Ok(None),
        Err(e) => return Err(svg_failure(path, e)),
    };
    // Without a viewport the renderer crops to the paint bounds. The image owns
    // the default viewport even when its contents fill only a corner of it.
    let size = if load_sizes && exact_svg_file::natural(xml) == Some(Default::default()) {
        let (width, height) = exact_svg_file::DEFAULT_SIZE;
        usvg::Size::from_wh(width, height).unwrap()
    } else {
        tree.size()
    }
    .to_int_size();
    // Larger drawings already cover the loader's largest thumbnail.
    let (scale, suffix) = match size.width().max(size.height()) {
        0..768 => (3, "3x.png"),
        768..=4096 => (1, "png"),
        _ if !direct => return Ok(None),
        _ => {
            let reason = "reduce the longest edge to 4096 pixels";
            return Err(svg_failure(path, reason));
        }
    };
    Ok(Some(Drawing {
        tree,
        size,
        scale,
        suffix,
    }))
}

/// Why an Apple build cannot draw a picture of the app, read from the author's files.
pub fn picture_refusals(
    app: &Path,
    plan: &exact_plan::Plan,
    map: &contract::SourceMap,
) -> Vec<String> {
    let load_sizes = exact_core_plan::load_sizes(plan);
    let images = svg_images(map).filter_map(|path| {
        // A missing or linked file is left to the build, whose copy decides what the app gets.
        let data = read_no_follow(&join_confined(app, path).ok()?).ok()?;
        svg_drawing(path, &data, map.is_direct_svg_image(path), load_sizes).err()
    });
    let mut refusals: Vec<_> = images.map(|error| error.message).collect();
    refusals.extend(crate::vectors::check_templates(plan).err());
    refusals
}

/// Use only staged files so every builder observes its own asset copy policy.
pub fn bake_svg_images(
    bundle: &Path,
    plan: &exact_plan::Plan,
    map: &contract::SourceMap,
) -> Result<(), StampError> {
    use resvg::tiny_skia;
    let load_sizes = exact_core_plan::load_sizes(plan);
    for path in svg_images(map) {
        let source = join_confined(bundle, path)?;
        if !source.is_file() {
            continue;
        }
        let data = read_no_follow(&source)?;
        let Some(drawing) = svg_drawing(path, &data, map.is_direct_svg_image(path), load_sizes)?
        else {
            continue;
        };
        let Drawing { size, scale, .. } = drawing;
        let mut pixels = tiny_skia::Pixmap::new(size.width() * scale, size.height() * scale)
            .ok_or_else(|| svg_failure(path, "invalid image size"))?;
        let transform = tiny_skia::Transform::from_scale(scale as f32, scale as f32);
        resvg::render(&drawing.tree, transform, &mut pixels.as_mut());
        let png = pixels.encode_png().map_err(|e| svg_failure(path, e))?;
        let output = Path::new("ExactImages")
            .join(path)
            .with_added_extension(drawing.suffix);
        write_file_mode(&join_confined(bundle, &output)?, &png, false)?;
    }
    Ok(())
}

fn copy_dev_png_icons(
    app_dir: &Path,
    manifest: &contract::Manifest,
    bundle: &Path,
) -> Result<Vec<String>, StampError> {
    let Some(icons) = manifest.json.get("icons").and_then(|v| v.as_array()) else {
        return Ok(Vec::new());
    };
    let mut names = Vec::new();
    for (idx, icon) in icons.iter().enumerate() {
        let Some(src) = icon.get("src").and_then(|v| v.as_str()) else {
            continue;
        };
        if !src.to_ascii_lowercase().ends_with(".png") {
            continue;
        }
        let path = join_confined(app_dir, src)?;
        if path.is_file() {
            let name = format!("AppIcon{idx}.png");
            write_file_mode(&bundle.join(&name), &read_no_follow(&path)?, false)?;
            names.push(name);
        }
    }
    Ok(names)
}

/// Check the same paths at admission and when assembling a flat iOS bundle.
/// Return the JSON pointer of the declaration that failed.
pub fn ios_resources(
    app_dir: &Path,
    manifest: &contract::Manifest,
    bundle: Option<&Path>,
) -> Result<(), (String, StampError)> {
    use crate::plist::{apfs_fold, product_name, RESERVED_BUNDLE_ENTRIES};
    use exact_toolchain_api::macho::{confined, ios_template_entry, reserved_ios_entry};

    let resources = &manifest.json["host"]["ios"]["resources"];
    if resources.is_null() {
        return Ok(());
    }
    let mut occupied = std::collections::BTreeSet::new();
    if let Some(root) = bundle {
        let entries = crate::fs_confined::sorted_entries(root)
            .map_err(|error| ("/host/ios/resources".into(), error))?;
        for entry in entries {
            occupied.insert(apfs_fold(&entry.file_name().to_string_lossy()));
        }
    }
    let mut destinations = BTreeMap::new();
    let check_data = |src: &Path, bytes: &[u8]| {
        if exact_toolchain_api::macho::ios_resource(bytes, false) {
            Ok(())
        } else {
            Err(StampError::new(
                "stamp.invalid-path",
                format!(
                    "Use a data file instead of a script or native binary at `{}`.",
                    src.display()
                ),
            ))
        }
    };
    let mut stage = |from: &str, to: &str| -> Result<(), StampError> {
        let invalid = |why: &str| {
            StampError::new("stamp.invalid-path",
            format!("{why} Choose a distinct bundle path for `{to}` and a file or directory inside the app for `{from}`."))
        };
        let relative = confined(Path::new(to))
            .ok_or_else(|| invalid("The destination must stay inside the bundle."))?;
        let name = relative
            .iter()
            .next()
            .ok_or_else(|| invalid("The destination is empty."))?;
        let first = apfs_fold(&name.to_string_lossy());
        if RESERVED_BUNDLE_ENTRIES
            .iter()
            .any(|entry| apfs_fold(entry) == first)
            || first == apfs_fold(&product_name(&manifest.name))
            || first == apfs_fold(&sanitize_bundle_stem(&manifest.name))
            || matches!(
                first.as_str(),
                "hello" | "resources" | "exact-cohort.json" | "exactimages" | "metadata.appintents"
            )
            || relative.iter().any(reserved_ios_entry)
            || occupied.contains(&first)
        {
            return Err(invalid(
                "The destination is reserved or already in the bundle.",
            ));
        }
        let mut pending = vec![(join_confined(app_dir, from)?, relative)];
        while let Some((src, path)) = pending.pop() {
            let meta = fs::symlink_metadata(&src).map_err(|e| {
                StampError::new(
                    "stamp.io",
                    format!(
                        "Cannot read `{}` ({e}). Check the resource source path.",
                        src.display()
                    ),
                )
            })?;
            if !meta.is_dir() && !meta.is_file() {
                return Err(invalid(
                    "Use regular files and directories without symbolic links.",
                ));
            }
            if !ios_template_entry(&path, meta.is_dir(), true) {
                return Err(invalid("The destination is reserved."));
            }
            if meta.is_dir() {
                for entry in crate::fs_confined::sorted_entries(&src)? {
                    pending.push((entry.path(), path.join(entry.file_name())));
                }
            } else if bundle.is_none() {
                check_data(&src, &crate::fs_confined::read_up_to(&src, 8)?)?;
            }
            for part in path.ancestors().take_while(|p| !p.as_os_str().is_empty()) {
                let file = part == path && meta.is_file();
                let key = apfs_fold(&part.to_string_lossy());
                let previous =
                    destinations.insert(key, (part.to_owned(), file.then(|| src.clone())));
                if let Some((other, source)) = previous {
                    if file || source.is_some() || other != part {
                        return Err(invalid("Two resources use conflicting paths."));
                    }
                }
            }
        }
        Ok(())
    };
    let mut apply = |field: String, from: &str, to: &str| {
        stage(from, to).map_err(|mut error| {
            error.message = format!("host.ios.resources: {}", error.message);
            (format!("/host/ios/resources/{field}"), error)
        })
    };
    if let Some(items) = resources.as_array() {
        for (index, item) in items.iter().enumerate() {
            apply(
                index.to_string(),
                item["from"].as_str().unwrap_or_default(),
                item["to"].as_str().unwrap_or_default(),
            )?;
        }
    } else if let Some(map) = resources.as_object() {
        for (to, from) in map {
            apply(
                to.replace('~', "~0").replace('/', "~1"),
                from.as_str().unwrap_or_default(),
                to,
            )?;
        }
    }
    // Finish walking the sources before creating files, even when the output lies inside the app.
    if let Some(root) = bundle {
        for (path, source) in destinations.into_values() {
            let copy = || {
                let dst = join_confined(root, &path)?;
                if let Some(src) = source {
                    let bytes = read_no_follow(&src)?;
                    check_data(&src, &bytes)?;
                    write_file_mode(&dst, &bytes, false)
                } else {
                    fs::create_dir_all(dst).map_err(|e| StampError::new("stamp.io", e.to_string()))
                }
            };
            copy().map_err(|error| ("/host/ios/resources".into(), error))?;
        }
    }
    Ok(())
}
