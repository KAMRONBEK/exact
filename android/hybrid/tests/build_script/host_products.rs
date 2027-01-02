#[test]
fn packaged_host_classes_reject_stale_or_damaged_products() {
    let cache = include_str!("../../host-products.sh");
    let omissions = include_str!("../../compile/compile-only.txt");
    let tmp = std::env::temp_dir().join(format!("exact-host-classes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    // Use the real shell function with stand-in files. No SDK or compiler runs in this test.
    let probe = format!(
        r#"set -eu
root=$PWD
stage="$root/with space"
nv_stage="$root/modules"
mkdir -p target/android android/hybrid/compile "$stage" "$nv_stage" jdk/bin jdk/lib
export JAVA_HOME="$root/jdk" PATH="$root/jdk/bin:$PATH"
touch jdk/bin/java jdk/bin/javac jdk/lib/modules
set -- android/hybrid/build.sh android/hybrid/host-products.sh android/hybrid/plan-features.sh \
    android/hybrid/provider-flags.sh android/hybrid/abis.sh android/hybrid/host-sources.sh android/hybrid/rust-queries.sh android/hybrid/sounds.sh \
    android/hybrid/widgets.sh android/hybrid/icons.sh android/hybrid/offline.sh
omissions=android/hybrid/compile/compile-only.txt
touch "$@" "$omissions"
chmod +x jdk/bin/java jdk/bin/javac
drawn=""
kotlin_compiler_cp="$root/compiler.jar"
kotlinc=""
android_jar="$root/android.jar"
kotlin_stdlib="$root/kotlin.jar"
r8_jar="$root/r8.jar"
api_level=29
touch Host.kt compiler.jar android.jar kotlin.jar
printf '%s\0' "$root/Host.kt" > "$stage/kt-sources.list"
printf host > "$stage/app-classes.jar"
printf api > "$nv_stage/exact-native-api.jar"
{cache}
miss() {{
    if host_product classes load; then echo "unexpected reuse for $1" >&2; exit 1; fi
}}
miss cold
host_product classes save
mkdir -p "$stage/dex" android/hybrid/app
touch android/hybrid/app/proguard-app-code-kotlin.pro android/hybrid/app/proguard-app-code-kotlin-dev.pro
touch r8.jar android/hybrid/app/proguard-rules.pro android/hybrid/app/proguard-ibex.pro android/hybrid/app/proguard-data-actor.pro android/hybrid/app/proguard-app-code.pro android/hybrid/app/proguard-app-code-dev.pro android/hybrid/app/proguard-hrefs.pro android/hybrid/app/proguard-delivery.pro android/hybrid/app/proguard-widgets.pro
printf dex > "$stage/dex/classes.dex"
if host_product dex load; then exit 1; fi
host_product dex save
host_product dex load
profile=host-dev has_native_views=0 has_local_calls=0 has_frame_tabs=0 has_share_pictures=0 has_show_file=0 has_share_target=0 kotlin_compiler_jar=
host_dex load
mkdir "$stage/kotlin-aars"
if host_dex load || host_dex save; then echo "cached app-specific shrinker inputs" >&2; exit 1; fi
mv "$stage/kotlin-aars" "$stage/previous"
# A drawn host can carry world-specific keep rules outside the shared DEX key.
if drawn=1 host_dex load || drawn=1 host_dex save; then echo "cached a drawn host" >&2; exit 1; fi
mkdir "$nv_stage/src"
printf launcher > "$nv_stage/src/LauncherIcons.kt"
printf '%s\0' "$nv_stage/src/LauncherIcons.kt" >> "$stage/kt-sources.list"
if host_dex load || host_dex save; then echo "cached an app's launcher" >&2; exit 1; fi
printf '%s\0' "$root/Host.kt" > "$stage/kt-sources.list"
host_product dex load
printf changed > "$omissions"
miss "$omissions"
if host_product dex load; then echo "reused DEX for $omissions" >&2; exit 1; fi
: > "$omissions"
host_product classes load
host_product dex load
if api_level=30 host_product dex load; then echo "reused API 29 DEX" >&2; exit 1; fi
api_level=30 host_product classes load
printf modified > "$nv_stage/provider.kt"
printf shifted > "$nv_stage/R.jar"
printf old > "$stage/app-classes.jar"
printf old > "$nv_stage/exact-native-api.jar"
host_product classes load
test "$(cat "$stage/app-classes.jar")" = host
test "$(cat "$nv_stage/exact-native-api.jar")" = api
for file in Host.kt compiler.jar android.jar kotlin.jar jdk/lib/modules "$@"; do
    printf changed > "$file"
    miss "$file"
    : > "$file"
    host_product classes load
done
(JAVA_TOOL_OPTIONS=-Xmx256m miss untracked)
KOTLINC="$root/kotlinc" host_product classes load
printf session > "$stage/SoundSession.kt"
printf '%s\0' "$root/Host.kt" "$stage/SoundSession.kt" > "$stage/kt-sources.list"
miss generated-added
host_product classes save
mv "$stage" "$root/next stage"
stage="$root/next stage"
printf '%s\0' "$root/Host.kt" "$stage/SoundSession.kt" > "$stage/kt-sources.list"
host_product classes load
printf changed > "$stage/SoundSession.kt"
miss generated-source
printf '%s\0' "$root/Host.kt" > "$stage/kt-sources.list"
touch World.java
printf '%s\0' "$root/World.java" > "$stage/java-sources.list"
miss java-added
host_product classes save
host_product classes load
printf changed > World.java
miss java-source
: > World.java
for home in kotlin brew/libexec; do
    mkdir -p "$home/bin" "$home/lib" brew/bin
    touch "$home/bin/kotlinc" "$home/lib/kotlin-compiler.jar" brew/bin/kotlinc
    kotlin_compiler_cp="" kotlinc="$root/${{home%/libexec}}/bin/kotlinc"
    miss "$home"
    host_product classes save
    host_product classes load
    printf changed > "$home/lib/kotlin-compiler.jar"
    miss "compiler in $home"
done
host_product classes save
printf damaged >> target/android/host.classes
miss damaged
printf changed > Host.kt
if host_product classes save; then exit 1; fi
miss concurrent
printf '%s' '{omissions}' > "$omissions"
classes="$stage/classes/exact/android"
mkdir -p "$classes"
touch "$classes/WorldModelsStubKt.class" "$classes/VideoStartStubKt.class" "$classes/SurfaceKeyboardStubKt.class" "$classes/SurfaceCanvas.class"
has_image_sizes=0 has_frames=0 has_field_commands=0 has_list_reveals=0 has_placement=0 has_native_views=0 omit_compile_only
test ! -e "$classes/VideoStartStubKt.class"
test ! -e "$classes/SurfaceKeyboardStubKt.class"
test ! -e "$classes/WorldModelsStubKt.class"
test -e "$classes/SurfaceCanvas.class"
"#
    );
    let result = std::process::Command::new("/bin/sh")
        .args(["-c", &probe])
        .current_dir(&tmp)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap())
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(tmp);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn world_models_and_surface_editors_select_their_own_helpers() {
    let build = super::BUILD;
    let world_flags = &build[build.find("has_world=0").unwrap()..];
    let world_flags = &world_flags[..world_flags.find("\nfi").unwrap() + 3];
    let flags = &build[build
        .find("if [ \"$has_surfaces\" = 1 ]; then\n    rustflags=")
        .unwrap()..build.find("if [ \"$has_set_scheme\"").unwrap()];
    let sources = &build[build
        .find("if [ -n \"$world_game\" ]; then\n    set --")
        .unwrap()..build.find("[ \"$has_quiet_push\" = 0 ]").unwrap()];
    let r8 = &build[build.find("set -- --release --min-api").unwrap()..];
    let r8 = &r8[..r8
        .find("if [ -f \"$stage/kotlin-aars/proguard.list\"")
        .unwrap()];
    let rules = include_str!("../../app/proguard-world-models.pro");
    let active: Vec<_> = rules
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .flat_map(str::split_whitespace)
        .collect();
    assert_eq!(
        active.join(" "),
        "-keep class dev.exact.shell.WorldModels { private static native <methods>; } -keep class exact.android.WorldModelNative { public static native <methods>; }"
    );
    let exports = &build
        [build.find("jni_exports=").unwrap()..build.find("if ! cmp -s \"$stage/jni.map").unwrap()];
    let providers = include_str!("../../provider-flags.sh");
    let probe = format!(
        r#"set -eu
root=/project host_dir=/host drawn=1 has_quiet_push=0 rustflags=""
printf '%s\n' min_sdk=30 single_line_inputs=0 keyboard=0 image_data=0 child_order=0 material_backdrop=0 \
    text_root=0 tap_positions=0 gestures=0 bound_shapes=0 bound_dashes=0 bound_outlines=0 vector_loops=0 \
    field_length=0 viewport_scheme=0 shared_streams=0 lossless_changes=0 has_data_actor=0 "surface_keyboard=$1" > "$stage/providers.meta"
set --
{providers}
{world_flags}
{flags}
{sources}
api_level=29 android_jar=android.jar has_ibc=0 has_app_code=0 app_code_dev=0 app_code_kotlin=0
app_code_kotlin_dev=0 has_hrefs=0 has_delivery=0 has_widgets=0
{r8}
printf '%s\0' "$has_keyboard" "$rustflags" "$surface_features" "$@"
cat "$stage/java-sources.list"
set +u
storage=$stage jni_map_file="$stage/jni.map"
{exports}
"#
    );
    for (world, text, models) in [
        (false, false, false),
        (false, true, false),
        (true, true, false),
        (true, false, true),
    ] {
        let stage = tempfile::tempdir().unwrap();
        std::fs::write(
            stage.path().join("world-table.meta"),
            if models { "world_models=1" } else { "" },
        )
        .unwrap();
        let output = std::process::Command::new("/bin/sh")
            .args(["-c", &probe, "build", if text { "1" } else { "0" }])
            .env("stage", stage.path())
            .env("has_surfaces", if world { "" } else { "1" })
            .env("world_game", if world { "game" } else { "" })
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let out = String::from_utf8(output.stdout).unwrap();
        let mut parts = out.split_terminator('\0');
        let editor = text && !world;
        assert_eq!(parts.next(), Some(if editor { "1" } else { "0" }), "{out}");
        let map = std::fs::read_to_string(stage.path().join("jni.map")).unwrap();
        assert_eq!(
            map.contains("Java_exact_android_WorldModelNative_*;"),
            models,
            "{map}"
        );
        let flags = parts.next().unwrap();
        assert_eq!(flags.contains("--cfg exact_world_models"), models, "{out}");
        assert_eq!(
            flags.contains("--cfg exact_android_surface_ime"),
            editor,
            "{out}"
        );
        assert_eq!(
            parts.next(),
            Some(if editor {
                "--features exact-game-android/surface-ime"
            } else {
                ""
            }),
            "{out}"
        );
        let files: Vec<_> = parts.collect();
        let rule = "/project/android/hybrid/app/proguard-world-models.pro";
        assert_eq!(
            files.windows(2).any(|pair| pair == ["--pg-conf", rule]),
            models,
            "{files:?}"
        );
        for (file, expected) in [
            ("/host/world/WorldModels.kt", models),
            ("/host/world/WorldModelsStub.kt", world && !models),
            ("/host/world/SurfaceKeyboard.kt", editor),
            (
                "/project/android/shell/models/dev/exact/shell/WorldModels.java",
                models,
            ),
            (
                "/project/android/shell/models/dev/exact/shell/ModelDownloads.java",
                models,
            ),
            ("/host/world/SurfaceKeyboardStub.kt", !world && !text),
            (
                "/project/android/shell/java/dev/exact/shell/ExactSurfaceText.java",
                editor,
            ),
            (
                "/project/android/shell/java/dev/exact/shell/ExactAppSurface.java",
                !world,
            ),
        ] {
            assert_eq!(files.contains(&file), expected, "{file} in {files:?}");
        }
    }
}

/// Every scene asks for its uniform page, and an app without that renderer has no such class.
#[test]
fn the_scene_calls_no_class_that_a_plain_app_leaves_out() {
    let omissions = include_str!("../../compile/compile-only.txt");
    let stub = include_str!("../../app/src/main/java/exact/android/UniformStub.kt");
    assert!(omissions.contains("UniformStubKt.class"));
    assert!(stub.contains("inline fun uniformPage()"));
}
