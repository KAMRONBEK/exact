//! One development publication per file. Each case opens in an isolated browser context.
use super::*;
use crate::test_driver::{launch as launching, TestResult};
use contract_syntax::{Span, Step, TapForm, TestDecl};
use exact_session_host::Host;
use std::collections::BTreeMap;

enum Action<'a> {
    Open(&'a str),
    Input(Record, String),
    Text(&'a str, &'a str),
    Tree(&'a str, bool),
    Screenshot(&'a str, [u32; 4], &'a str, Option<u8>),
}

pub trait Browser: Host {
    /// The storage key of a persisted state, whether it belongs to the window, and its text.
    fn stored(&self, name: &str, value: &str) -> Result<(String, bool, String), Problem>;
    fn configure(&mut self, launch: &Value) -> Result<(), Unset>;
}

/// Why a case has no page. `setting` is the `Step::kind` of the launch line that the browser refused.
pub struct Unset {
    pub setting: Option<String>,
    pub why: String,
}
impl From<String> for Unset {
    fn from(why: String) -> Self {
        Self { setting: None, why }
    }
}

pub type Publish<'a> = dyn Fn(&Path, &Path) -> Result<Box<dyn Browser>, String> + 'a;

#[derive(Default)]
struct Row {
    inputs: Vec<String>,
    result: TestResult,
}

type Error = (Span, String);

fn preflight<'a>(source: &str, test: &'a TestDecl) -> Result<Vec<(Span, Action<'a>)>, Error> {
    let setup = |why| (test.span, why);
    if !test.hosts.is_empty() && !test.hosts.iter().any(|h| h == "web") {
        return Err(setup(format!(
            "requires a host from {}",
            test.hosts.join(", ")
        )));
    }
    let (launch, _) = Step::split_launch(&test.steps);
    let mut steps = vec![(test.span, Action::Open("/"))];
    for (index, step) in test.steps.iter().enumerate() {
        let action = match step {
            Step::At { location, span } => {
                steps[0] = (*span, Action::Open(location));
                continue;
            }
            Step::Size { .. }
            | Step::BeforeData { .. }
            | Step::Epoch { .. }
            | Step::TimeZone { .. }
            | Step::Locale { .. }
            | Step::Stored { .. } => continue,
            Step::Prefer { name, .. }
                if index < launch.len()
                    && matches!(
                        name.as_str(),
                        "prefers-color-scheme" | "prefers-reduced-motion"
                    ) =>
            {
                continue
            }
            Step::Tap {
                target,
                form: TapForm::Press,
                modifiers,
                ..
            } if modifiers.is_empty() => {
                Action::Input(Record::Press(target.clone()), format!("press {target}"))
            }
            Step::Type {
                target,
                text,
                append: false,
                ..
            } => {
                let edit = Record::Type {
                    test_id: target.clone(),
                    text: text.clone(),
                };
                // The browser may have selected a secure field.
                Action::Input(edit, format!("type {target}"))
            }
            Step::Back { .. } => Action::Input(Record::Back, "back".into()),
            Step::Key {
                target,
                key,
                phase: None,
                duration: None,
                ..
            } if key == "Enter" => {
                Action::Input(Record::Enter(target.clone()), format!("enter {target}"))
            }
            Step::ExpectText { target, value, .. } => Action::Text(target, value),
            Step::ExpectTree {
                target, present, ..
            } => Action::Tree(target, *present),
            Step::ScreenshotRegion {
                target,
                rect,
                name,
                within,
                ..
            } => Action::Screenshot(target, *rect, name, *within),
            _ => {
                let span = step.span();
                if let Some(why) = step.host_refusal("web") {
                    return Err((span, why));
                }
                let line = source
                    .lines()
                    .nth(span.line as usize - 1)
                    .unwrap_or(step.kind());
                let mut why = format!("web tests do not support `{}`", line.trim());
                if matches!(
                    step,
                    Step::DeferSend { .. }
                        | Step::ReleaseSend { .. }
                        | Step::DeferFetch { .. }
                        | Step::ReleaseFetch { .. }
                        | Step::Emit { .. }
                        | Step::ReleaseEmit { .. }
                ) {
                    why.push_str(". Run this case with `exact test` without a host.");
                }
                return Err((span, why));
            }
        };
        steps.push((step.span(), action));
    }
    Ok(steps)
}

