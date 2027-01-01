# Packages, aligns, signs and verifies the APK, and moves it to $out_apk. `build.sh` sources this file
# once the stage holds the native libraries and the DEX.
echo "[4/6] Packaging APK..." >&3
manifest="$root/android/hybrid/app/src/main/AndroidManifest.xml"
if [ -f "$nv_stage/src/AndroidManifest.xml" ]; then
    manifest="$nv_stage/src/AndroidManifest.xml"
fi
if [ -f "$stage/kotlin-aars/AndroidManifest.xml" ]; then
    manifest="$stage/kotlin-aars/AndroidManifest.xml"
fi

python3 - "$manifest" "$stage/AndroidManifest.xml" "$pkg" "$app_name" "$drawn" "$allow_cleartext" "$api_level" "${EXACT_ANDROID_ICON:-}" "$has_background_playback" "$vulkan_optional" "${app_code_secrets:-0}" "${app_code_background:-0}" "${app_code_transfers:-0}" <<'PYEOF'
from pathlib import Path
import sys
from xml.sax.saxutils import quoteattr
source, output, package, label, drawn, cleartext, minimum, icon, playback, optional, lib_secrets, lib_bg, lib_transfers = sys.argv[1:]
xml = Path(source).read_text().replace('"EXACT_PACKAGE"', quoteattr(package))
xml = xml.replace('android:minSdkVersion="29"', f'android:minSdkVersion="{minimum}"')
if drawn:
    required = 'false' if optional else 'true'
    xml = xml.replace('<application', f'<uses-feature android:name="android.hardware.vulkan.version" android:version="0x401000" android:required="{required}" />\n    <application', 1)
if playback == '1':
    permissions = ''.join(f'<uses-permission android:name="android.permission.{name}" />\n    '
                          for name in ['FOREGROUND_SERVICE', 'FOREGROUND_SERVICE_MEDIA_PLAYBACK'])
    xml = xml.replace('<application', permissions + '<application', 1)
    xml = xml.replace('</application>', '<service android:name="exact.android.PlaybackService" android:foregroundServiceType="mediaPlayback" android:exported="false" android:stopWithTask="true" /></application>')
if lib_secrets == '1' and 'android.permission.USE_BIOMETRIC' not in xml:
    xml = xml.replace('<application', '<uses-permission android:name="android.permission.USE_BIOMETRIC" />\n    <application', 1)
if lib_bg == '1':
    if 'android.permission.RECEIVE_BOOT_COMPLETED' not in xml:
        xml = xml.replace('<application', '<uses-permission android:name="android.permission.RECEIVE_BOOT_COMPLETED" />\n    <application', 1)
    if 'exact.android.LibraryBackgroundService' not in xml:
        xml = xml.replace('</application>', '    <service android:name="exact.android.LibraryBackgroundService" android:permission="android.permission.BIND_JOB_SERVICE" android:exported="false" />\n    </application>')
if lib_transfers == '1':
    if 'android.permission.RUN_USER_INITIATED_JOBS' not in xml:
        xml = xml.replace('<application', '<uses-permission android:name="android.permission.RUN_USER_INITIATED_JOBS" />\n    <application', 1)
    if 'exact.android.LibraryTransferService' not in xml:
        xml = xml.replace('</application>', '    <service android:name="exact.android.LibraryTransferService" android:permission="android.permission.BIND_JOB_SERVICE" android:exported="false" />\n    </application>')
if cleartext == '1' and 'android:usesCleartextTraffic=' not in xml:
    xml = xml.replace('<application', '<application android:usesCleartextTraffic="true"', 1)
# `with_television` in the verifier makes the same edit for a relinked host.
if icon and Path(icon, 'drawable-xhdpi').exists():
    features = ''.join(f'<uses-feature android:name="android.{name}" android:required="false" />\n    '
                       for name in ['hardware.touchscreen', 'software.leanback'])
    launcher = '<category android:name="android.intent.category.LAUNCHER" />'
    banner_attr = '' if 'android:banner=' in xml else ' android:banner="@drawable/exact_tv_banner"'
    xml = xml.replace('<application', features + f'<application{banner_attr}', 1)
    # Each alternate icon has a launcher entry.
    xml = xml.replace(launcher, launcher + launcher.replace('LAUNCHER', 'LEANBACK_LAUNCHER'))
