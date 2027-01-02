"""Draw an app's own surface in a GTK window on X11 (LLP 1231.000 D11).

    surface_test.py exact            the example, its wheel, keys and messages, its rest, and four terminals. It
                                     sets the keyboard of the display to the US layout.
    surface_test.py --panes exact    the four terminals alone, beside a live Rust query
    surface_test.py --game exact     the games that an app brings as its own: the one that `game new` copies, and
                                     one that plays a sound, reads a baked asset and goes on after a restart
    surface_test.py --models exact   the models that a page loads over HTTPS into a game that the app names. The
                                     presenters have `surface-models` too.
    surface_test.py --pace exact     the pictures a second of 200 by 60 changing cells

`exact` is the CLI beside presenters that have the `script-http`, `app-code` and `surfaces` features. The surfaces
draw with the Vulkan device of the machine, and their builds need `spirv-val` of SPIRV-Tools 2025.1. The screen has
at least 1100 by 900 pixels.
"""
import json
import os
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

import pyatspi as spi
from Xlib import X, display
from Xlib.ext import damage

from desktop_test import interaction, request_close, until
from focus import give_focus
from model_test import certificate, serve, triangle

ROOT = Path(__file__).resolve().parents[4]
CONTRACT = """
component App:
  state said = "nothing"
  state failure = ""
  state step = 1
  state more: number[4] = []
  state typing = false

  action heard(text: string):
    said = text
  action failed(reason: string):
    failure = reason
  action ask:
    postMessage("draws", "probe")
  action end:
    postMessage("fail", "probe")
  action grow:
    step = step + 1
  action add:
    more = [1, 2, 3, 4]
  action type:
    typing = !typing

  view:
    main height="100%" padding=40 box-sizing="border-box" gap=8 display="flex" flex-direction="column":
      canvas inputmode=(typing ? "text" : "none") surface=probe(step=step) message=heard error=failed width=WIDE height=HIGH aria-label="Cells"
      text `Said ${said}`
      text `Failed ${failure}`
      button "Ask" press=ask
      button "Grow" press=grow
      button "End" press=end
      button "Add" press=add
      button "Type" press=type
      row gap=8:
        for id in more key=id:
          canvas surface=probe(step=step) error=failed width=30 height=30 aria-label=`More ${id}`
"""
PANES = """
component App:
  state panes: number[5] = [1]
  state opened = 1
  state work = "lines"
  state covered = false
  resource report = report(panes.length) as shape string else empty()

  action open:
    let id = opened + 1
    opened = id
    panes = panes.concat([id]).slice(0, 5)
  action swap:
    let id = opened + 1
    opened = id
    panes = panes.slice(1, 4).concat([id])
  action close(id: number):
    panes = panes.filter(pane => pane != id)
  action rest:
    work = work == "rest" ? "lines" : "rest"
  action cover:
    covered = !covered
  action newest:
    postMessage("newest", "terminal")

  view:
    main display="flex" flex-direction="column" height="100%" box-sizing="border-box" padding=8 gap=8:
      row gap=8:
        text report
        button "Open" press=open min-height=30
        button "Swap" press=swap min-height=30
        button "Rest" press=rest min-height=30
        button "Cover" press=cover min-height=30
        button "Newest" press=newest min-height=30
      row flex-wrap="wrap" flex-grow=1 min-height=0 gap=8:
        for id in panes key=id:
          Pane(id=id, work=work, covered=(covered && id == 1), close=close(id))

component Pane:
  props:
    id: number
    work: string
    covered: bool
    close: action
  state title = ""

  action said(text: string):
    title = text

  view:
    column display=(covered ? "none" : "flex") flex-direction="column" flex="1 1 45%" min-width=0 min-height=0:
      text title
      button `Close ${id}` press=close min-height=30
      canvas inputmode="text" surface=terminal(name=`shell ${id}`, work=work) message=said error=said width="100%" flex-grow=1 min-height=0 aria-label=`Shell ${id}`
"""
QUERY = """exact_app::export!(Panes: report);

#[derive(Default)]
struct Panes;

impl Panes {
    async fn report(&self, count: f64) -> Result<String, exact_app::Error> {
        Ok(format!("Rust counts {count}"))
    }
}
"""
SCRIPT = """import { fetch } from "exact:http"
export const grants = "net.fetch https://example.invalid"
export function hello(): string { return "Hello from app.ts" }
export async function status(): Promise<number> {
  return (await fetch("https://example.invalid/", { method: "POST" })).status
}
"""
SCRIPT_STATE = """
  resource greeting = hello() as shape string else empty()
  mutation reply as shape number
  action call:
    send reply = status()
"""
MANIFEST = """[workspace]
[package]
name = "probe-view"
version = "0.1.0"
edition = "2024"
[dependencies]
exact-gpu-cells = { path = "ROOT/gpu/cells" }
exact-gpu-surface = { path = "ROOT/gpu/surface" }
"""
PROBE = """
use exact_gpu_cells::{Cell, Grid, PIPELINES};
use exact_gpu_surface::*;
use std::time::Duration;

/// Says each wheel turn, key and message, writes text in cells and counts its draws.
pub struct Probe {
    step: f64,
    draws: u32,
    size: [u32; 2],
    first: Option<Duration>,
    grid: Grid,
    glyphs: Box<dyn Glyphs>,
}
impl Probe {
    const RUNS: bool = PACE;
}
impl Surface for Probe {
    const ARGS: &'static [Arg] = &[Arg::number("step")];
    const PIPELINES: &'static [Pipeline] = &PIPELINES;
    fn new(cx: &mut Cx) -> Result<Self, Refusal> {
        Ok(Self {
            step: 0.0,
            draws: 0,
            size: [0; 2],
            first: None,
            grid: Grid::new(COLUMNS, ROWS),
            glyphs: cx.glyphs(),
        })
    }
    fn device(&mut self, _gpu: &mut Gpu<'_>) -> Result<(), Refusal> {
        Ok(())
    }
    fn args(&mut self, args: &Args, cx: &mut Cx) -> Result<(), Refusal> {
        self.step = args.number("step")?;
        cx.describe(format!("Step {}", self.step));
        Ok(())
    }
    fn input(&mut self, input: Input<'_>, cx: &mut Cx) {
        let said = match input {
            Input::Wheel(w) => {
                let [x, y] = w.delta;
                let axis = if x == 0.0 { "y" } else { "x" };
                format!("wheel {axis} {} {}{}", x + y > 0.0, w.precise, held(w.modifiers))
            }
            Input::Key(key) => {
                let typed = key.text().map(|text| format!(" types {text}")).unwrap_or_default();
                format!("{} {} {}{}{typed}", key.code, key.down, key.key, held(key.modifiers))
            }
            Input::Pointer(p) if p.phase == Phase::Down => {
                format!("press {:.0} {:.0} {} {:?}", p.at[0], p.at[1], p.button, p.kind)
            }
            Input::Edit(Edit::Compose { text, marked }) => format!("draft {text} {marked:?}"),
            Input::Edit(edit) => format!("{edit:?}"),
            Input::Message("draws") => {
                let [width, height] = self.size;
                format!("draws {} step {} size {width} {height}", self.draws, self.step)
            }
            Input::Message(_) => panic!("told to end"),
            _ => return,
        };
        cx.send(said).unwrap();
    }
    fn draw(&mut self, view: &View, gpu: &mut Gpu<'_>) -> Result<Next, Refusal> {
        self.draws += 1;
        self.size = view.size;
        let first = *self.first.get_or_insert(view.time);
        for row in 0..ROWS {
            let cells: Vec<Cell> = (0..COLUMNS)
                .map(|column| {
                    let letter = if Self::RUNS { row + column + self.draws as usize } else { 7 };
                    let foreground = [255; 4];
                    Cell { glyph: 65 + letter as u32 % 26, foreground, ..Cell::default() }
                })
                .collect();
            self.grid.set(row, 0, &cells);
        }
        let next = self.grid.upload(view, gpu, &mut *self.glyphs)?;
        gpu.pass([0.0, 0.0, 1.0, 1.0], |pass| self.grid.paint(pass))?;
        if Self::RUNS && view.time - first < Duration::from_secs(5) {
            return Ok(Next::Frame);
        }
        Ok(next)
    }
}

/// The names of the modifiers that are down.
fn held(m: Modifiers) -> String {
    let names = [(m.shift, " Shift"), (m.control, " Control"), (m.alt, " Alt"), (m.meta, " Meta")];
    names.iter().filter(|(down, _)| *down).map(|(_, name)| *name).collect()
}
"""
# The key codes of X11 on a PC keyboard.
SHIFT, CONTROL, ALT, ALTGR = 50, 37, 64, 108
# What a canvas hears of a key with another one held. Android's canvas host has the same cases in
# `aKeyHasItsLayoutTextAndModifiers`. The layout is the US one with accents.
KEYS = [
    (None, 26, "KeyE true e types e"),
    (SHIFT, 26, "KeyE true E Shift types E"),
    (CONTROL, 54, "KeyC true c Control"),
    (ALT, 41, "KeyF true f Alt"),
    (None, 36, "Enter true Enter"),
    (None, 79, "Numpad7 true Home"),
    (ALTGR, 14, "Digit5 true € types €"),
    (None, 48, "Quote true Dead"),
    (None, 26, "KeyE true é types é"),
    (None, 26, "KeyE true e types e"),
    # The accent goes to the next character that is typed, and not to a chord.
    (None, 48, "Quote true Dead"),
    (CONTROL, 26, "KeyE true e Control"),
    (None, 26, "KeyE true é types é"),
    # Another key takes it back.
    (None, 48, "Quote true Dead"),
    (None, 22, "Backspace true Backspace"),
    (None, 26, "KeyE true e types e"),
    (None, 48, "Quote true Dead"),
    (None, 79, "Numpad7 true Home"),
    (None, 26, "KeyE true e types e"),
    # Compose, O and C.
    (None, 135, "ContextMenu true Compose"),
    (None, 32, "KeyO true Dead"),
    (None, 54, "KeyC true © types ©"),
]
# The key of a Japanese keyboard that has a yen sign printed on it.
JAPANESE = [
    (None, 132, "IntlYen true \\ types \\"),
    (SHIFT, 132, "IntlYen true | Shift types |"),
]


