//! Drives an app through the C boundary as a shell does (LLP 1284).
use exact_ohos::*;
use std::ffi::{c_void, CStr};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

/// Each box at the top is green once its step has happened.
const APP: &str = r##"component App:
  state taps = 0
  state name = ""
  state answer = ""
  state waiting = false
  state ticked = false
  mutation told as shape string
  action tap:
    taps = taps + 1
  action write(text: string):
    name = text
  action shout:
    send told = loud(name)
  action ask:
    showModal("sure")
  action yes:
    answer = "yes"
  action open:
    showModal("sheet")
  action wait:
    waiting = true
  action tick:
    ticked = true
  task alarm when waiting:
    after(100, tick)
  view:
    column height=480 background-color="#336699":
      box height=20 background-color=(taps == 1 ? "#00ff00" : "#ff0000")
      box height=20 background-color=(name == "Zoë" ? "#00ff00" : "#ff0000")
      box height=20 background-color=((told ?? "") == "ZOË!" ? "#00ff00" : "#ff0000")
      box height=20 background-color=(answer == "yes" ? "#00ff00" : "#ff0000")
      button "Tap" press=tap appearance="none" height=40
      input value=name input=write submit=shout aria-label="Name" placeholder="@" height=40
      button "Ask" press=ask appearance="none" height=40
      button "Open" press=open appearance="none" height=40
      text "  Hello  ǀǀǀ\nǀ" white-space="pre-line" height=40 color="#ffffff"
      button "Wait" press=wait appearance="none" height=40
      box height=20 background-color=(ticked ? "#00ff00" : "#ff0000")
      dialog id="sure" role="alertdialog" aria-label="Sure?":
        text "It cannot be undone."
        button "Yes" press=yes commandfor="sure" command="close"
        button "No" commandfor="sure" command="close"
      dialog id="sheet" aria-label="More":
        text "A sheet"
"##;
const SCRIPT: &str = "export const loud = (text: string): string => text.toUpperCase() + \"!\";";

const SCALE: f32 = 2.;
const SIZE: (usize, usize) = (640, 960);
/// A row of the shell's buffer is longer than a row of the picture.
const STRIDE: usize = SIZE.0 * 4 + 16;
const GREEN: [u8; 4] = [0, 255, 0, 255];
const GROUND: [u8; 4] = [0x33, 0x66, 0x99, 255];

/// What a shell or the library can get wrong.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Seed {
    BlueFirst,
    OneFont,
    FingerStays,
    TextLost,
    NoScript,
    AlertDrawn,
    StaysInFront,
    TimerForgotten,
    OldScale,
}

/// Whether it is an alert, its title, its message and its buttons.
type Dialog = (bool, String, String, Vec<(u32, String)>);

/// What the shell was told, and what it shows.
struct Shell {
    seed: Option<Seed>,
    wake: Sender<()>,
    asked: Vec<(char, u16)>,
    field: Option<(u32, String, ExactOhosRect)>,
    dialog: Option<Dialog>,
}

fn string(text: ExactOhosText) -> String {
    let bytes = unsafe { std::slice::from_raw_parts(text.bytes.cast(), text.length) };
    std::str::from_utf8(bytes).unwrap().into()
}

unsafe extern "C" fn wake(sender: *mut c_void) {
    // Any thread can be here, so it reads nothing else of the shell.
    let wake = unsafe { &*std::ptr::addr_of!((*sender.cast::<Shell>()).wake) };
    let _ = wake.send(());
}

unsafe extern "C" fn font(
    shell: *mut c_void,
    character: u32,
    _family: u16,
    weight: u16,
    _italic: bool,
    font: *mut ExactOhosFont,
) -> bool {
    static SANS: &[u8] = include_bytes!("../../../fonts/explain-sans/ExplainSans-Regular.ttf");
    static OTHER: &[u8] = include_bytes!("../../../uniform/text/fonts/InterVariable.ttf");
    let asked = unsafe { &mut *std::ptr::addr_of_mut!((*shell.cast::<Shell>()).asked) };
    let seed = unsafe { *std::ptr::addr_of!((*shell.cast::<Shell>()).seed) };
    let character = char::from_u32(character).unwrap();
    asked.push((character, weight));
    let bytes = match character {
        'x' => SANS,
        _ if seed == Some(Seed::OneFont) => return false,
        _ => OTHER,
    };
    let (bytes, length) = (bytes.as_ptr(), bytes.len());
    unsafe {
        *font = ExactOhosFont {
            bytes,
            length,
            index: 0,
        }
    };
    true
}

