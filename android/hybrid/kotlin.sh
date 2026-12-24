# Selects the Kotlin compiler and its standard library. build.sh sources this file, and `exact setup`
# runs it, so both accept the same installations.
given_kotlinc="${KOTLINC:-/Applications/Android Studio.app/Contents/plugins/Kotlin/kotlinc/bin/kotlinc}"
kotlinc=$given_kotlinc
if [ ! -x "$kotlinc" ]; then
    kotlinc="$HOME/.local/kotlinc/bin/kotlinc"
    [ -x "$kotlinc" ] || kotlinc=$(command -v kotlinc || true)
    # Android Studio can install its launcher without the executable bit. Bash runs it.
    [ -n "$kotlinc" ] || [ ! -f "$given_kotlinc" ] || kotlinc=$given_kotlinc
fi
kotlin_compiler_jar=""
kotlin_stdlib="${KOTLIN_STDLIB:-}"
if [ ! -f "$kotlin_stdlib" ] && [ -f "$kotlinc" ]; then
    real_kotlinc=$kotlinc
    if [ -L "$kotlinc" ]; then
        real_kotlinc=$(python3 -I -c 'import os, sys; print(os.path.realpath(sys.argv[1]))' "$kotlinc")
    fi
    kdir=$(CDPATH= cd -P -- "${real_kotlinc%/*}/.." && pwd)
    kotlin_stdlib="$kdir/lib/kotlin-stdlib.jar"
    [ -f "$kotlin_stdlib" ] || kotlin_stdlib="$kdir/libexec/lib/kotlin-stdlib.jar"
fi
gradle_cache="$HOME/.gradle/caches/modules-2/files-2.1"
if [ ! -f "$kotlinc" ] || [ ! -f "$kotlin_stdlib" ]; then
    kotlin_cache="$gradle_cache/org.jetbrains.kotlin"
    kotlin_jars() {
        for file in "$kotlin_cache/$1"/*/*/"$1"-*.jar; do
            dir=${file%/*/*}
            [ -f "$file" ] && [ "${file##*/}" = "$1-${dir##*/}.jar" ] && printf '%s\n' "$file"
        done | sort -Vr
    }
    # Another project may have cached a library too new for this compiler to read.
    while IFS= read -r jar && [ -n "$jar" ]; do
        release_dir=${jar%/*/*}
        version=${release_dir##*/}
        for lib in "$kotlin_stdlib" "$kotlin_cache/kotlin-stdlib/$version"/*/"kotlin-stdlib-$version.jar"; do
            [ -f "$lib" ] || continue
            kotlin_compiler_jar="$jar"
            kotlin_stdlib="$lib"
            break 2
        done
    done <<EOF
$(kotlin_jars kotlin-compiler-embeddable)
EOF
fi
kotlin_compiler_cp=""
if [ -n "$kotlin_compiler_jar" ]; then
    kotlin_compiler_cp="$kotlin_compiler_jar:$kotlin_stdlib"
    # Some compilers depend on an older release of kotlin-reflect.
    for reflect in "$kotlin_cache/kotlin-reflect/$version"/*/"kotlin-reflect-$version.jar"; do
        [ -f "$reflect" ] && break
    done
    [ -f "$reflect" ] || reflect=$(kotlin_jars kotlin-reflect | head -1)
    for extra in \
        "$gradle_cache"/org.jetbrains.kotlinx/kotlinx-coroutines-core-jvm/*/*/kotlinx-coroutines-core-jvm-*.jar \
        "$kotlin_cache/kotlin-script-runtime/$version"/*/"kotlin-script-runtime-$version.jar" \
        "$reflect" \
        "$gradle_cache"/org.jetbrains/annotations/*/*/annotations-*.jar; do
        [ -f "$extra" ] || continue
        case "$extra" in *-sources.jar|*-javadoc.jar) continue ;; esac
        kotlin_compiler_cp="$kotlin_compiler_cp:$extra"
    done
fi
require_kotlin() {
    { [ -n "$kotlin_compiler_jar" ] || [ -f "$kotlinc" ]; } && [ -f "$kotlin_stdlib" ] && return
    echo "The Kotlin compiler or kotlin-stdlib.jar is missing; put kotlinc on PATH, or set KOTLINC and KOTLIN_STDLIB" >&2
    exit 2
}
