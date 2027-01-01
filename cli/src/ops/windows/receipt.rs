//! What the window last presented on the private desktop.
use contract_syntax::Step;
use exact_session::cli::{web_test::Problem, Canvas, WindowsInput};
use serde::Deserialize;
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub(super) fn stage_displays(
    display: Option<&Path>,
    data: &Path,
    vars: &mut Vec<(std::ffi::OsString, std::ffi::OsString)>,
) -> io::Result<()> {
    const BOUNDS: &str = "EXACT_TEST_DESKTOP_BOUNDS";
    vars.retain(|(name, _)| !name.eq_ignore_ascii_case(BOUNDS));
    if let Some(path) = display {
        let manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(path.join("screens.json"))?)?;
        vars.push((BOUNDS.into(), manifest[0].to_string().into()));
        for file in fs::read_dir(path)? {
            let file = file?;
            fs::rename(file.path(), data.join(file.file_name()))?;
        }
    }
    Ok(())
}

pub(super) fn display_calls(
    plan: &exact_plan::Plan,
    map: &contract::SourceMap,
) -> std::collections::BTreeSet<String> {
    let mut calls = std::collections::BTreeSet::new();
    if !plan.modules.iter().any(|row| {
        plan.str(row.package) == "local/screen-capture"
            && plan.str(row.declared) == "captureScreens"
    }) {
        return calls;
    }
    calls.insert("captureScreens".into());
    // The plan keeps the declared name. Each source can import it under a different alias.
    for (_, text) in map
        .compiled_sources()
        .filter(|(_, text)| text.contains("captureScreens"))
    {
        let Ok(file) = contract_syntax::parse(text) else {
            continue;
        };
        for import in file
            .uses
            .iter()
            .filter(|u| u.path == "local/screen-capture")
        {
            for name in &import.names {
                if name.name == "captureScreens" {
                    calls.extend(name.alias.iter().cloned());
                }
            }
        }
    }
    calls
}

/// Left, top, right and bottom, in logical pixels.
type Edges = [i32; 4];

#[derive(Clone, Deserialize)]
pub(super) struct Target {
    id: String,
    pub node: u32,
    pub focused: bool,
    pub disabled: bool,
    pub editable: bool,
    canvas: bool,
    point: (i32, i32),
    pub text: String,
    /// The box of each fragment, and the part of it that the page shows.
    boxes: Vec<(Edges, Edges)>,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Cover {
    Password,
    Document,
    Drawing,
    /// A canvas that stopped drawing.
    Ended,
}

/// The test program writes one of these after it presents.
#[derive(Clone, Deserialize)]
pub(super) struct Frame {
    pub window: usize,
    /// Number of input transitions presented, or None if the window discarded one.
    delivered: Option<usize>,
    pub state: Option<State>,
    refusal: Option<Refusal>,
    /// The message that asks for a still window, and the request that the window now answers.
    pub hold: u32,
    pub keyboard: u32,
    pub held: Option<usize>,
    /// Another number once the page has changed or has a message for the window about a field.
    pub version: u64,
    /// False when the presenter supplies the crop under the native child windows.
    pub bitmap: bool,
    /// Physical pixels in a logical one.
    scale: (f32, f32),
    pub targets: Vec<Target>,
    unpainted: std::collections::BTreeMap<String, String>,
    last_error: Option<String>,
    /// The testIds of the password fields, which are no targets.
    passwords: Vec<String>,
    covers: Vec<(Cover, Edges)>,
    page: Option<Page>,
    #[serde(default)]
    canvases: Vec<Drawn>,
    #[serde(skip)]
    pub since: usize,
}

#[derive(Clone, Deserialize)]
struct Page {
    logical: [u32; 2],
    physical: [u32; 2],
    visible: bool,
    minimized: bool,
    route: String,
    painted: bool,
    mounted: usize,
    texts: Vec<String>,
    changes: Vec<[u32; 3]>,
}

/// What a Rust canvas reported. The step and the reason are empty while it draws.
#[derive(Clone, Deserialize)]
struct Drawn {
    name: String,
    adapter: String,
    step: String,
    reason: String,
}

const STEPS: [&str; 6] = [
    "module",
    "adapter",
    "device",
    "fixture",
    "first-frame",
    "later-frame",
];

/// Every reason that a receipt can give. Anything else is `unknown`, so no text of the app passes.
const REASONS: [(&str, &str); 18] = [
    ("missing", "The test program has no verified surface.dll."),
    ("load", "Windows could not load surface.dll."),
    ("limit", "The window already had four canvases."),
    (
        "no-drawer",
        "`surfaces` in app.json names no Rust type for it.",
    ),
    ("refused", "The app's drawing code returned an error."),
    ("panic", "The app's drawing code panicked."),
    (
        "no-loader",
        "Windows has no Vulkan loader (vulkan-1.dll). Install a graphics driver.",
    ),
    (
        "no-driver",
        "The Vulkan loader found no driver that works. Install a graphics driver or register a software driver.",
    ),
    (
        IGNORED,
        "The Vulkan loader found no driver. It ignores VK_DRIVER_FILES and VK_ICD_FILENAMES because this process is elevated. Register the driver's manifest under HKLM\\SOFTWARE\\Khronos\\Vulkan\\Drivers.",
    ),
    (
        "unsuitable",
        "No adapter has the Vulkan 1.1 features that a canvas needs.",
    ),
    ("not-opened", "The driver did not open a device."),
    ("shaders", "The device did not accept the canvas's shaders."),
    (
        "denied",
        "No fs.read grant in app.json covers the last file that it asked for.",
    ),
    (
        "unavailable",
        "The last file that it asked for did not open.",
    ),
    ("no-room", "The canvas has no room to draw."),
    ("gpu-refused", "The driver refused a command."),
    ("gpu-fault", "The driver reported a fault."),
    ("gpu-timeout", "The driver did not finish in time."),
];
const IGNORED: &str = "driver-variables-ignored";

impl Drawn {
    /// `ignored` says that the loader ignores a variable which names a driver.
    fn told(&self, ignored: bool) -> Canvas {
        let code = match self.reason.as_str() {
            "no-driver" if ignored => IGNORED,
            code => code,
        };
        let failed = (!self.step.is_empty()).then(|| {
            let step = STEPS.into_iter().find(|step| *step == self.step);
            let (reason, words) = REASONS.into_iter().find(|row| row.0 == code).unwrap_or((
                "unknown",
                "The reason is unknown. Rebuild with matching Windows host source.",
            ));
            (step.unwrap_or("unknown"), reason, words.to_owned())
        });
        Canvas {
            name: format!("{:.80}", self.name),
            adapter: format!("{:.200}", self.adapter),
            failed,
        }
    }
}

/// The canvases in the last frame that the window wrote, each once.
pub(super) fn canvases(shown: &Path, ignored: bool) -> Vec<Canvas> {
    let read = || fs::read(shown).map_err(|e| retry(&e) && shown.exists());
    let mut bytes = read();
    for _ in 0..50 {
        if !matches!(bytes, Err(true)) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
        bytes = read();
    }
    let frame = bytes.ok().and_then(|b| serde_json::from_slice(&b).ok());
    let drawn = frame.map_or(Vec::new(), |frame: Frame| frame.canvases);
    let mut told = Vec::new();
    for canvas in drawn.iter().map(|canvas| canvas.told(ignored)) {
        let reported = canvas.failed.is_some() || !canvas.adapter.is_empty();
        if reported && !told.contains(&canvas) {
            told.push(canvas);
        }
    }
    told
}

/// Keep the last lines that the app printed as errors. False if it printed none.
pub(super) fn keep_errors(from: &Path, to: &Path) -> io::Result<bool> {
    use std::io::{Read, Seek, SeekFrom};
    const LINES: usize = 20;
    const BYTES: u64 = 64 * 1024;
    let mut file = match fs::File::open(from) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    let start = file.metadata()?.len().saturating_sub(BYTES);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.take(BYTES).read_to_end(&mut bytes)?;
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<_> = text.trim_end().lines().collect();
    if lines.is_empty() {
        return Ok(false);
    }
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder)?;
    }
    let last = &lines[lines.len().saturating_sub(LINES)..];
    fs::write(to, last.join("\n") + "\n")?;
    Ok(true)
}

