"""Prepare immutable native inputs on a trusted checkout (LLP 1265.000)."""
import argparse
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import subprocess
import sys
import tempfile
from xml.etree import ElementTree as XML
from xml.parsers.expat import ExpatError
from zipfile import ZipFile, ZipInfo, ZIP_DEFLATED

import mobile_release as release
from mobile_release import check, run, ANDROID

ROOT = Path(__file__).resolve().parent.parent
REBUILD = "Run the worker again to rebuild the input, then approve the new input."


def latest(folder):
    versions = [p for p in folder.iterdir() if re.fullmatch(r"(android-)?\d+(\.\d+)*", p.name)]
    check(versions, "no stable Android SDK in " + str(folder))
    return max(versions, key=lambda p: tuple(map(int, p.name.removeprefix("android-").split("."))))


def add_bytes(archive, name, data, executable=False):
    # Do not let filesystem timestamps or the worker umask change the approval.
    entry = ZipInfo(name)
    entry.create_system = 3
    entry.external_attr = (0o100755 if executable else 0o100644) << 16
    archive.writestr(entry, data, compress_type=ZIP_DEFLATED)


def module(raw, work, dest, meta, icon):
    sdk = Path(release.require("ANDROID_HOME"))
    aapt = latest(sdk / "build-tools") / "aapt2"
    framework = latest(sdk / "platforms") / "android.jar"
    XML.register_namespace("android", ANDROID[1:-1])
    manifest = XML.parse(raw / "AndroidManifest.xml")
    root = manifest.getroot()
    root.set("package", meta["id"])
    root.set(ANDROID + "versionCode", meta["build"])
    root.set(ANDROID + "versionName", meta["version"])
    app = root.find("application")
    app.set(ANDROID + "label", meta["name"])
    resources = []
    if icon:
        res = work / "res/drawable-nodpi"
        res.mkdir(parents=True)
        shutil.copyfile(icon, res / "app_icon.png")
        resources.append(work / "compiled.zip")
        run(aapt, "compile", "--dir", res.parent, "-o", resources[0])
        app.set(ANDROID + "icon", "@drawable/app_icon")
    if (raw / "resource-ids.txt").exists():
        resources.extend(["--stable-ids", raw / "resource-ids.txt"])
    resources.extend(raw.glob("resources.zip"))
    if (raw / "kotlin-resources.zip").exists():
        resources.extend(["--auto-add-overlay", raw / "kotlin-resources.zip"])
    resources.extend(raw.glob("banner.zip"))
    resources.extend(raw.glob("sounds.zip"))
    resources.extend(raw.glob("widgets.zip"))
    xml = work / "AndroidManifest.xml"
    manifest.write(xml, encoding="utf-8", xml_declaration=True)
    proto = work / "resources.apk"
    run(aapt, "link", "--proto-format", "-I", framework, "--manifest", xml,
        "-A", raw / "assets", "-o", proto, *resources)
    write_module(raw, proto, dest, meta)


def write_module(raw, proto, dest, meta):
    drawn = release.draws(meta)
    with ZipFile(dest / "base.zip", "x", ZIP_DEFLATED) as base, ZipFile(proto) as apk:
        for name in apk.namelist():
            path = "manifest/" + name if name == "AndroidManifest.xml" else name
            add_bytes(base, path, apk.read(name))
        for path in sorted((raw / "dex").glob("classes*.dex")):
            add_bytes(base, path.relative_to(raw).as_posix(), path.read_bytes())
        for path in sorted((raw / "META-INF/services").glob("*")):
            add_bytes(base, "root/" + path.relative_to(raw).as_posix(), path.read_bytes())
        libraries = [path.relative_to(raw).as_posix() for path in (raw / "lib").rglob("*.so")]
        updates = (raw / "assets/delivery.json").exists()
        widgets = any((raw / "assets/widgets").glob("*.plan"))
        for lib in release.android_libraries(drawn, updates, widgets, libraries).values():
            add_bytes(base, lib, (raw / lib).read_bytes())
            symbol = dest / release.symbol_path(lib)
            symbol.parent.mkdir(parents=True, exist_ok=True)
            rel_unstripped = raw / "unstripped" / lib.removeprefix("lib/")
            unstripped_src = rel_unstripped if rel_unstripped.is_file() else raw / "unstripped" / symbol.name
            shutil.copyfile(unstripped_src, symbol)
            debug = dest / release.debug_path(lib)
            debug.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(raw / release.debug_path(lib), debug)
            release.check_debug_metadata(symbol.read_bytes(), debug.read_bytes())
        for path in sorted((raw / "lib").rglob("*.so")):
            rel = path.relative_to(raw).as_posix()
            if rel not in base.namelist():
                add_bytes(base, rel, path.read_bytes())
    mapping = raw / "unstripped/mapping.txt"
    if mapping.exists():
        shutil.copyfile(mapping, dest / "symbols/mapping.txt")
    meta.update(release.android_input(dest, meta.get("world"), drawn))


