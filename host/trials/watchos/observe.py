"""Drive the workout companion on the smallest and largest watch, each paired with a phone.

Run `make -f host/trials/watchos/Makefile observe` from the checkout root. It needs `axe`
(https://github.com/cameroncooke/AXe) to read accessibility and tap. It creates its own
simulators and deletes them."""

import json
import pathlib
import subprocess
import sys
import time

PHONE_APP = "target/watch-trial/Phone.app"
WATCH_APP = PHONE_APP + "/Watch/WatchTrial.app"
PHONE_ID = "dev.exact.workout"
WATCH_ID = PHONE_ID + ".watchkitapp"
WATCHES = ("Apple Watch SE 3 (40mm)", "Apple Watch Ultra 4 (49mm)")

FIRST = {"Set 1 · 8 reps": True, "Done": True, "Restart": False}
SECOND = {"Set 2 · 12 reps": True, "Done": True, "Restart": True}
COMPLETE = {"Complete": True, "Done": False, "Restart": True}
SENT = {"Set 1 · 10 reps": True, "Done": True, "Restart": False}
RUNNING = {"Set 2 · 14 reps": True, "Done": True, "Restart": True}
SENT_LATER = {"Set 1 · 12 reps": True, "Done": True, "Restart": False}
LAST = {"Set 2 · 16 reps": True, "Done": True, "Restart": True}


def run(*args, timeout=60):
    done = subprocess.run(args, check=True, text=True, stdout=subprocess.PIPE, timeout=timeout)
    return done.stdout.strip()


def simctl(*args):
    return run("xcrun", "simctl", *args, timeout=600)


def axe(udid, *args):
    """`axe` can time out on a busy Mac. A tap sent twice would show in the next state."""
    deadline = time.monotonic() + 180
    while True:
        try:
            return run("axe", *args, "--udid", udid)
        except subprocess.SubprocessError:
            if time.monotonic() > deadline:
                raise


def press(udid, label):
    axe(udid, "tap", "--label", label)


class Watch:
    def __init__(self, udid):
        self.udid = udid

    def controls(self):
        """The text and buttons that accessibility sees, by label."""
        found = {}

        def visit(node):
            if node["type"] in ("StaticText", "Button"):
                found[node["AXLabel"]] = node
            for child in node.get("children") or []:
                visit(child)

        self.screen, = json.loads(axe(self.udid, "describe-ui"))
        visit(self.screen)
        return found

    def expect(self, state):
        deadline = time.monotonic() + 180
        while True:
            controls = self.controls()
            shown = {label: node["enabled"] for label, node in controls.items()}
            if shown == state:
                check_layout(self.screen["frame"], controls)
                return
            if time.monotonic() > deadline:
                sys.exit(f"Expected {state}, found {shown}.")
            time.sleep(0.5)

    def rest(self):
        """The seconds that the shown rest has left."""
        deadline = time.monotonic() + 60
        while time.monotonic() < deadline:
            for label in self.controls():
                if label.startswith("Rest "):
                    return int(label.split()[1])
            time.sleep(0.5)
        sys.exit("The watch does not rest.")

    def press(self, label):
        press(self.udid, label)

    def launch(self):
        simctl("launch", "--terminate-running-process", self.udid, WATCH_ID)

    def reinstall(self):
        simctl("uninstall", self.udid, WATCH_ID)
        # The phone hears of a removal only when the app stays away for a while.
        time.sleep(10)
        simctl("install", self.udid, WATCH_APP)
        # A launch before the watch has listed the new app gets nothing from the phone.
        time.sleep(10)
        self.launch()


def check_layout(screen, controls):
    """Each control is on the screen in full, clear of the one above, and buttons are centred."""
    width, height = screen["width"], screen["height"]
    end = 0
    for label, node in sorted(controls.items(), key=lambda item: item[1]["frame"]["y"]):
        frame = node["frame"]
        print(f"{width}x{height} {label}: {frame}")
        if frame["x"] < 0 or frame["x"] + frame["width"] > width:
            sys.exit(f"{label} is cut off at the side.")
        if frame["y"] < end + 4 or frame["y"] + frame["height"] > height:
            sys.exit(f"{label} is too near another control or the end of the screen.")
        if node["type"] == "Button":
            if frame["height"] < 44:
                sys.exit(f"{label} is less than 44 points high.")
            if abs(2 * frame["x"] + frame["width"] - width) > 1:
                sys.exit(f"{label} is off centre.")
        end = frame["y"] + frame["height"]


