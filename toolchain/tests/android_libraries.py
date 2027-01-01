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
            for change in [{library: b"other"}, {library: None}, {library + "2": b"other"},
                           {"lib/arm64-v8a/libother.so": b"other"}, {"lib/x86_64/librender.so": b"render"},
                           {style: b"other"}, {style: None}, {"assets/ExactKeep.json": b'["digest", [], []]'}]:
                changed = {n: data for n, data in (complete | change).items() if data is not None}
                with self.subTest(change=change), self.assertRaisesRegex(
                        ValueError, "is not the file of the selected Android library|unexpected base module entry"):
                    self.preview_module(root, meta, changed)
