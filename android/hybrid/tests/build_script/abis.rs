#[cfg(unix)]
#[test]
fn only_a_development_host_has_features_that_the_plan_does_not_use() {
    let build = super::BUILD;
    let (_, take) = build.split_once("app_ibc=$has_ibc").unwrap();
    let (take, _) = take
        .split_once(". \"$root/android/hybrid/sounds.sh\"")
        .unwrap();
    let probe = format!(
        r#"set -eu
all_features=$1 profile=$2 tier=$3 root=$4 installed=0 drawn= export_kit= has_native_views=0 has_collection=0
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
app_dir='app with spaces'
plan_answers() {{
    for arg do
        case "$arg" in
            --tier2-text) echo "$tier" ;;
            --*) printf '0 ' ;;
        esac
    done
}}
. "$root/android/hybrid/plan-features.sh"
app_ibc=$has_ibc{take}
set | sed -n -e 's/^\(has_[a-z_0-9]*\)=.*1.*/\1/p' -e 's/^\(links_records\)=1$/\1/p'"#
    );
    let taken = |all: &str, profile: &str, tier2: &str| {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let output = std::process::Command::new("/bin/sh")
            .args(["-c", &probe, "sh", all, profile, tier2, root])
            .output()
            .unwrap();
        assert!(
            output.status.success() && output.stderr.is_empty(),
            "{output:?}"
        );
        String::from_utf8(output.stdout).unwrap()
    };
    let every = taken("1", "host-dev", "0");
    let has = |feature: &str| every.lines().any(|line| line == feature);
    for feature in [
        "has_field_toolbar", // The Markdown field calls it.
        "has_haptics",
        "has_ibc",
        "has_keyboard",
        "has_transforms",
        "links_records",
    ] {
        assert!(has(feature), "{feature} is missing: {every}");
    }
    // These change the manifest, which the plan alone decides.
    assert!(!has("has_share") && !has("has_background_playback"));
    // Their Kotlin reads `app.collection` as the app opens, and this app has none.
    assert!(!has("has_collection"));
    // Their host is a part of the one for native views, which this app lacks.
    assert!(!has("has_native_slots"));
    assert_eq!(taken("0", "host-dev", "0"), "");
    assert_eq!(taken("1", "release", "0"), "");
    assert_eq!(taken("1", "host-dev", "1"), "has_tier2\n");
}

#[cfg(unix)]
#[test]
fn apk_builds_one_library_per_abi_and_shares_the_dex() {
    let script = super::BUILD;
    let selection = include_str!("../../abis.sh");
    let icons = include_str!("../../icons.sh");
    let refusal = script
        .split_once("if [ \"$abis\" != arm64-v8a ]")
        .unwrap()
        .1
        .split_once("\nfi")
        .unwrap()
        .0;
    let builds = &script
        [script.find("common_flags=$rustflags").unwrap()..script.find("echo \"[3/6]").unwrap()];
    let package = include_str!("../../package-apk.sh");
    let package = &package[package.find("    cp dex/classes").unwrap()
        ..package
            .find("\n)\n\nhost_tool exact-android-tool check-hybrid-entries")
            .unwrap()];
    let probe = format!(
        r#"set -eu
exec 3>/dev/null
app_dir=$PWD root=$PWD installed=0 export_kit= play_input= all_features=0
profile=host-dev rust_queries=0 android_lock= links= jni_map_file= cargo_feature_flags= rustflags=
ndk=ndk ndk_host=host api_level=29 ar_bin=ar nv_stage=modules drawn= has_uniform=0 has_app_code=0 storage=$PWD compiled=compiled last_features=features
require_ndk() {{ :; }}
run_locked_cdylib_build() {{
    case "$*" in
        *"--target aarch64-linux-android "*) test "$CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER" = ndk/toolchains/llvm/prebuilt/host/bin/aarch64-linux-android29-clang ;;
        *"--target armv7-linux-androideabi "*) test "$CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER" = ndk/toolchains/llvm/prebuilt/host/bin/armv7a-linux-androideabi29-clang ;;
        *) exit 1 ;;
    esac
    echo "$rust_target" > "$2"
}}
strip_library() {{ cp "$stage/unstripped/libexact_android.so" "$stage/lib/$abi/"; }}
delivery_library() {{ :; }}
sound_library() {{ :; }}
widget_library() {{ :; }}
build() (
    stage=$PWD/$1
    kotlin_work="$stage/kotlin"
    mkdir -p "$stage/unstripped" "$stage/dex"
    touch "$stage/features" "$stage/dex/classes.dex"
    {selection}
    host_tool() {{ test "$2" != record-icons || exit 1; }}
    {icons}
    if [ "$1" = device ]; then record_published_icons; fi
    {builds}
    cd "$stage"
    {package}
    unzip -Z1 unsigned.apk
)
mkdir -p "$nv_stage/src/jni"
if (abis=armeabi-v7a; if [ "$abis" != arm64-v8a ]{refusal}
fi) 2>error; then exit 1; fi
grep -qF host.android.abis error
grep -qF -- "--abis arm64-v8a" error
app_abis=arm64-v8a
test "$(build plain)" = "classes.dex
lib/arm64-v8a/libexact_android.so"
app_abis=armeabi-v7a,arm64-v8a
test "$(build both | sort)" = "classes.dex
lib/arm64-v8a/libexact_android.so
lib/armeabi-v7a/libexact_android.so"
test -f both/unstripped/armeabi-v7a/libexact_android.so
test "$(cat both/lib/armeabi-v7a/libexact_android.so)" = armv7-linux-androideabi
adb() {{ echo armeabi-v7a,armeabi; }}
all_features=1
test "$(build device)" = "classes.dex
lib/armeabi-v7a/libexact_android.so"
"#
    );
    let tmp = tempfile::tempdir().unwrap();
    assert!(std::process::Command::new("sh")
        .args(["-c", &probe])
        .env_remove("ANDROID_HOME")
        .env_remove("ANDROID_SDK_ROOT")
        .env_remove("abis")
        .current_dir(tmp.path())
        .status()
        .unwrap()
        .success());
}