def android(app, work, dest, meta, icon):
    check(meta["rehearsal"] or icon, "supply --icon with a PNG for distribution")
    world = release.android_world(app)
    if world:
        meta["world"] = world
    if release.android_surfaces(app):
        meta["surfaces"] = True
    raw = work / "raw"
    subprocess.run([ROOT / "android/hybrid/build.sh", app, "--profile", "release", "--core",
                    "--name", "Exact", "--out", work / "unused.apk", "--play-input", raw],
                   cwd=ROOT, stdout=sys.stderr, check=True)
    module(raw, work, dest, meta, icon)


def keychain_request(path, revision):
    data = path.read_bytes() if path.is_file() else b""
    check(revision == "sha256:" + release.digest(data),
          f"{path.name} is missing or differs from the build receipt. " + REBUILD)
    try:
        request = plistlib.loads(data)
        groups = request.get(release.KEYCHAIN, []) if isinstance(request, dict) else None
        check(isinstance(groups, list) and all(isinstance(group, str) for group in groups),
              f"expected a dictionary whose {release.KEYCHAIN} is a list of strings")
    except (ValueError, ExpatError) as error:
        # The device link wrote these bytes, so only an app.json value can make them unreadable.
        raise ValueError(f"Cannot read {path}: {error}. Remove any control character from the "
                         "entitlement values in app.json, such as host.ios.associatedDomains. "
                         + REBUILD) from None
    return groups


def identify_watch(app, meta):
    for path in app.glob("Watch/*.app/Info.plist"):
        watch = plistlib.loads(path.read_bytes())
        phone = watch.get("WKCompanionAppBundleIdentifier")
        identifier = watch.get("CFBundleIdentifier")
        check(isinstance(phone, str) and phone and isinstance(identifier, str)
              and identifier.startswith(phone + ".") and len(identifier) > len(phone) + 1,
              "Rebuild the watch app with its companion iPhone bundle identifier.")
        watch.update(CFBundleName=meta["name"], CFBundleDisplayName=meta["name"],
                     CFBundleIdentifier=meta["id"] + identifier[len(phone):],
                     WKCompanionAppBundleIdentifier=meta["id"],
                     CFBundleShortVersionString=meta["version"], CFBundleVersion=meta["build"])
        path.write_bytes(plistlib.dumps(watch))


