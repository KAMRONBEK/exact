//! The flags that the build script gives the native library for the calls of an app.

#[test]
fn only_a_fixed_build_without_a_latest_value_stream_omits_the_sharing_of_its_calls() {
    let script = super::BUILD;
    let from = script.find(
        "if [ \"$has_native_views$has_local_calls$has_event_streams$app_code_streams\" != 0000 ]; then\n    cargo_",
    );
    let block = &script[from.unwrap()..];
    let block = &block[..block.find("\nfi\n").unwrap() + 4];
    let probe = format!("set -eu\ncargo_feature_flags= rustflags=\n{block}echo \"$rustflags\"\n");
    for (shares, profile, omits) in [
        ("0", "release", true),
        ("1", "release", false),
        ("0", "web", true),
        ("1", "web", false),
        ("0", "host-dev", false),
    ] {
        let output = std::process::Command::new("/bin/sh")
            .args(["-c", &probe])
            .envs([("has_native_views", "1"), ("has_local_calls", "1")])
            .envs([("has_event_streams", "0"), ("app_code_streams", "0")])
            .env("lossless_changes", if shares == "1" { "0" } else { "1" })
            .envs([("profile", profile), ("shared_streams", shares)])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let flags = String::from_utf8(output.stdout).unwrap();
        assert_eq!(
            flags.contains("exact_no_lossless_changes"),
            shares == "1" && profile != "host-dev"
        );
        assert_eq!(
            flags.contains("exact_no_shared_streams"),
            omits,
            "{shares} {profile}"
        );
    }
}

/// An iterator of `app.ts` and a stream of compiled app code both stay open.
#[test]
fn a_release_core_keeps_open_reads_for_the_apps_that_have_them() {
    let block = "[ \"$has_data_actor${app_code_streams:-0}\" = 00 ] ||";
    let line = (super::BUILD.lines()).find(|line| line.trim().starts_with(block));
    for (actor, streams, keeps) in [("0", "0", false), ("1", "0", true), ("0", "1", true)] {
        let output = std::process::Command::new("/bin/sh")
            .args([
                "-c",
                &format!("rustflags=\n{}\necho \"$rustflags\"", line.unwrap()),
            ])
            .envs([("has_data_actor", actor), ("app_code_streams", streams)])
            .output()
            .unwrap();
        let flags = String::from_utf8(output.stdout).unwrap();
        assert_eq!(
            flags.contains("exact_data_actor"),
            keeps,
            "{actor} {streams}"
        );
    }
}

#[test]
fn script_readers_link_where_an_app_reads_a_stream_or_can_later() {
    let start = super::BUILD
        .find("if [ \"$dev_host\" = 1 ] || { [ \"$app_ibc\" = 1 ]")
        .unwrap();
    let block = &super::BUILD[start..];
    let block = &block[..block.find("\nfi\n").unwrap() + 4];
    let provider = include_str!("../../provider-flags.sh");
    let provider = &provider[provider.find("provider_flag() {").unwrap()..];
    let provider = &provider[..provider.find("\n}\n").unwrap() + 3];
    let stage = tempfile::tempdir().unwrap();
    let probe = format!("set -eu\n{provider}rustflags=\n{block}echo \"$rustflags\"");
    for (host, updates, ibc, metadata, reads) in [
        ("0", "0", "0", "", false),
        ("0", "0", "1", "module_streams=0\n", false),
        ("0", "0", "1", "module_streams=1\n", true),
        ("0", "1", "0", "", false),
        ("0", "1", "1", "module_streams=0\n", true),
        // The first app of this host has no TypeScript, so nothing reports its streams.
        ("1", "0", "0", "", true),
        ("1", "0", "1", "module_streams=0\n", true),
    ] {
        std::fs::write(stage.path().join("providers.meta"), metadata).unwrap();
        let output = std::process::Command::new("/bin/sh")
            .args(["-c", &probe])
            .envs([
                ("dev_host", host),
                ("app_ibc", ibc),
                ("has_delivery", updates),
            ])
            .env("stage", stage.path())
            .output()
            .unwrap();
        assert!(output.status.success());
        assert_eq!(String::from_utf8_lossy(&output.stderr), "");
        let flags = String::from_utf8(output.stdout).unwrap();
        for flag in ["exact_script_streams", "exact_data_actor"] {
            assert_eq!(
                flags.contains(flag),
                reads,
                "{host} {updates} {ibc} {metadata}"
            );
        }
    }
}

