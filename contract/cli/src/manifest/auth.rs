use super::Manifest;
use crate::CompileError;
use contract_syntax::{File, Span};
use exact_data_seam::grants;
use std::collections::BTreeSet;
use std::path::Path;

/// OAuth configuration selected by the app manifest. Values here identify
/// endpoints and grants, never credentials.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub struct AuthManifest {
    /// `kind: "password"` (RFC 6749 §4.3). The authorization endpoint and the callback are
    /// empty.
    pub password: bool,
    pub issuer: String,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub user_info_endpoint: Option<String>,
    pub apple_client: Option<(String, String)>,
    pub client_id: String,
    pub scopes: Vec<String>,
    pub callback: String,
    pub secret: String,
    /// `tokenRequest` of a password sign-in, as written: the host that sends it reads it.
    pub token_request: Option<serde_json::Value>,
}

impl Manifest {
    /// The common web-target refusal for a manifest selecting native PKCE
    /// without a valid web sign-in configuration (`auth.web`, LLP 1172.009 E5).
    pub fn web_account_refusal(json: &serde_json::Value) -> Option<(String, &'static str)> {
        let kind = json.pointer("/auth/kind")?.as_str()?;
        if !matches!(kind, "oauth2-pkce" | PASSWORD) {
            return None;
        }
        match web_auth(json) {
            Ok(Some(_)) => None,
            Ok(None) if kind == PASSWORD => Some((password_unsupported("web"), WEB_FIX)),
            Ok(None) => Some((
                "`auth`: account sign-in is not yet supported on the web target".into(),
                WEB_FIX,
            )),
            Err(why) => Some((why, WEB_PATHS)),
        }
    }

