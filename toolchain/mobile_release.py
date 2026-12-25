"""Offline store publisher embedded in exact build (LLP 1265.000). Python 3.9+."""
import base64
from contextlib import contextmanager
import datetime
import hashlib
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import stat
import struct
import subprocess
import sys
import tempfile
from xml.etree import ElementTree as XML
from zipfile import BadZipFile, ZipFile, ZIP_DEFLATED

BUNDLETOOL = "a099cfa1543f55593bc2ed16a70a7c67fe54b1747bb7301f37fdfd6d91028e29"
LIB = "lib/arm64-v8a/libexact_android.so"
UPDATES = "lib/arm64-v8a/libexact_delivery.so"
SURFACE = "lib/arm64-v8a/libexact_surface.so"
SERVICES = "root/META-INF/services/"
ANDROID = "{http://schemas.android.com/apk/res/android}"
DOMAINS = "com.apple.developer.associated-domains"
APPLE_SIGN_IN = "com.apple.developer.applesignin"
HEALTH = "com.apple.developer.healthkit"
KEYCHAIN = "keychain-access-groups"
APP_PREFIX = "$(AppIdentifierPrefix)"
IOS_IDENTIFIER = r"[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)+"
EXPRESSION_RECORD = "linked-expressions.json"


def check(condition, message):
    if not condition:
        raise ValueError(message)


def require(name):
    value = os.environ.get(name)
    check(value, f"Set {name} in the publisher environment.")
    return value


def run(*args, binary=False, env=None):
    result = subprocess.run(args, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                            stdin=subprocess.DEVNULL, env=env)
    # Tool output may contain provisioning information. Keep it out of receipts.
    check(result.returncode == 0, f"{Path(args[0]).name} {args[1]} failed ({result.returncode})")
    return result.stdout if binary else result.stdout.decode()


def digest(data):
    return hashlib.sha256(data).hexdigest()


def sha(path):
    with path.open("rb") as f:
        h = hashlib.sha256()
        for block in iter(lambda: f.read(1024 * 1024), b""):
            h.update(block)
        return h.hexdigest()


def encode(value):
    return (json.dumps(value, sort_keys=True, separators=(",", ":")) + "\n").encode()


def inventory(root, source=False):
    check(root.is_dir() and not root.is_symlink(), "expected a directory without links")
    result = {}
    feedback = root / ".exact3/feedback"

    def walk(folder):
        for path in sorted(folder.iterdir()):
            if source and path.name in (".git", ".exact", ".DS_Store"):
                continue
            check(not path.is_symlink(), f"links are not allowed in inputs ({path.name})")
            if path.is_dir():
                if source and path == feedback:
                    continue
                walk(path)
            else:
                check(path.is_file(), "expected regular files")
                result[path.relative_to(root).as_posix()] = {"sha256": sha(path),
                                                            "bytes": path.stat().st_size}
    walk(root)
    return result


def source_id(app):
    files = inventory(app, source=True)
    check("app.contract" in files and "app.json" in files, "missing app.contract or app.json")
    return digest(encode(files))


def identity(app, platform):
    return manifest_identity(json.loads((app / "app.json").read_bytes()), platform)


def manifest_identity(config, platform):
    info = config.get("app", config)
    identifier, label = info["id"], info["name"]
    check(re.fullmatch(r"[A-Za-z][\w-]*(\.[A-Za-z][\w-]*)+", identifier, re.ASCII)
          and label.strip(), "invalid app identity")
    check(config.get("id", identifier) == identifier, "app identifiers disagree")
    if platform == "android":
        identifier = identifier.replace("-", "_")
    host = config.get("host", {})
    check(isinstance(host, dict), "expected host settings in app.json")
    for target, key, pattern in (
        ("ios", "bundleId", IOS_IDENTIFIER),
        ("android", "applicationId", r"[A-Za-z]\w*(?:\.[A-Za-z]\w*)+"),
    ):
        settings = host.get(target, {})
        check(isinstance(settings, dict), f"expected host.{target} settings in app.json")
        check("id" not in settings, f"use host.{target}.{key} instead of host.{target}.id")
        if key in settings:
            value = settings[key]
            check(isinstance(value, str) and re.fullmatch(pattern, value, re.ASCII),
                  f"invalid host.{target}.{key}")
            if platform == target:
                identifier = value
    return identifier, label


def android_world(app):
    # Derive the expected payload from the app, independently of the worker archive.
    worlds = json.loads((app / "app.json").read_bytes()).get("worlds")
    if worlds is None or worlds == {}:
        return None
    check(isinstance(worlds, dict) and set(worlds) == {"world"} and isinstance(worlds["world"], str),
          "declare a single Android world in worlds.world")
    package = worlds["world"].strip()
    stem = package.removeprefix("exact-game-")
    check(re.fullmatch(r"[a-zA-Z_][a-zA-Z0-9_-]*", package) and stem, "invalid Android world package")
    return stem


def version_check(version, build):
    check(re.fullmatch(r"[0-9]+(\.[0-9]+){0,2}", version) and
          re.fullmatch(r"[1-9][0-9]{0,9}", build) and int(build) <= 2100000000,
          "use a numeric version and a positive build number up to 2100000000")


def seal(root, meta):
    data = encode(dict(meta, schema=1, files=inventory(root)))
    with (root / "input.json").open("xb") as f:
        f.write(data)
    return digest(data)


def reject_extra_files(extra):
    if extra:
        raise ValueError(f"Unexpected worker file {min(extra)!r}. Prepare a fresh input without it.")


def verify(root, approval):
    files = inventory(root)
    check(files.pop("input.json", {}).get("sha256") == approval, "worker approval mismatch")
    data = (root / "input.json").read_bytes()
    check(digest(data) == approval, "worker manifest changed")
    record = json.loads(data)
    check(type(record["schema"]) is int and record["schema"] == 1
          and isinstance(record["files"], dict), "invalid worker manifest")
    if record["files"] != files:
        reject_extra_files(files.keys() - record["files"].keys())
        raise ValueError("worker contents changed")
    return record


def members(path):
    names = set()
    with ZipFile(path) as z:
        for entry in z.infolist():
            name = entry.filename
            mode = stat.S_IFMT(entry.external_attr >> 16)
            check(name not in names and "\\" not in name and ":" not in name
                  and all(p not in ("", ".", "..") for p in name.removesuffix("/").split("/"))
                  and mode in (0, stat.S_IFREG, stat.S_IFDIR), "unsafe or duplicate archive member")
            names.add(name)
        check(z.testzip() is None, "broken archive")
    return names