/// Requests of `app.ts` use the queue of module calls, and the bridge only when a module does.
/// Requests of `app.rs` need neither.
#[test]
fn an_app_that_sends_requests_has_no_bridge_for_module_calls() {
    let script = super::BUILD;
    let block = &script[script.find("if [ \"$has_local_calls\" = 1 ] ||").unwrap()..];
    let block = &block[..block.find("if [ \"$profile\" = host-dev ]").unwrap()];
    let policy = &script[script.find("[ \"$app_code_http\"").unwrap()..];
    let policy = &policy[..policy.find("if [ \"$dev_host\"").unwrap()];
    let (clients, inputs) = include_str!("../../host-sources.sh")
        .split_once("for f in ")
        .unwrap();
    let choices = inputs.split_once("case \"$base\" in").unwrap().1;
    let choices = choices.split_once("esac").unwrap().0;
    let probe = format!(
        r#"set -eu
rustflags= actor_modules=0 app_ibc=$has_ibc
{policy}
{block}
{clients}
[ "$has_ibex_http" = "$expected_client" ]
echo $rustflags
host_dir=host
for base in LibraryHttpStub.kt LibrarySocketsStub.kt; do
    f=$host_dir/$base
    case "$base" in {choices} esac
    set -- "$@" "$f"
done
printf '%s\n' "$@"
"#
    );
    for (code, http, upload, download, secrets, flags) in [
        ("ts", "0", "0", "0", "0", ""),
        (
            "ts actor socket rust",
            "0",
            "0",
            "0",
            "0",
            "--cfg exact_actor_sockets --cfg exact_app_library \
             --cfg exact_no_actor_modules --cfg exact_no_module_calls --cfg exact_local_calls",
        ),
        (
            "ts actor socket rust compiled-ws",
            "0",
            "0",
            "0",
            "0",
            "--cfg exact_actor_sockets --cfg exact_app_sockets --cfg exact_app_library \
             --cfg exact_no_actor_modules --cfg exact_no_module_calls --cfg exact_local_calls",
        ),
        (
            "ts actor socket",
            "0",
            "0",
            "0",
            "0",
            "--cfg exact_actor_sockets --cfg exact_no_actor_modules \
             --cfg exact_no_module_calls --cfg exact_local_calls",
        ),
        // Only `app.ts` has `net.fetch`, so compiled code brings no client of its own.
        (
            "ts actor rust",
            "1",
            "0",
            "0",
            "0",
            "--cfg exact_app_http --cfg exact_no_library_http --cfg exact_app_library \
             --cfg exact_no_actor_modules \
             --cfg exact_no_module_calls --cfg exact_local_calls",
        ),
        (
            "ts actor rust compiled-fetch",
            "0",
            "0",
            "0",
            "0",
            "--cfg exact_app_http --cfg exact_app_library --cfg exact_no_actor_modules \
             --cfg exact_no_module_calls --cfg exact_local_calls",
        ),
        (
            "ts actor",
            "1",
            "0",
            "0",
            "0",
            "--cfg exact_app_http --cfg exact_no_actor_modules --cfg exact_no_module_calls --cfg exact_local_calls",
        ),
        (
            "ts actor",
            "0",
            "0",
            "0",
            "0",
            "--cfg exact_no_actor_modules --cfg exact_no_module_calls --cfg exact_local_calls",
        ),
        ("ts", "0", "0", "0", "1", "--cfg exact_app_secrets"),
        ("ts calls", "0", "0", "0", "0", "--cfg exact_local_calls"),
        (
            "ts",
            "1",
            "0",
            "0",
            "0",
            "--cfg exact_app_http --cfg exact_no_module_calls --cfg exact_local_calls",
        ),
        (
            "rust compiled-fetch",
            "0",
            "0",
            "0",
            "0",
            "--cfg exact_app_http --cfg exact_app_library",
        ),
        (
            "rust dev",
            "0",
            "0",
            "0",
            "0",
            "--cfg exact_app_code_dev --cfg exact_app_library",
        ),
        (
            "ts calls",
            "1",
            "0",
            "0",
            "0",
            "--cfg exact_app_http --cfg exact_local_calls",
        ),
        (
            "ts calls",
            "1",
            "1",
            "0",
            "0",
            "--cfg exact_app_upload --cfg exact_app_http --cfg exact_local_calls",
        ),
        (
            "ts calls",
            "1",
            "0",
            "1",
            "0",
            "--cfg exact_app_download --cfg exact_app_http --cfg exact_local_calls",
        ),
        // `app.ts` calls a function of app.rs directly; without `app.ts` nothing does.
        (
            "ts rust direct",
            "0",
            "0",
            "0",
            "0",
            "--cfg exact_app_direct --cfg exact_app_library",
        ),
        ("rust direct", "0", "0", "0", "0", "--cfg exact_app_library"),
        (
            "host",
            "0",
            "0",
            "0",
            "0",
            "--cfg exact_app_direct --cfg exact_app_code_dev --cfg exact_app_library",
        ),
        // Each service of compiled code that the app uses.
        (
            "rust timers life files background secrets",
            "0",
            "0",
            "0",
            "0",
            "--cfg exact_app_background --cfg exact_app_files --cfg exact_app_library_secrets \
             --cfg exact_app_life --cfg exact_app_timers --cfg exact_app_library",
        ),
    ] {
        let has = |part| if code.contains(part) { "1" } else { "0" };
        let output = std::process::Command::new("/bin/sh")
            .args(["-c", &probe])
            .envs([
                ("has_local_calls", has("calls")),
                ("has_ibc", has("ts")),
                (
                    "expected_client",
                    if flags.contains("exact_app_http") {
                        has("ts")
                    } else {
                        "0"
                    },
                ),
                ("has_data_actor", has("actor")),
                ("has_actor_sockets", has("socket")),
                ("app_code_sockets", has("compiled-ws")),
                ("app_code_http", has("compiled-fetch")),
                ("has_app_code", has("rust")),
                ("app_code_dev", has("dev")),
                ("dev_host", has("host")),
                ("app_code_timers", has("timers")),
                ("app_code_life", has("life")),
                ("app_code_secrets", has("secrets")),
                ("app_code_files", has("files")),
                ("app_code_background", has("background")),
                ("has_app_direct", has("direct")),
                ("has_app_http", http),
                ("has_app_upload", upload),
                ("has_app_download", download),
                ("has_app_secrets", secrets),
            ])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let selected = String::from_utf8(output.stdout).unwrap();
        let mut lines = selected.lines();
        assert_eq!(lines.next(), Some(flags), "{code}");
        let files: Vec<_> = lines.collect();
        assert_eq!(
            files.contains(&"host/appcode/LibrarySockets.kt"),
            code.contains("socket") || code.contains("compiled-ws"),
            "{code}: {files:?}",
        );
        assert_eq!(
            files.contains(&"host/appcode/LibraryHttp.kt"),
            code.contains("compiled-fetch"),
            "{code}: {files:?}",
        );
        let installer = if code.contains("compiled-ws") {
            "host/appcode/LibrarySocketsInstall.kt"
        } else {
            "host/LibrarySocketsStub.kt"
        };
        assert_eq!(files.last(), Some(&installer), "{code}: {files:?}");
    }
}

#[test]
fn only_a_development_build_compiles_the_contract_for_development() {
    let call = &super::BUILD[super::BUILD.find("if ! host_tool contract").unwrap()..];
    let call = &call[..call.find(" -o \"$stage").unwrap()];
    for (profile, flag) in [("host-dev", " --dev"), ("release", ""), ("web", "")] {
        let out = std::process::Command::new("/bin/sh")
            .args([
                "-euc",
                &format!("host_tool() {{ echo \"$*\"; }}\n{call}; then exit 1; fi"),
            ])
            .envs([("profile", profile), ("app_dir", "app")])
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8(out.stdout).unwrap(),
            format!("contract build app/app.contract --target android{flag}\n"),
        );
    }
}

#[test]
fn actor_sources_change_the_compiled_host_key() {
    let line = super::BUILD
        .lines()
        .find(|line| line.starts_with("compiled="))
        .unwrap();
    let key = |sources: &str| {
        let out = std::process::Command::new("/bin/sh")
            .args(["-ec", &format!("{line}\necho \"$compiled\"")])
            .env("EXACT_ANDROID_ACTOR", sources)
            .output()
            .unwrap();
        assert!(out.status.success());
        out.stdout
    };
    assert_ne!(key("notes"), key("tasks"));
}
