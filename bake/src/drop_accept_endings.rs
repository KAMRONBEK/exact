//! @ref LLP 1094.002 D7 — `dropAcceptEndings`: a binary built before the
//! ending token (`.csv`) drops it from `dropAccept` with a journal line, so a
//! list of endings alone takes nothing there. On a host whose drop receiver
//! filters endings (the web, macOS, iOS and iPadOS), a plan that names an
//! ending requires the input (`receipt.rs`) and a binary built from it
//! advertises it in `compat.inputs`, so the app's id moves exactly when it
//! names an ending. A host that reads no `dropAccept` (Android, Linux,
//! Windows) or takes no drop (tvOS, watchOS) neither requires nor advertises
//! it: an ending changes nothing its binary does, and requiring it there
//! would refuse every update to a binary that can never advertise it.

#[cfg(test)]
thread_local! {
    /// Tests only: compute the compatibility id without this input, as main
    /// did, to compare against.
    pub(crate) static SKIP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Hosts whose drop receiver filters files by `dropAccept` endings: the web,
/// macOS, and iOS/iPadOS. tvOS and watchOS (which bake under `platform == "ios"`)
/// take no drop, and Android, Linux and Windows do not read `dropAccept`.
fn host_supports(platform: &str, target: &str) -> bool {
    match platform {
        "macos" | "web" => true,
        "ios" => !target.contains("tvos") && !target.contains("watchos"),
        _ => false,
    }
}

/// Whether `plan` needs a binary of this host that filters `dropAccept`
/// endings: it names one in a `dropAccept` literal and the host filters them.
pub(crate) fn required(plan: &exact_plan::Plan, platform: &str, target: &str) -> bool {
    host_supports(platform, target) && exact_runner::commands::plan_uses_drop_accept_endings(plan)
}

/// `dropAcceptEndings` into `compat`'s inputs, and its id again, when a plan
/// that ships (`main`, the app's, or an entry's) [`required`] it; nothing
/// otherwise.
pub(crate) fn apply(
    compat: &mut crate::compat::Compat,
    platform: &str,
    target: &str,
    main: Option<&exact_plan::Plan>,
    entries: &std::collections::BTreeMap<String, contract::snapshot::Entry>,
) {
    #[cfg(test)]
    if SKIP.with(std::cell::Cell::get) {
        return;
    }
    if main
        .into_iter()
        .chain(entries.values().map(|e| &e.plan))
        .any(|plan| required(plan, platform, target))
    {
        compat.inputs["dropAcceptEndings"] = serde_json::json!(true);
        compat.id = crate::compat::compatibility_digest(&compat.inputs);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use std::path::Path;

    fn app(name: &str, accept: &str) -> crate::TempDir {
        let dir =
            std::env::temp_dir().join(format!("exact-drop-endings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("app.json"),
            r#"{"app":{"id":"dev.test.endings","name":"Endings"}}"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("app.contract"),
            format!("component App\n  state taken = 0\n  action took(e: DragEvent)\n    taken = e.files.length\n  view\n    main\n      view drop=took dropAccept=\"{accept}\" width=\"12rem\" height=\"6rem\"\n        text \"Drop a CSV\"\n      text `${{taken}}`\n"),
        )
        .unwrap();
        crate::TempDir(dir)
    }

    /// The app's compatibility id, through this input's code path or
    /// (`main`) without it, as main computes it.
    fn compat_for(dir: &Path, platform: &str, target: &str, main: bool) -> crate::compat::Compat {
        let manifest = contract::Manifest::read(dir).unwrap();
        super::SKIP.with(|s| s.set(main));
        let compat =
            crate::compat::compatibility_id(dir, platform, target, &manifest, Some(""), false);
        super::SKIP.with(|s| s.set(false));
        compat.unwrap()
    }

    fn compat(dir: &Path, main: bool) -> crate::compat::Compat {
        compat_for(dir, "macos", "aarch64-apple-darwin", main)
    }

    /// A plan that names an ending gets another id: main's inputs with
    /// `dropAcceptEndings` alone added, which is what the plan requires, so
    /// a binary built from it takes the plan (`classifyArtifacts` compares
    /// the two). One that names only a type keeps main's id and inputs.
    #[test]
    fn the_id_moves_exactly_when_a_plan_names_an_ending() {
        for (name, accept) in [("ending", ".csv"), ("issue", "text/csv,.csv")] {
            let named = app(name, accept);
            let (now, main) = (compat(&named, false), compat(&named, true));
            assert_eq!(now.inputs["dropAcceptEndings"], json!(true), "{accept}");
            assert_ne!(now.id, main.id, "{accept}");
            let mut without = now.inputs.clone();
            without.as_object_mut().unwrap().remove("dropAcceptEndings");
            assert_eq!(without, main.inputs, "{accept}: nothing else differs");
            assert_eq!(crate::compat::compatibility_digest(&without), main.id);
            let plan = contract::compile_path(&named.join("app.contract")).unwrap();
            let graph = crate::receipt::plan_graph(
                &plan.encode(),
                &now.inputs,
                "aarch64-apple-darwin",
                &named,
            )
            .unwrap();
            let requires = &graph["artifacts"][0]["requires"]["dropAcceptEndings"];
            assert_eq!(requires, &now.inputs["dropAcceptEndings"], "{accept}");
            let _ = std::fs::remove_dir_all(named);
        }
        let typed = app("typed", "image/*");
        let (now, main) = (compat(&typed, false), compat(&typed, true));
        assert_eq!(now.id, main.id);
        assert_eq!(now.inputs, main.inputs);
        assert!(
            now.inputs.get("dropAcceptEndings").is_none(),
            "{}",
            now.inputs
        );
        let _ = std::fs::remove_dir_all(typed);
    }

    /// UI Gallery's drop zone lists files, text, links and a custom type, and
    /// no ending: it keeps main's id and inputs exactly.
    #[test]
    fn ui_gallery_keeps_mains_compatibility_id() {
        let gallery = Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/ui-gallery");
        let compiled = crate::colors::compiled(&gallery).unwrap();
        let mut lists = Vec::new();
        exact_runner::commands::visit_drag_literals(
            compiled.as_ref().expect("UI Gallery's plan"),
            |prop, raw| {
                if prop == exact_kernel::PropId::DropAccept {
                    lists.push(raw.to_owned());
                }
            },
        );
        assert!(
            lists.iter().any(|list| list.contains("x-exact/landmark")),
            "{lists:?}"
        );
        let (now, main) = (compat(&gallery, false), compat(&gallery, true));
        assert_eq!(now.id, main.id);
        assert_eq!(now.inputs, main.inputs);
        assert!(now.inputs.get("dropAcceptEndings").is_none());
    }

    /// A host whose drop receiver filters `dropAccept` endings (macOS,
    /// iOS/iPadOS and the web) advertises `dropAcceptEndings` in a binary built
    /// from a plan that names one, and the plan requires it, so an older
    /// binary of that host, which lacks the input, is refused the plan. Linux,
    /// Android, Windows, tvOS and watchOS neither advertise nor require it:
    /// their binaries take the plan, built before it or after.
    #[test]
    fn only_hosts_that_implement_endings_advertise_and_require_the_input() {
        let named = app("platforms", "text/csv,.csv");
        let plan = contract::compile_path(&named.join("app.contract")).unwrap();
        let plan_bytes = plan.encode();

        for (platform, target) in [
            ("macos", "aarch64-apple-darwin"),
            ("ios", "aarch64-apple-ios"),
            ("web", "wasm32-unknown-unknown"),
        ] {
            let (now, older) = (
                compat_for(&named, platform, target, false),
                compat_for(&named, platform, target, true),
            );
            assert_eq!(
                now.inputs["dropAcceptEndings"],
                json!(true),
                "{platform}/{target}"
            );
            assert_ne!(now.id, older.id, "{platform}/{target}");
            assert!(older.inputs.get("dropAcceptEndings").is_none());
            for inputs in [&now.inputs, &older.inputs] {
                let graph =
                    crate::receipt::plan_graph(&plan_bytes, inputs, target, &named).unwrap();
                assert_eq!(
                    graph["artifacts"][0]["requires"]["dropAcceptEndings"],
                    json!(true),
                    "{platform}/{target}: the plan requires what an older binary lacks"
                );
            }
        }

        let win_app = crate::TempDir(
            std::env::temp_dir().join(format!("exact-drop-endings-win-{}", std::process::id())),
        );
        let _ = std::fs::remove_dir_all(&win_app);
        std::fs::create_dir_all(&win_app).unwrap();
        std::fs::write(
            win_app.join("app.json"),
            r#"{"app":{"id":"dev.test.endings","name":"Endings"},"deploy":{"store":{"windows":"0"}}}"#,
        )
        .unwrap();
        std::fs::write(
            win_app.join("app.contract"),
            std::fs::read_to_string(named.join("app.contract")).unwrap(),
        )
        .unwrap();

        for (dir, platform, target) in [
            (named.0.as_path(), "linux", "x86_64-unknown-linux-gnu"),
            (named.0.as_path(), "android", "aarch64-linux-android"),
            (named.0.as_path(), "linux", "aarch64-linux-android"),
            (win_app.0.as_path(), "windows", "x86_64-pc-windows-msvc"),
            (named.0.as_path(), "ios", "aarch64-apple-tvos"),
            (named.0.as_path(), "ios", "aarch64-apple-watchos"),
        ] {
            let (now, older) = (
                compat_for(dir, platform, target, false),
                compat_for(dir, platform, target, true),
            );
            assert!(
                now.inputs.get("dropAcceptEndings").is_none(),
                "{platform}/{target} must not advertise dropAcceptEndings: {}",
                now.inputs
            );
            assert_eq!(now.id, older.id, "{platform}/{target}");
            let graph = crate::receipt::plan_graph(&plan_bytes, &now.inputs, target, dir).unwrap();
            let requires = &graph["artifacts"][0]["requires"];
            assert!(
                requires.is_object() && requires.get("dropAcceptEndings").is_none(),
                "{platform}/{target} must not require dropAcceptEndings: {requires}"
            );
        }

        let _ = std::fs::remove_dir_all(win_app);
        let _ = std::fs::remove_dir_all(named);
    }
}
