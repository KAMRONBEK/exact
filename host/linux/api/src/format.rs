//! The file of an installed app: a digest, a header line, its files and its payload (LLP 1231.000).
use super::*;

pub(super) const DRAG_READS: &str =
    "This Linux package lists app files to drag, and its window drags none. Build it again.";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Header<A = App> {
    pub(super) schema: Option<String>,
    pub(super) protocol: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) field_groups: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) keydown: bool,
    /// An older presenter would send neither `keycapture` nor `keyup`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) key_routes: bool,
    /// An older presenter would name no other element of a focus move.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) focus_pairs: bool,
    /// An older presenter would send no such fields of a key or a press.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) event_facts: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) settings: bool,
    pub(super) app: A,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) files: Vec<(String, usize)>,
    #[cfg(feature = "photos")]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) photos: Vec<(String, usize)>,
}

pub fn encode(app: &App, plan: &Plan) -> Result<Vec<u8>, String> {
    package(app, plan, plan.root_settings_required())
}

/// A signed update leaves out the marker of saved settings, which a runner installed before the
/// marker existed would refuse.
pub fn encode_update(app: &App, plan: &Plan) -> Result<Vec<u8>, String> {
    package(app, plan, false)
}

fn package(app: &App, plan: &Plan, settings: bool) -> Result<Vec<u8>, String> {
    let mut body = vec![0; 32];
    serde_json::to_writer(
        &mut body,
        &Header {
            protocol: package_protocol(app, plan),
            field_groups: field_groups(plan),
            keydown: keydown(plan),
            key_routes: key_routes(plan),
            focus_pairs: plan.reads_focus_pairs(),
            event_facts: plan.reads_event_facts(),
            settings,
            schema: app
                .regions
                .map(|p| p.digest().to_string())
                .or_else(|| app.binding.as_ref().map(Binding::fingerprint)),
            app,
            files: app.images.index()?,
            #[cfg(feature = "photos")]
            photos: app.images.photos.index(),
        },
    )
    .map_err(|e| e.to_string())?;
    body.push(b'\n');
    for bytes in app.images.files.values() {
        body.extend_from_slice(bytes);
    }
    #[cfg(feature = "photos")]
    app.images.photos.append(&mut body);
    match &app.payload {
        #[cfg(feature = "providers")]
        Some(Payload::Providers(data)) => data.encode(&mut body, plan)?,
        #[cfg(feature = "activities")]
        Some(Payload::Activities(entry)) => activity::encode(&mut body, entry, plan)?,
        #[cfg(feature = "activity-queries")]
        Some(Payload::ActivityQueries(entry, r)) => {
            #[cfg(feature = "app-code")]
            let allow_unbound = app.app_code.is_some();
            #[cfg(not(feature = "app-code"))]
            let allow_unbound = false;
            r.write(&mut body, allow_unbound)?;
            activity::encode(&mut body, entry, plan)?;
        }
        #[cfg(feature = "signed-live")]
        Some(Payload::Live(contract)) => {
            contract.check(app, plan, true)?;
            serde_json::to_writer(&mut body, contract).map_err(|e| e.to_string())?;
            body.push(b'\n');
            body.extend_from_slice(&plan.encode());
        }
        #[cfg(feature = "facts")]
        Some(Payload::Facts(installed)) => {
            serde_json::to_writer(&mut body, installed).map_err(|e| e.to_string())?;
            body.push(b'\n');
            body.extend_from_slice(&plan.encode());
        }
        #[cfg(feature = "queries")]
        Some(Payload::Queries(r)) => live::encode(&mut body, r, plan)?,
        #[cfg(feature = "script")]
        Some(Payload::DeviceScript(bytes, code)) => script::pack(&mut body, bytes, code),
        Some(Payload::Device(bytes)) => body.extend_from_slice(bytes),
        #[cfg(feature = "account")]
        Some(Payload::Account(account)) => account.encode(&mut body)?,
        #[cfg(feature = "script")]
        Some(Payload::Script(module)) => script::encode(&mut body, plan, module),
        #[cfg(feature = "documents")]
        Some(Payload::Documents(binding, module)) => {
            serde_json::to_writer(&mut body, binding).map_err(|e| e.to_string())?;
            body.push(b'\n');
            let plan_bytes = plan.encode();
            body.extend_from_slice(&(plan_bytes.len() as u64).to_le_bytes());
            body.extend_from_slice(&plan_bytes);
            body.extend_from_slice(module);
        }
        None => body.extend_from_slice(&plan.encode()),
    }
    let digest = Sha256::digest(&body[32..]);
    body[..32].copy_from_slice(&digest);
    Ok(body)
}