def device_product(app, work, dest, meta):
    symbols = work / "App.app.dSYM"
    archive = meta["product"] in ("ios", "ios-repack")
    if archive:
        (work / "Package").mkdir()
    env = dict(os.environ, EXACT_DEVICE_DSYM=str(symbols),
               EXACT_DEVICE_ICON_OWNER="xcode" if archive else "linker",
               EXACT_DEVICE_ICON_CATALOG=str(work / "Package/Assets.xcassets"),
               CARGO_PROFILE_RELEASE_DEBUG="line-tables-only")
    # Resolve the SDK's pinned Rust toolchain even when called from a job directory.
    command = ["cargo", "run", "--offline", "--quiet", "--profile", "host-dev",
               "--manifest-path", ROOT / "Cargo.toml", "-p", "exact-apple-tool",
               "--bin", "exact-apple-tool", "--", "build", "device", "--app",
               app / "app.contract", "core"]
    result = subprocess.run(command, cwd=ROOT, env=env, stdout=subprocess.PIPE)
    if result.returncode:
        sys.stderr.buffer.write(result.stdout)
        raise ValueError("the device host did not produce a payload")
    receipt = json.loads(result.stdout)
    product = Path(receipt["result"]["bundle"])
    release.inventory(product)
    revisions = {ROOT / a["path"]: a["revision"] for a in receipt["artifacts"]}
    if meta["product"] == "ios":
        path = product.with_name("entitlements.plist")
        meta[release.KEYCHAIN] = keychain_request(path, revisions.get(path))
    record = product.with_name(release.EXPRESSION_RECORD)
    if record in revisions:
        archived = dest / record.name
        shutil.copyfile(record, archived)
        check(revisions[record] == "sha256:" + release.sha(archived),
              "expression record differs from the build receipt")
    copied = work / "Payload" / product.name
    shutil.copytree(product, copied)
    info = copied / "Info.plist"
    plist = plistlib.loads(info.read_bytes())
    # The skeleton's development URL schemes depend on the checkout directory.
    for group in plist.get("CFBundleURLTypes", []):
        schemes = group.get("CFBundleURLSchemes", [])
        group["CFBundleURLSchemes"] = [s for s in schemes if s != "exact3" and not s.startswith("exact3-")]
    groups = [g for g in plist.get("CFBundleURLTypes", []) if g["CFBundleURLSchemes"]]
    if groups:
        plist["CFBundleURLTypes"] = groups
    else:
        plist.pop("CFBundleURLTypes", None)
    plist.update(CFBundleName=meta["name"], CFBundleIdentifier=meta["id"], CFBundleDisplayName=meta["name"],
                 CFBundleShortVersionString=meta["version"], CFBundleVersion=meta["build"])
    info.write_bytes(plistlib.dumps(plist))
    identify_watch(copied, meta)
    target = dict(meta, product="ios-payload")
    meta["native"], meta["plan"] = release.apple_product(copied, target, signed=False)
    check(revisions.get(product / "hello.plan") == "sha256:" + meta["plan"],
          "The copied hello.plan differs from the build receipt. " + REBUILD)
    check(release.uuid(symbols) == meta["native"], "device symbols do not match")
    return copied, symbols


def ios_payload(app, work, dest, meta):
    copied, symbols = device_product(app, work, dest, meta)
    with ZipFile(dest / "symbols.zip", "x") as archive:
        for name in release.inventory(symbols):
            add_bytes(archive, f"{symbols.name}/{name}", (symbols / name).read_bytes())
    with ZipFile(dest / "unsigned.ipa", "x", ZIP_DEFLATED) as z:
        for name in release.inventory(copied):
            path = copied / name
            add_bytes(z, path.relative_to(work).as_posix(), path.read_bytes(), os.access(path, os.X_OK))


def archive_project(folder, info, meta, families):
    # Let Xcode produce its own archive and icon metadata. There is no sources or link phase.
    objects = {}

    def add(kind, **fields):
        identifier = f"{len(objects) + 1:024X}"
        objects[identifier] = dict(isa=kind, **fields)
        return identifier

    def configs(**settings):
        config = add("XCBuildConfiguration", name="Release", buildSettings=settings)
        return add("XCConfigurationList", buildConfigurations=[config],
                   defaultConfigurationName="Release", defaultConfigurationIsVisible=0)

    product = info["CFBundleExecutable"]
    app = add("PBXFileReference", explicitFileType="wrapper.application",
              path=f"{product}.app", sourceTree="BUILT_PRODUCTS_DIR")
    assets = add("PBXFileReference", lastKnownFileType="folder.assetcatalog",
                 path="Assets.xcassets", sourceTree="<group>")
    resources = add("PBXResourcesBuildPhase", files=[add("PBXBuildFile", fileRef=assets)],
                    buildActionMask=2147483647, runOnlyForDeploymentPostprocessing=0)
    copy = add("PBXShellScriptBuildPhase", files=[], buildActionMask=2147483647,
               runOnlyForDeploymentPostprocessing=0, alwaysOutOfDate=1,
               shellPath="/bin/sh", name="Copy prelinked device product",
               shellScript='set -eu\n/usr/bin/ditto "$SRCROOT/Files" "$TARGET_BUILD_DIR/$WRAPPER_NAME"\n')
    alternates = sorted(p.stem for p in (folder / "Assets.xcassets").glob("*.appiconset") if p.stem != "AppIcon")
    settings = configs(PRODUCT_NAME=product, PRODUCT_BUNDLE_IDENTIFIER=meta["id"],
                       INFOPLIST_FILE="App.plist", GENERATE_INFOPLIST_FILE="NO",
                       ASSETCATALOG_COMPILER_APPICON_NAME="AppIcon",
                       ASSETCATALOG_COMPILER_ALTERNATE_APPICON_NAMES=alternates,
                       IPHONEOS_DEPLOYMENT_TARGET=info["MinimumOSVersion"],
                       TARGETED_DEVICE_FAMILY=",".join(map(str, families)),
                       SDKROOT="iphoneos", ARCHS="arm64",
                       ALWAYS_SEARCH_USER_PATHS="NO", SKIP_INSTALL="NO", STRIP_INSTALLED_PRODUCT="NO",
                       CODE_SIGNING_ALLOWED="NO", ENABLE_USER_SCRIPT_SANDBOXING="NO")
    target = add("PBXNativeTarget", name="App", productName=product, productReference=app,
                 productType="com.apple.product-type.application", buildConfigurationList=settings,
                 buildPhases=[resources, copy], buildRules=[], dependencies=[])
    products = add("PBXGroup", name="Products", children=[app], sourceTree="<group>")
    group = add("PBXGroup", children=[assets, products], sourceTree="<group>")
    root = add("PBXProject", buildConfigurationList=configs(), developmentRegion="en",
               compatibilityVersion="Xcode 14.0", mainGroup=group, targets=[target],
               projectDirPath="", projectRoot="", productRefGroup=products)
    project = folder / "Device.xcodeproj"
    project.mkdir()
    (project / "project.pbxproj").write_bytes(plistlib.dumps(
        dict(archiveVersion="1", objectVersion="56", objects=objects, rootObject=root)))
    return project