def fresh_output(out):
    if out.exists() or out.is_symlink():
        raise FileExistsError(f"choose a new output directory ({out})")


@contextmanager
def publish(out):
    fresh_output(out)
    out.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=out.parent) as tmp:
        stage = Path(tmp) / "ready"
        stage.mkdir(mode=0o700)
        yield stage
        if os.name == "nt":
            # A Windows rename refuses an existing name, even an empty directory.
            stage.rename(out)
            return
        # Reserve the name exclusively before replacing the empty directory.
        out.mkdir(mode=0o700)
        try:
            stage.replace(out)
        except OSError:
            out.rmdir()
            raise


def elf_sections(data):
    check(data[:6] == b"\x7fELF\x02\x01" and struct.unpack_from("<HH", data, 16) == (3, 183),
          "expected an arm64 ELF shared library")
    ph, sh = struct.unpack_from("<QQ", data, 32)
    phsize, phnum, shsize, shnum, names = struct.unpack_from("<5H", data, 54)
    alignments = [struct.unpack_from("<Q", data, pos + 48)[0]
                  for pos in range(ph, ph + phnum * phsize, phsize)
                  if struct.unpack_from("<I", data, pos)[0] == 1]
    check(alignments and min(alignments) >= 16384, "ELF load alignment below 16 KiB")
    sections = [struct.unpack_from("<II16xQQ", data, sh + i * shsize) for i in range(shnum)]
    _, _, offset, length = sections[names]
    table = data[offset:offset + length]
    content = {table[name:].split(b"\0", 1)[0]: data[pos:pos + size]
               for name, kind, pos, size in sections if kind != 8}
    note = content.get(b".note.gnu.build-id", b"")
    check(note[:16] == struct.pack("<III4s", 4, 20, 3, b"GNU\0") and len(note) == 36,
          "missing native code or ELF build ID")
    return note[16:].hex(), content


def elf(data, symbols):
    identity, content = elf_sections(data)
    check(content.get(b".text"), "missing native code or ELF build ID")
    if symbols:
        check(content.get(b".symtab") and content.get(b".debug_line"), "native symbols missing")
    return identity, digest(content[b".text"])


def check_debug_metadata(source, metadata):
    # --only-keep-debug turns code into NOBITS and may renumber the symbol
    # table. Keep checking the full ELF's code digest separately, and compare
    # its build ID and actual DWARF payload with the debug-only image.
    source_id, original = elf_sections(source)
    debug_id, extracted = elf_sections(metadata)

    def dwarf(sections):
        return {name: data for name, data in sections.items()
                if name.startswith((b".debug_", b".zdebug_"))}

    def functions(sections):
        strings = sections[b".strtab"]
        result = []
        for name, info, other, _index, value, size in struct.iter_unpack("<IBBHQQ", sections[b".symtab"]):
            if (info & 15) not in (2, 10):
                continue
            end = strings.find(b"\0", name)
            check(end >= name, "native debug metadata has an invalid function name")
            result.append((strings[name:end], info, other, value, size))
        return sorted(result)

    check(source_id == debug_id and extracted.get(b".symtab")
          and extracted.get(b".debug_line") and not extracted.get(b".text")
          and dwarf(original) == dwarf(extracted)
          and functions(original) == functions(extracted), "native debug metadata mismatch")


def android_libraries(world, updates):
    optional = [("surface", SURFACE, world), ("updates", UPDATES, updates)]
    return {"native": LIB} | {key: lib for key, lib, used in optional if used}


def symbol_path(lib):
    return "symbols/" + lib.removeprefix("lib/")


def debug_path(lib):
    return "debug/" + lib.removeprefix("lib/") + ".dbg"


def android_debug_files(root, libraries, files):
    paths = {debug_path(lib) for lib in libraries.values()}
    present = paths & files
    if not present:
        # Previously approved worker inputs contain only the full ELF sidecars.
        return {}
    check(present == paths, "missing native debug metadata")
    result = {}
    for lib in libraries.values():
        debug = debug_path(lib)
        check_debug_metadata((root / symbol_path(lib)).read_bytes(), (root / debug).read_bytes())
        result["com.android.tools.build.debugsymbols/" + lib.removeprefix("lib/") + ".dbg"] = debug
    return result


def archive_libraries(base, names):
    """The digest of each approved native library that comes from an Android archive."""
    if "assets/ExactKeep.json" not in names:
        return {}
    with ZipFile(base) as z:
        receipt = json.loads(z.read("assets/ExactKeep.json"))
    return {"lib/arm64-v8a/" + name: sha for name, sha in dict(*receipt[3:]).items()}


def android_input(root, world):
    base = root / "base.zip"
    names = members(base)
    libraries = android_libraries(world, "assets/delivery.json" in names)
    required = {"manifest/AndroidManifest.xml", "resources.pb", "assets/app.plan", "dex/classes.dex",
                *libraries.values()}
    if world:
        required.update({"assets/world.name", f"assets/{world}.shaders"})
        if world == "plant-life":
            required.add(f"assets/{world}.assets")
    # The compiler omits the launch manifest for plans without launch requests.
    if "assets/launch.exls" in names:
        required.add("assets/launch.exls")
    if "updates" in libraries:
        required.update({"assets/delivery.json", "assets/delivery-assets.json"})
    if "assets/ExactKeep.json" in names or any(n.startswith(SERVICES) for n in names):
        required.add("assets/ExactModules.json")
    missing = required - names
    check(not missing, f"base module lacks {', '.join(sorted(missing))}")
    archives = archive_libraries(base, names)
    for name in names - required - archives.keys():
        if name.startswith("assets/"):
            check(name != "assets/world.name" and not name.endswith((".shaders", ".assets")),
                  f"unexpected world file {name}")
        else:
            check(name.startswith("res/") or re.fullmatch(r"dex/classes[0-9]+\.dex", name)
                  or re.fullmatch(SERVICES + r"[a-zA-Z_$][\w$]*(?:\.[a-zA-Z_$][\w$]*)*", name),
                  f"unexpected base module entry {name}")
    check("assets/exact-origin.txt" not in names, "origin override in bundle")
    with ZipFile(base) as z:
        check(all(z.getinfo(n).file_size for n in required), "empty base module entry")
        for name, sha in archives.items():
            check(name in names and digest(z.read(name)) == sha, f"{name} is not the approved native library")
        if world:
            check(z.read("assets/world.name") == world.encode(), "wrong Android world name")
        result = {"plan": digest(z.read("assets/app.plan"))}
        for key, lib in libraries.items():
            identity = elf(z.read(lib), False)
            check(elf((root / symbol_path(lib)).read_bytes(), True) == identity,
                  f"native symbol mismatch for {lib}")
            result[key] = identity[0]
        return result


