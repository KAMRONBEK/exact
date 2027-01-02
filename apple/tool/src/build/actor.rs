//! Standalone products link the selected source into a private archive.
use super::{app_bytecode, publication, BuildAction, Failure, Options, Product};
use crate::sign::Extensions;
use exact_apple_stamp::{
    plist::Entitlements,
    stamp::{SignBundle, Staged},
    SdkTarget, StampError,
};
use exact_op::{Outcome, Request};
use serde_json::json;
use std::path::Path;

pub fn check(plan: &exact_plan::Plan, map: &contract::SourceMap) -> Result<(), String> {
    check_module(plan, map, false)
}

pub fn check_module(
    plan: &exact_plan::Plan,
    map: &contract::SourceMap,
    release: bool,
) -> Result<(), String> {
    app_bytecode::resolve(map.compiled_app_root(), plan, map, !release, false).map(drop)
}

/// Android shares the check of an authored module with iOS. It supplies its
/// own platform capabilities even when the compiler runs on a Mac. The module
/// it returns names the grants that the app uses.
pub fn check_android_module(
    plan: &exact_plan::Plan,
    map: &contract::SourceMap,
    release: bool,
) -> Result<Option<Vec<u8>>, String> {
    app_bytecode::resolve_for_host(
        map.compiled_app_root(),
        plan,
        map,
        !release,
        false,
        false,
        "android",
    )
}

/// Check the app's actor with all its declared sources. The sample has its own
/// root, so none of the resulting bytecode belongs in the preview bundle.
pub(super) fn check_preview(
    app: &Path,
    manifest: &contract::Manifest,
    sample: &exact_plan::Plan,
) -> super::Result<()> {
    let actor = manifest.data_actor();
    if actor.is_empty() {
        return Ok(());
    }
    let entry = app.join("app.contract");
    let compiled = contract::compile_path_ported_for_target(&entry, "ios")
        .map_err(|errors| super::resident::compile_failure(&entry, errors))?;
    let (plan, map) = match &compiled {
        contract::PortCompiled::Ordinary(plan, map) => (plan, map),
        contract::PortCompiled::Collection(app) => (app.plan.plan(), &app.map),
    };
    let own =
        super::app_code::check_ios(app, plan, manifest, false, false).map_err(Failure::check)?;
    let code = app_bytecode::resolve(app, plan, map, true, false).map_err(Failure::check)?;
    check_sample("ios", sample, &actor, &own, code.as_deref()).map_err(Failure::check)
}

/// The host checks the complete app. Only the sample's calls determine whether
/// it can run without that app's session.
pub fn check_sample(
    host: &str,
    sample: &exact_plan::Plan,
    actor: &[String],
    compiled: &[String],
    code: Option<&[u8]>,
) -> Result<(), String> {
    let calls = exact_core_plan::app_source_names(sample)
        .filter(|name| actor.iter().any(|s| s == name))
        .map(|name| format!("`{name}`"))
        .collect::<Vec<_>>();
    if !calls.is_empty() {
        let names = calls.join(", ");
        let needs = if super::app_socket(code, actor) || super::app_http(code) {
            "the app's network client"
        } else {
            "the app's session actor"
        };
        return Err(format!("This preview needs {needs} for {names}. Pass sample data to the component or run `exact dev {host}` without --preview to use the live source."));
    }
    if let Some(name) = app_bytecode::remaining_sources(sample, compiled).first() {
        return Err(format!("This preview calls `{name}` from app.ts, which also defines the app's session actor. Pass sample data to the component or run `exact dev {host}` without --preview."));
    }
    Ok(())
}

/// Link the app of `exact dev ios` that no prebuilt host runs. The next build in `out` keeps the
/// executable while nothing that the link reads changes.
pub fn link_interactive(app: &Path, out: &Path) -> super::Result<Product> {
    if !out.exists() {
        crate::first_build();
    }
    let action = BuildAction::LinkInteractive(out);
    Options::development(true).link_standalone("actor", &app.join("app.contract"), action)
}

pub(super) type Ready<'a> = dyn Fn(&Entitlements, Extensions) -> super::Result<()> + 'a;

pub(super) const PHONE_LIMITS: &str = "`exact dev ios --phone` sends saves to an app with one window, without a canvas, a shader, a collection, a Rust query crate or the uniform renderer. Build this app with `exact build ios --sdk device`.";