def package_device(copied, symbols, work, dest, meta, icon, privacy):
    info = plistlib.loads((copied / "Info.plist").read_bytes())
    executable = info.get("CFBundleExecutable", "")
    check(isinstance(executable, str) and bool(executable)
          and executable == Path(executable).name and (copied / executable).is_file(),
          "unexpected device executable")
    check(re.fullmatch(r"[0-9]+\.[0-9]+", info["MinimumOSVersion"]), "invalid device version")
    check(not (copied / "Assets.car").exists() and "CFBundleIcons" not in info,
          "a prelinked icon would overwrite the archive icon")
    check(re.fullmatch(r"[A-Za-z0-9.-]+", meta["id"]), "invalid Apple bundle identifier")
    check(isinstance(plistlib.loads(privacy.read_bytes()), dict), "supply a privacy manifest")
    folder = work / "Package"
    files = folder / "Files"
    shutil.copytree(copied, files)
    (files / "Info.plist").unlink()
    # Xcode writes this key itself, from the project's TARGETED_DEVICE_FAMILY.
    families = info.pop("UIDeviceFamily")
    if 2 in families:
        info.setdefault("UISupportedInterfaceOrientations~ipad",
                        ["UIInterfaceOrientation" + v for v in
                         ("Portrait", "PortraitUpsideDown", "LandscapeLeft", "LandscapeRight")])
    (folder / "App.plist").write_bytes(plistlib.dumps(info))
    shutil.copyfile(privacy, files / "PrivacyInfo.xcprivacy")
    catalog = folder / "Assets.xcassets"
    icons = catalog / "AppIcon.appiconset"
    icons.mkdir(parents=True)
    shutil.copyfile(icon, icons / "Icon.png")
    image = run("sips", "-g", "pixelWidth", "-g", "pixelHeight", "-g", "hasAlpha",
                "-g", "format", icons / "Icon.png")
    check(all(row in image.splitlines() for row in ("  pixelWidth: 1024", "  pixelHeight: 1024",
                                                     "  hasAlpha: no", "  format: png")),
          "supply an opaque 1024 by 1024 PNG icon")
    header = {"info": {"author": "xcode", "version": 1}}
    (catalog / "Contents.json").write_bytes(release.encode(header))
    (icons / "Contents.json").write_bytes(release.encode(dict(header, images=[
        dict(filename="Icon.png", idiom="universal", platform="ios", size="1024x1024")])))
    project = archive_project(folder, info, meta, families)
    archive = dest / "App.xcarchive"
    subprocess.run(["xcodebuild", "-project", project, "-scheme", "App", "-configuration",
                    "Release", "-destination", "generic/platform=iOS", "-archivePath", archive,
                    "-derivedDataPath", work / "DerivedData", "-disableAutomaticPackageResolution",
                    "archive"], cwd=folder, stdout=sys.stderr, check=True)
    app = release.only(archive / "Products/Applications", "*.app")
    archived = plistlib.loads((app / "Info.plist").read_bytes()).get("UIDeviceFamily", [])
    check(set(archived) == set(families),
          f"Xcode archived UIDeviceFamily {archived} for an app linked with {families}")
    for name, blob in release.inventory(files).items():
        check(release.sha(app / name) == blob["sha256"], f"Xcode changed {name}")
    shutil.copytree(symbols, archive / "dSYMs" / (app.name + ".dSYM"))
    if meta.get("product") == "ios-repack":
        debug = release.only(work, "*.appex.dSYM")
        shutil.copytree(debug, archive / "dSYMs" / debug.name)
    check(release.apple_archive(archive, meta, signed=False) == (meta["native"], meta["plan"]),
          "device archive identity changed")