    /// The web target's refusal of `plan`, built from `input`: the manifest
    /// beside it selecting native PKCE, or an account source the plan
    /// reaches. The web target does not answer account sign-in.
    pub(crate) fn web_account(plan: &exact_plan::Plan, input: &Path) -> Option<CompileError> {
        let manifest = input.parent().map(|dir| dir.join("app.json"));
        let json: Option<serde_json::Value> = manifest
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok());
        Self::web_account_of(plan, json.as_ref(), input)
    }

    /// [`Self::web_account`] with the app's manifest `json` given: what an
    /// entry built from `input` is refused by, whose source need not sit
    /// beside `app.json`.
    pub(crate) fn web_account_of(
        plan: &exact_plan::Plan,
        json: Option<&serde_json::Value>,
        input: &Path,
    ) -> Option<CompileError> {
        if json.is_some_and(|json| matches!(web_auth(json), Ok(Some(_)))) {
            return None;
        }
        let (message, fix) = match json.and_then(Self::web_account_refusal) {
            Some(refusal) => refusal,
            None => (
                format!(
                    "`{}`: account sign-in is not yet supported on the web target",
                    plan.account_call()?
                ),
                WEB_FIX,
            ),
        };
        Some(CompileError {
            pass: "target",
            id: "target-account-unsupported".into(),
            message: format!("{message}. {fix}"),
            span: Span::default(),
            file: Some(input.into()),
            related: Box::new([]),
        })
    }

    /// The refusal of `auth.kind: "password"` on a native `target` without a password sheet.
    pub(crate) fn password_refusal(&self, target: &str) -> Option<CompileError> {
        let password = self.json.pointer("/auth/kind")?.as_str()? == PASSWORD;
        (password && !matches!(target, "ios" | "macos" | "linux" | "web")).then(|| CompileError {
            pass: "target",
            id: "target-account-unsupported".into(),
            message: password_unsupported(target),
            span: Span::default(),
            file: None,
            related: Box::new([]),
        })
    }

    /// [`Self::auth`] for a build of `target`, which refuses a kind it cannot run.
    pub fn auth_on(&self, target: &str) -> Result<Option<AuthManifest>, String> {
        match self.password_refusal(target) {
            Some(refusal) => Err(refusal.message),
            None => self.auth(),
        }
    }

    /// Read and validate the sign-in configuration when the manifest selects an auth kind.
    pub fn auth(&self) -> Result<Option<AuthManifest>, String> {
        let result = Self::provider(&self.json)?;
        web_auth(&self.json)?;
        Ok(result)
    }

    fn provider(json: &serde_json::Value) -> Result<Option<AuthManifest>, String> {
        let Some(value) = json.get("auth") else {
            return Ok(None);
        };
        let mut auth = value
            .as_object()
            .ok_or("app.json auth must be an object")?
            .clone();
        if auth.is_empty()
            || (auth.len() == 1 && auth.get("scope").is_some_and(serde_json::Value::is_string))
        {
            return Ok(None);
        }
        auth.remove("web");
        let apple = auth.remove("apple");
        let scopes = auth.remove("scopes");
        let parameters = auth.remove("authorizationParameters");
        let token_request = auth.remove("tokenRequest");
        let has_resource = auth.contains_key("resource");
        let has_user_info = auth.contains_key("userInfoEndpoint");
        let mut string = |key: &str| match auth.remove(key) {
            Some(serde_json::Value::String(text)) if !text.is_empty() => Ok(text),
            _ => Err(format!("app.json auth.{key} needs a nonempty string")),
        };
        let password = match string("kind")?.as_str() {
            "oauth2-pkce" => false,
            PASSWORD => true,
            _ => return Err("app.json auth.kind must be `oauth2-pkce` or `password`".into()),
        };
        let client_id = string("clientId")?;
        if client_id.trim().is_empty() || client_id.chars().any(char::is_control) {
            return Err(
                "app.json auth.clientId must be a nonempty string without control characters"
                    .into(),
            );
        }
        let callback = if password {
            String::new()
        } else {
            string("callback")?
        };
        if !password && !callback_ok(&callback) {
            return Err("app.json auth.callback needs a private-use reverse-DNS URI scheme with a path or a DNS host, such as `com.example.app:/oauth` or `com.example.app://oauth`, without a fragment".into());
        }
        callback_query(&callback)?;
        let secret = string("secret")?;
        if !valid_secret(&secret) {
            return Err("app.json auth.secret needs a valid `secret.keep` name".into());
        }
        let mut endpoint = |key| {
            let url = string(key)?;
            if !endpoint_ok(&url) {
                return Err(format!("app.json auth.{key} needs an absolute HTTPS URL without userinfo or a fragment; HTTP is allowed only for localhost, 127.0.0.1 or [::1]"));
            }
            Ok(url)
        };
        let issuer = endpoint("issuer")?;
        let token_endpoint = endpoint("tokenEndpoint")?;
        if password {
            let browser = ["apple", "authorizationParameters"]
                .into_iter()
                .zip([apple.is_some(), parameters.is_some()])
                .find_map(|(key, given)| given.then_some(key));
            if let Some(key) = browser.or(auth.keys().next().map(String::as_str)) {
                return Err(format!(
                    "app.json auth.{key} is not a setting of a `password` sign-in; remove it"
                ));
            }
            return Ok(Some(AuthManifest {
                password,
                issuer,
                authorization_endpoint: String::new(),
                token_endpoint,
                user_info_endpoint: None,
                apple_client: None,
                client_id,
                scopes: scopes.map_or(Ok(Vec::new()), |scopes| read_scopes(Some(scopes)))?,
                callback,
                secret,
                token_request,
            }));
        }
        if token_request.is_some() {
            return Err(
                "app.json auth.tokenRequest is a setting of a `password` sign-in; remove it".into(),
            );
        }
        let mut authorization_endpoint = endpoint("authorizationEndpoint")?;
        let resource = has_resource.then(|| endpoint("resource")).transpose()?;
        let user_info_endpoint = has_user_info
            .then(|| endpoint("userInfoEndpoint"))
            .transpose()?;
        let apple_client = apple
            .map(|entry| {
                second_client(
                    entry,
                    &client_id,
                    resource.as_deref(),
                    user_info_endpoint.is_some(),
                )
            })
            .transpose()?;
        authorization_query(&mut authorization_endpoint, resource, parameters)?;
        if let Some(key) = auth.keys().next() {
            return Err(format!("app.json auth has unknown key `{key}`; remove it"));
        }
        let scopes = read_scopes(scopes)?;
        Ok(Some(AuthManifest {
            password,
            issuer,
            authorization_endpoint,
            token_endpoint,
            user_info_endpoint,
            apple_client,
            client_id,
            scopes,
            callback,
            secret,
            token_request,
        }))
    }
}

const PASSWORD: &str = "password";

fn password_unsupported(target: &str) -> String {
    format!("app.json auth.kind `password` is not yet supported on `{target}`. It signs in on iOS, macOS and Linux. Here, sign in through the browser with `oauth2-pkce` where the target supports it")
}