pub(super) fn signs_only_the_app(part: impl std::fmt::Display) -> Failure {
    Failure::check(format!("`exact dev ios --phone` signs only the app, and this one embeds {part}. Remove it or sign a build with `exact build ios --sdk device`."))
}

/// Link the app of `exact dev ios --phone` that the prebuilt phone host cannot run. The product in
/// `out` is unsigned and holds no credentials. `prepare` checks the signing inputs before the link.
pub fn link_phone(
    app: &Path,
    out: &Path,
    simulator: bool,
    prepare: impl Fn(&Entitlements, Extensions) -> Result<Box<SignBundle>, StampError>,
) -> super::Result<(Product, Box<SignBundle>)> {
    let signer = std::cell::RefCell::new(None);
    let ready = |app: &Entitlements, extensions: Extensions| {
        if let Some(path) = extensions.keys().next() {
            return Err(signs_only_the_app(path.display()));
        }
        *signer.borrow_mut() = Some(prepare(app, extensions).map_err(signing_error)?);
        Ok(())
    };
    let product = phone_product(app, out, simulator, Some(&ready))?;
    let signer = signer.into_inner().ok_or("the phone build has no signer")?;
    Ok((product, signer))
}

/// Build a save for the executable that [`link_phone`] left in `out`. An input of the link that
/// changed refuses the save by name.
pub fn save_phone(app: &Path, out: &Path, simulator: bool) -> super::Result<Product> {
    phone_product(app, out, simulator, None)
}

fn phone_product(
    app: &Path,
    out: &Path,
    simulator: bool,
    ready: Option<&Ready<'_>>,
) -> super::Result<Product> {
    let action = BuildAction::LinkPhone { out, ready };
    Options::development(simulator).link_standalone("actor", &app.join("app.contract"), action)
}

/// A fresh token accompanies each executable linked for in-place saves.
pub const EDIT_LINK: &str = "ExactEditLink";

pub fn has_widget_bundle(manifest: &contract::Manifest) -> bool {
    [
        "/widgets/0",
        "/live_activities/0",
        "/controls/0",
        "/host/ios/widgetBundle",
    ]
    .iter()
    .any(|key| manifest.json.pointer(key).is_some())
}

pub(super) type Prepare<'a> =
    dyn Fn(&Entitlements, Extensions) -> super::Result<Box<SignBundle>> + 'a;

pub(super) fn signing_error(error: StampError) -> Failure {
    use exact_diag::{ids, Applicability, Diagnostic, Fix};
    let unsigned = ["exact", "build", "ios", "--sdk", "device", "--unsigned"];
    Failure::Admission(vec![Diagnostic::new(
        ids::BUILD_SIGNING_UNAVAILABLE,
        error.to_string(),
    )
    .lost("No iOS app bundle was produced.")
    .fix(Fix::command(
        "Build for external signing",
        Applicability::PossiblyWrong,
        unsigned,
    ))])
}

