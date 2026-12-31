//! What the uniform renderer draws is where the host's view says things are (LLP 1172.023.007 D16).
mod device;

use device::{adb, pick_available_device, repo_root, InstalledApk, TempStage};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

const PKG: &str = "org.exact.uniformprobe";
const DUMP: &str = "/sdcard/exact-uniform-probe.xml";
/// A button that its author did not style, on white.
const FACE: [u8; 3] = [239; 3];
const PURPLE: [u8; 3] = [128, 0, 128];
const GOLD: [u8; 3] = [255, 204, 0];
/// The last row of the list, with a text field in it.
const FIELD: &str = "        row height=40 flex-shrink=0 background-color=\"#ffcc00\":
          input value=\"Ada\" readonly=true width=120 aria-label=\"Name\" color=\"#000000\" \
    background-color=\"#ffcc00\"\n";
/// What the host shows with views beneath the canvas, and more boxes that have a surface of their own
/// than the renderer keeps once they are gone.
const BENEATH: &str = "      row height=1:
        for at in range(6) key=at:
          row width=1 height=1 background-color=\"#808080\" transform=\"rotate(8deg)\"
      iframe src=\"data:text/html,<body bgcolor=orange><span>Orange</span>\" \
    title=\"Web\" sandbox=\"\" width=\"100%\" height=100
      tone-box words=\"Teal\" width=\"100%\" height=60\n";
const TAN: [u8; 3] = [180, 140, 100];
/// A page that the renderer draws all of but the words of a text field. Its picture goes and comes back.
const PLAIN: &str = "component App:
  state away = false
  action swap():
    away = !away
  view:
    column width=\"100%\" height=\"100%\" align-items=\"flex-start\" padding-top=200 background-color=\"#800080\":
      text \"Purple\"
      input value=\"Ada\" readonly=true width=120 aria-label=\"Name\" color=\"#ffffff\" \
    background-color=\"transparent\" border=\"none\"
      button press=swap appearance=\"none\" testId=\"swap\":
        text \"Swap\"
      row:
        text \"Line\"
        svg width=100 height=20 viewBox=\"0 0 100 20\":
          line x1=0 y1=10 x2=100 y2=10 stroke=\"#ff0000\" stroke-width=20 stroke-dasharray=100 \
    stroke-dashoffset=(away ? 0 : 100) transition=\"stroke-dashoffset 20s linear\"
      if away:
        text \"Away\"
      else:
        row:
          text \"Tan\"
          image \"assets/tan.png\" height=40 alt=\"\"\n";
/// A sticky box with a green material over the edge between a black and a white one.
const GLASS: &str = "component App:
  view:
    column width=\"100%\" height=\"100%\" overflow-y=\"auto\" padding-top=200 background-color=\"#800080\":
      row height=120 flex-shrink=0:
        box width=100 background-color=\"#000000\"
        box width=100 background-color=\"#ffffff\"
      box position=\"sticky\" top=0 margin-top=-100 margin-left=20 width=160 height=80 flex-shrink=0 \
    backgroundMaterial=\"glass\" -exact-glass-tint=\"#00ff0040\" border-radius=20 testId=\"glass\":
        text \"Clear\" color=\"#0000ff\"\n";
