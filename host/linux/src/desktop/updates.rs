//! Signed content for Linux GTK (LLP 1231.000 D30).
use super::*;
use api::delivery::package::{self, SCHEMA};
use exact_core_plan::host_facts::DeliveryFacts;
use exact_delivery::{
    encode_hex,
    host::{HostConfig, HostSession, SignedUpdateMetadata, BUNDLE_JSON_LIMIT, METADATA_JSON_LIMIT},
    ActiveRelease, Blob, BundleManifest, Delivery, DeliveryBootstrap, EmbeddedBundle,
    PriorTermination, ReleaseId, SignedUpdate,
};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::Path,
    sync::Arc,
    time::{Instant, SystemTime},
};

#[cfg(all(feature = "vulkan-canvas", feature = "signed-network"))]
pub(super) mod drawing;
mod health;
#[cfg(feature = "signed-live")]
pub(in crate::desktop) mod live;
#[cfg(feature = "signed-network")]
mod online;
mod refused;
#[cfg(feature = "signed-live")]
pub use api::delivery::package::EVOLUTION;
pub(super) use health::{Release, Witness};
use refused::{Failure, RefusedReason::*};

const ASSET: &str = "app.exact";

/// A launcher supplies its own baked bootstrap and embedded file receipt.
/// An update changes neither the presenter nor the installed binary identity.
#[cfg_attr(feature = "signed-network", derive(Clone))]
pub struct Installation {
    entry: LaunchUrl,
    #[cfg(feature = "signed-network")]
    online: bool,
    #[cfg(feature = "signed-network")]
    origin: String,
    config: HostConfig,
    presenter: api::Provider,
    installed: DeliveryFacts,
    /// The installed app has a status item, so that one copy of it runs.
    #[cfg(feature = "tray")]
    status_item: bool,
    #[cfg(feature = "app-code")]
    installed_app_code: Option<[u8; 32]>,
    #[cfg(feature = "signed-live")]
    name: String,
    #[cfg(feature = "signed-live")]
    hint_delays: [Option<u16>; 2],
}

struct Content {
    app: api::App,
    plan: exact_plan::Plan,
    catalogue: vector::Catalogue,
    facts: DeliveryFacts,
}

fn decode(bytes: &[u8], presenter: api::Provider, id: &str) -> Result<Content, String> {
    let (app, plan) = package::decode(bytes, presenter, id)?;
    app.check_client(cfg!(feature = "script-actor"))?;
    if api::sounds::used(&plan) {
        return Err(api::sounds::UPDATES.into());
    }
    let catalogue = vector::decode(&app)?;
    vector::symbols(&app.images)?;
    let facts = api::delivery::installed(&app)
        .map(|v| v.facts())
        .unwrap_or_default();
    Ok(Content {
        app,
        plan,
        catalogue,
        facts,
    })
}

fn replaces(plan: &exact_plan::Plan) -> Result<(), String> {
    exact_core_plan::native_tables::admit_replacement(plan).map_err(|e| format!("Linux {e}"))
}

fn detail(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn timestamp() -> Option<u64> {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs())
}

impl Installation {
    /// Call before starting GTK. Use a private directory owned by this user.
    pub fn open(
        bootstrap: &[u8],
        embedded: Blob,
        directory: &Path,
        private: &Path,
    ) -> Result<Self, String> {
        Self::inspect(bootstrap, embedded, directory)?.bind(private)
    }

    fn bind(mut self, private: &Path) -> Result<Self, String> {
        let meta = private.symlink_metadata().map_err(detail)?;
        if !meta.is_dir()
            || meta.uid() != rustix::process::geteuid().as_raw()
            || meta.mode() & 0o077 != 0
            || private.canonicalize().map_err(detail)? != private
        {
            return Err(
                "Use an absolute, private Linux update directory owned by the current user.".into(),
            );
        }
        self.config.store_root = private.join(&self.config.store_root);
        Ok(self)
    }

