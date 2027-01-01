//! A linked presenter accepts only its own app and provider inputs (LLP 1231.000 D29).
use super::*;
use exact_module_schema::local::{
    clipboard, links_call, local_network, login_item, provider_interface, request_slice,
    NOTIFICATIONS, REQUEST_PERMISSION, STATUS,
};

pub fn reminders(plan: &Plan) -> bool {
    plan.modules
        .iter()
        .any(|m| provider_interface(plan.str(m.package)) == NOTIFICATIONS)
}

pub fn login_item(plan: &Plan) -> bool {
    let mut modules = plan.modules.iter();
    modules.any(|m| provider_interface(plan.str(m.package)) == login_item::PACKAGE_ID)
}

/// Whether the app calls the clipboard package or `copyText`.
pub fn clipboard(plan: &Plan) -> bool {
    let mut modules = plan.modules.iter();
    exact_core_plan::clipboard_writer_required(plan)
        || modules.any(|m| provider_interface(plan.str(m.package)) == clipboard::PACKAGE_ID)
}

/// Whether the app calls a package that the window of its collection links.
pub fn beside_collection(plan: &Plan) -> bool {
    reminders(plan) || clipboard(plan) || login_item(plan)
}

pub fn describe(root: &Path, p: &Plan, dev: bool, input: [u8; 32]) -> Result<App, Refusals> {
    Linked {
        input,
        ..Default::default()
    }
    .describe(root, p, dev)
}

#[derive(Clone, Debug, Default)]
pub struct Linked {
    pub input: [u8; 32],
    pub collection: Option<Vec<u8>>,
    pub module: Option<Vec<u8>>,
    /// The worker that answers the other sources of the app.
    #[cfg(feature = "queries")]
    pub queries: Option<live::Receipt>,
}

impl Linked {
    pub fn describe(self, root: &Path, plan: &Plan, dev: bool) -> Result<App, Refusals> {
        describe_inner(root, plan, dev, Some(Payload::Providers(self)))
    }

    #[cfg(feature = "app-code")]
    pub fn describe_with_app_code(
        self,
        root: &Path,
        plan: &Plan,
        dev: bool,
        app_code: Option<app_code::AppCode>,
    ) -> Result<App, Refusals> {
        describe_with_app_code(root, plan, dev, Some(Payload::Providers(self)), app_code)
    }

    /// The collection before the app is described. [`origin::collection`] reads a described app.
    pub fn envelope_for(
        &self,
        has_app_code: bool,
    ) -> Result<Option<exact_plan::collection::CollectionPlan>, String> {
        self.collection
            .as_deref()
            .map(|bytes| origin::validated(bytes, self.module.is_some() || has_app_code, true))
            .transpose()
    }

    /// Whether a worker answers the sources that no package does.
    pub(super) fn has_queries(&self) -> bool {
        #[cfg(feature = "queries")]
        return self.queries.is_some();
        #[cfg(not(feature = "queries"))]
        false
    }

    pub(super) fn encode(&self, body: &mut Vec<u8>, plan: &Plan) -> Result<(), String> {
        body.extend_from_slice(&self.input);
        body.push(match self.has_queries() {
            true => QUERIES,
            false => self.collection.is_some() as u8,
        });
        let module = self.module.as_deref().unwrap_or_default();
        body.extend_from_slice(&(module.len() as u64).to_le_bytes());
        body.extend_from_slice(module);
        #[cfg(feature = "queries")]
        if let Some(receipt) = &self.queries {
            return live::encode(body, receipt, plan);
        }
        if let Some(bytes) = &self.collection {
            body.extend_from_slice(bytes);
        } else {
            body.extend_from_slice(&plan.encode());
        }
        Ok(())
    }
}

/// Says that the receipt of a query worker precedes the plan.
const QUERIES: u8 = 2;

/// The digest of the sources that the presenter of `app` links.
pub fn input(app: &App) -> Option<[u8; 32]> {
    match &app.payload {
        Some(Payload::Providers(data)) => Some(data.input),
        #[cfg(feature = "account")]
        Some(Payload::Account(account)) => Some(account.linked.as_ref()?.input),
        _ => None,
    }
}

/// Bind `app` to the finished presenter.
pub fn bind(app: &mut App, input: [u8; 32]) {
    match &mut app.payload {
        Some(Payload::Providers(data)) => data.input = input,
        #[cfg(feature = "account")]
        Some(Payload::Account(account)) => {
            if let Some(linked) = &mut account.linked {
                linked.input = input;
            }
        }
        _ => {}
    }
}