fn read_scopes(scopes: Option<serde_json::Value>) -> Result<Vec<String>, String> {
    scopes
        .and_then(|scopes| serde_json::from_value::<Vec<String>>(scopes).ok())
        .filter(|scopes| {
            let bad = |c: char| auth_whitespace(c) || c.is_control();
            !scopes.is_empty() && scopes.iter().all(|s| !s.is_empty() && !s.contains(bad))
        })
        .ok_or_else(|| "app.json auth.scopes needs a nonempty array of nonempty strings without whitespace or control characters".into())
}

fn second_client(
    entry: serde_json::Value,
    client: &str,
    resource: Option<&str>,
    user_info: bool,
) -> Result<(String, String), String> {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Apple {
        additional_clients: [Client; 1],
    }
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Client {
        client_id: String,
        resource: String,
    }
    let invalid = "auth.apple.additionalClients needs one other clientId, userInfoEndpoint and two HTTPS resources with distinct origins";
    let Apple {
        additional_clients: [other],
    } = serde_json::from_value(entry).map_err(|_| invalid)?;
    let primary = resource.ok_or(invalid)?;
    if !user_info
        || other.client_id.trim().is_empty()
        || other.client_id.chars().any(char::is_control)
        || other.client_id == client
        || !primary.starts_with("https://")
        || !other.resource.starts_with("https://")
        || !endpoint_ok(&other.resource)
        || exact_grants::origin_of(primary)? == exact_grants::origin_of(&other.resource)?
    {
        return Err(invalid.to_owned());
    }
    Ok((other.client_id, other.resource))
}

/// Authorize with public provider parameters. Only the resource indicator also
/// belongs on the code and refresh grants (RFC 8707).
fn authorization_query(
    endpoint: &mut String,
    resource: Option<String>,
    parameters: Option<serde_json::Value>,
) -> Result<(), String> {
    use exact_data_seam::fetch_template::encode;
    let mut names = BTreeSet::new();
    let reserved = |name: &str| {
        matches!(
            name,
            "response_type"
                | "response_mode"
                | "client_id"
                | "client_secret"
                | "client_assertion"
                | "redirect_uri"
                | "scope"
                | "state"
                | "code_challenge"
                | "code_challenge_method"
                | "nonce"
                | "request"
                | "request_uri"
                | "code"
                | "code_verifier"
                | "access_token"
                | "refresh_token"
                | "id_token"
                | "grant_type"
                | "iss"
        )
    };
    let query = endpoint.split_once('?').map_or("", |(_, q)| q);
    for pair in query.split('&').filter(|s| !s.is_empty()) {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let name = form_decoded(name);
        if reserved(&name) || !names.insert(name.clone()) {
            return Err(format!("remove the reserved or repeated parameter {name:?} from auth.authorizationEndpoint"));
        }
        if name == "resource" && !endpoint_ok(&form_decoded(value)) {
            return Err("use an absolute HTTPS URL for the resource indicator".into());
        }
    }
    let mut append = |name: &str, value: &str| {
        if !names.insert(name.to_string()) {
            return Err(format!("set auth parameter {name:?} only once"));
        }
        endpoint.push(if endpoint.contains('?') { '&' } else { '?' });
        endpoint.push_str(name);
        endpoint.push('=');
        endpoint.push_str(&encode(value));
        Ok(())
    };
    if let Some(resource) = resource {
        append("resource", &resource)?;
    }
    if let Some(params) = parameters {
        let params = params
            .as_object()
            .ok_or("auth.authorizationParameters needs an object of strings")?;
        for (name, value) in params {
            if reserved(name)
                || name == "resource"
                || name.is_empty()
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b))
            {
                return Err(format!(
                    "remove reserved or invalid auth.authorizationParameters key {name:?}"
                ));
            }
            let value = value.as_str().filter(|s| !s.is_empty() && !s.chars().any(char::is_control))
                .ok_or_else(|| format!("auth.authorizationParameters.{name} needs a nonempty string without control characters"))?;
            append(name, value)?;
        }
    }
    Ok(())
}

/// An additional resource at the same issuer, bound to its own API origin.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[allow(missing_docs)]
pub struct WebClient {
    pub client_id: String,
    pub resource: String,
    pub origin: String,
}

fn api_origin(value: &str) -> bool {
    endpoint_ok(value)
        && value.split_once("://").is_some_and(|(_, authority)| {
            !authority
                .strip_suffix('/')
                .unwrap_or(authority)
                .contains(['/', '?', '%', '{', '}'])
        })
}

/// A backend cookie session or a browser public client (LLP 1172.009 E5).
/// A public client's account calls are local to its dedicated worker.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub struct WebAuth {
    pub pkce: Option<AuthManifest>,
    pub additional_clients: Vec<WebClient>,
    pub origin: String,
    pub issuer: String,
    pub session: String,
    pub sign_in: String,
    pub sign_out: String,
}

