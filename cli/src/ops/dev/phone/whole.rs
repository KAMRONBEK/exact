//! An app that no prebuilt phone host runs, such as one with its own Swift views, linked whole
//! from the checkout. A save sends its plan, source table and bytecode as one revision.
use super::*;
use exact_apple_stamp::{fs_confined::copy_dir_confined, stamp::PHONE_PAIRING};
use exact_apple_tool::build::actor;

pub(super) struct Whole {
    /// Keeps the unsigned product and the record of its link for the next save.
    out: PathBuf,
    simulator: bool,
    /// The executable and resources of the installed app.
    key: String,
}

impl Whole {
    /// The signed bundle in `work` and its identifier.
    pub(super) fn launch(
        request: &Request,
        sdk: SdkTarget,
        work: &Path,
        pair: &pair::Pair,
        driver: fn() -> Command,
    ) -> Result<(Self, PathBuf, String)> {
        if request.string("bundle-id").is_some() {
            return Err("This app is linked with the bundle ID of app.json. Omit --bundle-id and use a profile that covers that ID.".into());
        }
        let out = dev_cache(&request.cwd, "dev-ios").join("phone");
        let signed = work.join("launch");
        let simulator = sdk == SdkTarget::Simulator;
        let (product, sign) =
            actor::link_phone(&request.cwd, &out, simulator, |required, extensions| {
                sign::prepare(
                    request,
                    sdk,
                    true,
                    &signed,
                    (required, extensions),
                    exact_toolchain::payload::unsigned_ios_file,
                    driver,
                )
            })?;
        let bundle = signed.join(product.bundle.file_name().ok_or("Invalid app path.")?);
        copy_dir_confined(&product.bundle, Some(&bundle), None).map_err(|e| e.to_string())?;
        let key = ios::edit_key(&bundle, true).ok_or("The phone build has no link token.")?;
        fs::write(bundle.join(PHONE_PAIRING), pair.configuration()?)?;
        let executable = product
            .executable
            .file_name()
            .and_then(|name| name.to_str());
        sign(&bundle, executable.ok_or("Invalid app path.")?).map_err(|e| e.to_string())?;
        let whole = Self {
            out,
            simulator,
            key,
        };
        Ok((whole, bundle, product.identifier))
    }

    pub(super) fn save(&self, request: &Request) -> Result<Vec<u8>> {
        let product = actor::save_phone(&request.cwd, &self.out, self.simulator)?;
        // Another launch of this app can have linked it again.
        if ios::edit_key(&product.bundle, true).as_ref() != Some(&self.key) {
            return Err(CHANGED.into());
        }
        ios::revision(&product.bundle)
    }
}

#[cfg(test)]
#[path = "whole_tests.rs"]
mod tests;