#[derive(Clone, Deserialize)]
pub(super) struct State {
    focus: String,
    revision: u64,
    active: Option<bool>,
}

#[derive(Clone, Deserialize)]
struct Refusal {
    reason: String,
    state: State,
}

impl Frame {
    pub fn check_client(&self, width: u32, height: u32, crop: Crop) -> Result<(), Problem> {
        if self.page.as_ref().map(|p| p.physical) != Some([width, height]) {
            return Err(Problem::Incomplete(
                "The window changed size during the screenshot.".into(),
            ));
        }
        crop_rows(width as usize * height as usize, width as usize, crop).map(drop)
    }

    pub fn delivery(&self, seen: Option<&State>) -> Result<usize, Problem> {
        if let Some(count) = self.delivered {
            return Ok(count);
        }
        let Some(Refusal { reason, state }) = &self.refusal else {
            return Err(Problem::Failed(
                "Windows refused the input without a reason. Rebuild with matching Windows host source.".into(),
            ));
        };
        let activation = |active| match active {
            Some(true) => "active",
            Some(false) => "inactive",
            None => "unknown",
        };
        let mut why = format!("Windows refused the input. {reason}");
        if let Some(last) = seen {
            why.push_str(&format!(
                " From the last frame read to input arrival, page focus {} → {}, page revision {} → {}, window {} → {}.",
                last.focus, state.focus, last.revision, state.revision, activation(last.active), activation(state.active)
            ));
        } else {
            why.push_str(&format!(
                " Page focus {}, page revision {}, window {}.",
                state.focus,
                state.revision,
                activation(state.active)
            ));
        }
        Err(Problem::Failed(why))
    }

    pub fn change_count(&self) -> usize {
        self.page.as_ref().map_or(0, |page| page.changes.len())
    }
}

fn missing(frame: &Frame, id: &str) -> String {
    let mut why = format!("No painted element has testId {id:?}.");
    if let Some(reason) = frame.unpainted.get(id) {
        why.push_str(&format!(" Mounted but {reason}."));
    } else if frame.passwords.iter().any(|name| name == id) {
        why.push_str(" Mounted but private.");
    } else {
        why.push_str(" The page has no element with this testId.");
    }
    const LIMIT: usize = 12;
    let ids: std::collections::BTreeSet<_> = frame.targets.iter().map(|t| &t.id).collect();
    if ids.is_empty() {
        why.push_str(" No testIds are painted.");
    } else {
        let names = ids
            .iter()
            .take(LIMIT)
            .map(|name| format!("{:?}", format!("{name:.80}")))
            .collect::<Vec<_>>();
        why.push_str(&format!(" Painted testIds include {}", names.join(", ")));
        if ids.len() > LIMIT {
            why.push_str(&format!(" and {} more", ids.len() - LIMIT));
        }
        why.push('.');
    }
    if let Some(page) = &frame.page {
        let [w, h] = page.logical;
        let [pw, ph] = page.physical;
        let visibility = if page.visible { "visible" } else { "hidden" };
        let state = if page.minimized {
            "minimized"
        } else {
            "not minimized"
        };
        why.push_str(&format!(" At the last presentation on {:?}, the window was {visibility} and {state}. Content measured {w}×{h} logical pixels ({pw}×{ph} physical pixels).", page.route));
        if !page.painted {
            why.push_str(&format!(
                " The page is empty ({} mounted elements).",
                page.mounted
            ));
        } else if !page.texts.is_empty() {
            let texts = page
                .texts
                .iter()
                .map(|s| format!("{s:?}"))
                .collect::<Vec<_>>();
            why.push_str(&format!(" Painted text includes {}.", texts.join(", ")));
        }
        let mut changes = page.changes.iter().skip(frame.since).peekable();
        if changes.peek().is_some() {
            why.push_str(" Client changes since the previous step (physical pixels)");
            for [w, h, dpi] in changes {
                why.push_str(&format!(" → {w}×{h} at {dpi} DPI"));
            }
            why.push('.');
        } else {
            why.push_str(" No resize or DPI change since the previous step.");
        }
    }
    if let Some(error) = &frame.last_error {
        why.push_str(&format!(" Last error was {error:?}."));
    }
    why
}

