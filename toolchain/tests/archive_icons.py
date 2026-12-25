"""Icon inputs for the iOS worker and its Xcode target. mobile_products.py runs these tests."""
from pathlib import Path
import plistlib
from types import SimpleNamespace
from unittest.mock import patch

import mobile_worker as worker


class ArchiveIcons:
    def test_apple_worker_builds_from_the_checkout_and_leaves_archive_icons_to_xcode(self):
        # A job can start outside the checkout with a different default Rust.
        with patch("mobile_worker.subprocess.run") as invocation:
            invocation.return_value = SimpleNamespace(returncode=1, stdout=b"")
            with self.assertRaisesRegex(ValueError, "device host"):
                worker.ios_payload(self.app, self.root, self.root, {"product": "ios-payload"})
            self.assertEqual(invocation.call_args.kwargs["cwd"], worker.ROOT)
            self.assertIn(self.app / "app.contract", invocation.call_args.args[0])
            self.assertEqual(invocation.call_args.kwargs["env"].get("EXACT_DEVICE_ICON_OWNER"), "linker")
            with self.assertRaisesRegex(ValueError, "device host"):
                worker.device_product(self.app, self.root, self.root, {"product": "ios"})
            env = invocation.call_args.kwargs["env"]
            self.assertEqual(env["EXACT_DEVICE_ICON_OWNER"], "xcode")
            self.assertEqual(Path(env["EXACT_DEVICE_ICON_CATALOG"]), self.root / "Package/Assets.xcassets")

    def test_device_archive_project_uses_product_executable_and_app_scheme(self):
        info = {"CFBundleExecutable": "Plant Life", "MinimumOSVersion": "17.0"}
        meta = {"id": "org.example.plant-life"}
        for name in ("Alt", "AppIcon"):
            (self.root / "Assets.xcassets" / f"{name}.appiconset").mkdir(parents=True)
        project = worker.archive_project(self.root, info, meta)
        pbx = plistlib.loads((project / "project.pbxproj").read_bytes())
        objects = pbx["objects"].values()
        file_ref = next(o for o in objects if o.get("isa") == "PBXFileReference"
                        and o.get("explicitFileType") == "wrapper.application")
        target = next(o for o in objects if o.get("isa") == "PBXNativeTarget")
        config = pbx["objects"][pbx["objects"][target["buildConfigurationList"]]["buildConfigurations"][0]]
        self.assertEqual(file_ref["path"], "Plant Life.app")
        self.assertEqual(target["name"], "App")
        self.assertEqual(target["productName"], "Plant Life")
        self.assertEqual(config["buildSettings"]["PRODUCT_NAME"], "Plant Life")
        self.assertEqual(config["buildSettings"]["ASSETCATALOG_COMPILER_ALTERNATE_APPICON_NAMES"], ["Alt"])

        copied = self.root / "Plant Life.app"
        copied.mkdir()
        (copied / "Info.plist").write_bytes(plistlib.dumps(info))
        privacy = self.root / "PrivacyInfo.xcprivacy"
        privacy.write_bytes(plistlib.dumps({}))
        with self.assertRaisesRegex(ValueError, "unexpected device executable"):
            worker.package_device(copied, self.root, self.root / "work", self.root / "dest",
                                  meta, self.root / "icon.png", privacy)
        (copied / "Plant Life").write_bytes(b"bin")
        (copied / "Info.plist").write_bytes(
            plistlib.dumps(dict(info, MinimumOSVersion="bad"))
        )
        with self.assertRaisesRegex(ValueError, "invalid device version"):
            worker.package_device(copied, self.root, self.root / "work", self.root / "dest",
                                  meta, self.root / "icon.png", privacy)
        (copied / "Info.plist").write_bytes(plistlib.dumps(info))
        (copied / "Assets.car").write_bytes(b"prelinked icon")
        with self.assertRaisesRegex(ValueError, "prelinked"):
            worker.package_device(copied, self.root, self.root / "work", self.root / "dest",
                                  meta, self.root / "icon.png", privacy)