    fn inspect(bootstrap: &[u8], embedded: Blob, directory: &Path) -> Result<Self, String> {
        let (boot, _) = DeliveryBootstrap::parse_for_launch(bootstrap).map_err(detail)?;
        let presenter = package::installed_profile(&boot, embedded)?;
        let config = Self::configuration(&boot, embedded, directory, presenter)?;
        let data = read_embedded(&config)?;
        let embedded = decode(&data, presenter, &boot.domain)?;
        #[cfg(feature = "app-code")]
        let installed_app_code = if let Some(code) = &embedded.app.app_code {
            health::compiled(presenter, code.http)?;
            let lib = directory.join(api::app_code::FILE);
            code.check(&lib)?;
            Some(code.digest_bytes()?)
        } else {
            None
        };
        Ok(Self {
            entry: LaunchUrl::default(),
            #[cfg(feature = "signed-network")]
            origin: boot.origin,
            #[cfg(feature = "signed-network")]
            online: false,
            config,
            presenter,
            installed: embedded.facts,
            #[cfg(feature = "tray")]
            status_item: api::status_item(&embedded.plan),
            #[cfg(feature = "app-code")]
            installed_app_code,
            #[cfg(feature = "signed-live")]
            name: embedded.app.name,
            #[cfg(feature = "signed-live")]
            hint_delays: embedded.app.hint_delays,
        })
    }

    fn configuration(
        boot: &DeliveryBootstrap,
        embedded: Blob,
        directory: &Path,
        _presenter: api::Provider,
    ) -> Result<HostConfig, String> {
        let scope =
            serde_json::to_vec(&(&boot.domain, &boot.channel, &boot.target)).map_err(detail)?;
        let root = std::path::PathBuf::from(encode_hex(Sha256::digest(scope).into()));
        let assets = [(ASSET.into(), embedded)].into();
        #[cfg(feature = "signed-live")]
        let assets = live::embedded(&boot.target, directory, assets)?;
        Ok(boot.into_host_config(root, directory.to_owned(), SCHEMA, assets))
    }

    pub(super) fn validate(&self, bytes: &[u8]) -> Result<(), String> {
        #[cfg(all(feature = "vulkan-canvas", feature = "signed-network"))]
        if self.presenter == api::Provider::DrawingActivities {
            return self.drawing(bytes).map(drop);
        }
        let content = self.content(bytes)?;
        replaces(&content.plan)?;
        // An update brings no files, so its videos play the installed ones.
        api::videos::held(&self.config.embedded_dir, &content.plan).map_err(Into::into)
    }

    fn content(&self, bytes: &[u8]) -> Result<Content, String> {
        let content = decode(bytes, self.presenter, &self.config.bootstrap.domain)?;
        if content.facts != self.installed {
            return Err(
                "Keep the installed version and build number in a Linux content update.".into(),
            );
        }
        #[cfg(feature = "app-code")]
        if content.app.app_code.is_some() != self.installed_app_code.is_some() {
            return Err("Keep compiled app code matching the installed Linux binary.".into());
        }
        Ok(content)
    }

    /// Check a signed release and select it for future openings. Existing
    /// sessions keep their generation. Call this off the GTK thread.
    pub fn install(&self, metadata: &[u8], package: &[u8]) -> Result<ReleaseId, String> {
        self.install_at(metadata, package, timestamp)
            .map_err(|failure| failure.detail)
    }

    fn install_at(
        &self,
        metadata: &[u8],
        package: &[u8],
        now: impl Fn() -> Option<u64>,
    ) -> Result<ReleaseId, Failure> {
        let mut store = self.store()?;
        let before = store.selection().map_err(Failure::of(0))?.release;
        let installed = self.install_in(&mut store, metadata, package, now);
        match &installed {
            Ok(id) if before == ActiveRelease::Staged(*id) => {}
            Ok(_) => refused::keep(&store, None),
            Err(failure) => failure.record(&store),
        }
        installed
    }

