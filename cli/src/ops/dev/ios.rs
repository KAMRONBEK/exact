//! Build simulator bundles for apps with linked Swift providers.
use super::stamped_bundle_id;
use crate::ops::release;
use exact_apple_stamp::{
    stamp::{assemble, StampRequest, StampedProduct, Tools},
    SdkTarget,
};
use exact_apple_tool::{
    build::{dev_host, module_pack},
    sign, Result,
};
use std::path::Path;

#[derive(Default)]
pub(super) struct Modules {
    checkout_pack: Option<tempfile::TempDir>,
    executable: module_pack::SimulatorLink,
}

impl Modules {
    pub fn build(&mut self, app: &Path, out: &Path) -> Result<StampedProduct> {
        let sdk = SdkTarget::Simulator;
        let (pack, commit, pin) = if std::env::var_os("EXACT_TOOLCHAIN_ROOT").is_some() {
            release::installed_host_pack(app, sdk, |_| {})?
        } else {
            if self.checkout_pack.is_none() {
                eprintln!("exact dev (iOS): preparing the simulator module SDK from source...");
                let dir = tempfile::tempdir()?;
                let revision = exact_apple_tool::run(
                    "git",
                    &exact_apple_tool::strings(&["rev-parse", "HEAD"]),
                )?;
                dev_host::pack_dev_sim(dir.path(), &revision)?;
                self.checkout_pack = Some(dir);
            }
            (
                self.checkout_pack.as_ref().unwrap().path().to_owned(),
                None,
                None,
            )
        };
        let id = stamped_bundle_id(app).ok_or("Set app.id in app.json for the simulator build.")?;
        let result = assemble(
            &StampRequest {
                app_dir: app,
                host_pack_dir: &pack,
                out_dir: out,
                sdk,
                host_target: release::current_target(),
                host_env: exact_apple_tool::build::resident::simulator_environment(),
                expected_commit: commit.as_deref(),
                allow_unpinned_host_pack: false,
                bundle_id_override: Some(&id),
                version_override: None,
                build_number_override: None,
                part_pin: pin.as_ref(),
            },
            |_| {},
            Tools {
                link: Some(&|input| self.executable.link(input)),
                icons: Some(module_pack::stamp_icons),
                prepare_signer: Some(&|_| sign::simulator(true)),
                archive: None,
            },
        )
        .map_err(|e| e.to_string())?;
        Ok(result.product)
    }
}
