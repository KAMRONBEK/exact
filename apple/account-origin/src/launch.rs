//! What an account product launches with (LLP 1172.026.006 §8): the account envelope the build
//! emitted, the manifest's sign-in record, the app's support directory under which each
//! account's partition lives (`Accounts/<key>/Origin`), and the engine its build selected.
use exact_auth_door::{Directories, DoorConfig, Product};
use exact_auth_oauth::AuthConfig;
use exact_engine_api::{Metrics, Platform, Viewport};
use exact_plan::collection::{Admission, CollectionPlan};
use exact_store_api::StoreDirectory;
use exact_store_file_host::NativeDirectory;
use std::{path::PathBuf, rc::Rc, sync::Arc, time::Duration};

/// The session number every engine of an account product opens on.
pub const SESSION: u64 = 1;
/// How long a partition's writer may stay silent before its start is refused.
pub const SILENT: Duration = Duration::from_secs(2);

/// The fields of the sign-in record, in order. The build writes the record from the manifest's
/// validated `auth` block: one field per line, the scopes separated by spaces, an optional UserInfo URL and second client, then one granted
/// secret per line.
pub const RECORD: [&str; 7] = [
    "issuer",
    "authorizationEndpoint",
    "tokenEndpoint",
    "clientId",
    "callback",
    "secret",
    "scopes",
];

/// The sign-in configuration and the app's granted secrets a record holds, refused with the
/// field it lacks.
pub fn read_record(record: &str) -> Result<(AuthConfig, Vec<String>), String> {
    read_provider(record).map(|(auth, grants, _, _)| (auth, grants))
}

type Provider = (
    AuthConfig,
    Vec<String>,
    Option<url::Url>,
    Option<(String, String)>,
);

pub(crate) fn read_provider(record: &str) -> Result<Provider, String> {
    if record.contains('\r') || record.contains('\0') {
        return Err("the sign-in record contains forbidden control bytes; rebuild the app from its manifest".into());
    }
    let mut lines = record.split('\n').peekable();
    let config = if let Some(line) = lines.next_if(|line| line.starts_with("password ")) {
        let config: AuthConfig = serde_json::from_str(&line["password ".len()..])
            .map_err(|_| "Invalid password configuration. Rebuild from app.json.")?;
        if config.grant != exact_auth_oauth::Grant::Password {
            return Err("Rebuild with auth.kind password.".into());
        }
        config
    } else {
        let mut field = |name: &str| {
            lines
                .next()
                .filter(|line| !line.is_empty() || name == "scopes")
                .filter(|line| !line.chars().any(char::is_control))
                .map(str::to_owned)
                .ok_or_else(|| {
                    format!("the sign-in record has no `{name}`; rebuild the app from its manifest")
                })
        };
        let [issuer, authorization_endpoint, token_endpoint, client_id, callback_uri, access_secret, scopes] =
            RECORD.map(&mut field);
        AuthConfig {
            grant: Default::default(),
            issuer: issuer?,
            authorization_endpoint: authorization_endpoint?,
            token_endpoint: token_endpoint?,
            client_id: client_id?,
            callback_uri: callback_uri?,
            access_secret: access_secret?,
            token_request: None,
            scopes: scopes?
                .split(' ')
                .filter(|s| !s.is_empty())
                .map(Into::into)
                .collect(),
        }
    };
    config.validate().map_err(|error| error.to_string())?;

    let mut user_info = None;
    if let Some(value) = lines.next_if(|line| line.starts_with("userinfo ")) {
        if config.grant == exact_auth_oauth::Grant::Password {
            return Err("Remove userInfoEndpoint from password sign-in.".into());
        }
        user_info = Some(
            exact_auth_oauth::parse_endpoint(&value["userinfo ".len()..])
                .ok_or("rebuild the app with a valid auth.userInfoEndpoint")?,
        );
    }
    let second = if let Some(line) = lines.next_if(|s| s.starts_with("client ")) {
        let (url, client) = line["client ".len()..]
            .split_once(' ')
            .ok_or("missing second client ID")?;
        if user_info.is_none()
            || !url.starts_with("https://")
            || exact_auth_oauth::parse_endpoint(url).is_none()
            || client.trim().is_empty()
            || client.chars().any(char::is_control)
        {
            return Err("invalid second client or missing UserInfo".into());
        }
        Some((client.to_owned(), url.to_owned()))
    } else {
        None
    };
    let mut grants = Vec::new();
    for line in lines.chain(std::iter::once(config.access_secret.as_str())) {
        if line.is_empty() {
            return Err("the sign-in record contains an empty grant line; rebuild the app from its manifest".into());
        }
        if exact_secrets::check_app_name(line).is_err() {
            return Err(format!(
                "the sign-in record contains invalid grant `{line}`; rebuild the app from its manifest"
            ));
        }
        if !grants.iter().any(|g| g == line) {
            grants.push(line.to_owned());
        }
    }
    Ok((config, grants, user_info, second))
}