def activity_plan(app, work, kind):
    plan = work / "activity.plan"
    result = subprocess.run(["cargo", "run", "--locked", "--offline", "--quiet",
                             "-p", "contract", "--bin", "contract", "--", "build",
                             app / "app.contract", "--target", "ios", "--entry", kind, "-o", plan],
                            cwd=ROOT, stdout=sys.stderr)
    check(result.returncode == 0, "Fix the activity build errors before repacking.")
    record = json.loads((work / "activity.plan.admission.json").read_bytes())
    data = plan.read_bytes()
    check(record["role"] == "activity" and record["digest"] == release.digest(data),
          "Rebuild the activity plan and its admission record together.")
    check(record.get("text_template"),
          'Use plain text "…" in the activity component in app.contract or rebuild in full.')
    return data, record["text_template"]


def activity_bundles(archive, meta):
    app, binary, symbols, meta["plan"] = release.archive_files(archive, meta, signed=False)
    extension = release.only(app / "PlugIns", "*.appex")
    info = plistlib.loads((app / "Info.plist").read_bytes())
    check(info.get("NSSupportsLiveActivities") is True, "Enable Live Activities in the host app.")
    prefix = f"PlugIns/{extension.name}/"
    # Allow the one checked extension. The nested code and signing rules apply
    # to the contents of both bundles.
    entries = [name.removeprefix(prefix) for name in release.inventory(app)]
    release.require_simple_app(info, False, entries)
    check(not any(name.lower().endswith(".admission.json") for name in entries),
          "Keep private plan admission records outside both bundles.")
    release.nonempty(app / "Assets.car")
    check(isinstance(plistlib.loads((app / "PrivacyInfo.xcprivacy").read_bytes()), dict),
          "Supply the reviewed privacy manifest.")
    plugin = plistlib.loads((extension / "Info.plist").read_bytes())
    point = plugin.get("NSExtension") if isinstance(plugin, dict) else None
    check(isinstance(point, dict)
          and point.get("NSExtensionPointIdentifier") == "com.apple.widgetkit-extension",
          "Set NSExtensionPointIdentifier to com.apple.widgetkit-extension in the WidgetKit "
          "extension's NSExtension dictionary.")
    identifier = plugin["CFBundleIdentifier"]
    check(isinstance(identifier, str) and identifier.startswith(meta["id"] + ".")
          and re.fullmatch(r"[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)+", identifier)
          and plugin["CFBundlePackageType"] == "XPC!"
          and plugin["CFBundleVersion"] == meta["build"]
          and plugin["CFBundleShortVersionString"] == meta["version"],
          "Rebuild the WidgetKit extension with the app's bundle prefix, version and build.")
    executable = plugin["CFBundleExecutable"]
    check(isinstance(executable, str) and executable and Path(executable).name == executable,
          "Set CFBundleExecutable to the extension executable's file name.")
    release.nonempty(extension / executable)
    debug = release.only(archive / "dSYMs", "*.appex.dSYM")
    check(debug.name == extension.name + ".dSYM" and symbols.name == app.name + ".dSYM",
          "Supply the dSYM named for each bundle.")
    release.nonempty(debug / "Contents/Resources/DWARF" / executable)
    device = dict(meta, product="ios")
    for bundle, image, dsym, key in [(app, binary, symbols, "native"),
                                     (extension, extension / executable, debug, "extension_native")]:
        native = release.apple_native(bundle, image, device, signed=False)
        check(release.uuid(dsym) == native, f"Supply the matching dSYM for {bundle.name}.")
        meta[key] = native
    meta["extension"] = identifier
    return app, extension