/// A list whose rows are dragged by a purple grip. The first has a picture beside it.
const DRAGGED: &str = "component App:
  state rows = [\"Alpha\", \"Beta\", \"Gamma\"]
  action move(item: string, before: string?):
    let rest = rows.filter(k => k != item)
    let i = match before { case some(b) => rest.indexOf(b), case none => rest.length }
    rows = rest.slice(0, i).concat([item]).concat(rest.slice(i, rest.length))
  view:
    column width=\"100%\" height=\"100%\" padding-top=100 background-color=\"#ffffff\":
      list id=\"rows\" virtualized=true reorderdrop=move width=\"100%\" height=300 estimated-item-height=60:
        for item in rows key=item:
          row height=60 align-items=\"center\" background-color=\"#ffcc00\":
            box reorderFor=\"rows\" touch-action=\"none\" width=60 height=60 aria-label=`Move ${item}` background-color=\"#800080\"
            if item == \"Alpha\":
              image \"assets/tan.png\" width=60 height=60 alt=\"\"
            text item\n";
/// A list of green rows with gold fields, the text of which changes by itself, but not so often that
/// `uiautomator` gets no answer. That waits until nothing has changed for a second. A head stays over them,
/// and has an animation that does not play.
fn list() -> String {
    let mut page = String::from(
        "keyframes leave:
  to opacity=0

component App:
  state count = 0
  action more():
    count = count + 1
  task counts mount:
    every(3000, more)
  view:
    column width=\"100%\" height=\"100%\" overflow-y=\"auto\" background-color=\"#00ff00\":
      row position=\"sticky\" top=0 z-index=1 height=40 flex-shrink=0 background-color=\"#800080\" \
    -exact-exit-animation=\"leave 1s\":
        text \"Head\"\n",
    );
    for row in 0..60 {
        page += &format!(
            "      input value=`Row {row} ${{count}}` readonly=true aria-label=\"Row {row}\" width=\"100%\" height=44 \
    margin-bottom=20 flex-shrink=0 color=\"#000000\" background-color=\"#ffcc00\" border=\"none\"\n"
        );
    }
    page
}
/// A view of Android's in the app.
const TONE: [&str; 2] = [
    "module:\n  view tone-box:\n    prop words: string\n",
    r#"package exact.local.tone

import android.widget.LinearLayout
import android.widget.TextView
import exact.android.*

fun exactModule(context: ExactModuleContext): ExactModule = object : ExactModule(context) {
    override val views = mapOf("tone-box" to ExactNativeFactory { module, props, events -> Tone(module, props, events) })
}

private class Tone(module: ExactModule, props: Map<String, String>, events: ExactNativeEvents) : ExactNativeInstance(events) {
    private val words = TextView(module.androidContext)
    override val view = LinearLayout(module.androidContext).apply {
        setBackgroundColor(0xFF008080.toInt())
        addView(words)
    }

    init {
        setProps(props)
    }

    override fun setProps(props: Map<String, String>) {
        words.text = props["words"]
    }
}
"#,
];

/// The left, top, right and bottom of the first element with each of these attributes, once Android's
/// accessibility describes one for all of them.
fn find<const N: usize>(serial: &str, attributes: [&str; N]) -> [[i32; 4]; N] {
    let bounds = |xml: &str, attribute: &str| {
        let node = xml.split("<node ").find(|node| node.contains(attribute))?;
        let bounds = node.split_once("bounds=\"[")?.1.split_once("]\"")?.0;
        let sides = bounds.replace("][", ",");
        let sides: Vec<i32> = sides.split(',').map(|side| side.parse().unwrap()).collect();
        <[i32; 4]>::try_from(sides).ok()
    };
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        adb(serial, &["shell", "uiautomator", "dump", DUMP]);
        let (_, xml, _) = adb(serial, &["shell", "cat", DUMP]);
        let found = attributes.map(|attribute| bounds(&xml, attribute));
        if found.iter().all(Option::is_some) {
            return found.map(Option::unwrap);
        }
        assert!(Instant::now() < end, "{attributes:?} in {xml}");
    }
}

fn tap(serial: &str, id: &str) {
    let [[left, top, right, bottom]] = find(serial, [&format!("{PKG}:id/{id}\"")]);
    let [x, y] = [(left + right) / 2, (top + bottom) / 2].map(|at| at.to_string());
    assert!(
        adb(serial, &["shell", "input", "tap", &x, &y]).0,
        "tap {id}"
    );
}

struct Screen {
    width: usize,
    pixels: Vec<u8>,
}