def reported(cli, folder, *options):
    """Builds the app in `folder` and answers what the build reports."""
    report = subprocess.run([cli, "build", "linux", "--json", *options], cwd=folder, text=True,
                            stdout=subprocess.PIPE)
    answer = json.loads(report.stdout)
    assert report.returncode == 0, answer
    return answer["result"]


def built(cli, folder):
    """Builds the app in `folder` and answers its program."""
    return reported(cli, folder)["product_path"]


def plays_sound(program):
    """Whether the library beside `program` links ALSA."""
    return b"libasound.so" in Path(program).with_name("surface.so").read_bytes()


def probe(cli, folder, columns, rows, size, pace):
    folder = Path(folder)
    (folder / "src").mkdir()
    (folder / "app.contract").write_text(
        CONTRACT.replace("WIDE", str(size[0])).replace("HIGH", str(size[1])))
    (folder / "app.json").write_text(json.dumps({
        "app": {"id": "org.exact3.probe", "name": "Probe"},
        "host": {"linux": {}}, "surfaces": {"probe": "probe_view::Probe"}}))
    (folder / "Cargo.toml").write_text(MANIFEST.replace("ROOT", str(ROOT)))
    source = PROBE.replace("COLUMNS", str(columns)).replace("ROWS", str(rows))
    (folder / "src/lib.rs").write_text(source.replace("PACE", str(pace).lower()))
    return built(cli, folder)