def build_activity_archive(args, app, work, dest, meta, kind, data):
    copied, symbols = device_product(app, work, dest, meta)
    extension = release.only(copied / "PlugIns", "*.appex")
    sdk = run("xcrun", "--sdk", "iphoneos", "--show-sdk-version").strip()
    for bundle in (copied, extension):
        info = bundle / "Info.plist"
        values = plistlib.loads(info.read_bytes())
        if bundle == copied:
            values["NSSupportsLiveActivities"] = True
        else:
            values.update(CFBundleIdentifier=meta["id"] + ".widgets",
                          CFBundleShortVersionString=meta["version"], CFBundleVersion=meta["build"],
                          DTSDKName="iphoneos" + sdk, DTPlatformName="iphoneos",
                          CFBundleSupportedPlatforms=["iPhoneOS"])
        info.write_bytes(plistlib.dumps(values))
        path = bundle / "plans" / f"{kind}.plan"
        path.parent.mkdir(exist_ok=True)
        check(not path.exists(), f"Remove plans/{kind}.plan from the app's resources.")
        path.write_bytes(data)
    package_device(copied, symbols, work, dest, meta, args.icon, args.privacy)


def copy_activity_archive(args, dest, meta):
    source = args.archive or args.base
    check(not args.out.resolve().is_relative_to(source.resolve()), "Use an output outside the base.")
    check(not args.icon and not args.privacy, "Only --build-archive takes --icon and --privacy.")
    archive = dest / "App.xcarchive"
    if args.archive:
        check(args.compiler == meta["compiler"] and args.plan_sha256 and not args.expect,
              "Supply --compiler matching this checkout and --plan-sha256 from the release build.")
        files = release.inventory(source)
        shutil.copytree(source, archive, symlinks=True)
        check(release.inventory(archive) == files, "Archive changed during copy.")
        return None, args.plan_sha256

    check(args.expect and not args.compiler and not args.plan_sha256,
          "Use --base with its independently approved --expect digest.")
    previous = release.verify(source, args.expect)
    check(all(previous.get(k) == v for k, v in meta.items() if k != "source"),
          "The app, build or compiler changed. Make a new release archive.")
    shutil.copytree(source / archive.name, archive, symlinks=True)
    record = source / release.EXPRESSION_RECORD
    if record.is_file():
        shutil.copyfile(record, dest / record.name)
    check(release.inventory(dest) == previous["files"], "Archive changed during copy.")
    return previous, previous["plan"]


def ios_repack(args, app, work, dest, meta):
    archive = dest / "App.xcarchive"
    if args.build_archive:
        check(args.icon and args.privacy and not (args.expect or args.compiler or args.plan_sha256),
              "Use --build-archive with --icon and --privacy.")
    else:
        previous, plan = copy_activity_archive(args, dest, meta)

    def ignore(folder, names):
        return {name for name in names if release.exclude_source(app, Path(folder) / name)}

    snapshot = work / "source"
    shutil.copytree(app, snapshot, symlinks=True, ignore=ignore)
    inputs = release.inventory(snapshot)
    check(release.digest(release.encode(inputs)) == meta["source"], "App changed during copy.")
    manifest = snapshot / "app.json"
    config = json.loads(manifest.read_bytes())
    if "app" not in config:
        # Contract needs the worker's top-level identity under app in both builds.
        config["app"] = {"id": config["id"], "name": config["name"]}
        manifest.write_bytes(release.encode(config))
    activities = config.get("live_activities", [])
    check(isinstance(activities, list) and len(activities) == 1 and not config.get("widgets")
          and isinstance(activities[0], dict) and isinstance(activities[0].get("kind"), str),
          "Repacking needs exactly one Live Activity and no widgets. Build other apps in full.")
    kind = activities[0]["kind"]
    data, template = activity_plan(snapshot, work, kind)
    inputs["app.contract"] = template
    meta["inputs"] = release.digest(release.encode(inputs))
    meta["activity"] = release.digest(data)
    if args.build_archive:
        check(config.get("host", {}).get("ios", {}).get("widgetBundle"),
              "Set host.ios.widgetBundle to the Swift folder that renders the Live Activity.")
        build_activity_archive(args, snapshot, work, dest, meta, kind, data)
        previous, plan = None, meta["plan"]
    bundles = activity_bundles(archive, meta)
    check(meta["plan"] == plan, "Rebuild the archive with the approved app plan.")
    release.check_apple_declarations(archive, config, meta["product"])
    if previous:
        check(meta["inputs"] == previous["inputs"],
              "Release inputs changed beyond activity text. Make a new release archive.")
    for bundle in bundles:
        path = bundle / "plans" / f"{kind}.plan"
        check(path.is_file() and release.sha(path) == (previous or meta)["activity"],
              f"Build both bundles with the same plans/{kind}.plan from this app.")
        if previous:
            path.write_bytes(data)


