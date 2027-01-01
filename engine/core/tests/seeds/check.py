"""Apply each source mutation to an isolated copy and run its named witness."""
import json
import os
from pathlib import Path
import resource
import shutil
import signal
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[4]
FOLDERS = ("engine/core*/tests/seeds", "engine/core-engine/src/fuzz_tests/seeds", "layout/api/tests/seeds")
# Their witnesses count instructions on a Mac with Apple silicon, so only the patches are checked here.
MAC = "engine/core-layout/tests/growth/seeds"


def witness(patch):
    headers = dict(line[2:].split(": ", 1) for line in patch.read_text().splitlines()
                   if line.startswith("# "))
    package, suite, test = headers.pop("test").split()
    if set(headers) == {"abort-bytes"}:
        return package, suite, test, -signal.SIGABRT, f"memory allocation of {int(headers['abort-bytes'])} bytes failed"
    if set(headers) != {"expect"} or not headers["expect"]:
        raise ValueError(f"{patch.name} must name its expected failure")
    return package, suite, test, 101, headers["expect"]


def executable(source, package, suite):
    target = ["--lib"] if suite == "lib" else ["--test", suite]
    command = ["cargo", "test", "--locked", "-p", package, *target,
               "--target-dir", str(source / "target"), "--no-run", "--message-format=json-render-diagnostics"]
    build = subprocess.run(command, cwd=source, stdout=subprocess.PIPE, text=True, check=True)
    (binary,) = [r["executable"] for r in map(json.loads, build.stdout.splitlines())
                 if r.get("executable") and r["profile"]["test"]]
    return binary


def check(source, package, suite, test, status=0, expect="test result: ok. 1 passed;", name="control"):
    binary = executable(source, package, suite)
    run = subprocess.run([binary, "--exact", test, "--test-threads=1", "--nocapture"],
                         cwd=source, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    ran = f"test {test} ..." in run.stdout
    failed = status != 101 or "test result: FAILED. 0 passed; 1 failed;" in run.stdout
    if run.returncode != status or expect not in run.stdout or not ran or not failed:
        raise RuntimeError(f"{name}: {test}, exit {run.returncode}\n{run.stdout}")
    print(f"{name} -> {test}: {run.returncode}", flush=True)


def main():
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
    with tempfile.TemporaryDirectory() as directory:
        source = Path(directory)
        paths = subprocess.check_output(["git", "ls-files", "--cached", "--others",
                                         "--exclude-standard", "-z"], cwd=ROOT)
        for name in os.fsdecode(paths).split("\0"):
            if name and (ROOT / name).is_file():
                (source / name).parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(ROOT / name, source / name)
        cases = [(p, witness(p)) for folder in FOLDERS for p in sorted(source.glob(f"{folder}/*.patch"))]
        if not cases:
            raise ValueError("missing core source mutations")
        failed = [p.stem for p in [p for p, _ in cases] + sorted(source.glob(f"{MAC}/*.patch"))
                  if subprocess.run(["git", "apply", "--check", p], cwd=source).returncode]
        print("patches that do not apply:", *failed or ["none"], flush=True)

        def attempt(name, *row):
            try:
                check(source, *row, name=name)
            except (RuntimeError, subprocess.CalledProcessError) as error:
                print(error, flush=True)
                failed.append(name)

        for row in sorted({row[:3] for _, row in cases}):
            attempt("control", *row)
        for patch, row in [case for case in cases if case[0].stem not in failed]:
            subprocess.run(["git", "apply", patch], cwd=source, check=True)
            attempt(patch.stem, *row)
            subprocess.run(["git", "apply", "--reverse", patch], cwd=source, check=True)
        if failed:
            raise SystemExit(f"{len(failed)} failed: {', '.join(failed)}")


if __name__ == "__main__":
    main()
