//! Runs shell functions of `build.sh` with stand-in tools and files. Together the tests whose names
//! contain `packaged` exceed the 3.5 s measurement limit of a blocking unit, so they run hourly.

const BUILD: &str = concat!(
    include_str!("../build.sh"),
    include_str!("../host-sources.sh")
);

#[cfg(unix)]
#[test]
fn cleartext_reaches_native_view_staging_without_app_code() {
    let args = BUILD
        .split_once("set -- \"$stage/assets/app.plan\"")
        .unwrap()
        .1;
    let (args, _) = args.split_once("EXACT_AAPT2=").unwrap();
    for (allow, expected) in [(0, ""), (1, "--allow-cleartext")] {
        let probe = format!(
            r#"set -eu
stage=. app_dir=. nv_stage=. offline=0 has_app_code=0 allow_cleartext={allow}
set -- app.plan {args}
printf %s "${{4:-}}""#
        );
        let output = std::process::Command::new("sh")
            .arg("-c")
            .arg(probe)
            .output()
            .unwrap();
        assert!(output.status.success());
        assert_eq!(String::from_utf8(output.stdout).unwrap(), expected);
    }
}

#[cfg(unix)]
#[test]
fn packaged_native_library_must_match_the_link_recipe() {
    let start = BUILD.find("android_recipe() {").unwrap();
    let end = BUILD[start..].find("\nout_apk=").unwrap();
    let helper = &BUILD[start..start + end];
    let probe = format!(
        r#"set -eu
{helper}
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
printf api > "$stage/jni.map"
printf original > "$stage/core-links.rs"
printf library > "$stage/libexact_android.so"
profile=host-dev
api_level=29
rustflags="--cfg exact_native"
cargo_feature_flags=app-modules
has_sounds=0
links="$stage/core-links.rs"
rec() {{ android_recipe "$stage/libexact_android.so"; }}
expected=$(rec)
test -n "$expected"
test "$expected" = "$(rec)"
test "$expected" != "$(profile=release rec)"
test "$expected" != "$(api_level=30 rec)"
test "$expected" != "$(rustflags=other rec)"
test "$expected" != "$(cargo_feature_flags=other rec)"
portable=$(links="" rec)
test "$portable" != "$expected"
printf other > "$stage/core-links.rs"
test "$portable" = "$(links="" rec)"
test "$portable" != "$(links="" rustflags=other rec)"
printf original > "$stage/core-links.rs"
mkdir -p "$stage/hosts/$expected" "$stage/hosts/other"
cp "$stage/libexact_android.so" "$stage/hosts/$expected/"
printf unrelated > "$stage/hosts/other/libexact_android.so"
select_android_library "$stage/hosts" "$stage/selected"
cmp "$stage/selected" "$stage/libexact_android.so"
if profile=release select_android_library "$stage/hosts" "$stage/wrong"; then exit 1; fi
printf changed > "$stage/hosts/$expected/libexact_android.so"
if select_android_library "$stage/hosts" "$stage/wrong"; then exit 1; fi
for file in jni.map core-links.rs libexact_android.so; do
    cp "$stage/$file" "$stage/save"
    printf changed > "$stage/$file"
    test "$expected" != "$(rec)"
    mv "$stage/save" "$stage/$file"
done
has_sounds=1
printf mixer > "$stage/libexact_sound.so"
sounds=$(rec)
test "$sounds" != "$expected"
mkdir "$stage/hosts/$sounds" "$stage/taken"
cp "$stage/libexact_android.so" "$stage/hosts/$sounds/"
if select_android_library "$stage/hosts" "$stage/taken/host"; then exit 1; fi
printf wrong > "$stage/hosts/$sounds/libexact_sound.so"
if select_android_library "$stage/hosts" "$stage/taken/host"; then exit 1; fi
cp "$stage/libexact_sound.so" "$stage/hosts/$sounds/"
select_android_library "$stage/hosts" "$stage/taken/host"
cmp "$stage/taken/libexact_sound.so" "$stage/libexact_sound.so"
"#
    );
    assert!(std::process::Command::new("/bin/sh")
        .args(["-c", &probe])
        .status()
        .unwrap()
        .success());
}

#[cfg(unix)]
#[test]
fn only_an_app_that_can_do_without_vulkan_installs_without_it() {
    let script = include_str!("../package-apk.sh");
    let (_, edit) = script.split_once("<<'PYEOF'\n").unwrap();
    let (edit, _) = edit.split_once("\nPYEOF\n").unwrap();
    let out = tempfile::tempdir().unwrap();
    let out = out.path().join("AndroidManifest.xml");
    let manifest = |drawn, optional| {
        let source = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/app/src/main/AndroidManifest.xml"
        );
        let status = std::process::Command::new("python3")
            .args(["-c", edit, source])
            .arg(&out)
            .args([
                "org.example",
                "Fog",
                drawn,
                "",
                "29",
                "",
                "",
                optional,
                "0",
                "0",
                "0",
            ])
            .status();
        assert!(status.unwrap().success());
        std::fs::read_to_string(&out).unwrap()
    };
    let feature = |required| {
        format!("android:name=\"android.hardware.vulkan.version\" android:version=\"0x401000\" android:required=\"{required}\"")
    };
    assert!(manifest("the app's surfaces", "").contains(&feature("true")));
    assert!(manifest("the app's surfaces", "1").contains(&feature("false")));
    assert!(!manifest("", "").contains("vulkan"));
}

#[test]
fn an_installed_toolchain_packages_its_sound_library() {
    let delivery = include_str!("../delivery.sh");
    let strip = &delivery[delivery.find("strip_library() {").unwrap()..];
    let strip = strip.split_once("\n}\n").unwrap().0;
    let probe = format!(
        r#"set -eu
{strip}
}}
host_library() {{ exit 1; }}
exec 3>&1
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
mkdir -p "$stage/unstripped" "$stage/lib/arm64-v8a"
printf mixer > "$stage/unstripped/libexact_sound.so"
installed=1 has_background_playback=0 strip_bin=
packed() {{ sound_session=$1; . "$2"; sound_library; ls "$stage/lib/arm64-v8a"; }}
test -z "$(packed 0 "$1")"
test "$(packed ambient "$1")" = libexact_sound.so
grep -q 'FAST_SOUND = false' "$stage/SoundSession.kt"
test "$(packed playback+fast "$1")" = libexact_sound.so
grep -q 'FAST_SOUND = true' "$stage/SoundSession.kt"
grep -q 'SOUND_SESSION = "playback"' "$stage/SoundSession.kt"
cmp "$stage/lib/arm64-v8a/libexact_sound.so" "$stage/unstripped/libexact_sound.so"
"#
    );
    let status = std::process::Command::new("/bin/sh")
        .args(["-c", &probe, "sh"])
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/sounds.sh"))
        .status()
        .unwrap();
    assert!(status.success());
}