fn settings(browser: &dyn Browser, launch: &[Step]) -> Result<Value, (Span, Problem)> {
    let mut config = json!({});
    let mut media = Vec::new();
    let mut stored = Vec::new();
    let failed = |(span, why)| (span, Problem::Failed(why));
    if let Some((time, zone)) = launching::time(launch).map_err(failed)? {
        config["epoch"] = json!(time.epoch_at_zero);
        config["zone"] = json!(zone);
    }
    if let Some(locale) = launching::locale(launch).map_err(failed)? {
        config["locale"] = json!(locale);
    }
    for step in launch {
        match step {
            Step::Size { width, height, .. } => {
                config["size"] = json!({"width":width,"height":height})
            }
            Step::BeforeData { .. } => config["hold"] = json!(true),
            Step::Prefer { name, value, span } => {
                if !matches!(
                    (name.as_str(), value.as_str()),
                    ("prefers-color-scheme", "dark" | "light")
                        | ("prefers-reduced-motion", "reduce" | "no-preference")
                ) {
                    return Err((
                        *span,
                        Problem::Failed(format!(
                            "unsupported test preference `prefer {name} {value}`"
                        )),
                    ));
                }
                media.push(json!({"name":name,"value":value}));
            }
            Step::Stored { name, value, span } => {
                let item = browser.stored(name, value).map_err(|why| (*span, why))?;
                stored.push(item);
            }
            _ => {}
        }
    }
    config["stored"] = json!(stored);
    config["media"] = json!(media);
    Ok(config)
}

pub(super) fn run(
    publish: &Publish,
    app: &Path,
    source: &str,
    tests: &[TestDecl],
) -> impl Iterator<Item = (TestResult, Vec<String>)> {
    let mut rows: Vec<_> = tests.iter().map(|_| Row::default()).collect();
    let mut published = None;
    let mut last = 0;
    for (index, (test, row)) in tests.iter().zip(&mut rows).enumerate() {
        let result = &mut row.result;
        let steps = match preflight(source, test) {
            Ok(steps) => steps,
            Err(error) => {
                result.unknown = Some(error);
                continue;
            }
        };
        let session = published.get_or_insert_with(|| {
            let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
            let component = dir.path().join("component");
            let root = if app.is_file() {
                standalone(app, source, &component)?;
                &component
            } else {
                app
            };
            let browser = publish(root, &dir.path().join("web"))?;
            Ok::<_, String>((browser, dir))
        });
        let (browser, _) = match session {
            Ok(session) => session,
            Err(why) => {
                result.unknown = Some((test.span, format!("Browser launch: {why}")));
                continue;
            }
        };
        let (launch, _) = Step::split_launch(&test.steps);
        let config = match settings(&**browser, launch) {
            Ok(settings) => settings,
            Err((span, problem)) => {
                problem.record(span, result);
                continue;
            }
        };
        last = index;
        if let Err(Unset { setting, why }) = browser.configure(&config) {
            let line = launch
                .iter()
                .find(|step| setting.as_deref() == Some(step.kind()));
            let span = line.map_or(test.span, Step::span);
            result.unknown = Some((span, format!("Browser setup: {why}")));
            continue;
        }
        let mut screenshots = BTreeMap::new();
        let mut journal = crate::hosts::journal::TestJournal::new(&config);
        for (span, step) in steps {
            match step.execute(
                &mut **browser,
                &mut journal,
                &mut row.inputs,
                &mut screenshots,
            ) {
                Ok(()) => {}
                Err(problem) => {
                    problem.record(span, result);
                    break;
                }
            }
        }
        if result.unknown.is_none() {
            result.checkpoint = Some(journal.checkpoint());
        }
    }
    if let Some(Ok((mut browser, dir))) = published {
        let mut errors = Vec::new();
        match browser.send(Record::Close).result {
            Ok(Hosted::Closed) => {}
            Err(e) => errors.push(format!("Browser cleanup: {}", e.message)),
            _ => errors.push("Missing browser close receipt".into()),
        }
        drop(browser);
        if let Err(e) = dir.close() {
            errors.push(format!("Remove test directory: {e}"));
        }
        if !errors.is_empty() {
            let i = last;
            let result = &mut rows[i].result;
            let (_, why) = result.unknown.get_or_insert((tests[i].span, String::new()));
            if !why.is_empty() {
                why.push_str(". ");
            }
            why.push_str(&errors.join(". "));
            if result.failures.is_empty() {
                result.checkpoint = None;
            }
        }
    }
    rows.into_iter().map(|r| (r.result, r.inputs))
}

