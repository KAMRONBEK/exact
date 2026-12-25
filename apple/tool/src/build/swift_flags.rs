//! Compiler and linker flags that several Swift builds share.
pub(super) const SWIFT_OPTIMIZATION: &str = "-Osize";

pub(crate) fn swift_args<'a>(
    option: &'static str,
    values: impl IntoIterator<Item = &'a str> + 'a,
) -> impl Iterator<Item = String> + 'a {
    values
        .into_iter()
        .flat_map(move |value| [option.to_owned(), value.to_owned()])
}

pub(super) fn frameworks(media: bool, core_text: bool) -> impl Iterator<Item = String> {
    let names = selected([
        (true, "UIKit"),
        (true, "QuartzCore"),
        (true, "Security"),
        (media, "AVFoundation"),
        (media, "CoreMedia"),
        (core_text, "CoreText"),
    ]);
    swift_args("-framework", names)
}

pub(super) fn selected<'a>(
    flags: impl IntoIterator<Item = (bool, &'a str)>,
) -> impl Iterator<Item = &'a str> {
    flags
        .into_iter()
        .filter_map(|(enabled, flag)| enabled.then_some(flag))
}

pub(super) fn swift_defines(
    flags: impl IntoIterator<Item = (bool, &'static str)> + 'static,
) -> impl Iterator<Item = String> {
    swift_args("-D", selected(flags))
}

pub(super) const SWIFT_IMAGES: &[&str] = &["-Xcc", "-DIMAGES"];
pub(super) const SWIFT_VECTORS: &[&str] = &["-Xcc", "-DVECTORS"];
pub(super) const SWIFT_NATIVE_HINTS: &[&str] = &["-Xcc", "-DNATIVE_HINTS"];
pub(super) const SWIFT_SCENE_ADMISSION: &[&str] = &["-Xcc", "-DSCENE_ADMISSION"];
pub(super) const SWIFT_OBSERVATION: &[&str] = &["-D", "OBSERVATION"];