unsafe extern "C" fn text_input(shell: *mut c_void, field: *const ExactOhosField) {
    let told = unsafe { field.as_ref() }.map(|f| (f.node, string(f.text), f.rect));
    unsafe { *std::ptr::addr_of_mut!((*shell.cast::<Shell>()).field) = told };
}

unsafe extern "C" fn dialog(shell: *mut c_void, dialog: *const ExactOhosDialog) -> bool {
    let told = unsafe { dialog.as_ref() }.map(|d| {
        let buttons = unsafe { std::slice::from_raw_parts(d.buttons, d.button_count) };
        let buttons = buttons.iter().map(|b| (b.node, string(b.label)));
        (
            d.alert,
            string(d.title),
            string(d.message),
            buttons.collect(),
        )
    });
    unsafe { *std::ptr::addr_of_mut!((*shell.cast::<Shell>()).dialog) = told };
    unsafe { *std::ptr::addr_of!((*shell.cast::<Shell>()).seed) != Some(Seed::AlertDrawn) }
}

struct Phone {
    session: Option<Box<ExactOhosSession>>,
    shell: *mut Shell,
    woken: Receiver<()>,
    pixels: Vec<u8>,
}

impl Phone {
    fn open(plan: &[u8], script: &[u8], seed: Option<Seed>) -> Self {
        let (wake_up, woken) = channel();
        let shell = Box::into_raw(Box::new(Shell {
            seed,
            wake: wake_up,
            asked: Vec::new(),
            field: None,
            dialog: None,
        }));
        let functions = ExactOhosShell {
            context: shell.cast(),
            wake,
            font,
            text_input,
            dialog,
        };
        let session = unsafe {
            exact_ohos_open(
                plan.as_ptr(),
                plan.len(),
                script.as_ptr(),
                script.len(),
                &functions,
                SIZE.0 as u32,
                SIZE.1 as u32,
                SCALE,
            )
        };
        Self {
            session: Some(session),
            shell,
            woken,
            pixels: vec![7; STRIDE * SIZE.1],
        }
    }

    fn session(&mut self) -> &mut ExactOhosSession {
        self.session.as_mut().unwrap()
    }

    fn shell(&self) -> &Shell {
        unsafe { &*self.shell }
    }

    fn error(&mut self) -> Option<String> {
        let why = exact_ohos_error(self.session());
        (!why.is_null()).then(|| unsafe { CStr::from_ptr(why) }.to_str().unwrap().to_owned())
    }

    /// Draw until nothing waits. A change waits for the picture of the one before.
    fn frame(&mut self) -> i32 {
        let (pixels, length) = (self.pixels.as_mut_ptr(), self.pixels.len());
        let mut drew = 0;
        loop {
            match unsafe { exact_ohos_frame(self.session(), pixels, length, STRIDE) } {
                -1 => return -1,
                now => drew = drew.max(now),
            }
            if self.woken.try_recv().is_err() {
                break;
            }
        }
        if drew == 1 && self.shell().seed == Some(Seed::BlueFirst) {
            let pixels = self.pixels.as_chunks_mut::<4>().0;
            pixels.iter_mut().for_each(|p| p.swap(0, 2));
        }
        drew
    }

    /// The pixel at a place of the page.
    fn at(&self, x: usize, y: usize) -> [u8; 4] {
        let at = y * SCALE as usize * STRIDE + x * SCALE as usize * 4;
        self.pixels[at..at + 4].try_into().unwrap()
    }

    /// The leftmost and rightmost columns with more light than the ground, in part of the page.
    fn ink(&self, rows: std::ops::Range<usize>) -> Option<(usize, usize)> {
        let lit = |&x: &usize| rows.clone().any(|y| self.at(x, y)[0] > 0x99);
        let mut columns = (0..320).filter(lit);
        let first = columns.next()?;
        Some((first, columns.next_back().unwrap_or(first)))
    }

    /// A finger taps a place of the page.
    fn tap(&mut self, x: f32, y: f32) {
        let (x, y) = (x * SCALE, y * SCALE);
        exact_ohos_touch(self.session(), 0, 1, x, y);
        if self.shell().seed != Some(Seed::FingerStays) {
            exact_ohos_touch(self.session(), 2, 1, x, y);
        }
    }

