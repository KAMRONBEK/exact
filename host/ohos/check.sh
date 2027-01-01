#!/bin/sh
# Link the library and the program in hello/ for OpenHarmony (LLP 1284).
#   check.sh            exits with 77 and a reason if the SDK or the Rust target is absent
#   check.sh --fetch    first downloads the SDK (2.5 GB, and 2.7 GB unpacked)
# EXACT_OHOS_SDK names a folder that has, or gets, the SDK's `native` folder.
set -eu
cd "$(dirname "$0")/../.."

release=6.1-Release
version=6.1.0.31
digest=b833b75a64ee46bbd7880921abbb49b733ec5c8171b6684c9b524d57f624cee0
url=https://repo.huaweicloud.com/openharmony/os/$release/ohos-sdk-windows_linux-public.tar.gz
sdk=${EXACT_OHOS_SDK:-${XDG_CACHE_HOME:-$HOME/.cache}/exact/ohos-sdk-$version}
target=aarch64-unknown-linux-ohos
bin=$sdk/native/llvm/bin

absent() {
  echo "$1"
  exit 77
}

[ "$(uname -sm)" = "Linux x86_64" ] || absent "The pinned OpenHarmony SDK is for x86_64 Linux."

if [ "${1:-}" = --fetch ] && [ ! -d "$sdk/native" ]; then
  mkdir -p "$sdk"
  part=$(mktemp -d "$sdk/fetch.XXXXXX")
  trap 'rm -rf "$part"' EXIT
  curl --fail --location --output "$part/sdk.tar.gz" "$url"
  echo "$digest  $part/sdk.tar.gz" | sha256sum --check
  tar -xzf "$part/sdk.tar.gz" -C "$part" --wildcards "*native-linux-x64-$version-Release.zip"
  find "$part" -name "native-*.zip" -exec unzip -q {} -d "$part" \;
  mv "$part/native" "$sdk/native"
fi

[ -d "$sdk/native" ] || absent "No OpenHarmony SDK is in $sdk. Run host/ohos/check.sh --fetch."
grep -q "\"version\": \"$version\"" "$sdk/native/oh-uni-package.json" ||
  absent "The OpenHarmony SDK in $sdk is not $version."
[ -d "$(rustc --print sysroot)/lib/rustlib/$target" ] ||
  absent "Rust has no $target. Run rustup target add $target."

export CC_aarch64_unknown_linux_ohos="$bin/$target-clang"
export AR_aarch64_unknown_linux_ohos="$bin/llvm-ar"
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_OHOS_LINKER="$bin/$target-clang"
cargo rustc --locked --target $target -p exact-ohos --lib --crate-type cdylib
out=${CARGO_TARGET_DIR:-target}/$target/debug

# Only the system's C library is on every device.
needs=$("$bin/llvm-readelf" --needed-libs "$out/libexact_ohos.so" | grep "\.so")
[ "$(echo $needs)" = libc.so ] || {
  echo "libexact_ohos.so needs more than libc.so:" $needs
  exit 1
}
"$bin/$target-clang" -Wall -Wextra -Werror -Ihost/ohos/include host/ohos/hello/hello.c \
  -L"$out" -lexact_ohos -Wl,-rpath,'$ORIGIN' -o "$out/exact-ohos-hello"
echo "Linked $out/libexact_ohos.so and exact-ohos-hello. This does not run them."