if icon and Path(icon, 'mipmap-anydpi-v26').exists() and 'android:icon=' not in xml:
    xml = xml.replace('<application', '<application android:icon="@mipmap/exact_app_icon"', 1)
Path(output).write_text(xml.replace('"EXACT_APP_NAME"', quoteattr(label)))
PYEOF
delivery_manifest
widget_resources

has_pictures=$has_images
if [ "$has_background_playback$has_media_artwork" = "11" ]; then
    has_pictures=1
fi
# The markers of a map can show pictures, and `writeImage` copies them.
if [ -f "$nv_stage/src/MapLayers.kt" ] || [ -f "$nv_stage/src/WriteImage.kt" ]; then has_pictures=1; fi
if [ "$widget_pictures" = 1 ]; then has_pictures=1; fi
if [ "$has_pictures$has_video$has_audio$has_fonts$has_sounds" != "00000" ] && [ -d "$app_dir/assets" ] && [ ! -L "$app_dir/assets" ]; then
    python3 - "$app_dir/assets" "$stage/assets/app_assets" "$has_pictures" "$has_video" "$has_fonts" "$has_audio" "$has_sounds" <<'PYEOF'
import os, shutil, sys
src_root, dst_root, has_images, has_video, has_fonts, has_audio, has_sounds = sys.argv[1], sys.argv[2], *(arg == "1" for arg in sys.argv[3:8])
AUDIO_EXT = {".mp3", ".m4a", ".aac", ".wav", ".flac", ".ogg"} if has_audio else {".wav"} if has_sounds else set()
ALLOWED_EXT = set()
if has_images:
    ALLOWED_EXT.update({".png", ".jpg", ".jpeg", ".webp", ".gif", ".bmp", ".heic", ".heif"})
if has_video:
    ALLOWED_EXT.update({".mp4", ".m4v"})
ALLOWED_EXT.update(AUDIO_EXT)
if has_fonts:
    ALLOWED_EXT.update({".ttf", ".otf"})
for dirpath, dirnames, filenames in os.walk(src_root, followlinks=False):
    dirnames[:] = sorted(d for d in dirnames if not d.startswith(".") and not os.path.islink(os.path.join(dirpath, d)))
    for fn in sorted(filenames):
        if fn.startswith("."):
            continue
        full = os.path.join(dirpath, fn)
        if os.path.islink(full) or not os.path.isfile(full):
            continue
        if os.path.splitext(fn)[1].lower() not in ALLOWED_EXT:
            continue
        if has_video and os.path.splitext(fn)[1].lower() in {".mp4", ".m4v"} and os.path.splitext(fn)[1] not in {".mp4", ".m4v", ".MP4", ".M4V"}:
            raise SystemExit(f"bundled video `{fn}` must use lowercase `.mp4`/`.m4v` extension")
        if has_fonts and os.path.splitext(fn)[1].lower() in {".ttf", ".otf"} and os.path.splitext(fn)[1] not in {".ttf", ".otf", ".TTF", ".OTF"}:
            raise SystemExit(f"bundled font `{fn}` must use `.ttf`/`.otf` extension (no mixed case)")
        ext = os.path.splitext(fn)[1]
        if ext.lower() in AUDIO_EXT and ext not in AUDIO_EXT:
            raise SystemExit(f"bundled audio `{fn}` must use a lowercase `{ext.lower()}` extension")
        rel = os.path.relpath(full, src_root)
        dest = os.path.join(dst_root, rel)
        os.makedirs(os.path.dirname(dest), exist_ok=True)
        shutil.copyfile(full, dest)
PYEOF
fi
if [ "${app_code_files:-0}" = 1 ] && [ -d "$app_dir/assets" ] && [ ! -L "$app_dir/assets" ]; then
    python3 - "$app_dir/assets" "$stage/assets/app_assets" <<'PYEOF'
import os, shutil, sys
src_root, dst_root = sys.argv[1], sys.argv[2]
for dirpath, dirnames, filenames in os.walk(src_root, followlinks=False):
    dirnames[:] = sorted(d for d in dirnames if not d.startswith(".") and not os.path.islink(os.path.join(dirpath, d)))
    for fn in sorted(filenames):
        if fn.startswith("."):
            continue
        full = os.path.join(dirpath, fn)
        if os.path.islink(full) or not os.path.isfile(full):
            continue
        rel = os.path.relpath(full, src_root)
        dest = os.path.join(dst_root, rel)
        os.makedirs(os.path.dirname(dest), exist_ok=True)
        shutil.copyfile(full, dest)