/// The fix for a web build of an account app without `auth.web`.
pub const WEB_FIX: &str = "Add `auth.web` with kind `cookie-session` and same-origin `session`, `signIn` and `signOut` paths, remove the account declaration, or build for a native host";
/// The fix for an `auth.web` path the web target refuses.
pub const WEB_PATHS: &str = "Give `auth.web` paths on the account origin, such as `/auth/session`";

/// `auth.web` read from the manifest `json`: none when absent, or why it is
/// refused. All three operations share an account origin.
pub fn web_auth(json: &serde_json::Value) -> Result<Option<WebAuth>, String> {
    let Some(web) = json.pointer("/auth/web") else {
        return Ok(None);
    };
    let mut web = web
        .as_object()
        .ok_or("app.json auth.web must be an object")?
        .clone();
    let origin = match web.remove("origin") {
        None => String::new(),
        Some(serde_json::Value::String(value)) if api_origin(&value) => value.trim_end_matches('/').to_string(),
        _ => return Err("app.json auth.web.origin needs an HTTPS origin without a path or query (HTTP only on loopback)".into()),
    };
    let mut string = |key: &str| match web.remove(key) {
        Some(serde_json::Value::String(text)) if !text.is_empty() => Ok(text),
        _ => Err(format!("app.json auth.web.{key} needs a nonempty string")),
    };
    let kind = string("kind")?;
    if kind == "oauth2-pkce" {
        let client =
            string("clientId").map_err(|why| format!("{why} for auth.web.kind oauth2-pkce"))?;
        let additional_clients = match web.remove("additionalClients") {
            Some(rows) => serde_json::from_value::<Vec<WebClient>>(rows)
                .map_err(|error| format!("auth.web.additionalClients: {error}"))?,
            None => Vec::new(),
        };
        if origin.is_empty()
            || client.trim().is_empty()
            || client.chars().any(char::is_control)
            || !web.is_empty()
        {
            return Err("Give auth.web kind, a public clientId, the API origin and optional additionalClients".into());
        }
        let mut provider =
            Manifest::provider(json)?.ok_or("auth.web needs auth.kind oauth2-pkce")?;
        if provider.password {
            return Err("Use auth.web.kind `cookie-session` with auth.kind `password`".into());
        }
        if provider.user_info_endpoint.is_none() {
            return Err("Set auth.userInfoEndpoint for browser OAuth sign-in".into());
        }
        let mut origins = BTreeSet::from([exact_grants::origin_of(&origin)?]);
        for other in &additional_clients {
            if other.client_id.trim().is_empty()
                || other.client_id.chars().any(char::is_control)
                || !endpoint_ok(&other.resource)
                || !api_origin(&other.origin)
                || !origins.insert(exact_grants::origin_of(&other.origin)?)
            {
                return Err("Each auth.web.additionalClients entry needs a public clientId, an absolute HTTPS resource and a distinct API origin".into());
            }
        }
        provider.client_id = client;
        return Ok(Some(WebAuth {
            issuer: provider.issuer.clone(),
            pkce: Some(provider),
            additional_clients,
            session: format!("{origin}/.exact/session"),
            sign_in: format!("{origin}/.exact/sign-in"),
            sign_out: format!("{origin}/.exact/sign-out"),
            origin,
        }));
    }
    if kind != "cookie-session" {
        return Err("app.json auth.web.kind must be `cookie-session` or `oauth2-pkce`".into());
    }
    let mut path = |key: &str| {
        let url = string(key)?;
        if !same_origin_path(&url) {
            return Err(format!("app.json auth.web.{key} needs a path on the account origin, such as `/auth/session`, without a scheme, host, `//`, `\\`, percent escape, `.` or `..` segment, or fragment"));
        }
        Ok(format!("{origin}{url}"))
    };
    let issuer = json
        .pointer("/auth/issuer")
        .and_then(serde_json::Value::as_str)
        .filter(|issuer| endpoint_ok(issuer))
        .ok_or("app.json auth.web needs auth.issuer, an absolute HTTPS URL (HTTP only for localhost, 127.0.0.1 or [::1])")?;
    let auth = WebAuth {
        pkce: None,
        additional_clients: Vec::new(),
        issuer: issuer.into(),
        session: path("session")?,
        sign_in: path("signIn")?,
        sign_out: path("signOut")?,
        origin,
    };
    if let Some(key) = web.keys().next() {
        return Err(format!(
            "app.json auth.web has unknown key `{key}`; remove it"
        ));
    }
    Ok(Some(auth))
}

