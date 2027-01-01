//! The windows of an app whose `dataActor` keeps a client (LLP 1192 D1).
use super::*;
#[cfg(feature = "app-code-direct")]
use crate::app_code::{AppCode, ScriptWithAppCode};
use crate::app_files::AppFiles;
use crate::data_actor::{self, Actor, Kept, Network, Script};
use exact_service_secrets::SecretStore;
use std::sync::Arc;

/// The client of a window with a collection and packages.
#[cfg(all(feature = "providers", feature = "origin"))]
pub(in crate::desktop) type Collected = Actor<Capability>;
#[cfg(all(feature = "providers", not(feature = "origin")))]
pub(in crate::desktop) type Collected = std::convert::Infallible;

/// What opens the client of each window. The windows share the app's folder and its secrets.
#[derive(Clone)]
pub(in crate::desktop) struct Client {
    module: Vec<u8>,
    sources: Vec<String>,
    folder: Result<PathBuf, String>,
    secrets: Arc<dyn SecretStore>,
    development: bool,
}

impl Client {
    /// Take app.ts out of `app`.
    pub fn take(app: &mut api::App) -> Result<Self, String> {
        let module = match app.payload.as_mut() {
            Some(api::Payload::Script(module)) => module,
            #[cfg(feature = "origin")]
            Some(api::Payload::DeviceScript(_, module)) => module,
            #[cfg(feature = "providers")]
            Some(api::Payload::Providers(data)) => {
                data.module.as_mut().ok_or("Missing app.ts module")?
            }
            _ => return Err("Missing app.ts module".into()),
        };
        let space = if app.dev { "dev" } else { "apps" };
        let (root, id) = (data_root()?.join("secrets").join(space), app.id.clone());
        Ok(Self {
            module: std::mem::take(module),
            sources: std::mem::take(&mut app.data_actor),
            folder: data_dir(app),
            secrets: Arc::new(Kept::new(move || {
                exact_secrets::LinuxStore::open_service(&root, &id)
            })),
            development: app.dev,
        })
    }

    fn files(&self) -> Arc<AppFiles> {
        let files = Arc::<AppFiles>::default();
        files.keep(self.folder.clone());
        files
    }

    pub fn keep(&self) -> impl data_actor::Keep {
        data_actor::keeping(Some(self.secrets.clone()))
    }

    fn start<C>(
        self,
        plan: &Plan,
        keep: impl data_actor::Keep,
    ) -> Result<(data_actor::Plain, Actor<C>), String> {
        let (files, network) = (self.files(), Network::new(self.development));
        data_actor::open(plan, self.module, self.sources, files, keep, network)
    }

    fn open(self, plan: &Plan) -> Result<Script, String> {
        let keep = self.keep();
        let (rest, actor) = self.start(plan, keep)?;
        Ok(Script { rest, actor })
    }

    #[cfg(feature = "desktop-script-app-code")]
    fn beside(
        self,
        app_code: AppCode,
        plan: &Plan,
    ) -> Result<Script<ScriptWithAppCode<Arc<AppFiles>>>, String> {
        let keep = app_code.lending(self.keep());
        let (script, actor) = self.start(plan, keep)?;
        let rest = ScriptWithAppCode { app_code, script };
        Ok(Script { rest, actor })
    }

    /// Run app.ts beside the packages of `services`, which keep the client unless the window has
    /// a `collection`.
    #[cfg(feature = "providers")]
    pub fn link(
        self,
        services: &mut crate::providers::Services,
        plan: &Plan,
        keep: impl data_actor::Keep,
        collection: bool,
    ) -> Result<Option<Collected>, String> {
        let (files, network) = (self.files(), Network::new(self.development));
        let (module, sources) = (self.module, self.sources);
        #[cfg(feature = "origin")]
        if collection {
            let actor = services.run_client(plan, module, sources, files, keep, network);
            return actor.map(Some);
        }
        let _ = collection;
        let actor = services.run_client(plan, module, sources, files, keep, network)?;
        services.keep(actor);
        Ok(None)
    }

    #[cfg(feature = "origin")]
    fn collect(
        self,
        plan: &Plan,
        input: Sender<Action>,
    ) -> Result<CollectionCalls<Capability>, String> {
        let keep = self.keep();
        let (worker, actor) = self.start(plan, keep)?;
        Ok(CollectionCalls::attach(worker, input).keeping(actor))
    }

    #[cfg(all(feature = "origin", feature = "app-code-direct"))]
    pub fn collect_beside(
        self,
        app_code: AppCode,
        plan: &Plan,
        input: Sender<Action>,
    ) -> Result<CollectionCalls<Capability>, String> {
        let keep = app_code.lending(self.keep());
        let (script, actor) = self.start(plan, keep)?;
        let calls = Box::new(ScriptWithAppCode { app_code, script });
        Ok(CollectionCalls::app_code(calls, input).keeping(actor))
    }
}

pub fn run() -> Result<(), String> {
    let provider = api::Provider::ScriptActor;
    let Some((bundle, dev, entry)) = entry::package_for::<true>(provider)? else {
        return Ok(());
    };
    let (mut app, plan) = bundle.decode(api::script::decode_actor)?;
    #[cfg(feature = "desktop-script-app-code")]
    let library = (app.app_code.is_some())
        .then(|| app_code::verify_and_digest(&app))
        .transpose()?;
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--verify")
    {
        return entry::check_surfaces(&app);
    }
    if dev && !app.dev {
        return Err("Use a development build for --dev".into());
    }
    entry.admit(&plan)?;
    let Some(entry) = entry.first(&plan, dev)? else {
        return Ok(());
    };
    let client = Client::take(&mut app)?;
    #[cfg(feature = "desktop-script-app-code")]
    if let Some((digest, path)) = library {
        let http = app.app_code.as_ref().is_some_and(|code| code.http);
        let folder = (dev && plan.router.is_some()).then(|| data_dir(&app).ok());
        let folder = folder.flatten();
        let identity = crate::app_code::AppIdentity::new(&app.id, app.dev);
        let open = move |plan: &Plan| {
            let code = AppCode::open_file(&path, Some(digest), plan, http, identity.clone())?;
            let code = code.with_dev_nav(folder.clone());
            client.clone().beside(code, plan)
        };
        return windows::run::<true, _>(app, plan, entry, dev, open);
    }
    let open = move |plan: &Plan| client.clone().open(plan);
    windows::run::<true, _>(app, plan, entry, dev, open)
}

/// The window of a device-local collection.
#[cfg(feature = "origin")]
pub fn run_collection() -> Result<(), String> {
    let provider = api::Provider::OriginScriptActor;
    origin::run_presenter::<false>(provider, true, api::origin::decode_actor, connect)
}

#[cfg(feature = "origin")]
pub(in crate::desktop) fn connect(app: &mut api::App) -> Option<Connect> {
    let client = Client::take(app);
    Some(Box::new(move |plan, input| client?.collect(plan, input)))
}