    fn install_in(
        &self,
        store: &mut Delivery,
        metadata: &[u8],
        package: &[u8],
        now: impl Fn() -> Option<u64>,
    ) -> Result<ReleaseId, Failure> {
        let (id, blob) = self.stage(store, metadata, now())?;
        let refused = Failure::of(id.sequence);
        exact_delivery::verify_blob(package, blob).map_err(&refused)?;
        self.validate(package)
            .map_err(|e| Failure::new(Incompatible, id.sequence, e))?;
        store
            .stage_blob(id, blob.sha256, package)
            .map_err(&refused)?;
        store
            .activate_at(id, SCHEMA.writes, now)
            .map_err(&refused)?;
        Ok(id)
    }

    fn store(&self) -> Result<Delivery, String> {
        let cfg = &self.config;
        read_embedded(cfg)?;
        Delivery::open(
            &cfg.store_root,
            cfg.envelope.clone(),
            EmbeddedBundle {
                directory: cfg.embedded_dir.clone(),
                schema: SCHEMA,
                assets: Arc::new(cfg.embedded_assets.clone()),
            },
            cfg.bootstrap.clone().into_trust_state(),
        )
        .map_err(detail)
    }

    fn stage(
        &self,
        store: &mut Delivery,
        metadata: &[u8],
        now: Option<u64>,
    ) -> Result<(ReleaseId, Blob), Failure> {
        if metadata.len() > METADATA_JSON_LIMIT {
            let detail = "Linux update exceeds the signed metadata limit.";
            return Err(Failure::new(Signature, 0, detail));
        }
        let meta: SignedUpdateMetadata =
            serde_json::from_slice(metadata).map_err(|e| Failure::new(Signature, 0, e))?;
        let roots: Vec<_> = meta.root_chain.iter().map(String::as_bytes).collect();
        let update = SignedUpdate {
            now,
            root_chain: &roots,
            timestamp: meta.timestamp.as_deref().map(str::as_bytes),
            targets: meta.targets.as_bytes(),
            manifest: meta.manifest.as_bytes(),
        };
        let cfg = &self.config;
        let id = store
            .stage_published_update(update, SCHEMA.writes)
            .map_err(|error| Failure {
                refusal: Some(store.refusal(&error, metadata)),
                detail: error.to_string(),
            })?;
        let unfit = |detail: &str| Failure::new(Incompatible, id.sequence, detail);
        let manifest: BundleManifest =
            serde_json::from_str(&meta.manifest).map_err(|e| unfit(&e.to_string()))?;
        if !(1..(1u64 << 53)).contains(&id.sequence) {
            return Err(unfit(
                "Use a positive, exactly representable Linux update sequence below 2^53.",
            ));
        }
        if manifest.schema != SCHEMA || manifest.assets.len() != cfg.embedded_assets.len() {
            return Err(unfit(
                "Use the installed schema and asset set for the Linux update.",
            ));
        }
        let blob = *manifest
            .assets
            .get(ASSET)
            .ok_or_else(|| unfit("Include app.exact in the signed release."))?;
        if blob.bytes > BUNDLE_JSON_LIMIT as u64 {
            return Err(unfit("Linux update exceeds the package limit."));
        }
        #[cfg(feature = "signed-live")]
        if package::live_target(&self.config.envelope.target) {
            live::stage(cfg, &manifest, store, id)?;
        }
        Ok((id, blob))
    }

    fn entry_plan(
        &self,
        generation: &exact_delivery::Generation,
    ) -> Result<exact_plan::Plan, String> {
        let mut bytes = Vec::new();
        generation
            .open_asset(ASSET)
            .map_err(detail)?
            .read_to_end(&mut bytes)
            .map_err(detail)?;
        #[cfg(all(feature = "vulkan-canvas", feature = "signed-network"))]
        if self.presenter == api::Provider::DrawingActivities {
            return Ok(self.drawing(&bytes)?.session.plan);
        }
        Ok(self.content(&bytes)?.plan)
    }

    fn launch(&self) -> Result<HostSession, String> {
        let config = self.config.clone();
        let prior = PriorTermination::Unknown;
        let session = if self.entry.explicit() {
            HostSession::launch_admitting(config, prior, |generation| {
                // Only a valid release can refuse a caller's URL. Loading
                // damaged content must still count as a failed launch.
                self.entry_plan(generation)
                    .map_or(true, |plan| self.entry.check(&plan).is_ok())
            })
        } else {
            HostSession::launch(config, prior)
        }
        .map_err(detail)?;
        if matches!(session.active_release(), ActiveRelease::Staged(_))
            && session.boot_id().is_none()
        {
            return Err(
                "Another process owns this Linux update. Close it before opening a second copy."
                    .into(),
            );
        }
        Ok(session)
    }