/// A path the browser resolves against the configured origin.
fn same_origin_path(url: &str) -> bool {
    let path = url.split('?').next().unwrap_or_default();
    url.starts_with('/')
        && !url.starts_with("//")
        && url_text_ok(url)
        && !url.contains('%')
        && path.split('/').skip(1).all(|s| !matches!(s, "." | ".."))
}

impl AuthManifest {
    /// The kept-secret grant derived from the manifest.
    pub fn secret_grant(&self) -> String {
        format!("secret.keep {}", self.secret)
    }
}

pub(crate) fn valid_secret(name: &str) -> bool {
    !name.is_empty()
        && !name.contains(char::is_whitespace)
        && grants::validate(&format!("secret.keep {name}")).is_ok()
}

fn auth_whitespace(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

fn url_text_ok(url: &str) -> bool {
    !url.contains(['#', '\\']) && !url.contains(|c: char| auth_whitespace(c) || c.is_control())
}

fn endpoint_ok(url: &str) -> bool {
    let Some((_, rest)) = url.split_once("://") else {
        return false;
    };
    let authority = rest.split(['/', '?']).next().unwrap_or_default();
    let host_end = authority
        .find(']')
        .map(|i| i + 1)
        .or_else(|| authority.find(':'))
        .unwrap_or(authority.len());
    let host = &authority[..host_end];
    url_text_ok(url)
        && !authority.is_empty()
        && !authority.contains(['@', '*', '"', '\''])
        && exact_grants::origin_of(url).is_ok_and(|origin| {
            origin.scheme == "https"
                || (origin.scheme == "http"
                    && (matches!(host, "127.0.0.1" | "[::1]")
                        || host.eq_ignore_ascii_case("localhost")))
        })
}

/// A private-use callback (RFC 8252 §7.1): a reverse-DNS scheme, then `:/` and
/// a nonempty path, or `://` and a DNS host, which some providers require of a
/// redirect URI. The host is DNS labels alone, so it carries no userinfo, port
/// or percent escape. An empty host is refused: `scheme:///path` names no
/// host, and the account link reads it as `scheme:/path`.
pub(super) fn callback_ok(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once(":/") else {
        return false;
    };
    let Some((first, labels)) = scheme.split_once('.') else {
        return false;
    };
    let located = match rest.strip_prefix('/') {
        Some(authority) => authority
            .split(['/', '?'])
            .next()
            .is_some_and(|host| host.split('.').all(dns_label)),
        None => !rest.is_empty(),
    };
    first.starts_with(|c: char| c.is_ascii_alphabetic())
        && dns_label(first)
        && labels.split('.').all(dns_label)
        && located
        && url_text_ok(url)
}

/// The names a provider's answer carries in the callback's query (RFC 6749
/// §4.1.2, RFC 9207 §2), as the account link lists them.
const ANSWER_FIELDS: [&str; 6] = [
    "code",
    "state",
    "iss",
    "error",
    "error_description",
    "error_uri",
];

/// What the account link refuses of a callback's own query: a name the
/// provider's answer carries, or a name twice. A name is read as the link's
/// URL parser reads it, form-decoded, so an escaped spelling is the same name.
pub(super) fn callback_query(url: &str) -> Result<(), String> {
    let query = url.split_once('?').map_or("", |(_, query)| query);
    let mut names = BTreeSet::new();
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let name = form_decoded(pair.split('=').next().unwrap_or_default());
        if ANSWER_FIELDS.contains(&name.as_str()) {
            return Err(format!("app.json auth.callback's query names {name:?}, which the provider's answer carries; remove it"));
        }
        if let Some(name) = names.replace(name) {
            return Err(format!(
                "app.json auth.callback's query names {name:?} twice; keep one"
            ));
        }
    }
    Ok(())
}

/// `text` decoded as `application/x-www-form-urlencoded`: `+` is a space and
/// `%` with two hexadecimal digits is a byte, read as UTF-8 with U+FFFD for
/// each sequence that is not.
fn form_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let digit = |at: usize| {
        bytes
            .get(at)
            .and_then(|&byte| char::from(byte).to_digit(16))
    };
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        match (byte, digit(at + 1), digit(at + 2)) {
            (b'%', Some(high), Some(low)) => {
                decoded.push((high * 16 + low) as u8);
                at += 2;
            }
            (b'+', ..) => decoded.push(b' '),
            _ => decoded.push(byte),
        }
        at += 1;
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

