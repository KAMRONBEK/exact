pub const PACKAGE_ID: &str = "@exact/passkeys";
pub const WATCHOS: (&str, &[&str]) = (PACKAGE_ID, &[PROBE, SUPPORTED]);
pub const PROBE: &str = "getClientCapabilities";
pub const CAPABILITIES: &str = "capabilities";
pub const DETAILS: &str = "details";
pub const SIGNAL: &str = "signalCurrentUserDetails";
pub const CORE: &str = "core";
pub const CREATE: &str = "create";
pub const IMMEDIATE: &str = "preferImmediatelyAvailableCredentials";
pub const GET: &str = "get";
pub const SUPPORT: &str = "support";
pub const SUPPORTED: &str = "isSupported";
pub const CALLS: &[&str] = &[CREATE, GET];
pub const GRANT: &str = "passkeys";
pub const RP_ID: &str = "passkeys.rpId";

pub fn name_refusal(host: &str, display_name: bool) -> Option<String> {
    let remedy = match (host, display_name) {
        ("ios" | "macos", true) => {
            "Remove `displayName`. This system can update only the login name."
        }
        ("android" | "web", false) => "Supply `displayName` as well as the login name.",
        _ => return None,
    };
    Some(format!("`{SIGNAL}` on `{host}`: {remedy}"))
}

/// The domain the app's passkeys belong to. WebAuthn's relying party identifier is a
/// domain name, and a native app needs one that serves its association file over HTTPS.
pub fn rp_id(manifest: &serde_json::Value) -> Result<&str, String> {
    let value = manifest["config"][PACKAGE_ID][RP_ID]
        .as_str()
        .unwrap_or_default();
    let label = |part: &str| {
        (1..=63).contains(&part.len())
            && !part.starts_with('-')
            && !part.ends_with('-')
            && part
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    let address = value
        .rsplit('.')
        .next()
        .is_some_and(|last| last.bytes().all(|b| b.is_ascii_digit()));
    if value.len() > 253 || !value.contains('.') || address || !value.split('.').all(label) {
        return Err(format!(
            "Set {RP_ID} under config[\"{PACKAGE_ID}\"] in app.json to your site's domain in lowercase, such as example.com, without https:// or a path"
        ));
    }
    Ok(value)
}
