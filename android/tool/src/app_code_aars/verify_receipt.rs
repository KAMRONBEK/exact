use super::{hex, KotlinAarsReceipt, RECEIPT_ASSET};
use crate::native_views::resources::Receipt as ResourceReceipt;
use crate::{verify, Result};
use std::collections::{HashMap, HashSet};
use std::path::Path;

pub(crate) fn verify_cleartext_and_network(
    tree: &str,
    entries: &HashMap<&str, &[u8]>,
    ibc_bytes: Option<&[u8]>,
    app_code_plain_http: &exact_grants::PlainHttp,
    allow_cleartext: bool,
    app_dir: Option<&Path>,
    kotlin_aars: Option<&KotlinAarsReceipt>,
    read_xml: impl FnOnce(&str) -> Result<String>,
) -> Result<()> {
    let author_cleartext = kotlin_aars.is_some_and(|k| k.author_cleartext);
    if author_cleartext {
        if let Some(app) = app_dir {
            reject_if!(!app.join("AndroidManifest.xml").is_file() =>
                "{RECEIPT_ASSET} claims author cleartext without a root AndroidManifest.xml");
        }
    }
    crate::hybrid_verify::check_cleartext(tree, allow_cleartext || author_cleartext)?;
    if kotlin_aars.is_some_and(|k| k.custom_network_security_config) {
        let named = verify::attribute(
            tree,
            "      E: application ",
            "networkSecurityConfig(0x01010527)",
        );
        reject_if!(named.is_none_or(|v| v.is_empty()) =>
            "{RECEIPT_ASSET} declares custom networkSecurityConfig, but AndroidManifest.xml omits it");
        return Ok(());
    }
    crate::native_views::network::verify_with_app_code(
        tree,
        entries,
        ibc_bytes,
        app_code_plain_http,
        allow_cleartext,
        read_xml,
    )
}

pub(crate) fn parse_and_verify_resources(
    bytes: Option<&[u8]>,
    app_dir: Option<&Path>,
    dex_classes: &HashSet<String>,
    resources: ResourceReceipt,
    inventory: Option<&[u8]>,
    modules: Option<&[u8]>,
) -> Result<Option<KotlinAarsReceipt>> {
    let parsed = parse_receipt(bytes, app_dir, dex_classes)?;
    verify_resources(resources, inventory, modules, parsed.as_ref())?;
    Ok(parsed)
}

pub(crate) fn parse_receipt(
    bytes: Option<&[u8]>,
    app_dir: Option<&Path>,
    dex_classes: &HashSet<String>,
) -> Result<Option<KotlinAarsReceipt>> {
    let Some(bytes) = bytes else {
        return Ok(None);
    };
    let has_entry = dex_classes.contains("ExactAppEntry")
        || dex_classes
            .iter()
            .any(|c| c.starts_with("exact.module.") && c.ends_with(".ExactAppEntry"));
    reject_if!(dex_classes.contains("exact.app.JniBridge") && !has_entry =>
        "The Kotlin bridge requires ExactAppEntry in DEX. Rebuild the app.");
    if let Some(app) = app_dir {
        reject_if!(!has_entry
            && !app.join("AndroidManifest.xml").is_file()
            && exact_library_build::android_dependency_inputs(app)?.is_empty() =>
            "{RECEIPT_ASSET} present without AndroidManifest.xml or Android dependencies (violates P9)");
    }
    let parsed: KotlinAarsReceipt =
        serde_json::from_slice(bytes).map_err(|e| format!("{RECEIPT_ASSET}: {e}"))?;
    reject_if!(parsed.is_empty() => "Empty {RECEIPT_ASSET}. Rebuild the app.");
    reject_if!(!parsed.services.is_empty() && parsed.service_order.is_none() =>
        "Rebuild the APK with this version of Exact to record module-first service order in {RECEIPT_ASSET}.");
    reject_if!(parsed.service_order.is_some() && parsed.services.is_empty() =>
        "Unexpected service order without providers in {RECEIPT_ASSET}. Rebuild the app.");
    Ok(Some(parsed))
}

pub(crate) fn verify_resources(
    resources: ResourceReceipt,
    inventory: Option<&[u8]>,
    modules: Option<&[u8]>,
    kotlin_aars: Option<&KotlinAarsReceipt>,
) -> Result<()> {
    if let Some(expected_files) = kotlin_aars.and_then(|k| k.resources.as_ref()) {
        if &resources.files != expected_files {
            bail!("compiled Android resources disagree with {RECEIPT_ASSET}");
        }
        return Ok(());
    }
    resources.verify(inventory, modules)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn verify_components_and_services(
    dex_classes: &HashSet<String>,
    modules: Option<&[u8]>,
    resource_inventory: Option<&[u8]>,
    notice_digest: Option<[u8; 32]>,
    components: Option<[u8; 32]>,
    services: &crate::native_views::Services,
    keep: Option<&[u8]>,
    kotlin_aars: Option<&KotlinAarsReceipt>,
) -> Result<()> {
    let Some(kaars) = kotlin_aars else {
        return crate::native_views::check_release_class(
            dex_classes,
            modules,
            resource_inventory,
            notice_digest,
            components,
            services,
            keep,
        );
    };

    let mut remaining_services = services.clone();
    subtract_services(dex_classes, &mut remaining_services, kaars)?;

    let module_components = if let Some(expected_hex) = &kaars.components {
        let got = components.map(|h| hex(&h));
        reject_if!(got.as_ref() != Some(expected_hex) =>
            "Android manifest components disagree with {RECEIPT_ASSET} (expected {expected_hex}, got {got:?}).");
        kaars.module_components
    } else {
        reject_if!(kaars.module_components.is_some() && kaars.module_components != components =>
            "Android module components disagree with {RECEIPT_ASSET}. Rebuild the app.");
        components
    };

    crate::native_views::check_release_class(
        dex_classes,
        modules,
        resource_inventory,
        notice_digest,
        module_components,
        &remaining_services,
        keep,
    )
}

pub(crate) fn subtract_services(
    dex_classes: &HashSet<String>,
    services: &mut crate::native_views::Services,
    kaars: &KotlinAarsReceipt,
) -> Result<()> {
    for name in services.keys().chain(services.values().flatten()) {
        reject_if!(!dex_classes.contains(name) => "Missing service class {name} in Android DEX.");
    }
    for (service, additions) in &kaars.services {
        let Some(found) = services.get_mut(service) else {
            bail!("Missing service descriptor META-INF/services/{service} expected by {RECEIPT_ASSET}.");
        };
        reject_if!(additions.is_empty() || !found.ends_with(additions)
            || found.iter().collect::<HashSet<_>>().len() != found.len() =>
            "META-INF/services/{service} disagrees with {RECEIPT_ASSET}.");
        found.truncate(found.len() - additions.len());
        if found.is_empty() {
            services.remove(service);
        }
    }
    Ok(())
}