def connect(*devices):
    """Wait until the phone and the watch see each other."""
    deadline = time.monotonic() + 180
    while True:
        pairs = json.loads(simctl("list", "pairs", "-j"))["pairs"].values()
        state, = [pair["state"] for pair in pairs if pair["watch"]["udid"] == devices[0]]
        if state == "(active, connected)":
            return
        if time.monotonic() > deadline:
            sys.exit(f"The phone and the watch did not connect: {state}.")
        time.sleep(1)


def introduce(watch, phone):
    """Wait until the phone knows of the watch app. It asks for the watch's apps when it starts,
    and gives up when a watch is slow to answer, as a new or busy one is. Then it must restart."""
    for remaining in (4, 3, 2, 1, 0):
        simctl("launch", phone, PHONE_ID)
        data = simctl("get_app_container", phone, PHONE_ID, "data")
        # The phone keeps `watchDirectoryURL` here while the watch app is installed.
        kept = pathlib.Path(data, "Library/Application Support/com.apple.watchconnectivity", watch)
        deadline = time.monotonic() + 60
        while time.monotonic() < deadline:
            if (kept / "WatchContent").exists():
                return
            time.sleep(1)
        if remaining:
            simctl("shutdown", phone)
            simctl("bootstatus", phone, "-b")
    sys.exit("The phone did not find the watch app.")


def observe(watch, phone):
    watch.launch()
    watch.expect(FIRST)
    watch.press("Done")
    watch.press("Skip rest")
    watch.expect(SECOND)
    watch.press("Done")
    watch.expect(COMPLETE)
    watch.press("Restart")
    watch.expect(FIRST)
    observe_sync(watch, phone)
    # A new watch app gets the states from a running phone app, or once that app starts.
    watch.reinstall()
    watch.expect(SENT_LATER)
    simctl("terminate", phone, PHONE_ID)
    watch.reinstall()
    watch.expect(FIRST)
    simctl("launch", phone, PHONE_ID)
    watch.expect(SENT_LATER)


def observe_alone(watch, phone):
    """With the phone off, the watch keeps its routine and its place in the workout."""
    simctl("shutdown", phone)
    watch.launch()
    watch.expect(SENT_LATER)
    watch.press("Done")
    # The rest goes on while the watch app is closed, and then ends by itself.
    began = time.monotonic()
    before = watch.rest()
    simctl("terminate", watch.udid, WATCH_ID)
    time.sleep(10)
    watch.launch()
    after = watch.rest()
    passed = time.monotonic() - began
    # A shown second is up to one second old, and rounded up.
    if not 10 <= before - after <= passed + 2:
        sys.exit(f"The rest went from {before} s to {after} s in {passed:.0f} s.")
    watch.expect(LAST)
    watch.launch()
    watch.expect(LAST)


def observe_sync(watch, phone):
    """The phone's routine shows at once, or after the workout that is under way."""
    add = "Add 2 reps to each set"
    press(phone, add)
    watch.expect(SENT)
    watch.press("Done")
    watch.press("Skip rest")
    watch.expect(RUNNING)
    press(phone, add)
    # Long enough for the first change to have arrived.
    time.sleep(10)
    watch.expect(RUNNING)
    watch.press("Restart")
    watch.expect(SENT_LATER)


def main():
    for model in WATCHES:
        devices = []
        try:
            devices.append(simctl("create", "exact-watch", model))
            devices.append(simctl("create", "exact-watch-phone", "iPhone 18 Pro"))
            simctl("pair", *devices)
            for device in devices:
                simctl("bootstatus", device, "-b")
            connect(*devices)
            watch, phone = devices
            simctl("install", phone, PHONE_APP)
            simctl("install", watch, WATCH_APP)
            introduce(watch, phone)
            observe(Watch(watch), phone)
            observe_alone(Watch(watch), phone)
            print(f"{model} passed")
        finally:
            for device in devices:
                try:
                    simctl("delete", device)
                except subprocess.SubprocessError as error:
                    print(f"Could not delete the simulator {device}: {error}", file=sys.stderr)


if __name__ == "__main__":
    main()
