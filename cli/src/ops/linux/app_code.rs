//! Compiles a single-app Linux presenter linking compiled app code beside collections, accounts,
//! live activities, Rust queries, document stores, or signed updates (LLP 1279).
use super::{programs::link_window, updates};
use exact_linux_api as api;
use exact_plan::Plan;
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

pub(super) fn copy_libraries(
    dir: &Path,
    lib: &Path,
    surfaces: bool,
    app_code: bool,
) -> std::io::Result<()> {
    use exact_module_schema::local::rust::desktop::PREFIX as MODULE;
    for file in fs::read_dir(dir)? {
        let file = file?;
        let name = file.file_name();
        let text = name.to_string_lossy();
        // This private staging directory contains the runtime dependencies selected by the linker.
        let runtime = app_code
            && text.starts_with("lib")
            && text.ends_with(".so")
            && text != api::app_code::FILE
            && file.file_type()?.is_file();
        if runtime || text.starts_with(MODULE) {
            fs::copy(dir.join(&name), lib.join(&name))?;
        }
    }
    if surfaces {
        fs::copy(dir.join(api::surfaces::FILE), lib.join(api::surfaces::FILE))?;
    }
    if app_code {
        fs::copy(dir.join(api::app_code::FILE), lib.join(api::app_code::FILE))?;
    }
    Ok(())
}

pub(super) fn collection_inputs(
    root: &Path,
    map: &contract::SourceMap,
    plan: &Plan,
    code: &exact_library_build::DesktopAppCode,
    script: bool,
    release: bool,
) -> Result<(api::app_code::AppCode, Option<Vec<u8>>), String> {
    let meta = api::app_code::AppCode::new(code.sends_http, code.owned.clone())
        .with_services(code.service_names());
    let module = if script {
        let direct = crate::ops::stage::direct_surface(root, code.uses_direct)?;
        Some(super::compile_script_with_direct(
            exact_js_ts_build::calls::compile_with_direct,
            map,
            plan,
            &code.owned,
            direct.as_ref(),
            release,
        )?)
    } else {
        None
    };
    Ok((meta, module))
}