pub(super) fn target<'a>(frame: &'a Frame, id: &str) -> Result<&'a Target, String> {
    let mut found = frame.targets.iter().filter(|t| t.id == id);
    let first = found.next().ok_or_else(|| missing(frame, id))?;
    if found.next().is_some() {
        return Err(format!("Multiple painted targets have testId {id:?}."));
    }
    Ok(first)
}

fn point(frame: &Frame, id: &str) -> Result<(i32, i32), String> {
    let (x, y) = target(frame, id)?.point;
    if !(0..=32767).contains(&x) || !(0..=32767).contains(&y) {
        return Err(format!("{id:?} is outside the pointer range."));
    }
    Ok((x, y))
}

/// Only typing can acquire focus. An explicit key press must find it there.
pub(super) fn ready(
    frame: &Frame,
    id: &str,
    input: &WindowsInput<'_>,
    tapped: bool,
) -> Result<bool, String> {
    let t = target(frame, id)?;
    if let WindowsInput::Drag(Step::Drag { from, to, .. }) = input {
        place(frame, id, *from)?;
        if let Some((name, offset)) = to {
            place(frame, name, *offset)?;
        }
    }
    if t.canvas && matches!(input, WindowsInput::Type(_, true)) {
        return Err(format!(
            "Omit `append` for {id:?}. A canvas receives text at its cursor."
        ));
    }
    let edit = matches!(input, WindowsInput::Type(..));
    let key = matches!(input, WindowsInput::Key { phase, .. } if *phase != Some("up"));
    if (edit || key) && t.disabled {
        return Err(format!("{id:?} is disabled."));
    }
    if edit && !t.editable {
        return Err(format!(
            "Use a writable field or a canvas with inputmode=\"text\" for {id:?}."
        ));
    }
    if !t.focused && (key || tapped) {
        return Err(format!("{id:?} does not have keyboard focus."));
    }
    Ok(edit && !t.focused)
}

/// Each transition waits for a presentation before the next one can be sent.
#[derive(Debug, PartialEq)]
pub(super) enum Event<'a> {
    Down(isize),
    Move(isize),
    Up(isize),
    Edit(u32, &'a str, bool),
    Key(u32, isize),
}

fn packed(x: i32, y: i32) -> isize {
    (x & 0xffff | y << 16) as isize
}

type Point = (f64, f64);

fn place(frame: &Frame, id: &str, at: Option<Point>) -> Result<Point, String> {
    let Some((x, y)) = at else {
        let (x, y) = point(frame, id)?;
        return Ok((x.into(), y.into()));
    };
    let target = target(frame, id)?;
    let Some(&([left, top, ..], [l, t, r, b])) = target.boxes.first() else {
        return Err(format!("No visible box for {id:?}."));
    };
    let (x, y) = (x + f64::from(left), y + f64::from(top));
    if !(f64::from(l)..f64::from(r)).contains(&x) || !(f64::from(t)..f64::from(b)).contains(&y) {
        return Err(format!("Choose a visible point inside {id:?}."));
    }
    Ok((x * f64::from(frame.scale.0), y * f64::from(frame.scale.1)))
}

fn position((x, y): Point) -> Result<isize, Problem> {
    let valid = |n: f64| (-32768. ..=32767.).contains(&n.round());
    if !valid(x) || !valid(y) {
        return Err(Problem::Failed(
            "The drag leaves the Windows pointer range.".into(),
        ));
    }
    Ok(packed(x.round() as i32, y.round() as i32))
}

pub(super) fn drive<'a>(
    frame: &Frame,
    id: &str,
    input: WindowsInput<'a>,
    mut send: impl FnMut(Event<'a>) -> Result<(), Problem>,
) -> Result<(), Problem> {
    let t = target(frame, id).map_err(Problem::Failed)?;
    let pause = |ms: Option<f64>| {
        if let Some(ms) = ms {
            std::thread::sleep(Duration::from_secs_f64(ms / 1000.));
        }
    };
    match input {
        WindowsInput::Tap => {
            let (x, y) = point(frame, id).map_err(Problem::Failed)?;
            send(Event::Down(packed(x, y)))?;
            send(Event::Up(packed(x, y)))
        }
        WindowsInput::Type(text, append) => send(Event::Edit(t.node, text, append)),
        WindowsInput::Key {
            code,
            phase,
            duration,
        } => {
            let key = code as isize;
            if phase != Some("up") {
                send(Event::Key(t.node, key))?;
                pause(duration);
            }
            if phase != Some("down") {
                send(Event::Key(t.node, -key))?;
            }
            Ok(())
        }
        WindowsInput::Drag(Step::Drag {
            from,
            to,
            dx,
            dy,
            press,
            over,
            hold,
            path,
            ..
        }) => {
            let mut at = place(frame, id, *from).map_err(Problem::Failed)?;
            let mut moves = Vec::new();
            let legs = std::iter::once((*dx, *dy, *over, *hold))
                .chain(path.iter().map(|leg| (leg.dx, leg.dy, leg.over, leg.hold)));
            let mut end = at;
            for (index, (dx, dy, over, hold)) in legs.enumerate() {
                end = if let Some((name, offset)) = to.as_ref().filter(|_| index == 0) {
                    place(frame, name, *offset).map_err(Problem::Failed)?
                } else {
                    (
                        end.0 + dx * f64::from(frame.scale.0),
                        end.1 + dy * f64::from(frame.scale.1),
                    )
                };
                position(end)?;
                moves.push((end, over.unwrap_or(0.), hold));
            }
            send(Event::Down(position(at)?))?;
            pause(*press);
            for (next, ms, hold) in moves {
                let start = Instant::now();
                let count = (ms / 16.).ceil().max(1.) as u32;
                for i in 1..=count {
                    let part = f64::from(i) / f64::from(count);
                    let due = Duration::from_secs_f64(ms * part / 1000.);
                    std::thread::sleep(due.saturating_sub(start.elapsed()));
                    let xy = (at.0 + part * (next.0 - at.0), at.1 + part * (next.1 - at.1));
                    send(Event::Move(position(xy)?))?;
                }
                pause(hold);
                at = next;
            }
            send(Event::Up(position(at)?))
        }
        WindowsInput::Drag(_) => unreachable!("only admitted drags"),
    }
}