def takes_updates(app):
    """An app has one delivery.json, which can be for its iOS build."""
    path = app / "delivery.json"
    return path.is_file() and json.loads(path.read_bytes()).get("target") == "android-arm64"


def check_updates(base, own):
    """The bundle holds the app's own delivery.json, and names the files of the plan it carries."""
    with ZipFile(base) as z:
        packaged = json.loads(z.read("assets/delivery.json"))
        embedded = json.loads(z.read("assets/delivery-assets.json"))
        names = [n for n in ("app.plan", "app.ibc", "vectors.bin") if "assets/" + n in z.namelist()]
        files = {n: z.read("assets/" + n) for n in names}
    digests = {n: {"sha256": list(hashlib.sha256(d).digest()), "bytes": len(d)} for n, d in files.items()}
    check(embedded == digests, "delivery-assets.json does not name the bundle's plan files")
    # The build writes these two. It also writes the defaults of the fields that the app leaves out.
    linked, built = "linked_capabilities", "embedded_bundle_id"
    plan = {"host.android.v1.plan:" + ("" if n == "app.plan" else n + "#") + digest(d) for n, d in files.items()}
    check({"host.android.v1", *plan, *own.get(linked, [])} <= set(packaged.get(linked, [])),
          "the bundle's delivery.json does not list the app's host features and plan files")
    check(re.fullmatch("[0-9a-f]{64}", str(packaged.get(built))), "the bundle's delivery.json does not name its build")
    check(str(packaged.get("origin")).startswith("https://"), "the bundle takes updates without https")
    defaults = {"grants": [], "targets_seq_floor": 0, "time_floor": 0}

    def field(source, key):
        value = source.get(key, defaults.get(key))
        return sorted(value) if isinstance(value, list) else value

    for key in sorted((own.keys() | packaged.keys()) - {linked, built}):
        check(field(own, key) == field(packaged, key), f"{key} in the bundle's delivery.json is not the app's")


def android_manifest(xml, meta):
    manifest = XML.fromstring(xml)
    app = manifest.find("application")
    minimum = 33 if meta.get("world") else meta.get("minSdkVersion", 29)
    sdks = manifest.findall("uses-sdk")
    check(len(sdks) == 1 and sdks[0].get(ANDROID + "minSdkVersion") == str(minimum)
          and sdks[0].get(ANDROID + "targetSdkVersion") == "36",
          f"Rebuild the Play base module with minimum API {minimum} and target API 36.")
    check(manifest.get("package") == meta["id"] and
          manifest.get(ANDROID + "versionCode") == meta["build"] and
          manifest.get(ANDROID + "versionName") == meta["version"] and
          app is not None and app.get(ANDROID + "label") == meta["name"] and
          all(app.get(ANDROID + k, "false") == "false"
              for k in ("debuggable", "testOnly", "usesCleartextTraffic")) and
          (meta["rehearsal"] or app.get(ANDROID + "icon")),
          "unexpected release manifest")
    if meta.get("world"):
        check(any(
            feature.get(ANDROID + "name") == "android.hardware.vulkan.version"
            and feature.get(ANDROID + "required") == "true"
            and int(feature.get(ANDROID + "version", "0"), 0) == 0x401000
            for feature in manifest.findall("uses-feature")),
            "Require Vulkan 1.1 for the world renderer.")
    if "updates" in meta:
        check(app.get(ANDROID + "name") == "exact.android.ExactDeliveryApplication",
              "Rebuild the Play base module. Its manifest does not start the update client.")


def android_product(root, meta):
    files = set(meta["files"])
    world = meta.get("world")
    libraries = android_libraries(world, "updates" in meta)
    required = {"base.zip", *(symbol_path(lib) for lib in libraries.values())}
    check(required <= files, "expected base.zip and arm64 symbols")
    debug = android_debug_files(root, libraries, files)
    reject_extra_files(files - required - set(debug.values()) - {"symbols/mapping.txt"})
    check("-" not in meta["id"], "invalid Android application ID")
    measured = android_input(root, world)
    claimed = {key: meta[key] for key in ("plan", "native", "surface", "updates") if key in meta}
    check(claimed == measured, "worker plan or native mismatch")
    if "updates" in meta:
        check_updates(root / "base.zip", meta["delivery"])
    return debug


# A certificate listing cannot establish that the effective key password works.
# Ask the JDK to recover the entry without signing or exporting any key bytes.
KEY_CHECK = """
import java.io.File;
import java.security.KeyStore;
import java.security.PrivateKey;
import java.security.UnrecoverableKeyException;
class CheckUploadKey {
    public static void main(String[] args) throws Exception {
        var env = System.getenv();
        String password = env.get("EXACT_STORE_PASSWORD");
        String secret = env.get("EXACT_KEY_PASSWORD");
        if (secret == null || secret.isEmpty()) secret = password;
        var store = KeyStore.getInstance(new File(env.get("EXACT_STORE_KEYSTORE")), password.toCharArray());
        try {
            var key = store.getKey(env.get("EXACT_STORE_ALIAS"), secret.toCharArray());
            System.out.print(key instanceof PrivateKey ? "ok" : "alias");
        } catch (UnrecoverableKeyException ex) {
            System.out.print("password");
        }
    }
}
"""


