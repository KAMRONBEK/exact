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
                               "KOTLIN_TOOL", "KOTLIN_HOME", "KOTLINC", "ZIPOPT")):
    sys.exit(1)
java = Path(shutil.which("java") or "").resolve()
jdk = java.parent.parent
if os.getenv("JAVA_HOME") and (Path(os.environ["JAVA_HOME"]) / "bin/java").resolve() != java:
    sys.exit(1)

recipe = root / "android/hybrid"
inputs = [recipe / "build.sh", recipe / "host-products.sh", recipe / "plan-features.sh", java,
          jdk / "lib/modules", Path(stdlib), Path(android)]
inputs.extend(sorted((jdk / "lib/server").glob("libjvm.*")))
if compiler_cp:
    inputs.extend(map(Path, compiler_cp.split(os.pathsep)))
else:
    kotlin = Path(runner).resolve()
    libs = kotlin.parent.parent / "lib"
    if not (libs / "kotlin-compiler.jar").is_file():
        sys.exit(1)
    inputs.extend([kotlin, *sorted(libs.glob("*.jar"))])
if kind == "dex":
    inputs.extend([Path(r8), recipe / "app/proguard-rules.pro", recipe / "app/proguard-ibex.pro",
                   recipe / "app/proguard-hrefs.pro", recipe / "app/proguard-delivery.pro"])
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
    key.update(os.fsencode(path) + b"\0")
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

# A whole DEX can only stand in for an app with no native providers.
host_dex() {
    [ "$profile" = host-dev ] && [ "$has_native_views$has_local_calls" = "00" ] && [ -z "$world_game$kotlin_compiler_jar" ] && [ -f "$r8_jar" ] || return 1
    host_product dex "$1"
}

compile_kotlin() {
    jvm=$1
    shift
    # Both launchers must use only the standard library passed on the classpath.
    set -- -jvm-target 17 -no-stdlib -no-reflect "$@"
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
