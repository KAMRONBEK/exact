//! Publish once per app and open a fresh private desktop for each case.
use super::*;
use crate::test_driver::{expect, TestResult};
use contract_syntax::{Step, TapForm};
use std::collections::BTreeMap;
use test_files::{shown, Case};
use web_test::{Problem, Unpublished};

/// A crop in the window's own pixels, of which a logical pixel can have several.
pub struct Shot {
    pub width: usize,
    /// Three bytes for each pixel, in rows from the top.
    pub rgb: Vec<u8>,
}

#[derive(Debug, PartialEq)]
pub enum WindowsInput<'a> {
    Tap,
    Type(&'a str, bool),
    Key {
        code: u16,
        phase: Option<&'a str>,
        duration: Option<f64>,
    },
    Drag(&'a Step),
}

/// A Rust canvas that the case showed. The codes and the words of a failure come from a fixed list.
#[derive(Clone, Debug, PartialEq)]
pub struct Canvas {
    pub name: String,
    pub adapter: String,
    /// The step, the reason and the reason in words.
    pub failed: Option<(&'static str, &'static str, String)>,
}

impl Canvas {
    fn row(&self) -> Value {
        let mut row = json!({"name": self.name});
        if !self.adapter.is_empty() {
            row["adapter"] = json!(self.adapter);
        }
        if let Some((step, reason, words)) = &self.failed {
            row["failed"] = json!({"step": step, "reason": reason, "message": words});
        }
        row
    }

    fn note(&self) -> Option<String> {
        let (step, _, words) = self.failed.as_ref()?;
        let step = step.replace('-', " ");
        let mut note = format!(" Canvas {:?} failed at the {step} step. {words}", self.name);
        if !self.adapter.is_empty() {
            note.push_str(&format!(" The adapter was {:?}.", self.adapter));
        }
        Some(note)
    }
}

#[derive(Default)]
pub struct Ended {
    pub canvases: Vec<Canvas>,
    /// Whether the app printed errors, which are now in the file that `end` got.
    pub stderr: bool,
}

pub trait WindowsTestHost {
    fn input(&mut self, id: &str, input: WindowsInput<'_>) -> Result<(), Problem>;
    fn expect(
        &mut self,
        id: &str,
        check: &dyn Fn(&str, bool, bool) -> Option<String>,
    ) -> Result<(), Problem>;
    /// `rect` has the left, top, width and height in logical pixels of the element.
    fn screenshot(&mut self, id: &str, rect: [u32; 4]) -> Result<Shot, Problem>;
    /// What the window leaves behind after the last step. `errors` is the file for the app's last
    /// errors if the case did not pass.
    fn end(&mut self, errors: Option<&Path>) -> Ended;
}

pub type Start = Box<dyn Fn(Option<(&str, &Path)>) -> Result<Box<dyn WindowsTestHost>, String>>;
pub(super) type Publish = fn(&Path, &Path) -> Result<Start, Unpublished>;

pub fn windows_test(request: &Request, publish: Publish) -> Outcome {
    run_tests(request, None, Some(Driver::Windows(publish)))
}

enum Action<'a> {
    Display(&'a str, &'a str),
    Input(&'a str, WindowsInput<'a>),
    Check(&'a str, &'a Step),
    Screenshot(&'a str, [u32; 4], &'a str, Option<(u8, u16)>),
}

impl<'a> Action<'a> {
    /// Whether later steps can run after this one finds a mismatch.
    fn is_independent(&self) -> bool {
        matches!(self, Self::Check(..) | Self::Screenshot(.., Some(_)))
    }

    fn execute(
        self,
        window: &mut dyn WindowsTestHost,
        inputs: &mut Vec<String>,
        screenshots: &mut BTreeMap<&'a str, Shot>,
    ) -> Result<(), Problem> {
        match self {
            Self::Display(..) => Ok(()), // Supplied before launch.
            Self::Input(id, input) => {
                let verb = match input {
                    WindowsInput::Tap => "tap",
                    WindowsInput::Type(..) => "type",
                    WindowsInput::Key { .. } => "key",
                    WindowsInput::Drag(_) => "drag",
                };
                window.input(id, input)?;
                inputs.push(format!("{verb} {id}"));
                Ok(())
            }
            Self::Check(id, step) => window.expect(id, &|text, focused, disabled| match step {
                Step::ExpectText { value, .. } => (text != value)
                    .then(|| format!("Expected text {id:?} to be {value:?}, got {text:?}.")),
                Step::ExpectFocused { .. } => expect::focused(id, Ok(focused)),
                Step::ExpectDisabled { .. } => expect::disabled(step, Some(disabled)),
                _ => unreachable!("only admitted checks"),
            }),
            Self::Screenshot(id, rect, name, limits) => {
                let shot = window.screenshot(id, rect)?;
                let Some(limits) = limits else {
                    screenshots.insert(name, shot);
                    return Ok(());
                };
                let Some(saved) = screenshots
                    .get(name)
                    .filter(|s| (s.width, s.rgb.len()) == (shot.width, shot.rgb.len()))
                else {
                    return Err(Problem::Incomplete(format!(
                        "The window's scale changed after screenshot {name:?}."
                    )));
                };
                let why = expect::screenshot(
                    (id, name, limits),
                    (&saved.rgb, &shot.rgb),
                    (shot.width, 3),
                    (rect[2], rect[3]),
                );
                why.map_or(Ok(()), |why| Err(Problem::Failed(why)))
            }
        }
    }
}

/// Virtual keys for the DOM names in the browser driver.
fn virtual_key(key: &str) -> Option<u16> {
    Some(match key {
        "Backspace" => 8,
        "Tab" => 9,
        "Enter" => 13,
        "Shift" => 16,
        "Control" => 17,
        "Alt" => 18,
        "Escape" => 27,
        "PageUp" => 33,
        "PageDown" => 34,
        "End" => 35,
        "Home" => 36,
        "ArrowLeft" => 37,
        "ArrowUp" => 38,
        "ArrowRight" => 39,
        "ArrowDown" => 40,
        "Insert" => 45,
        "Delete" => 46,
        "Meta" => 91,
        " " => 32,
        _ if key.len() == 1 && key.as_bytes()[0].is_ascii_alphanumeric() => {
            u16::from(key.as_bytes()[0].to_ascii_uppercase())
        }
        _ => {
            let n = key.strip_prefix('F')?.parse::<u16>().ok()?;
            if !(1..=12).contains(&n) || key != format!("F{n}") {
                return None;
            }
            111 + n
        }
    })
}

fn admit(
    test: &contract_syntax::TestDecl,
) -> Result<Vec<Action<'_>>, (contract_syntax::Span, String)> {
    if !test.hosts.is_empty() && !test.hosts.iter().any(|host| host == "windows") {
        return Err((
            test.span,
            format!("requires a host from {}", test.hosts.join(", ")),
        ));
    }
    test.steps.iter().enumerate().map(|(index, step)| {
        match step {
            Step::AnswerCall { source, body, span } => {
                if index != 0 {
                    return Err((*span, format!("Put the answer for {source:?} first so captureScreens can run at startup.")));
                }
                Ok(Action::Display(source, body))
            }
            _ => action(step),
        }
    }).collect()
}