PYEOF
fi
# The files that `assets` in app.json lists for Android, of any type, without those of other hosts.
host_tool exact-android-tool stage-assets "$app_dir" "$stage/assets"
rm -f "$stage/assets/app.plan.map.json"
delivery_assets
if [ -d "$nv_stage/src/META-INF/services" ]; then
    cp -R "$nv_stage/src/META-INF" "$stage/"
fi
if [ -d "$stage/kotlin-aars/META-INF/services" ]; then
    mkdir -p "$stage/META-INF/services"
    cp "$stage/kotlin-aars/META-INF/services/"* "$stage/META-INF/services/"
fi
if [ -d "$nv_stage/src/jni" ]; then
    cp "$nv_stage/src/jni/"*.so "$stage/lib/arm64-v8a/"
fi

# A Play worker needs the original module inputs. Stop before APK linking and signing.
if [ -n "$play_input" ]; then
    . "$root/android/hybrid/play-input.sh"
    exit 0
fi

# Reuse the IDs compiled into the selected libraries' R classes.
set --
if [ -f "$stage/kotlin-aars/resources.zip" ]; then
    if [ -f "$nv_stage/src/resources.zip" ]; then
        set -- --auto-add-overlay --stable-ids "$stage/kotlin-aars/resource-ids.txt" "$nv_stage/src/resources.zip" "$stage/kotlin-aars/resources.zip"
    else
        set -- --auto-add-overlay --stable-ids "$stage/kotlin-aars/resource-ids.txt" "$stage/kotlin-aars/resources.zip"
    fi
elif [ -f "$nv_stage/src/resources.zip" ]; then
    set -- --stable-ids "$nv_stage/src/resource-ids.txt" "$nv_stage/src/resources.zip"
elif [ -n "${EXACT_ANDROID_ICON:-}" ]; then
    "$build_tools/aapt2" compile --dir "$icon_res" -o "$stage/icon.zip"
    set -- "$stage/icon.zip"
fi
if [ -f "$nv_stage/src/sounds.zip" ]; then set -- "$@" "$nv_stage/src/sounds.zip"; fi
if [ -f "$stage/widgets.zip" ]; then set -- "$@" "$stage/widgets.zip"; fi
if [ -n "$version_code" ]; then
    set -- "$@" --version-code "$version_code"
fi
if [ -n "$version_name" ]; then
    set -- "$@" --version-name "$version_name"
fi
# Only the shell of a debuggable app can put an edited library into the app's own folder.
if [ "$app_code_dev" = 1 ]; then set -- "$@" --debug-mode; fi
"$build_tools/aapt2" link \
    -I "$android_jar" \
    --manifest "$stage/AndroidManifest.xml" \
    -A "$stage/assets" \
    -0 .plan \
    -0 .ibc \
    -0 .bin \
    -0 .shaders \
    -0 .assets \
    -0 .name \
    -0 .exls \
    -0 .json \
    -0 .mp4 \
    -0 .m4v \
    -0 .MP4 \
    -0 .M4V \
    -0 .mp3 \
    -0 .m4a \
    -0 .aac \
    -0 .wav \
    -0 .flac \
    -0 .ogg \
    -0 .ttf \
    -0 .otf \
    -0 .TTF \
    -0 .OTF \
    -0 .tflite \
    -o "$stage/unsigned.apk" "$@"

(
    cd "$stage"
    cp dex/classes*.dex .
    zip -q -0 -u unsigned.apk classes*.dex
    if [ -d META-INF/services ]; then
        zip -q -0 -u unsigned.apk META-INF/services/*
    fi
    zip -q -0 -u unsigned.apk lib/*/*.so
)

host_tool exact-android-tool check-hybrid-entries "$stage/unsigned.apk"
"$build_tools/zipalign" -f -P 16 4 "$stage/unsigned.apk" "$stage/aligned.apk"

# Link a complete, private copy into place. Concurrent builds keep the first key.
share_key() {
    python3 -I - "$1" "$2" <<'PYEOF'
import os, sys, tempfile
from pathlib import Path
source, target = map(Path, sys.argv[1:])
try:
    target.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=target.parent) as copy:
        copy.write(source.read_bytes())
        copy.flush()
        try:
            os.link(copy.name, target)
        except FileExistsError:
            if not target.is_file():
                raise
except OSError as error:
    sys.exit(f"Cannot copy the Android test key from {source} to {target}. Check both paths. {error}")