#[cfg(unix)]
#[test]
fn play_lists_only_the_apps_with_a_tv_banner() {
    let package = include_str!("../../package-apk.sh");
    let (manifest, _) = package.split_once("\ndelivery_manifest").unwrap();
    let probe = format!(
        r#"set -eu
exec 3>/dev/null
root=$1 stage=$PWD nv_stage=$PWD/modules app_dir=$PWD play_input=play
pkg=org.exact.probe app_name=Probe drawn= allow_cleartext=0 api_level=29
has_background_playback=0 vulkan_optional=
host_tool() {{
    if [ "$2" = stage-icon ] && [ "$5" = play ] && [ "$tv" = 1 ]; then
        mkdir -p "$4/drawable-xhdpi"
    fi
}}
ndk=$PWD ndk_host=fixture build_tools=$PWD
mkdir -p assets lib dex unstripped toolchains/llvm/prebuilt/fixture/bin inherited/drawable-xhdpi
ln -s /usr/bin/true toolchains/llvm/prebuilt/fixture/bin/llvm-objcopy
cat > aapt2 <<'SH'
#!/bin/sh
set -eu
test "$1 $2 $4" = "compile --dir -o"
test -d "$3/drawable-xhdpi"
touch "$5"
SH
chmod +x aapt2
export EXACT_ANDROID_ICON=$PWD/inherited
for tv in 0 1; do
    . "$root/android/hybrid/icons.sh"
    {manifest}
    grep -q 'category.LAUNCHER"' AndroidManifest.xml
    for part in 'android:banner="@drawable/exact_tv_banner"' LEANBACK_LAUNCHER \
        'android.hardware.touchscreen" android:required="false"' \
        'android.software.leanback" android:required="false"'; do
        test "$(grep -Fc "$part" AndroidManifest.xml)" = "$tv"
    done
    (play_input=$PWD/export-$tv; . "$root/android/hybrid/play-input.sh")
done
test ! -e export-0/banner.zip
test -f export-1/banner.zip
mkdir -p "$nv_stage/src"
touch "$nv_stage/src/resources.zip" "$nv_stage/src/resource-ids.txt"
(play_input=$PWD/combined; . "$root/android/hybrid/play-input.sh")
test -f combined/resources.zip
test -f combined/resource-ids.txt
test ! -e combined/banner.zip
mkdir kotlin-aars
echo kotlin | tee kotlin-aars/resources.zip > kotlin-aars/resource-ids.txt
(play_input=$PWD/both; . "$root/android/hybrid/play-input.sh")
test ! -s both/resources.zip
rm "$nv_stage/src/resources.zip" "$nv_stage/src/resource-ids.txt"
(play_input=$PWD/kotlin; . "$root/android/hybrid/play-input.sh")
test ! -e kotlin/resources.zip
for export in both kotlin; do
    cmp kotlin-aars/resources.zip $export/kotlin-resources.zip
    cmp kotlin-aars/resource-ids.txt $export/resource-ids.txt
    test ! -e $export/banner.zip
done"#
    );
    let tmp = tempfile::tempdir().unwrap();
    assert!(std::process::Command::new("sh")
        .args([
            "-c",
            &probe,
            "sh",
            concat!(env!("CARGO_MANIFEST_DIR"), "/../..")
        ])
        .current_dir(tmp.path())
        .status()
        .unwrap()
        .success());
}
