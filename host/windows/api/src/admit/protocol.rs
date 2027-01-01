use super::*;
use sha2::{Digest, Sha256};

/// The engine compares the plan's own schema digest when it admits the plan.
pub(crate) fn digest(runner: Runner, decorations: bool) -> String {
    let intl = if runner >= Runner::Script {
        "Intl.Locale and Intl.DisplayNames"
    } else {
        ""
    };
    runner_digest(runner, STANDARD, decorations, intl)
}

fn runner_digest(_runner: Runner, standard: &[&str], decorations: bool, intl: &str) -> String {
    let fields = if decorations { "field decorations" } else { "" };
    let lists =
        format!("{ANY:?}{ONLY:?}{VALUES:?}{PROPS:?}{FIELD:?}{IMAGE:?}{VECTOR:?}{FRAME:?}{UNFRAMED:?}{MENU:?}{NODES:?}{CONTROLS:?}{FIELDS:?}{EVENTS:?}{COMMANDS:?}{GRANTS:?}{standard:?}{fields}{intl}");
    #[cfg(feature = "video")]
    let lists = if _runner == Runner::Video {
        format!("{lists}{VIDEO:?}{MEDIA_EVENTS:?}{SEEK:?}movie files by path")
    } else {
        lists
    };
    #[cfg(feature = "picture-cache")]
    let lists = if _runner == Runner::PictureCache {
        format!("{lists}writes beside kept pictures")
    } else {
        lists
    };
    #[cfg(feature = "sounds")]
    let lists = if _runner == Runner::Sounds {
        format!("{lists}declared sounds")
    } else {
        lists
    };
    Sha256::digest(lists)[..8]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[test]
fn runners_that_lack_a_rule_have_a_different_protocol() {
    for rule in [
        "kept mutations in local data",
        "several windows of an app",
        "links with a window of their own",
        "setMode",
        "hover records",
        "drags with pan",
        "popover panels and submenus",
        "a color input and a select in showPicker, and showPicker from a key",
        "toggle on a popover",
        "web pages that ask the app before each step",
        "web pages whose step waits for the app",
        "the size of a hint",
        "toggle on a dialog with popover",
        "a rectangle in the source of a popover",
        "files, text and links from another application",
    ] {
        let mut earlier = STANDARD.to_vec();
        earlier.retain(|&entry| entry != rule);
        for runner in [Runner::Plain, Runner::Standard] {
            for decorations in [false, true] {
                assert_ne!(
                    digest(runner, decorations),
                    runner_digest(runner, &earlier, decorations, ""),
                    "{rule}"
                );
            }
        }
    }
}

/// A program that refuses writes beside kept pictures is from another version.
#[cfg(feature = "picture-cache")]
#[test]
fn the_program_that_keeps_pictures_names_the_writes_it_takes() {
    for decorations in [false, true] {
        assert_ne!(
            digest(Runner::PictureCache, decorations),
            digest(Runner::Standard, decorations)
        );
    }
}

#[test]
fn script_runners_reject_the_protocol_without_system_locale_data() {
    for runner in [
        Runner::Script,
        #[cfg(all(feature = "script", feature = "app-code"))]
        Runner::ScriptAppCode,
        #[cfg(all(feature = "script", feature = "app-code"))]
        Runner::ScriptAppCodeHttp,
        Runner::Web,
        Runner::Streams,
        Runner::Sockets,
        #[cfg(feature = "video")]
        Runner::Video,
    ] {
        for decorations in [false, true] {
            assert_ne!(
                digest(runner, decorations),
                runner_digest(runner, STANDARD, decorations, ""),
                "{runner:?}"
            );
        }
    }
}
