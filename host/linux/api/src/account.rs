//! Account packages bind one application, login configuration and origin (LLP 1231.000 D24).
use super::*;
use exact_auth_oauth::{parse_endpoint, AuthError};
pub use exact_auth_oauth::{AuthConfig, Grant, TokenRequest};
use exact_plan::collection::{Admission, CollectionPlan, ORIGIN};
use url::Url;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Transport {
    Loopback,
    Https,
}

impl Transport {
    pub fn for_issuer(issuer: &str) -> Result<Self, String> {
        if issuer.strip_prefix("http://127.0.0.1:").is_some_and(|p| {
            p.parse::<u16>()
                .is_ok_and(|port| port > 0 && port.to_string() == p)
        }) {
            return Ok(Self::Loopback);
        }
        if Url::parse(issuer).is_ok_and(|u| {
            u.scheme() == "https"
                && u.port() != Some(0)
                && u.origin().ascii_serialization() == issuer
        }) {
            return Ok(Self::Https);
        }
        Err(
            "Set auth.issuer to a canonical HTTPS origin or http://127.0.0.1 with a fixed port."
                .into(),
        )
    }
}

/// Whether an address that the app declares belongs to the issuer. It holds no secret: only a
/// header carries the token.
pub fn at_issuer(issuer: &str, address: &str) -> bool {
    address
        .strip_prefix(issuer)
        .is_some_and(|path| path.starts_with('/'))
        && !address.contains("{secret:")
        && parse_endpoint(address).is_some_and(|url| url.origin().ascii_serialization() == issuer)
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Account {
    pub auth: AuthConfig,
    pub project: Option<String>,
    #[cfg(feature = "providers")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linked: Option<Linking>,
    #[serde(skip)]
    pub envelope: Vec<u8>,
    #[cfg(feature = "script")]
    #[serde(skip)]
    pub module: Option<Vec<u8>>,
}

/// What a presenter that the app builds adds to the record.
#[cfg(feature = "providers")]
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Linking {
    /// As [`providers::Linked::input`].
    pub input: [u8; 32],
    pub script: bool,
}

pub fn links(plan: &Plan) -> exact_core_plan::Links {
    // A prebuilt presenter links no package, and `plan` has refused one there.
    #[cfg(feature = "providers")]
    let window = providers::links(plan);
    #[cfg(not(feature = "providers"))]
    let window = window_links(plan);
    exact_core_plan::Links {
        data: exact_core_link::development(plan, exact_core_plan::StyleColumn::Neutral, true).data,
        ..window
    }
}

impl Account {
    /// Whether the app builds the presenter, which then links its packages.
    pub(super) fn is_linked(&self) -> bool {
        #[cfg(feature = "providers")]
        return self.linked.is_some();
        #[cfg(not(feature = "providers"))]
        false
    }

    #[cfg(all(feature = "providers", feature = "script"))]
    pub(super) fn scripted(&self) -> bool {
        self.linked.as_ref().is_some_and(|linked| linked.script)
    }

    pub(super) fn encode(&self, bytes: &mut Vec<u8>) -> Result<(), String> {
        serde_json::to_writer(&mut *bytes, self).map_err(|e| e.to_string())?;
        bytes.push(b'\n');
        #[cfg(feature = "script")]
        if let Some(module) = &self.module {
            script::pack(bytes, &self.envelope, module);
            return Ok(());
        }
        bytes.extend_from_slice(&self.envelope);
        Ok(())
    }

    /// Only the host knows where its executable is installed. Keep project,
    /// portable and installed records disjoint even when the app IDs match.
    pub fn namespace(&self, id: &str, installed: bool, path: &Path) -> Result<String, String> {
        let mut scope = Sha256::new();
        // A changed request format, such as a new public key, keeps the account.
        let login = AuthConfig {
            token_request: None,
            ..self.auth.clone()
        };
        scope.update(serde_json::to_vec(&login).map_err(|e| e.to_string())?);
        let role = if installed {
            "installed"
        } else if let Some(project) = &self.project {
            scope.update(project.as_bytes());
            "developer"
        } else {
            scope.update(path.as_os_str().as_encoded_bytes());
            "portable"
        };
        Ok(format!("org.exact3.{role}.p{:x}.{id}", scope.finalize()))
    }

    /// `streams` holds the declared streams, a line for each.
    fn plan(
        &self,
        streams: &str,
        #[cfg(feature = "app-code")] app_code: Option<&app_code::AppCode>,
    ) -> Result<Plan, String> {
        let envelope = CollectionPlan::decode_with_account(
            &self.envelope,
            Admission::Open,
            CollectionPlan::decode_extended,
        )
        .map_err(|e| format!("Unsupported Linux account collection: {e}"))?;
        let plan = envelope.plan();
        if plan.has_kept_mutations() {
            return Err("The Linux account presenter has no kept-mutation store. Remove `keep` and use a source without `{operation}`.".into());
        }
        if envelope.account_partition().is_none()
            || envelope.declaration().authority != ORIGIN
            || plan.app_id.is_empty()
        {
            return Err(
                "Linux sign-in requires an account partition with its own application ID".into(),
            );
        }
        origin::presentation(&envelope, "an account")?;
        let auth = &self.auth;
        auth.validate().map_err(|error| match error {
            AuthError::InvalidConfig(help) => help,
            _ => "Invalid sign-in configuration",
        })?;
        let code = auth.grant == Grant::Code;
        if code && auth.callback_uri != format!("{}:/oauth", plan.app_id) {
            return Err("Set auth.callback to the app ID followed by :/oauth".into());
        }
        let issuer = &auth.issuer;
        Transport::for_issuer(issuer)?;
        if !at_issuer(issuer, &auth.token_endpoint) {
            return Err("Set auth.tokenEndpoint to an address at the issuer.".into());
        }
        if code && (!at_issuer(issuer, &auth.authorization_endpoint) || auth.scopes.is_empty()) {
            return Err(
                "Set auth.authorizationEndpoint to an address at the issuer and declare scopes."
                    .into(),
            );
        }
        if let Some(name) = super::streams::socket_names(streams).next() {
            return Err(format!(
                "Linux account apps cannot open WebSocket stream `{name}`. Use an HTTP stream with server-sent events or NDJSON."
            ));
        }
        let bearer = format!("Bearer {{secret:{}}}", auth.access_secret);
        for request in &plan.fetches {
            if plan.fetch_server(&request).is_some() && !super::remote::web_only(plan, &request) {
                let name = plan.str(plan.sources[request.source.0 as usize].name);
                return Err(format!("In a Linux app with sign-in, an argument cannot name the server of `{name}`. Write the server in its `url`, with one source for each server."));
            }
            if super::read_url(plan.str(request.url))
                && super::streams::opened(streams, plan, &request)
            {
                let kept = format!("{{secret:{}}}", auth.access_secret);
                let secret = |value: &str| value.contains("{secret:");
                let mut values = plan.fetch_parts(request.headers).map(|(_, value)| value);
                let home = at_issuer(issuer, plan.str(request.url));
                if values.any(|v| secret(v) && !home || secret(&v.replace(&kept, ""))) {
                    return Err("A Linux stream sends only auth.secret, and only to an address at the declared issuer.".into());
                }
                continue;
            }
            if plan.answers_picture(&request) {
                if !shows(plan, &request, issuer, &bearer) {
                    return Err("In a Linux app with sign-in, a source that answers `Image` is a GET. Its only headers are a fixed `Accept` and, at the declared issuer, `Authorization` with `Bearer` and auth.secret.".into());
                }
                continue;
            }
            super::remote::only_reads(plan, &request)?;
            if !super::remote::web_only(plan, &request) {
                sends(plan, &request, issuer, &bearer)?;
            }
        }
        #[cfg(feature = "script")]
        if let Some(module) = &self.module {
            if !exact_core_plan::has_app_sources(plan)
                || !self.is_linked() && !plan.modules.is_empty()
            {
                return Err("Use declared application calls without native modules for Linux account scripts.".into());
            }
            #[cfg(feature = "app-code")]
            if let Some(code) = app_code {
                app_code::verify_script(plan, module, &code.sources, false)?;
            } else {
                script::verify(plan, module, &[])?;
            }
            #[cfg(not(feature = "app-code"))]
            script::verify(plan, module, &[])?;
        }
        for (i, source) in plan.sources.iter().enumerate() {
            let name = plan.str(source.name);
            #[cfg(feature = "app-code")]
            if app_code.is_some_and(|code| code.sources.iter().any(|s| s == name))
                && !exact_plan::host_owned_source(name)
                && plan.fetch_named(name).is_none()
            {
                continue;
            }
            #[cfg(feature = "script")]
            if self.module.is_some()
                && !exact_plan::host_owned_source(name)
                && plan.fetch_named(name).is_none()
            {
                continue;
            }
            // `providers::check_modules` reads what these call.
            let module = self.is_linked() && plan.module_named(name).is_some();
            let native = module
                || exact_plan::is_account_source(name)
                || matches!(name, "exactTime" | "exactViewport" | exact_plan::FRAMES);
            let requests = plan
                .fetches
                .iter()
                .filter(|r| r.source.0 as usize == i)
                .count();
            if (!native && exact_plan::host_owned_source(name)) || requests != usize::from(!native)
            {
                return Err(format!("Unsupported Linux account source {name}"));
            }
        }
        Ok(envelope.into_plan())
    }
}

/// Whether an account's window can fetch the pictures of `request`.
fn shows(plan: &Plan, request: &exact_plan::FetchesRow, issuer: &str, bearer: &str) -> bool {
    let url = plan.str(request.url);
    let home = at_issuer(issuer, url);
    let mut signed = false;
    plan.str(request.method) == "GET"
        && plan.str(request.body).is_empty()
        && super::read_url(url)
        && !url.contains("{secret:")
        && plan.fetch_parts(request.headers).all(|(name, value)| {
            if name.eq_ignore_ascii_case("authorization") {
                return home && value == bearer && !std::mem::replace(&mut signed, true);
            }
            name.eq_ignore_ascii_case("accept") && !value.contains('{')
        })
}

/// Refuse what an account's window cannot send, by the name of its source.
fn sends(
    plan: &Plan,
    request: &exact_plan::FetchesRow,
    issuer: &str,
    bearer: &str,
) -> Result<(), String> {
    let url = plan.str(request.url);
    let (method, body) = (plan.str(request.method), plan.str(request.body));
    let name = plan.str(plan.sources[request.source.0 as usize].name);
    let fits = match method {
        "GET" => body.is_empty(),
        "POST" | "PATCH" => matches!(body, "" | "json" | "graphql"),
        _ => false,
    };
    if !fits
        || !super::read_url(url)
        || url.contains("{secret:")
        || plan.fetch_uses_operation(request)
    {
        return Err(format!("In a Linux app with sign-in, `{name}` needs GET or a JSON POST or PATCH, over HTTPS or numeric loopback HTTP, without a secret in its address."));
    }
    let mut authorized = false;
    for (header, value) in plan.fetch_parts(request.headers) {
        let signs = header.eq_ignore_ascii_case("authorization");
        if signs && std::mem::replace(&mut authorized, true) {
            return Err(format!("`{name}` sends `Authorization` twice."));
        }
        if value.contains("{secret:") {
            if !signs || value != bearer || !at_issuer(issuer, url) {
                return Err(format!("In a Linux app with sign-in, `{name}` sends auth.secret only as `{bearer}` in `Authorization`, and only to an address at the declared issuer, {issuer}."));
            }
            continue;
        }
        let set = ["accept", "content-type", super::LOOPBACK_CLIENT_HEADER];
        let set = set.iter().any(|known| header.eq_ignore_ascii_case(known));
        if set && !super::remote::request_header(plan, request, header, value) {
            return Err(format!("In a Linux app with sign-in, `{name}` cannot send this `{header}`. Omit `Accept`. A POST or PATCH takes only the `Content-Type` `application/json`, and only with a body. {CLIENT} needs numeric loopback HTTP and a fixed value of 1 to 64 letters, digits, dots, hyphens or underscores.", CLIENT = super::LOOPBACK_CLIENT_HEADER));
        }
    }
    Ok(())
}

fn check(app: &App, project: Option<&str>) -> Result<(), String> {
    if app.dev != project.is_some()
        || project
            .is_some_and(|value| value.len() != 64 || !value.bytes().all(|b| b.is_ascii_hexdigit()))
        || app.world.is_some()
        || app.regions.is_some()
    {
        return Err(
            "Linux account apps require an isolated origin without game or region providers".into(),
        );
    }
    #[cfg(feature = "pasted")]
    let pasted = app.images.pasted.is_some();
    #[cfg(not(feature = "pasted"))]
    let pasted = false;
    if pasted || !app.images.documents.is_empty() {
        return Err("The Linux window of an app with sign-in shows pictures from the package and from its requests. Remove `iframe`, and `readImage` with its pasted pictures, from its Linux entry.".into());
    }
    Ok(())
}

pub fn describe(
    root: &Path,
    envelope: Vec<u8>,
    auth: AuthConfig,
    dev: bool,
) -> Result<(App, Plan), Refusals> {
    prepare(
        root,
        envelope,
        auth,
        dev,
        #[cfg(feature = "script")]
        None,
        #[cfg(feature = "providers")]
        None,
        "",
    )
}

/// As [`describe`], with the compiled functions of the app's `app.ts`.
#[cfg(feature = "script")]
pub fn describe_script(
    root: &Path,
    envelope: Vec<u8>,
    auth: AuthConfig,
    module: Option<Vec<u8>>,
) -> Result<(App, Plan), Refusals> {
    prepare(
        root,
        envelope,
        auth,
        false,
        module,
        #[cfg(feature = "providers")]
        None,
        "",
    )
}

pub fn prepare(
    root: &Path,
    envelope: Vec<u8>,
    auth: AuthConfig,
    dev: bool,
    #[cfg(feature = "script")] module: Option<Vec<u8>>,
    #[cfg(feature = "providers")] linked: Option<[u8; 32]>,
    streams: &str,
) -> Result<(App, Plan), Refusals> {
    prepare_inner(
        root,
        envelope,
        auth,
        dev,
        #[cfg(feature = "script")]
        module,
        #[cfg(feature = "providers")]
        linked,
        streams,
        #[cfg(feature = "app-code")]
        None,
    )
}

#[cfg(feature = "app-code")]
pub fn prepare_with_app_code(
    root: &Path,
    envelope: Vec<u8>,
    auth: AuthConfig,
    dev: bool,
    #[cfg(feature = "script")] module: Option<Vec<u8>>,
    #[cfg(feature = "providers")] linked: Option<[u8; 32]>,
    streams: &str,
    code: app_code::AppCode,
) -> Result<(App, Plan), Refusals> {
    prepare_inner(
        root,
        envelope,
        auth,
        dev,
        #[cfg(feature = "script")]
        module,
        #[cfg(feature = "providers")]
        linked,
        streams,
        Some(code),
    )
}

fn prepare_inner(
    root: &Path,
    envelope: Vec<u8>,
    auth: AuthConfig,
    dev: bool,
    #[cfg(feature = "script")] module: Option<Vec<u8>>,
    #[cfg(feature = "providers")] linked: Option<[u8; 32]>,
    streams: &str,
    #[cfg(feature = "app-code")] app_code: Option<app_code::AppCode>,
) -> Result<(App, Plan), Refusals> {
    let project = if dev {
        let path = root.canonicalize().map_err(|e| e.to_string())?;
        Some(format!(
            "{:x}",
            Sha256::digest(path.as_os_str().as_encoded_bytes())
        ))
    } else {
        None
    };
    let account = Account {
        auth,
        project,
        #[cfg(feature = "providers")]
        linked: linked.map(|input| Linking {
            input,
            #[cfg(feature = "script")]
            script: module.is_some(),
            #[cfg(not(feature = "script"))]
            script: false,
        }),
        envelope,
        #[cfg(feature = "script")]
        module,
    };
    let plan = account.plan(
        streams,
        #[cfg(feature = "app-code")]
        app_code.as_ref(),
    )?;
    #[cfg(feature = "app-code")]
    let mut app = describe_with_app_code(
        root,
        &plan,
        dev,
        Some(Payload::Account(Box::new(account))),
        app_code,
    )?;
    #[cfg(not(feature = "app-code"))]
    let mut app = describe_inner(root, &plan, dev, Some(Payload::Account(Box::new(account))))?;
    app.streams = streams.into();
    check(&app, get(&app)?.project.as_deref())?;
    Ok((app, plan))
}

pub fn get(app: &App) -> Result<&Account, String> {
    match &app.payload {
        Some(Payload::Account(account)) => Ok(account),
        _ => Err("Expected a Linux account application".into()),
    }
}

pub fn decode(bytes: &[u8]) -> Result<App, String> {
    decode_with_plan::<false>(bytes).map(|v| v.0)
}

/// `MOTION` is for the presenter with a player.
pub fn decode_with_plan<const MOTION: bool>(bytes: &[u8]) -> Result<(App, Plan), String> {
    let (mut header, payload) = unpack(bytes)?;
    let split = payload
        .iter()
        .position(|&b| b == b'\n')
        .ok_or("Missing Linux account record")?;
    let mut account: Account =
        serde_json::from_slice(&payload[..split]).map_err(|_| "Invalid Linux account record")?;
    let bytes = &payload[split + 1..];
    #[cfg(feature = "script")]
    let scripted = header
        .protocol
        .starts_with(&Provider::AccountScript.protocol())
        || header
            .protocol
            .starts_with(&MotionWindow::AccountScript.presenter(true).protocol());
    #[cfg(all(feature = "script", feature = "providers"))]
    let scripted = scripted || account.scripted();
    #[cfg(feature = "script")]
    let bytes = if scripted {
        let (envelope, module) = script::split_module(bytes)?;
        account.module = Some(module.to_vec());
        envelope
    } else {
        bytes
    };
    account.envelope = bytes.to_vec();
    let plan = account.plan(
        &header.app.streams,
        #[cfg(feature = "app-code")]
        header.app.app_code.as_ref(),
    )?;
    check(&header.app, account.project.as_deref())?;
    header.app.payload = Some(Payload::Account(Box::new(account)));
    let app = validate_header::<MOTION, false>(header, &plan)?;
    Ok((app, plan))
}