impl Screen {
    fn take(serial: &str) -> Self {
        let taken = Command::new("adb")
            .args(["-s", serial, "exec-out", "screencap"])
            .output();
        let raw = taken.expect("run adb").stdout;
        let side = |at: usize| u32::from_le_bytes(raw[at..at + 4].try_into().unwrap()) as usize;
        let (width, height) = (side(0), side(4));
        // Before the pixels is a header of 12 or 16 bytes.
        Self {
            width,
            pixels: raw[raw.len() - width * height * 4..].to_vec(),
        }
    }

    fn at(&self, x: i32, y: i32) -> [u8; 3] {
        let at = (y as usize * self.width + x as usize) * 4;
        self.pixels[at..at + 3].try_into().unwrap()
    }
}

/// The page around each text has its colour, and there is ink where the text is.
fn check<const N: usize>(serial: &str, texts: [(&str, [u8; 3]); N]) {
    let attributes = texts.map(|(words, _)| format!("text=\"{words}\""));
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let places = find(serial, attributes.each_ref().map(String::as_str));
        let screen = Screen::take(serial);
        let mut wrong = vec![];
        for ((words, colour), [left, top, right, bottom]) in texts.into_iter().zip(places) {
            let beside = screen.at(right + 8, (top + bottom) / 2);
            if beside != colour {
                wrong.push(format!("beside {words} is {beside:?} and not {colour:?}"));
            }
            let mut inside = (top..bottom).flat_map(|y| (left..right).map(move |x| [x, y]));
            if inside.all(|[x, y]| screen.at(x, y) == colour) {
                wrong.push(format!("{words} has no ink"));
            }
        }
        if wrong.is_empty() {
            return;
        }
        assert!(Instant::now() < end, "{wrong:?}");
    }
}

/// The layer of the window system that shows the page as whole frames, once it is another one than `before`.
fn layer(serial: &str, before: &str) -> String {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let (_, layers, _) = adb(serial, &["shell", "dumpsys", "SurfaceFlinger", "--list"]);
        let mut layers = layers.lines().map(str::trim);
        if let Some(now) = layers.find(|it| it.contains("uniform page") && *it != before) {
            return now.to_string();
        }
        assert!(Instant::now() < end, "no whole frames after {before:?}");
    }
}

/// Holds the device at an angle, and in the end has it turn by itself again, if it did.
struct Turned<'a> {
    serial: &'a str,
    before: [String; 2],
}

const ROTATION: [&str; 2] = ["accelerometer_rotation", "user_rotation"];

impl<'a> Turned<'a> {
    fn new(serial: &'a str) -> Self {
        let read = |name| adb(serial, &["shell", "settings", "get", "system", name]).1;
        let before = ROTATION.map(|name| read(name).trim().to_string());
        let turned = Self { serial, before };
        turned.to("0");
        turned
    }

    /// To its upright position, `"0"`, or to a side, `"1"`.
    fn to(&self, angle: &str) {
        self.set(["0", angle]);
    }

    fn set(&self, to: [&str; 2]) {
        for (name, to) in ROTATION.into_iter().zip(to) {
            adb(
                self.serial,
                &["shell", "settings", "put", "system", name, to],
            );
        }
    }
}

impl Drop for Turned<'_> {
    fn drop(&mut self) {
        self.set(self.before.each_ref().map(String::as_str));
    }
}

/// A setting of the device, which is as before at the end.
struct Setting<'a> {
    serial: &'a str,
    name: [&'a str; 2],
    before: String,
}

const NO_BLURS: [&str; 2] = ["global", "disable_window_blurs"];
const CONTRAST: [&str; 2] = ["secure", "high_text_contrast_enabled"];

impl<'a> Setting<'a> {
    fn new(serial: &'a str, name: [&'a str; 2]) -> Self {
        let [table, key] = name;
        let (_, before, _) = adb(serial, &["shell", "settings", "get", table, key]);
        Self {
            serial,
            name,
            before: before.trim().into(),
        }
    }

    fn set(&self, to: &str) {
        let [table, key] = self.name;
        let done = adb(self.serial, &["shell", "settings", "put", table, key, to]);
        assert!(done.0, "{key} {to}");
    }
}

