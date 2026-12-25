# Exports the module inputs that a Play worker needs to $play_input. `build.sh` sources this file.
# The export gets its name once it has passed the check.
play_output=$play_input
play_input=$stage/play

# Generate FULL debug metadata on the NDK-equipped builder. Keep the
# unstripped ELF for the publisher's code and build-ID checks. The libraries of
# Android archives have neither.
play_debug_metadata() {
    objcopy="$ndk/toolchains/llvm/prebuilt/$ndk_host/bin/llvm-objcopy"
    if [ ! -x "$objcopy" ]; then
        echo "Install the selected Android NDK with llvm-objcopy to prepare Play debug metadata." >&2
        exit 2
    fi
    mkdir -p "$play_input/debug/arm64-v8a"
    for lib in "$stage/lib/arm64-v8a/"*.so; do
        name=$(basename "$lib")
        [ -f "$stage/unstripped/$name" ] || continue
        "$objcopy" --only-keep-debug "$stage/unstripped/$name" "$play_input/debug/arm64-v8a/$name.dbg"
    done
}

mkdir "$play_input"
cp -R "$stage/assets" "$stage/lib" "$stage/dex" "$stage/unstripped" "$play_input/"
play_debug_metadata
cp "$stage/AndroidManifest.xml" "$play_input/"
if [ -f "$nv_stage/src/component-digest" ]; then
    cp "$nv_stage/src/component-digest" "$play_input/"
fi
if [ -d "$stage/META-INF" ]; then
    cp -R "$stage/META-INF" "$play_input/"
fi
if [ -f "$nv_stage/src/resources.zip" ]; then
    cp "$nv_stage/src/resources.zip" "$nv_stage/src/resource-ids.txt" "$play_input/"
fi
host_tool exact-android-tool check-hybrid-entries --play-input "$play_input"
mv "$play_input" "$play_output"