/// How a window with reminders or a collection links its services.
pub struct WindowServices {
    pub features: &'static [&'static str],
    pub lock: &'static str,
    /// What the app uses, for a refusal.
    pub uses: &'static str,
}

impl WindowServices {
    /// The row for an app with reminders, or with a collection that uses the clipboard or the
    /// login item.
    pub fn select(plan: &Plan, collection: bool, script: bool) -> Self {
        // app.ts brings the commands' dependencies, so its lockfiles fit both windows.
        if !reminders(plan) {
            let commands = clipboard(plan) || origin::commands(plan);
            let (features, lock): (&[_], _) = match (script, commands) {
                (false, false) => (&["origin"], "origin-Provider.lock"),
                (false, true) => (&["commands", "origin"], "commands-origin-Provider.lock"),
                (true, false) => (&["script", "origin"], "script-origin-Provider.lock"),
                (true, true) => (
                    &["commands", "script", "origin"],
                    "script-origin-Provider.lock",
                ),
            };
            return Self {
                features,
                lock,
                uses: match clipboard(plan) {
                    true => "the clipboard in an app with a collection",
                    false => "the login item in an app with a collection",
                },
            };
        }
        let commands = match collection {
            true => origin::commands(plan),
            false => presenter::window_commands(plan),
        };
        let (features, lock): (&[_], _) = match (collection, script, commands) {
            (false, false, false) => (&["notifications"], "Provider.lock"),
            (false, false, true) => (&["commands", "notifications"], "commands-Provider.lock"),
            (true, false, false) => (&["notifications", "origin"], "origin-Provider.lock"),
            (true, false, true) => (
                &["commands", "notifications", "origin"],
                "commands-origin-Provider.lock",
            ),
            (false, true, false) => (&["notifications", "script"], "script-Provider.lock"),
            (false, true, true) => (
                &["commands", "notifications", "script"],
                "script-Provider.lock",
            ),
            (true, true, false) => (
                &["notifications", "script", "origin"],
                "script-origin-Provider.lock",
            ),
            (true, true, true) => (
                &["commands", "notifications", "script", "origin"],
                "script-origin-Provider.lock",
            ),
        };
        Self {
            features,
            lock,
            uses: NOTIFICATIONS,
        }
    }

    /// An account signs in with the client that also reads its profile.
    #[cfg(feature = "account")]
    fn account(plan: &Plan, script: bool) -> Self {
        let (features, lock): (&[_], _) = match script {
            false => (&["commands", "account"], "commands-account-Provider.lock"),
            true => (
                &["commands", "script", "account"],
                "script-account-Provider.lock",
            ),
        };
        Self {
            features,
            lock,
            uses: match clipboard(plan) {
                true => "the clipboard in an app with an account",
                false => "the login item in an app with an account",
            },
        }
    }

    pub fn for_app(app: &App, plan: &Plan) -> Option<Self> {
        let data = match &app.payload {
            Some(Payload::Providers(data)) => data,
            #[cfg(feature = "account")]
            Some(Payload::Account(account)) => {
                let linked = account.linked.as_ref()?;
                return Some(Self::account(plan, linked.script));
            }
            _ => return None,
        };
        let collection = data.collection.is_some();
        (reminders(plan) || collection)
            .then(|| Self::select(plan, collection, data.module.is_some()))
    }

    pub(super) fn collection(&self) -> bool {
        let mut features = self.features.iter();
        features.any(|f| matches!(*f, "origin" | "account"))
    }

    // The script feature compiles command support even for windows that never attach it.
    pub fn commands(&self) -> bool {
        self.features.contains(&"commands")
    }

    pub fn check(&self, plan: &Plan, remote_images: bool) -> Result<(), String> {
        let uses = |other: &dyn Fn(&str) -> bool| {
            let mut modules = plan.modules.iter();
            modules.any(|m| other(provider_interface(plan.str(m.package))))
        };
        let omit = if self.collection() && reads_page(plan) {
            "exactPage"
        } else if remote_images || !self.features.contains(&"account") && !plan.fetches.is_empty() {
            "network requests and remote images"
        } else if self.features.contains(&"account") && images::pastes(plan) {
            "readImage"
        } else if self.collection() && opens_windows(plan) {
            "openWindow"
        } else if !plan.views.is_empty()
            || uses(&|package| {
                !matches!(
                    package,
                    NOTIFICATIONS | clipboard::PACKAGE_ID | login_item::PACKAGE_ID
                )
            })
        {
            "other native modules and views"
        } else {
            return Ok(());
        };
        Err(format!("To use {} on Linux, omit {omit}.", self.uses))
    }
}