def android_signer():
    store = ["-keystore", require("EXACT_STORE_KEYSTORE"), "-storepass:env", "EXACT_STORE_PASSWORD"]
    require("EXACT_STORE_PASSWORD")
    alias = require("EXACT_STORE_ALIAS")
    check(not alias.startswith("-"), "invalid key alias")
    pin = require("EXACT_STORE_CERT_SHA256").lower()
    try:
        cert = run("keytool", "-exportcert", *store, "-alias", alias, binary=True)
    except ValueError:
        raise ValueError("Check EXACT_STORE_KEYSTORE, EXACT_STORE_ALIAS and EXACT_STORE_PASSWORD.") from None
    check(digest(cert) == pin, "expected upload certificate does not match")
    with tempfile.TemporaryDirectory() as tmp:
        source = Path(tmp) / "CheckUploadKey.java"
        source.write_text(KEY_CHECK)
        entry = run("java", "--class-path", tmp, source)
    check(entry != "password", "Set EXACT_KEY_PASSWORD for the selected upload key.")
    check(entry == "ok", "Set EXACT_STORE_ALIAS to a private key entry in the upload keystore.")
    return store, alias, pin


def android_payload(base, signed):
    members(signed)
    with ZipFile(base) as before, ZipFile(signed) as after:
        for kind in (SERVICES, "lib/"):
            check({"base/" + n for n in before.namelist() if n.startswith(kind)} ==
                  {n for n in after.namelist() if n.startswith("base/" + kind)},
                  f"the bundle's files in {kind} changed")
        for name in before.namelist():
            if name.startswith(("assets/", "lib/", "dex/", SERVICES)):
                check(before.read(name) == after.read("base/" + name), "bundle payload changed")


def sign_android(root, meta, work, out):
    debug = android_product(root, meta)
    tool = Path(require("EXACT_BUNDLETOOL"))
    check(sha(tool) == BUNDLETOOL, "expected bundletool-all-1.18.3.jar")
    store, alias, pin = android_signer()
    bundletool = ["java", "-jar", tool]
    config = work / "config.json"
    config.write_bytes(encode({
        "optimizations": {"uncompressNativeLibraries": {
            "enabled": True, "alignment": "PAGE_ALIGNMENT_16K"}},
        "compression": {"uncompressedGlob": ["assets/**"]},
    }))
    unsigned = work / "unsigned.aab"
    signed = out / "app.aab"
    mapping = root / "symbols/mapping.txt"
    if "symbols/mapping.txt" in meta["files"]:
        debug["com.android.tools.build.obfuscation/proguard.map"] = "symbols/mapping.txt"
    metadata = [f"--metadata-file={name}:{root / path}" for name, path in sorted(debug.items())]
    run(*bundletool, "build-bundle", f"--modules={root / 'base.zip'}", f"--output={unsigned}",
        f"--config={config}", *metadata)
    key = ["-keypass:env", "EXACT_KEY_PASSWORD"] if os.getenv("EXACT_KEY_PASSWORD") else []
    run("jarsigner", *store, *key, "-signedjar", signed, unsigned, alias)
    run("jarsigner", "-verify", "-strict", *store, signed, alias)
    actual = run("keytool", "-printcert", "-jarfile", signed, "-rfc")
    certs = re.findall(r"-----BEGIN CERTIFICATE-----(.*?)-----END CERTIFICATE-----", actual, re.S)
    check(certs and digest(base64.b64decode(certs[0])) == pin, "unexpected bundle signer")
    run(*bundletool, "validate", f"--bundle={signed}")
    android_manifest(run(*bundletool, "dump", "manifest", "--module=base", f"--bundle={signed}"), meta)
    android_payload(root / "base.zip", signed)
    with ZipFile(signed) as after:
        for name, path in debug.items():
            member = "BUNDLE-METADATA/" + name
            check(member in after.namelist() and digest(after.read(member)) == sha(root / path),
                  f"bundle debug metadata missing or changed: {member}")
    with ZipFile(out / "symbols.zip", "x", ZIP_DEFLATED) as archive:
        for lib in android_libraries(meta.get("world"), "updates" in meta).values():
            archive.write(root / symbol_path(lib), lib.removeprefix("lib/"))
    if mapping.exists():
        shutil.copyfile(mapping, out / "mapping.txt")
    return {"certificate": pin}


def uuid(path):
    ids = re.findall(r"^UUID: ([0-9A-Fa-f-]+) \(arm64\)", run("xcrun", "dwarfdump", "--uuid", path), re.M)
    check(len(ids) == 1, "missing unique arm64 UUID")
    return ids[0]


def check_app_grants(grants, team, bundle):
    identifier = team + "." + bundle
    check(grants["application-identifier"] == identifier and
          grants["com.apple.developer.team-identifier"] == team and
          not grants.get("get-task-allow"), "unexpected team, identifier or debug grants")
    return identifier


def selected_profile(profile, selector):
    # A profile name must never stand in for a pinned UUID.
    if re.fullmatch(r"[a-fA-F0-9]{8}(-[a-fA-F0-9]{4}){3}-[a-fA-F0-9]{12}", selector):
        return selector.lower() == str(profile.get("UUID")).lower()
    return selector in (profile.get("UUID"), profile.get("Name"))


def approve_keychain(ios, meta):
    shared = ios.get("keychainGroups", [])
    check(isinstance(shared, list)
          and all(isinstance(name, str) and re.fullmatch(IOS_IDENTIFIER, name) for name in shared)
          and len(set(shared)) == len(shared),
          "Set host.ios.keychainGroups to distinct names like org.example.signin without a prefix.")
    requested = [APP_PREFIX + meta["id"]]
    requested.extend(APP_PREFIX + name for name in shared if name != meta["id"])
    if meta["product"] == "ios":
        check(meta.get(KEYCHAIN) == requested or (not shared and meta.get(KEYCHAIN) == []),
              f"Missing or invalid {KEYCHAIN}. Rebuild the iOS store input with the groups "
              "in host.ios.keychainGroups and approve it again.")
    elif shared:
        meta[KEYCHAIN] = requested


def signed_groups(meta, team):
    return [group.replace(APP_PREFIX, team + ".") for group in meta.get(KEYCHAIN, [])]