PYEOF
}

key_alias=exact
store_pass=pass:android
key_pass=pass:android
if [ "$own_key" = 1 ]; then
    keystore=$EXACT_STORE_KEYSTORE
    key_alias=$EXACT_STORE_ALIAS
    store_pass=env:EXACT_STORE_PASSWORD
    key_pass=env:EXACT_KEY_PASSWORD
else
    # Keep the signer of installed apps, even if another checkout seeded the cache.
    shared="${XDG_CACHE_HOME:-$HOME/.cache}/exact/android/debug.keystore"
    checkout="$storage/debug.keystore"
    keystore=$checkout
    if [ ! -f "$checkout" ]; then
        keystore=$shared
        if [ ! -f "$shared" ]; then
            keytool -genkeypair -keystore "$stage/debug.keystore" -storepass android -keypass android \
                -alias exact -keyalg RSA -keysize 2048 -validity 10000 \
                -dname "CN=Exact,O=Exact,C=US" >"$stage/keytool.log" 2>&1 || {
                cat "$stage/keytool.log" >&2
                exit 1
            }
            share_key "$stage/debug.keystore" "$shared"
        fi
    fi
fi

echo "[5/6] Signing staged APK (v2/v3 only)..." >&3
"$build_tools/apksigner" sign \
    --v1-signing-enabled false \
    --ks "$keystore" \
    --ks-pass "$store_pass" \
    --ks-key-alias "$key_alias" \
    --key-pass "$key_pass" \
    --out "$stage/signed.apk" \
    "$stage/aligned.apk"

# Copy an existing key only after apksigner has opened it and signed the app.
if [ "$own_key" = 0 ]; then
    [ -f "$shared" ] || share_key "$keystore" "$shared"
    [ -f "$checkout" ] || share_key "$keystore" "$checkout"
fi

echo "[6/6] Verifying staged APK (exact-android-tool verify-hybrid)..." >&3
set -- \
    verify-hybrid "$stage/signed.apk" \
    --app-dir "$app_dir" \
    --unstripped-android "$stage/unstripped/libexact_android.so"
set -- "$@" --abis "$abis"
if [ -n "$pkg_override" ]; then
    set -- "$@" --package "$pkg_override"
fi
if [ -n "$drawn" ]; then
    set -- "$@" --unstripped-surface "$stage/unstripped/libexact_surface.so"
fi
if [ "$has_native_views" = "1" ]; then
    set -- "$@" --expect-native-views
else
    set -- "$@" --no-native-views
fi
if [ "$allow_cleartext" = "1" ]; then
    set -- "$@" --allow-cleartext
fi
if [ "$has_colour_roles" = "1" ]; then set -- "$@" --expect-dynamic-colours; fi
if [ "$has_delivery" = 1 ]; then set -- "$@" --expect-delivery; fi
if [ "$profile" = host-dev ]; then set -- "$@" --host-dev; fi
if [ "$app_code_dev" = 1 ]; then set -- "$@" --expect-app-code-dev; fi
if [ "$dev_host" = 1 ]; then set -- "$@" --all-features; fi
check_offline_apk
host_tool exact-android-tool "$@"

if [ -n "$export_kit" ]; then
    mkdir "$export_kit"
    cp "$root"/target/host-dev/contract "$root"/target/host-dev/exact-core-link \
        "$root"/target/host-dev/exact-android-tool "$export_kit/"
    cp "$link_dir/host-dev/exact-core-link" "$export_kit/android-link"
    cp "$stage/unstripped/libexact_android.so" "$export_kit/"
    [ "$has_sounds" = 0 ] || cp "$stage/unstripped/libexact_sound.so" "$export_kit/"
    printf '%s\n' "$link_cfg" > "$export_kit/selection"
    android_recipe "$export_kit/libexact_android.so" > "$export_kit/recipe"
    git -C "$root" rev-parse HEAD > "$export_kit/commit"
fi
mv "$stage/signed.apk" "$out_apk"
record_published_icons
if [ -f "$stage/classes-key" ] && ! host_product classes save; then
    echo "Published $out_apk without updating the Android host classes." >&2
fi
if [ -f "$stage/dex-key" ] && ! host_dex save; then
    echo "Published $out_apk without updating the host DEX cache." >&2
fi
ls -lh "$out_apk" "$stage/lib/"*/*.so "$stage/dex/classes.dex"
