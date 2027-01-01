/// A target refusal is actionable even on a machine with a working toolchain.
#[derive(Debug)]
pub enum BuildError {
    Admission(String),
    Signing(String),
    Source(Vec<Diagnostic>),
    ExternalSigning,
    GroupIdentity(String),
    GroupProfile(String),
    EntitlementsConflict(PathBuf, SigningConflict),
    Presentation(Box<PresentationFailure>),
    Tool(String),
}

#[derive(Debug)]
pub enum SigningConflict {
    Plist(&'static str),
    BlockedDigest,
}

/// The same compiled source that produced the refused bindings and handlers.
pub struct PresentationFailure {
    pub plan: Plan,
    pub map: contract::SourceMap,
    pub refusals: Vec<crate::MacosAdmissionRefusal>,
}

fn presentation(
    plan: Plan,
    map: contract::SourceMap,
    refusals: Vec<crate::MacosAdmissionRefusal>,
) -> BuildError {
    BuildError::Presentation(Box::new(PresentationFailure {
        plan,
        map,
        refusals,
    }))
}

impl std::fmt::Debug for PresentationFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PresentationFailure")
            .field("refusals", &self.refusals)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Display for BuildError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ExternalSigning => write!(
                f,
                "Sign in with Apple, CloudKit, iCloud Documents and passkeys need a provisioning profile. For a signed release, supply --sign-identity and --provisioning-profile. Otherwise run `exact build macos --unsigned` and sign externally. {EXTERNAL_PROFILE}"
            ),
            Self::EntitlementsConflict(path, SigningConflict::Plist(reason)) => write!(
                f,
                "Exact preserved `{}` because {reason}. Move the plist aside and rebuild to regenerate it, or choose another `--out` directory.",
                path.display()
            ),
            Self::EntitlementsConflict(path, SigningConflict::BlockedDigest) => write!(
                f,
                "Exact cannot write the digest because `{}` is not a regular file. Move that entry aside along with `{}` if present. Rebuild to regenerate both files, or choose a fresh `--out` directory.",
                publish::digest_path(path).display(),
                path.display()
            ),
            Self::GroupIdentity(message) | Self::GroupProfile(message) | Self::Signing(message) | Self::Admission(message) | Self::Tool(message) => f.write_str(message),
            Self::Source(errors) => f.write_str(&errors.iter().map(|e| e.message.as_str()).collect::<Vec<_>>().join("\n")),
            Self::Presentation(failure) => {
                for (idx, refusal) in failure.refusals.iter().enumerate() {
                    if idx > 0 {
                        f.write_str("\n")?;
                    }
                    f.write_str(&refusal.message)?;
                    if let Some(hint) = &refusal.guidance {
                        if !refusal.message.ends_with(hint) {
                            write!(f, "; fix: {hint}")?;
                        }
                    }
                }
                Ok(())
            }
        }
    }
}

pub const EXTERNAL_PROFILE: &str = r#"The external signer must embed a provisioning profile that authorizes every entitlement in the plist. For CloudKit or iCloud Documents, enable iCloud for the App ID and include the container in the profile. com.apple.developer.applesignin = ["Default"] needs a Mac development or Mac App Store profile. A Developer ID profile cannot authorize Sign in with Apple."#;

struct PresentedApp {
    plan: Plan,
    map: contract::SourceMap,
    plan_bytes: Vec<u8>,
    plan_digest: String,
    origin_envelope: Option<Vec<u8>>,
    account: Option<Account>,
    packages: local::Packages,
    resources: crate::resources::Resources,
}

impl select::Session {
    pub(crate) fn product(origin: bool, account: bool) -> Self {
        if account {
            Self::Account
        } else if origin {
            Self::Origin
        } else {
            Self::App
        }
    }
}

impl PresentedApp {
    fn select_modules(&self, config: &MacosAppConfig, release: bool) -> SelectedPlan {
        let views = self.packages.local_views();
        let mut selected = select::select_with_modules(
            &self.plan,
            config,
            release,
            views,
            self.packages.calls,
            select::Session::product(self.origin_envelope.is_some(), self.account.is_some()),
            self.packages
                .declared_widgets()
                .is_some_and(|w| w.saves_values()),
        );
        selected.archive_plan.script_streams = self.map.imports_module_stream();
        selected.rust_streams = self.packages.rust_streams();
        selected.module_launch = self.packages.launches();
        selected.picked_files = self.packages.calls && self.packages.picked_files;
        selected.mac_file_read = self.packages.calls && self.packages.launch_file;
        selected.protocol_handlers = self.packages.opens_window_routes();
        selected
    }