def profile_grants(profile, meta):
    team = require("EXACT_APPLE_TEAM")
    check(team in profile["TeamIdentifier"] and "ProvisionedDevices" not in profile
          and not profile.get("ProvisionsAllDevices") and
          profile["ExpirationDate"] > datetime.datetime.utcnow(), "invalid App Store profile")
    check(selected_profile(profile, require("EXACT_APPLE_PROFILE")),
          "unexpected App Store profile")
    permissions = profile["Entitlements"]
    identifier = check_app_grants(permissions, team, meta["id"])
    domains = meta.get("associated_domains")
    if domains:
        allowed = permissions.get(DOMAINS)
        check(allowed == "*" or isinstance(allowed, list)
              and all(isinstance(v, str) and v for v in allowed)
              and all("*" in allowed or v in allowed for v in domains),
              "Enable Associated Domains for the App ID and regenerate the distribution "
              "profile to cover every domain in host.ios.associatedDomains.")
    requested = signed_groups(meta, team)
    if requested:
        groups = permissions.get(KEYCHAIN)
        check(isinstance(groups, list) and all(isinstance(g, str) and g for g in groups)
              and (team + ".*" in groups or all(g in groups for g in requested)),
              f"The profile does not allow every requested {KEYCHAIN} entry. Regenerate the "
              "distribution profile with Keychain Sharing for the app's own group and every "
              "group in host.ios.keychainGroups.")
    if meta["product"] == "ios-archive":
        # The imported app already carries its own signed entitlements.
        return None
    grants = {"application-identifier": identifier,
              "com.apple.developer.team-identifier": team, "get-task-allow": False}
    if domains:
        grants[DOMAINS] = domains
    if meta.get("push"):
        check(permissions.get("aps-environment") == "production",
              "push requires a production aps-environment in the distribution profile")
        grants["aps-environment"] = "production"
    if meta.get("apple_sign_in"):
        check(permissions.get(APPLE_SIGN_IN) == ["Default"],
              "Enable Sign in with Apple for the App ID. Regenerate the distribution "
              f'provisioning profile with {APPLE_SIGN_IN} = ["Default"] and build again.')
        grants[APPLE_SIGN_IN] = ["Default"]
    if meta.get("healthkit"):
        check(permissions.get(HEALTH) is True,
              "Enable HealthKit for the App ID and regenerate the distribution profile.")
        grants[HEALTH] = True
    if permissions.get("beta-reports-active"):
        grants["beta-reports-active"] = True
    if requested:
        grants[KEYCHAIN] = requested
    return grants


def read_profile(path):
    return plistlib.loads(run("security", "cms", "-D", "-i", path, binary=True))


def distribution_name(names):
    check(len(names) == 1 and names[0].startswith(("Apple Distribution: ", "iPhone Distribution: ")),
          "expected one Apple Distribution or iPhone Distribution identity")
    return names[0]


def check_distribution_leaf(leaf):
    subject = run("openssl", "x509", "-inform", "der", "-in", leaf, "-subject", "-noout",
                  "-nameopt", "sep_multiline,esc_ctrl")
    distribution_name(re.findall(r"^[ \t]*CN=(.*)$", subject, re.M))
    run("openssl", "x509", "-inform", "der", "-in", leaf, "-checkend", "0", "-noout")


def apple_identity(meta):
    selector = require("EXACT_APPLE_PROFILE")
    pin = require("EXACT_STORE_CERT_SHA256").lower()
    matches = []
    for folder in ("Developer/Xcode/UserData/Provisioning Profiles", "MobileDevice/Provisioning Profiles"):
        for path in (Path.home() / "Library" / folder).glob("*.mobileprovision"):
            try:
                profile = read_profile(path)
            except (OSError, ValueError, plistlib.InvalidFileException):
                continue
            if selected_profile(profile, selector):
                matches.append((path, profile))
    check(len(matches) == 1, "install one matching App Store profile and set EXACT_APPLE_PROFILE to its UUID")
    path, profile = matches[0]
    grants = profile_grants(profile, meta)
    certs = [cert for cert in profile["DeveloperCertificates"] if digest(cert) == pin]
    check(len(certs) == 1, "EXACT_STORE_CERT_SHA256 must match a certificate in the profile")
    # Apple tools use the SHA-1 identifier to select the already SHA-256-pinned keychain leaf.
    selector = hashlib.sha1(certs[0]).hexdigest().upper()
    identities = run("security", "find-identity", "-v", "-p", "codesigning")
    names = re.findall(r'^\s*\d+\)\s+' + selector + r'\s+"([^"\n]+)"', identities, re.M)
    check(names, "install the selected distribution identity with its private key")
    return path, profile, grants, selector, distribution_name(names)


def sign_archive(archive, meta, work):
    path, profile, grants, selector, name = apple_identity(meta)
    app = only(archive / "Products/Applications", "*.app")
    embedded = app / "embedded.mobileprovision"
    shutil.copyfile(path, embedded)
    check(read_profile(embedded) == profile, "profile changed during signing")
    entitlements = work / "grants.plist"
    entitlements.write_bytes(plistlib.dumps(grants))
    run("codesign", "--sign", selector, "--entitlements", entitlements,
        "--generate-entitlement-der", "--timestamp=none", app)
    path = archive / "Info.plist"
    info = plistlib.loads(path.read_bytes())
    info["ApplicationProperties"].update(SigningIdentity=name, Team=require("EXACT_APPLE_TEAM"))
    path.write_bytes(plistlib.dumps(info))
    return selector, profile["UUID"]


def distribution(app, meta):
    team = require("EXACT_APPLE_TEAM")
    run("codesign", "--verify", "--deep", "--strict", app)
    ent = plistlib.loads(run("codesign", "-d", "--entitlements", ":-", app, binary=True))
    profile = read_profile(app / "embedded.mobileprovision")
    allowed = profile_grants(profile, meta)
    check_app_grants(ent, team, meta["id"])
    if meta.get("associated_domains"):
        check(ent.get(DOMAINS) == meta["associated_domains"],
              f"Rebuild the archive with {DOMAINS} matching host.ios.associatedDomains.")
    if allowed is not None or meta.get(KEYCHAIN):
        check(ent.get(KEYCHAIN, []) == signed_groups(meta, team),
              f"Rebuild with the approved {KEYCHAIN} entitlement.")
    if allowed is not None:
        check(ent.get(HEALTH) is allowed.get(HEALTH), f"Rebuild with the approved {HEALTH} entitlement.")
        for key in ("aps-environment", APPLE_SIGN_IN):
            check(ent.get(key) == allowed.get(key), f"Rebuild with the approved {key} entitlement.")
        check(all(k in allowed and value == allowed[k] for k, value in ent.items()),
              "unexpected entitlement on signed application")
    with tempfile.TemporaryDirectory() as tmp:
        prefix = str(Path(tmp) / "identity")
        run("codesign", "-d", "--extract-certificates=" + prefix, app)
        leaf = Path(prefix + "0")
        check(leaf.read_bytes() in profile["DeveloperCertificates"] and
              sha(leaf) == require("EXACT_STORE_CERT_SHA256").lower(), "unexpected distribution signer")
        check_distribution_leaf(leaf)