pub(super) fn app_code_host(
    bound: &api::App,
    plan: &Plan,
    signed: bool,
) -> Result<(Vec<&'static str>, String), String> {
    let provider = bound.provider(plan);
    let http = bound.app_code.as_ref().is_some_and(|code| code.http);
    let push_window_parts = |f: &mut Vec<&'static str>| {
        if api::iframe(plan) {
            f.push("reader");
        }
        if api::opens_browser(plan) {
            f.push("web-links");
        }
        if api::status_item(plan) {
            f.push("tray");
        }
        if bound.surfaces.is_some() {
            f.push("surfaces");
        }
        if api::videos::used(plan) {
            f.push("videos");
        }
        if api::sounds::used(plan) {
            f.push("sounds");
        }
        if api::clock(bound, plan) {
            f.push("wall-clock");
        }
        if api::context_presenter(plan) {
            f.push("context-menus");
        }
        if exact_core_link::plan_uses_refresh(plan) {
            f.push("gtk-refresh");
        }
        if api::popover_actions(plan) {
            f.push("popover-commands");
        }
        if bound.draws_ranges(plan) {
            f.push("field-decorations");
        }
        if !bound.streams.is_empty() {
            f.push(if api::sockets(&bound.streams) {
                "socket-streams"
            } else {
                "event-streams"
            });
        }
        if let Some(code) = &bound.app_code {
            for svc in &code.services {
                match svc.as_str() {
                    "timers" => f.push("app-code-timers"),
                    "life" => f.push("app-code-life"),
                    "secrets" => f.push("app-code-secrets"),
                    "files" => f.push("app-code-files"),
                    "background" => f.push("app-code-background"),
                    _ => {}
                }
            }
        }
    };
    let (mut features, entry_call) = if signed {
        let mut f = vec!["signed-network"];
        match provider {
            api::Provider::AppCode => f.push("desktop-app-code"),
            api::Provider::AppCodeHttp => f.push("desktop-app-code-http"),
            api::Provider::ScriptAppCode => f.push("desktop-script-app-code"),
            api::Provider::ScriptAppCodeHttp => f.push("desktop-script-app-code-http"),
            other => {
                return Err(format!(
                    "unexpected signed Linux app-code presenter {other:?}"
                ))
            }
        }
        push_window_parts(&mut f);
        (
            f,
            "exact_linux::desktop::updates::run_installed()".to_owned(),
        )
    } else {
        match provider.base() {
            api::Provider::AppCode => {
                let mut f = vec!["desktop-app-code"];
                push_window_parts(&mut f);
                (
                    f,
                    "exact_linux::desktop::app_code::run::<false>()".to_owned(),
                )
            }
            api::Provider::AppCodeHttp => {
                let mut f = vec!["desktop-app-code-http"];
                push_window_parts(&mut f);
                (
                    f,
                    "exact_linux::desktop::app_code::run::<true>()".to_owned(),
                )
            }
            api::Provider::ScriptAppCode => {
                let mut f = vec!["desktop-script-app-code"];
                push_window_parts(&mut f);
                (
                    f,
                    "exact_linux::desktop::app_code::run_script::<false, ()>()".to_owned(),
                )
            }
            api::Provider::ScriptAppCodeHttp => {
                let mut f = vec!["desktop-script-app-code-http"];
                push_window_parts(&mut f);
                (
                    f,
                    "exact_linux::desktop::app_code::run_script::<true, std::sync::Arc<exact_linux::app_files::AppFiles>>()"
                        .to_owned(),
                )
            }
            // `base` is that of an app.ts without compiled code.
            api::Provider::Script if provider == api::Provider::ScriptActor => {
                let mut f = vec!["script-actor"];
                f.push(match http {
                    true => "desktop-script-app-code-http",
                    false => "desktop-script-app-code",
                });
                push_window_parts(&mut f);
                (f, "exact_linux::desktop::script::actor::run()".to_owned())
            }
            api::Provider::Activities => {
                let mut f = match http {
                    true => vec!["activities", "app-code-http"],
                    false => vec!["activities", "app-code"],
                };
                push_window_parts(&mut f);
                (
                    f,
                    format!("exact_linux::desktop::activity::installed_app_code::<{http}>()"),
                )
            }
            api::Provider::Documents => {
                let motion = matches!(provider, api::Provider::MotionWindow(_));
                let has_script = matches!(
                    &bound.payload,
                    Some(api::Payload::Documents(_, module)) if !module.is_empty()
                );
                let mut f = vec!["documents-host"];
                match (has_script, http) {
                    (true, true) => f.extend(["script", "app-code-direct", "app-code-http"]),
                    (true, false) => f.extend(["script", "app-code-direct"]),
                    (false, true) => f.push("app-code-http"),
                    (false, false) => f.push("app-code"),
                }
                push_window_parts(&mut f);
                (
                    f,
                    format!("exact_linux::desktop::documents::run_app_code::<{motion}, {http}>()"),
                )
            }
            api::Provider::Origin => {
                let motion = matches!(provider, api::Provider::MotionWindow(_));
                let has_script = matches!(&bound.payload, Some(api::Payload::DeviceScript(..)));
                let commands = has_script || motion || provider == api::Provider::OriginCommands;
                let app_http = http || provider.app_http();
                let mut f = vec!["origin"];
                if commands {
                    f.push("commands");
                }
                if has_script {
                    f.extend(["script", "app-code-direct"]);
                    if app_http {
                        f.push("app-http");
                    }
                    if provider == api::Provider::OriginScriptActor {
                        f.push("script-actor");
                    }
                }
                f.push(if http { "app-code-http" } else { "app-code" });
                push_window_parts(&mut f);
                (
                    f,
                    format!(
                        "exact_linux::desktop::app_code::run_origin::<{motion}, {app_http}>({commands})"
                    ),
                )
            }
            api::Provider::Account => {
                let has_script = matches!(
                    &bound.payload,
                    Some(api::Payload::Account(a)) if a.module.is_some()
                );
                let commands = has_script || provider == api::Provider::AccountCommands;
                let mut f = vec!["account"];
                if commands {
                    f.push("commands");
                }
                if has_script {
                    f.extend(["script", "app-code-direct"]);
                }
                f.push(if http { "app-code-http" } else { "app-code" });
                push_window_parts(&mut f);
                (
                    f,
                    format!("exact_linux::desktop::account::run_app_code::<{http}>({commands})"),
                )
            }
            api::Provider::Queries | api::Provider::TimedQueries => {
                let mut f = vec!["desktop", "queries"];
                let variant = match provider {
                    api::Provider::Queries => "Queries",
                    api::Provider::TimedQueries => {
                        f.push("query-clock");
                        "TimedQueries"
                    }
                    api::Provider::QueryCommands => {
                        f.extend(["query-clock", "commands"]);
                        "QueryCommands"
                    }
                    _ => unreachable!(),
                };
                if api::live::keeps_secrets(bound) {
                    f.push("query-secrets");
                }
                if api::live::keeps_files(bound) {
                    f.push("query-files");
                }
                f.push(if http { "app-code-http" } else { "app-code" });
                push_window_parts(&mut f);
                (
                    f,
                    format!(
                        "exact_linux::desktop::app_code::run_queries::<{http}>(exact_linux_api::Provider::{variant})"
                    ),
                )
            }
            other => return Err(format!("unexpected app-code linked Linux host {other:?}")),
        }
    };
    features.sort_unstable();
    features.dedup();
    Ok((features, entry_call))
}