fn dns_label(label: &str) -> bool {
    !label.is_empty()
        && !label.starts_with('-')
        && !label.ends_with('-')
        && label
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
}

impl CompileError {
    /// The construct an `app-auth-required` refusal names, for a target that
    /// refuses account sign-in with its own remedy rather than this one's.
    pub fn auth_required_construct(&self) -> Option<&str> {
        (self.id == "app-auth-required")
            .then(|| self.message.rsplit_once(" for ").map(|(_, name)| name))
            .flatten()
    }
}

fn auth_required(name: &str, span: Span) -> CompileError {
    CompileError {
        pass: "app",
        id: "app-auth-required".into(),
        message: format!("Add an `auth` block to app.json with `kind: oauth2-pkce` for `{name}`"),
        span,
        file: None,
        related: Box::new([]),
    }
}

// Child resources can be refused before a plan exists. Report the missing
// manifest at the imported account declaration alongside the type refusal.
pub(crate) fn missing_imported_account(root: &Path, file: &File) -> Option<CompileError> {
    let resource = file
        .components
        .iter()
        .skip(1)
        .flat_map(|c| &c.resources)
        .find(|r| r.source == "exactAccount" && r.span.source_id != 0)?;
    Manifest::read(root)
        .ok()?
        .auth()
        .ok()?
        .is_none()
        .then(|| auth_required(&resource.source, resource.span))
}

// An API copies a shared header to each endpoint. Report the first refused
// secret at each declaration, even if the header contains several placeholders.
fn check_headers(
    file: &File,
    granted: impl Fn(&contract_syntax::SourceDecl, &str) -> bool,
    refusal: impl Fn(&str, Span) -> CompileError,
) -> Result<(), Vec<CompileError>> {
    let mut seen = BTreeSet::new();
    let errors: Vec<_> = file
        .sources
        .iter()
        .flat_map(|source| {
            contract_lower::header_secrets(source).filter(|(name, _)| !granted(source, name))
        })
        .filter(|(_, span)| seen.insert(*span))
        .map(|(name, span)| refusal(name, span))
        .collect();
    errors.is_empty().then_some(()).ok_or(errors)
}

// java.net.URI reads the written host. Require the spelling the grant parser
// compares, including compressed IPv6 and ASCII labels for international names.
fn fixed_https_origin(url: &str) -> Option<String> {
    let origin = exact_grants::origin_of(url).ok()?;
    let (scheme, rest) = url.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("https") || origin.port == 0 {
        return None;
    }
    let host = origin.host;
    let authority = rest.split(['/', '?', '#']).next()?;
    let explicit = format!("{host}:{}", origin.port);
    let implicit = origin.port == 443 && authority.eq_ignore_ascii_case(&host);
    if !implicit && !authority.eq_ignore_ascii_case(&explicit) {
        return None;
    }
    if !host.starts_with('[') && host.parse::<std::net::Ipv4Addr>().is_err() {
        let dns = host.strip_suffix('.').unwrap_or(&host);
        let valid_suffix = dns
            .rsplit_once('.')
            .is_none_or(|(_, last)| last.starts_with(|c: char| c.is_ascii_alphabetic()));
        if !valid_suffix || !dns.split('.').all(dns_label) {
            return None;
        }
    }
    Some(format!("https://{explicit}"))
}

impl Manifest {
    /// The API origin both the Android compiler and the staged account provider use.
    pub fn android_bearer_origin(&self) -> Result<String, String> {
        self.json.pointer("/auth/resource")
            .and_then(|v| v.as_str())
            .and_then(fixed_https_origin)
            .ok_or_else(|| "Set auth.resource to an HTTPS URL with an ASCII DNS name or canonical IP address for Android bearer headers".into())
    }
}