pub(super) fn validate(app: &App, plan: &Plan) -> Result<(), String> {
    check_modules(app, plan)?;
    let data = match &app.payload {
        Some(Payload::Providers(data)) => data,
        // `Account::plan` has checked its requests and app.ts.
        #[cfg(feature = "account")]
        Some(Payload::Account(_)) => return Ok(()),
        _ => return Err("Missing Linux module binding".into()),
    };
    if data.has_queries() {
        if data.collection.is_some() || data.module.is_some() {
            return Err("Linux Rust queries need an app without a collection or app.ts.".into());
        }
        if !exact_core_plan::has_app_sources(plan) {
            return Err(
                "Linux live Rust expects a resource or a mutation that the data crate answers"
                    .into(),
            );
        }
    }
    if data.collection.is_some() && !beside_collection(plan) {
        return Err(
            "Use only local reminders, the clipboard and the login item with Linux collections."
                .into(),
        );
    }
    #[cfg(feature = "app-code")]
    if let Some(code) = &app.app_code {
        if let Some(module) = &data.module {
            #[cfg(not(feature = "script"))]
            {
                let _ = module;
                return Err("Use a Linux provider linked with app.ts.".into());
            }
            #[cfg(feature = "script")]
            {
                if data.collection.is_none() && (app.images.remote() || !plan.fetches.is_empty()) {
                    return Err("To use app.ts beside the clipboard or native modules on Linux, omit network requests and remote images.".into());
                }
                app_code::verify_script(plan, module, &code.sources, script::keeps_client(app))?;
                return Ok(());
            }
        }
        if !data.has_queries() {
            if let Some(missing) = exact_core_plan::app_source_names(plan)
                .find(|name| !code.sources.iter().any(|s| s == name))
            {
                return Err(format!(
                    "Linux compiled app code package does not list declared source `{missing}`"
                ));
            }
        }
        return if data.collection.is_some() {
            Ok(())
        } else {
            network(app, plan)
        };
    }
    if data.collection.is_some() || data.module.is_some() {
        #[cfg(not(feature = "script"))]
        if data.module.is_some() {
            return Err("Use a Linux provider linked with app.ts.".into());
        }
        #[cfg(feature = "script")]
        if let Some(module) = &data.module {
            let keeps = script::keeps_client(app);
            if keeps {
                script::IbexAppCarrier::verify_sending_and_keeping(plan, module, &[])?;
            }
            if data.collection.is_some() {
                if !keeps {
                    script::verify(plan, module, &[])?;
                }
            } else if app.images.remote() || !plan.fetches.is_empty() {
                return Err("To use app.ts beside the clipboard or native modules on Linux, omit network requests and remote images.".into());
            } else {
                script::validate(app, plan, module, &[])?;
            }
        }
        return Ok(());
    }
    network(app, plan)
}

fn check_modules(app: &App, plan: &Plan) -> Result<(), String> {
    if app.provider(plan) != Provider::Providers
        || plan
            .views
            .iter()
            .any(|v| !plan.str(v.package).starts_with("local/"))
        || app.workspace.is_some()
        || plan.modules.iter().any(|m| {
            if provider_interface(plan.str(m.package)) == NOTIFICATIONS {
                return !plan.str(m.package).starts_with("local/")
                    || m.live
                    || m.send == (plan.str(m.declared) == STATUS)
                    || match plan.str(m.declared) {
                        "scheduleLocal" => !plan.str(m.request).starts_with("schema:local:"),
                        "cancelLocal" => !plan.str(m.request).starts_with("schema:dismiss:"),
                        "setAppBadge" | "clearAppBadge" => {
                            !plan.str(m.request).starts_with("schema:badge:")
                        }
                        STATUS => !plan.str(m.request).starts_with("schema:status:"),
                        REQUEST_PERMISSION => {
                            !plan.str(m.request).starts_with("schema:permission:")
                        }
                        _ => true,
                    };
            }
            let declared = plan.str(m.declared);
            if plan.str(m.package) == format!("local/{}", clipboard::PACKAGE_ID) {
                let slice = request_slice(plan.str(m.request)).unwrap_or_default();
                return m.live != (declared == clipboard::CHANGES)
                    || !links_call(clipboard::PACKAGE_ID, slice, declared, "linux");
            }
            if provider_interface(plan.str(m.package)) == local_network::PACKAGE_ID {
                return !plan.str(m.package).starts_with("local/")
                    || !m.live
                    || declared != local_network::NEARBY
                    || !plan.str(m.request).starts_with("schema:core:");
            }
            if provider_interface(plan.str(m.package)) == login_item::PACKAGE_ID {
                return !plan.str(m.package).starts_with("local/")
                    || m.live != (declared == "loginItem")
                    || !plan.str(m.request).starts_with("schema:core:");
            }
            let own = plan.str(m.package).starts_with("local/");
            (m.live && !own)
                || !(own || exact_core_plan::clipboard_module(plan, m))
                || !plan.str(m.request).starts_with("schema:core:")
        })
    {
        return Err(
            "Use Linux providers for the operations, streams and views of local modules, for local reminders and app badges, for the clipboard, for nearbyServices or for the login item.".into(),
        );
    }
    Ok(())
}

