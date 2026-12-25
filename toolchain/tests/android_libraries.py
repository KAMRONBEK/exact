"""What Android libraries bring into a Play bundle. mobile_products.py runs these tests."""
import json
from unittest.mock import patch
from zipfile import ZipFile

import mobile_release as release
import mobile_worker as worker


class AndroidLibraries:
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

    def test_play_takes_only_the_approved_native_libraries(self):
        root, meta = self.prepared("android")
        raw = self.root / "raw"
        library = "lib/arm64-v8a/librender.so"
        keep = json.dumps(["digest", [], [], {"librender.so": release.digest(b"render")}]).encode()
        for name, data in [(release.LIB, b"host"), (library, b"render"), ("dex/classes.dex", b"dex"),
                           ("unstripped/libexact_android.so", b"host-debug"),
                           (release.debug_path(release.LIB), b"host-debug-metadata")]:
            (raw / name).parent.mkdir(parents=True, exist_ok=True)
            (raw / name).write_bytes(data)
        proto = self.root / "resources.apk"
        with ZipFile(proto, "w") as z:
            for name, data in [("AndroidManifest.xml", b"manifest"), ("resources.pb", b"resources"),
                               ("assets/app.plan", b"plan"), ("assets/ExactModules.json", b"release"),
                               ("assets/ExactKeep.json", keep)]:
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
                           {"assets/ExactKeep.json": b'["digest", [], []]'}]:
                changed = {n: data for n, data in (complete | change).items() if data is not None}
                with self.subTest(change=change), self.assertRaisesRegex(
                        ValueError, "is not the approved native library|unexpected base module entry"):
                    self.preview_module(root, meta, changed)