#[cfg(unix)]
#[test]
fn a_build_shows_the_icon_names_that_it_records_with_its_steps() {
    let probe = r#"set -eu
exec 3>&1 > /dev/null
root=$PWD app_dir=app nv_stage=$(mktemp -d)
trap 'rm -rf "$nv_stage"' EXIT
host_tool() { echo "$2 $4"; }
for play_input in "" play; do
    . "$1"
    test "$icon_res" = "$nv_stage/icon"
    for development in 0 1; do record_published_icons; done
done
"#;
    let out = std::process::Command::new("/bin/sh")
        .args(["-c", probe, "sh"])
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/icons.sh"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    // The log of the builder is silent. Only an APK for other people adds names.
    assert_eq!(out.stdout, b"record-icons apk\nrecord-icons apk\n");
}

#[test]
fn apk_contract_build_selects_android_package_admission() {
    let script = BUILD.replace("\\\n", " ");
    let command = script
        .lines()
        .find_map(|line| line.split_once("host_tool contract"))
        .unwrap()
        .1;
    let args: Vec<_> = command.split_whitespace().collect();
    assert_eq!(args.first(), Some(&"build"));
    assert!(args.windows(2).any(|pair| pair == ["--target", "android"]));
}

#[cfg(unix)]
#[test]
fn document_activity_selection_follows_the_staged_manifest() {
    let script = include_str!("../host-sources.sh");
    let (_, cases) = script.split_once("case \"$base\" in").unwrap();
    let (cases, _) = cases.split_once("esac").unwrap();
    let stage = std::env::temp_dir().join(format!("exact-document-{}", std::process::id()));
    let probe = format!(
        r#"host_dir=host
base=ExactDocumentActivityStub.kt
f="$host_dir/$base"
case "$base" in{cases}esac
printf '%s' "$f""#
    );
    let select = || {
        let out = std::process::Command::new("/bin/sh")
            .args(["-eu", "-c", &probe])
            .env("nv_stage", &stage)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    std::fs::create_dir(&stage).unwrap();
    std::fs::create_dir(stage.join("src")).unwrap();
    let plain = select();
    std::fs::write(stage.join("src/document-activity"), "").unwrap();
    let document = select();
    std::fs::remove_dir_all(stage).unwrap();
    assert_eq!(plain, "host/ExactDocumentActivityStub.kt");
    assert_eq!(document, "host/window/ExactDocumentActivity.kt");
}

#[cfg(unix)]
#[test]
fn a_scene_row_selects_its_own_link_tool_here_and_in_an_installed_toolchain() {
    let part = |from: &str, to: &str| {
        let start = BUILD.find(from).unwrap();
        &BUILD[start..start + BUILD[start..].find(to).unwrap()]
    };
    let rows = part("scene_cfg=\"\"", "\n# A pill");
    let select = part("link_cfg=\"--cfg exact_android_canvas", "\nlink_dir=");
    let key = part("    key=$(python3", "\n");
    // `stage_android` in toolchain/pack.py installs a link tool under the digest of its flags.
    let installed =
        "import hashlib,sys; print(hashlib.sha256(sys.stdin.buffer.read()).hexdigest())";
    let run = |name: &str, value: u8| {
        // An unset name is empty, as an option that no plan asked for.
        let probe = format!(
            r#"has_{name}={value}
{rows}
{select}
{key}
printf '%s\n' "$link_cfg" "$selection" "$key"
printf %s "$link_cfg" | python3 -c '{installed}'
echo "app$rustflags""#
        );
        let out = std::process::Command::new("/bin/sh")
            .args(["-ec", &probe])
            .output()
            .unwrap();
        let said = String::from_utf8(out.stdout).unwrap();
        <[String; 5]>::try_from(said.lines().map(str::to_owned).collect::<Vec<_>>()).unwrap()
    };
    for name in [
        "text_language",
        "text_line_ink",
        "scroll_clip",
        "hover_look",
        "key_routes",
    ] {
        let [plain, with] = [0, 1].map(|value| run(name, value));
        let flag = format!("--cfg exact_{name}");
        for ([link, _, key, installed, app], with) in [(&plain, false), (&with, true)] {
            assert_eq!(link.ends_with(&flag), with, "{link}");
            assert_eq!(app.ends_with(&flag), with, "{app}");
            assert_eq!(key, installed, "{name}");
        }
        assert_ne!(with[1], plain[1], "{name}");
        assert_ne!(with[2], plain[2], "{name}");
    }
}

#[cfg(unix)]
#[test]
fn a_selection_builds_a_small_link_tool_unless_a_kit_ships_it() {
    let start = BUILD
        .find("        export CARGO_TARGET_DIR=\"$link_dir\"")
        .unwrap();
    let end = start + BUILD[start..].find("\n    )").unwrap();
    let build = &BUILD[start..end];
    let run = |kit: &str| {
        let probe = format!(
            "link_dir=dir link_cfg=cfg stage=s link_extra_flags= export_kit={kit}
compile_tools() {{ echo \"$CARGO_INCREMENTAL ${{CARGO_PROFILE_HOST_DEV_OPT_LEVEL-profile}}\"; }}
host_tool() {{ :; }}
{build}"
        );
        let out = std::process::Command::new("/bin/sh")
            .args(["-euc", &probe])
            .env_remove("CARGO_INCREMENTAL")
            .env_remove("CARGO_PROFILE_HOST_DEV_OPT_LEVEL")
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap()
    };
    assert_eq!(run(""), "0 0\n");
    assert_eq!(run("kit"), "0 profile\n");
}

#[cfg(unix)]
#[test]
fn a_build_that_compiles_the_host_again_says_why() {
    let from = BUILD.find("# Cargo compiles the host again").unwrap();
    let to = from
        + BUILD[from..]
            .find("\nif [ \"$abis\" != arm64-v8a ]")
            .unwrap();
    let block = &BUILD[from..to];
    let done = BUILD.lines().find(|l| l.contains(": > \"$compiled\""));
    let done = done.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let build_as = |hosts: &str, flags: &str, links: &str| {
        std::fs::write(dir.path().join("links.rs"), links).unwrap();
        let probe = format!(
            "set -eu; exec 3>&1; storage=$PWD stage=$PWD/stage links=links.rs installed=0 {hosts} \
             plan_variables='has_accent_color sound_session' has_accent_color=${{accent:-0}} sound_session=0 \
             profile=host-dev cargo_feature_flags= rustflags='{flags}'; mkdir -p stage\n\
             {block}\n{done}\ncp \"$links\" core-links.rs"
        );
        let out = std::process::Command::new("/bin/sh")
            .args(["-c", &probe])
            .current_dir(dir.path())
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    let build =
        |flags: &str, links: &str| build_as("all_features=0 dev_host=0 has_tier2=1", flags, links);
    let first = build("--cfg exact_native", "a");
    assert!(first.contains("takes a few minutes") && !first.contains("last one"));
    let feature = build("--cfg exact_native --cfg exact_motion", "a");
    assert!(
        feature.ends_with("only the last one has: motion\n"),
        "{feature}"
    );
    assert_eq!(build("--cfg exact_native --cfg exact_motion", "a"), "");
    let links = build("--cfg exact_native --cfg exact_motion", "b");
    assert!(
        links.starts_with("Compiling part of the Android host again"),
        "{links}"
    );
    let accent = build_as(
        "accent=1 all_features=0 dev_host=0 has_tier2=1",
        "--cfg exact_native --cfg exact_scene_admission",
        "b",
    );
    assert!(
        accent.ends_with("the last one has: accent_color motion scene_admission\n"),
        "{accent}"
    );
    let own = "needs a host of its own";
    let shaped = build_as(
        "all_features=1 dev_host=0 has_tier2=1",
        "--cfg exact_shaped",
        "b",
    );
    assert!(shaped.contains(own) && !build("--cfg exact_plain", "b").contains(own));
    let shared = build_as(
        "all_features=1 dev_host=1 has_tier2=0",
        "--cfg exact_every",
        "b",
    );
    assert!(shared.contains("for development") && !shared.contains(own));
    // The first development host is not compared with the host of one app.
    assert!(!shared.contains("last one"), "{shared}");
}

#[cfg(unix)]
#[test]
fn hybrid_link_keeps_the_version_script_path_in_one_argument() {
    let script = BUILD;
    let helper = &script[script.find("run_locked_cdylib_build() {").unwrap()..];
    let helper = &helper[..helper.find("\n}").unwrap() + 2];
    let play = &script[..script.find("\nrun_locked_cdylib_build()").unwrap()];
    let play = &play[play.rfind("\nif [ -n \"$play_input\" ]").unwrap()..];
    let flags = &script[script
        .find("rustflags=\"--cfg exact_android_canvas")
        .unwrap()..script.find("\nlink_extra_flags=").unwrap()];
    let cfgs = script.find("world_cfgs=").unwrap();
    let cfgs = &script[cfgs..cfgs + script[cfgs..].find('\n').unwrap()];
    let builds = script
        .split("\n        (\n")
        .filter_map(|block| block.split_once("\n        )"))
        .filter(|(block, _)| block.contains("run_locked_cdylib_build "))
        .map(|(block, _)| block.replace("cargo build ", "python3 probe.py "))
        .collect::<Vec<_>>();
    assert_eq!(builds.len(), 3);
    let queries = include_str!("../rust-queries.sh");
    let queries = &queries[queries.find("query_flags() {").unwrap()..];
    let probe = format!(
        r#"set -e
{helper}
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
cd -P "$stage"
stage=$PWD
root="$stage/Project SDK, copy"
storage="$root/target/android"
mkdir -p "$storage" unstripped
echo world_multi_touch=1 > world-table.meta
{queries}
{cfgs}
has_native_views=0
has_local_calls=0
has_app_http=0
rust_queries=0
has_motion_results=1
gestures=0
{flags}
if grep -q MotionResultsNative "$stage/jni.map" || echo "$rustflags" | grep -q exact_motion_tracks; then
    echo "a motion with no gesture player exported its track reader" >&2
    exit 1
fi
set -u
android_lock="$storage/android.lock"
world_lock="$storage/world.lock"
pkg=test
clang=clang
rust_target=aarch64-linux-android
ar_bin=ar
links=""
cat >probe.py <<'PY'
#!/usr/bin/env python3
import json, os, sys
from pathlib import Path
encoded = os.environ.get("CARGO_ENCODED_RUSTFLAGS")
flags = encoded.split("\x1f") if encoded is not None else os.environ["RUSTFLAGS"].split()
play = bool(os.environ["play_input"])
if ("link-arg=-Wl,--build-id=sha1" in flags) != play or (
        os.environ.get("CARGO_PROFILE_RELEASE_DEBUG") == "line-tables-only") != play:
    sys.exit("Play needs build IDs and debug lines in both native libraries")
maps = [f for f in flags if "--version-script" in f]
if "build-queries" in sys.argv:
    assert sys.argv[1:4] == ["--android-tool", "exact-android-tool", "build-queries"]
    # Cargo runs in the data crate, but the target belongs to the caller.
    assert Path(sys.argv[4]) / "data" / sys.argv[6] == Path.cwd() / "target/custom build"
    assert maps == [f"link-arg=--version-script={{Path.cwd()}}/Project SDK, copy/target/android/jni-motion-results-queries.map"]
    assert "exact_rust_sources" in flags
    assert "link-arg=-Wl,--icf=all" in flags
    assert "link-arg=-Wl,--pack-dyn-relocs=android+relr" in flags
    assert "link-arg=-Wl,--exclude-libs,ALL" not in flags
    assert "link-arg=-Wl,--no-eh-frame-hdr" not in flags
elif "--profile" in sys.argv:
    path = Path.cwd() / "Project SDK, copy/target/android/jni.map"
    arg = f"link-arg=--version-script={{path}}"
    if maps != [arg] or flags[-4:] != ["-C", "link-arg=-Xlinker", "-C", arg]:
        sys.exit(f"incorrect JNI map arguments: {{maps!r}}")
    web = sys.argv[sys.argv.index("--profile")+1] == "web"
    if (("panic=immediate-abort" in flags) != web or ("-Zunstable-options" in flags) != web
            or "exact_native" not in flags):
        sys.exit(f"incorrect Android flags: {{flags!r}}")
elif maps or "exact_baked_shaders" not in flags or "link-arg=-Wl,-z,max-page-size=16384" not in flags:
    sys.exit(f"incorrect surface flags: {{flags!r}}")
elif [f for f in flags if f.startswith("exact_game")] != ["exact_game_two_contacts", "exact_game_multi_touch"]:
    sys.exit(f"incorrect multi-touch flags: {{flags!r}}")
Path("library.so").touch()
print(json.dumps(dict(reason="compiler-artifact", target=dict(crate_types=["cdylib"]), filenames=["library.so"])))
PY
export play_input=""
profile=release
app_dir="$root/app"
EXACT_ANDROID_TOOLS="$stage/probe.py"
chmod +x probe.py
(
export CARGO_TARGET_DIR="target/custom build"
rust_queries=1
gestures=1
set +u
{flags}
grep -q MotionResultsNative "$stage/jni.map"
echo "$rustflags" | grep -q exact_motion_tracks
set -u
query_library
)
profile=web
({})
export CARGO_ENCODED_RUSTFLAGS="--cfg=inherited"
profile=release
play_input="$stage/play"
use_core=1
allow_cleartext=0
origin_set=0
world_game=plant-life
{play}
({})
({})
"#,
        builds[0], builds[1], builds[2]
    );
    let out = std::process::Command::new("/bin/sh")
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap())
        .args(["-c", &probe])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[cfg(unix)]
#[test]
fn app_modules_compile_each_route_once_and_name_only_jars_that_exist() {
    let script = BUILD;
    let part = |from: &str, to: &str| {
        let part = &script[script.find(from).expect(from)..];
        part.split_once(to).expect(to).0
    };
    let host = part("module_inputs=", "\nprintf");
    let modules = part(
        "    if [ \"$module_inputs\" != \"000000\" ]; then",
        "\n    set -- \"$stage/app-classes.jar\"",
    );
    let probe = format!(
        r#"set -eu
root=/checkout
android_jar=android.jar
kotlin_stdlib=stdlib.jar
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
nv_stage="$stage/nv"
mkdir -p "$nv_stage/src"
touch "$nv_stage/src/CarMessagingService.kt" "$nv_stage/src/ExactProtocol.kt" "$nv_stage/src/LauncherIcons.kt" "$nv_stage/src/release.kt"
compile_kotlin() {{
    printf '%s\n' "$@" >> "$stage/compiled"
    # release.kt constructs the service, so both must compile together.
    printf '%s\n' "$@" | grep -qxF "$nv_stage/src/CarMessagingService.kt" || {{
        echo "release.kt needs CarMessagingService.kt for $choices, shown $has_show_file" >&2
        exit 1
    }}
}}
for has_share_target in 0 1; do
for has_show_file in 0 1; do
for choices in 0000 0001 0010 0011 0100 0101 0110 0111 1000 1001 1010 1011 1100 1101 1110 1111; do
    used=${{choices%?}}
    has_share_pictures=${{choices#???}}
    rm -f "$nv_stage/src/SharedPngs.kt"
    [ "$has_share_pictures" = 0 ] || touch "$nv_stage/src/SharedPngs.kt"
    has_native_views=${{used%??}}
    has_local_calls=${{used#?}}
    has_local_calls=${{has_local_calls%?}}
    has_frame_tabs=${{used#??}}
    rm -f "$nv_stage/src/ShownFiles.kt"
    [ "$has_show_file" = 0 ] || touch "$nv_stage/src/ShownFiles.kt"
    rm -f "$nv_stage/src/ShareTarget.kt"
    [ "$has_share_target" = 0 ] || touch "$nv_stage/src/ShareTarget.kt"
    : > "$stage/compiled"
    set --
{host}
    printf '%s\n' "$@" >> "$stage/compiled"
{modules}
    if [ "$(grep -cxF "$nv_stage/src/SharedPngs.kt" "$stage/compiled")" != "$has_share_pictures" ] ||
        [ "$(grep -cxF "$nv_stage/src/ShownFiles.kt" "$stage/compiled")" != "$has_show_file" ] ||
        [ "$(grep -cxF "$nv_stage/src/ShareTarget.kt" "$stage/compiled")" != "$has_share_target" ] ||
        [ "$(grep -cxF "$nv_stage/src/ExactProtocol.kt" "$stage/compiled")" != 1 ] ||
        [ "$(grep -cxF "$nv_stage/src/CarMessagingService.kt" "$stage/compiled")" != 1 ] ||
        [ "$(grep -cxF "$nv_stage/src/LauncherIcons.kt" "$stage/compiled")" != 1 ] ||
        grep -q exact-native-api.jar "$stage/compiled"; then
        echo "views, calls, tabs, pictures $choices, shown $has_show_file, target $has_share_target:" >&2
        cat "$stage/compiled" >&2
        exit 1
    fi
done
done
done
"#
    );
    let out = std::process::Command::new("/bin/sh")
        .args(["-c", &probe])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[cfg(unix)]
#[test]
fn hybrid_build_script_handles_relative_out_paths_and_isolates_rustflags() {
    use std::process::Command;

    let script = BUILD;
    let block = |start| {
        script[script.find(start).unwrap()..]
            .split_once("\n\n")
            .unwrap()
            .0
    };
    let prepare = block("out_dir=$storage");
    let stage = block("out_dir=$(CDPATH");
    let (_, publish) = include_str!("../package-apk.sh")
        .rsplit_once("host_tool exact-android-tool \"$@\"\n")
        .unwrap();
    let tmp = std::env::temp_dir().join(format!("exact-hybrid-out-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let spaced = tmp.join("work dir");
    std::fs::create_dir_all(&spaced).unwrap();
    let expected = spaced.canonicalize().unwrap().join("rel/sub/app.apk");
    let probe = format!(
        r#"set -eu
root={tmp:?}
storage="$root/target/android"
export_kit=""
record_published_icons() {{ :; }}
ln -s . alias
out_apk=alias/rel/sub/app.apk
{prepare}
{stage}
printf x > "$stage/classes/A.class"
(cd "$stage/classes" && zip -q -r "$stage/app-classes.jar" .)
test -f "$stage/app-classes.jar"
host_dex() {{ touch "$stage/attempted"; return 1; }}
mkdir -p "$stage/lib/arm64-v8a"
touch "$stage/dex-key" "$stage/dex/classes.dex" "$stage/lib/arm64-v8a/libexact_android.so"
printf verified > "$stage/signed.apk"
{publish}
test -f "$stage/attempted"
test "$(cat "$out_apk")" = verified
printf '%s' "$out_apk"
"#
    );
    let out = Command::new("/bin/sh")
        .arg("-c")
        .arg(&probe)
        .current_dir(&spaced)
        .output()
        .expect("run /bin/sh relative --out check");
    let _ = std::fs::remove_dir_all(&tmp);
    assert!(
        out.status.success(),
        "a failed cache write must still publish to the relative output path: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(stdout.lines().last(), expected.to_str());

    // Verify every run_locked_cdylib_build block runs in a subshell so exported
    // Android RUSTFLAGS do not leak into subsequent host cargo invocations under POSIX /bin/sh.
    let queries = include_str!("../rust-queries.sh").replace("query_library() (", "(");
    let lines: Vec<&str> = script.lines().chain(queries.lines()).collect();
    let mut blocks = 0usize;
    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("run_locked_cdylib_build ") {
            blocks += 1;
            let open = (0..idx)
                .rev()
                .find(|&i| lines[i].trim() == "(")
                .expect("run_locked_cdylib_build must sit inside a (...) subshell");
            let close = (idx + 1..lines.len())
                .find(|&i| lines[i].trim() == ")")
                .expect("subshell around run_locked_cdylib_build must close");
            let body: String = lines[open..=close]
                .iter()
                .map(|l| {
                    if l.trim().starts_with("run_locked_cdylib_build ") {
                        "        run_locked_cdylib_build"
                    } else if l.trim().starts_with("cargo build")
                        || l.trim().starts_with("--")
                        || l.trim().starts_with("-p ")
                        || l.trim().starts_with("-Z ")
                    {
                        ""
                    } else {
                        *l
                    }
                })
                .filter(|l| !l.is_empty())
                .collect::<Vec<_>>()
                .join("\n");
            let exports = |body: &str| {
                let probe = format!(
                    "set -eu\nroot=/tmp\npkg=org.exact.app\nclang=fake-clang\nar_bin=fake-ar\nrustflags='-C link-arg=-Wl,--gc-sections'\nworld_cfgs= app_dir=app stage=stage profile=release cargo_feature_flags=\nrun_locked_cdylib_build() {{ :; }}\n{body}\nprintf '%s' \"${{RUSTFLAGS:-}}\"\n"
                );
                let out = Command::new("/bin/sh")
                    .env_remove("RUSTFLAGS")
                    .arg("-c")
                    .arg(probe)
                    .output()
                    .unwrap();
                assert!(
                    out.status.success(),
                    "{}",
                    String::from_utf8_lossy(&out.stderr)
                );
                out.stdout
            };
            assert!(
                exports(&body).is_empty(),
                "Android RUSTFLAGS leaked out of subshell block #{blocks}"
            );
            // Removing the subshell must leak the flags.
            let unisolated = body
                .lines()
                .filter(|l| !matches!(l.trim(), "(" | ")"))
                .collect::<Vec<_>>()
                .join("\n");
            assert!(
                !exports(&unisolated).is_empty(),
                "seeded unisolated export must visibly leak RUSTFLAGS"
            );
        }
    }
    assert_eq!(
        blocks, 4,
        "expected 4 isolated run_locked_cdylib_build subshell blocks in the build scripts"
    );
}

#[cfg(unix)]
#[test]
fn kotlin_launchers_preserve_the_classpath_and_development_jvm_flags() {
    let script = include_str!("../host-products.sh");
    let function = |name: &str| {
        let body = &script[script.find(name).unwrap()..];
        &body[..body.find("\n}\n").unwrap() + 2]
    };
    let launch = function("app_java() {");
    let compile = function("compile_kotlin() {");
    let probe = format!(
        r#"set -eu
{launch}
{compile}
java() {{
    if [ "$3" = -version ]; then return "$unsupported"; fi
    printf '<%s>' "$@"
}}
installed() {{ printf '<%s>' kotlinc "$@"; }}
kotlinc=installed
kotlin_compiler_jar=""
args() {{ compile_kotlin "$1" -classpath 'library path' 'App file.kt'; }}
common='<-jvm-target><17><-no-stdlib><-no-reflect><-classpath><library path><App file.kt>'
unset JAVA_OPTS
test "$(args java)" = "<kotlinc><-J-Xmx1G>$common"
test "$(args app_java)" = "<kotlinc><-J-Xmx1G>$common"
# An author's own options stay in force.
test "$(JAVA_OPTS=-Xmx3G; args java)" = "<kotlinc>$common"
# Bash runs a launcher that lacks the executable bit.
launcher=$(mktemp)
echo '[ -n "$BASH_VERSION" ] && printf "<%s>" kotlinc "$@"' > "$launcher"
test "$(kotlinc=$launcher; args java)" = "<kotlinc><-J-Xmx1G>$common"
rm "$launcher"

kotlin_compiler_jar='compiler path'
kotlin_compiler_cp="$kotlin_compiler_jar:library path"
plain="<-cp><$kotlin_compiler_cp><org.jetbrains.kotlin.cli.jvm.K2JVMCompiler>$common"
test "$(args java)" = "$plain"
profile=host-dev
has_native_views=1
has_local_calls=0
unsupported=0
fast="<-XX:TieredStopAtLevel=1><-XX:+UseSerialGC>$plain"
test "$(args app_java)" = "$fast"
has_native_views=0
test "$(args app_java)" = "$plain"
has_local_calls=1
test "$(args app_java)" = "$fast"
unsupported=1
test "$(args app_java)" = "$plain"
unsupported=0
for profile in release web; do test "$(args app_java)" = "$plain"; done
"#
    );
    assert!(std::process::Command::new("/bin/sh")
        .args(["-c", &probe])
        .status()
        .unwrap()
        .success());
}

#[cfg(unix)]
#[test]
fn android_build_selects_matching_tools_or_reports_the_install_command() {
    let script = BUILD;
    let selection =
        include_str!("../kotlin.sh").replace("/Applications/Android Studio.app", "$root/Studio");
    let checks = &selection[selection
        .find("require_build_tools() {")
        .expect("tool checks")..];
    let tools = script.find("\nrequire_kotlin\n").expect("Kotlin check");
    assert!(
        tools < script.find("\nhost_tool exact").unwrap(),
        "check Kotlin before Cargo compiles anything"
    );
    let tmp = std::env::temp_dir().join(format!("exact-hybrid-tools-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    // Use only paths in this fixture, even on hosts with Android Studio installed.
    let probe = format!(
        r#"set -eu
root=$(pwd -P)
sdk="$root/sdk"
api_level=29
build_tools="$sdk/build-tools"
clang="$sdk/ndk/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android29-clang"
{checks}
refused() {{
    if ("$1") 2> err; then exit 1; else test $? = 2; fi
    if ! grep -qF "$2" err; then
        echo "$1 did not report '$2' on stderr" >&2
        exit 1
    fi
}}
refused require_build_tools "sdkmanager 'build-tools;37.0.0'"
refused require_ndk "sdkmanager 'ndk;27.1.12297006'"
clang=/missing/armv7a-linux-androideabi29-clang
refused require_ndk "armv7a-linux-androideabi29-clang"
api_level=36 refused require_ndk "host.android.minSdkVersion"
mkdir tools
for tool in aapt2 clang kotlinc; do printf '#!/bin/sh\n' > "tools/$tool"; chmod +x "tools/$tool"; done
build_tools="$root/tools"
refused require_build_tools "zipalign"
cp tools/aapt2 tools/zipalign
refused require_build_tools "apksigner"
cp tools/aapt2 tools/apksigner
require_build_tools
require_d8() {{ require_build_tools d8; }}
refused require_d8 "d8"
cp tools/aapt2 tools/d8
require_d8
clang="$root/tools/clang"
require_build_tools
require_ndk

select_kotlin() {{
    {selection}
}}
HOME="$root/cache only"
unset KOTLINC KOTLIN_STDLIB
studio="$root/Studio/Contents/plugins/Kotlin/kotlinc"
pinned="$root/pinned Kotlin"
for dist in "$studio" "$pinned"; do
    mkdir -p "$dist/bin" "$dist/lib"
    cp tools/kotlinc "$dist/bin/"
    touch "$dist/lib/kotlin-stdlib.jar"
done
select_kotlin
test "$kotlin_stdlib" = "$studio/lib/kotlin-stdlib.jar"
ln -s "$pinned/bin/kotlinc" pinned
KOTLINC="$root/pinned"
select_kotlin
test "$kotlin_stdlib" = "$pinned/lib/kotlin-stdlib.jar"
KOTLIN_STDLIB="$studio/lib/kotlin-stdlib.jar"
select_kotlin
test "$kotlin_stdlib" = "$KOTLIN_STDLIB"
KOTLIN_STDLIB="$root/absent.jar"
refused select_kotlin "KOTLIN_STDLIB names no file: $root/absent.jar"
KOTLIN_STDLIB="$studio/lib/kotlin-stdlib.jar"

cache="$HOME/.gradle/caches/modules-2/files-2.1/org.jetbrains.kotlin"
compiler=kotlin-compiler-embeddable
cached_jar() {{
    mkdir -p "$cache/$1/$2/hash"
    touch "$cache/$1/$2/hash/$1-$2$3.jar"
}}
cached_jar "$compiler" 2.2.9 ""
cached_jar "$compiler" 2.2.10 ""
cached_jar "$compiler" 2.3.0 "-sources"
cached_jar kotlin-stdlib 2.2.10 "-sources"
cached_jar kotlin-stdlib 2.3.0 ""
mkdir bin
for tool in sort head grep mkdir touch chmod; do
    ln -s "$(command -v "$tool")" "bin/$tool"
done
PATH="$root/bin"
KOTLINC="$root/absent"
select_kotlin
require_kotlin
test "$kotlin_compiler_jar" = "$cache/$compiler/2.2.10/hash/$compiler-2.2.10.jar"
test "$kotlin_stdlib" = "$KOTLIN_STDLIB"
unset KOTLIN_STDLIB
select_kotlin
refused require_kotlin "put kotlinc on PATH"
PATH="$root/tools:$root/bin"
select_kotlin
refused require_kotlin "set KOTLINC and KOTLIN_STDLIB"

cached_jar kotlin-stdlib 2.2.9 ""
# A shim on PATH has no library of its own.
for PATH in "$root/bin" "$root/tools:$root/bin"; do
    select_kotlin
    require_kotlin
    test "$kotlin_compiler_jar" = "$cache/$compiler/2.2.9/hash/$compiler-2.2.9.jar"
    test "$kotlin_stdlib" = "$cache/kotlin-stdlib/2.2.9/hash/kotlin-stdlib-2.2.9.jar"
    test "$kotlin_compiler_cp" = "$kotlin_compiler_jar:$kotlin_stdlib"
done
# Android Studio's launcher needs no executable bit. An executable one still comes first.
(
    unset KOTLINC KOTLIN_STDLIB
    chmod -x "$studio/bin/kotlinc"
    PATH="$root/bin"
    select_kotlin
    require_kotlin
    test "$kotlinc" = "$studio/bin/kotlinc"
    test "$kotlin_stdlib" = "$studio/lib/kotlin-stdlib.jar"
    test -z "$kotlin_compiler_jar"
    PATH="$pinned/bin:$root/bin"
    select_kotlin
    test "$kotlinc" = "$pinned/bin/kotlinc"
)
# A shim can redirect compilation to a cache shared with older projects.
cached_jar kotlin-script-runtime 1.6.10 ""
cached_jar kotlin-reflect 1.0.0 ""
cached_jar kotlin-reflect 1.6.10 ""
cached_jar kotlin-reflect 2.2.9 "-sources"
select_kotlin
pair="$kotlin_compiler_jar:$kotlin_stdlib"
test "$kotlin_compiler_cp" = "$pair:$cache/kotlin-reflect/1.6.10/hash/kotlin-reflect-1.6.10.jar"
cached_jar kotlin-script-runtime 2.2.9 ""
cached_jar kotlin-reflect 2.2.9 ""
cached_jar kotlin-reflect 2.2.10 ""
select_kotlin
runtime="$cache/kotlin-script-runtime/2.2.9/hash/kotlin-script-runtime-2.2.9.jar"
test "$kotlin_compiler_cp" = "$pair:$runtime:$cache/kotlin-reflect/2.2.9/hash/kotlin-reflect-2.2.9.jar"
KOTLIN_STDLIB="$pinned/lib/kotlin-stdlib.jar"
select_kotlin
require_kotlin
test -z "$kotlin_compiler_jar"
test "$kotlinc" = "$root/tools/kotlinc"
test "$kotlin_stdlib" = "$KOTLIN_STDLIB"
"#
    );
    let result = std::process::Command::new("/bin/sh")
        .args(["-c", &probe])
        .current_dir(&tmp)
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(tmp);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[cfg(unix)]
#[path = "build_script/host_products.rs"]
mod host_products;

#[cfg(unix)]
#[path = "build_script/host_sources.rs"]
mod host_sources;

#[cfg(unix)]
#[path = "build_script/link_flags.rs"]
mod link_flags;

#[cfg(unix)]
#[path = "build_script/plan_features.rs"]
mod plan_features;

#[cfg(unix)]
#[path = "build_script/widgets.rs"]
mod widgets;

#[cfg(unix)]
#[test]
fn product_selection_requires_complete_metadata_and_a_fixed_plan() {
    let build = BUILD;
    let section = |start, end| {
        build
            .split_once(start)
            .unwrap()
            .1
            .split_once(end)
            .unwrap()
            .0
    };
    let (metadata, _) = include_str!("../provider-flags.sh")
        .split_once("api_level=")
        .unwrap();
    let fonts = section("has_scene_admission=0\n", "if [ \"$has_clock\"");
    let selection = section("links=\"\"\nstub_gestures=0\n", "sysroot=\"\"");
    let queries = include_str!("../rust-queries.sh");
    let queries = &queries[queries.find("query_flags() {").unwrap()..];
    let features = include_str!("../plan-features.sh");
    let (_, font_files) = features
        .split_once("# A font file in the app counts")
        .unwrap();
    let (_, font_files) = font_files.split_once('\n').unwrap();
    let probe = format!(
        r#"set -eu
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
app_dir=$stage
dev_host=0
use_core=1
has_delivery=0
has_uniform=0
has_ibc=0
has_collection=0
rust_queries=0
has_pan=0
has_route_sheets=0
has_native_views=0
has_native_slots=0
has_local_calls=0
has_quiet_push=0
world_game=
installed=0
export_kit=
has_clipboard_html=0
has_clipboard_png=0
has_color_scheme=0
has_accent_color=0
has_head=0
has_caret_color=0
has_images=0
has_source_pictures=0
picture_cache=0
has_image_events=0
case "$3" in
    image) has_images=1 ;;
    signed) has_images=1; has_delivery=1 ;;
    general) use_core=0 ;;
    routed) has_route_sheets=1 ;;
    image-events) has_images=1; has_image_events=1 ;;
    view-signed) has_native_views=1; has_delivery=1 ;;
    view-collection) has_native_views=1; has_collection=1 ;;
    view-kit) has_native_views=1; export_kit=kit ;;
    children-signed) has_native_views=1; has_native_slots=1; has_delivery=1 ;;
esac
case "$3" in
    chart) bound="bound_shapes=1 bound_dashes=0 bound_outlines=1 vector_loops=1" ;;
    gauge) bound="bound_shapes=1 bound_dashes=1 bound_outlines=0 vector_loops=0" ;;
    *) bound="bound_shapes=0 bound_dashes=0 bound_outlines=0 vector_loops=0" ;;
esac
has_fonts=0
has_font_typography=0
has_text_box=0
has_line_room=0
has_text_decoration=0
has_text_language=0
has_text_line_ink=0
has_scroll_clip=0
has_hover_look=0
has_key_routes=0
has_atoms=0
has_atom_press=0
has_field_decorations=0
has_field_toolbar=0
has_markdown_field=0
has_video_poster=0
has_scene_admission=0
material_sp=0
has_tier2=0
force_tier2=0
has_atoms=0
has_atom_press=0
has_markdown=0
host_tool() {{ :; }}
delivery_assets() {{ :; }}
{queries}
printf '%s\n' single_line_inputs=0 keyboard=0 child_order=0 image_data=0 tap_positions=0 field_length=0 viewport_scheme=0 shared_streams=0 lossless_changes=0 has_data_actor=0 "$1" "$2" "$4" $bound > "$stage/providers.meta"
{metadata}
if [ "$3" = font ]; then
    mkdir -p "$stage/assets/fonts"
    touch "$stage/assets/fonts/Book.ttf"
fi
if [ "$3" = caret ]; then has_caret_color=1; fi
case "$3" in
    field|scoped) has_keyboard=1 ;;
esac
case "$3" in
    scheme|scoped) has_color_scheme=1 ;;
esac
{font_files}
{fonts}
links=""
stub_gestures=0
{selection}
echo "$stub_gestures tap_positions=$tap_positions image_data=$has_image_data route_sheets=$has_route_sheets native_slots=$has_native_slots $rustflags"
"#
    );
    let select = |profile, root, gestures, assets, backdrop| {
        let out = std::process::Command::new("/bin/sh")
            .args(["-c", &probe, "build", root, gestures, assets, backdrop])
            .env("profile", profile)
            .output()
            .unwrap();
        // With a trap on EXIT, the sh of macOS ends with 0 after an unset variable.
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(!said.contains("unbound variable"), "{said}");
        out
    };
    let plain = "material_backdrop=0";
    let glass = "material_backdrop=1";
    for (profile, assets, backdrop, expected) in [
        (
            "release",
            "",
            plain,
            [true, true, true, false, false, false, false, false],
        ),
        (
            "host-dev",
            "",
            plain,
            [false, false, false, false, false, false, false, true],
        ),
        (
            "release",
            "font",
            plain,
            [false, true, true, true, false, false, false, false],
        ),
        (
            "release",
            "caret",
            plain,
            [true, true, true, false, false, true, true, false],
        ),
        (
            "host-dev",
            "",
            glass,
            [false, false, false, false, true, false, false, true],
        ),
    ] {
        let out = select(profile, "text_root=1", "gestures=0", assets, backdrop);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let flags = String::from_utf8(out.stdout).unwrap();
        assert_eq!(flags.starts_with("1 "), expected[2], "{flags}");
        assert_eq!(
            flags.contains("tap_positions=1"),
            profile == "host-dev",
            "{profile} {flags}"
        );
        let names = [
            "exact_text_root",
            "exact_no_markdown",
            "exact_no_gestures",
            "exact_typography",
            "exact_material_backdrop",
            "exact_scene_admission",
            "exact_caret_color",
            "exact_field_length",
        ];
        assert_eq!(
            names.map(|name| flags.split_whitespace().any(|arg| arg == name)),
            expected,
            "{profile} {assets}"
        );
    }
    for (profile, assets, decoder) in [
        ("host-dev", "image", true),
        ("release", "image", false),
        ("release", "signed", false),
    ] {
        let out = select(profile, "text_root=0", "gestures=0", assets, plain);
        assert!(out.status.success(), "{out:?}");
        let flags = String::from_utf8(out.stdout).unwrap();
        assert_eq!(
            flags.contains("image_data=1"),
            decoder,
            "{profile} {assets}"
        );
    }
    for assets in ["image", "image-events"] {
        let out = select("release", "text_root=0", "gestures=0", assets, plain);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let flags = String::from_utf8(out.stdout).unwrap();
        assert!(flags.contains("--cfg exact_core_product "));
        assert!(flags.contains("--cfg exact_canvas_images "));
        assert_eq!(
            flags.contains("--cfg exact_android_image_events "),
            assets == "image-events"
        );
    }
    // The generic engine always writes the EXDG root, including ordinary dialogs.
    // A fixed product retains the field only if its own plan uses routed sheets.
    for (assets, root, fixed) in [
        ("image", false, true),
        ("signed", true, false),
        ("general", true, false),
        ("routed", true, true),
    ] {
        let out = select("release", "text_root=0", "gestures=0", assets, plain);
        assert!(out.status.success(), "{out:?}");
        let flags = String::from_utf8(out.stdout).unwrap();
        assert_eq!(flags.contains("route_sheets=1"), root, "{assets}");
        assert_eq!(
            flags.contains("--cfg exact_core_product "),
            fixed,
            "{assets}"
        );
    }
    // The check of the APK asks only the plan whether the host places children in native views.
    for (assets, profile, children) in [
        ("view-signed", "release", false),
        ("view-collection", "release", false),
        ("view-kit", "host-dev", false),
        ("children-signed", "release", true),
    ] {
        let out = select(profile, "text_root=0", "gestures=0", assets, plain);
        assert!(out.status.success(), "{out:?}");
        let flags = String::from_utf8(out.stdout).unwrap();
        assert!(!flags.contains("--cfg exact_core_product "), "{assets}");
        assert_eq!(flags.contains("native_slots=1"), children, "{assets}");
    }
    for (assets, shapes, dashes, outlines, loops) in [
        ("chart", true, false, true, true),
        ("gauge", true, true, false, false),
        ("", false, false, false, false),
    ] {
        let out = select("release", "text_root=0", "gestures=0", assets, plain);
        assert!(out.status.success(), "{out:?}");
        let flags = String::from_utf8(out.stdout).unwrap();
        let linked = |flag: &str| flags.contains(&format!("--cfg {flag} "));
        assert_eq!(
            [
                "exact_bound_shapes",
                "exact_bound_dashes",
                "exact_bound_path",
                "exact_vector_loops"
            ]
            .map(linked),
            [shapes, dashes, outlines, loops],
            "{assets}"
        );
    }
    for assets in ["field", "scheme", "scoped"] {
        let out = select("release", "text_root=1", "gestures=0", assets, plain);
        assert!(out.status.success());
        let flags = String::from_utf8(out.stdout).unwrap();
        assert_eq!(flags.contains("exact_field_scheme"), assets == "scoped");
    }
    for (root, gestures, backdrop, key) in [
        ("text_root=1", "", plain, "gestures"),
        ("", "gestures=0", plain, "text_root"),
        ("text_root=1", "gestures=0", "", "material_backdrop"),
    ] {
        let out = select("release", root, gestures, "", backdrop);
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains(key));
    }
}

#[cfg(unix)]
#[test]
fn play_export_has_each_selected_debug_library_and_gets_its_name_after_the_check() {
    let script = include_str!("../play-input.sh");
    let probe = format!(
        r#"set -eu
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
stage="$tmp/stage"
play_input="$tmp/play input"
ndk="$tmp/ndk"
ndk_host=fixture
tools="$ndk/toolchains/llvm/prebuilt/$ndk_host/bin"
nv_stage="$tmp/nv"
mkdir -p "$stage/assets" "$stage/dex" "$stage/lib/arm64-v8a" "$stage/unstripped" "$tools"
touch "$stage/AndroidManifest.xml"
host_tool() {{
    test "$1 $2 $3" = "exact-android-tool check-hybrid-entries --play-input"
    test -f "$4/AndroidManifest.xml"
    test ! -e "$tmp/play input"
}}
cat > "$tools/llvm-objcopy" <<'SH'
#!/bin/sh
set -eu
test "$1" = --only-keep-debug
cat "$2" > "$3"
SH
chmod +x "$tools/llvm-objcopy"
for name in libexact_android.so libexact_surface.so libexact_delivery.so; do
    printf stripped > "$stage/lib/arm64-v8a/$name"
    printf '%s' "$name" > "$stage/unstripped/$name"
done
printf stale > "$stage/unstripped/unused.so"
{script}
play_input="$tmp/play input"
for name in libexact_android.so libexact_surface.so libexact_delivery.so; do
    cmp "$stage/unstripped/$name" "$play_input/debug/arm64-v8a/$name.dbg"
done
test ! -e "$play_input/debug/arm64-v8a/unused.so.dbg"
test "$(cat "$stage/lib/arm64-v8a/libexact_android.so")" = stripped
"#
    );
    assert!(std::process::Command::new("/bin/sh")
        .args(["-c", &probe])
        .status()
        .unwrap()
        .success());
}

#[cfg(unix)]
#[test]
fn the_build_takes_the_newest_ndk_and_the_keep_rules_of_the_libraries() {
    let script = BUILD;
    let line = script.find("\nndk=$(").expect("NDK selection");
    let ndk = script[line + 1..].lines().next().unwrap();
    let start = script.find("        for rules in ").expect("keep rules");
    let last = "\n        done\n";
    let end = start + script[start..].find(last).unwrap() + last.len();
    let rules = &script[start..end];
    let tmp = tempfile::tempdir().unwrap();
    let probe = format!(
        r#"set -eu
sdk="$PWD/Android sdk"
mkdir -p "$sdk/ndk/27.1.12297006" "$sdk/ndk/28.2.13676358" "$sdk/ndk/9.0.1" "$sdk/ndk/unpacked"
{ndk}
test "$ndk" = "$sdk/ndk/28.2.13676358"

nv_stage="$PWD/native views"
mkdir -p "$nv_stage/src"
set -- --release
{rules}
test "$*" = --release
touch "$nv_stage/src/activities.pro" "$nv_stage/src/layouts.pro"
{rules}
test $# = 5
test "$3" = "$nv_stage/src/activities.pro"
test "$4 $5" = "--pg-conf $nv_stage/src/layouts.pro"
"#
    );
    assert!(std::process::Command::new("/bin/sh")
        .args(["-c", &probe])
        .current_dir(tmp.path())
        .status()
        .unwrap()
        .success());
}

#[path = "build_script/abis.rs"]
mod abis;

#[path = "build_script/signing.rs"]
mod signing;
#[cfg(unix)]
#[test]
fn rust_query_services_link_only_for_their_grants() {
    let providers = include_str!("../provider-flags.sh")
        .split_once("has_inputs=")
        .unwrap()
        .0;
    let queries = include_str!("../rust-queries.sh");
    let part = |start: &str, end: &str| {
        let tail = &BUILD[BUILD.find(start).expect(start)..];
        &tail[..tail.find(end).expect(end)]
    };
    let secrets = part("has_app_secrets=0", "[ \"$app_code_http\"");
    let flags = part(
        "rustflags=\"--cfg exact_android_canvas",
        "\nlink_extra_flags=",
    );
    let sources = part(
        "if [ \"$rust_queries\" = 1 ]; then\n    if [ \"$query_files\"",
        "if [ \"$has_app_upload\"",
    );
    let probe = format!(
        r#"set -e
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
storage=$stage
host_dir=host
installed=0
app_ibc=0
{providers}
printf 'rust_queries=1\napp_secrets=%s\nquery_files=%s\n' "$1" "$2" > "$stage/providers.meta"
set --
{queries}
{secrets}
{flags}
{sources}
echo "$@"
echo "$rustflags"
cat "$stage/jni.map"
"#
    );
    for secrets in [false, true] {
        for files in [false, true] {
            let out = std::process::Command::new("/bin/sh")
                .env_clear()
                .env("PATH", std::env::var_os("PATH").unwrap())
                .args([
                    "-c",
                    &probe,
                    "query",
                    &u8::from(secrets).to_string(),
                    &u8::from(files).to_string(),
                ])
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            let linked = String::from_utf8(out.stdout).unwrap();
            for (name, expected) in [
                ("--cfg exact_rust_sources", true),
                ("Java_exact_android_RustSources_*;", true),
                ("QueryFolders.kt", files),
                ("QueryFoldersStub.kt", !files),
                ("--cfg exact_query_files", files),
                ("KeptSecrets.kt", secrets),
                ("KeptSecretsStub.kt", !secrets),
                ("--cfg exact_app_secrets", secrets),
                ("Java_exact_android_KeptSecretsNative_install;", secrets),
            ] {
                assert_eq!(
                    linked.contains(name),
                    expected,
                    "{name} secrets={secrets} files={files}\n{linked}"
                );
            }
        }
    }
}

#[cfg(unix)]
#[test]
fn gles_fallback_checks_the_second_bake_before_exporting_its_pin() {
    let stage = tempfile::tempdir().unwrap();
    std::fs::create_dir(stage.path().join("assets")).unwrap();
    std::fs::write(
        stage.path().join("world-table.meta"),
        "world_baker=shaders\n",
    )
    .unwrap();
    let script = r#"
set -eu
world_game=cup world_crate=cup vulkan_optional=1
cargo() {
    while [ "$1" != --contract ]; do shift; done
    printf abc > "$3"
    if [ "$2" = vulkan ]; then
        printf 'renderer=baked\nbundle_sha256=abc\nmanifest_sha256=def\n' > "$5"
    else
        test "$2" = gles
        printf '%s\n' "$meta" > "$5"
    fi
}
. ./bake-world.sh
sh -c 'test "$EXACT_GLES_BUNDLE_SHA256" = "$pin"'
"#;
    let pin = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    let valid = format!("renderer=baked\nbundle_sha256={pin}\nmanifest_sha256={pin}");
    for meta in [
        valid.clone(),
        valid.replace("baked", "none"),
        valid.replace("manifest_sha256", "missing"),
        valid.replace("bundle_sha256=b", "bundle_sha256=c"),
    ] {
        let output = std::process::Command::new("sh")
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .args(["-c", script])
            .env("stage", stage.path())
            .env("pin", pin)
            .env("meta", &meta)
            .env_remove("EXACT_GLES_BUNDLE_SHA256")
            .output()
            .unwrap();
        assert_eq!(output.status.success(), meta == valid, "{meta}: {output:?}");
    }
}