    fn write(&mut self, node: u32, text: &str, marked: bool) {
        if self.shell().seed != Some(Seed::TextLost) {
            let (bytes, length) = (text.as_ptr().cast(), text.len());
            unsafe { exact_ohos_text(self.session(), node, bytes, length, marked) };
        }
    }

    fn close(&mut self) {
        exact_ohos_close(self.session.take());
    }
}

impl Drop for Phone {
    fn drop(&mut self) {
        self.close();
        drop(unsafe { Box::from_raw(self.shell) });
    }
}

fn compiled() -> (Vec<u8>, Vec<u8>) {
    let hint = format!("placeholder=\"l{}\"", "\u{a0}".repeat(200));
    let app = APP.replace("placeholder=\"@\"", &hint);
    let plan = contract::compile(&app).unwrap_or_else(|why| panic!("{why:?}"));
    let script = exact_js_ibex_compile::compile_module("app.ts", SCRIPT).unwrap();
    (plan.encode(), script.bytes)
}

fn check(holds: bool, step: &'static str) -> Result<(), &'static str> {
    holds.then_some(()).ok_or(step)
}

/// Use the whole app, and name the first step that does not work.
fn use_app((plan, script): &(Vec<u8>, Vec<u8>), seed: Option<Seed>) -> Result<(), &'static str> {
    let script = match seed {
        Some(Seed::NoScript) => &[],
        _ => &script[..],
    };
    let mut phone = Phone::open(plan, script, seed);
    check(phone.error().is_none(), "open")?;

    // The picture, its rows and its text.
    check(phone.frame() == 1, "first picture")?;
    check(
        phone.at(300, 300) == GROUND && phone.at(0, 5) == [255, 0, 0, 255],
        "colours",
    )?;
    let past = &phone.pixels[SIZE.0 * 4..STRIDE];
    check(
        past.iter().all(|&byte| byte == 7) || seed == Some(Seed::BlueFirst),
        "stride",
    )?;
    let (from, to) = phone.ink(240..258).ok_or("text")?;
    check(from < 4 && (48..60).contains(&to), "text")?;
    let (_, to) = phone.ink(262..276).ok_or("second line")?;
    check(to < 8, "second line")?;
    let asked = &phone.shell().asked;
    let bars = asked.iter().filter(|(ch, _)| *ch == 'ǀ').count();
    check(asked.contains(&('x', 400)) && bars == 1, "font requests")?;
    check(phone.frame() == 0, "no picture without a change")?;

    // A finger.
    phone.tap(20., 100.);
    check(phone.frame() == 1 && phone.at(5, 5) == GREEN, "touch")?;

    // The keyboard, and the script that its action key runs.
    phone.tap(20., 140.);
    phone.frame();
    let (node, text, rect) = phone.shell().field.clone().ok_or("keyboard")?;
    check(
        text.is_empty() && rect.y >= 120. && rect.y + rect.height <= 160.,
        "keyboard",
    )?;
    // Only the start of the placeholder has ink, and only the end of the text. Both are in view.
    let faint = |x: usize| (125..155).any(|y| phone.at(x, y)[0] < 0xc0);
    check((2..30).any(faint), "placeholder")?;
    phone.write(node, &format!("{}l", " ".repeat(200)), false);
    phone.frame();
    let dark = |x: usize| (125..155).any(|y| phone.at(x, y)[0] < 0x80);
    check((200..310).any(dark), "typing")?;
    phone.write(node, "Zo", true);
    phone.write(node, "Zoë", false);
    phone.frame();
    check(phone.at(5, 25) == GREEN, "typing")?;
    exact_ohos_text_end(phone.session(), node, true);
    while phone.at(5, 45) != GREEN {
        let woken = phone.woken.recv_timeout(Duration::from_secs(20));
        woken.map_err(|_| "script")?;
        check(phone.frame() >= 0 && seed != Some(Seed::NoScript), "script")?;
    }
    check(phone.shell().field.is_some(), "keyboard stays")?;
    exact_ohos_text_end(phone.session(), node, false);
    phone.frame();
    check(phone.shell().field.is_none(), "keyboard away")?;

    // An alert of the system, and a sheet.
    phone.tap(20., 180.);
    check(phone.frame() == 1, "alert")?;
    let (alert, title, message, buttons) = phone.shell().dialog.clone().ok_or("alert")?;
    check(
        alert && title == "Sure?" && message == "It cannot be undone.",
        "alert",
    )?;
    check(
        buttons
            .iter()
            .map(|(_, label)| label.as_str())
            .eq(["Yes", "No"]),
        "alert",
    )?;
    check(phone.at(300, 300) == GROUND, "alert drawn once")?;
    phone.tap(20., 100.);
    exact_ohos_press(phone.session(), buttons[0].0);
    check(phone.frame() == 1 && phone.at(5, 65) == GREEN, "answer")?;
    check(
        phone.shell().dialog.is_none() && phone.at(5, 5) == GREEN,
        "answer",
    )?;
    phone.tap(20., 220.);
    phone.frame();
    let sheet = phone
        .shell()
        .dialog
        .as_ref()
        .is_some_and(|d| !d.0 && d.1 == "More");
    check(sheet && phone.at(300, 300) != GROUND, "sheet")?;
    let back = exact_ohos_back(phone.session());
    phone.frame();
    check(back && phone.at(300, 300) == GROUND, "back")?;

    // The background, where a timer waits, and another surface.
    phone.tap(20., 300.);
    let wait = exact_ohos_next_frame(phone.session());
    check((0. ..=100.).contains(&wait), "timer")?;
    if seed != Some(Seed::StaysInFront) {
        exact_ohos_foreground(phone.session(), false);
    }
    phone.tap(20., 100.);
    check(phone.frame() == 0, "background")?;
    check(exact_ohos_next_frame(phone.session()) == -1., "background")?;
    if seed != Some(Seed::TimerForgotten) {
        std::thread::sleep(Duration::from_secs_f64(wait / 1000.));
    }
    check(phone.frame() == 0, "background")?;
    exact_ohos_foreground(phone.session(), true);
    check(exact_ohos_next_frame(phone.session()) == 0., "timer")?;
    check(phone.frame() == 1 && phone.at(5, 330) == GREEN, "timer")?;
    check(phone.at(5, 5) == GREEN, "touch in the background")?;
    check(exact_ohos_next_frame(phone.session()) == -1., "timer")?;
    let scale = if seed == Some(Seed::OldScale) {
        SCALE
    } else {
        1.
    };
    exact_ohos_resize(phone.session(), SIZE.0 as u32, SIZE.1 as u32, scale);
    // The page is half as tall as the surface now.
    let drew = phone.frame() == 1;
    check(drew && phone.at(300, 450) == [255; 4], "resize")?;
    check(phone.error().is_none(), "error")
}