pub enum Problem {
    Failed(String),
    /// The browser cannot answer, so the case is `unknown`.
    Incomplete(String),
}

impl Problem {
    fn record(self, span: Span, result: &mut TestResult) {
        match self {
            Self::Failed(why) => result.failures.push((span, format!("{span}: {why}"))),
            Self::Incomplete(why) => result.unknown = Some((span, why)),
        }
    }
}

impl<'a> Action<'a> {
    fn execute(
        self,
        browser: &mut dyn Browser,
        journal: &mut crate::hosts::journal::TestJournal,
        inputs: &mut Vec<String>,
        screenshots: &mut BTreeMap<&'a str, Vec<u8>>,
    ) -> Result<(), Problem> {
        use Problem::{Failed, Incomplete};
        let mut send = |record, stage: &str| {
            let unavailable = |why: String| Incomplete(format!("Browser {stage}: {why}"));
            let answer = journal.send(browser, record);
            let result = answer.result.map_err(|e| {
                if e.id == ids::SESSION_NO_TARGET.name || e.id == ids::SESSION_REFUSED.name {
                    Failed(e.message)
                } else {
                    unavailable(e.message)
                }
            })?;
            if answer.at.applied != answer.at.presented {
                return Err(unavailable("the current revision was not presented".into()));
            }
            Ok(result)
        };
        match self {
            Self::Open(url) => match send(Record::Open(url.into()), "open")? {
                Hosted::Opened(Ok(actual)) if same_location(url, &actual) => {
                    inputs.push(format!("open {url}"))
                }
                Hosted::Opened(Err(e)) => {
                    return Err(Failed(format!("open {url}: {}. {}", e.detail, e.fix)))
                }
                _ => return Err(Incomplete(format!("the browser did not open {url}"))),
            },
            Self::Input(record, name) => match send(record, &name)? {
                Hosted::Input {
                    verdict: Verdict::Accepted,
                    through: Through::Platform,
                } => inputs.push(name),
                Hosted::Input {
                    through: Through::Engine(why),
                    ..
                } => return Err(Failed(format!("{name}: {why}"))),
                Hosted::Input { .. } => {
                    return Err(Failed(format!("the browser did not accept {name}")))
                }
                _ => return Err(Incomplete(format!("missing browser receipt for {name}"))),
            },
            Self::Tree(id, expected) => {
                let Hosted::Has(present) = send(Record::Has(id.into()), "expect tree")? else {
                    return Err(Incomplete(format!(
                        "could not find {id:?} in the browser tree"
                    )));
                };
                if present != expected {
                    let state = if present { "still mounted" } else { "missing" };
                    return Err(Failed(format!("{id:?} is {state}")));
                }
            }
            Self::Screenshot(id, rect, name, within) => {
                let capture = Record::Screenshot {
                    test_id: id.into(),
                    rect,
                };
                let Hosted::Screenshot(png) = send(capture, "screenshot")? else {
                    return Err(Incomplete(format!("no screenshot for {id:?}")));
                };
                let [_, _, width, height] = rect;
                let pixels = rgba(&png, width, height)
                    .map_err(|why| Incomplete(format!("screenshot {id:?}: {why}")))?;
                if let Some(tolerance) = within {
                    let saved = screenshots
                        .get(name)
                        .ok_or_else(|| Incomplete(format!("no screenshot named {name:?}")))?;
                    if let Some(byte) = saved
                        .iter()
                        .zip(pixels)
                        .position(|(a, b)| a.abs_diff(b) > tolerance)
                    {
                        let pixel = byte / 4;
                        let (x, y) = (pixel % width as usize, pixel / width as usize);
                        return Err(Failed(format!(
                            "screenshot {id:?} differs from {name:?} at crop pixel ({x}, {y}) by more than {tolerance}"
                        )));
                    }
                } else {
                    screenshots.insert(name, pixels);
                }
            }
            Self::Text(id, expected) => {
                let Hosted::Texts(parts) = send(Record::Texts(id.into()), "expect text")? else {
                    return Err(Incomplete(format!("could not read text for {id:?}")));
                };
                let actual = parts.concat();
                if actual != expected {
                    return Err(Failed(format!(
                        "expected text {id:?} to be {expected:?}, got {actual:?}"
                    )));
                }
            }
        }
        Ok(())
    }
}