pub fn link(
    request: &Request,
    prepare: impl Fn(&Path, &Entitlements, Extensions) -> Result<Box<SignBundle>, StampError>,
) -> super::Result<Outcome> {
    let (sdk, mut outcome) =
        exact_apple_stamp::classify::standalone_plan(request).map_err(Failure::check)?;
    return_if!(request.flag("plan") => Ok(outcome));
    let profile = request.string("profile").unwrap_or("direct");
    let wants_package = matches!(profile, "app-drop" | "app-store");
    let simulator = sdk == SdkTarget::Simulator;
    let signing = request.string("sign-identity").is_some();
    let out = crate::sign::ios_output(request, sdk);
    let options = if request.flag("release") {
        Options::release(simulator)
    } else {
        Options::development(simulator)
    };
    let source = request.cwd.join("app.contract");
    let signer =
        |app: &Entitlements, extensions| prepare(&out, app, extensions).map_err(signing_error);
    let raw_dsym = out.join("App.app.dSYM");
    let action = if signing {
        BuildAction::SignPath {
            out: &out,
            dsym: wants_package,
            prepare: &signer,
        }
    } else if wants_package {
        BuildAction::LinkPathWithDsym {
            out: &out,
            dsym: &raw_dsym,
        }
    } else {
        BuildAction::LinkPath {
            core: true,
            out: Some(&out),
        }
    };
    let product = super::build_with_products(
        options,
        ("actor", &source),
        true,
        false,
        None,
        action,
        None,
        request.strings("extension-product"),
    )?
    .ok_or("product build ended before linking")?;
    if !simulator && !signing {
        publication::signing_artifacts(&mut outcome, &product)?;
    }
    let bundle = product.bundle;
    if wants_package {
        let app_name = bundle
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("missing bundle name")?
            .to_owned();
        let named_dsym = out.join(format!("{app_name}.dSYM"));
        let dsym = if named_dsym.is_dir() {
            named_dsym
        } else if raw_dsym.is_dir() {
            if raw_dsym != named_dsym {
                let _ = std::fs::remove_dir_all(&named_dsym);
                std::fs::rename(&raw_dsym, &named_dsym)?;
            }
            named_dsym
        } else {
            return Err("device packaging produced no dSYM symbol bundle".into());
        };
        let symbols_zip = out.join("symbols.zip");
        if symbols_zip.exists() {
            let _ = std::fs::remove_file(&symbols_zip);
        }
        if profile == "app-drop" {
            exact_apple_stamp::ipa::write_dir(&dsym, &symbols_zip)
                .map_err(|e| Failure::check(e.message))?;
            let stem = bundle.file_stem().and_then(|n| n.to_str()).unwrap_or("App");
            let ipa = out.join(format!("{stem}.ipa"));
            if ipa.exists() {
                let _ = std::fs::remove_file(&ipa);
            }
            exact_apple_stamp::ipa::write(&bundle, &ipa).map_err(|e| Failure::check(e.message))?;
            outcome.result["bundle"] = json!(bundle);
            outcome.result["ipa"] = json!(ipa);
            outcome.result["dsym"] = json!(dsym);
            outcome.result["symbol_archive"] = json!(symbols_zip);
            outcome.result["signed"] = json!(signing);
            outcome.text = format!("Linked {}", ipa.display());
            return Ok(outcome);
        }
        let (archive, archive_app, archive_dsym) = write_xcarchive(&out, &bundle, &dsym)?;
        exact_apple_stamp::ipa::write_dir(&archive_dsym, &symbols_zip)
            .map_err(|e| Failure::check(e.message))?;
        outcome.result["archive"] = json!(archive);
        outcome.result["bundle"] = json!(archive_app);
        outcome.result["dsym"] = json!(archive_dsym);
        outcome.result["symbol_archive"] = json!(symbols_zip);
        outcome.result["signed"] = json!(signing);
        outcome.text = format!("Archived {}", archive.display());
        return Ok(outcome);
    }
    outcome.result["bundle"] = json!(bundle);
    outcome.result["signed"] = json!(simulator || signing);
    outcome.text = format!("Linked {}", bundle.display());
    Ok(outcome)
}

fn write_xcarchive(
    out: &Path,
    bundle: &Path,
    dsym: &Path,
) -> super::Result<(std::path::PathBuf, std::path::PathBuf, std::path::PathBuf)> {
    let app_name = bundle
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("missing bundle name")?;
    let info = plist::Value::from_file(bundle.join("Info.plist"))
        .map_err(|e| format!("read Info.plist: {e}"))?;
    let dict = info
        .as_dictionary()
        .ok_or("Info.plist must be a dictionary")?;
    let str_key = |k: &str, fallback: &str| {
        dict.get(k)
            .and_then(plist::Value::as_string)
            .unwrap_or(fallback)
            .to_owned()
    };
    let bundle_id = str_key("CFBundleIdentifier", "org.exact.app");
    let short_version = str_key("CFBundleShortVersionString", "1.0");
    let bundle_version = str_key("CFBundleVersion", "1");
    let display_name = str_key(
        "CFBundleName",
        bundle.file_stem().and_then(|s| s.to_str()).unwrap_or("App"),
    );

    let archive = out.join("App.xcarchive");
    if archive.exists() {
        std::fs::remove_dir_all(&archive)?;
    }
    let apps_dir = archive.join("Products/Applications");
    let dsyms_dir = archive.join("dSYMs");
    std::fs::create_dir_all(&apps_dir)?;
    std::fs::create_dir_all(&dsyms_dir)?;
    let archive_app = apps_dir.join(app_name);
    let archive_dsym = dsyms_dir.join(format!("{app_name}.dSYM"));
    std::fs::rename(bundle, &archive_app)?;
    std::fs::rename(dsym, &archive_dsym)?;

    let mut props = plist::Dictionary::new();
    props.insert(
        "ApplicationPath".into(),
        plist::Value::String(format!("Applications/{app_name}")),
    );
    props.insert("CFBundleIdentifier".into(), plist::Value::String(bundle_id));
    props.insert(
        "CFBundleShortVersionString".into(),
        plist::Value::String(short_version),
    );
    props.insert(
        "CFBundleVersion".into(),
        plist::Value::String(bundle_version),
    );
    let mut root = plist::Dictionary::new();
    root.insert(
        "ApplicationProperties".into(),
        plist::Value::Dictionary(props),
    );
    root.insert("ArchiveVersion".into(), plist::Value::Integer(2.into()));
    root.insert("Name".into(), plist::Value::String(display_name.clone()));
    root.insert("SchemeName".into(), plist::Value::String(display_name));
    plist::Value::Dictionary(root)
        .to_file_xml(archive.join("Info.plist"))
        .map_err(|e| format!("write archive Info.plist: {e}"))?;
    Ok((archive, archive_app, archive_dsym))
}