#[test]
fn seeded_an_app_is_used_through_the_boundary() {
    let app = compiled();
    assert_eq!(use_app(&app, None), Ok(()));
    let seeds = [
        (Seed::BlueFirst, "colours"),
        (Seed::OneFont, "text"),
        (Seed::FingerStays, "touch"),
        (Seed::TextLost, "typing"),
        (Seed::NoScript, "script"),
        (Seed::AlertDrawn, "alert drawn once"),
        (Seed::StaysInFront, "background"),
        (Seed::TimerForgotten, "timer"),
        (Seed::OldScale, "resize"),
    ];
    for (seed, step) in seeds {
        assert_eq!(use_app(&app, Some(seed)), Err(step), "{seed:?}");
    }
}

#[test]
fn seeded_a_session_says_why_it_stopped() {
    let (plan, script) = compiled();
    let why = |plan: &[u8], script: &[u8]| Phone::open(plan, script, None).error();
    assert_eq!(why(&plan, &script), None);
    assert!(why(&plan[1..], &script).unwrap().starts_with("the plan: "));
    assert!(why(&plan, b"text").is_some());

    let mut phone = Phone::open(&plan, &script, None);
    phone.pixels.truncate(STRIDE);
    assert_eq!(phone.frame(), -1);
    assert!(phone.error().unwrap().ends_with("cannot hold the picture"));
    assert_eq!(phone.frame(), -1, "it does not go on");

    let mut phone = Phone::open(&plan, &script, None);
    let (pixels, length) = (phone.pixels.as_mut_ptr(), phone.pixels.len());
    let drew = unsafe { exact_ohos_frame(phone.session(), pixels, length, usize::MAX) };
    assert_eq!(drew, -1, "no buffer has rows so far apart");

    // A worker can answer after the session has closed.
    let mut phone = Phone::open(&plan, &script, None);
    phone.close();
    assert!(phone.woken.try_recv().is_err());
}