fn check_kept_header_owners(
    file: &File,
    sources: &crate::sources::Sources,
) -> Result<(), Vec<CompileError>> {
    use contract_syntax::Stmt;
    fn sends(body: &[Stmt], mutation: &str, protected: &BTreeSet<&str>) -> bool {
        body.iter().any(|stmt| match stmt {
            Stmt::Send { target, source, .. } => {
                target == mutation && protected.contains(source.as_str())
            }
            _ => stmt
                .blocks()
                .into_iter()
                .any(|block| sends(block, mutation, protected)),
        })
    }
    let protected: BTreeSet<_> = file
        .sources
        .iter()
        .filter(|source| contract_lower::header_secrets(source).next().is_some())
        .map(|source| source.name.as_str())
        .collect();
    for component in &file.components {
        for mutation in &component.mutations {
            let Some(keep) = &mutation.keep else { continue };
            if matches!(keep.owner, None | Some(contract_syntax::Expr::None(_)))
                && (mutation
                    .closes
                    .as_ref()
                    .is_some_and(|close| protected.contains(close.source.as_str()))
                    || component
                        .actions
                        .iter()
                        .any(|action| sends(&action.body, &mutation.name, &protected)))
            {
                return Err(vec![sources.resolve(CompileError {
                    pass: "target",
                    id: "type-keep-owner-required".into(),
                    message: format!("A kept write to `{}` uses a secret header. Write `for some(userId)` after the duration, where `userId` identifies the signed-in user.", mutation.name),
                    span: keep.span,
                    file: None,
                    related: Box::new([]),
                })]);
            }
        }
    }
    Ok(())
}

pub(crate) fn check_unsealed_headers(
    host: &str,
    root: &Path,
    file: &File,
    sources: &crate::sources::Sources,
    manifest: &Manifest,
    plan: &exact_plan::Plan,
) -> Result<(), Vec<CompileError>> {
    let local = host == "macos"
        && file
            .collections()
            .iter()
            .any(|c| c.served.is_none() && c.partition.is_none());
    if local && plan.has_kept_mutations() {
        check_kept_header_owners(file, sources)?;
    }
    let declarations = std::cell::LazyCell::new(|| {
        #[cfg(feature = "ts-imports")]
        if let Ok(source) = std::fs::read_to_string(root.join("app.ts")) {
            return exact_js_admit::check_app_grants(&source)
                .ok()
                .flatten()
                .map(|export| export.secrets.join("\n"))
                .unwrap_or_default();
        }
        if root.join("data/Cargo.toml").is_file() && !root.join("app.ts").exists() {
            crate::grants::data_grants(root).unwrap_or_default()
        } else {
            String::new()
        }
    });
    let kept = std::cell::LazyCell::new(|| grants::parse(&declarations).ok());
    let android = std::cell::LazyCell::new(|| {
        if host != "android" || plan.account_call().is_none() {
            return None;
        }
        let auth = manifest.auth_on(host).ok()??;
        auth.user_info_endpoint?;
        Some((auth.secret, manifest.android_bearer_origin().ok()?))
    });
    check_headers(
        file,
        |source, name| {
            let Some(fetch) = plan.fetch_named(&source.name) else {
                return false;
            };
            // A source shared with a regular resource has `streamed` set to false.
            let streamed = plan.resources.iter().any(|r| {
                plan.str(r.source) == source.name
                    && manifest.json["event_streams"]
                        .get(plan.str(r.name))
                        .is_some()
            });
            if local {
                return !streamed
                    && valid_secret(name)
                    && manifest.json["auth"]["secret"].as_str() != Some(name)
                    && manifest
                        .json
                        .pointer("/app/id")
                        .and_then(|id| id.as_str())
                        .is_some_and(|id| !id.is_empty())
                    && kept.as_ref().is_some_and(|g| {
                        g.secrets().any(|grant| grant == name)
                            && !g.presence().any(|(protected, _)| protected == name)
                    })
                    && fixed_https_origin(plan.str(fetch.url)).is_some();
            }
            let Some((secret, origin)) = android.as_ref() else {
                return false;
            };
            let mut headers = plan.fetch_parts(fetch.headers).filter(|(key, value)| {
                key.eq_ignore_ascii_case("Authorization") || value.contains("{secret:")
            });
            !streamed
                && name == secret
                && fixed_https_origin(plan.str(fetch.url)).as_ref() == Some(origin)
                && headers.next().is_some_and(|(key, value)| {
                    key.eq_ignore_ascii_case("Authorization")
                        && value == format!("Bearer {{secret:{secret}}}")
                })
                && headers.next().is_none()
        },
        |name, span| {
            let message = if local && manifest.json["auth"]["secret"].as_str() == Some(name) {
                format!("`{name}` is the token of this app's account. To send it from a local Mac collection, add `partition account keep-sealed` to the collection.")
            } else if local {
                format!("To send `{name}` from a local Mac collection, set app.id, declare `secret.keep {name}` without user presence in app.ts and use a non-streaming HTTPS source with a fixed origin.")
            } else if host == "android" {
                format!("Android cannot fill `{name}` here. Remove the header or use exactAccount() and one Authorization header with `Bearer {{secret:{name}}}` on an HTTP source without streaming. Set auth.secret to that name and auth.resource to an HTTPS URL on the source's origin. Use an ASCII DNS name (Punycode for international names) or a canonical IP address on both.")
            } else if host == "web" {
                format!("The web host cannot fill this app's source secret header with the kept secret `{name}`. Remove the header and use an `auth.web` cookie session with a same-origin backend that adds it.")
            } else {
                format!("The `{host}` host cannot fill the kept secret `{name}` for this app. Remove the header or use an account-capable host with `partition account keep-sealed` and `auth` in app.json.")
            };
            sources.resolve(CompileError {
                pass: "target",
                id: "target-secret-header".into(),
                message,
                span,
                file: None,
                related: Box::new([]),
            })
        },
    )
}