pub(super) fn link_app_code_host(
    root: &Path,
    app: &api::App,
    plan: &Plan,
    release: bool,
    output: &Path,
    updates: Option<&mut updates::Package>,
) -> Result<BTreeSet<PathBuf>, String> {
    let mut bound = app.clone();
    let lib_path = output.join(api::app_code::FILE);
    let read = crate::ops::stage::build_app_code(
        root,
        &root.join("target/exact-linux/app-code"),
        exact_library_build::Host::Linux,
        plan,
        release,
        &lib_path,
    )?;
    if let Some(code) = &mut bound.app_code {
        code.seal(&lib_path)?;
    }
    let (features, entry_call) = app_code_host(&bound, plan, updates.is_some())?;
    let main = format!("exact_linux::desktop_main!({entry_call});\n");
    link_window(root, features, main.into(), release, output)?;
    if let Some(updates) = updates {
        updates.bind_app_code(output, &bound, plan)?;
    } else {
        let data = api::encode(&bound, plan)?;
        fs::write(output.join("app.exact"), data).map_err(|e| format!("app.exact: {e}"))?;
    }
    Ok(read)
}

/// Cleans per-user background timers when removing (not upgrading) a `.deb` package that
/// registered compiled app-code background schedules (LLP 1279 step 5d).
///
/// Never touches user home folders as root: units carry `ConditionFileIsExecutable=<exe>` so they
/// become inert once the package is gone, and `prerm remove` invokes `<exe> --clean-background` as
/// each user who has a running `systemd --user` manager.
pub(super) fn systemd_timer_cleanup_scripts(root: &Path, app_id: &str) -> std::io::Result<()> {
    let exe = format!("/usr/lib/{app_id}/app");
    let script = format!(
        "#!/bin/sh\n\
         set -e\n\
         if [ \"$1\" = remove ] && [ -x \"{exe}\" ]; then\n\
           for bus in /run/user/*/bus; do\n\
             [ -S \"$bus\" ] || continue\n\
             uid=$(basename \"$(dirname \"$bus\")\")\n\
             user=$(getent passwd \"$uid\" | cut -d: -f1 || true)\n\
             if [ -n \"$user\" ]; then\n\
               su -s /bin/sh \"$user\" -c \"XDG_RUNTIME_DIR=/run/user/$uid DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$uid/bus {exe} --clean-background\" 2>/dev/null || true\n\
             fi\n\
           done\n\
         fi\n"
    );
    let control = root.join("DEBIAN");
    fs::write(control.join("prerm"), &script)
}

#[cfg(test)]
mod tests {
    #[test]
    fn debian_keeps_the_swift_runtime_beside_the_app_library() {
        let stage = tempfile::tempdir().unwrap();
        let dest = tempfile::tempdir().unwrap();
        let files = [
            super::api::app_code::FILE,
            "libswiftCore.so",
            "libdispatch.so",
        ];
        for name in files {
            std::fs::write(stage.path().join(name), name).unwrap();
        }
        super::copy_libraries(stage.path(), dest.path(), false, true).unwrap();
        for name in files {
            assert!(dest.path().join(name).is_file(), "{name}");
        }
    }