class Shown:
    """An app in a window of this size, whose controls are named and whose pixels are read."""

    def __init__(self, program, title, size, env=None):
        self.app = subprocess.Popen([program], env=os.environ | (env or {}))
        self.get, self.click, self.send = interaction(self.app)
        self.display = display.Display()
        search = ["xdotool", "search", "--sync", "--onlyvisible", "--name", f"^{title}$"]
        found = subprocess.run(search, text=True, stdout=subprocess.PIPE, timeout=30, check=True)
        self.window = found.stdout.split()[0]
        self.send("windowsize", "--sync", self.window, *size)
        give_focus(self.window)

    def __enter__(self):
        return self

    def __exit__(self, kind, *_):
        if kind is None:
            request_close(self.display, self.window)
            assert self.app.wait(10) == 0
        elif self.app.poll() is None:
            self.app.kill()
        self.display.close()

    def until(self, what, read, timeout=20):
        return until(self.app, what, read, timeout)

    def bounds(self, name):
        return self.get(name).queryComponent().getExtents(spi.WINDOW_COORDS)

    def says(self, start):
        """The text of the label that starts so."""
        def read(node):
            if node.name.startswith(start):
                return node.name
            for child in node:
                if child and (name := read(child)):
                    return name

        return read(spi.Registry.getDesktop(0))

    def picture(self, name):
        """The pixels of a canvas."""
        x, y, w, h = self.bounds(name)
        return self.display.screen().root.get_image(x, y, w, h, X.ZPixmap, 0xFFFFFF).data

    def paints(self, seconds):
        """How often the window is painted in this time, also with the pixels that it has."""
        def reports():
            self.display.sync()
            events = [self.display.next_event() for _ in range(self.display.pending_events())]
            return sum(e.type == self.display.extension_event.DamageNotify for e in events)

        self.display.damage_query_version()
        window = self.display.create_resource_object("window", int(self.window))
        watch = window.damage_create(damage.DamageReportRawRectangles)
        # The first report is of the window as it is.
        reports()
        time.sleep(seconds)
        count = reports()
        self.display.damage_destroy(watch)
        return count

    def pixel(self, x, y):
        root = self.display.screen().root
        blue, green, red = root.get_image(x, y, 1, 1, X.ZPixmap, 0xFFFFFF).data[:3]
        return red, green, blue


def near(colour, wanted):
    return all(abs(a - b) <= 2 for a, b in zip(colour, wanted))


GREEN, GREY = (40, 180, 90), (204, 204, 204)


