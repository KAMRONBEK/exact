"""Build Rust app data from a local pack without a user compiler."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

CHECKOUT = Path(__file__).resolve().parents[2]


def check_publications(root, cache, record, env, build):
    app = root / "letter counts"
    shutil.copytree(CHECKOUT / "apps/web-fixture/data", app, ignore=shutil.ignore_patterns(".exact"))
    (app / "app.ts").unlink()
    config = json.loads((app / "app.rust.json").read_bytes())
    config["toolchain"] = "sha256:" + record["hash"]
    (app / "app.json").write_text(json.dumps(config) + "\n", encoding="utf-8")
    # The in-tree fixture also serves native builds against checkout-relative SDK paths.
    # A standalone app names the interfaces by version.
    (app / "rust/Cargo.toml").write_text(
        '[workspace]\n[package]\nname="web-fixture-rust-data"\nversion="0.1.0"\nedition="2021"\n'
        '[lib]\ncrate-type=["cdylib"]\n[dependencies]\nexact-logic-abi="0.1"\nexact-data-seam="0.1"\n')
    parts = record["parts"]
    env = dict(env, CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_LINKER=str(root / "missing-system-linker"))
    for mode in ("cold", "warm", "relocated", "edit"):
        if mode == "relocated":
            app = shutil.copytree(app, root / "moved app", ignore=shutil.ignore_patterns(".exact"))
        if mode == "edit":
            source = app / "rust/src/lib.rs"
            original = source.read_text(encoding="utf-8")
            changed = original.replace("count(args, 97)", "count(args, 98)")
            assert changed != original
            source.write_text(changed, encoding="utf-8")
        site = root / ("rust-" + mode)
        output = build(app, site, env)
        fetched = record["archive_bytes"] if mode == "cold" else 0
        assert f"toolchain: fetched_bytes={fetched}" in output.stderr.splitlines(), output.stderr
        report = json.loads(output.stdout)
        assert report["exit_code"] == 0
        answer = 1 if mode == "edit" else 6
        assert f'data-testid="data-answer">{answer}</div>' in (site / "answer/index.html").read_text(encoding="utf-8")
        if mode != "edit":
            module, = (app / ".exact/web-bake/wasm32-unknown-unknown/release").glob("exact_bake_*.wasm")
            if mode == "cold":
                original_wasm = module.read_bytes()
                built_at = module.stat().st_mtime_ns
            elif mode == "warm":
                assert module.stat().st_mtime_ns == built_at, "warm build rewrote the Wasm"
                assert module.read_bytes() == original_wasm, "warm build changed the Wasm"
            else:
                assert module.read_bytes() == original_wasm, "moving the app changed the Wasm"
        selected = {name for name, part in parts.items() if (cache / part["hash"]).exists()}
        assert selected == {"web-bake", "managed-rust"}
        for name in selected:
            fetched = parts[name]["archive_bytes"] if mode == "cold" else 0
            assert f"part={name} fetched_bytes={fetched} " in output.stderr


def check_catalog(release, origin, anchor, env, raw, record):
    listing = subprocess.check_output(
        [release, "--releases", "--airgapped-origin", "--json", origin, anchor],
        env=env, timeout=30)
    catalog = json.loads(listing)
    assert catalog["target"] == record["target"]
    assert catalog["releases"], "empty release catalog"
    row = catalog["releases"][0]
    assert row["status"] == "active" and row["commit"] == record["commit"]
    assert row["record_sha256"] == hashlib.sha256(raw).hexdigest(), "catalog differs from pack.json"
    assert (row["core_sha256"], row["core_bytes"]) == (record["hash"], record["archive_bytes"])
    assert row["parts"] == {
        name: {"sha256": part["hash"], "archive_bytes": part["archive_bytes"]}
        for name, part in record["parts"].items()
    }


def check_web_parts(root, origin, cache, record, env, publish):
    def sample(name):
        app = root / name
        shutil.copytree(CHECKOUT / "apps" / name, app, ignore=shutil.ignore_patterns(".exact"))
        # A Windows checkout can have CRLF, with which the publisher leaves the answer to the browser.
        for source in app.glob("app.ts"):
            source.write_bytes(source.read_bytes().replace(b"\r\n", b"\n"))
        config = json.loads((app / "app.json").read_bytes())
        config["toolchain"] = "sha256:" + record["hash"]
        (app / "app.json").write_text(json.dumps(config), encoding="utf-8")
        return app

    motion, tools = record["parts"]["web-motion"], record["parts"]["typescript"]
    installed, managed = cache / motion["hash"], cache / tools["hash"]

    def published(app, mode, env):
        site = root / f"{app.name}-{mode}"
        result = publish(app, site, env)
        assert result.returncode == 0 and (site / "index.html").is_file(), result
        assert not installed.exists() and not list(site.glob("motion.*.wasm"))
        assert "part=web-motion " not in result.stderr, result
        assert "web.ts-check-skipped" not in result.stdout, result
        files = {path.relative_to(site).as_posix(): path.read_bytes()
                 for path in site.rglob("*") if path.is_file()}
        return files, result.stderr

    _, stages = published(sample("hello"), "cold", env)
    assert not managed.exists() and "part=typescript " not in stages, stages
    # Shop bundles its own modules and the other app checks app.ts. The first fetches the tools.
    typed = {app: published(app, "cold", env) for app in map(sample, ("shop", "web-fixture/data"))}
    fetched = [f"part=typescript fetched_bytes={size} " for size in (tools["archive_bytes"], 0)]
    for (_, stages), expected in zip(typed.values(), fetched):
        assert expected in stages, stages
    answer = typed[root / "web-fixture/data"][0]["answer/index.html"]
    assert b'data-testid="data-answer">6<' in answer, answer

    # A usable local installation never stands in for the pinned tools.
    env = dict(env, EXACT_TS_TOOLS_DIR=str(shutil.copytree(managed, root / "local-tools")))
    archive = origin / (tools["hash"] + ".tar.gz")
    archive.unlink()
    for app, (cold, _) in typed.items():
        warm, stages = published(app, "warm", env)
        assert warm == cold and fetched[1] in stages, stages
    (managed / ("bin/esbuild" + (".exe" if os.name == "nt" else ""))).write_bytes(b"damaged")
    for app in typed:
        site = root / (app.name + "-damaged")
        result = publish(app, site, env)
        finding = json.loads(result.stdout)["findings"][0]
        assert (result.returncode, finding["id"]) == (3, "toolchain.manifest-mismatch"), result
        assert not site.exists(), result

    app = sample("apple-gestures")
    archive = origin / (motion["hash"] + ".tar.gz")
    original = archive.read_bytes()
    archive.unlink()

    def refused(reason):
        site = root / reason
        result = publish(app, site, env)
        assert result.returncode != 0 and reason in result.stdout + result.stderr, result
        assert not installed.exists() and not (cache / archive.name).exists()
        assert not list(site.glob("motion.*.wasm"))

    refused("toolchain.archive-unavailable")
    damaged = bytearray(original)
    damaged[0] ^= 1
    archive.write_bytes(damaged)
    refused("toolchain.hash-mismatch")
    archive.write_bytes(original)

    for phase, size in (("motion-cold", motion["archive_bytes"]), ("motion-offline", 0)):
        if phase == "motion-offline":
            origin.rename(root / "disconnected")
        site = root / phase
        result = publish(app, site, env)
        assert result.returncode == 0 and f"part=web-motion fetched_bytes={size} " in result.stderr, result
        assert next(site.glob("motion.*.wasm")).read_bytes() == (installed / "motion.wasm").read_bytes()


def check_pack(origin, anchor=None):
    raw = (origin / "pack.json").read_bytes()
    record = json.loads(raw)
    head, tree = subprocess.check_output(
        ["git", "rev-parse", "HEAD", "HEAD^{tree}"], cwd=CHECKOUT, text=True).splitlines()
    assert (record["commit"], record["tree"]) == (head, tree), "pack the current revision"
    release = origin / ("exact-bootstrap.exe" if os.name == "nt" else "exact-bootstrap")
    assert hashlib.sha256(release.read_bytes()).hexdigest() == record["bootstrap_sha256"]
    assert {"managed-rust", "web-bake"} <= record["parts"].keys(), "pack with --managed-rust"
    assert not anchor or "typescript" in record["parts"], "pack with --ts-tools"
    with tempfile.TemporaryDirectory(prefix="packed-rust-") as folder:
        root = Path(folder).resolve()
        cache = root / "rust-cache"
        env = dict(PATH="", HOME=folder, TMPDIR=folder, TEMP=folder, TMP=folder,
                   CARGO_HOME=str(root / "cargo"), RUSTUP_HOME=str(root / "rustup"),
                   CARGO_NET_OFFLINE="true")
        if os.name == "nt":
            env.update(SystemRoot=os.environ["SystemRoot"], USERPROFILE=folder)

        if anchor:
            check_catalog(release, origin, anchor, env, raw, record)
            source = origin
            origin = root / "origin"
            origin.mkdir()
            names = ("managed-rust", "web-bake", "web-motion", "typescript")
            for part in [record] + [record["parts"][k] for k in names]:
                assert len(part["hash"]) == 64 and set(part["hash"]) <= set("0123456789abcdef")
                archive = part["hash"] + ".tar.gz"
                shutil.copyfile(source / archive, origin / archive)

        def publish(app, site, clean):
            args = [release, app, origin, cache, "--airgapped-origin", "--",
                    "--static-web", "build", app, "--out", site, "--json"]
            return subprocess.run(args, cwd=root, env=clean, capture_output=True,
                                  text=True, encoding="utf-8", timeout=120)

        def build(app, site, clean):
            output = publish(app, site, clean)
            assert output.returncode == 0, (site.name, output.stdout, output.stderr)
            return output

        check_publications(root, cache, record, env, build)
        if anchor:
            check_web_parts(root, origin, cache, record, env, publish)


if __name__ == "__main__":
    if len(sys.argv) not in (2, 3) or not __debug__:
        raise SystemExit("usage: python -B toolchain/tests/packed_rust.py ORIGIN [ANCHOR] (assertions required)")
    check_pack(*(Path(arg).resolve() for arg in sys.argv[1:]))
    print("PASS packed Rust: cold, warm, relocated and edited publications")
    if len(sys.argv) == 3:
        print("PASS signed catalog, web parts, archive refusals and offline reuse")