    use ring::signature::{Ed25519KeyPair, KeyPair};
    use sha2::{Digest, Sha256};

    fn signed_root(domain: &str, channel: &str) -> String {
        let pair = |seed: u8| Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap();
        let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let key_id = |k: &Ed25519KeyPair| hex(&Sha256::digest(k.public_key().as_ref()));
        let key_line =
            |k: &Ed25519KeyPair| format!("{} {}", key_id(k), hex(k.public_key().as_ref()));
        let (root_k, targets_k, ts_k) = (pair(41), pair(42), pair(43));
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let body = format!(
            "exact-trust-v1:root\ndomain {domain}\nchannel {channel}\nversion 1\n\
             issued_at {now}\nexpires_at {}\nfreshness automated:86400\n\
             max_targets_validity 86400\nroot_threshold 1\nroot_keys 1\n{}\n\
             targets_threshold 1\ntargets_keys 1\n{}\ntimestamp_threshold 1\n\
             timestamp_keys 1\n{}",
            now + 86_400 * 90,
            key_line(&root_k),
            key_line(&targets_k),
            key_line(&ts_k),
        );
        let sig = root_k.sign(body.as_bytes());
        format!(
            "{body}\n---\nsig {} {}\n",
            key_id(&root_k),
            hex(sig.as_ref())
        )
    }