fn rgba(encoded: &str, width: u32, height: u32) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let mut decoder = png::Decoder::new(std::io::Cursor::new(STANDARD.decode(encoded)?));
    decoder.set_transformations(png::Transformations::ALPHA);
    let mut reader = decoder.read_info()?;
    if reader.info().size() != (width, height)
        || reader.output_color_type() != (png::ColorType::Rgba, png::BitDepth::Eight)
    {
        return Err(format!("expected a {width} by {height} color crop").into());
    }
    let mut pixels = vec![0; reader.output_buffer_size().ok_or("oversized crop")?];
    reader.next_frame(&mut pixels)?;
    reader.finish()?;
    Ok(pixels)
}

fn same_location(requested: &str, actual: &str) -> bool {
    fn key(url: &str) -> Option<(std::borrow::Cow<'_, str>, &str)> {
        let (path, suffix) = url.split_at(url.find(['?', '#']).unwrap_or(url.len()));
        Some((exact_location::url::web_path_key(path, false)?, suffix))
    }
    requested == actual || key(requested).is_some_and(|k| Some(k) == key(actual))
}

// A development publication reads app.contract. Keep the selected component
// first and resolve its relative imports from the original directory.
fn standalone(entry: &Path, source: &str, dir: &Path) -> Result<(), String> {
    use contract_syntax::{Lexer, TokenKind};
    use std::fs;
    let io = |e: std::io::Error| e.to_string();
    let parent = entry.parent().unwrap().canonicalize().map_err(io)?;
    let root = parent
        .ancestors()
        .find(|p| p.join("app.contract").is_file())
        .unwrap_or(&parent);
    let mut text = source.to_owned();
    if root != parent {
        let tokens = Lexer::tokenize(source, 1).map_err(|e| e.message)?;
        for pair in tokens.windows(2).rev() {
            let (TokenKind::Ident(word), TokenKind::Str(path)) = (&pair[0].kind, &pair[1].kind)
            else {
                continue;
            };
            if word != "from"
                || !path.ends_with(".contract")
                || !(path.starts_with("./") || path.starts_with("../"))
            {
                continue;
            }
            let resolved = parent.join(path).canonicalize().map_err(io)?;
            let local = resolved
                .strip_prefix(root)
                .map_err(|_| format!("{path} leaves the app directory"))?;
            let (start, end) = contract::edits::span_byte_range(source, pair[1].span).unwrap();
            text.replace_range(
                start..end,
                &json!(format!("./{}", local.display())).to_string(),
            );
        }
    }
    let overlay = [(root.join("app.contract"), text)];
    let files = crate::authored::Sources::read_contracts(root, &overlay, |e| e.to_string())?;
    for (_, path, text) in files.contracts() {
        if let Ok(relative) = path.strip_prefix(root) {
            let to = dir.join(relative);
            fs::create_dir_all(to.parent().unwrap()).map_err(io)?;
            fs::write(to, text.ok_or("expected UTF-8 Contract source")?).map_err(io)?;
        }
    }
    fs::write(
        dir.join("app.json"),
        r#"{"name":"Test","app":{"id":"test.component","name":"Test"}}"#,
    )
    .map_err(io)
}