/// A part of the client area, in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Crop {
    pub at: (usize, usize),
    pub size: (usize, usize),
}

pub(super) struct Region {
    pub crop: Crop,
    /// A canvas in the crop has yet to show what it draws.
    pub drawing: bool,
}

/// Find `rect`, measured from the top left of the target, in the window's pixels.
pub(super) fn region(
    frame: &Frame,
    id: &str,
    [left, top, width, height]: [u32; 4],
) -> Result<Region, Problem> {
    let missed = |why: String| Problem::Failed(why);
    let unknown = |why: &str| Err(Problem::Incomplete(why.into()));
    const PASSWORD: &str = "Keep password fields outside the screenshot region.";
    if frame.passwords.iter().any(|password| password == id) {
        return unknown(PASSWORD);
    }
    let boxes = &target(frame, id).map_err(missed)?.boxes;
    let join = |all: &mut dyn Iterator<Item = Edges>| {
        all.reduce(|a, b| {
            [
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[2].max(b[2]),
                a[3].max(b[3]),
            ]
        })
        .unwrap_or_default()
    };
    let whole = join(&mut boxes.iter().map(|b| b.0)).map(i64::from);
    let seen = join(&mut boxes.iter().map(|b| b.1)).map(i64::from);
    let (x, y) = (whole[0] + i64::from(left), whole[1] + i64::from(top));
    let (right, bottom) = (x + i64::from(width), y + i64::from(height));
    if x < seen[0].max(0) || y < seen[1].max(0) || right > seen[2] || bottom > seen[3] {
        return Err(missed(format!(
            "Keep the whole screenshot region inside the visible part of {id:?}."
        )));
    }
    let covered = |cover| {
        frame.covers.iter().any(|(kind, edges)| {
            let [l, t, r, b] = edges.map(i64::from);
            *kind == cover && l < right && x < r && t < bottom && y < b
        })
    };
    if covered(Cover::Password) {
        return unknown(PASSWORD);
    }
    if covered(Cover::Document) {
        return unknown("Windows gives no picture of an `iframe` on the private desktop of a test. Keep it outside the screenshot region.");
    }
    if covered(Cover::Ended) {
        return Err(missed(format!(
            "A canvas in the screenshot region of {id:?} has stopped drawing."
        )));
    }
    // A fixed size lets the crop be compared after the target has moved.
    let pixels = |n: i64, scale: f32| (n as f64 * f64::from(scale)).round() as usize;
    let (sx, sy) = frame.scale;
    let crop = Crop {
        at: (pixels(x, sx), pixels(y, sy)),
        size: (
            pixels(width.into(), sx).max(1),
            pixels(height.into(), sy).max(1),
        ),
    };
    Ok(Region {
        crop,
        drawing: covered(Cover::Drawing),
    })
}

/// Only child windows can cover the presenter's picture. For pixels that
/// depend on PrintWindow, black outside a monitor is indistinguishable from ink.
pub(super) fn under(
    window: &mut [u8],
    crop: Crop,
    drawn: Option<&[u8]>,
    child: impl Fn(usize, usize) -> bool,
    monitors: &[Edges],
) -> Result<(), Problem> {
    let ((left, top), (width, height)) = (crop.at, crop.size);
    if drawn.is_none()
        && monitors.iter().any(|&[l, t, r, b]| {
            l <= left as i32
                && t <= top as i32
                && (left + width) as i32 <= r
                && (top + height) as i32 <= b
        })
    {
        return Ok(());
    }
    for (i, pixel) in window.chunks_exact_mut(3).enumerate() {
        let (x, y) = (left + i % width, top + i / width);
        if let Some(rgb) = drawn.filter(|_| !child(x, y)) {
            pixel.copy_from_slice(&rgb[3 * i..3 * i + 3]);
            continue;
        }
        let (x, y) = (x as i32, y as i32);
        if !monitors
            .iter()
            .any(|&[l, t, r, b]| l <= x && x < r && t <= y && y < b)
        {
            return Err(Problem::Incomplete(format!(
                "Client pixel ({x}, {y}) is outside every monitor. Move the screenshot region or the native field onto a physical display."
            )));
        }
    }
    Ok(())
}

/// PrintWindow can succeed without writing a pixel outside a signed-in session.
/// A real colour stays the same when we change the background of the copy.
pub(super) fn printed(
    mut read: impl FnMut(u32) -> Result<Vec<u8>, Problem>,
) -> Result<Vec<u8>, Problem> {
    let fill = [0x5a, 0xd3, 0x72];
    let other = fill.map(|byte: u8| !byte);
    let colour = |[r, g, b]: [u8; 3]| u32::from_be_bytes([0, r, g, b]);
    let rgb = read(colour(fill))?;
    if rgb.chunks_exact(3).any(|p| p == fill)
        && rgb
            .chunks_exact(3)
            .zip(read(colour(other))?.chunks_exact(3))
            .any(|(a, b)| a == fill && b == other)
    {
        return Err(Problem::Incomplete(
            "Windows left part of the screenshot unpainted. Run exact test windows in a signed-in Windows session.".into(),
        ));
    }
    Ok(rgb)
}

pub(super) fn crop_rows(
    len: usize,
    width: usize,
    crop: Crop,
) -> Result<impl Iterator<Item = std::ops::Range<usize>>, Problem> {
    let ((x, y), (w, h)) = (crop.at, crop.size);
    if width == 0 || x + w > width || (y + h) * width > len {
        // At a fractional scale, a crop that ends at the edge can round to one more pixel.
        return Err(Problem::Failed(
            "The screenshot region crosses the edge of the window at this display scale. Leave a pixel of space there.".into(),
        ));
    }
    Ok((y..y + h).map(move |row| {
        let start = row * width + x;
        start..start + w
    }))
}

