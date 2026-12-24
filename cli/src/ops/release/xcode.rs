//! The Xcode that local Apple builds need.
use exact_apple_tool::developer_dir::{self, has_sdk, Source, XCODE};
use exact_toolchain_api::{Refusal, ReleasePlatform, Target, TARGET};
use std::path::Path;

/// An SDK that builds read from the selected Xcode.
#[derive(Clone, Copy)]
pub(super) struct XcodeSdk {
    builds: &'static str,
    name: &'static str,
    pub(super) platform: &'static str,
}

pub(super) fn xcode_sdk(platform: ReleasePlatform) -> Option<XcodeSdk> {
    let (builds, name, platform) = match platform {
        ReleasePlatform::Macos => ("macOS builds", "macOS", "MacOSX"),
        ReleasePlatform::Ios => ("Local iOS builds", "iOS", "iPhoneOS"),
        _ => return None,
    };
    Some(XcodeSdk {
        builds,
        name,
        platform,
    })
}

/// Explains a missing SDK on an Apple silicon Mac by the directory that was
/// checked and what selected it. Setup prints it on one line, so the directory
/// is quoted with its control characters escaped.
pub(super) fn xcode_selection_reason(
    XcodeSdk { builds, name, .. }: XcodeSdk,
    dir: &Path,
    source: Source,
    xcode_ready: bool,
) -> String {
    let found = match source {
        Source::Environment => format!("DEVELOPER_DIR selects {dir:?}"),
        Source::XcodeSelect => format!("xcode-select selects {dir:?}"),
        Source::Default => format!("none is selected and {dir:?} has no {name} SDK"),
    };
    let fix = match (source, xcode_ready) {
        (Source::Environment, true) => {
            format!("Set DEVELOPER_DIR={XCODE}/Contents/Developer.")
        }
        (Source::Environment, false) => "Install Xcode if this Mac has none, then set DEVELOPER_DIR=<Xcode.app>/Contents/Developer.".to_owned(),
        (_, true) => format!(
            "Run with DEVELOPER_DIR={XCODE}/Contents/Developer, or select Xcode for every process with sudo xcode-select -s {XCODE}."
        ),
        (_, false) => "Install Xcode if this Mac has none, then run with DEVELOPER_DIR=<Xcode.app>/Contents/Developer or select it with sudo xcode-select -s <Xcode.app>.".to_owned(),
    };
    format!("{builds} need an Xcode developer directory with the {name} SDK, but {found}. {fix}")
}

/// The matrix knows only that Xcode is not ready. On an Apple silicon Mac the
/// cause is the developer directory, so name it.
pub(super) fn xcode_not_selected(platform: ReleasePlatform, refusal: Refusal) -> Refusal {
    let missing = matches!(
        refusal.code,
        "setup.macos-requires-xcode" | "setup.missing-xcode"
    );
    let Some(sdk) = xcode_sdk(platform).filter(|_| missing && TARGET == Target::MacArm64.tag())
    else {
        return refusal;
    };
    let (dir, source) = developer_dir::selected();
    let shown = developer_dir::shown(dir, source);
    let ready = has_sdk(Path::new(XCODE), sdk.platform);
    let mut reason = xcode_selection_reason(sdk, &shown, source, ready);
    if platform == ReleasePlatform::Ios {
        reason.push_str(" A configured LLP 1172.010 E1 remote iOS host also works.");
    }
    Refusal::new("setup.xcode-not-selected", reason)
}