    fn load(&self, session: &HostSession) -> Result<Content, String> {
        #[cfg(feature = "signed-live")]
        if package::live_target(&self.config.envelope.target) {
            live::verify(session)?;
        }
        let mut content = self.mounted(
            &session.open_asset(ASSET).map_err(detail)?,
            session.active_release(),
        )?;
        content.facts.refused = refused::facts(session);
        Ok(content)
    }

    fn mounted(&self, bytes: &[u8], release: ActiveRelease) -> Result<Content, String> {
        let mut content = self.content(bytes)?;
        if release != ActiveRelease::Embedded {
            replaces(&content.plan)?;
        }
        content.facts = self.release_facts(release);
        Ok(content)
    }

    fn release_facts(&self, release: ActiveRelease) -> DeliveryFacts {
        let mut facts = self.installed.clone();
        let cfg = &self.config;
        facts.stream = format!("{}/{}", cfg.bootstrap.channel, cfg.envelope.target);
        if let ActiveRelease::Staged(id) = release {
            facts.seq = id.sequence;
        }
        facts
    }
}

fn read_embedded(config: &HostConfig) -> Result<Vec<u8>, String> {
    let receipt = config.embedded_assets[ASSET];
    let mut file = fs::File::open(config.embedded_dir.join(ASSET))
        .map_err(detail)?
        .take(receipt.bytes + 1);
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).map_err(detail)?;
    exact_delivery::verify_blob(bytes.as_slice(), receipt).map_err(detail)?;
    Ok(bytes)
}

#[cfg(test)]
#[path = "../../tests/desktop/updates.rs"]
pub(super) mod tests;

/// The installed image is the authority for the bootstrap, including its origin.
#[cfg(feature = "signed-network")]
pub fn run_installed() -> Result<(), String> {
    use std::env;
    let args = env::args_os().skip(1).collect::<Vec<_>>();
    let (entry, args) = LaunchUrl::split(&args)?;
    let verify = match args {
        [arg] if arg == "--protocol" => {
            #[cfg(feature = "signed-live")]
            println!("{}", entry::linked(package::protocol(), None));
            #[cfg(not(feature = "signed-live"))]
            println!("{}", entry::linked("linux-x86_64/updates-v1".into(), None));
            return Ok(());
        }
        [arg] if arg == "--verify" => true,
        [] => false,
        _ => return Err("Launch the installed app without arguments.".into()),
    };
    let image = fs::File::open("/proc/self/exe")
        .map_err(|e| format!("Cannot read the installed image at /proc/self/exe: {e}"))?;
    let stamp = package::Stamp::read(image)?;
    let path = env::current_exe().map_err(detail)?;
    let mut installation = Installation::inspect(
        &serde_json::to_vec(&stamp.bootstrap).map_err(detail)?,
        stamp.embedded,
        path.parent()
            .ok_or("Missing Linux installation directory.")?,
    )?;
    if verify {
        return Ok(());
    }
    installation.entry = entry;
    installation.private()?.run_online()
}

#[cfg(feature = "signed-network")]
impl Installation {
    fn private(self) -> Result<Self, String> {
        use std::{env, os::unix::fs::DirBuilderExt, path::PathBuf};
        let absolute = |key| {
            env::var_os(key)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
        };
        let state = absolute("XDG_STATE_HOME")
            .or_else(|| absolute("HOME").map(|p| p.join(".local/state")))
            .ok_or("Set an absolute XDG_STATE_HOME or HOME for Linux updates.")?;
        // A replacement package must never boot a selection for a different fallback.
        let private = state
            .join("exact/updates")
            .join(encode_hex(self.config.embedded_assets[ASSET].sha256));
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&private)
            .map_err(detail)?;
        self.bind(&private)
    }
}