    #[test]
    fn b5_deb_prerm_runs_clean_background_per_active_user_without_touching_home_as_root() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("DEBIAN")).unwrap();
        super::systemd_timer_cleanup_scripts(dir.path(), "org.example.demo").unwrap();
        let prerm = std::fs::read_to_string(dir.path().join("DEBIAN/prerm")).unwrap();
        assert!(
            !dir.path().join("DEBIAN/postrm").exists(),
            "deb must not ship a postrm deleting user home files"
        );
        assert!(
            !prerm.contains("/home") && !prerm.contains("rm -f"),
            "prerm must not touch /home or delete user files as root:\n{prerm}"
        );
        assert!(
            prerm.contains(r#"[ "$1" = remove ]"#) && !prerm.contains("purge"),
            "prerm must run only on remove (not upgrade):\n{prerm}"
        );
        assert!(
            prerm.contains("/usr/lib/org.example.demo/app --clean-background"),
            "prerm must invoke the installed app with --clean-background:\n{prerm}"
        );
        assert!(
            prerm.contains("/run/user/"),
            "prerm must run only for users with a running systemd user manager:\n{prerm}"
        );
    }

    #[test]
    fn app_rs_combines_with_collection_account_updates_queries_surfaces_and_modules() {
        let rs = r#"use exact_app::Error;
#[derive(Default)]
struct App;
exact_app::export!(App: fromRs);
impl App {
    async fn from_rs(&self) -> Result<String, Error> { Ok("rs".into()) }
}
"#;

        // 1. Local origin collection + app.rs.
        {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            std::fs::write(
                root.join("app.json"),
                r#"{"app":{"id":"org.example.colrs","name":"ColRs"}}"#,
            )
            .unwrap();
            std::fs::write(
                root.join("app.contract"),
                r#"type Note = { id: string, title: string }
collection notes: Note key id origin:
  order (id)
component App:
  resource g = fromRs() as shape string
  view:
    column:
      text g
      list virtualized=true height=160 estimated-item-height=40:
        for note in notes:
          text note.title height=40
"#,
            )
            .unwrap();
            std::fs::write(root.join("app.rs"), rs).unwrap();
            let (app, plan, _) = super::super::compile(root, false, None).unwrap();
            assert_eq!(app.provider(&plan), exact_linux_api::Provider::Origin);
            assert_eq!(
                app.app_code.as_ref().unwrap().sources,
                vec!["fromRs".to_owned()]
            );
        }

        // 2. Signed updates (host.linux.updates + delivery.json) + app.rs.
        {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            let root_text = signed_root("org.example.updrs", "stable");
            std::fs::write(
                root.join("app.json"),
                r#"{"app":{"id":"org.example.updrs","name":"UpdRs"},"host":{"linux":{"updates":{"mode":"nextLaunch"}}}}"#,
            )
            .unwrap();
            std::fs::write(
                root.join("delivery.json"),
                serde_json::json!({
                    "domain": "org.example.updrs",
                    "channel": "stable",
                    "origin": "https://updates.example.com",
                    "root_version": 1,
                    "root_text": root_text,
                    "target": "linux",
                    "runtime_abi": 1,
                    "plan_format": exact_plan::FORMAT_VERSION,
                    "schema_version": 1
                })
                .to_string(),
            )
            .unwrap();
            std::fs::write(
                root.join("app.contract"),
                "component App:\n  resource g = fromRs() as shape string\n  view:\n    text g\n",
            )
            .unwrap();
            std::fs::write(root.join("app.rs"), rs).unwrap();
            let release = exact_linux_api::delivery::Release {
                version: "1.0.0",
                build_number: None,
            };
            let (app, plan, extras) = super::super::compile(root, false, Some(release)).unwrap();
            assert_eq!(app.provider(&plan), exact_linux_api::Provider::AppCode);
            assert!(extras.updates.is_some());
        }

        // 3. Surfaces + native module + app.rs.
        {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            std::fs::create_dir_all(root.join("modules/meter/linux")).unwrap();
            std::fs::write(
                root.join("modules/meter/module.contract"),
                "module:\n  async read(name: string) -> string\n",
            )
            .unwrap();
            std::fs::write(root.join("modules/meter/linux/lib.rs"), "// double").unwrap();
            std::fs::write(
                root.join("app.json"),
                r#"{"app":{"id":"org.example.modrs","name":"ModRs"},"packages":["local/meter"],"surfaces":{"meter":"meter::Meter"}}"#,
            )
            .unwrap();
            std::fs::write(
                root.join("app.contract"),
                r#"use read from "local/meter"
component App:
  resource g = fromRs() as shape string
  mutation m as shape string
  action go:
    send m = read(name="a")
  view:
    column:
      text g
      canvas surface=meter width=100 height=40
      button "Go" press=go
"#,
            )
            .unwrap();
            std::fs::write(root.join("app.rs"), rs).unwrap();
            let (app, plan, extras) = super::super::compile(root, false, None).unwrap();
            assert_eq!(app.provider(&plan), exact_linux_api::Provider::Providers);
            assert!(app.app_code.is_some());
            assert!(extras.surfaces.is_some());
        }
    }

    #[test]
    fn multi_language_compiled_apps_combine_on_linux() {
        for (file, code) in [
            ("app.cpp", "EXACT_EXPORT(App, fromLang);\n"),
            ("app.zig", "pub const exact_sources = .{\"fromLang\"};\n"),
            ("app.lsr", "const EXACT_SOURCES = \"fromLang\"\n"),
            ("app.blood", "pub const EXACT_SOURCES: str = \"fromLang\"\n"),
        ] {
            // 1. Collection + compiled file.
            {
                let dir = tempfile::tempdir().unwrap();
                let root = dir.path();
                std::fs::write(
                    root.join("app.json"),
                    r#"{"app":{"id":"org.example.lincol","name":"LinCol"}}"#,
                )
                .unwrap();
                std::fs::write(
                    root.join("app.contract"),
                    r#"type Note = { id: string, title: string }
collection notes: Note key id origin:
  order (id)
component App:
  resource g = fromLang() as shape string
  view:
    column:
      text g
      list virtualized=true height=200 estimated-item-height=40:
        for n in notes:
          row height=40:
            text n.title
"#,
                )
                .unwrap();
                std::fs::write(root.join(file), code).unwrap();
                let (app, _plan, _extras) = super::super::compile(root, false, None)
                    .unwrap_or_else(|e| panic!("{file} collection: {e}"));
                assert!(app.app_code.is_some(), "{file}");
            }

            // 2. Signed updates (`delivery.json`) + compiled file.
            {
                let dir = tempfile::tempdir().unwrap();
                let root = dir.path();
                let root_text = signed_root("org.example.linupd", "stable");
                std::fs::write(
                    root.join("app.json"),
                    r#"{"app":{"id":"org.example.linupd","name":"LinUpd"},"host":{"linux":{"updates":{"mode":"nextLaunch"}}}}"#,
                )
                .unwrap();
                std::fs::write(
                    root.join("delivery.json"),
                    serde_json::json!({
                        "domain": "org.example.linupd",
                        "channel": "stable",
                        "origin": "https://updates.example.com",
                        "root_version": 1,
                        "root_text": root_text,
                        "target": "linux",
                        "runtime_abi": 1,
                        "plan_format": exact_plan::FORMAT_VERSION,
                        "schema_version": 1
                    })
                    .to_string(),
                )
                .unwrap();
                std::fs::write(
                    root.join("app.contract"),
                    // The update presenter shows no panel, and that of compiled code does.
                    "component App:\n  resource g = fromLang() as shape string\n  view:\n    column:\n      button \"More\" popovertarget=\"more\"\n      column id=\"more\" popover=\"auto\":\n        text g\n",
                )
                .unwrap();
                std::fs::write(root.join(file), code).unwrap();
                let release = exact_linux_api::delivery::Release {
                    version: "1.0.0",
                    build_number: None,
                };
                let (app, _plan, extras) = super::super::compile(root, false, Some(release))
                    .unwrap_or_else(|e| panic!("{file} updates: {e}"));
                assert!(app.app_code.is_some(), "{file}");
                assert!(extras.updates.is_some(), "{file}");
            }

            // 3. Surfaces + native module + compiled file.
            {
                let dir = tempfile::tempdir().unwrap();
                let root = dir.path();
                std::fs::create_dir_all(root.join("modules/meter/linux")).unwrap();
                std::fs::write(
                    root.join("modules/meter/module.contract"),
                    "module:\n  async read(name: string) -> string\n",
                )
                .unwrap();
                std::fs::write(root.join("modules/meter/linux/lib.rs"), "// double").unwrap();
                std::fs::write(
                    root.join("app.json"),
                    r#"{"app":{"id":"org.example.linmod","name":"LinMod"},"packages":["local/meter"],"surfaces":{"meter":"meter::Meter"}}"#,
                )
                .unwrap();
                std::fs::write(
                    root.join("app.contract"),
                    r#"use read from "local/meter"
component App:
  resource g = fromLang() as shape string
  mutation m as shape string
  action go:
    send m = read(name="a")
  view:
    column:
      text g
      canvas surface=meter width=100 height=40
      button "Go" press=go
"#,
                )
                .unwrap();
                std::fs::write(root.join(file), code).unwrap();
                let (app, _plan, extras) = super::super::compile(root, false, None)
                    .unwrap_or_else(|e| panic!("{file} modules: {e}"));
                assert!(app.app_code.is_some(), "{file}");
                assert!(extras.surfaces.is_some(), "{file}");
            }
        }
    }

    #[test]
    fn b12_linux_deb_includes_libsecret_for_app_code_secrets() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(
            root.join("app.json"),
            r#"{"app":{"id":"org.example.secrs","name":"SecRs"},"grants":["secret.keep token"]}"#,
        )
        .unwrap();
        std::fs::write(
            root.join("app.contract"),
            r#"component App:
  resource g = readTok() as shape string
  view:
    text g
"#,
        )
        .unwrap();
        std::fs::write(
            root.join("app.rs"),
            r#"use exact_app::{secrets, Error};
#[derive(Default)]
struct App;
exact_app::export!(App: readTok);
impl App {
    async fn read_tok(&self) -> Result<String, Error> {
        let _ = secrets::read("token").await?;
        Ok("ok".into())
    }
}
"#,
        )
        .unwrap();
        let (app, plan, _) = super::super::compile(root, false, None).unwrap();
        assert!(app
            .app_code
            .as_ref()
            .unwrap()
            .services
            .iter()
            .any(|s| s == "secrets"));
        let deps = super::super::debian_dependencies(&app, &plan, false);
        assert!(
            deps.contains("libsecret-1-0"),
            "app using compiled app-code secrets must declare libsecret-1-0 in deb Depends; got: {deps}"
        );
    }
}

/// Whether the build links a program for the compiled code, because no installed presenter has what
/// the window needs.
pub(super) fn links(app: &api::App, plan: &exact_plan::Plan, signed: bool) -> bool {
    use api::Provider::*;
    let provider = app.provider(plan);
    app.app_code.as_ref().is_some_and(|code| {
        !matches!(provider, DrawingActivities | Providers)
            && (signed
                || !code.services.is_empty()
                || provider == ScriptActor
                || matches!(
                    provider.base(),
                    Activities | Documents | Origin | Account | Queries | TimedQueries
                )
                || !super::parts(app, plan).is_empty())
    })
}