pub(crate) fn check_build(
    input: &Path,
    root: &Path,
    file: &File,
    plan: &exact_plan::Plan,
    manifest: Option<&Manifest>,
    sources: &crate::sources::Sources,
) -> Result<(), Vec<CompileError>> {
    let refusal = |id: &str, message: String, span| CompileError {
        pass: "app",
        id: id.into(),
        message,
        span,
        file: Some(
            if id == "app-manifest" {
                input
            } else {
                sources.path(span)
            }
            .into(),
        ),
        related: Box::new([]),
    };
    let auth = manifest
        .map(Manifest::auth)
        .transpose()
        .map_err(|why| vec![refusal("app-manifest", why, Span::point(1, 1))])?;
    let Some(auth) = auth.flatten() else {
        let used = file
            .collections()
            .iter()
            .find_map(|decl| Some(("partition account keep-sealed", decl.partition?.span)))
            .or_else(|| {
                let name = plan.account_call()?;
                let span = crate::grants::source_use(file, name, false);
                Some((name, span.unwrap_or(file.components[0].span)))
            });
        return used.map_or(Ok(()), |(name, span)| {
            Err(vec![sources.resolve(auth_required(name, span))])
        });
    };
    if let Some(m) = file
        .components
        .iter()
        .flat_map(|c| &c.mutations)
        .find(|m| m.keep.as_ref().is_some_and(|k| k.owner.is_none()))
    {
        return Err(vec![refusal(
            "type-keep-owner-required",
            "This app has sign-in. Add `for` with the account's string identity to `keep`.".into(),
            m.keep.as_ref().unwrap().span,
        )]);
    }
    let implicit = auth.secret_grant();
    let implicit = grants::parse(&implicit).expect("the manifest validates the secret grant");
    let explicit = std::cell::LazyCell::new(|| crate::grants::kept_names(root));
    let granted = |_: &contract_syntax::SourceDecl, name: &str| {
        valid_secret(name)
            && (implicit.secrets().any(|secret| secret == name)
                || explicit.iter().any(|secret| secret == name))
    };
    check_headers(file, granted, |name, span| {
        refusal("app-auth-source-secret", format!("Source secret `{name}` needs a valid `secret.keep {name}` grant or the name in app.json auth.secret"), span)
    })
}

#[test]
fn android_bearer_checks_the_lowered_stream_even_in_a_child() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/account");
    let mut manifest = Manifest::read(&root).unwrap();
    manifest.json["auth"]["resource"] = "https://example.org/books".into();
    manifest.json["auth"]["userInfoEndpoint"] = "https://id.example.org/user".into();
    let source = r#"type Account = { state: string }
source profile() -> string:
  url "https://example.org/me"
  header "Authorization" "Bearer {secret:auth.access_token}"
component App:
  resource account = exactAccount() as shape Account
  view:
    Reader()
component Reader:
  resource event = profile() as shape string
  view:
    text event
"#;
    let (file, sources) = crate::sources::load(&root.join("app.contract"), source, &root).unwrap();
    let plan = crate::compile(source).unwrap();
    check_unsealed_headers("android", Path::new("."), &file, &sources, &manifest, &plan).unwrap();
    // The manifest separately requires a root stream. Exercise header admission
    // directly on the child resource that the plan actually contains.
    let event = plan
        .resources
        .iter()
        .find(|r| plan.str(r.source) == "profile")
        .unwrap();
    manifest.json["event_streams"] =
        serde_json::json!({(plan.str(event.name)):{"on_event":"record"}});
    let errors =
        check_unsealed_headers("android", Path::new("."), &file, &sources, &manifest, &plan)
            .unwrap_err();
    assert_eq!(errors[0].id, "target-secret-header");
}
