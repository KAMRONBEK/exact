# Keeps the compiled host classes and their DEX for the next build, and starts the Kotlin compiler.
# build.sh sources this file once it knows its stage, its sources and its tools.

# Only the DEX depends on the minimum API. A class hit restores both host jars
# together and never restores providers, SDKs, R or DEX.
host_product() {
    EXACT_HOST_CACHE="${storage:-$root/target/android}" python3 -I - "$1" "$2" "$stage" "$nv_stage" "$root" "$kotlinc" \
        "$kotlin_compiler_cp" "$kotlin_stdlib" "$android_jar" "$r8_jar" "$api_level" <<'PYEOF'
from hashlib import sha256
from pathlib import Path
import os, shutil, sys, tempfile

kind, mode, stage, modules, root, runner, compiler_cp, stdlib, android, r8, minimum = sys.argv[1:]
stage, modules, root = Path(stage), Path(modules), Path(root)
if any(os.getenv(k) for k in ("JAVACMD", "JAVA_OPTS", "JAVA_TOOL_OPTIONS", "_JAVA_OPTIONS",
                               "JDK_JAVA_OPTIONS", "JDK_JAVAC_OPTIONS", "KOTLIN_RUNNER", "KOTLIN_COMPILER",
                               "KOTLIN_TOOL", "KOTLIN_HOME", "ZIPOPT")):
    sys.exit(1)
java = Path(shutil.which("java") or "").resolve()
jdk = java.parent.parent
if os.getenv("JAVA_HOME") and (Path(os.environ["JAVA_HOME"]) / "bin/java").resolve() != java:
    sys.exit(1)

recipe = root / "android/hybrid"
inputs = [recipe / "build.sh", recipe / "host-sources.sh", recipe / "host-products.sh", recipe / "plan-features.sh",
          recipe / "provider-flags.sh", recipe / "abis.sh", recipe / "rust-queries.sh", recipe / "sounds.sh",
          recipe / "widgets.sh", recipe / "icons.sh", recipe / "offline.sh", recipe / "compile/compile-only.txt",
          java, jdk / "lib/modules", Path(stdlib), Path(android)]
inputs.extend(sorted((jdk / "lib/server").glob("libjvm.*")))
if compiler_cp:
    inputs.extend(map(Path, compiler_cp.split(os.pathsep)))
else:
    kotlin = Path(runner).resolve()
    home = kotlin.parent.parent
    # Homebrew installs a launcher that starts the compiler in libexec.
    if not (home / "lib/kotlin-compiler.jar").is_file():
        home /= "libexec"
    if not (home / "lib/kotlin-compiler.jar").is_file():
        sys.exit(1)
    inputs.extend([kotlin, home / "bin" / kotlin.name, *sorted((home / "lib").glob("*.jar"))])
if kind == "dex":
    inputs.extend([Path(r8), recipe / "app/proguard-rules.pro", recipe / "app/proguard-ibex.pro",
                   recipe / "app/proguard-data-actor.pro",
                   recipe / "app/proguard-app-code.pro", recipe / "app/proguard-app-code-dev.pro",
                   recipe / "app/proguard-app-code-kotlin.pro", recipe / "app/proguard-app-code-kotlin-dev.pro",
                   recipe / "app/proguard-hrefs.pro",
                   recipe / "app/proguard-delivery.pro", recipe / "app/proguard-widgets.pro"])
    outputs = [stage / "dex/classes.dex"]
else:
    outputs = [stage / "app-classes.jar", modules / "exact-native-api.jar"]
    if (stage / "java-sources.list").exists():
        javac = Path(shutil.which("javac") or "").resolve()
        if javac != jdk / "bin/javac":
            sys.exit(1)
        inputs.append(javac)
for language in ["kt", "java"]:
    sources = stage / (language + "-sources.list")
    if language == "kt" or sources.exists():
        inputs.extend(Path(os.fsdecode(p)) for p in sources.read_bytes().split(b"\0") if p)

key = sha256(kind.encode())
if kind == "dex":
    key.update(minimum.encode())
for path in inputs:
    # The stage and the modules have another directory in each build.
    name = next((path.relative_to(d) for d in (stage, modules) if d in path.parents), path)
    key.update(os.fsencode(name) + b"\0")
    digest = sha256()
    try:
        with path.open("rb") as f:
            for chunk in iter(lambda: f.read(1024 * 1024), b""):
                digest.update(chunk)
    except OSError:
        sys.exit(1)
    key.update(digest.digest())

before = stage / (kind + "-key")
cache = Path(os.environ["EXACT_HOST_CACHE"]) / ("host." + kind)
try:
    if mode == "load":
        before.write_bytes(key.digest())
        if not cache.is_file() or cache.stat().st_size > 32 * 1024 * 1024:
            sys.exit(1)
        record = cache.read_bytes()
        key.update(record[32:])
        if record[:32] != key.digest():
            sys.exit(1)
        body = record[32:]
        for output in outputs:
            length = int.from_bytes(body[:4], "little")
            if not length or length + 4 > len(body):
                sys.exit(1)
            output.write_bytes(body[4:4+length])
            body = body[4+length:]
        if body:
            sys.exit(1)
    else:
        if before.read_bytes() != key.digest():
            sys.exit(1)
        if kind == "dex" and list(outputs[0].parent.glob("*.dex")) != outputs:
            sys.exit(1)
        body = bytearray()
        for output in outputs:
            content = output.read_bytes()
            body.extend(len(content).to_bytes(4, "little"))
            body.extend(content)
        key.update(body)
        with tempfile.TemporaryDirectory(dir=cache.parent) as tmp:
            fresh = Path(tmp) / cache.name
            fresh.write_bytes(key.digest() + body)
            fresh.replace(cache)
except OSError:
    sys.exit(1)
PYEOF
}