def nonempty(path):
    check(path.is_file() and path.stat().st_size > 0, f"missing or empty {path.name}")


def linked_capabilities(bundle):
    record = bundle / "ExactModules.json"
    if not record.exists():
        return set()
    return {item["name"] for item in json.loads(record.read_bytes())["grants"]
            if item["kind"] == "capability"}


def require_simple_app(info, signed, entries, selected=()):
    if not signed:
        check(not any(n.startswith("_CodeSignature/") or n == "embedded.mobileprovision"
                      for n in entries), "expected an unsigned archive")
    calls = "device.calls" in selected
    expected = ["audio", "voip"] if calls else []
    check(not any(key.startswith(("UIBackgroundModes~", "UIBackgroundModes-")) for key in info)
          and info.get("UIBackgroundModes", []) == expected,
          "Only a device.calls provider can add audio and voip to UIBackgroundModes. "
          "Rebuild the app or use an externally signed archive for additional capabilities.")
    if calls:
        purpose = info.get("NSMicrophoneUsageDescription")
        check("media.microphone" in selected and isinstance(purpose, str) and purpose.strip(),
              "Rebuild the device.calls provider with media.microphone and NSMicrophoneUsageDescription.")
    check(not any(info.get(k) for k in ("NSExtension", "WKCompanionAppBundleIdentifier")),
          "use an externally signed archive for additional capabilities")
    check(not any(n.startswith(("PlugIns/", "Watch/", "Frameworks/", "AppClips/"))
                  or n.endswith(".dylib") or any(p.endswith((".framework", ".appex", ".app"))
                  for p in Path(n).parts) for n in entries),
          "The simple iOS archive cannot contain nested code. Use ios-archive to import an "
          "externally signed App Store archive or ios-payload to build an unsigned IPA for AppDrop signing.")
    check(info.get("DTPlatformName") == "iphoneos" and info.get("DTPlatformBuild")
          and info.get("DTXcode") and info.get("DTSDKName", "").startswith("iphoneos")
          and info.get("CFBundleIcons", {}).get("CFBundlePrimaryIcon", {}).get("CFBundleIconName"),
          "missing compiled device metadata or AppIcon")


def apple_files(app, meta, signed):
    info = plistlib.loads((app / "Info.plist").read_bytes())
    check(info["CFBundleIdentifier"] == meta["id"] and info["CFBundleVersion"] == meta["build"]
          and info["CFBundleShortVersionString"] == meta["version"] and info["CFBundlePackageType"] == "APPL",
          "Apple product identity mismatch")
    executable = info["CFBundleExecutable"]
    check(executable and executable == Path(executable).name, "invalid bundle executable")
    binary = app / executable
    plan = app / "hello.plan"
    nonempty(binary)
    nonempty(plan)
    launch = app / "launch.exls"
    if launch.exists():
        nonempty(launch)
    if meta.get("product") == "ios":
        require_simple_app(info, signed, inventory(app), linked_capabilities(app))
    if signed or meta.get("product") == "ios":
        check(info.get("CFBundleIcons"), "missing application icon")
        nonempty(app / "Assets.car")
        check(isinstance(plistlib.loads((app / "PrivacyInfo.xcprivacy").read_bytes()), dict),
              "missing privacy manifest")
    if signed:
        nonempty(app / "embedded.mobileprovision")
        nonempty(app / "_CodeSignature/CodeResources")
    return binary, sha(plan)


def apple_native(app, binary, meta, signed):
    builds = run("xcrun", "vtool", "-show-build", binary)
    check(re.findall(r"^\s*platform (\S+)", builds, re.M) == ["IOS"], "requires an iOS device executable")
    if meta.get("product") == "ios":
        info = plistlib.loads((app / "Info.plist").read_bytes())
        check(re.findall(r"^\s*minos (\S+)", builds, re.M) == [info["MinimumOSVersion"]]
              and re.findall(r"^\s*sdk (\S+)", builds, re.M) ==
              [info["DTSDKName"].removeprefix("iphoneos")], "device target or SDK mismatch")
    if signed:
        distribution(app, meta)
    else:
        check(not (app / "_CodeSignature").exists() and not (app / "embedded.mobileprovision").exists()
              and "LC_CODE_SIGNATURE" not in run("xcrun", "otool", "-l", binary),
              "expected an unsigned device payload")
    return uuid(binary)


def apple_product(app, meta, signed):
    binary, plan = apple_files(app, meta, signed)
    return apple_native(app, binary, meta, signed), plan


def only(folder, pattern):
    matches = list(folder.glob(pattern))
    check(len(matches) == 1, f"expected one {pattern}")
    return matches[0]


def archive_files(archive, meta, signed):
    app = only(archive / "Products/Applications", "*.app")
    info = plistlib.loads((archive / "Info.plist").read_bytes())
    check(info["ApplicationProperties"]["ApplicationPath"] == f"Applications/{app.name}",
          "archive path does not identify the application")
    symbols = only(archive / "dSYMs", "*.app.dSYM")
    binary, plan = apple_files(app, meta, signed)
    nonempty(symbols / "Contents/Resources/DWARF" / binary.name)
    return app, binary, symbols, plan


def apple_archive(archive, meta, signed=True):
    app, binary, symbols, plan = archive_files(archive, meta, signed)
    native = apple_native(app, binary, meta, signed)
    check(uuid(symbols) == native, "dSYM UUID mismatch")
    return native, plan


def apple_declarations(bundle):
    info = plistlib.loads((bundle / "Info.plist").read_bytes())
    return {key: value for key, value in info.items()
            if key.endswith("UsageDescription") or key == "UIBackgroundModes"}