pub(super) fn entitlements(
    own: &super::core_product::Selected,
    manifest: &contract::Manifest,
    identifier: &str,
    options: Options,
    origin: Option<&super::origin::Origin>,
) -> Entitlements {
    // Kept secrets live in the app's private Keychain group, as account records do.
    let account = origin.is_some_and(|origin| origin.account.is_some())
        || own.config.app_secrets
        || own.config.app_services.secrets
        || own
            .config
            .queries
            .as_deref()
            .is_some_and(super::queries::Selection::keeps_secrets);
    let sdk = if options.simulator {
        SdkTarget::Simulator
    } else {
        SdkTarget::Device
    };
    own.packages
        .ios_entitlements(manifest, identifier, sdk, options.development, account)
}

/// What the signer of the app and of each extension authorizes, known before the link.
pub(super) fn signing(
    inputs: &super::BuildInputs<'_>,
    simulator: bool,
) -> super::Result<(Entitlements, Extensions)> {
    let identifier = inputs.manifest_id.as_deref().expect("checked signing ID");
    let mut app = entitlements(
        &inputs.own,
        &inputs.manifest,
        identifier,
        inputs.options,
        inputs.admitted.origin.as_ref(),
    );
    // The selected activities are known before the link emits their push registry.
    if inputs.manifest.takes_activity_pushes() {
        app.enable_push(true);
    }
    let reads = inputs
        .admitted
        .share_handler
        .as_ref()
        .is_some_and(|h| !h.secrets.is_empty());
    let extensions = publication::declared_extensions(
        &app,
        &inputs.manifest,
        reads,
        &inputs.products,
        if simulator {
            SdkTarget::Simulator
        } else {
            SdkTarget::Device
        },
    );
    Ok((app, extensions))
}

/// Only the verified app and its receipt leave the private build directory.
pub(super) fn signed_product(
    inputs: super::BuildInputs<'_>,
    out: &Path,
    with_dsym: bool,
    prepare: &Prepare<'_>,
) -> super::Result<Product> {
    let (app, extensions) = signing(&inputs, false)?;
    let signer = prepare(&app, extensions)?;
    let stage = Staged::new(out, SdkTarget::Device, true).map_err(|e| Failure::check(e.message))?;
    let work = tempfile::tempdir_in(stage.path())?;
    let work_dsym = with_dsym.then(|| work.path().join("App.app.dSYM"));
    let action = BuildAction::LinkSigned {
        out: work.path(),
        dsym: work_dsym.as_deref(),
        signer,
    };
    let mut signed =
        super::product_build::link(inputs, action)?.ok_or("signed build ended before linking")?;
    let bundle = signed.bundle;
    let name = bundle.file_name().unwrap();
    std::fs::rename(&bundle, stage.path().join(name))?;
    if let Some(dsym) = work_dsym.filter(|p| p.is_dir()) {
        let mut dsym_name = name.to_os_string();
        dsym_name.push(".dSYM");
        std::fs::rename(dsym, stage.path().join(dsym_name))?;
    }
    let record: serde_json::Value =
        serde_json::from_slice(&std::fs::read(work.path().join("product.json"))?)?;
    work.close()?;
    signed.bundle = out.join(name);
    signed.executable = signed.bundle.join(signed.executable.file_name().unwrap());
    let mut receipt = json!(signed);
    if let Some(products) = record.get("extension_products") {
        receipt["extension_products"] = products.clone();
    }
    receipt["signed"] = true.into();
    receipt["distributable"] = false.into();
    publication::write_pretty(stage.path().join("product.json"), &receipt)?;
    stage.publish().map_err(|e| Failure::check(e.message))?;
    Ok(signed)
}