# A launcher can carry app-specific aliases even after the last provider is gone.
host_dex() {
    [ ! -f "$nv_stage/src/LauncherIcons.kt" ] || return 1
    [ "${app_code_kotlin:-0}" = 0 ] || return 1
    [ ! -d "$stage/kotlin-aars" ] || return 1
    [ "$profile" = host-dev ] && [ "$has_native_views$has_local_calls$has_frame_tabs$has_share_pictures$has_show_file$has_share_target" = "000000" ] && [ -z "$drawn$kotlin_compiler_jar" ] && [ -f "$r8_jar" ] || return 1
    host_product dex "$1"
}

compile_kotlin() {
    jvm=$1
    shift
    # Both launchers must use only the standard library passed on the classpath.
    set -- -jvm-target 17 -no-stdlib -no-reflect "$@"
    # The launcher's own limit of 512 MB is too small for a host with all features and a module.
    [ -n "$kotlin_compiler_jar${JAVA_OPTS:-}" ] || set -- -J-Xmx1G "$@"
    if [ -n "$kotlin_compiler_jar" ]; then
        "$jvm" -cp "$kotlin_compiler_cp" org.jetbrains.kotlin.cli.jvm.K2JVMCompiler "$@"
    elif [ -f "$kotlinc" ] && [ ! -x "$kotlinc" ]; then
        bash "$kotlinc" "$@"
    else
        "$kotlinc" "$@"
    fi
}

# A provider edit invokes two short-lived JVMs. Avoid optimizing the compilers themselves.
app_java() {
    if [ "$profile" = host-dev ] && [ "$has_native_views$has_local_calls" != "00" ] &&
        java -XX:TieredStopAtLevel=1 -XX:+UseSerialGC -version >/dev/null 2>&1; then
        set -- -XX:TieredStopAtLevel=1 -XX:+UseSerialGC "$@"
    fi
    java "$@"
}

# Constants, inline functions and type aliases need no runtime class. Keep
# feature-dependent omissions here beside the common recipe.
omit_compile_only() (
    cd "$stage/classes/exact/android" || exit 1
    set --
    cr=$(printf '\r')
    while IFS= read -r file || [ -n "$file" ]; do
        file=${file%"$cr"}
        case "$file" in
            /*|*..*|*[!a-zA-Z0-9_./]*) ;;
            *.class) set -- "$@" "./$file"; continue ;;
        esac
        echo "Invalid compile-only class path: $file" >&2
        exit 1
    done < "$root/android/hybrid/compile/compile-only.txt" || exit 1
    [ "$#" -gt 0 ] || exit 1
    if [ "$has_image_sizes" = 0 ]; then
        set -- "$@" images/ImageSizesStubKt.class images/ImageSizesStub.class
    fi
    if [ "$has_frames" = 0 ]; then
        set -- "$@" ExactFrameHostStubKt.class ExactFrameHost.class
    fi
    if [ "$has_field_commands$has_list_reveals" = "00" ]; then
        set -- "$@" SceneCommandsKt.class
    fi
    if [ "$has_placement" = 0 ]; then
        set -- "$@" PlacementStubKt.class PlacementStub.class PlacementNative.class
    fi
    if [ "$has_native_views" = 0 ]; then
        set -- "$@" ExactNativeViewHostStubKt.class
    fi
    rm -f "$@"
)

compile_host() {
    if [ -n "$drawn" ]; then
        xargs -0 javac -source 17 -target 17 -cp "$android_jar" -d "$stage/classes" < "$stage/java-sources.list"
    fi
    host_cp="$android_jar:$kotlin_stdlib:$stage/classes"
    if [ "$has_frame_tabs" = 1 ]; then
        for lib in "$nv_stage"/src/*.jar; do
            host_cp="$host_cp:$lib"
        done
    fi
    compile_kotlin java -classpath "$host_cp" \
        -d "$stage/classes" "$@"

    if [ "$has_native_views$has_local_calls" != "00" ]; then
        mkdir -p "$nv_stage/api/exact/android" "$nv_stage/api/META-INF"
        for cls in \
            ExactActivityResult ExactMicrophone ExactCallFailure ExactPermissionDenied ExactOperationEntry ExactPromptSlot ExactModule ExactModuleEntry ExactModuleContext ExactTicket ExactFrameTick \
            ExactNativeEvents ExactSlotted ExactNativeInstance ExactNativeFactory ExactNativeApiKt ExactPlaybackLevels QuietPush KeptSecret WidgetValuesKt WidgetValuesStubKt; do
            for cf in "$stage/classes/exact/android/${cls}.class" "$stage/classes/exact/android/${cls}"'$'*.class; do
                if [ -f "$cf" ]; then
                    cp "$cf" "$nv_stage/api/exact/android/"
                fi
            done
        done
        for km in "$stage"/classes/META-INF/*.kotlin_module; do
            if [ -f "$km" ]; then
                cp "$km" "$nv_stage/api/META-INF/"
            fi
        done
        (cd "$nv_stage/api" && zip -q -r "$nv_stage/exact-native-api.jar" .)
        if [ -f "$nv_stage/src/ExactProtocol.kt" ]; then
            rm "$stage/classes/exact/android/ExactProtocolKt.class"
        fi
    fi
    omit_compile_only
    (cd "$stage/classes" && zip -q -r "$stage/app-classes.jar" .)
}
