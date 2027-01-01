# Exports the module inputs that a Play worker needs to $play_input. `package-apk.sh` sources this
# file. The export gets its name once it has passed the check.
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
    for abi_dir in "$stage/lib/"*; do
        [ -d "$abi_dir" ] || continue
        abi=$(basename "$abi_dir")
        mkdir -p "$play_input/debug/$abi"
        for lib in "$abi_dir/"*.so; do
            [ -f "$lib" ] || continue
            name=$(basename "$lib")
            if [ -f "$stage/unstripped/$abi/$name" ]; then
                src="$stage/unstripped/$abi/$name"
            elif [ -f "$stage/unstripped/$name" ]; then
                src="$stage/unstripped/$name"
            else
                continue
            fi
            "$objcopy" --only-keep-debug "$src" "$play_input/debug/$abi/$name.dbg"
        done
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
if [ -f "$stage/kotlin-aars/resources.zip" ]; then
    cp "$stage/kotlin-aars/resources.zip" "$play_input/kotlin-resources.zip"
    # These IDs include those of the modules' resources.
    cp "$stage/kotlin-aars/resource-ids.txt" "$play_input/"
elif [ ! -f "$nv_stage/src/resources.zip" ] && [ -n "${EXACT_ANDROID_ICON:-}" ]; then
    "$build_tools/aapt2" compile --dir "$icon_res" -o "$play_input/banner.zip"
fi
if [ -f "$nv_stage/src/sounds.zip" ]; then cp "$nv_stage/src/sounds.zip" "$play_input/"; fi
if [ -f "$stage/widgets.zip" ]; then cp "$stage/widgets.zip" "$play_input/"; fi
host_tool exact-android-tool check-hybrid-entries --play-input "$play_input"
mv "$play_input" "$play_output"