    fn select(&self, config: &mut MacosAppConfig, release: bool) -> SelectedPlan {
        config.url_schemes = self.packages.url_schemes();
        if let Some(account) = &self.account {
            config.worker_engine = false;
            if let Some(scheme) = account.callback_scheme() {
                config.url_schemes.push(scheme.into());
            }
        }
        // Measuring a detached AppKit control needs the main actor during layout.
        let measure = self.packages.measures_native_views();
        config.worker_engine &= !measure;
        let mut selected = self.select_modules(config, release);
        selected.archive_plan.native_measure = measure;
        if self.origin_envelope.is_some() {
            selected.origin = true;
            selected.archive_plan.share_files = false;
            selected.no_std = false;
            selected.styled_measure = true;
            selected.captured = None;
            selected.archive_plan.account_windows = selected.shared_app;
            selected.archive_plan.piece = if let Some(account) = &self.account {
                // The account door owns the carrier and supplies exactTime.
                selected.archive_plan.ibex_carrier = false;
                let mut account = account.clone();
                account.windows = selected.shared_app;
                selected.account = Some(account);
                selected.transport = false;
                "account-origin".into()
            } else {
                selected.archive_plan.origin_requests = selected.transport;
                "origin".into()
            };
            // `exact-apple-origin` supports the full capability-selected scene catalogue
            // (vectors, images, native hints, dialogs, typography, scene admission) on macOS,
            // while keeping `custom_fonts` off until wired into Origin. Only the uniform renderer
            // draws its text as glyphs.
            selected.archive_plan.tier2 = selected.uniform;
            selected.tier2 = selected.uniform;
            selected.custom_fonts = false;
        }

        selected
    }

    fn framed(&self) -> bool {
        self.plan_bytes.starts_with(crate::bundle_plan::MAGIC)
    }

    fn development_sites(&self) -> Result<Vec<u8>, String> {
        if let Some(envelope) = &self.origin_envelope {
            return exact_apple_tool::build::origin_development_sites(&self.map, envelope)
                .map_err(|e| e.to_string());
        }
        self.map
            .development_table(&self.plan.encode(), self.map.compiled_app_root())
    }

    // Both builders write into a private bundle before signing and publication.
    fn stage_sites(&self, contents: &Path) -> Result<(), String> {
        let sites = self.development_sites()?;
        fs::write(contents.join("Resources/app.sites"), sites).map_err(|e| e.to_string())
    }

    fn stage(&self, app: &Path, contents: &Path, config: &MacosAppConfig) -> Result<(), String> {
        let dir = contents.join("Resources");
        let write = |name: &str, bytes: &[u8]| {
            fs::write(dir.join(name), bytes).map_err(|e| format!("write {name}: {e}"))
        };
        if let Some(now) = self.map.preview_launch().and_then(|sample| sample.now) {
            write("preview.now", now.to_string().as_bytes())?;
        }
        match &self.origin_envelope {
            Some(envelope) => write("origin.plan", envelope)?,
            None => write("plan.bin", &self.plan_bytes)?,
        }
        if exact_apple_stamp::vectors::needed(&self.plan) {
            let bytes = exact_apple_stamp::vectors::bake_appkit(&self.plan)
                .map_err(|e| format!("bake vectors.bin: {e}"))?;
            write("vectors.bin", &bytes)?;
        }
        let fonts =
            self.origin_envelope.is_none() && exact_core_link::plan_uses_custom_fonts(&self.plan);
        if fonts {
            if let Some(json) = exact_core_link::serialize_custom_font_stacks(&self.plan) {
                write("font-stacks.json", &json)?;
            }
        }
        let manifest = contract::Manifest::read(app)?;
        copy_dir_recursive(&app.join("assets"), &dir.join("assets"))?;
        manifest.omit_assets(app, "macos", &dir, &self.plan)?;
        exact_apple_stamp::stamp::bake_svg_images(&dir, &self.plan, &self.map)
            .map_err(|e| e.to_string())?;
        self.resources.stage(contents)?;
        exact_apple_tool::build::stage_file_reads(&dir, &self.plan, &self.map, Some("macos"))?;
        let icon = manifest.png_icon(app, "any")?;
        if let Some(png) = &icon {
            let icns = exact_apple_stamp::icons::icns(png)?;
            write(crate::plist::ICON, &icns)?;
        }
        let mut config = config.clone();
        if exact_core_plan::open_url_required(&self.plan)
            || exact_apple_stamp::classify::url_results(&self.plan)
        {
            let schemes = exact_apple_stamp::plist::PlistOptions::default()
                .with_open_url_schemes(&manifest)
                .query_schemes;
            if !schemes.is_empty() {
                config
                    .info_keys
                    .insert("LSApplicationQueriesSchemes".into(), schemes.into());
            }
        }
        if exact_core_plan::show_file_required(&self.plan) {
            let reads = contract::file_commands::show_file(&self.plan, &manifest.json)?;
            config
                .info_keys
                .insert("ExactShowFileReads".into(), reads.into());
        }
        let languages = exact_apple_stamp::plist::languages(app, &manifest, &mut config.info_keys)?;
        let plist = render_plan_plist(
            &config,
            fonts && dir.join("assets/fonts").is_dir(),
            &self.plan,
            &self.packages,
            self.framed().then_some(&self.plan_digest),
            icon.is_some(),
            &languages,
        )?;
        fs::write(contents.join("Info.plist"), plist).map_err(|e| e.to_string())
    }
}