impl Drop for Setting<'_> {
    fn drop(&mut self) {
        let [table, key] = self.name;
        match self.before.as_str() {
            "null" => {
                adb(self.serial, &["shell", "settings", "delete", table, key]);
            }
            before => self.set(before),
        }
    }
}

/// Builds the app, has the device show it, and removes it at the end.
fn open<'a>(serial: &'a str, app: &Path) -> InstalledApk<'a> {
    let (root, apk) = (repo_root(), app.with_extension("apk"));
    let build = Command::new(root.join("android/hybrid/build.sh"))
        .arg(app)
        .arg("--out")
        .arg(&apk)
        .args(["--pkg", PKG, "--name", "Uniform", "--profile", "release"])
        .current_dir(&root)
        .status();
    assert!(build.unwrap().success());
    let installed = InstalledApk {
        serial,
        pkg: PKG,
        dump: Some(DUMP),
    };
    let (done, out, why) = adb(serial, &["install", "-r", apk.to_str().unwrap()]);
    assert!(done, "{out}{why}");
    let activity = format!("{PKG}/exact.android.ExactActivity");
    assert!(adb(serial, &["shell", "am", "start", "-W", "-n", &activity]).0);
    installed
}

/// Apple's page without what Android's host does not take.
fn page_for_android(mut page: String) -> String {
    let refused = [
        " filter=\"drop-shadow(-52px 0 0 #ff8000)\"",
        " filter=\"blur(1px)\"",
        " -exact-safe-area-extend=\"bottom\" testId=\"bar\"",
    ];
    for attribute in refused {
        assert!(page.contains(attribute), "{attribute}");
        page = page.replace(attribute, "");
    }
    // A gradient, a clip path and a colour that plays, each in a row with an `svg`.
    for words in ["Painted", "Turning"] {
        let from = page
            .find(&format!(
                "      row:\n        text \"{words}\"\n        svg "
            ))
            .unwrap_or_else(|| panic!("{words}"));
        let row = &page[from..];
        let inner = row.split_inclusive('\n').skip(1);
        let inner = inner.take_while(|line| line.starts_with("        "));
        let end = "      row:\n".len() + inner.map(str::len).sum::<usize>();
        page.replace_range(from..from + end, "");
    }
    // Android copies no picture of an element.
    for (from, to) in [
        ("use readImage", "routes nav:"),
        ("  mutation pasted", "  view:"),
        ("      row id=\"card\"", "      list listStyle"),
    ] {
        let from = page.find(from).unwrap();
        let end = from + page[from..].find(to).unwrap();
        page.replace_range(from..end, "");
    }
    page
}