fn action(step: &Step) -> Result<Action<'_>, (contract_syntax::Span, String)> {
    match step {
        Step::Tap {
            target,
            form: TapForm::Press,
            modifiers,
            ..
        } if modifiers.is_empty() => Ok(Action::Input(target, WindowsInput::Tap)),
        Step::Type {
            target,
            text,
            append,
            ..
        } => Ok(Action::Input(target, WindowsInput::Type(text, *append))),
        Step::Key {
            target,
            key,
            phase,
            duration,
            ..
        } => {
            let Some(code) = virtual_key(key) else {
                let why = format!("Unknown key {key:?}. Use a key name such as `Enter` or type text without `key`.");
                return Err((step.span(), why));
            };
            if duration.is_some_and(|ms| ms > 20_000.) {
                return Err((
                    step.span(),
                    "Hold a key for at most 20000 milliseconds.".into(),
                ));
            }
            Ok(Action::Input(
                target,
                WindowsInput::Key {
                    code,
                    phase: phase.as_deref(),
                    duration: *duration,
                },
            ))
        }
        Step::Drag {
            target,
            release: None,
            into: None,
            during,
            path,
            press,
            over,
            hold,
            ..
        } if during.is_empty() && path.iter().all(|leg| leg.during.is_empty()) => {
            let times = [*press, *over, *hold]
                .into_iter()
                .chain(path.iter().flat_map(|leg| [leg.over, leg.hold]));
            if times.flatten().any(|ms| !(0. ..=20_000.).contains(&ms)) {
                return Err((
                    step.span(),
                    "Use 0 to 20000 milliseconds for each drag time.".into(),
                ));
            }
            Ok(Action::Input(target, WindowsInput::Drag(step)))
        }
        Step::ExpectText { target, .. }
        | Step::ExpectFocused { target, .. }
        | Step::ExpectDisabled { target, .. }
            if !target.is_empty() =>
        {
            Ok(Action::Check(target, step))
        }
        Step::ScreenshotRegion {
            target,
            rect,
            name,
            within,
            except,
            ..
        } => Ok(Action::Screenshot(
            target,
            *rect,
            name,
            within.map(|n| (n, *except)),
        )),
        _ => {
            if let Some(why) = step.host_refusal("windows") {
                return Err((step.span(), why));
            }
            let why = format!(
                    "Windows tests do not support `{}`. Use a tap, drag, edit, key, text or control check, or screenshot comparison with a testId.",
                    step.kind()
                );
            Err((step.span(), why))
        }
    }
}