def prepare(args):
    app = args.app.absolute()
    out = args.out.absolute()
    check(not out.resolve().is_relative_to(app.resolve()), "use an output outside the app")
    release.version_check(args.version, args.build_number)
    platform = args.kind.split("-")[0]
    identifier, label = release.identity(app, platform)
    check(args.rehearsal or args.kind == "ios-payload" or not identifier.startswith("com.example."),
          "example IDs require --rehearsal")
    source = release.source_files(app)
    meta = dict(id=identifier, name=label, version=args.version, build=args.build_number,
                platform=platform, product=args.kind,
                source=release.digest(release.encode(source)),
                rehearsal=args.rehearsal or args.kind == "ios-payload",
                compiler=run("git", "-C", ROOT, "rev-parse", "HEAD").strip())
    with release.publish(out) as dest, tempfile.TemporaryDirectory() as tmp:
        if args.kind == "android":
            android(app, Path(tmp), dest, meta, args.icon)
        elif args.kind == "ios":
            copied, symbols = device_product(app, Path(tmp), dest, meta)
            package_device(copied, symbols, Path(tmp), dest, meta, args.icon, args.privacy)
        elif args.kind == "ios-payload":
            ios_payload(app, Path(tmp), dest, meta)
        elif args.kind == "ios-repack":
            ios_repack(args, app, Path(tmp), dest, meta)
        else:
            check(re.fullmatch("[a-f0-9]{40}", args.compiler), "supply the archive compiler revision")
            meta["compiler"] = args.compiler
            release.inventory(args.archive)
            archive = dest / "App.xcarchive"
            shutil.copytree(args.archive, archive)
            meta["native"], meta["plan"] = release.apple_archive(archive, meta)
            check(meta["plan"] == args.plan_sha256, "archive differs from approved plan")
        release.check_unchanged(app, source)
        approval = release.seal(dest, meta)
    print(json.dumps({"expect": approval, "input": str(out), **meta}, sort_keys=True))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    subs = parser.add_subparsers(dest="kind", required=True)
    for kind in ("android", "ios", "ios-archive", "ios-payload", "ios-repack"):
        sub = subs.add_parser(kind)
        sub.add_argument("app", type=Path)
        sub.add_argument("--version", required=True)
        sub.add_argument("--build-number", required=True)
        sub.add_argument("--out", required=True, type=Path)
        sub.add_argument("--rehearsal", action="store_true")
        if kind == "android":
            sub.add_argument("--icon", type=Path)
        if kind == "ios":
            sub.add_argument("--icon", required=True, type=Path)
            sub.add_argument("--privacy", required=True, type=Path)
        if kind == "ios-archive":
            sub.add_argument("--archive", type=Path, required=True)
            sub.add_argument("--compiler", required=True)
            sub.add_argument("--plan-sha256", required=True)
        if kind == "ios-repack":
            origin = sub.add_mutually_exclusive_group(required=True)
            origin.add_argument("--build-archive", action="store_true")
            sub.add_argument("--icon", type=Path)
            sub.add_argument("--privacy", type=Path)
            origin.add_argument("--archive", type=Path)
            origin.add_argument("--base", type=Path)
            sub.add_argument("--compiler")
            sub.add_argument("--plan-sha256")
            sub.add_argument("--expect")
    try:
        prepare(parser.parse_args())
    except (OSError, KeyError, ValueError, subprocess.CalledProcessError) as error:
        sys.exit(f"Worker stopped: {error}")
