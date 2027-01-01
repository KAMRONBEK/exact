//! Exercise the account presenter with a private provider and disposable data.
use exact_auth_door::DoorConfig;
use exact_auth_oauth::{AuthConfig, Grant};
use exact_auth_test_idp::{Call, IdpConfig, TestIdp};
use exact_plan::collection::CollectionPlan;

use std::{sync::mpsc::Sender, time::Duration};

pub struct Notebook {
    pub config: DoorConfig,
    pub provider: TestIdp,
    pub data: tempfile::TempDir,
}

pub const NOTES: &str = include_str!("../../../../apps/notes/release/app.contract");

/// A PNG of one pixel.
pub const DOT: &[u8] = b"\x89PNG\x0d\x0a\x1a\x0a\x00\x00\x00\x0dIHDR\x00\x00\x00\x01\x00\x00\x00\x01\x08\x02\x00\x00\x00\x90wS\xde\x00\x00\x00\x0c\
    IDATx\x9cc\xb8\xe0\xa0\x00\x00\x03\x14\x011\xf7\xbf\xccV\x00\x00\x00\x00IEND\xaeB`\x82";

pub fn notebook(source: &str) -> Result<Notebook, String> {
    notebook_with(
        source,
        include_str!("../../../../apps/notes/release/app.json"),
        &[],
    )
}

/// `tables` holds the app's files in the folder `strings`.
pub fn notebook_with(
    source: &str,
    manifest: &str,
    tables: &[(&str, &str)],
) -> Result<Notebook, String> {
    notebook_at("", source, manifest, tables)
}

/// [`notebook`] with `manifest`, whose access tokens last `access_ttl`.
pub fn notebook_lasting(
    access_ttl: Duration,
    source: &str,
    manifest: &str,
) -> Result<Notebook, String> {
    open("", Some(access_ttl), None, source, manifest, &[])
}

/// [`notebook_with`], whose provider passes the requests below `/api/app/` to `service`.
#[allow(dead_code)]
pub fn notebook_serving(
    service: Sender<Call>,
    source: &str,
    manifest: &str,
    files: &[(&str, &str)],
) -> Result<Notebook, String> {
    open("", None, Some(service), source, manifest, files)
}

/// The provider's endpoints and the addresses in the files begin with the path `mount`.
pub fn notebook_at(
    mount: &'static str,
    source: &str,
    manifest: &str,
    tables: &[(&str, &str)],
) -> Result<Notebook, String> {
    open(mount, None, None, source, manifest, tables)
}

fn open(
    mount: &'static str,
    access_ttl: Option<Duration>,
    service: Option<Sender<Call>>,
    source: &str,
    manifest: &str,
    tables: &[(&str, &str)],
) -> Result<Notebook, String> {
    let project = tempfile::tempdir().map_err(|e| e.to_string())?;
    let root = project.path();
    let provider = TestIdp::spawn(IdpConfig {
        accounts: vec!["north".into(), "south".into()],
        mount,
        access_ttl,
        service,
        picture: Some(DOT),
        api_key: manifest.contains("tokenRequest").then_some("public-key"),
        allowed_callback_schemes: vec!["com.exact.notebookauth".into()],
        ..Default::default()
    })
    .map_err(|e| e.to_string())?;
    let issuer = provider.issuer();
    let files = [("app.json", manifest), ("app.contract", source)];
    for (name, source) in files.iter().chain(tables) {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        let source = source
            .replace("8787/oauth/", &format!("8787{mount}/oauth/"))
            .replace("8787/api/", &format!("8787{mount}/api/"))
            .replace("http://127.0.0.1:8787", issuer);
        std::fs::write(path, source).map_err(|e| e.to_string())?;
    }
    let contract::PortCompiled::Collection(c) =
        contract::compile_path_ported_for_target(&root.join("app.contract"), "linux")
            .map_err(|e| format!("{e:?}"))?
    else {
        return Err("missing account collection".into());
    };
    let manifest = contract::Manifest::read(root)?;
    let auth = manifest.auth()?.ok_or("missing account configuration")?;
    let config = DoorConfig {
        second_client: None,
        grants: vec![auth.secret.clone()],
        auth: AuthConfig {
            grant: match auth.password {
                true => Grant::Password,
                false => Grant::Code,
            },
            issuer: auth.issuer,
            authorization_endpoint: auth.authorization_endpoint,
            token_endpoint: auth.token_endpoint,
            client_id: auth.client_id,
            scopes: auth.scopes,
            callback_uri: auth.callback,
            access_secret: auth.secret,
            token_request: auth
                .token_request
                .map(serde_json::from_value)
                .transpose()
                .map_err(|error| error.to_string())?,
        },
        envelope: c.envelope,
        read: CollectionPlan::decode_extended,
        base: root.to_owned(),
        url: "/".into(),
        silent: Duration::from_secs(10),
    };
    Ok(Notebook {
        config,
        provider,
        data: project,
    })
}