#[test]
#[ignore = "builds an APK and drives it on an Android emulator"]
fn the_drawing_is_where_the_host_says() {
    let (serial, root) = (pick_available_device(), repo_root());
    let serial = serial.as_str();
    let stage = TempStage::new("exact-uniform");
    let app = stage.path().join("app");
    let tone = app.join("modules/tone");
    fs::create_dir_all(app.join("assets/fonts")).unwrap();
    fs::create_dir_all(tone.join("android")).unwrap();
    fs::write(tone.join("module.contract"), TONE[0]).unwrap();
    fs::write(tone.join("android/Tone.kt"), TONE[1]).unwrap();
    let shared = root.join("apple/tool/tests/uniform/app.contract");
    let page = fs::read_to_string(shared).unwrap();
    // The page that opens has a web page and a native view too, beneath the canvas.
    let back = "      button \"Back\" id=\"back\" press=goBack testId=\"back\"\n";
    assert_eq!(page.matches(back).count(), 1);
    let page = page.replace(back, &format!("{back}{BENEATH}"));
    let blue = "          text \"Blue\"\n";
    assert_eq!(page.matches(blue).count(), 1);
    let page = page.replace(blue, &format!("{blue}{FIELD}"));
    let page = page_for_android(page);
    // One text is in a font of the app.
    let font = root.join("uniform/text/fonts/InterVariable.ttf");
    fs::copy(font, app.join("assets/fonts/Own.ttf")).unwrap();
    let own = page.replace(
        "text \"Purple\"",
        "text \"Purple\" font-family=\"Own, serif\"",
    );
    assert_ne!(own, page);
    let page = format!(
        "use tone-box from \"local/tone\"\nfont \"Own\" = \"assets/fonts/Own.ttf\"\n\n{own}"
    );
    fs::write(app.join("app.contract"), page).unwrap();
    let manifest = format!(
        r#"{{"name":"Uniform","app":{{"name":"Uniform","id":"{PKG}"}},"renderer":"uniform","data":["markdown-links"],"packages":["local/tone"]}}"#
    );
    fs::write(app.join("app.json"), manifest).unwrap();
    let opened = open(serial, &app);

    let yellow = ("Yellow", [255, 255, 0]);
    let first = [
        ("Red", [255, 0, 0]),
        ("Green", [0, 255, 0]),
        yellow,
        ("Purple", PURPLE),
    ];
    check(serial, first);

    // A finger pulls the list past its start and holds it. Android stretches its rows.
    let [[_, top, ..], [_, below, ..]] = find(serial, ["text=\"Red\"", "text=\"Green\""]);
    let row = below - top;
    let ends = |screen: &Screen| {
        let x = screen.width as i32 * 9 / 10;
        (top..).find(|y| screen.at(x, *y) != [255, 0, 0]).unwrap() - top
    };
    // At some densities a row ends within a pixel.
    let is_whole = || (ends(&Screen::take(serial)) - row).abs() <= 1;
    assert!(is_whole());
    // What is over the list is not here.
    let x = Screen::take(serial).width / 10;
    let touch = |does: &str, y: i32| format!("input motionevent {does} {x} {}", top + y);
    let mut pull = vec![touch("DOWN", row / 2)];
    pull.extend((1..=10).map(|step| touch("MOVE", row / 2 + step * row / 2)));
    // One command, because a finger that rests before it moves can mean something else.
    assert!(adb(serial, &["shell", &pull.join(";")]).0);
    let stretched = ends(&Screen::take(serial));
    assert!(stretched > row + 2, "{stretched} and {row}");
    assert!(adb(serial, &["shell", &touch("UP", row / 2 + 5 * row)]).0);
    let end = Instant::now() + Duration::from_secs(5);
    while !is_whole() {
        assert!(Instant::now() < end, "it stays stretched");
    }

    // The list goes to its end, under what is over it.
    let [[left, top, right, bottom]] = find(serial, [&format!("{PKG}:id/list\"")]);
    let [x, up, down] = [(left + right) / 2, top + 20, bottom - 20].map(|at| at.to_string());
    for _ in 0..2 {
        adb(
            serial,
            &["shell", "input", "swipe", &x, &down, &x, &up, "300"],
        );
    }
    let ada = ("Ada", GOLD);
    let moved = [("Blue", [0, 0, 255]), ada, yellow, ("Purple", PURPLE)];
    check(serial, moved);

    // A dialog has a window of its own, and is drawn again when it opens again.
    for _ in 0..2 {
        tap(serial, "ask-button");
        check(serial, [("Cyan", [0, 255, 255])]);
        tap(serial, "done");
        check(serial, moved);
    }

    // What both pages show was drawn once, and is shown each time.
    for _ in 0..2 {
        tap(serial, "open");
        // The grey box has a transform.
        let grey = ("Grey", [128, 128, 128]);
        let web = ("Orange", [255, 165, 0]);
        let native = ("Teal", [0, 128, 128]);
        check(
            serial,
            [grey, ("Back", FACE), web, native, ("Purple", PURPLE)],
        );
        tap(serial, "back");
        check(serial, [yellow, ("Purple", PURPLE)]);
    }
    // The dialog takes the surface of a box of that page.
    tap(serial, "ask-button");
    check(serial, [("Cyan", [0, 255, 255])]);
    drop(opened);

    // Such a page is in whole frames, also when the device is turned and turned back. They show through the field.
    fs::write(app.join("app.contract"), PLAIN).unwrap();
    let tan = root.join("web/tests/pictures/assets/thumb.png");
    fs::copy(tan, app.join("assets/tan.png")).unwrap();
    let turned = Turned::new(serial);
    let opened = open(serial, &app);
    let shows = || check(serial, [("Purple", PURPLE), ("Ada", PURPLE)]);
    // Until the page shows, the layer can be another app's.
    shows();
    let upright = layer(serial, "");
    turned.to("1");
    let across = layer(serial, &upright);
    shows();
    turned.to("0");
    layer(serial, &across);
    shows();

    // At rest only the renderer has the pixels of a picture, until the picture leaves the page.
    check(serial, [("Tan", TAN)]);
    std::thread::sleep(Duration::from_secs(3));
    // The dashes of a line go through all between.
    let [[_, top, right, bottom]] = find(serial, ["text=\"Line\""]);
    let reds = |screen: &Screen| {
        let row = right + 1..screen.width as i32;
        let red = |x: &i32| screen.at(*x, (top + bottom) / 2) == [255, 0, 0];
        row.filter(red).count()
    };
    tap(serial, "swap");
    let (mut seen, end) = (vec![], Instant::now() + Duration::from_secs(90));
    while Instant::now() < end && !matches!(seen[..], [.., last, now] if last == now && now > 0) {
        seen.push(reds(&Screen::take(serial)));
        // The line has grown by the next one, unless it is whole.
        std::thread::sleep(Duration::from_millis(250));
    }
    let whole = *seen.last().unwrap();
    assert!(seen.is_sorted() && whole > 100, "{seen:?}");
    let is_between = |reds: &usize| (1..whole).contains(reds);
    assert!(seen.iter().any(is_between), "{seen:?}");
    check(serial, [("Away", PURPLE)]);
    tap(serial, "swap");
    check(serial, [("Tan", TAN)]);
    drop(opened);

    // A row that a finger holds has its picture with it.
    fs::write(app.join("app.contract"), DRAGGED).unwrap();
    let opened = open(serial, &app);
    check(serial, [("Alpha", GOLD), ("Gamma", GOLD)]);
    let [[left, top, right, bottom]] = find(serial, ["\"Move Alpha\""]);
    let ([x, y], side) = ([(left + right) / 2, (top + bottom) / 2], right - left);
    let row_shows = |y: i32| {
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            let screen = Screen::take(serial);
            let seen = [x, x + side].map(|x| screen.at(x, y));
            if seen == [PURPLE, TAN] {
                break;
            }
            assert!(Instant::now() < end, "{seen:?} in the row at {y}");
        }
    };
    row_shows(y);
    let mut hold = vec![format!("input motionevent DOWN {x} {y}")];
    hold.extend((1..=6).map(|step| format!("input motionevent MOVE {x} {}", y + step * side / 4)));
    assert!(adb(serial, &["shell", &hold.join(";")]).0);
    let held = y + 6 * side / 4;
    row_shows(held);
    let up = format!("input motionevent UP {x} {held}");
    assert!(adb(serial, &["shell", &up]).0);
    drop(opened);

    // The fields of a list are in its whole frames, and the window draws none while the list scrolls.
    fs::write(app.join("app.contract"), list()).unwrap();
    let opened = open(serial, &app);
    let [[left, top, right, bottom]] = find(serial, ["text=\"Row 5 "]);
    let (end, height) = (right - 20, bottom - top);
    let gold = |screen: &Screen| {
        let rows = (top - 4 * height..top + 4 * height).filter(|y| screen.at(end, *y) == GOLD);
        rows.count() as i32
    };
    let before = gold(&Screen::take(serial));
    assert!(before > 4 * height, "{before} of {height}");
    // Android's accessibility has just read the page, and the canvas draws the fields for that.
    std::thread::sleep(Duration::from_secs(2));
    let scroll = format!(
        "dumpsys gfxinfo {PKG} reset > /dev/null; input swipe {left} {bottom} {left} {} 300; sleep 2; \
    dumpsys gfxinfo {PKG} | grep 'Total frames rendered'",
        top - 4 * height
    );
    let (_, drawn, _) = adb(serial, &["shell", &scroll]);
    let frames: u32 = drawn.trim().rsplit(' ').next().unwrap().parse().unwrap();
    assert!(frames < 10, "the window has drawn {frames} frames");
    let after = Screen::take(serial);
    assert!(
        (gold(&after) - before).abs() <= height,
        "{} and {before}",
        gold(&after)
    );

    // Their words change there.
    let words = |screen: &Screen| {
        let rows = top - 4 * height..top + 4 * height;
        let all = rows.flat_map(|y| (left..end).map(move |x| [x, y]));
        all.map(|[x, y]| screen.at(x, y)).collect::<Vec<_>>()
    };
    let end = Instant::now() + Duration::from_secs(10);
    while words(&Screen::take(serial)) == words(&after) {
        assert!(
            Instant::now() < end,
            "the words of the fields stay the same"
        );
    }
    check(serial, [("Head", PURPLE)]);
    drop(opened);

    // What is behind a tinted material is blurred while Android blurs, and shows through its colour otherwise.
    fs::write(app.join("app.contract"), GLASS).unwrap();
    let property = |name| {
        adb(serial, &["shell", "getprop", name])
            .1
            .trim()
            .to_string()
    };
    let version = property("ro.build.version.sdk_full");
    let version = version.parse::<f32>().unwrap_or_default();
    let blurs = version >= 37.2 && property("ro.surface_flinger.supports_background_blur") == "1";
    let [no_blurs, contrast] = [NO_BLURS, CONTRAST].map(|name| Setting::new(serial, name));
    contrast.set("0");
    let _opened = open(serial, &app);
    for on in [true, false] {
        no_blurs.set(if on { "0" } else { "1" });
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            let id = format!("{PKG}:id/glass\"");
            let [glass, words] = find(serial, [&id, "text=\"Clear\""]);
            let [left, top, right, bottom] = glass;
            let (edge, y, by) = (
                (left + right) / 2,
                (top + 3 * bottom) / 4,
                (right - left) / 40,
            );
            let screen = Screen::take(serial);
            let [black, white] = [edge - by, edge + by].map(|x| screen.at(x, y)[0]);
            let is_right = match on && blurs {
                true => black > 40 && white < 150 && black < white,
                false => black == 0 && (190..=192).contains(&white),
            };
            let [left, top, right, bottom] = words;
            let mut inside = (top..bottom).flat_map(|y| (left..right).map(move |x| [x, y]));
            let has_ink = inside.any(|[x, y]| screen.at(x, y)[2] > 200 && screen.at(x, y)[1] < 100);
            if is_right && has_ink {
                break;
            }
            assert!(
                Instant::now() < end,
                "with blurs {on}: {black} and {white} beside the edge, and ink {has_ink}"
            );
        }
    }

    // Blue words are black or white while Android has text of high contrast, and it says so.
    for on in [true, false] {
        contrast.set(if on { "1" } else { "0" });
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            let [[left, top, right, bottom]] = find(serial, ["text=\"Clear\""]);
            let screen = Screen::take(serial);
            let mut inside = (top..bottom).flat_map(|y| (left..right).map(move |x| [x, y]));
            let is_blue = inside.any(|[x, y]| screen.at(x, y)[2] > 200 && screen.at(x, y)[1] < 100);
            if is_blue != (on && version >= 36.) {
                break;
            }
            assert!(
                Instant::now() < end,
                "with high contrast {on}: blue is {is_blue}"
            );
        }
    }
}
