//! A development-signed standalone host dials the launcher (LLP 1199 D3).
use super::*;
use crate::ops::release;
use exact_apple_stamp::{
    classify::{classify, ClassifyRequest, DevelopmentHost},
    host_manifest::{HostPackManifest, HostPartPin},
    stamp::{assemble_for_launch, PrepareSigner, StampRequest, StampResult, Tools},
    SdkTarget,
};
use exact_apple_tool::{
    build::{dev_host, module_pack, resident::links_whole_apps},
    sign, Result,
};
use std::{net::Ipv4Addr, thread};
use tempfile::TempDir;

mod pair;
#[cfg(test)]
mod tests;
mod whole;

pub(super) fn check(request: &Request) -> Result<()> {
    if !request.flag("phone") {
        if !request.strings("provisioning-profile").is_empty()
            || ["device", "sign-identity", "bundle-id"]
                .iter()
                .any(|arg| request.string(arg).is_some())
        {
            return Err("Use iPhone signing options with exact dev ios --phone.".into());
        }
        return Ok(());
    }
    if request.host != Some("ios") {
        return Err("Use exact dev ios --phone to run on an iPhone.".into());
    }
    for flag in [
        "pick",
        "once",
        "agent-input",
        "lan",
        "sim",
        "preview",
        "port",
        "data-dir",
    ] {
        if request.flags.get(flag) == Some(&true)
            || request.args.get(flag).is_some_and(Option::is_some)
        {
            return Err(format!("Omit --{flag} when using --phone.").into());
        }
    }
    if request
        .string("device")
        .is_none_or(|id| id.trim().is_empty())
    {
        return Err("Supply --device with the iPhone UDID from the development profile.".into());
    }
    sign::check_development(request)?;
    if request.strings("provisioning-profile").len() != 1 {
        return Err("Supply one --provisioning-profile for the standalone iPhone app.".into());
    }
    if !cfg!(target_os = "macos") {
        return Err("Use exact dev ios --phone on a Mac with Xcode.".into());
    }
    Ok(())
}

pub(super) const KEYS: &str = "keys: r rebuild · ? keys · q quit";

/// The other keys of `exact dev` open or steer an app that is not on the phone.
pub(super) fn acts(key: u8) -> bool {
    matches!(key, b'r' | b'?' | b'q' | 0x03)
}

const ADDRESS_HELP: &str = "Set EXACT_IOS_DEV_ADDRESS to this Mac's LAN IPv4 address.";

fn lan_address(ip: &str) -> Result<Ipv4Addr> {
    ip.parse::<Ipv4Addr>()
        .ok()
        .filter(|ip| !ip.is_unspecified() && !ip.is_broadcast() && !ip.is_multicast())
        .ok_or_else(|| ADDRESS_HELP.into())
}

fn address() -> Result<Ipv4Addr> {
    if let Some(ip) = std::env::var_os("EXACT_IOS_DEV_ADDRESS") {
        return lan_address(ip.to_str().unwrap_or_default());
    }
    let route = exact_apple_tool::run(
        "/sbin/route",
        &["-n".into(), "get".into(), "default".into()],
    )?;
    let interface = route
        .lines()
        .find_map(|s| s.trim().strip_prefix("interface: "))
        .ok_or(ADDRESS_HELP)?;
    let ip = exact_apple_tool::run(
        "/usr/sbin/ipconfig",
        &["getifaddr".into(), interface.into()],
    )
    .map_err(|_| ADDRESS_HELP)?;
    lan_address(&ip)
}

/// The prebuilt phone host, stamped with the app. Its session takes a save in place.
struct Template {
    pack: PathBuf,
    commit: Option<String>,
    pin: Option<HostPartPin>,
    sdk: SdkTarget,
}

impl Template {
    fn new(app: &Path, sdk: SdkTarget) -> Result<Self> {
        let (pack, commit, pin) =
            if sdk == SdkTarget::Device && std::env::var_os("EXACT_TOOLCHAIN_ROOT").is_some() {
                release::installed_host_pack(app, sdk, |_| {})?
            } else {
                let pack = dev_host::phone_pack(app, sdk == SdkTarget::Simulator)?;
                (pack, None, None)
            };
        Ok(Self {
            pack,
            commit,
            pin,
            sdk,
        })
    }

    fn stamp(
        &self,
        request: &Request,
        work: &Path,
        pairing: &pair::Pair,
        sign: bool,
    ) -> Result<StampResult> {
        let out = work.join(if sign { "launch" } else { "save" });
        let prepare = |required: &_| {
            sign::prepare(
                request,
                self.sdk,
                false,
                &out,
                (required, Default::default()),
                exact_toolchain::payload::unsigned_ios_file,
                sign::development_driver,
            )
        };
        assemble_for_launch(
            &StampRequest {
                app_dir: &request.cwd,
                host_pack_dir: &self.pack,
                out_dir: &out,
                sdk: self.sdk,
                host_target: release::current_target(),
                host_env: release::detect_host_env(exact_toolchain_api::ReleasePlatform::Ios),
                expected_commit: self.commit.as_deref(),
                allow_unpinned_host_pack: false,
                bundle_id_override: request.string("bundle-id"),
                version_override: None,
                build_number_override: None,
                part_pin: self.pin.as_ref(),
            },
            |_| {},
            Tools {
                icons: Some(module_pack::stamp_icons),
                prepare_signer: sign.then_some(&prepare as &PrepareSigner),
                ..Default::default()
            },
            Some(&pairing.configuration()?),
        )
        .map_err(|e| e.to_string().into())
    }

