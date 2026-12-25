"""Android debug metadata checks; integrated into mobile_products.py."""
from io import BytesIO
import json
import os
import re
from pathlib import Path
import shutil
import struct
import sys
import unittest
from zipfile import ZipFile
from unittest.mock import patch

import mobile_release as release
import mobile_worker as worker


class AndroidDebugMetadata:
    def test_android_debug_metadata_uses_one_approved_path_per_library(self):
        root, _ = self.prepared("android")
        for world, updates in ((None, False), ("plant-life", False), (None, True), ("plant-life", True)):
            with self.subTest(world=world, updates=updates):
                libraries = release.android_libraries(world, updates)
                expected = {}
                for lib in libraries.values():
                    symbol = root / release.symbol_path(lib)
                    debug = root / release.debug_path(lib)
                    for path in (symbol, debug):
                        path.parent.mkdir(parents=True, exist_ok=True)
                        path.write_bytes(lib.encode() + (b"-debug" if path == debug else b"-full"))
                    expected["com.android.tools.build.debugsymbols/" + lib.removeprefix("lib/") + ".dbg"] = release.debug_path(lib)
                # Existing approved inputs without debug-only metadata remain usable.
                self.assertEqual(release.android_debug_files(root, libraries, set()), {})
                with patch.object(release, "check_debug_metadata") as verify:
                    self.assertEqual(release.android_debug_files(root, libraries, set(expected.values())), expected)
                    self.assertEqual(verify.call_count, len(libraries))
                if len(expected) > 1:
                    incomplete = set(expected.values()) - {next(iter(expected.values()))}
                    with self.assertRaisesRegex(ValueError, "missing native debug metadata"):
                        release.android_debug_files(root, libraries, incomplete)

    def test_android_debug_metadata_matches_functions_and_line_tables(self):
        identity = "b" * 40
        # objcopy may change string offsets and section indexes, not symbols.
        def function(offset, index, address):
            return struct.pack("<IBBHQQ", offset, 2, 0, index, address, 4)
        full = {b".text": b"code", b".debug_line": b"line", b".debug_str": b"source",
                b".symtab": function(1, 6, 0x1000), b".strtab": b"\0example\0"}
        debug = {**full, b".symtab": function(3, 5, 0x1000), b".strtab": b"\0x\0example\0"}
        del debug[b".text"]
        with patch.object(release, "elf_sections", side_effect=[(identity, full), (identity, debug)]):
            release.check_debug_metadata(b"full", b"debug")
        for reported, sections in [
                ("c" * 40, debug),
                (identity, {**debug, b".text": b"code"}),
                (identity, {**debug, b".symtab": b""}),
                (identity, {**debug, b".debug_line": b"another line"}),
                (identity, {**debug, b".debug_str": b"other source"}),
                (identity, {**debug, b".symtab": function(3, 5, 0x1004)}),
                (identity, {**debug, b".strtab": b"\0x\0unknown\0"})]:
            with self.subTest(metadata=sections), patch.object(
                    release, "elf_sections", side_effect=[(identity, full), (reported, sections)]):
                with self.assertRaisesRegex(ValueError, "native debug metadata mismatch"):
                    release.check_debug_metadata(b"full", b"debug")


    @unittest.skipUnless(os.getenv("ANDROID_HOME") and os.getenv("EXACT_BUNDLETOOL"),
                         "needs Android SDK and pinned bundletool")
    def test_play_bundle_debug_metadata_stays_out_of_device_apks(self):
        sdk = Path(os.environ["ANDROID_HOME"])
        def newest(folder):
            versions = (path for path in folder.iterdir() if path.is_dir() and re.match(r"[0-9]", path.name))
            return max(versions, key=lambda path: tuple(map(int, re.findall(r"[0-9]+", path.name))))

        build_tools = newest(sdk / "build-tools")
        ndk = newest(sdk / "ndk")
        host = "darwin-x86_64" if sys.platform == "darwin" else "linux-x86_64"
        tools = ndk / "toolchains/llvm/prebuilt" / host / "bin"
        framework = sdk / "platforms/android-36/android.jar"
        root = self.root
        raw = root / "raw"
        legacy = root / "legacy"
        prepared, meta = self.prepared("android")
        run = release.run
        meta["rehearsal"] = True
        for folder in (raw / "lib/arm64-v8a", raw / "debug/arm64-v8a", raw / "unstripped",
                       raw / "dex", root / "classes", root / "res/values", root / "assets"):
            folder.mkdir(parents=True)
        source = root / "fixture.c"
        source.write_text("int example_sum(int a, int b) { return a + b; }\n")
        full = raw / "unstripped/libexact_android.so"
        stripped = raw / release.LIB
        debug = raw / release.debug_path(release.LIB)
        run(tools / "aarch64-linux-android29-clang", "-shared", "-fpic", "-g",
            "-Wl,--build-id=sha1", "-Wl,-z,max-page-size=16384", source, "-o", full)
        run(tools / "llvm-objcopy", "--only-keep-debug", full, debug)
        run(tools / "llvm-strip", "--strip-all", "-o", stripped, full)
        java = root / "Fixture.java"
        java.write_text("package dev.exact.shop; public class Fixture extends android.app.Activity {}\n")
        run("javac", "-source", "8", "-target", "8", "-classpath", framework, "-d", root / "classes", java)
        run(build_tools / "d8", "--lib", framework, "--min-api", "29", "--release", "--output",
            raw / "dex", root / "classes/dev/exact/shop/Fixture.class")
        manifest = root / "AndroidManifest.xml"
        manifest.write_text(self.android_xml(29))
        (root / "res/values/fixture.xml").write_text('<resources><color name="fixture_color">#333366</color></resources>')
        (root / "assets/app.plan").write_bytes(b"fixture plan")
        run(build_tools / "aapt2", "compile", "--dir", root / "res", "-o", root / "compiled.zip")
        proto = root / "resources.apk"
        run(build_tools / "aapt2", "link", "--proto-format", "-I", framework, "--manifest", manifest,
            "-A", root / "assets", root / "compiled.zip", "-o", proto)
        (raw / "unstripped/mapping.txt").write_text("# mapping fixture\n")
        worker.write_module(raw, proto, prepared, meta)
        approval = release.seal(prepared, meta)
        legacy.mkdir()
        shutil.copy2(prepared / "base.zip", legacy / "base.zip")
        shutil.copytree(prepared / "symbols", legacy / "symbols")
        old_approval = release.seal(legacy, meta)
        store = root / "fixture.p12"
        bundletool = os.environ["EXACT_BUNDLETOOL"]
        env = {key: os.environ[key] for key in ("PATH", "HOME", "JAVA_HOME") if key in os.environ}
        env.update(EXACT_BUNDLETOOL=bundletool, EXACT_STORE_KEYSTORE=str(store),
                   EXACT_STORE_ALIAS="fixture", EXACT_STORE_PASSWORD="fixture-only")
        with patch.dict(os.environ, env, clear=True), patch.object(Path, "cwd", return_value=self.app):
            run("keytool", "-genkeypair", "-alias", "fixture", "-keystore", store,
                "-storepass:env", "EXACT_STORE_PASSWORD", "-keyalg", "RSA", "-dname", "CN=Fixture")
            os.environ["EXACT_STORE_CERT_SHA256"] = release.digest(run(
                "keytool", "-exportcert", "-alias", "fixture", "-keystore", store,
                "-storepass:env", "EXACT_STORE_PASSWORD", binary=True))
            for folder, expect, out in [(legacy, old_approval, root / "old"), (prepared, approval, root / "new")]:
                release.main("android", str(folder), expect, str(out), "1.0", "1", "export")
        metadata = "BUNDLE-METADATA/com.android.tools.build.debugsymbols/arm64-v8a/libexact_android.so.dbg"
        mapping = "BUNDLE-METADATA/com.android.tools.build.obfuscation/proguard.map"
        with ZipFile(root / "new/app.aab") as new, ZipFile(root / "old/app.aab") as old:
            self.assertNotIn(metadata, old.namelist())
            self.assertEqual(new.read(metadata), debug.read_bytes())
            self.assertEqual(new.read(mapping), (raw / "unstripped/mapping.txt").read_bytes())
            self.assertEqual(old.read("base/" + release.LIB), new.read("base/" + release.LIB))
        with ZipFile(root / "new/symbols.zip") as archive:
            self.assertEqual(archive.read(release.LIB.removeprefix("lib/")), full.read_bytes())
        spec = root / "device.json"
        spec.write_text(json.dumps({"supportedAbis": ["arm64-v8a"], "sdkVersion": 36,
                                    "screenDensity": 450, "supportedLocales": ["en-US"]}))
        def splits(name):
            output = root / (name + ".apks")
            run("java", "-jar", bundletool, "build-apks", f"--bundle={root / name / 'app.aab'}",
                f"--output={output}", f"--device-spec={spec}", f"--ks={store}",
                "--ks-key-alias=fixture", "--ks-pass=pass:fixture-only")
            found = False
            sizes = {}
            with ZipFile(output) as apks:
                for member in apks.namelist():
                    if not member.endswith(".apk"):
                        continue
                    payload = apks.read(member)
                    sizes[member] = len(payload)
                    with ZipFile(BytesIO(payload)) as apk:
                        self.assertFalse(any("BUNDLE-METADATA/" in path or path.endswith((".dbg", ".sym", "proguard.map"))
                                             for path in apk.namelist()))
                        if release.LIB in apk.namelist():
                            self.assertEqual(apk.read(release.LIB), stripped.read_bytes())
                            found = True
            self.assertTrue(found)
            return sizes

        self.assertEqual(splits("new"), splits("old"))
