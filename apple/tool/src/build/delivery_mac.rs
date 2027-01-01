//! What a Mac build records for its signed updates, and what it checks first.
use super::*;

pub use exact_delivery::{mac_plan_binding, mac_plan_name};

/// Records the Mac host features a build linked in its bundled `delivery.json`, bound to the
/// `plan.bin` and `vectors.bin` it ships. The installed app and the signer refuse an update
/// whose list names a feature the installed executable lacks (LLP 1172.014 E2).
pub fn record_mac_host<'a>(
    bootstrap: &[u8],
    linked: impl IntoIterator<Item = &'a str>,
    bundle: &Path,
    (source, plan): (&exact_plan::Plan, &[u8]),
    vectors: &[u8],
) -> Result<Vec<u8>> {
    use exact_delivery::{DeliveryBootstrap, FEATURE_HOSTS, MAC_HOST, VECTORS};
    let mut cfg: DeliveryBootstrap = serde_json::from_slice(bootstrap)?;
    let caps = &mut cfg.linked_capabilities;
    if caps.iter().any(|cap| cap.starts_with("host.macos.")) {
        return Err("delivery.json cannot declare host.macos capabilities; the Mac build records the features it links".into());
    }
    caps.insert(MAC_HOST.into());
    file_grants(caps, MAC_HOST, bundle, source)?;
    caps.extend(linked.into_iter().map(|name| format!("{MAC_HOST}.{name}")));
    let [host, _] = &FEATURE_HOSTS;
    if caps.contains(exact_delivery::MAC_ORIGIN) {
        if caps.contains("host.macos.v1.core.ibex_carrier") {
            caps.insert(mac_plan_binding(
                "app.ibc",
                &fs::read(bundle.join("app.ibc"))?,
            ));
        }
        let opened = crate::selection::open_collection(plan)?;
        let layout = exact_engine_origin::installation_layout(&opened)?;
        let clock = exact_engine_origin::ClockEntries::for_plan(&opened).bits();
        let stamps = exact_engine_origin::notebook_write_stamps(&opened);
        caps.insert(format!(
            "{MAC_HOST}.collection#{}",
            digest(format!("{layout} {clock} {stamps}"))
        ));
    }
    let files = [
        (exact_delivery::mac_plan_name(caps), plan),
        (VECTORS, vectors),
    ];
    caps.extend(
        host.plan_files(
            &files
                .map(|(name, bytes)| (name.to_owned(), blob(bytes)))
                .into(),
        ),
    );
    let bytes = serde_json::to_vec(&cfg).map_err(|e| format!("serialize delivery.json: {e}"))?;
    DeliveryBootstrap::parse_and_validate(&bytes)
        .map_err(|e| format!("generated delivery.json: {e}"))?;
    Ok(bytes)
}

pub fn check_mac(
    plan: &exact_plan::Plan,
    app_dir: &Path,
    standalone: bool,
) -> Option<(&'static str, String)> {
    let (key, missing) = if exact_core_plan::calls_command(plan, exact_core_plan::MAC_RELAUNCH) {
        ("command.relaunch", "To use relaunch() on macOS, add a signed delivery.json beside app.contract and build a standalone app.")
    } else if let Some(key) = exact_core_plan::delivery_check_key(plan) {
        (key, "To use deliveryCheck() or checkStatus on macOS, add a signed delivery.json beside app.contract and build a standalone app.")
    } else {
        return configured(app_dir)
            .err()
            .map(|error| ("delivery.json", error.to_string()));
    };
    check_request(plan, key, missing, || {
        configured(app_dir).map(|enabled| standalone && enabled)
    })
}
