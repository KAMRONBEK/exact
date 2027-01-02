"""What Android libraries bring into a Play bundle. mobile_products.py runs these tests."""
import json
from unittest.mock import patch
from zipfile import ZipFile

import mobile_release as release
import mobile_worker as worker


class AndroidLibraries:
    def test_play_links_the_tv_banner_beside_the_distribution_icon(self):
        _, meta = self.prepared("android")
        raw = self.root / "raw"
        raw.mkdir()
        icon = self.root / "icon.png"
        icon.write_bytes(b"distribution")
        banner = raw / "banner.zip"
        banner.touch()
        (raw / "AndroidManifest.xml").write_text(
            '<manifest xmlns:android="http://schemas.android.com/apk/res/android">'
            '<application android:banner="@drawable/exact_tv_banner"/></manifest>')
        with patch.object(release, "require", return_value=str(self.root)), \
                patch.object(worker, "latest", return_value=self.root), \
                patch.object(worker, "run") as run, patch.object(worker, "write_module"):
            worker.module(raw, self.root, self.root, meta, icon)
        link = run.call_args.args
        self.assertIn(banner, link)
        self.assertIn(self.root / "compiled.zip", link)
        app = worker.XML.parse(self.root / "AndroidManifest.xml").find("application")
        self.assertEqual(app.get(worker.ANDROID + "banner"), "@drawable/exact_tv_banner")
        self.assertEqual(app.get(worker.ANDROID + "icon"), "@drawable/app_icon")

    def test_play_keeps_the_services_of_libraries(self):
        root, meta = self.prepared("android")
        raw = self.root / "raw"
        for name, data in [("META-INF/services/example.Probe", b"example.Provider\n"), (release.LIB, b"host"),
                           ("dex/classes.dex", b"dex"), ("unstripped/libexact_android.so", b"host-debug"),
                           (release.debug_path(release.LIB), b"host-debug-metadata")]:
            (raw / name).parent.mkdir(parents=True, exist_ok=True)
            (raw / name).write_bytes(data)
        proto = self.root / "resources.apk"
        with ZipFile(proto, "w") as z:
            for name, data in [("AndroidManifest.xml", b"manifest"), ("resources.pb", b"resources"),
                               ("assets/app.plan", b"plan"), ("assets/ExactModules.json", b"release")]:
                z.writestr(name, data)

        def elf(data, symbols):
            return "b" * 40, release.digest(data.removesuffix(b"-debug"))

        service = "root/META-INF/services/example.Probe"
        with patch.object(release, "elf", elf), patch.object(release, "check_debug_metadata"):
            worker.write_module(raw, proto, root, meta)
            self.preview(root, meta)
            with ZipFile(root / "base.zip") as z:
                complete = {n: z.read(n) for n in z.namelist()}
            self.assertEqual(complete[service], b"example.Provider\n")
            signed = self.root / "app.aab"
            for change in [{}, {service: None}, {service: b"example.Other\n"}, {service + "2": b"example.Two\n"},
                           {"lib/x86_64/libother.so": b"other"}]:
                with ZipFile(signed, "w") as z:
                    for name, data in (complete | change).items():
                        if data is not None:
                            z.writestr("base/" + name, data)
                if change:
                    with self.assertRaisesRegex(ValueError, "bundle"):
                        release.android_payload(root / "base.zip", signed)
                else:
                    release.android_payload(root / "base.zip", signed)
            for suffix in ["/Other", ".1Bad", "..Other"]:
                with self.assertRaisesRegex(ValueError, "unexpected base module entry"):
                    self.preview_module(root, meta, complete | {service + suffix: b"other"})
            for name in [service, "assets/ExactKeep.json"]:
                unbound = {k: v for k, v in complete.items() if k not in (service, "assets/ExactModules.json")}
                with self.assertRaisesRegex(ValueError, "ExactModules.json"):
                    self.preview_module(root, meta, unbound | {name: b"unbound"})

    def test_play_links_the_sounds_of_channels_and_the_widgets(self):
        raw = self.root / "raw"
        raw.mkdir()
        (raw / "AndroidManifest.xml").write_text("<manifest><application/></manifest>")
        meta = {"id": "test.sounds", "build": "1", "version": "1.0", "name": "Sounds"}
        sounds = raw / "sounds.zip"
        for expected in ([], [sounds], [sounds, raw / "widgets.zip"]):
            for path in expected:
                path.write_bytes(b"compiled")
            with patch.dict("os.environ", ANDROID_HOME=str(self.root)), patch.object(worker, "latest", lambda path: path), \
                    patch.object(worker, "write_module"), patch.object(worker, "run") as run:
                worker.module(raw, self.root, self.root, meta, None)
            self.assertEqual([arg for arg in run.call_args.args if str(arg).endswith(".zip")], expected)

    def test_play_links_the_resources_of_libraries_with_the_ids_of_their_code(self):
        raw = self.root / "raw"
        raw.mkdir()
        (raw / "AndroidManifest.xml").write_text("<manifest><application/></manifest>")
        meta = {"id": "test.resources", "build": "1", "version": "1.0", "name": "Resources"}
        ids, modules, kotlin = (raw / name for name in ("resource-ids.txt", "resources.zip", "kotlin-resources.zip"))
        icon = self.root / "icon.png"
        icon.write_bytes(b"distribution")
        fixed = ["--stable-ids", ids]
        overlay = ["--auto-add-overlay", kotlin]
        for files, distribution_icon, expected in [
            ((), None, []),
            ((modules,), None, [*fixed, modules]),
            ((kotlin,), None, [*fixed, *overlay]),
            ((modules, kotlin), None, [*fixed, modules, *overlay]),
            ((modules, kotlin), icon, [self.root / "compiled.zip", *fixed, modules, *overlay]),
        ]:
            for path in (ids, modules, kotlin):
                path.unlink(missing_ok=True)
            for path in (*files, ids) if files else ():
                path.touch()
            with self.subTest(files=files, icon=distribution_icon), patch.dict("os.environ", ANDROID_HOME=str(self.root)), \
                    patch.object(worker, "latest", lambda path: path), \
                    patch.object(worker, "write_module"), patch.object(worker, "run") as run:
                worker.module(raw, self.root, self.root, meta, distribution_icon)
                link = list(run.call_args.args)
                self.assertEqual(link[link.index("-o") + 2:], expected)

    def test_play_carries_the_library_of_an_app_with_a_home_screen_widget(self):
        plan = "assets/widgets/61.plan"
        config = json.loads((self.app / "app.json").read_bytes())

        def declare(families, kind="a"):
            config["widgets"] = [{"kind": kind, "families": families}]
            (self.app / "app.json").write_text(json.dumps(config))
            self.source = release.source_id(self.app)
            return self.source

        declare(["systemSmall"])
        root, meta = self.prepared("android")
        raw = self.root / "raw"
        for name, data in [(release.LIB, b"host"), (release.WIDGET, b"widget"), ("dex/classes.dex", b"dex"),
                           (plan, b"widget plan"),
                           ("unstripped/libexact_android.so", b"host-debug"),
                           ("unstripped/libexact_widget.so", b"widget-debug"),
                           (release.debug_path(release.LIB), b"host-debug-metadata"),
                           (release.debug_path(release.WIDGET), b"widget-debug-metadata")]:
            (raw / name).parent.mkdir(parents=True, exist_ok=True)
            (raw / name).write_bytes(data)
        proto = self.root / "resources.apk"
        with ZipFile(proto, "w") as z:
            for name, data in [("AndroidManifest.xml", b"manifest"), ("resources.pb", b"resources"),
                               ("assets/app.plan", b"plan"), (plan, b"widget plan")]:
                z.writestr(name, data)

        def elf(data, _symbols):
            code = data.removesuffix(b"-debug")
            return ("b" * 40 if code == b"host" else "c" * 40, release.digest(code))

        with patch.object(release, "elf", elf), patch.object(release, "check_debug_metadata"):
            worker.write_module(raw, proto, root, meta)
            self.assertEqual((root / release.symbol_path(release.WIDGET)).read_bytes(), b"widget-debug")
            self.assertEqual((root / release.debug_path(release.WIDGET)).read_bytes(), b"widget-debug-metadata")
            self.assertEqual(self.preview(root, meta)["widgets"], "c" * 40)
            with ZipFile(root / "base.zip") as z:
                complete = {n: z.read(n) for n in z.namelist()}
            for missing, reason in [(release.WIDGET, "lacks lib/arm64-v8a/libexact_widget.so"),
                                    (plan, "unexpected base module entry lib/arm64-v8a/libexact_widget.so")]:
                with self.subTest(missing=missing), self.assertRaisesRegex(ValueError, reason):
                    self.preview_module(root, meta, {k: v for k, v in complete.items() if k != missing})
            without = {k: v for k, v in meta.items() if k != "widgets"}
            with self.assertRaisesRegex(ValueError, "worker metadata"):
                self.preview(root, without)
            # An app without a widget for the home screen has neither the claim nor the library.
            for name in (release.WIDGET, release.debug_path(release.WIDGET)):
                path = root / (release.symbol_path(name) if name == release.WIDGET else name)
                path.unlink()
            for families in (["accessoryCircular"], []):
                source = declare(families)
                with self.subTest(families=families), self.assertRaisesRegex(ValueError, "worker metadata"):
                    self.preview(root, meta | {"source": source})
                with self.assertRaisesRegex(ValueError, "unexpected base module entry lib/arm64-v8a/libexact_widget.so"):
                    self.preview_module(root, without | {"source": source},
                                        {k: v for k, v in complete.items() if k != plan})
                bare = {k: v for k, v in complete.items() if k not in (plan, release.WIDGET)}
                self.assertNotIn("widgets", self.preview_module(root, without | {"source": source}, bare))

    def test_an_apk_with_signed_updates_has_no_widget_library(self):
        (self.app / "app.json").write_text(json.dumps({"widgets": [{"families": ["systemSmall"]}]}))
        self.assertTrue(release.android_widgets(self.app))
        for target, widgets in [("android-arm64", False), ("ios-arm64", True)]:
            (self.app / "delivery.json").write_text(json.dumps({"target": target}))
            self.assertEqual(release.android_widgets(self.app), widgets)

    def test_play_takes_only_the_files_of_the_selected_libraries(self):
        root, meta = self.prepared("android")
        raw = self.root / "raw"
        library = "lib/arm64-v8a/librender.so"
        style = "assets/map/style.json"
        files = {"librender.so": release.digest(b"render"), style: release.digest(b"style")}
        keep = json.dumps(["digest", [], [], files]).encode()
        for name, data in [(release.LIB, b"host"), (library, b"render"), ("dex/classes.dex", b"dex"),
                           ("unstripped/libexact_android.so", b"host-debug"),
                           (release.debug_path(release.LIB), b"host-debug-metadata")]:
            (raw / name).parent.mkdir(parents=True, exist_ok=True)
            (raw / name).write_bytes(data)
        proto = self.root / "resources.apk"
        with ZipFile(proto, "w") as z:
            for name, data in [("AndroidManifest.xml", b"manifest"), ("resources.pb", b"resources"),
                               ("assets/app.plan", b"plan"), ("assets/ExactModules.json", b"release"),
                               ("assets/ExactKeep.json", keep), (style, b"style")]:
                z.writestr(name, data)

        def elf(data, symbols):
            return "b" * 40, release.digest(data.removesuffix(b"-debug"))

        with patch.object(release, "elf", elf), patch.object(release, "check_debug_metadata"):
            worker.write_module(raw, proto, root, meta)
            self.preview(root, meta)
            with ZipFile(root / "base.zip") as z:
                complete = {n: z.read(n) for n in z.namelist()}
            self.assertEqual(complete[library], b"render")
            for change in [{"assets/unlisted": b"other"}, {library: b"other"}, {library: None}, {library + "2": b"other"},
                           {"lib/arm64-v8a/libother.so": b"other"}, {"lib/x86_64/librender.so": b"render"},
                           {style: b"other"}, {style: None}, {"assets/ExactKeep.json": b'["digest", [], []]'}]:
                changed = {n: data for n, data in (complete | change).items() if data is not None}
                with self.subTest(change=change), self.assertRaisesRegex(
                        ValueError, "is not the file of the selected Android library|unexpected base module entry"):
                    self.preview_module(root, meta, changed)

    def test_play_checks_kotlin_files_and_service_classes(self):
        import struct

        # Minimal DEX tables mapping each class definition to its descriptor.
        def dex(classes):
            n = len(classes)
            data = bytearray(112 + 40 * n)
            data[:8] = b"dex\n039\0"
            struct.pack_into("<4I", data, 56, n, 112, n, 112 + 4 * n)
            struct.pack_into("<2I", data, 96, n, 112 + 8 * n)
            for i, name in enumerate(classes):
                struct.pack_into("<I", data, 112 + 4 * i, len(data))
                struct.pack_into("<I", data, 112 + 4 * (n + i), i)
                struct.pack_into("<I", data, 112 + 8 * n + 32 * i, i)
                data.extend(bytes([len(name) + 2]) + b"L" + name.replace(".", "/").encode() + b";\0")
            struct.pack_into("<3I", data, 32, len(data), 112, 0x12345678)
            return bytes(data)

        root, meta = self.prepared("android")
        symbols = root / release.symbol_path(release.LIB)
        symbols.parent.mkdir(parents=True)
        symbols.write_bytes(b"symbols")
        asset = "assets/map/style.json"
        lib = "lib/arm64-v8a/librender.so"
        service = release.SERVICES + "sdk.Probe"
        receipt = {"assets": {asset: release.digest(b"style")},
                   "natives": {"librender.so": release.digest(b"render")},
                   "service_order": "module-first", "services": {"sdk.Probe": ["sdk.Provider"]}}
        classes = ["ExactAppEntry", "sdk.Probe", "sdk.Provider"]
        base = {"assets/app.plan": b"plan", "manifest/AndroidManifest.xml": b"manifest",
                "resources.pb": b"resources", release.LIB: b"host"}
        entries = base | {"dex/classes.dex": dex(classes), release.KOTLIN: json.dumps(receipt),
                          asset: b"style", lib: b"render", service: b"sdk.Provider\n"}
        with patch.object(release, "elf", return_value=(meta["native"], "code")):
            self.preview_module(root, meta, entries)
            self.preview_module(root, meta, entries | {"dex/classes.dex": dex(classes[1:])})
            bridge = ["exact.app.JniBridge", *classes[1:]]
            with self.assertRaisesRegex(ValueError, "ExactAppEntry"):
                self.preview_module(root, meta, entries | {"dex/classes.dex": dex(bridge)})
            for change in [{"assets/unlisted": b"extra"}, {release.KOTLIN: json.dumps(receipt | {"assets": {}})}]:
                with self.subTest(change=change), self.assertRaisesRegex(ValueError, "unexpected base module entry"):
                    self.preview_module(root, meta, entries | change)
            for change in [{asset: b"other"}, {lib: b"other"}, {service: b"sdk.Other\n"},
                           {service: b"sdk.Provider\nsdk.Provider\n"}, {"dex/classes.dex": dex(classes[::2])},
                           {"dex/classes.dex": dex(classes[:-1])}, {"assets/ExactKotlinAars.json": "{}"}]:
                with self.subTest(change=change), self.assertRaises(ValueError):
                    self.preview_module(root, meta, entries | change)

            module = b'{"target":"android"}'
            prefix = "exact.android.app.ExactModuleRelease_"
            original = prefix + release.digest(module + b"\0\0components\0" + bytes([1] * 32))
            no_components = prefix + release.digest(module + b"\0")
            modules = base | {"assets/ExactModules.json": module,
                              "dex/classes.dex": dex(["ExactAppEntry", original])}
            legacy = {release.KOTLIN: json.dumps({"components": "02" * 32})}
            with self.subTest(components="modules only"):
                self.preview_module(root, meta, modules)
            with self.subTest(components="Kotlin only"):
                plain = {"dex/classes.dex": dex(["ExactAppEntry", no_components])}
                self.preview_module(root, meta, modules | legacy | plain)
            with self.subTest(components="both"), self.assertRaisesRegex(
                    ValueError, r"module_components.*older.*rebuild.*python3 .*mobile_worker\.py android"):
                self.preview_module(root, meta, modules | legacy)
            with self.subTest(files="modules only"), self.assertRaisesRegex(ValueError, "case conflict"):
                files = dict.fromkeys(["librender.so", "libRender.so"], release.digest(b"render"))
                keep = json.dumps(["digest", [], [], files]).encode()
                marker = release.digest(module + b"\0\0consumer\0" + keep)
                self.preview_module(root, meta, modules | {
                    "assets/ExactKeep.json": keep, lib: b"render", "lib/arm64-v8a/libRender.so": b"render",
                    "dex/classes.dex": dex(["exact.android.app.ExactConsumerRelease_" + marker]),
                })

            keep = b'["digest",["sdk.Required"],[]]'
            receipt["module_components"] = [1] * 32
            marker = release.digest(module + b"\0\0components\0" + bytes([1] * 32)
                                    + b'\0services\0{"sdk.Probe":["sdk.First"]}\0consumer\0' + keep)
            mixed = entries | {"assets/ExactModules.json": module, service: b"sdk.First\nsdk.Provider\n",
                               "assets/ExactKeep.json": keep, "assets/ExactKotlinAars.json": json.dumps(receipt),
                               "dex/classes2.dex": dex(["sdk.First", "sdk.Required",
                                                       "exact.android.app.ExactConsumerRelease_" + marker])}
            self.preview_module(root, meta, mixed)
            gap = mixed.copy()
            gap["dex/classes3.dex"] = gap.pop("dex/classes2.dex")
            with self.assertRaisesRegex(ValueError, "contiguous"):
                self.preview_module(root, meta, gap)
            for name, path, data in [("assets/map/Style.json", "assets/map/Style.json", b"style"),
                                     ("libRender.so", "lib/arm64-v8a/libRender.so", b"render")]:
                keep_files = json.dumps(["digest", [], [], {name: release.digest(data)}])
                conflict = {path: data, "assets/ExactKeep.json": keep_files}
                with self.subTest(name=name), self.assertRaisesRegex(ValueError, "case conflict"):
                    self.preview_module(root, meta, mixed | conflict)
            with self.assertRaisesRegex(ValueError, "unexpected providers"):
                self.preview_module(root, meta, mixed | {service: b"sdk.Provider\nsdk.First\n"})
            for order in [{}, {"service_order": "unknown"}]:
                changed = {k: v for k, v in receipt.items() if k != "service_order"} | order
                with self.subTest(order=order), self.assertRaisesRegex(ValueError, "invalid service order"):
                    self.preview_module(root, meta, mixed | {release.KOTLIN: json.dumps(changed)})
            for byte in [True, 1.0, -1, 256]:
                changed = receipt | {"module_components": [byte] * 32}
                with self.subTest(byte=byte), self.assertRaisesRegex(ValueError, "invalid module component digest"):
                    self.preview_module(root, meta, mixed | {release.KOTLIN: json.dumps(changed)})
            for name in ["assets/app.plan", "assets/App.PLAN", "assets/app_assets/icon.png",
                         "assets/widgets/today.plan", "assets/game.shaders", "assets/map/Style.json"]:
                data = entries.get(name, b"style")
                changed = receipt | {"assets": receipt["assets"] | {name: release.digest(data)}}
                with self.subTest(name=name), self.assertRaisesRegex(ValueError, "ExactKotlinAars"):
                    self.preview_module(root, meta, mixed | {name: data, release.KOTLIN: json.dumps(changed)})
            for change in [{"assets": {asset: 123}}, {"natives": {"librender.so": 123}}, {"components": 123}]:
                with self.subTest(change=change), self.assertRaisesRegex(ValueError, "ExactKotlinAars"):
                    self.preview_module(root, meta, mixed | {release.KOTLIN: json.dumps(receipt | change)})
            for change in [{"assets/ExactModules.json": b"other"}, {service: b"sdk.Provider\n"},
                           {"assets/ExactKeep.json": b'["digest",[],[]]'}]:
                with self.assertRaisesRegex(ValueError, "provider DEX"):
                    self.preview_module(root, meta, mixed | change)

    def test_play_shows_link_errors_only_for_aapt2(self):
        with patch.object(release.subprocess, "run", return_value=release.subprocess.CompletedProcess(
                [], 1, b"", b"missing drawable/banner")):
            with self.assertRaisesRegex(ValueError, "missing drawable/banner"):
                release.run("/sdk/aapt2", "link")
            with self.assertRaises(ValueError) as error:
                release.run("signer", "sign")
            self.assertNotIn("missing drawable", str(error.exception))
