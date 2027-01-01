# The uniform renderer's library (LLP 1172.023.007), for an app that names it in app.json. The
# engine's library gives it the scene's rows, so both are built with the same options.
echo "[2a/6] Building libexact_uniform.so..." >&3
require_ndk
if [ "$(uname -s)" = Linux ] && [ -z "${EXACT_SPIRV_VAL:-}" ] && command -v bun >/dev/null 2>&1; then
    eval "$(bun "$root/gpu/scripts/vulkan-environment.mjs")"
fi
app_canvas=""
[ -z "$drawn" ] || app_canvas="--cfg exact_app_canvas "
uniform_cfgs=$(printf '%s\n' "$rustflags" | grep -o -e '--cfg [^ ]*' | tr '\n' ' ')
(
    export CARGO_TARGET_DIR="$root/target/android/uniform-target" \
        EXACT_VULKAN_MANIFEST_SHA256="$(cat "$root/uniform/checks/tests/vulkan.sha256")" \
        RUSTFLAGS="--cfg exact_lent_fonts $app_canvas$uniform_cfgs-C link-arg=-Wl,-z,max-page-size=$page_size -C link-arg=-Wl,-z,defs"
    run_locked_cdylib_build "$root/target/android/uniform-target.lock" \
        "$stage/unstripped/libexact_uniform.so" "" "" \
        cargo rustc --locked --offline --manifest-path "$root/uniform/android/Cargo.toml" --release \
        --target "$rust_target" --message-format=json-render-diagnostics \
        --config 'profile.release.panic="abort"' --config 'profile.release.lto="fat"' \
        --config 'profile.release.codegen-units=1' -- \
        -C "link-arg=@$root/target/android/uniform-target.rsp" -C link-arg=-lexact_android
)
strip_library uniform
