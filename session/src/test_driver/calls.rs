//! The questions a hostless test asks its session, and the window sizes it sets.
use super::{settle, Answer, Client, Op, Step, TestOrientation};
use exact_engine_api::{Answered, Question, Verdict, Viewport, DEFAULT_VIEWPORT};

pub(super) fn call(client: &Client, op: Op) -> Result<Answer, String> {
    client.call(op).map_err(|refusal| refusal.message)
}

pub(super) fn read_text(client: &Client, node: u32, target: &str) -> Result<String, String> {
    match call(client, Op::Sync(Question::Text { node }))? {
        Answer::Answered(Answered::Texts(parts)) => Ok(parts.concat()),
        _ => Err(format!("could not read text for {target:?}")),
    }
}

pub(super) fn find(client: &Client, target: &str) -> Result<Option<u32>, String> {
    let question = Question::Find {
        test_id: target.into(),
    };
    match call(client, Op::Sync(question))? {
        Answer::Answered(Answered::Node(node)) => Ok(node),
        _ => Err(format!("could not read the test witness {target:?}")),
    }
}

/// The control a press names by its accessible name, where no node has that test ID: the
/// one pressable control so named. With several, the press would have to choose among them.
pub(super) fn named(client: &Client, target: &str) -> Result<u32, String> {
    let Answer::Named(read) = call(client, Op::Named(target.into()))? else {
        return Err(format!("could not read the controls named {target:?}"));
    };
    match read?.as_slice() {
        [] => Err(format!("the Contract test found no control {target:?}")),
        [node] => Ok(*node),
        several => Err(format!(
            "the Contract test found {} controls named {target:?}; give the one to press a testId",
            several.len()
        )),
    }
}

pub(super) fn open(client: &Client, location: &str, before_data: bool) -> Result<(), String> {
    match call(client, Op::Open(location.into()))? {
        Answer::Opened(Ok(_)) if before_data => Ok(()),
        Answer::Opened(Ok(_)) => settle(client),
        Answer::Opened(Err(why)) => Err(format!(
            "the Contract test could not open {location}: {}",
            why.refusal().detail
        )),
        _ => Err(format!("the Contract test could not open {location}")),
    }
}

pub(super) fn size(width: f64, height: f64) -> Viewport {
    Viewport {
        width: width as f32,
        height: height as f32,
        ..DEFAULT_VIEWPORT
    }
}

pub(super) fn insets(value: &str) -> Result<[f32; 4], String> {
    distances(
        value,
        "prefer safe-area needs four finite nonnegative insets in top, right, bottom, left order",
    )
}

#[derive(Default, Clone, Copy)]
pub(super) struct Fold {
    pub(super) active: bool,
    pub(super) hinge: Option<[f32; 2]>,
    pub(super) orientation: TestOrientation,
}

pub(super) fn hinge(value: &str) -> Result<[f32; 2], String> {
    distances(value, "prefer hinge needs a nonnegative start and gap")
}

fn distances<const N: usize>(value: &str, why: &str) -> Result<[f32; N], String> {
    let mut parts = value.split_whitespace();
    let mut edges = [0.; N];
    for edge in &mut edges {
        *edge = parts
            .next()
            .and_then(|n| n.parse::<f32>().ok())
            .filter(|n| n.is_finite() && *n >= 0.)
            .ok_or(why)?;
    }
    if parts.next().is_some() {
        return Err(why.into());
    }
    Ok(edges)
}

pub(super) fn resize(
    client: &Client,
    viewport: Viewport,
    edges: Option<[f32; 4]>,
    fold: Fold,
) -> Result<(), String> {
    if fold.active
        && fold.hinge.is_some_and(|[start, gap]| {
            start <= 0. || start + gap >= viewport.width.max(viewport.height)
        })
    {
        return Err("prefer hinge must leave room for both panes".into());
    }
    match call(
        client,
        Op::TestViewport(viewport, edges, fold.active, fold.hinge, fold.orientation),
    )? {
        Answer::Verdict(Verdict::Accepted) => Ok(()),
        _ => Err(format!(
            "the session refused the {} by {} viewport",
            viewport.width, viewport.height
        )),
    }
}

pub(super) fn configure(client: &Client, step: &Step) -> Result<(), String> {
    let Step::Prefer { name, value, span } = step else {
        unreachable!()
    };
    let op = Op::TestPreference {
        name: name.clone(),
        value: value.clone(),
    };
    let line = span.line;
    match call(client, op)? {
        Answer::Verdict(Verdict::Accepted | Verdict::Idle) => Ok(()),
        Answer::Verdict(Verdict::AppRefused) => Err(format!(
            "line {line}: unsupported test preference `prefer {name} {value}`"
        )),
        other => Err(format!(
            "line {line}: `prefer {name} {value}` returned {other:?}"
        )),
    }
}