pub fn decode(bytes: &[u8]) -> Result<(App, Plan), String> {
    decode_for::<true>(bytes)
}

/// Hosts without gestures must reject the capability before linking its parser.
pub fn decode_for<const MOTION: bool>(bytes: &[u8]) -> Result<(App, Plan), String> {
    decode_desktop::<MOTION, true>(bytes)
}

pub fn decode_desktop<const MOTION: bool, const DATA: bool>(
    bytes: &[u8],
) -> Result<(App, Plan), String> {
    let (header, plan) = unpack_plan(bytes)?;
    Ok((validate_header::<MOTION, DATA>(header, &plan)?, plan))
}

pub(super) fn unpack_plan(bytes: &[u8]) -> Result<(Header, Plan), String> {
    let (header, payload) = unpack(bytes)?;
    let plan = Plan::decode(payload).map_err(|e| format!("{e:?}"))?;
    Ok((header, plan))
}

pub(super) fn unpack(bytes: &[u8]) -> Result<(Header, &[u8]), String> {
    let (digest, body) = bytes
        .split_at_checked(32)
        .ok_or("truncated Linux application")?;
    if digest != &Sha256::digest(body)[..] {
        return Err("damaged Linux application".into());
    }
    let split = body
        .iter()
        .position(|&b| b == b'\n')
        .ok_or("missing package header")?;
    let mut header: Header = serde_json::from_slice(&body[..split]).map_err(|e| e.to_string())?;
    let files = std::mem::take(&mut header.files);
    let payload = header.app.images.install(files, &body[split + 1..])?;
    #[cfg(feature = "photos")]
    let payload = header
        .app
        .images
        .photos
        .install(std::mem::take(&mut header.photos), payload)?;
    Ok((header, payload))
}

pub(super) fn validate_header<const MOTION: bool, const DATA: bool>(
    header: Header,
    p: &Plan,
) -> Result<App, String> {
    if header.app.updated_ranges {
        return Err("incompatible Linux application".into());
    }
    validate_update::<MOTION, DATA>(header, p)
}

pub(super) fn validate_update<const MOTION: bool, const DATA: bool>(
    mut header: Header,
    p: &Plan,
) -> Result<App, String> {
    if header.protocol != package_protocol(&header.app, p)
        || header.field_groups != field_groups(p)
        || header.keydown != keydown(p)
        || header.key_routes != key_routes(p)
        || header.focus_pairs != p.reads_focus_pairs()
        || header.event_facts != p.reads_event_facts()
        || (header.settings && !p.root_settings_required())
        || header.schema != header.app.binding.as_ref().map(Binding::fingerprint)
    {
        return Err("incompatible Linux application".into());
    }
    if cfg!(feature = "uniform") {
        admit::<true, DATA>(&mut header.app, p)?;
    } else {
        admit::<MOTION, DATA>(&mut header.app, p)?;
    }
    if !header.app.drag_reads.is_empty() {
        #[cfg(feature = "transfers")]
        transfers::check_reads(&header.app, p)?;
        #[cfg(not(feature = "transfers"))]
        return Err(DRAG_READS.into());
    }
    Ok(header.app)
}