/// The record [`read_record`] reads, for `config` and `grants`.
pub fn write_record(config: &AuthConfig, grants: &[String]) -> String {
    let scopes = config.scopes.join(" ");
    let fields = [
        &config.issuer,
        &config.authorization_endpoint,
        &config.token_endpoint,
        &config.client_id,
        &config.callback_uri,
        &config.access_secret,
        &scopes,
    ];
    let mut record = match config.grant {
        exact_auth_oauth::Grant::Code => fields.map(String::as_str).join("\n"),
        exact_auth_oauth::Grant::Password => {
            format!("password {}", serde_json::to_string(config).unwrap())
        }
    };
    for grant in grants {
        record.push('\n');
        record.push_str(grant);
    }
    record
}

/// Everything the door opens with, kept until the origin begins.
pub struct Launch<D: StoreDirectory = NativeDirectory> {
    pub config: DoorConfig,
    pub(crate) user_info: Option<url::Url>,
    pub product: Product,
    pub directories: Directories<D>,
}

/// The host's text measure: the C entry the session view lends.
pub type Measure = unsafe extern "C" fn(*const u8, usize, f32, f32, *mut Metrics);

struct Lent(Measure);

impl Platform for Lent {
    fn measure(&self, text: &str, size: f32, width: f32) -> Metrics {
        let mut metrics = Metrics {
            width: 0.,
            height: 0.,
            baseline: 0.,
        };
        // SAFETY: the host lends a measure that reads `text` for its length and writes one
        // `Metrics`, callable on the thread that pumps the origin.
        unsafe { (self.0)(text.as_ptr(), text.len(), size, width, &mut metrics) };
        metrics
    }
}

impl Launch<NativeDirectory> {
    /// The launch of the account envelope `envelope` with the sign-in record `record`, each
    /// account's partition under `base`, its engines measured by `measure` in `viewport`.
    pub fn native(
        envelope: Vec<u8>,
        record: &str,
        base: PathBuf,
        viewport: Viewport,
        measure: Measure,
    ) -> Result<Self, String> {
        let (auth, grants, user_info, second_client) = read_provider(record)?;
        let read = CollectionPlan::decode_extended;
        let opened = CollectionPlan::decode_with_account(&envelope, Admission::Open, read)
            .map_err(|error| error.to_string())?;
        #[cfg(not(target_os = "android"))]
        let row_pairs = exact_apple_session::plan_has_list(opened.plan())
            .then(exact_apple_session::default_row_pairs);
        let product = Product {
            session: SESSION,
            viewport,
            platform: Rc::new(move || Box::new(Lent(measure))),
            draw: Rc::new(draw),
            #[cfg(not(target_os = "android"))]
            row_pairs,
            #[cfg(all(target_os = "ios", not(exact_no_system_spacing)))]
            display_scale: exact_apple_session::display::scale(),
            #[cfg(all(target_vendor = "apple", exact_bundle_version))]
            delivery: exact_apple_session::bundle_delivery(),
            #[cfg(all(
                target_vendor = "apple",
                any(
                    exact_wall_clock,
                    exact_page,
                    exact_account_display,
                    exact_native_measure,
                    exact_tier2_text
                )
            ))]
            prepare: |engine| {
                // The account opens before Swift can bind the view. Defer its first fit until then.
                #[cfg(exact_native_measure)]
                engine.engine_mut().set_native_view_measure(|_, _, _| None);
                #[cfg(exact_tier2_text)]
                {
                    let plan = engine.engine().plan().clone();
                    exact_apple_session::tier2_text::install(engine.engine_mut(), &plan);
                }
                #[cfg(exact_wall_clock)]
                engine.set_wall_clock(exact_apple_session::wall_clock);
                #[cfg(all(target_os = "ios", exact_page))]
                engine.set_initial_page(scene);
                #[cfg(exact_account_display)]
                engine.set_initial_display(|id| {
                    unsafe extern "C" {
                        fn exact_account_display(id: u64) -> u32;
                    }
                    // The door opens on the main thread, before the session view exists.
                    unsafe { exact_account_display(id) }
                });
            },
        };
        let config = DoorConfig {
            second_client,
            auth,
            envelope,
            read,
            base,
            grants,
            url: "/".into(),
            silent: SILENT,
        };
        let directories = Arc::new(|partition| NativeDirectory::new(partition, Default::default()));
        Ok(Self {
            config,
            user_info,
            product,
            directories,
        })
    }
}

#[cfg(all(target_os = "ios", exact_page))]
fn scene(id: u64) -> (bool, bool) {
    unsafe extern "C" {
        fn exact_account_scene_state(id: u64, focused: *mut bool, hidden: *mut bool);
    }
    let (mut focused, mut hidden) = (false, true);
    // SAFETY: the door opens on main. Swift borrows the two outputs for this call.
    unsafe { exact_account_scene_state(id, &mut focused, &mut hidden) };
    (focused, hidden)
}

/// A fresh row key from the system's secure source.
fn draw() -> [u8; 16] {
    let mut key = [0; 16];
    getrandom::fill(&mut key).expect("the secure source refused a row key");
    key
}

#[cfg(test)]
#[path = "launch_tests.rs"]
mod tests;
