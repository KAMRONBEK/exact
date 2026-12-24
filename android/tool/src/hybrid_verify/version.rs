use super::HybridVerifyOptions;
use crate::{verify, Result};
use contract::Manifest;
use std::env;

/// Only the final field, the label, may contain colons or line breaks.
pub fn hybrid_settings(app: &std::path::Path, play: bool) -> Result<String> {
    let manifest = super::app_manifest(app)?;
    let package = super::hybrid_package(&manifest.json)?;
    let label = if manifest.declared {
        &manifest.name
    } else {
        "Exact"
    };
    let fields = if play {
        ":".into()
    } else {
        let options = HybridVerifyOptions::default().with_version_env()?;
        let version = options.apk_version(&manifest)?;
        format!(
            "{}:{}",
            version.code.unwrap_or_default(),
            version.name.unwrap_or_default()
        )
    };
    Ok(format!("{package}:{fields}:{label}"))
}

/// Write the app's icon resources under `res`. Return whether `app.json` lists a PNG icon.
pub fn stage_icon(app: &std::path::Path, res: &std::path::Path) -> Result<bool> {
    let Some(png) = super::app_manifest(app)?.png_icon(app, "maskable")? else {
        return Ok(false);
    };
    // A launcher shows at least the middle 72 of an adaptive icon's 108 units, so the inset
    // is a sixth of its side.
    let adaptive = br#"<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">
<background android:drawable="@android:color/white" />
<foreground><inset android:drawable="@drawable/exact_app_icon" android:inset="16.667%" /></foreground>
</adaptive-icon>"#;
    for (folder, name, bytes) in [
        ("drawable-nodpi", "exact_app_icon.png", &png[..]),
        ("mipmap-anydpi-v26", "exact_app_icon.xml", adaptive),
    ] {
        let write = std::fs::create_dir_all(res.join(folder))
            .and_then(|()| std::fs::write(res.join(folder).join(name), bytes));
        write.map_err(|e| format!("stage the app icon: {e}"))?;
    }
    Ok(true)
}

pub(super) struct ApkVersion<'a> {
    pub(super) code: Option<&'a str>,
    pub(super) name: Option<&'a str>,
}

impl HybridVerifyOptions {
    pub fn check_apk_version(manifest: &Manifest) -> Result<()> {
        Self::default()
            .with_version_env()?
            .apk_version(manifest)
            .map(drop)
    }

    pub(super) fn with_version_env(self) -> Result<Self> {
        let setting = |key| match env::var(key) {
            Ok(value) => Ok(Some(value)),
            Err(env::VarError::NotPresent) => Ok(None),
            Err(_) => Err(format!("Set {key} to a UTF-8 string.")),
        };
        Ok(Self {
            version_override: setting("EXACT_VERSION")?,
            build_number_override: setting("EXACT_BUILD_NUMBER")?,
            ..self
        })
    }

    pub(super) fn apk_version<'a>(&'a self, manifest: &'a Manifest) -> Result<ApkVersion<'a>> {
        let version = self.version_override.as_deref();
        reject_if!(version.is_some_and(|name| !Manifest::valid_version(name)) =>
            "Set EXACT_VERSION to a numeric version with one to three parts.");
        let name = version.or(manifest.version());
        let code = self
            .build_number_override
            .as_deref()
            .or(manifest.build_number("android"))
            .or(name.map(|_| "1"));
        reject_if!(code.is_some_and(|n| !Manifest::valid_android_build_number(n)) =>
            "Set EXACT_BUILD_NUMBER, host.android.buildNumber or app.buildNumber to a decimal string from 1 to 2100000000 without leading zeros.");
        Ok(ApkVersion { code, name })
    }
}

// AAPT2 preserves a linked integer's hexadecimal notation in the XML tree.
fn same_integer(value: &str, expected: &str) -> bool {
    value == expected
        || value
            .strip_prefix("0x")
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
            .is_some_and(|code| code.to_string() == expected)
}

impl ApkVersion<'_> {
    pub(super) fn verify(&self, tree: &str) -> Result<()> {
        let values = |key| verify::attribute(tree, "  E: manifest ", key);
        let name_matches = match (self.name, values("versionName(0x0101021c)").as_deref()) {
            (None, Some([])) => true,
            (Some(name), Some([value])) => verify::quoted(value) == Some(name),
            _ => false,
        };
        let code_matches = match (self.code, values("versionCode(0x0101021b)").as_deref()) {
            (None, Some([])) => true,
            (Some(code), Some([value])) => same_integer(value, code),
            _ => false,
        };
        // Badging omits the high word of Android's installed longVersionCode.
        let major = values("versionCodeMajor(0x01010576)");
        let major_matches = match major.as_deref() {
            Some([]) => true,
            Some([value]) => self.code.is_some() && same_integer(value, "0"),
            _ => false,
        };
        reject_if!(!name_matches || !code_matches || !major_matches =>
            "Signed APK version mismatch. Expected versionCode {} and versionName {}. Relink Android resources for this build.",
            self.code.unwrap_or("absent"), self.name.unwrap_or("absent"));
        Ok(())
    }
}

#[cfg(test)]
#[path = "version_tests.rs"]
mod tests;
