"""An activity-only store update keeps the approved app and extension. mobile_products.py runs this."""
import json
from pathlib import Path
import plistlib
from types import SimpleNamespace
from unittest.mock import patch

import mobile_release as release
import mobile_worker as worker


class ActivityRepack:
    def test_activity_repack_preserves_the_approved_device_pair(self):
        root, meta, app, info = self.unsigned_archive()
        archive = root / "App.xcarchive"
        info["NSSupportsLiveActivities"] = True
        (app / "Info.plist").write_bytes(plistlib.dumps(info))
        extension = app / "PlugIns/Train.appex"
        extension.mkdir(parents=True)
        plugin = dict(info, CFBundleIdentifier=meta["id"] + ".train", CFBundleExecutable="Train",
                      CFBundlePackageType="XPC!", NSExtension={
                          "NSExtensionPointIdentifier": "com.apple.widgetkit-extension"})
        plist = extension / "Info.plist"
        plist.write_bytes(plistlib.dumps(plugin))
        (extension / "Train").write_bytes(b"extension")
        dwarf = archive / "dSYMs/Train.appex.dSYM/Contents/Resources/DWARF/Train"
        dwarf.parent.mkdir(parents=True)
        dwarf.write_bytes(b"symbols")
        for bundle in (app, extension):
            (bundle / "plans").mkdir()
            (bundle / "plans/train.plan").write_bytes(b"Before")
        (self.app / "app.json").write_bytes(release.encode({
            "app": {"id": meta["id"], "name": meta["name"]}, "live_activities": [{"kind": "train"}]}))
        source = self.app / "app.contract"
        source.write_bytes(b"Before")
        base = self.root / "base"
        args = SimpleNamespace(kind="ios-repack", app=self.app, version="1.0", build_number="1",
                               out=base, rehearsal=False, archive=archive, base=None, expect=None,
                               compiler=meta["compiler"], plan_sha256=meta["plan"])

        def tools(*cmd, **kw):
            tool, path = cmd[1], Path(cmd[-1])
            if tool == "vtool":
                return "platform IOS\nminos 16.0\nsdk 27.2\n"
            if tool == "otool":
                return ""
            self.assertEqual(tool, "dwarfdump")
            return "UUID: " + ("AA" if "Train" in path.name else "BB") + " (arm64)"

        def build(status=0, template="a" * 64, **changes):
            def compile_entry(command, cwd, stdout):
                plan = command[-1]
                entry = plan.parent / "source/app.contract"
                self.assertEqual(cwd, worker.ROOT)
                self.assertEqual(command, ["cargo", "run", "--locked", "--offline", "--quiet",
                                           "-p", "contract", "--bin", "contract", "--", "build",
                                           entry, "--target", "ios", "--entry", "train", "-o", plan])
                data = entry.read_bytes()
                plan.write_bytes(data)
                record = dict(role="activity", digest=release.digest(data))
                if template:
                    record["text_template"] = template
                plan.with_suffix(".plan.admission.json").write_bytes(release.encode({**record, **changes}))
                return SimpleNamespace(returncode=status)

            with patch.object(worker, "run", return_value=meta["compiler"]), \
                 patch.object(release, "run", side_effect=tools), \
                 patch("mobile_worker.subprocess.run", side_effect=compile_entry), \
                 patch("builtins.print") as report:
                worker.prepare(args)
            return json.loads(report.call_args.args[0])["expect"]

        for pair in [["app", "wrong"], ["app", "app", "extension", "wrong"]]:
            with patch.object(release, "uuid", side_effect=pair), self.assertRaisesRegex(ValueError, "dSYM"):
                build()
            self.assertFalse(base.exists())
        for field, value in [("CFBundleIdentifier", "dev.other.train"), ("CFBundleVersion", "2"),
                             ("NSExtension", "widget"), ("NSExtension", [])]:
            plist.write_bytes(plistlib.dumps({**plugin, field: value}))
            with self.subTest(field), self.assertRaisesRegex(ValueError, "WidgetKit"):
                build()
            plist.write_bytes(plistlib.dumps(plugin))
        for path, reason in [(extension / "embedded.mobileprovision", "unsigned"),
                             (app / "hello.plan.admission.json", "admission"),
                             (extension / "plans/debug.admission.json", "admission")]:
            args.out = self.root / path.name
            path.touch()
            with self.subTest(path=path), self.assertRaisesRegex(ValueError, reason):
                build()
            path.unlink()
        args.out = base
        source.write_bytes(b"Stale")
        with self.assertRaisesRegex(ValueError, "plans/train.plan"):
            build()
        source.write_bytes(b"Before")
        approval = build()
        args.base, args.archive, args.expect = base, None, approval
        args.compiler = args.plan_sha256 = None
        source.write_bytes(b"Longer departure label")
        args.out = self.root / "updated"
        new = build()
        self.assertNotEqual(new, approval)
        before = release.verify(base, approval)["files"]
        after = release.verify(args.out, new)["files"]
        self.assertEqual(before.keys(), after.keys())
        changed = {k for k in before if before[k] != after[k]}
        self.assertEqual(changed, {str((p / "plans/train.plan").relative_to(root))
                                   for p in (app, extension)})
        for name in changed:
            self.assertEqual((args.out / name).read_bytes(), source.read_bytes())
        args.out = self.root / "refused"
        for change, reason in [(dict(status=1), "build errors"), (dict(role="widget"), "admission"),
                               (dict(digest="0" * 64), "admission"), (dict(template=None), "plain text"),
                               (dict(template="b" * 64), "inputs")]:
            with self.subTest(change=change), self.assertRaisesRegex(ValueError, reason):
                build(**change)
            self.assertFalse(args.out.exists())
        with self.assertRaisesRegex(ValueError, "product"):
            release.approve(self.app, base, approval, "ios", "", "")
        args.expect = new
        with self.assertRaisesRegex(ValueError, "approval mismatch"):
            build()
        args.expect = approval
        args.rehearsal = True
        with self.assertRaisesRegex(ValueError, "new release archive"):
            build()
        args.rehearsal = False
        for name, path, reason in [
            ("source", self.app / "app.ts", "inputs"),
            ("native", self.app / "Service.swift", "inputs"),
            ("identity", base / plist.relative_to(root), "contents changed"),
            ("symbols", base / dwarf.relative_to(root), "contents changed"),
            ("binary", base / (extension / "Train").relative_to(root), "contents changed"),
        ]:
            old = path.read_bytes() if path.exists() else None
            path.write_bytes(b"another build")
            with self.subTest(name), self.assertRaisesRegex(ValueError, reason):
                build()
            self.assertFalse(args.out.exists())
            if old is None:
                path.unlink()
            else:
                path.write_bytes(old)
