"""Check mobile archives and the files Android libraries contribute to Play (LLP 1265.000)."""
import hashlib
import json
import re
import stat
import struct
from zipfile import ZipFile

SERVICES = "root/META-INF/services/"
KOTLIN = "assets/ExactKotlinAars.json"
HOST_ASSETS = {"app.plan", "app.plan.admission.json", "vectors.bin", "app.ibc", "launch.exls", "font-stacks.json",
               "event-streams", "app.collection", "world.name", "exact-origin.txt", "exactresources.json",
               "exactmodules.json", "exactkeep.json", "exactkotlinaars.json", "exactnotices.txt", "delivery.json",
               "delivery-assets.json", "app_assets"}


def check(condition, message):
    if not condition:
        raise ValueError(message)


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


def is_host_asset(name):
    path = name.removeprefix("assets/").lower()
    return (path in HOST_ASSETS or path.startswith(("app_assets/", "widgets/"))
            or path.endswith((".shaders", ".assets")))


def dex_classes(data):
    """Follow class_defs through type_ids and string_ids. A reference alone cannot supply a provider."""
    def word(offset):
        check(offset + 4 <= len(data), "truncated Android DEX")
        return struct.unpack_from("<I", data, offset)[0]

    def entry(table, index, width):
        check(index < word(table), "invalid Android DEX index")
        return word(word(table + 4) + width * index)

    check(data[:4] == b"dex\n" and data[4:8] in (b"035\0", b"037\0", b"038\0", b"039\0", b"040\0", b"041\0")
          and word(32) == len(data) and word(36) == (120 if data[4:7] == b"041" else 112)
          and word(40) == 0x12345678, "invalid Android DEX")
    for i in range(word(96)):
        offset = entry(56, entry(64, entry(96, i, 32), 4), 4)
        # Skip the ULEB128 length of the modified UTF-8 descriptor.
        for _ in range(5):
            check(offset < len(data), "truncated DEX string")
            offset += 1
            if data[offset - 1] < 128:
                break
        else:
            raise ValueError("invalid DEX string length")
        end = data.find(b"\0", offset)
        check(end > offset, "invalid DEX class descriptor")
        yield data[offset:end]


def check_module_marker(z, names, classes, services, kotlin):
    # Match native_views::release_class using only providers contributed by modules.
    components = kotlin.get("module_components")
    markers = {c for c in classes if c.startswith((b"Lexact/android/app/ExactModuleRelease_",
                                                   b"Lexact/android/app/ExactConsumerRelease_"))}
    if "assets/ExactModules.json" not in names:
        check(not markers and not services and components is None, "unexpected Android module providers")
        return
    h = hashlib.sha256(z.read("assets/ExactModules.json") + b"\0")
    if "assets/ExactResources.json" in names:
        h.update(z.read("assets/ExactResources.json"))
    if "assets/ExactNotices.txt" in names:
        h.update(b"\0" + hashlib.sha256(z.read("assets/ExactNotices.txt")).digest())
    if components is not None:
        check(isinstance(components, list) and len(components) == 32
              and all(type(b) is int and 0 <= b <= 255 for b in components), "invalid module component digest")
        h.update(b"\0components\0" + bytes(components))
    if services:
        h.update(b"\0services\0" + json.dumps(services, sort_keys=True, ensure_ascii=False,
                                           separators=(",", ":")).encode())
    kind = "Module"
    if "assets/ExactKeep.json" in names:
        kind = "Consumer"
        keep = z.read("assets/ExactKeep.json")
        h.update(b"\0consumer\0" + keep)
        for name in json.loads(keep)[1]:
            check(b"L" + name.replace(".", "/").encode() + b";" in classes,
                  f"missing consumer class {name} in DEX")
    expected = f"Lexact/android/app/Exact{kind}Release_{h.hexdigest()};".encode()
    if markers == {expected}:
        return
    if len(markers) == 1 and kotlin.get("components") and "module_components" not in kotlin:
        raise ValueError("Android provider DEX disagrees with module receipts. ExactKotlinAars.json has no "
                         "module_components digest. If an older version of Exact built this Play input, rebuild it "
                         "from the current checkout with `python3 toolchain/mobile_worker.py android APP --version V "
                         "--build-number N --out NEW_DIR --icon ICON.png`, then approve the new input.")
    raise ValueError("Android provider DEX disagrees with module receipts")


def archive_libraries(base, names):
    """Check the services and collect the file digests of both kinds of Android library."""
    files = {}
    with ZipFile(base) as z:
        if "assets/ExactKeep.json" in names:
            receipt = json.loads(z.read("assets/ExactKeep.json"))
            files.update(dict(*receipt[3:]))
        if KOTLIN in names:
            kotlin = json.loads(z.read(KOTLIN))
            check(isinstance(kotlin, dict) and any(kotlin.values()) and kotlin.keys() <= {
                "resources", "components", "module_components", "assets", "natives", "services", "service_order",
                "author_cleartext", "custom_network_security_config"}, f"invalid {KOTLIN}")
            check(isinstance(kotlin.get("components", ""), str), f"invalid component digest in {KOTLIN}")
            services = kotlin.get("services", {})
            check(kotlin.get("service_order") == "module-first" if services else "service_order" not in kotlin,
                  f"invalid service order in {KOTLIN}")
            for key, pattern in [("assets", r"assets/.+"), ("natives", r"[^/]+\.so")]:
                check(isinstance(kotlin.get(key, {}), dict), f"invalid {key} in {KOTLIN}")
                for name, sha in kotlin.get(key, {}).items():
                    check(re.fullmatch(pattern, name) and isinstance(sha, str) and files.setdefault(name, sha) == sha,
                          f"invalid or conflicting {KOTLIN} entry {name}")
        if len({n.lower() for n in files}) != len(files):
            sources = " and ".join(n for n in ("assets/ExactKeep.json", KOTLIN) if n in names)
            raise ValueError(f"File name case conflict in {sources}. Use one spelling.")
        if KOTLIN in names:
            for name in kotlin.get("assets", {}):
                check(not is_host_asset(name), f"host asset {name} in {KOTLIN}")
            dex = {path for path in names if path.startswith("dex/")}
            check("dex/classes.dex" in dex and all(f"dex/classes{i}.dex" in dex for i in range(2, len(dex) + 1)),
                  "Android DEX files must be contiguous. Use classes.dex, classes2.dex, and so on.")
            classes = {cls for path in dex for cls in dex_classes(z.read(path))}
            if b"Lexact/app/JniBridge;" in classes:
                check(b"LExactAppEntry;" in classes, "The Kotlin bridge requires ExactAppEntry in DEX")
            actual = {name[len(SERVICES):] for name in names if name.startswith(SERVICES)}
            check(isinstance(services, dict) and services.keys() <= actual, f"missing service of {KOTLIN}")
            modules = {}
            for service in actual:
                data = z.read(SERVICES + service).decode()
                providers = data.splitlines()
                expected = services.get(service, [])
                check(providers and data == "".join(p + "\n" for p in providers)
                      and len(set(providers)) == len(providers) and isinstance(expected, list)
                      and (service not in services or expected and providers[-len(expected):] == expected),
                      f"unexpected providers for {service}")
                if len(providers) > len(expected):
                    modules[service] = providers[:len(providers) - len(expected)]
                for name in [service, *providers]:
                    check(b"L" + name.replace(".", "/").encode() + b";" in classes,
                          f"missing service class {name} in DEX")
            check_module_marker(z, names, classes, modules, kotlin)
    return {name if name.startswith("assets/") else "lib/arm64-v8a/" + name: sha
            for name, sha in files.items()}