/// Cut `crop` out of the rows of a window as RGB bytes.
pub(super) fn cut(window: &[u32], width: usize, crop: Crop) -> Result<Vec<u8>, Problem> {
    let pixels = crop_rows(window.len(), width, crop)?.flat_map(|range| &window[range]);
    Ok(pixels
        .flat_map(|p| [16, 8, 0].map(|s| (p >> s) as u8))
        .collect())
}

/// Keeps the window still while its file exists. Each request has its own, so the window cannot
/// take the next request for this one.
pub(super) struct Hold(PathBuf);

impl Hold {
    pub fn new(dir: &Path, request: usize, crop: Crop) -> io::Result<Self> {
        let file = dir.join(format!("hold-{request}"));
        let ((x, y), (w, h)) = (crop.at, crop.size);
        fs::write(&file, serde_json::to_vec(&[x, y, w, h])?)?;
        Ok(Self(file))
    }

    pub fn release(self) -> io::Result<()> {
        removed(|| fs::remove_file(&self.0))
    }
}

/// Another program, such as a virus scanner, can have a new file open for a moment.
fn removed(mut remove: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match remove() {
            Err(e) if e.kind() != io::ErrorKind::NotFound && retry(&e) => {
                if Instant::now() >= deadline {
                    return Err(e);
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            result => return result,
        }
    }
}

pub(super) fn retry(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::NotFound || matches!(e.raw_os_error(), Some(5 | 32 | 33))
}

pub(super) fn unchanged(
    last: &mut Option<(String, Instant)>,
    reason: String,
    now: Instant,
) -> bool {
    if let Some((previous, since)) = last {
        if *previous == reason {
            return now.duration_since(*since) >= Duration::from_secs(3);
        }
    }
    *last = Some((reason, now));
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stage_displays_keeps_the_private_desktop_name_and_replaces_stale_bounds() {
        let source = tempfile::tempdir().unwrap();
        let data = tempfile::tempdir().unwrap();
        let files = [
            (
                "screens.json",
                "[[-720,0,1440,900],[-600,40],[[[0,0,720,900],1],[[-720,0,0,900],1.5]]]",
            ),
            ("0.png", "primary"),
            ("1.png", "left"),
        ];
        for (name, bytes) in files {
            fs::write(source.path().join(name), bytes).unwrap();
        }
        let desktop = ("EXACT_TEST_DESKTOP".into(), "ExactTest-private".into());
        let mut vars = vec![
            desktop.clone(),
            ("exact_test_desktop_bounds".into(), "stale".into()),
        ];
        stage_displays(Some(source.path()), data.path(), &mut vars).unwrap();
        let bounds = (
            "EXACT_TEST_DESKTOP_BOUNDS".into(),
            "[-720,0,1440,900]".into(),
        );
        assert_eq!(vars, [desktop.clone(), bounds]);
        for (name, bytes) in files {
            assert_eq!(fs::read(data.path().join(name)).unwrap(), bytes.as_bytes());
        }
        stage_displays(None, data.path(), &mut vars).unwrap();
        assert_eq!(vars, [desktop]);
    }

    fn frame(change: impl FnOnce(&mut serde_json::Value)) -> Frame {
        serde_json::from_value(frame_json(change)).unwrap()
    }

    fn frame_json(change: impl FnOnce(&mut serde_json::Value)) -> serde_json::Value {
        let mut frame = serde_json::json!({
            "window": 1, "delivered": 0, "hold": 2, "keyboard": 4, "held": null, "version": 3, "bitmap": true,
            "scale": [1.0, 1.0],
            "targets": [{
                "id": "meter", "node": 42, "focused": true, "disabled": false, "editable": true, "canvas": true, "point": [184, 64], "text": "",
                "boxes": [[[24, 40, 344, 88], [24, 40, 344, 88]]],
            }],
            "passwords": [], "unpainted": {},
            "covers": [],
        });
        change(&mut frame);
        frame
    }

    #[test]
    fn refused_after_focus_check() {
        let seen = frame(|f| {
            f["state"] = serde_json::json!({"focus":"words", "revision":7, "active":true});
        });
        let refused = frame(|f| {
            f["delivered"] = serde_json::Value::Null;
            f["refusal"] = serde_json::json!({
                "reason":"The native editor lost keyboard focus.",
                "state":{"focus":"stage", "revision":8, "active":false}
            });
        });
        let Err(Problem::Failed(why)) = refused.delivery(seen.state.as_ref()) else {
            panic!("a refusal must fail the step");
        };
        for fact in [
            "lost keyboard focus",
            "words",
            "stage",
            "7 → 8",
            "active → inactive",
        ] {
            assert!(why.contains(fact), "{why}");
        }
    }

    #[test]
    fn refusal_keeps_the_state_at_arrival_across_repaints() {
        let refused = frame(|f| {
            f["delivered"] = serde_json::Value::Null;
            f["state"] = serde_json::json!({"focus":"later", "revision":9, "active":true});
            f["refusal"] = serde_json::json!({
                "reason":"The edit exceeds the limit of 2 UTF-16 units.",
                "state":{"focus":"words", "revision":8, "active":null}
            });
        });
        let Err(Problem::Failed(why)) = refused.delivery(None) else {
            panic!("a refusal must fail the step");
        };
        assert!(
            why.contains("2 UTF-16 units")
                && why.contains("words")
                && why.contains("revision 8")
                && !why.contains("later"),
            "{why}"
        );
        assert!(matches!(frame(|_| {}).delivery(None), Ok(0)));
    }

    #[test]
    fn missing_words_after_resize() {
        let f = frame(|f| {
            f["targets"] = serde_json::json!([]);
            f["page"] = serde_json::json!({
                "logical":[800,600],"physical":[1000,750],"route":"/edit",
                "visible":false,"minimized":true,"painted":false,"mounted":4,
                "texts":[],"changes":[[900,700,96],[1000,750,120]]
            });
        });
        let crop = Crop {
            at: (999, 749),
            size: (1, 1),
        };
        assert!(f.check_client(1000, 750, crop).is_ok());
        assert!(matches!(
            f.check_client(800, 600, crop),
            Err(Problem::Incomplete(_))
        ));
        let why = missing(&f, "words");
        for fact in [
            "The page has no element with this testId.",
            "empty",
            "4 mounted",
            "800×600 logical",
            "1000×750 physical",
            "hidden and minimized",
            "/edit",
            "900×700 at 96 DPI",
            "1000×750 at 120 DPI",
        ] {
            assert!(why.contains(fact), "{why}");
        }
    }

    #[test]
    fn missing_on_an_unnamed_page_shows_only_recent_changes() {
        let mut f = frame(|f| {
            f["targets"] = serde_json::json!([]);
            f["page"] = serde_json::json!({
                "logical":[800,600],"physical":[1000,750],"route":"/",
                "visible":true,"minimized":false,"painted":true,"mounted":4,
                "texts":["Editor closed"],"changes":[[900,700,96],[1000,750,120]]
            });
        });
        f.since = 1;
        let why = missing(&f, "words");
        assert!(why.contains("Editor closed") && why.contains("visible and not minimized"));
        assert!(!why.contains("empty") && !why.contains("96 DPI"));
        assert!(why.contains("120 DPI"));
        f.since = f.change_count();
        assert!(missing(&f, "words").contains("No resize or DPI change"));
    }

    #[test]
    fn missing_target_describes_the_presented_frame() {
        let mut f = frame(|f| {
            f["unpainted"] = serde_json::json!({"stage":"clipped"});
            f["last_error"] = "captureScreens failed".into();
        });
        let why = |f: &Frame, id| ready(f, id, &WindowsInput::Tap, false).unwrap_err();
        assert_eq!(
            why(&f, "stage"),
            r#"No painted element has testId "stage". Mounted but clipped. Painted testIds include "meter". Last error was "captureScreens failed"."#
        );
        for i in (0..14).rev() {
            let mut row = f.targets[0].clone();
            row.id = format!("id{i:02}");
            f.targets.push(row);
        }
        let message = why(&f, "absent");
        assert!(message.contains(r#""id00", "id01""#) && message.contains("3 more"));
        assert!(!message.contains("Mounted") && !message.contains("id12"));
        f.targets.clear();
        assert!(why(&f, "absent").contains("No testIds are painted"));
    }

    #[test]
    fn only_one_painted_target_in_pointer_range_can_receive_a_tap() {
        let mut f = frame(|_| ());
        f.targets[0].point = (0, 32767);
        assert_eq!(point(&f, "meter"), Ok((0, 32767)));
        for bad in [(-1, 0), (0, 32768)] {
            f.targets[0].point = bad;
            assert!(point(&f, "meter").unwrap_err().contains("range"));
        }
        f.targets.push(f.targets[0].clone());
        assert!(point(&f, "meter").unwrap_err().contains("Multiple"));
    }

    #[test]
    fn typing_acquires_focus_once_and_a_shortcut_never_moves_it() {
        let type_text = WindowsInput::Type("ink", false);
        let key = WindowsInput::Key {
            code: 13,
            phase: None,
            duration: None,
        };
        let unfocused = frame(|f| f["targets"][0]["focused"] = false.into());
        assert_eq!(ready(&unfocused, "meter", &type_text, false), Ok(true));
        assert!(ready(&unfocused, "meter", &type_text, true).is_err());
        assert!(ready(&unfocused, "meter", &key, false).is_err());
        assert!(
            ready(&unfocused, "meter", &WindowsInput::Type("ink", true), false)
                .unwrap_err()
                .contains("append")
        );
        for (name, value) in [("disabled", true), ("editable", false)] {
            let refused = frame(|f| f["targets"][0][name] = value.into());
            assert!(ready(&refused, "meter", &type_text, false).is_err());
        }
    }

    #[test]
    fn a_drag_waits_until_both_ends_are_visible_in_one_frame() {
        let file = contract_syntax::parse(
            r#"test "drop":
  tap "meter" drag to "bin" from 12 16
"#,
        )
        .unwrap();
        let drag = WindowsInput::Drag(&file.tests[0].steps[0]);
        let mut shown = frame(|_| ());
        assert!(ready(&shown, "meter", &drag, false)
            .unwrap_err()
            .contains("bin"));
        let mut bin = shown.targets[0].clone();
        bin.id = "bin".into();
        bin.node += 1;
        bin.point = (80, 96);
        shown.targets.push(bin);
        let boxes = std::mem::take(&mut shown.targets[0].boxes);
        assert!(ready(&shown, "meter", &drag, false).is_err());
        shown.targets[0].boxes = boxes;
        shown.targets[0].boxes[0].1[0] = 37;
        assert!(ready(&shown, "meter", &drag, false)
            .unwrap_err()
            .contains("meter"));
        shown.targets[0].boxes[0].1[0] = 36;
        assert_eq!(ready(&shown, "meter", &drag, false), Ok(false));
        let mut events = Vec::new();
        assert!(drive(&shown, "meter", drag, |event| {
            events.push(event);
            Ok(())
        })
        .is_ok());
        assert_eq!(events.last(), Some(&Event::Up(packed(80, 96))));
    }

    #[test]
    fn the_window_receives_each_transition_in_order() {
        let frame = frame(|f| f["scale"] = serde_json::json!([1.5, 1.5]));
        let file = contract_syntax::parse(
            r#"test "crop":
  tap "meter" drag 24 -8 from 12 16 mouse
  tap "meter" drag 10 0 from 350 0
"#,
        )
        .unwrap();
        let drag = |i: usize| WindowsInput::Drag(&file.tests[0].steps[i]);
        let mut events = Vec::new();
        for input in [
            WindowsInput::Type("手", false),
            WindowsInput::Key {
                code: 13,
                phase: None,
                duration: None,
            },
            drag(0),
        ] {
            assert!(drive(&frame, "meter", input, |event| {
                events.push(event);
                Ok(())
            })
            .is_ok());
        }
        assert_eq!(
            events,
            [
                Event::Edit(42, "手", false),
                Event::Key(42, 13),
                Event::Key(42, -13),
                Event::Down(54 + (84 << 16)),
                Event::Move(90 + (72 << 16)),
                Event::Up(90 + (72 << 16)),
            ]
        );
        assert!(drive(&frame, "meter", drag(1), |_| panic!("pressed outside")).is_err());
        let mut sent = 0;
        let result = drive(&frame, "meter", drag(0), |event| {
            sent += 1;
            match event {
                Event::Move(_) => Err(Problem::Incomplete("no frame".into())),
                _ => Ok(()),
            }
        });
        assert!(result.is_err());
        assert_eq!(sent, 2);
    }

    /// The crop of a case, or `drawing`, or why there is none.
    fn read(frame: &Frame, rect: [u32; 4]) -> String {
        match region(frame, "meter", rect) {
            Ok(Region { drawing: true, .. }) => "drawing".into(),
            Ok(Region { crop, .. }) => format!("{:?} {:?}", crop.at, crop.size),
            Err(Problem::Failed(why)) => format!("failed: {why}"),
            Err(Problem::Incomplete(why)) => format!("unknown: {why}"),
        }
    }

    #[test]
    fn a_crop_is_measured_from_its_target_in_logical_pixels() {
        const CROP: [u32; 4] = [144, 12, 32, 24];
        assert_eq!(read(&frame(|_| ()), CROP), "(168, 52) (32, 24)");
        let scaled = frame(|f| f["scale"] = serde_json::json!([1.5, 1.5]));
        assert_eq!(read(&scaled, CROP), "(252, 78) (48, 36)");
        // A link that wraps has the box around its fragments.
        let wrapped = frame(|f| {
            f["targets"][0]["boxes"] = serde_json::json!([
                [[60, 40, 100, 50], [60, 40, 100, 50]],
                [[20, 50, 80, 60], [20, 50, 80, 60]]
            ])
        });
        assert_eq!(read(&wrapped, [0, 0, 80, 20]), "(20, 40) (80, 20)");
        assert_eq!(
            read(&frame(|_| ()), [288, 24, 32, 24]),
            "(312, 64) (32, 24)"
        );
        for outside in [[289, 24, 32, 24], [288, 25, 32, 24]] {
            assert!(read(&frame(|_| ()), outside).starts_with("failed: Keep the whole"));
        }
        // A scroll port hides the left of the target.
        let clipped = frame(|f| f["targets"][0]["boxes"][0][1][0] = 169.into());
        assert!(read(&clipped, CROP).starts_with("failed: Keep the whole"));
    }

    #[test]
    fn a_crop_waits_for_its_canvas_and_names_what_has_no_picture() {
        const CROP: [u32; 4] = [144, 12, 32, 24];
        let cover =
            |kind: &str, edges: Edges| frame(|f| f["covers"] = serde_json::json!([[kind, edges]]));
        let meter = [24, 40, 344, 88];
        assert_eq!(read(&cover("drawing", meter), CROP), "drawing");
        assert!(read(&cover("ended", meter), CROP).contains("stopped drawing"));
        assert!(read(&cover("password", meter), CROP).starts_with("unknown: Keep password"));
        assert!(read(&cover("document", meter), CROP).contains("`iframe`"));
        // One that only touches the crop is not in it.
        for beside in [[24, 40, 168, 88], [200, 40, 344, 88], [24, 76, 344, 88]] {
            assert_eq!(read(&cover("drawing", beside), CROP), "(168, 52) (32, 24)");
        }
        // The driver neither taps a password field nor reads its text.
        let password = frame(|f| {
            f["passwords"] = serde_json::json!(["meter"]);
            f["targets"] = serde_json::json!([]);
        });
        assert!(read(&password, CROP).starts_with("unknown: Keep password"));
        assert!(point(&password, "meter").is_err());
    }

    #[test]
    fn each_step_of_a_canvas_gives_its_own_reason_and_no_text_of_the_app() {
        let dir = tempfile::tempdir().unwrap();
        let shown = dir.path().join("shown");
        let told = |rows: serde_json::Value, ignored| {
            let bytes = frame_json(|f| f["canvases"] = rows).to_string();
            fs::write(&shown, bytes).unwrap();
            canvases(&shown, ignored)
        };
        let one = |step: &str, reason: &str, ignored| {
            let row =
                serde_json::json!([{"name": "ink", "adapter": "", "step": step, "reason": reason}]);
            let [canvas] = &told(row, ignored)[..] else {
                panic!("one canvas");
            };
            canvas.failed.clone().unwrap()
        };
        let mut words = std::collections::BTreeSet::new();
        for (step, reason) in [
            ("module", "load"),
            ("adapter", "no-driver"),
            ("device", "not-opened"),
            ("fixture", "unavailable"),
            ("first-frame", "gpu-fault"),
        ] {
            let failed = one(step, reason, false);
            assert_eq!((failed.0, failed.1), (step, reason));
            assert!(words.insert(failed.2));
        }
        let ignored = one("adapter", "no-driver", true);
        assert_eq!(ignored.1, IGNORED);
        assert!(ignored.2.contains("VK_DRIVER_FILES") && ignored.2.contains("elevated"));
        assert_eq!(one("adapter", "no-loader", true).1, "no-loader");

        let path = r"cannot open C:\Users\me\notes.png";
        let failed = one(path, path, false);
        assert_eq!((failed.0, failed.1), ("unknown", "unknown"));
        assert!(!format!("{failed:?}").contains("Users"));

        // A canvas that came twice, and one that has yet to open.
        let row = |adapter: &str| serde_json::json!({"name": "ink", "adapter": adapter, "step": "", "reason": ""});
        let drew = told(serde_json::json!([row("GPU"), row("GPU"), row("")]), false);
        assert_eq!(drew.len(), 1);
        assert_eq!((drew[0].adapter.as_str(), &drew[0].failed), ("GPU", &None));
        fs::write(&shown, frame_json(|_| ()).to_string()).unwrap();
        assert!(canvases(&shown, false).is_empty());
        assert!(canvases(&dir.path().join("none"), false).is_empty());
    }

    #[test]
    fn the_last_twenty_lines_of_the_apps_errors_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (
            dir.path().join("stderr"),
            dir.path().join("kept/case-1.txt"),
        );
        assert!(!keep_errors(&from, &to).unwrap());
        fs::write(&from, "\n").unwrap();
        assert!(!keep_errors(&from, &to).unwrap() && !to.exists());
        let lines: Vec<_> = (0..9000).map(|n| format!("line {n}")).collect();
        fs::write(&from, lines.join("\n")).unwrap();
        assert!(keep_errors(&from, &to).unwrap());
        let kept = fs::read_to_string(&to).unwrap();
        assert_eq!(kept.lines().collect::<Vec<_>>(), lines[8980..]);
    }

    #[test]
    fn a_clipped_overlay_must_not_supply_black_pixels() {
        // The client starts at desktop x = -720. Windows writes black on the left
        // and the expected grey on the right, regardless of the destination fill.
        let join = Crop {
            at: (719, 218),
            size: (2, 1),
        };
        let monitors = [[720, 0, 2640, 1080]];
        let overlay = [113, 113, 113, 149, 149, 149];
        let read = |child_x, drawn: Option<&[u8]>| {
            printed(|_| {
                let mut rgb = vec![0, 0, 0, 149, 149, 149];
                under(&mut rgb, join, drawn, |x, _| x == child_x, &monitors)?;
                Ok(rgb)
            })
        };
        assert_eq!(read(720, Some(&overlay)).ok().unwrap(), overlay);
        assert!(
            matches!(read(719, Some(&overlay)), Err(Problem::Incomplete(why)) if why.contains("(719, 218)"))
        );
        assert!(matches!(read(720, None), Err(Problem::Incomplete(_))));
    }

    #[test]
    fn a_window_shows_its_child_windows_over_what_it_drew() {
        let crop = Crop {
            at: (0, 0),
            size: (3, 2),
        };
        let drawn: Vec<_> = (0..6).flat_map(|n| [0x10, 0x20, n]).collect();
        let mut window = [7; 18];
        let monitors = [[0, 0, 1, 2], [1, 0, 3, 2]];
        under(
            &mut window,
            crop,
            Some(&drawn),
            |x, y| (x, y) == (2, 1),
            &monitors,
        )
        .ok()
        .unwrap();
        assert_eq!(window[..15], drawn[..15]);
        assert_eq!(window[15..], [7; 3]);
        assert!(under(&mut window, crop, None, |_, _| false, &monitors).is_ok());
        let gap = [[0, 0, 1, 2], [2, 0, 3, 2]];
        assert!(matches!(
            under(&mut window, crop, None, |_, _| false, &gap),
            Err(Problem::Incomplete(_))
        ));
    }

    #[test]
    fn a_successful_print_must_write_every_pixel_in_the_crop() {
        let read = |fill: u32, pixel| {
            cut(
                &[fill, 0, pixel],
                3,
                Crop {
                    at: (1, 0),
                    size: (2, 1),
                },
            )
        };
        let missing = printed(|fill| read(fill, fill));
        assert!(matches!(missing, Err(Problem::Incomplete(why)) if why.contains("signed-in")));
        let painted = printed(|fill| read(fill, 0x5ad372)).ok().unwrap();
        assert_eq!(painted, [0, 0, 0, 0x5a, 0xd3, 0x72]);
    }

    #[test]
    fn a_cut_keeps_the_colours_of_its_rows() {
        let window: Vec<u32> = (0..12).map(|n| 0xff10_2000 + n).collect();
        let crop = |at, size| cut(&window, 4, Crop { at, size });
        let blue = |bytes: Vec<u8>| bytes.chunks(3).map(|p| p[2]).collect::<Vec<_>>();
        let inside = crop((1, 1), (2, 2)).ok().unwrap();
        assert_eq!(inside[..3], [0x10, 0x20, 5]);
        assert_eq!(blue(inside), [5, 6, 9, 10]);
        for past in [crop((3, 0), (2, 1)), crop((0, 2), (1, 2))] {
            assert!(matches!(past, Err(Problem::Failed(why)) if why.contains("edge")));
        }
    }

    #[test]
    fn a_released_request_lets_the_window_go_on_while_the_next_one_holds() {
        let dir = tempfile::tempdir().unwrap();
        let crop = Crop {
            at: (719, 218),
            size: (2, 1),
        };
        let first = Hold::new(dir.path(), 1, crop).unwrap();
        let file = first.0.clone();
        assert_eq!(fs::read(&file).unwrap(), b"[719,218,2,1]");
        first.release().unwrap();
        let next = Hold::new(dir.path(), 2, crop).unwrap();
        assert!(!file.exists() && next.0.exists());
    }

    #[test]
    fn a_file_in_use_is_removed_once_it_is_free() {
        let mut answers = [32, 5].into_iter();
        let mut remove = || {
            answers
                .next()
                .map_or(Ok(()), |c| Err(io::Error::from_raw_os_error(c)))
        };
        assert!(removed(&mut remove).is_ok());
        assert!(answers.next().is_none());
        assert!(removed(|| Err(io::ErrorKind::InvalidData.into())).is_err());
    }

    #[test]
    fn a_busy_receipt_is_retried() {
        for code in [5, 32, 33] {
            assert!(retry(&io::Error::from_raw_os_error(code)));
        }
        assert!(!retry(&io::ErrorKind::InvalidData.into()));
    }

    #[test]
    fn changing_text_gets_a_fresh_settling_interval() {
        let mut last = None;
        let start = Instant::now();
        let mut stable =
            |s, value: &str| unchanged(&mut last, value.into(), start + Duration::from_secs(s));
        assert!(!stable(0, "one"));
        assert!(!stable(2, "two"));
        assert!(!stable(3, "two"));
        assert!(stable(5, "two"));
    }
}