    fn save(
        &self,
        request: &Request,
        work: &Path,
        pairing: &pair::Pair,
        first: &StampResult,
    ) -> Result<Vec<u8>> {
        let next = self.stamp(request, work, pairing, false)?;
        if first.cohort.executable_sha256 != next.cohort.executable_sha256
            || first.classification.entitlements != next.classification.entitlements
            || ios::resources(&first.bundle_path)? != ios::resources(&next.bundle_path)?
        {
            return Err(CHANGED.into());
        }
        ios::edit(&next.bundle_path, false)
    }
}

const CHANGED: &str = "The host, permissions or resources changed. This edit requires a rebuild.";

enum Host {
    Template(Template, Box<StampResult>),
    Whole(whole::Whole),
}

/// Whether the prebuilt phone host runs the app. It has no Swift and no app code of an app.
fn runs_template(request: &Request) -> Result<bool> {
    let sdk = SdkTarget::Device;
    let classification = classify(&ClassifyRequest {
        app_dir: &request.cwd,
        overrides: exact_apple_stamp::plist::BundleOverrides {
            bundle_id: request.string("bundle-id"),
            ..Default::default()
        },
        sdk,
        host_target: release::current_target(),
        host_env: release::detect_host_env(exact_toolchain_api::ReleasePlatform::Ios),
        development_host: Some(DevelopmentHost {
            manifest: &HostPackManifest::default_for(sdk),
            part_pin: None,
        }),
        keeps_secrets: false,
    });
    match classification {
        Ok(app) => Ok(app.stampable),
        Err(error) if error.code == "stamp.minimum-os-too-low" => Ok(false),
        Err(error) => Err(error.to_string().into()),
    }
}

pub(super) struct Phone {
    /// Private to this launch. The bundle in it holds the pairing key.
    work: TempDir,
    host: Host,
    pair: pair::Pair,
    bundle: PathBuf,
    identifier: String,
}

impl Phone {
    fn build(request: &Request, sdk: SdkTarget, address: Ipv4Addr) -> Result<Self> {
        let mut private = tempfile::Builder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            private.permissions(fs::Permissions::from_mode(0o700));
        }
        let work = private.tempdir()?;
        let pair = pair::Pair::bind(address)?;
        let (host, bundle, identifier) = if links_whole_apps() && !runs_template(request)? {
            let driver = sign::development_driver;
            let (whole, bundle, id) =
                whole::Whole::launch(request, sdk, work.path(), &pair, driver)?;
            (Host::Whole(whole), bundle, id)
        } else {
            let template = Template::new(&request.cwd, sdk)?;
            let first = Box::new(template.stamp(request, work.path(), &pair, true)?);
            let app = first.product.clone();
            (Host::Template(template, first), app.bundle, app.identifier)
        };
        Ok(Self {
            work,
            host,
            pair,
            bundle,
            identifier,
        })
    }

    pub(super) fn launch(request: &Request) -> Result<Self> {
        eprintln!("exact dev (iPhone): preparing the development build...");
        let phone = Self::build(request, SdkTarget::Device, address()?)?;
        let device = request.string("device").unwrap();
        let run = |command: &[&str], arguments: &[&str]| -> Result<()> {
            let output = exact_apple_tool::tool_command("xcrun")
                .args(["devicectl", "device"])
                .args(command)
                .args(["--device", device])
                .args(arguments)
                .output()?;
            if !output.status.success() {
                return Err(format!("Cannot {} the app. Unlock and pair the phone with Xcode and enable Developer Mode. {}",
                    command.join(" "), String::from_utf8_lossy(&output.stderr).trim()).into());
            }
            Ok(())
        };
        run(
            &["install", "app"],
            &[phone.bundle.to_str().ok_or("Invalid app path.")?],
        )?;
        run(
            &["process", "launch"],
            &["--terminate-existing", &phone.identifier],
        )?;
        eprintln!("exact dev (iPhone): allow Local Network access on the phone...");
        drop(phone.pair.connect(45)?);
        eprintln!("exact dev (iPhone): paired with {}", phone.identifier);
        Ok(phone)
    }

    fn save(&self, request: &Request, superseded: impl FnOnce() -> bool) -> Result<()> {
        let (edit, applied) = match &self.host {
            Host::Template(template, first) => (
                template.save(request, self.work.path(), &self.pair, first)?,
                "applied the save in place",
            ),
            Host::Whole(whole) => (whole.save(request)?, "opened the save at the current URL"),
        };
        if superseded() {
            return Ok(());
        }
        self.pair.connect(10)?.publish(edit)?;
        eprintln!("exact dev (iPhone): {applied}");
        Ok(())
    }

    pub(super) fn reload(&mut self, request: &Request, inputs: &mut InputWatch) -> Result<()> {
        if inputs.changed().is_none() {
            *self = Self::launch(request)?;
            Ok(())
        } else {
            self.save(request, || inputs.superseded())
        }
    }
}