def check_apple_declarations(archive, config, product):
    declared = config.get("apple", {}).get("permissions", {})
    check(isinstance(declared, dict), "Use an object for app.json apple.permissions.")
    modes = config.get("host", {}).get("ios", {}).get("backgroundModes", [])
    check(isinstance(modes, list), "Use an array for host.ios.backgroundModes.")
    audio = "audio" in modes
    if not declared and not audio:
        return
    check(not audio or product == "ios-archive",
          "For background audio, use ios-archive to import an externally signed archive with audio in UIBackgroundModes.")
    info = apple_declarations(only(archive / "Products/Applications", "*.app"))
    if audio:
        actual = info.get("UIBackgroundModes")
        check(isinstance(actual, list) and "audio" in actual,
              "Rebuild the archive with UIBackgroundModes containing audio as requested in host.ios.backgroundModes.")
    for key, text in declared.items():
        field = f"app.json apple.permissions.{key}"
        check(isinstance(text, str) and text.strip(), f"Supply a nonblank purpose in {field}.")
        actual = info.get(key)
        if not isinstance(actual, str) or actual.strip() != text.strip():
            reason = "differs from" if key in info else "is missing the purpose from"
            raise ValueError(f"The archived app's Info.plist {reason} {field}. "
                             "Rebuild with that purpose. For a dependency without a provider, "
                             "use ios-archive to import a signed archive that includes it.")


def apple_resources(app):
    launch = app / "launch.exls"
    receipt = app / "ExactModules.json"
    return (sha(app / "PrivacyInfo.xcprivacy"), sha(launch) if launch.exists() else None,
            apple_declarations(app), sha(receipt) if receipt.exists() else None)


def sign_apple(root, meta, work, out):
    check(not meta["rehearsal"], "cannot distribute a rehearsal archive")
    archive = root / "App.xcarchive"
    expected = (meta["native"], meta["plan"])
    unsigned = meta["product"] == "ios"
    check(apple_archive(archive, meta, signed=not unsigned) == expected, "device archive mismatch")
    original = only(archive / "Products/Applications", "*.app")
    approved = apple_resources(original)
    if unsigned:
        identity, profile = sign_archive(archive, meta, work)
        check(apple_archive(archive, meta) == expected, "signing changed the archive")
    else:
        _, selected, _, identity, _ = apple_identity(meta)
        profile = selected["UUID"]
    team = require("EXACT_APPLE_TEAM")
    options = dict(method="app-store-connect", destination="export", teamID=team, signingStyle="manual",
                   provisioningProfiles={meta["id"]: profile},
                   signingCertificate=identity,
                   manageAppVersionAndBuildNumber=False, uploadSymbols=False)
    plist = work / "options.plist"
    plist.write_bytes(plistlib.dumps(options))
    export = work / "export"
    run("xcodebuild", "-exportArchive", "-archivePath", archive, "-exportPath", export,
        "-exportOptionsPlist", plist)
    ipa = out / "app.ipa"
    shutil.copyfile(only(export, "*.ipa"), ipa)
    members(ipa)
    with ZipFile(ipa) as z:
        z.extractall(work / "inspect")
    app = only(work / "inspect/Payload", "*.app")
    # ZipFile does not preserve execute bits.
    binary = plistlib.loads((app / "Info.plist").read_bytes())["CFBundleExecutable"]
    check(binary == Path(binary).name, "invalid app executable")
    (app / binary).chmod(0o755)
    check(apple_product(app, meta, True) == expected, "export changed native identity or plan")
    check(apple_resources(app) == approved,
          "export changed approved launch data, privacy manifest, background modes, usage descriptions or module receipt")
    if unsigned:
        shutil.make_archive(str(out / "signed.xcarchive"), "zip", root, archive.name)
    shutil.make_archive(str(out / "symbols"), "zip", archive, "dSYMs")
    return {"team": team, "certificate": require("EXACT_STORE_CERT_SHA256").lower()}


def approve(app, root, approval, platform, version, build):
    meta = verify(root, approval)
    check(isinstance(meta["rehearsal"], bool), "invalid rehearsal marker")
    products = ("android",) if platform == "android" else ("ios-archive", "ios")
    check(meta["platform"] == platform and meta["product"] in products,
          "worker product or platform mismatch")
    check(meta["source"] == source_id(app), "source mismatch")
    config = json.loads((app / "app.json").read_bytes())
    check(manifest_identity(config, platform) == (meta["id"], meta["name"]), "app identity mismatch")
    version_check(meta["version"], meta["build"])
    check((not version or version == meta["version"]) and (not build or build == meta["build"]),
          "version or build number differs from worker")
    fields = {"schema", "files", "id", "name", "version", "build", "source", "platform",
              "product", "rehearsal", "compiler", "native", "plan"}
    if meta["product"] == "ios":
        fields.add(KEYCHAIN)
        check(KEYCHAIN in meta, f"Missing {KEYCHAIN}. Rebuild the iOS store input and approve it again.")
    if platform == "android":
        world = android_world(app)
        check(world == meta.get("world"), "worker world differs from app.json")
        if world:
            fields.update({"world", "surface"})
        if takes_updates(app):
            fields.add("updates")
    check(set(meta) == fields and re.fullmatch(r"[0-9a-f]{40}", meta["compiler"])
          and re.fullmatch(r"[0-9a-f]{64}", meta["plan"]), "invalid worker metadata")
    check(meta["rehearsal"] or not meta["id"].startswith("com.example."),
          "example IDs require a rehearsal")
    if platform == "android":
        if "updates" in meta:
            meta["delivery"] = json.loads((app / "delivery.json").read_bytes())
        android = config.get("host", {}).get("android", {})
        if "minSdkVersion" in android:
            minimum = android["minSdkVersion"]
            check(type(minimum) is int and 29 <= minimum <= 36,
                  "Set host.android.minSdkVersion to an integer from 29 to 36.")
            check(not world or minimum == 33,
                  "Set host.android.minSdkVersion to 33 for an embedded world.")
            meta["minSdkVersion"] = minimum
    if platform == "ios":
        extra = {name for name in meta["files"] if not name.startswith("App.xcarchive/")}
        if meta["product"] == "ios":
            extra.discard(EXPRESSION_RECORD)
        reject_extra_files(extra)
        check(re.fullmatch(r"[a-fA-F0-9]{8}(-[a-fA-F0-9]{4}){3}-[a-fA-F0-9]{12}", meta["native"]),
              "invalid archive UUID")
        check_apple_declarations(root / "App.xcarchive", config, meta["product"])
        ios = config.get("host", {}).get("ios", {})
        approve_keychain(ios, meta)
        domains = ios.get("associatedDomains", False)
        if not isinstance(domains, bool):
            check(isinstance(domains, list) and all(isinstance(v, str) and v for v in domains),
                  "Set host.ios.associatedDomains to false or a list of nonempty strings.")
            if domains:
                meta["associated_domains"] = domains
        if meta["product"] == "ios":
            grants = config.get("grants", [])
            if "notifications.push" in grants:
                meta["push"] = True
            selected = linked_capabilities(only(root / "App.xcarchive/Products/Applications", "*.app"))
            for name, flag in (("signin.apple", "apple_sign_in"), ("device.health-read", "healthkit"),
                               ("device.health-write", "healthkit")):
                if name in selected:
                    check(isinstance(grants, list) and name in grants,
                          f"Approve {name} in app.json grants or remove the provider and rebuild.")
                    meta[flag] = True
            if "device.calls" in selected or "device.calls" in grants:
                check(isinstance(grants, list) and "device.calls" in selected
                      and "device.calls" in grants and "media.microphone" in grants,
                      "Require device.calls and media.microphone in one provider and approve both in app.json.")
                check("NSMicrophoneUsageDescription" in config.get("apple", {}).get("permissions", {}),
                      "Explain calls in app.json apple.permissions.NSMicrophoneUsageDescription.")
    origin = "local-unattested"
    if os.getenv("EXACT_WORKER_PUBLIC_KEY") or os.getenv("EXACT_WORKER_SIGNATURE"):
        run("openssl", "dgst", "-sha256", "-verify", require("EXACT_WORKER_PUBLIC_KEY"),
            "-signature", require("EXACT_WORKER_SIGNATURE"), root / "input.json")
        origin = "worker-attested"
    return {**meta, "origin": origin, "input": approval}


