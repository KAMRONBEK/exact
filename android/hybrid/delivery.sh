# Signed updates for an app with `delivery.json` (LLP 1030.006). `build.sh` sources this file.
# An app without one takes none of these steps, and its APK holds nothing of them (P9).

has_delivery=0
# A variant of the app has an update stream of its own.
delivery_json="$app_dir/delivery${EXACT_VARIANT:+.$EXACT_VARIANT}.json"
if [ -f "$delivery_json" ]; then
    # An app has one file, which can be for its iOS build. `stage-delivery` refuses an unreadable one.
    delivery_target=$(python3 -I -c 'import json, sys; print("" + json.load(open(sys.argv[1]))["target"])' \
        "$delivery_json" 2>/dev/null) || delivery_target=android-arm64
    if [ "$delivery_target" != android-arm64 ]; then
        no_delivery="it is for $delivery_target, not android-arm64"
    elif [ "$installed" = 1 ]; then
        no_delivery="this toolchain has no update library. Build it from a source checkout"
    elif [ "$use_core" != 1 ]; then
        no_delivery="only a build with --core takes them"
    else
        no_delivery=""
        has_delivery=1
    fi
    if [ "$has_delivery" = 0 ]; then
        echo "warning: This APK leaves out delivery.json and cannot receive signed updates: $no_delivery. See toolchain/guides/app.md." >&2
    fi
fi

# Asks the plan what the build must link, and keeps the queries to name those features.
plan_answers() {
    printf '%s\n' "$@" > "$stage/plan-queries"
    host_tool exact-core-link "$@"
}

# Checks the signed root, refuses by name what an update cannot serve yet, and writes the
# bootstrap with the host features this build links and the digests of the files an update
# replaces. The first call stops a build that cannot have updates. The second, before packaging,
# identifies the APK by its files and adds the images, fonts and videos bundled since the first.
delivery_assets() {
    [ "$has_delivery" = 1 ] || return 0
    {
        printf 'cleartext=%s\nopen-url=%s\nlive-updates=%s\ndrawn=%s\n' "$allow_cleartext" "$has_open_url" "$has_live_updates" "$drawn"
        # The code has these two compiled in, so an update cannot turn them off either.
        [ "$back_to_first_tab" = 1 ] && choice=on || choice=off
        echo "back-to-first-tab=$choice"
        [ -f "$nv_stage/src/natural-orientation" ] && choice=on || choice=off
        echo "natural-orientation=$choice"
        for answer in $(cat "$stage/plan-flags"); do
            read -r name <&3
            name=${name#--}
            name=${name%%=*}
            # The general engine has a layout pan, a viewport reader, routed sheets, select options
            # that change and the keyboard's focus for all plans.
            case $name in
                has-focus-stops | has-live-options | has-pan | has-route-sheets) ;;
                has-app-sources) printf 'app-sources=%s\n' "$app_ibc" ;;
                *) printf '%s=%s\n' "${name#has-}" "$answer" ;;
            esac
        done 3< "$stage/plan-queries"
        # The build can add these to what the plan asked for.
        printf 'fonts=%s\ntier2-text=%s\napp-code=%s\n' "$has_fonts" "$has_tier2" "$has_app_code"
        [ -z "${EXACT_EVENT_STREAMS-}" ] || printf 'event-streams=%s\n' "$(printf '%s' "$EXACT_EVENT_STREAMS" | tr '\n' ';')"
        # The least API and the module count follow from the module sources. The general engine
        # encodes the outlines of all plans.
        grep -v -e '^min_sdk=' -e '^staged_native_views=' -e '^text_root=' -e '^bound_outlines=' \
            -e '^viewport_scheme=' -e '^shared_streams=' -e '^lossless_changes=' \
            -e '^has_data_actor=' -e '^module_streams=' "$stage/providers.meta"
    } > "$stage/delivery.facts"
    host_tool exact-android-tool stage-delivery "$app_dir" "$stage" \
        "$stage/delivery.facts" "$nv_stage/src"
}

strip_library() {
    if [ -x "$strip_bin" ]; then
        "$strip_bin" --strip-all -o "$stage/lib/${abi:-arm64-v8a}/libexact_$1.so" "$stage/unstripped/libexact_$1.so"
    else
        cp "$stage/unstripped/libexact_$1.so" "$stage/lib/${abi:-arm64-v8a}/libexact_$1.so"
    fi
}

# Builds `libexact_$1.so`, which exports the native methods of the classes that $2 matches, with the
# flags $3 for the compiler. It holds no part of a plan, and the plan chooses only its Cargo
# features $4.
host_library() {
    printf '{\n  global:\n    Java_exact_android_%s_*;\n  local:\n    *;\n};\n' "$2" > "$stage/$1.map"
    library=$1 library_options=${3-}
    library_map="$root/target/android/$1.map"
    if ! cmp -s "$stage/$1.map" "$library_map"; then
        # Another build can read the shared file meanwhile.
        cp "$stage/$1.map" "$library_map.$$"
        mv "$library_map.$$" "$library_map"
    fi
    set -- --features "${4-}"
    library_flags="-C link-arg=-Wl,--gc-sections -C link-arg=-Wl,--icf=all -C link-arg=-Wl,--pack-dyn-relocs=android+relr -C link-arg=-Wl,--use-android-relr-tags -C link-arg=-Wl,--exclude-libs,ALL -C link-arg=-Wl,-z,max-page-size=${page_size:-16384} $library_options"
    if [ "$profile" = web ] && [ -n "$sysroot" ] && [ -d "$sysroot/lib/rustlib/src/rust/library/std" ]; then
        set -- "$@" -Z build-std=std,panic_abort
        library_flags="$library_flags -Zunstable-options -C panic=immediate-abort"
        export RUSTC_BOOTSTRAP=1
    fi
    (
        export RUSTFLAGS="$library_flags"
        run_locked_cdylib_build "$android_lock" "$stage/unstripped/libexact_$library.so" "" "$library_map" \
            cargo build --manifest-path "$root/Cargo.toml" --profile "$profile" \
            --config "profile.${profile}.strip=false" -p "exact-android-$library" \
            --target "${rust_target:-aarch64-linux-android}" --message-format=json-render-diagnostics "$@"
    )
    unset RUSTC_BOOTSTRAP
    strip_library "$library"
}

delivery_library() {
    [ "$has_delivery" = 1 ] || return 0
    echo "[2c/6] Building libexact_delivery.so for delivery.json..." >&3
    delivery_features="" refusals_source=RefusalsStub.kt
    [ "$has_delivery_refusals" = 0 ] || delivery_features=refusals refusals_source=Refusals.kt
    if [ "$has_collection" = 1 ]; then delivery_features="${delivery_features:+$delivery_features,}collection"; fi
    host_library delivery 'Delivery*' '' "$delivery_features"
}

# The application class owns the release that every window of the process runs.
delivery_manifest() {
    [ "$has_delivery" = 1 ] || return 0
    sed 's/"exact\.android\.ExactApplication"/"exact.android.ExactDeliveryApplication"/' \
        "$stage/AndroidManifest.xml" > "$stage/delivery-manifest.xml"
    mv "$stage/delivery-manifest.xml" "$stage/AndroidManifest.xml"
}