pub(super) fn run(
    publish: Publish,
    cwd: &Path,
    app: &Path,
    cases: &[Case<'_>],
    findings: &mut Vec<Diagnostic>,
) -> Vec<(TestResult, Vec<String>)> {
    let mut built = None;
    let mut rows: Vec<_> = cases
        .iter()
        .map(|_| (TestResult::default(), Vec::new()))
        .collect();
    for (at, (case, (result, inputs))) in cases.iter().zip(&mut rows).enumerate() {
        let test = case.test;
        let steps = match admit(test) {
            Ok(steps) => steps,
            Err(reason) => {
                result.unknown = Some(reason);
                continue;
            }
        };
        let display = if let Some(Action::Display(source, body)) = steps.first() {
            let staged = tempfile::tempdir()
                .map_err(|e| e.to_string())
                .and_then(|dir| {
                    crate::test_driver::screens::prepare(case.root, body, Some(dir.path()))?;
                    Ok((*source, dir))
                });
            match staged {
                Ok(pair) => Some(pair),
                Err(why) => {
                    result.unknown = Some((test.steps[0].span(), why));
                    continue;
                }
            }
        } else {
            None
        };
        let published =
            built.get_or_insert_with(|| case.publish(app, "windows", findings, publish));
        let mut window = match published
            .as_ref()
            .map_err(Clone::clone)
            .and_then(|(start, _)| start(display.as_ref().map(|(name, path)| (*name, path.path()))))
        {
            Ok(window) => window,
            Err(why) => {
                result.unknown = Some((test.span, why));
                continue;
            }
        };
        let mut screenshots = BTreeMap::new();
        for (step, action) in test.steps.iter().zip(steps) {
            let independent = action.is_independent();
            if let Err(problem) = action.execute(&mut *window, inputs, &mut screenshots) {
                let independent = independent && matches!(problem, Problem::Failed(_));
                problem.record(step.span(), result);
                if !independent {
                    break;
                }
            }
        }
        let passed = result.failures.is_empty() && result.unknown.is_none();
        let errors = errors_file(cwd, app, at + 1);
        let ended = window.end((!passed).then_some(&errors));
        tell(result, ended, shown(cwd, &errors));
    }
    rows
}

/// The app's folder holds the file. For a component that runs by itself it is the current folder,
/// and the file has the component's name.
fn errors_file(cwd: &Path, app: &Path, case: usize) -> PathBuf {
    let (home, component) = if app.is_file() {
        let name = shown(cwd, app).with_extension("").display().to_string();
        (cwd, name.replace(['/', '\\', ':'], "-") + "-")
    } else {
        (app, String::new())
    };
    home.join(format!(
        "target/exact-windows/tests/{component}case-{case}.stderr.txt"
    ))
}

/// Add what the window says to the case's row, and why a canvas failed to each line of a failure.
fn tell(result: &mut TestResult, ended: Ended, errors: &Path) {
    let stderr = ended.stderr.then(|| errors.display().to_string());
    let whys = result.failures.iter_mut().chain(&mut result.unknown);
    let canvases: String = ended.canvases.iter().filter_map(Canvas::note).collect();
    for (at, (_, why)) in whys.enumerate() {
        why.push_str(&canvases);
        if let Some(file) = stderr.as_ref().filter(|_| at == 0) {
            why.push_str(&format!(" The app's last errors are in {file}."));
        }
    }
    result.canvases = ended.canvases.iter().map(Canvas::row).collect();
    result.stderr = stderr;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The two pixels on either side of the join in a window at 100%.
    struct Join {
        pixels: [u8; 2],
        edited: bool,
    }

    impl WindowsTestHost for Join {
        fn end(&mut self, _: Option<&Path>) -> Ended {
            Ended::default()
        }

        fn input(&mut self, id: &str, input: WindowsInput<'_>) -> Result<(), Problem> {
            match (id, input) {
                (
                    "stage",
                    WindowsInput::Drag(Step::Drag {
                        from: Some((x, y)),
                        dx,
                        mouse: true,
                        ..
                    }),
                ) => {
                    assert!(*x < 720. && x + dx >= 720. && *y == 40.);
                    self.edited = true;
                }
                ("Undo", WindowsInput::Tap) => self.edited = false,
                _ => panic!("unexpected input"),
            }
            Ok(())
        }

        fn expect(
            &mut self,
            _: &str,
            _: &dyn Fn(&str, bool, bool) -> Option<String>,
        ) -> Result<(), Problem> {
            unreachable!()
        }

        fn screenshot(&mut self, id: &str, rect: [u32; 4]) -> Result<Shot, Problem> {
            assert_eq!(id, "stage");
            assert_eq!(rect, [719, 40, 2, 1]);
            let pixels = if self.edited { [0, 0] } else { self.pixels };
            Ok(Shot {
                width: 2,
                rgb: pixels.into_iter().flat_map(|gray| [gray; 3]).collect(),
            })
        }
    }

    #[test]
    fn screen_answer_precedes_launch() {
        let file = contract_syntax::parse(
            r#"test "overlay" on windows:
  answer call "captureScreens" with {"displays":[{"image":"left.png","left":-720,"top":0,"scale":1.5,"primary":false},{"image":"display.png","left":0,"top":0,"scale":1,"primary":true}],"pointerX":-600,"pointerY":40}
  remember screenshot "stage" at 719 40 size 2 1 as before
  tap "stage" drag 800 0 from 120 40 mouse
  expect screenshot "stage" at 719 40 size 2 1 matches before
  tap "Undo"
  expect screenshot "stage" at 719 40 size 2 1 matches before
"#,
        )
        .unwrap();
        let mut test = file.tests.into_iter().next().unwrap();
        let dir = tempfile::tempdir().unwrap();
        for (name, gray) in [("display.png", 94), ("left.png", 17)] {
            let file = std::fs::File::create(dir.path().join(name)).unwrap();
            png::Encoder::new(file, 720, 900)
                .write_header()
                .unwrap()
                .write_image_data(&vec![gray; 720 * 900])
                .unwrap();
        }
        let mut alias = test.clone();
        if let Step::AnswerCall { source, .. } = &mut alias.steps[0] {
            *source = "snap".into();
        }
        let cases = [&test, &alias].map(|test| Case {
            root: dir.path(),
            source: "",
            test,
        });
        let rows = run(
            |_, _| {
                Ok(Box::new(|path| {
                    let (name, dir) = path.unwrap();
                    assert!(matches!(name, "captureScreens" | "snap"));
                    let manifest: Value =
                        serde_json::from_slice(&std::fs::read(dir.join("screens.json")).unwrap())
                            .unwrap();
                    assert_eq!(
                        manifest,
                        json!([
                            [-720, 0, 1440, 900],
                            [-600., 40.],
                            [[[0, 0, 720, 900], 1.], [[-720, 0, 0, 900], 1.5]]
                        ])
                    );
                    let pixel = |i, x: usize| {
                        let bytes = std::fs::read(dir.join(format!("{i}.png"))).unwrap();
                        let mut png = png::Decoder::new(std::io::Cursor::new(bytes))
                            .read_info()
                            .unwrap();
                        let mut pixels = vec![0; 720 * 900];
                        png.next_frame(&mut pixels).unwrap();
                        pixels[40 * 720 + x]
                    };
                    let pixels = [pixel(1, 719), pixel(0, 0)];
                    assert_eq!(pixels, [17, 94]);
                    Ok(Box::new(Join {
                        pixels,
                        edited: false,
                    }))
                }))
            },
            dir.path(),
            dir.path(),
            &cases,
            &mut Vec::new(),
        );
        assert_eq!(rows.len(), cases.len());
        for (result, inputs) in rows {
            assert_eq!(result.unknown, None);
            assert_eq!(inputs, ["drag stage", "tap Undo"]);
            let failures = result.failures;
            assert_eq!(failures.len(), 1, "{failures:?}");
            assert_eq!(failures[0].0.line, 5);
            assert!(
                failures[0].1.contains("2 of 2 pixels differ"),
                "{failures:?}"
            );
        }
        test.steps.reverse();
        assert!(admit(&test).is_err());
    }

    #[test]
    fn windows_plans_edits_keys_drags_and_control_checks() {
        let source = r#"test "label" on windows:
  expect enabled "field"
  type "field" "Ink"
  expect focused "field"
  type "field" key "Enter"
  expect disabled "save"
  type "pad" "手"
  type "pad" key "Control" down
  type "pad" key "z"
  type "pad" key "Control" up
  tap "pad" drag 24 -8 from 12 16 mouse
"#;
        let file = contract_syntax::parse(source).unwrap();
        let test = &file.tests[0];
        let actions = admit(test).unwrap();
        let mut inputs = Vec::new();
        let mut meter = Meter(0);
        let mut shots = BTreeMap::new();
        for action in actions {
            assert!(action.execute(&mut meter, &mut inputs, &mut shots).is_ok());
        }
        assert_eq!(
            inputs,
            [
                "type field",
                "key field",
                "type pad",
                "key pad",
                "key pad",
                "key pad",
                "drag pad"
            ]
        );
        let plan = admit(test).unwrap();
        let keys: Vec<_> = plan
            .iter()
            .filter_map(|action| match action {
                Action::Input(_, WindowsInput::Key { code, phase, .. }) => Some((*code, *phase)),
                _ => None,
            })
            .collect();
        assert_eq!(
            keys,
            [(13, None), (17, Some("down")), (90, None), (17, Some("up"))]
        );
        assert!(matches!(
            plan[1],
            Action::Input("field", WindowsInput::Type("Ink", false))
        ));
        assert!(matches!(
            plan[9],
            Action::Input(
                "pad",
                WindowsInput::Drag(Step::Drag {
                    from: Some((12., 16.)),
                    dx: 24.,
                    dy: -8.,
                    ..
                })
            )
        ));
    }

    #[test]
    fn named_keys_and_drag_paths_preserve_their_arguments() {
        for (name, code) in [
            ("Alt", 18),
            ("Shift", 16),
            ("Meta", 91),
            ("ArrowLeft", 37),
            ("F12", 123),
        ] {
            assert_eq!(virtual_key(name), Some(code));
        }
        for name in ["F0", "F13", "F001", "Control+z"] {
            assert_eq!(virtual_key(name), None);
        }
        let source = r#"test "path":
  type "field" "more" append
  type "pad" key "Shift" for 200
  tap "pad" drag to "bin" over 100 mouse
  tap "pad" drag 8 0 then -8 0
test "too long":
  type "pad" key "Shift" for 20001
test "hostless":
  tap "pad" drag 8 0 from 1 1 release 2 3
"#;
        let file = contract_syntax::parse(source).unwrap();
        let actions = admit(&file.tests[0]).unwrap();
        assert!(matches!(
            actions[0],
            Action::Input("field", WindowsInput::Type("more", true))
        ));
        assert!(matches!(
            actions[1],
            Action::Input(
                "pad",
                WindowsInput::Key {
                    code: 16,
                    duration: Some(200.),
                    ..
                }
            )
        ));
        assert!(admit(&file.tests[1]).is_err());
        assert!(admit(&file.tests[2]).is_err());
    }

    #[test]
    fn each_control_mismatch_is_reported_and_invalid_keys_never_launch() {
        let source = r#"test "wrong states":
  expect disabled "field"
  expect focused "save"
  expect enabled "save"
test "bad key":
  type "field" key "Entr"
"#;
        let file = contract_syntax::parse(source).unwrap();
        let root = Path::new(".");
        let cases: Vec<_> = file
            .tests
            .iter()
            .map(|test| Case { root, source, test })
            .collect();
        let rows = run(
            |_, _| Ok(Box::new(|_| Ok(Box::new(Meter(0))))),
            root,
            root,
            &cases,
            &mut vec![],
        );
        assert_eq!(rows[0].0.failures.len(), 3);
        assert!(rows[1].0.unknown.as_ref().unwrap().1.contains("Entr"));
    }

    struct Window;

    impl WindowsTestHost for Window {
        fn end(&mut self, _: Option<&Path>) -> Ended {
            Ended::default()
        }

        fn input(&mut self, _: &str, _: WindowsInput<'_>) -> Result<(), Problem> {
            Err(Problem::Failed("missed".into()))
        }

        fn expect(
            &mut self,
            id: &str,
            _: &dyn Fn(&str, bool, bool) -> Option<String>,
        ) -> Result<(), Problem> {
            Err(Problem::Failed(id.into()))
        }

        fn screenshot(&mut self, _: &str, _: [u32; 4]) -> Result<Shot, Problem> {
            Err(Problem::Incomplete("no picture".into()))
        }
    }

    /// Every step finds nothing, since the page left the canvas when it failed.
    struct Failing(Vec<Canvas>);

    impl WindowsTestHost for Failing {
        fn input(&mut self, _: &str, _: WindowsInput<'_>) -> Result<(), Problem> {
            Ok(())
        }

        fn expect(
            &mut self,
            id: &str,
            _: &dyn Fn(&str, bool, bool) -> Option<String>,
        ) -> Result<(), Problem> {
            match id {
                "fine" => Ok(()),
                _ => Err(Problem::Failed("No painted element.".into())),
            }
        }

        fn screenshot(&mut self, _: &str, _: [u32; 4]) -> Result<Shot, Problem> {
            Err(Problem::Failed("No painted element.".into()))
        }

        fn end(&mut self, errors: Option<&Path>) -> Ended {
            Ended {
                canvases: std::mem::take(&mut self.0),
                stderr: errors.is_some(),
            }
        }
    }

    #[test]
    fn a_failed_canvas_explains_the_screenshot_and_the_check_that_miss_it() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
        write(
            "app.contract",
            "component App\n  view\n    text \"Hello\"\n",
        );
        let ran = |steps: &str, publish: Publish| {
            write(
                "app.test.contract",
                &format!("test \"ink\" on windows:\n{steps}"),
            );
            let request = Request {
                verb: "test",
                host: Some("windows"),
                target: None,
                more: vec![],
                flags: Default::default(),
                args: [("target", None)].into(),
                argv: vec![],
                cwd: dir.path().into(),
            };
            windows_test(&request, publish)
        };
        let failed: Publish = |_, _| {
            let why = "The driver did not open a device.".to_string();
            let ink = Canvas {
                name: "ink".into(),
                adapter: "SwiftShader".into(),
                failed: Some(("device", "not-opened", why)),
            };
            Ok(Box::new(move |_| Ok(Box::new(Failing(vec![ink.clone()])))))
        };
        for step in [
            "  expect text \"ink\" == \"Ink\"\n",
            "  remember screenshot \"ink\" at 0 0 size 8 8 as before\n",
        ] {
            let out = ran(step, failed);
            let said = "No painted element. Canvas \"ink\" failed at the device step. The driver did not open a device. The adapter was \"SwiftShader\". The app's last errors are in target/exact-windows/tests/case-1.stderr.txt.";
            assert!(out.findings[0].message.contains(said), "{:?}", out.findings);
            let row = &out.result["tests"][0];
            assert_eq!(row["canvases"][0]["failed"]["step"], "device");
            assert_eq!(
                row["stderr"],
                "target/exact-windows/tests/case-1.stderr.txt"
            );
            assert!(!out.text.contains("Canvas adapter"));
        }

        let fine = "  expect text \"fine\" == \"Fine\"\n";
        let drew = ran(fine, |_, _| {
            let canvas = |name: &str| Canvas {
                name: name.into(),
                adapter: "SwiftShader".into(),
                failed: None,
            };
            let both = vec![canvas("ink"), canvas("grid")];
            Ok(Box::new(move |_| Ok(Box::new(Failing(both.clone())))))
        });
        assert_eq!(drew.text, "1 tests, 0 failed\nCanvas adapter: SwiftShader");
        let row = json!({"name": "ink", "adapter": "SwiftShader"});
        assert_eq!(drew.result["tests"][0]["canvases"][0], row);

        // Two components that run by themselves from one folder keep their errors apart.
        write("Card.contract", "");
        let card = errors_file(dir.path(), &dir.path().join("Card.contract"), 2);
        let card = shown(dir.path(), &card);
        assert_eq!(
            card,
            Path::new("target/exact-windows/tests/Card-case-2.stderr.txt")
        );

        // An app without a canvas has the same receipt as before.
        let plain = ran(fine, |_, _| Ok(Box::new(|_| Ok(Box::new(Failing(vec![]))))));
        assert_eq!(plain.text, "1 tests, 0 failed");
        let row = json!({
            "file": "app.test.contract", "name": "ink", "failures": [], "injected": [],
            "carrier_asks": 0, "inputs": [], "checkpoint": null,
        });
        assert_eq!(plain.result["tests"][0], row);
    }

    /// A meter at 150% whose bar ends at the left of the crop until a tap on `high`.
    struct Meter(u8);

    impl WindowsTestHost for Meter {
        fn end(&mut self, _: Option<&Path>) -> Ended {
            Ended::default()
        }

        fn input(&mut self, id: &str, _: WindowsInput<'_>) -> Result<(), Problem> {
            self.0 = if id == "high" { 90 } else { self.0 };
            Ok(())
        }

        fn expect(
            &mut self,
            id: &str,
            check: &dyn Fn(&str, bool, bool) -> Option<String>,
        ) -> Result<(), Problem> {
            check("", id == "field", id == "save").map_or(Ok(()), |why| Err(Problem::Failed(why)))
        }

        fn screenshot(&mut self, _: &str, [.., w, h]: [u32; 4]) -> Result<Shot, Problem> {
            let [width, height] = [w, h].map(|n| n as usize * 3 / 2);
            let mut rgb = vec![204; width * height * 3];
            // The fourth row and column in the window's pixels.
            rgb[(3 * width + 3) * 3 + 2] = 204 - self.0;
            Ok(Shot { width, rgb })
        }
    }

    #[test]
    fn a_crop_is_compared_with_the_one_of_its_name() {
        let source = r#"test "same":
  remember screenshot "meter" at 144 12 size 32 24 as before
  tap "meter"
  expect screenshot "meter" at 144 12 size 32 24 matches before
test "moved":
  remember screenshot "meter" at 144 12 size 32 24 as before
  tap "high"
  expect screenshot "meter" at 144 12 size 32 24 matches before within 90
  expect screenshot "meter" at 144 12 size 32 24 matches before within 89
  expect screenshot "meter" at 144 12 size 32 24 matches before
"#;
        let file = contract_syntax::parse(source).unwrap();
        let root = Path::new(".");
        let cases: Vec<_> = file
            .tests
            .iter()
            .map(|test| Case { root, source, test })
            .collect();
        let rows = run(
            |_, _| Ok(Box::new(|_| Ok(Box::new(Meter(0))))),
            root,
            root,
            &cases,
            &mut vec![],
        );
        assert!(rows.iter().all(|(result, _)| result.unknown.is_none()));
        assert!(rows[0].0.failures.is_empty());
        let failures = &rows[1].0.failures;
        assert_eq!(
            failures
                .iter()
                .map(|(_, why)| why.as_str())
                .collect::<Vec<_>>(),
            [
                r#"screenshot "meter" differs from "before" at crop pixel (2, 2) by more than 89: 1 of 1728 pixels differ (0.06%), and the limit is 0 (0%)"#,
                r#"screenshot "meter" differs from "before" at crop pixel (2, 2) by more than 0: 1 of 1728 pixels differ (0.06%), and the limit is 0 (0%)"#,
            ]
        );
    }

    /// "Ink" in a field until Enter, then drawn by another rasterizer and moved by whole pixels.
    struct Lettering {
        drawn: bool,
        shift: (i32, i32),
    }

    impl Lettering {
        /// The share of a sample `w` wide and one pixel high that the strokes cover.
        fn coverage(x: f32, y: f32, w: f32) -> f32 {
            const STROKES: [[f32; 4]; 7] = [
                [4.3, 4.2, 4.3, 19.6],
                [9.4, 9.1, 9.4, 19.6],
                [9.4, 11.2, 14.7, 9.8],
                [14.7, 9.8, 15.6, 19.6],
                [20.2, 4.2, 20.2, 19.6],
                [20.2, 14.9, 25.8, 9.3],
                [21.9, 13.4, 26.3, 19.6],
            ];
            let inside = |n: &i32| {
                let (x, y) = (
                    x + w * ((n % 8) as f32 + 0.5) / 8.,
                    y + ((n / 8) as f32 + 0.5) / 8.,
                );
                STROKES.iter().any(|[ax, ay, bx, by]| {
                    let (dx, dy) = (bx - ax, by - ay);
                    let along = ((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy);
                    let along = along.clamp(0., 1.);
                    (x - ax - along * dx).hypot(y - ay - along * dy) < 1.1
                })
            };
            (0..64).filter(inside).count() as f32 / 64.
        }
    }

    impl WindowsTestHost for Lettering {
        fn end(&mut self, _: Option<&Path>) -> Ended {
            Ended::default()
        }

        fn input(&mut self, _: &str, _: WindowsInput<'_>) -> Result<(), Problem> {
            self.drawn = true;
            Ok(())
        }

        fn expect(
            &mut self,
            _: &str,
            _: &dyn Fn(&str, bool, bool) -> Option<String>,
        ) -> Result<(), Problem> {
            unreachable!("only crops")
        }

        fn screenshot(&mut self, _: &str, [.., w, h]: [u32; 4]) -> Result<Shot, Problem> {
            let mut rgb = Vec::new();
            for (y, x) in (0..h as i32).flat_map(|y| (0..w as i32).map(move |x| (y, x))) {
                for channel in 0..3 {
                    let ink = if self.drawn {
                        // One alpha for the three channels.
                        let (x, y) = (x - self.shift.0, y - self.shift.1);
                        Self::coverage(x as f32, y as f32, 1.)
                    } else {
                        // Each channel covers its own third of the pixel.
                        Self::coverage(x as f32 + channel as f32 / 3., y as f32, 1. / 3.)
                    };
                    rgb.push(255 - (ink * 255.) as u8);
                }
            }
            let width = w as usize;
            Ok(Shot { width, rgb })
        }
    }

    #[test]
    fn a_share_of_the_pixels_tells_aligned_letters_from_shifted_ones() {
        let check = |shift: (i32, i32), limit: &str| {
            let source = format!(
                r#"test "Ink" on windows:
  remember screenshot "stage" at 0 0 size 30 27 as typed
  type "field" key "Enter"
  expect screenshot "stage" at 0 0 size 30 27 matches typed {limit}
"#
            );
            let file = contract_syntax::parse(&source).unwrap();
            let mut window = Lettering {
                drawn: false,
                shift,
            };
            let (mut inputs, mut shots) = (Vec::new(), BTreeMap::new());
            admit(&file.tests[0])
                .unwrap()
                .into_iter()
                .find_map(|action| {
                    match action.execute(&mut window, &mut inputs, &mut shots).err()? {
                        Problem::Failed(why) => Some(why),
                        Problem::Incomplete(why) => panic!("{why}"),
                    }
                })
        };
        let shifts = [(-1, 0), (1, 0), (0, -1), (0, 1)];
        assert_eq!(check((0, 0), "except 23%"), None);
        for shift in shifts {
            let why = check(shift, "except 23%").expect("a shift passed");
            assert!(why.ends_with("and the limit is 186 (23%)"), "{why}");
        }
        let exact = check((0, 0), "").expect("an exact match");
        assert!(
            exact.ends_with("169 of 810 pixels differ (20.87%), and the limit is 0 (0%)"),
            "{exact}"
        );
        assert_eq!(check((0, 0), "except 0%"), Some(exact));
        // The printed share is the lowest that accepts the count.
        assert_eq!(check((0, 0), "except 20.87%"), None);
        assert!(check((0, 0), "except 20.86%").is_some());
        // `except` counts only the pixels beyond `within`.
        assert_eq!(check((0, 0), "within 160 except 0%"), None);
    }

    #[test]
    fn admit_before_launch_and_continue_only_independent_checks() {
        let source = r#"test "excluded" on ios
  tap "title"
test "unsupported":
  tap "title"
  expect tree has "title"
test "checks" on windows
  expect text "one" == "1"
  expect text "two" == "2"
  tap "missing"
  expect text "three" == "3"
test "secret":
  expect stored secret "token" none
"#;
        let file = contract_syntax::parse(source).unwrap();
        let root = Path::new(".");
        let cases: Vec<_> = file
            .tests
            .iter()
            .map(|test| Case { root, source, test })
            .collect();
        let rows = run(
            |_, _| Ok(Box::new(|_| Ok(Box::new(Window)))),
            root,
            root,
            &cases,
            &mut vec![],
        );
        assert!(rows[0].0.unknown.as_ref().unwrap().1.contains("ios"));
        assert!(rows[1]
            .0
            .unknown
            .as_ref()
            .unwrap()
            .1
            .contains("`ExpectTree`"));
        assert_eq!(
            rows[3].0.unknown.as_ref().unwrap().1,
            file.tests[3].steps[0].host_refusal("windows").unwrap()
        );
        assert_eq!(
            rows[2]
                .0
                .failures
                .iter()
                .map(|(_, why)| why.as_str())
                .collect::<Vec<_>>(),
            ["one", "two", "missed"]
        );
    }

    #[test]
    fn refusals_name_the_windows_build() {
        let source = "test \"check\":\n  tap \"title\"\n";
        let test = &contract_syntax::parse(source).unwrap().tests[0];
        let root = Path::new(".");
        let rows = run(
            |_, _| Err(Unpublished::Refused(vec![])),
            root,
            root,
            &[Case { root, source, test }],
            &mut vec![],
        );
        assert!(rows[0].0.unknown.as_ref().unwrap().1.contains("Windows"));
    }
}