def meter(cli):
    """The bar fills 0.4 of the canvas and not of the window, and then 0.75."""
    with tempfile.TemporaryDirectory() as folder:
        for file in ("app.contract", "app.json", "Cargo.toml", "src/lib.rs", "src/bar.wgsl"):
            made = Path(folder) / file
            made.parent.mkdir(exist_ok=True)
            made.write_text((ROOT / "apps/surface-meter" / file).read_text()
                            .replace("../..", str(ROOT))
                            .replace(f'workspace = "{ROOT}/game"\n', ""))
        with (Path(folder) / "Cargo.toml").open("a") as manifest:
            manifest.write("\n[workspace]\n")
        with Shown(built(cli, folder), "Meter", (700, 500)) as shown:
            def bar(level):
                x, y, w, h = shown.bounds("Input level")
                rows = [y + 2, y + h // 2, y + h - 3]
                edge = x + int(w * level)
                return w < 700 and h == 48 and all(
                    near(shown.pixel(x + 2, row), GREEN)
                    and near(shown.pixel(edge - 4, row), GREEN)
                    and near(shown.pixel(edge + 4, row), GREY)
                    and near(shown.pixel(x + w - 3, row), GREY)
                    for row in rows)

            shown.until("a bar of 0.4", lambda: bar(0.4))
            assert shown.get("Input level").description == "40 percent"
            shown.click(shown.get("High"))
            shown.until("a bar of 0.75", lambda: bar(0.75))
            shown.click(shown.get("Input level"))
            shown.get("Taps 1")
            shown.send("windowsize", "--sync", shown.window, 500, 460)
            shown.until("a narrower canvas", lambda: shown.bounds("Input level")[2] < 500)
            shown.until("a bar of 0.75 there", lambda: bar(0.75))
    print("Meter passed")


def heard(cli):
    with tempfile.TemporaryDirectory() as folder:
        program = probe(cli, folder, 20, 4, (300, 120), False)
        with Shown(program, "Probe", (560, 480)) as shown:
            shown.until("the canvas laid out",
                        lambda: tuple(shown.bounds("Cells"))[2:] == (300, 120))
            x, y, w, h = shown.bounds("Cells")
            shown.until("the clear colour under the cells",
                        lambda: near(shown.pixel(x + w - 3, y + h - 3), (0, 0, 255)))
            assert not near(shown.pixel(x + w + 3, y + 3), (0, 0, 255))
            # The 20 letters of a line end past here, unless their picture was made for the window
            # and scaled down to the canvas.
            line = range(x + 110, x + 200)
            shown.until("letters in their size", lambda: any(
                sum(shown.pixel(at, y + 8)) > 500 for at in line))
            shown.send("mousemove", x + 30, y + 20)
            shown.send("click", 5)
            shown.get("Said wheel y true false")
            shown.send("click", 4)
            shown.get("Said wheel y false false")
            shown.send("click", 1)
            shown.get("Said press 30 20 0 Mouse")
            typed(shown)
            composed(shown)
            shown.click(shown.get("Grow"))
            shown.click(shown.get("Ask"))
            before = shown.until("the draws", lambda: shown.says("Said draws"))
            assert before.endswith("step 2 size 300 120"), before
            # The rest is what this measures, so nothing can end the wait sooner.
            time.sleep(10)
            shown.click(shown.get("Ask"))
            after = shown.until("the draws after the rest",
                                lambda: (now := shown.says("Said draws")) != before and now)
            drawn = int(after.split()[2]) - int(before.split()[2])
            # The question itself asks for a draw.
            assert drawn == 1, (before, after)
            shown.click(shown.get("End"))
            shown.get("Failed The surface panicked: told to end")
            shown.click(shown.get("Grow"))
            # The surface that ended leaves room for four more.
            shown.click(shown.get("Add"))
            for pane in range(1, 5):
                shown.until(f"canvas {pane} of four more", lambda: near(
                    shown.pixel(*corner(shown.bounds(f"More {pane}"))), (0, 0, 255)))
            shown.get("Failed The surface panicked: told to end")
        scripted(cli, Path(folder))
    print("Probe passed")


def typed(shown):
    """Each key has the text of the layout and the modifiers, and so has the wheel."""
    subprocess.run(["setxkbmap", "jp"], check=True)
    strokes(shown, JAPANESE)
    subprocess.run(["setxkbmap", "us", "-variant", "intl", "-option", "compose:menu"], check=True)
    strokes(shown, KEYS)
    # AltGr is no Alt, also when the other Alt rises before it.
    shown.send("keydown", ALTGR)
    shown.send("keydown", ALT)
    shown.get("Said AltLeft true Alt Alt")
    shown.send("keyup", ALT)
    shown.get("Said AltLeft false Alt")
    shown.send("keyup", ALTGR)
    shown.send("keydown", SHIFT)
    shown.get("Said ShiftLeft true Shift Shift")
    shown.send("click", 5)
    shown.get("Said wheel x true false Shift")
    shown.send("keyup", SHIFT)
    shown.get("Said ShiftLeft false Shift")
    subprocess.run(["setxkbmap", "us", "-option", ""], check=True)


def composed(shown):
    """The input method that GTK has built in writes a character by its number."""
    shown.click(shown.get("Type"))
    shown.click(shown.get("Cells"))
    strokes(shown, KEYS[:6])
    for key in ("ctrl", "shift", "u"):
        shown.send("keydown", key)
    shown.get("Said draft u [0, 1]")
    for key in ("u", "shift", "ctrl"):
        shown.send("keyup", key)
    shown.send("key", "3")
    shown.get("Said draft u3 [0, 2]")
    shown.send("key", "Escape")
    shown.get('Said Commit("")')
    shown.send("key", "ctrl+shift+u", "3", "0", "4", "2")
    shown.get("Said draft u3042 [0, 5]")
    shown.send("key", "space")
    shown.get('Said Commit("あ")')
    subprocess.run(["setxkbmap", "us", "-variant", "intl"], check=True)
    shown.send("key", 48)
    shown.get("Said draft ´ [0, 1]")
    shown.send("key", 26)
    shown.get('Said Commit("é")')
    subprocess.run(["setxkbmap", "us", "-variant", ""], check=True)
    shown.click(shown.get("Type"))


def strokes(shown, keys):
    """Presses each key with the one that is held, and reads what the canvas says of it."""
    for held, key, says in keys:
        if held:
            shown.send("keydown", held)
        shown.send("keydown", key)
        shown.get(f"Said {says}")
        shown.send("keyup", key)
        code, _, *rest = says.split(" types ")[0].split(" ")
        shown.get(f"Said {code} false {' '.join(rest)}")
        if held:
            shown.send("keyup", held)


def refuses_another_build(program):
    """A library that is not the one which the app was sealed with is not loaded."""
    library = Path(program).with_name("surface.so")
    whole = library.read_bytes()
    library.write_bytes(whole + b"x")
    refused = subprocess.run([program, "--verify"], text=True, stderr=subprocess.PIPE)
    assert "of another build" in refused.stderr, refused
    library.write_bytes(whole)


def scripted(cli, folder):
    """The same surface in an app whose `app.ts` can send requests, which another program shows."""
    (folder / "app.ts").write_text(SCRIPT)
    contract = (folder / "app.contract").read_text()
    contract = contract.replace("component App:\n", "component App:" + SCRIPT_STATE, 1)
    contract = contract.replace("text `Failed", "text greeting\n      text `Failed")
    (folder / "app.contract").write_text(contract)
    program = built(cli, folder)
    refuses_another_build(program)
    with Shown(program, "Probe", (560, 420)) as shown:
        shown.get("Hello from app.ts")
        shown.click(shown.get("Ask"))
        shown.until("the draws", lambda: shown.says("Said draws"))


def corner(bounds):
    x, y, w, h = bounds
    return x + w - 2, y + h - 2


def panes(cli):
    """Four terminals beside a live Rust query. Each keeps its own lines, size and rest."""
    with tempfile.TemporaryDirectory() as folder:
        folder = Path(folder)
        (folder / "app.contract").write_text(PANES)
        (folder / "app.json").write_text(json.dumps({
            "app": {"id": "org.exact3.panes", "name": "Panes"}, "host": {"linux": {}},
            "surfaces": {"terminal": "terminal_view::Terminal"}}))
        (folder / "Cargo.toml").write_text(f"""[dependencies]
terminal-view = {{ path = "{ROOT}/apps/surface-terminal" }}
""")
        (folder / "app.rs").write_text(QUERY)
        with Shown(built(cli, folder), "Panes", (1080, 860)) as shown:
            drive_panes(shown)
    print("Panes passed")


def drive_panes(shown):
    def press(name):
        shown.click(shown.get(name))

    def runs(pane):
        """The title that the pane's own thread gives, and the picture of its lines."""
        shown.get(f"shell {pane}: 10000 lines")
        shown.until(f"lines of pane {pane}", lambda: len(set(shown.picture(f"Shell {pane}"))) > 2)

    def still(*names):
        """The pictures of these canvases once they stay as they are for half a second."""
        def read():
            before = [shown.picture(name) for name in names]
            time.sleep(0.5)
            return before if before == [shown.picture(name) for name in names] else None
        return shown.until(f"rest of {names}", read)

    shown.get("Rust counts 1")
    runs(1)
    press("Open")
    shown.get("Rust counts 2")
    runs(2)
    # Each goes on with its own lines.
    for pane in ("Shell 1", "Shell 2"):
        before = shown.picture(pane)
        shown.until(f"new lines in {pane}", lambda: shown.picture(pane) != before)
    press("Rest")
    first, second = still("Shell 1", "Shell 2")
    # What an input method writes comes once, so one Backspace takes it back.
    press("Shell 2")
    [plain] = still("Shell 2")
    shown.send("key", "ctrl+shift+u", "3", "0", "4", "2", "space")
    shown.until("a typed letter", lambda: shown.picture("Shell 2") != plain)
    assert still("Shell 2") != [plain]
    shown.send("key", "BackSpace")
    shown.until("the prompt without it", lambda: still("Shell 2") == [plain])
    first, second = still("Shell 1", "Shell 2")
    # The wheel turns one of them alone.
    x, y, w, h = shown.bounds("Shell 2")
    shown.send("mousemove", x + w // 2, y + h // 2, "click", "--repeat", 3, 4)
    shown.until("a scrolled pane", lambda: shown.picture("Shell 2") != second)
    first_now, scrolled = still("Shell 1", "Shell 2")
    assert first_now == first
    # Without the other pane this one is wider. Its neighbour comes back as it was.
    press("Cover")
    shown.until("a wider pane", lambda: shown.bounds("Shell 2")[2] > w * 3 // 2)
    still("Shell 2")
    press("Cover")
    shown.until("both panes", lambda: shown.bounds("Shell 2")[2] == w)
    assert still("Shell 1", "Shell 2") == [first, scrolled]
    # A message reaches every canvas of its name, so both show their newest lines again.
    x, y, w, h = shown.bounds("Shell 1")
    shown.send("mousemove", x + w // 2, y + h // 2, "click", "--repeat", 3, 4)
    shown.until("the other pane scrolled", lambda: shown.picture("Shell 1") != first)
    press("Newest")
    shown.until("the newest lines in both panes", lambda: still("Shell 1", "Shell 2") == [first, second])
    press("Rest")
    for pane in (3, 4):
        press("Open")
        runs(pane)
    shown.get("Rust counts 4")
    # A pane can take the place that another gives up in the same turn.
    press("Swap")
    runs(5)
    press("Open")
    shown.get('At most 4 app surfaces can be mounted at a time. Remove one before showing "terminal".')
    shown.get("Rust counts 5")
    press("Close 6")
    press("Close 2")
    shown.get("Rust counts 3")
    press("Open")
    runs(7)
    for pane in (3, 4, 5, 7):
        before = shown.picture(f"Shell {pane}")
        shown.until(f"new lines in pane {pane}", lambda: shown.picture(f"Shell {pane}") != before)


GAME = """
type Marker = { at: number }
component App:
  state away = false
  resource marker = exactSurface("arena") as shape Marker
  action left:
    postMessage("left", "arena")
  action right:
    postMessage("right", "arena")
  action hide:
    away = !away
  view:
    main padding=20 gap=8 display="flex" flex-direction="column":
      canvas surface=arena() display=(away ? "none" : "flex") width=320 height=180 aria-label="Board"
      text `At ${marker.at}`
      button "Left" press=left
      button "Right" press=right
      button "Hide" press=hide
"""


def game(cli):
    """The app's own game draws, hears the page and a key, answers the page, rests and stands still while
    it is hidden."""
    with tempfile.TemporaryDirectory() as folder:
        folder = Path(folder)
        (folder / "app.contract").write_text(GAME)
        (folder / "app.json").write_text(json.dumps({
            "app": {"id": "org.exact3.arena", "name": "Arena"},
            "host": {"linux": {}}, "worlds": {"arena": "exact-game-starter-2d"}}))
        program = built(cli, folder)
        refuses_another_build(program)
        assert not plays_sound(program)
        with Shown(program, "Arena", (560, 420), {"XDG_DATA_HOME": str(folder / "data")}) as shown:
            def puck():
                """The left edge of the orange marker on the middle line of the canvas."""
                x, y, w, h = shown.bounds("Board")
                line = (near(shown.pixel(x + at, y + h // 2), (252, 106, 68)) for at in range(w))
                return next((at for at, orange in enumerate(line) if orange), None)

            shown.get("At 0")
            start = shown.until("the marker", puck)
            shown.click(shown.get("Right"))
            shown.get("At 4")
            shown.until("the marker on its way", lambda: (puck() or 0) > start)
            shown.click(shown.get("Board"))
            shown.send("keydown", "Right")
            shown.get("At 160")
            shown.send("keyup", "Right")
            shown.until("a game at rest", lambda: shown.paints(0.5) == 0)
            stop = puck()
            shown.click(shown.get("Hide"))
            shown.until("no canvas", lambda: shown.says("Board") is None)
            # The game has this message and takes no step for it.
            shown.click(shown.get("Left"))
            time.sleep(1)
            assert shown.says("At ") == "At 160"
            shown.click(shown.get("Hide"))
            shown.get("At 156")
            shown.until("the marker on its way back", lambda: (puck() or stop) < stop)
            shown.until("a game at rest again", lambda: shown.paints(0.5) == 0)
    print("Game passed")


KEPT = """
type Seen = { at: number, art: number }
component App:
  state shown = true
  mutation answer as shape string
  resource seen = exactSurface("arena") as shape Seen
  action right:
    postMessage("right", "arena")
  action swap:
    shown = !shown
  action ask:
    send answer = requestPermission("accelerometer", "arena")
  view:
    main padding=20 gap=8 display="flex" flex-direction="column":
      if shown:
        canvas surface=arena() width=320 height=180 aria-label="Board"
      text `At ${seen.at}, art ${seen.art}`
      text `Sensor ${answer ?? "unasked"}`
      button "Right" press=right
      button "Swap" press=swap
      button "Shake" press=ask
"""

KEPT_MANIFEST = """[workspace]
[package]
name = "kept-game"
version = "0.1.0"
edition = "2021"
[package.metadata.exact.world]
renderer = "baked"
assets = true
[dependencies]
exact-game-2d = { path = "ROOT/game/2d" }
exact-game-audio = { path = "ROOT/game/audio" }
exact-game-audio-player = { path = "ROOT/game/player" }
exact-game-core = { path = "ROOT/game/core" }
exact-game-hosted = { path = "ROOT/game/hosted" }
exact-game-input = { path = "ROOT/game/input" }
exact-game-render-core = { path = "ROOT/game/render-core" }
exact-game-session = { path = "ROOT/game/session" }
exact-game-sound = { path = "ROOT/game/sound" }
exact-gpu-device = { path = "ROOT/gpu/device" }
[dev-dependencies]
exact-game-bake = { path = "ROOT/game/bake" }
"""

KEPT_GAME = r"""use exact_game_2d::{Atlas, Shape, Sprites};
use exact_game_audio::{self as audio, Audio, Envelope, Oscillator, SoundId, Source, Wave};
use exact_game_core::math::{Pose, Vec3};
use exact_game_core::*;
use exact_game_hosted::exact_game_host::{Origin, Refusal};
use exact_game_hosted::HostedWorld;
use exact_game_session::{Origin as Start, Renderer, Session};
use exact_gpu_device::Capabilities;

mod sound;

const STEP: SoundId = SoundId::named("kept.step");

#[derive(Clone, Copy, Debug, Default, PartialEq, Data)]
pub struct Args {
    pub paused: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Data)]
pub struct Dot {
    pub at: i32,
}
components! {
    saved: [Dot],
}

pub struct Kept;
impl Game for Kept {
    type Args = Args;
    fn registration() -> Registration {
        Registration::new()
            .hz(60)
            .pause("paused")
            .list(list())
            .list(audio::list())
            .list(exact_game_2d::list())
            .list(exact_game_render_core::list())
    }
    fn setup(world: &mut World, _: &Args) {
        world.spawn((Dot { at: 0 }, Transform(Pose::IDENTITY)));
    }
    fn tick(world: &mut World, input: &Input, _: &Args) {
        let words = input.messages().iter().filter(|m| m.topic == "right").count() as i32;
        let steps = words - i32::from(input.player(Player(0)).pressed("left"));
        if steps == 0 {
            return;
        }
        let dot = world.query::<&Dot>().iter().next().map(|(entity, _)| entity).unwrap();
        world.require_mut::<Dot>(dot).at += steps;
        let at = world.require::<Dot>(dot).at;
        world.require_mut::<Transform>(dot).0.translation = Vec3::new(at as f32 * 0.25, 0.0, 0.0);
        audio::play(world, STEP);
    }
    fn view(read: &Read, view: &mut ViewTick) {
        view.camera(Camera::new(Pose::IDENTITY, Lens::orthographic(4.0)));
        read.query::<&Dot>().for_each_entity(|entity, _| {
            view.look(entity, Shape::circle(0.5, [252, 106, 68, 255]));
        });
    }
}

pub fn producers(renderer: &mut Renderer) {
    renderer.add(Sprites::new(Atlas::flat(1, 1, &[[255; 4]])).shapes());
}

fn sounds() -> Audio {
    let step = Oscillator {
        wave: Wave::Sine,
        hz: 392.0,
        seconds: 0.4,
        envelope: Envelope { attack: 0.002, decay: 0.05, sustain: 0.6, release: 0.05 },
    };
    Audio::new().sound("kept.step", Source::Oscillator(step))
}

pub fn hosted_world(_: &str, _: Option<&[u8]>) -> Result<HostedWorld, Refusal> {
    Err(Refusal("this game needs its assets".into()))
}

pub fn hosted_world_with_assets(
    _: &str,
    bundle: Option<&[u8]>,
    assets: Option<&[u8]>,
    _: Capabilities,
) -> Result<HostedWorld, Refusal> {
    let art = *assets.and_then(<[u8]>::last).ok_or_else(|| Refusal("no assets".into()))?;
    world(bundle, art, Capabilities::default(), false)
}

pub fn world(
    bundle: Option<&[u8]>,
    art: u8,
    capabilities: Capabilities,
    eager: bool,
) -> Result<HostedWorld, Refusal> {
    let refused = |why: exact_game_session::Refusal| Refusal(why.to_string());
    let mut session = Session::new(0, 0);
    if bundle.is_some() {
        session.record_shader_selections().map_err(Refusal)?;
    }
    let args = data::encode(&Args { paused: false });
    let identity = Identity { logic: 7, content: 0 };
    let start = Start::of::<Kept>(identity, args, 1, producers);
    let renderer = move |generation, lifetime| {
        let mut renderer = Renderer::new(capabilities, generation, lifetime);
        if eager {
            renderer.materialize_pipelines();
        }
        renderer
    };
    session.make_with(|| Ok(start), renderer).map_err(refused)?;
    let mut keys = exact_game_input::Bindings::new();
    keys.bind_action(Player(0), "left", "MouseBack").expect("free button");
    session.devices(keys).map_err(refused)?;
    let shaders = bundle.map(<[u8]>::to_vec);
    let mut told = None;
    Ok(sound::hosted(session, shaders, &sounds())?
        .with_posts(command)
        .with_record(move |sim| {
            let at = sim.world().query::<&Dot>().iter().next().map(|(_, dot)| dot.at);
            (told.replace(at) != Some(at))
                .then(|| format!("{{\"at\":{},\"art\":{art}}}", at.unwrap_or(0)))
        }))
}

fn command(_: Origin, text: &str) -> Result<Inbound, Refusal> {
    match text {
        "right" => Ok(Inbound { topic: text.into(), payload: data::encode(&1u32) }),
        _ => Err(Refusal(format!("no command {text:?}; send right"))),
    }
}
"""

KEPT_BAKE = r"""use exact_game_bake::*;
use exact_game_hosted::exact_game_host::ViewFacts;

fn main() -> Result<(), String> {
    let spec = BakeSpec {
        name: "kept-game",
        renderer: RendererKind::Standard,
        producers: kept_game::producers,
        make_world: |caps, eager| kept_game::world(None, 0, caps, eager),
        view: ViewFacts { points: [320.0, 180.0], scale: 1.0, safe: [0.0; 4] },
        frames: 8,
        period_ns: 16_666_667,
        probes: &[],
        compute_shaders: None,
        render_shaders: None,
    };
    let args: Vec<_> = std::env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["--bake-assets", file] => {
            std::fs::write(file, b"EXASBND1\x01\0\0\0\x07").map_err(|e| e.to_string())
        }
        ["--verify", target, file, ..] => {
            let bundle = std::fs::read(file).map_err(|e| e.to_string())?;
            verify_bundle(&spec, &bundle, TargetKind::parse(target)?).map(drop)
        }
        ["--contract", target, file, "--meta", meta, ..] => {
            let report = bake_spec(&spec, TargetKind::parse(target)?)?;
            write_meta(meta.as_ref(), &report)?;
            write_bundle(file.as_ref(), &report)
        }
        _ => Err("unknown arguments".into()),
    }
}
"""

# Takes sound at the speed of a real output and makes the file `heard` once some of it is no silence.
OUTPUT = """import pathlib, sys, time
while part := sys.stdin.buffer.read(19200):
    if any(part):
        pathlib.Path(sys.argv[1]).touch()
    time.sleep(0.05)
"""


def kept(cli):
    """A game of the app's own crate is heard, reads its baked asset, takes the back button of a mouse, and
    goes on where it was after its canvas left and after a restart."""
    with tempfile.TemporaryDirectory() as folder:
        folder = Path(folder)
        for part in ("src", "examples"):
            (folder / part).mkdir()
        (folder / "app.contract").write_text(KEPT)
        (folder / "app.json").write_text(json.dumps({
            "app": {"id": "org.exact3.kept", "name": "Kept"},
            "host": {"linux": {}}, "worlds": {"arena": "kept-game"}}))
        (folder / "Cargo.toml").write_text(KEPT_MANIFEST.replace("ROOT", str(ROOT)))
        (folder / "src/lib.rs").write_text(KEPT_GAME)
        # The guide's own example.
        guide = (ROOT / "game/guide/CRATES.md").read_text().split("## Play sound in an app\n")[1]
        (folder / "src/sound.rs").write_text(guide.split("```rust\n")[1].split("```")[0])
        (folder / "examples/bake_shaders.rs").write_text(KEPT_BAKE)
        # The versions that the engine's own games have. Cargo adds this crate to them.
        shutil.copy(ROOT / "game/Cargo.lock", folder)
        subprocess.run(["cargo", "metadata", "--format-version=1"], cwd=folder, check=True,
                       stdout=subprocess.DEVNULL)
        heard, output, settings = folder / "heard", folder / "output.py", folder / "asound.conf"
        output.write_text(OUTPUT)
        settings.write_text(f"""pcm.silent {{ type null }}
pcm.!default {{
    type file
    slave.pcm silent
    format raw
    file "|{sys.executable} {output} {heard}"
}}
""")
        report = reported(cli, folder, "--release")
        program = report["product_path"]
        assert plays_sound(program)
        depends = subprocess.run(["dpkg-deb", "--field", report["debian_package"], "Depends"],
                                 check=True, text=True, stdout=subprocess.PIPE).stdout
        assert "libasound2t64" in depends, depends
        env = {"XDG_DATA_HOME": str(folder / "data"), "ALSA_CONFIG_PATH": str(settings)}
        with Shown(program, "Kept", (560, 480), env) as shown:
            shown.get("At 0, art 7")
            assert not heard.exists()
            shown.click(shown.get("Right"))
            shown.get("At 1, art 7")
            shown.until("a sound", heard.exists)
            shown.click(shown.get("Shake"))
            shown.get("Sensor unavailable")
            # The next canvas of the game goes on from the save of this one.
            shown.click(shown.get("Swap"))
            shown.until("no canvas", lambda: shown.says("Board") is None)
            shown.click(shown.get("Swap"))
            shown.get("Board")
            shown.click(shown.get("Right"))
            shown.get("At 2, art 7")
            shown.click(shown.get("Right"))
            shown.get("At 3, art 7")
        with Shown(program, "Kept", (560, 480), env) as shown:
            shown.get("At 3, art 7")
            x, y, w, h = shown.bounds("Board")
            shown.send("mousemove", x + w // 2, y + h // 2, "click", 8)
            shown.get("At 2, art 7")
    print("Kept passed")


MODELS = """
component App:
  state shown = true
  mutation model as shape bool
  action load(name: string):
    send model = loadModel("arena", "stage", `SITE/${name}.model`)
  action clear:
    send model = unloadModel("arena", "stage")
  action swap:
    shown = !shown
  action open:
    shown = true
    send model = loadModel("arena", "stage", "SITE/still.model")
  view:
    main padding=20 gap=8 display="flex" flex-direction="column":
      if shown:
        canvas surface=arena() width=320 height=180 aria-label="Board"
      text `Model ${pending(model) ? "pending" : (model ?? false) ? "loaded" : "none"}`
      text match failure(model) { case some(why) => `Refused: ${why.message}`, case none => "Fine" }
      button "Load" press=load("still")
      button "Missing" press=load("missing")
      button "Stall" press=load("stalled")
      button "Clear" press=clear
      button "Swap" press=swap
      button "Open" press=open
"""


def models(cli):
    """A page fills, empties and fills again the place of a game on a canvas of any name. A request whose
    canvas leaves fails, and the action that shows the next canvas also loads its model. A page at rest shows
    that a download ended."""
    with tempfile.TemporaryDirectory() as folder:
        folder = Path(folder)
        site, app = folder / "site", folder / "app"
        site.mkdir()
        app.mkdir()
        certificate(site)
        (site / "still.glb").write_bytes(triangle())
        subprocess.run(["cargo", "run", "--locked", "--manifest-path", ROOT / "game/Cargo.toml", "-p",
                        "exact-game-model-preview", "--example", "convert", site / "still.glb"], check=True)
        asked, release = [], threading.Event()
        server = serve(site, asked, release)
        (app / "app.contract").write_text(
            MODELS.replace("SITE", f"https://localhost:{server.server_port}"))
        (app / "app.json").write_text(json.dumps({
            "app": {"id": "org.exact3.models", "name": "Models"},
            "host": {"linux": {}}, "worlds": {"arena": "exact-game-model-preview"}}))
        env = {"XDG_DATA_HOME": str(folder / "data"), "SSL_CERT_FILE": str(site / "ca.pem")}
        try:
            with Shown(built(cli, app), "Models", (560, 560), env) as shown:
                def lit():
                    """The bright pixels of the canvas, which only the model draws."""
                    data = shown.picture("Board")
                    return sum(min(pixel) > 100 for pixel in zip(data[0::4], data[1::4], data[2::4]))

                def press(name):
                    shown.click(shown.get(name))

                shown.get("Model none")
                shown.until("an empty stage", lambda: lit() == 0)
                for _ in range(2):
                    press("Load")
                    shown.get("Model loaded")
                    shown.until("the model", lambda: lit() > 200)
                    press("Clear")
                    shown.get("Model none")
                    shown.until("an empty stage again", lambda: lit() == 0)
                press("Missing")
                shown.get("Refused: The server did not return a model (HTTP 404).")
                press("Stall")
                shown.until("the request", lambda: "/stalled.model" in asked)
                press("Swap")
                shown.get("Refused: Game canvas `arena` closed before the request finished.")
                press("Open")
                shown.get("Model loaded")
                shown.until("the model on the next canvas", lambda: lit() > 200)
                asked.clear()
                press("Stall")
                shown.until("the second request", lambda: "/stalled.model" in asked)
                shown.until("a game at rest", lambda: shown.paints(0.5) == 0)
                release.set()
                shown.until("the failure", lambda: shown.says("Refused: The model did not arrive"))
        finally:
            release.set()
            server.shutdown()
    print("Models passed")


def pace(cli):
    with tempfile.TemporaryDirectory() as folder:
        program = probe(cli, folder, 200, 60, (1600, 1020), True)
        with Shown(program, "Probe", (1700, 1300)) as shown:
            time.sleep(8)
            shown.click(shown.get("Ask"))
            told = shown.until("the draws", lambda: shown.says("Said draws"))
            print(f"{int(told.split()[2]) / 5:.1f} pictures a second")


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "--pace":
        pace(str(Path(sys.argv[2]).resolve()))
    elif len(sys.argv) == 3 and sys.argv[1] == "--game":
        game(str(Path(sys.argv[2]).resolve()))
        kept(str(Path(sys.argv[2]).resolve()))
    elif len(sys.argv) == 3 and sys.argv[1] == "--models":
        models(str(Path(sys.argv[2]).resolve()))
    elif len(sys.argv) == 3 and sys.argv[1] == "--panes":
        panes(str(Path(sys.argv[2]).resolve()))
    elif len(sys.argv) == 2:
        cli = str(Path(sys.argv[1]).resolve())
        meter(cli)
        heard(cli)
        panes(cli)
        game(cli)
        kept(cli)
    else:
        sys.exit("usage: surface_test.py [--game | --models | --panes | --pace] exact")