pub fn links(plan: &Plan) -> exact_core_plan::Links {
    exact_core_plan::Links {
        clipboard: Some(exact_core_plan::admit_clipboard::<true>),
        ..window_links(plan)
    }
    .with_clipboard_writer(exact_core_plan::clipboard_writer_required(plan))
}

pub fn check_identity(bytes: &[u8], expected: [u8; 32]) -> Result<(), String> {
    if Sha256::digest(bytes)[..] != expected {
        return Err("Linux executable and application come from different builds".into());
    }
    Ok(())
}

pub fn decode(bytes: &[u8], expected: [u8; 32]) -> Result<(App, Plan), String> {
    check_identity(bytes, expected)?;
    let (mut header, payload) = unpack(bytes)?;
    let (input, rest) = payload
        .split_first_chunk::<32>()
        .ok_or("missing Linux module identity")?;
    let (&collection, rest) = rest
        .split_first()
        .filter(|(flag, _)| **flag <= 1 || cfg!(feature = "queries") && **flag == QUERIES)
        .ok_or("invalid Linux provider payload")?;
    let (size, rest) = rest
        .split_first_chunk::<8>()
        .ok_or("missing Linux module size")?;
    let (code, bytes) = rest
        .split_at_checked(u64::from_le_bytes(*size) as usize)
        .ok_or("truncated Linux module")?;
    #[cfg(feature = "queries")]
    let (queries, bytes) = if collection == QUERIES {
        let (receipt, bytes) = live::Receipt::parse(bytes, Provider::Providers)?;
        (Some(receipt), bytes)
    } else {
        (None, bytes)
    };
    let linked = Linked {
        #[cfg(feature = "queries")]
        queries,
        input: *input,
        module: (!code.is_empty()).then(|| code.to_vec()),
        collection: (collection == 1).then(|| bytes.to_vec()),
    };
    let plan = match linked.envelope_for(header.app.has_app_code())? {
        Some(envelope) => envelope.into_plan(),
        None => Plan::decode(bytes).map_err(|e| format!("{e:?}"))?,
    };
    header.app.payload = Some(Payload::Providers(linked));
    Ok((validate_header::<true, true>(header, &plan)?, plan))
}

pub use super::images::Saved;

pub type Decoder = std::sync::Arc<
    dyn Fn(&[u8], (u32, u32)) -> Option<Result<(Raster, (u32, u32)), String>>
        + Send
        + Sync
        + std::panic::RefUnwindSafe,
>;

impl Saved {
    /// What can decode the picture of `source`. A file that a module saved is for that module
    /// alone. The others go to each module in the order of their names, until one knows the format.
    pub fn decoder(&self, source: &str) -> Option<Decoder> {
        if own_file(source) {
            return self.decoders.get(Self::owner(source)?).cloned();
        }
        let all: Vec<_> = self.decoders.values().cloned().collect();
        let ask = move |file: &[u8], cover| all.iter().find_map(|decode| decode(file, cover));
        (!self.decoders.is_empty()).then(|| std::sync::Arc::new(ask) as Decoder)
    }

    pub fn owner(source: &str) -> Option<&str> {
        let (slug, _) = source.strip_prefix("app:/data/modules/")?.split_once('/')?;
        Some(slug)
    }

    /// Whether a module can get the file of `source`. A recognized file stays with its decoder
    /// even if damaged or over budget.
    pub fn accepts(source: &str, bytes: &[u8]) -> bool {
        use image::ImageFormat::*;
        if heif(bytes) {
            return heif_fits(bytes).is_ok() && heif_size(bytes).is_ok();
        }
        let most = if own_file(source) {
            STILL_BYTES
        } else {
            8 << 20
        };
        bytes.len() <= most && !matches!(image::guess_format(bytes), Ok(Png | Jpeg | WebP))
    }
}