def inspect_input(root, meta):
    checked = ["inventory", "source", "app-identity", "plan-digest"]
    pending = ["signing", "store-acceptance"]
    if meta["platform"] == "android":
        android_product(root, meta)
        checked.extend(["base-module", "arm64-alignment", "native-symbols"])
        pending.extend(["linked-manifest", "bundle-validation"])
    else:
        _, _, _, plan = archive_files(root / "App.xcarchive", meta, meta["product"] == "ios-archive")
        check(plan == meta["plan"], "archive plan mismatch")
        checked.extend(["archive-layout", "bundle-metadata", "symbol-files"])
        pending.extend(["device-platform", "native-uuid", "distribution-profile"])
    result = {k: v for k, v in meta.items() if k != "files"}
    return dict(result, checked=checked, pending=pending, store_qualified=False)


def readiness(platform, meta=None):
    """Report missing publisher prerequisites. Never prompt or disclose environment values."""
    android = platform == "android"
    tools = (["java", "jarsigner", "keytool"] if android else
             ["xcodebuild", "xcrun", "security", "codesign", "openssl"])
    variables = (["EXACT_BUNDLETOOL", "EXACT_STORE_KEYSTORE", "EXACT_STORE_ALIAS",
                  "EXACT_STORE_PASSWORD"] if android else ["EXACT_APPLE_TEAM", "EXACT_APPLE_PROFILE"])
    variables.append("EXACT_STORE_CERT_SHA256")
    blockers = [f"Install {tool} on PATH." for tool in tools if not shutil.which(tool)]
    for name in variables:
        if not os.getenv(name):
            blockers.append(f"Set {name} in the publisher environment.")
    pin = os.getenv("EXACT_STORE_CERT_SHA256")
    if pin and not re.fullmatch("[0-9a-fA-F]{64}", pin):
        blockers.append("Use the 64 hexadecimal digits of the DER certificate SHA-256.")
    if android:
        for name in ("EXACT_STORE_KEYSTORE", "EXACT_BUNDLETOOL"):
            if os.getenv(name) and not Path(os.environ[name]).is_file():
                blockers.append(f"Point {name} at an existing file.")
        tool = os.getenv("EXACT_BUNDLETOOL")
        if tool and Path(tool).is_file() and sha(Path(tool)) != BUNDLETOOL:
            blockers.append("Use the pinned bundletool-all-1.18.3.jar.")
    if not meta:
        blockers.append("Supply --store-input and --expect from an independently approved worker run.")
    elif not android and meta["rehearsal"]:
        blockers.append("Prepare an iOS archive for a registered app without --rehearsal.")
    if meta and not blockers:
        try:
            if android:
                android_signer()
            else:
                apple_identity(meta)
        except (ValueError, OSError, KeyError, TypeError) as error:
            if isinstance(error, ValueError):
                blockers.append(str(error))
            else:
                blockers.append("Check the signing profile, certificate and tool permissions.")
    return {"ready": not blockers, "blockers": blockers, "store_qualified": False}


def main(platform, directory, approval, output, version, build, mode):
    app, root, out = Path.cwd(), Path(directory), Path(output)
    check(platform in ("android", "ios") and mode in ("plan", "inspect", "export"), "invalid publisher mode")
    if mode == "inspect" and not directory and not approval:
        return readiness(platform)
    meta = approve(app, root, approval, platform, version, build)
    if output or mode == "export":
        check(not any(out.resolve().is_relative_to(p.resolve()) for p in (app, root)),
              "choose a fresh output outside the app and worker input")
        fresh_output(out)
    if mode in ("plan", "inspect"):
        report = inspect_input(root, meta)
        if mode == "inspect":
            report.update(readiness(platform, meta))
        return report
    with publish(out) as dest, tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        snapshot = work / "input"
        shutil.copytree(root, snapshot, symlinks=True)
        check(verify(snapshot, approval)["files"] == meta["files"], "input changed during copy")
        sign = sign_android if platform == "android" else sign_apple
        evidence = sign(snapshot, meta, work, dest)
        check(source_id(app) == meta["source"], "app changed during export")
        result = {**meta, **evidence, "files": inventory(dest), "store_qualified": False}
        receipt = dest / "receipt.json"
        receipt.write_bytes(encode(result))
        result["receipt_sha256"] = sha(receipt)
    return result


if __name__ == "__main__":
    try:
        print(json.dumps(main(*sys.argv[1:])))
    except (ValueError, OSError, KeyError, IndexError, TypeError, AttributeError, BadZipFile,
            struct.error, XML.ParseError, plistlib.InvalidFileException) as error:
        sys.exit(f"Store export refused: {error}")
