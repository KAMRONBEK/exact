//! The commands of an action to an `iframe`.
use super::{editor_node, Host};
use crate::{Calls, Http};
use exact_core_engine::CoreEngine;
use exact_plan::EventKind;
use exact_scene::Target;

/// What an action asks of an `iframe`.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// Give its document a text.
    Post(String),
    /// Load it again. `whole` leaves out what the browser has kept.
    Reload { whole: bool },
    /// Go to this address.
    Navigate(String),
    /// Go so many pages forward in its history, or back.
    Traverse(i32),
    /// Stop the page that is on its way.
    Stop,
    /// Go to an address that no web page has.
    Refused,
    /// Take the step that waits under this number, or leave it.
    Answer(u64, bool),
}

/// What a page of the web did, for the action of the `event`.
#[derive(Clone, Debug, PartialEq)]
pub struct Told {
    pub event: EventKind,
    pub url: String,
    pub title: String,
    pub back: bool,
    pub forward: bool,
    pub loading: bool,
    /// The link that the person follows. Another type of step has its name on a line before the
    /// address, as in `form\n`.
    pub destination: String,
    /// The name of the error, and what a person can read of it.
    pub error: &'static str,
    pub message: String,
}

/// A private address for each web view. The browser refuses the step, but still tells
/// the host whether the person asked for it. A link to another address stays a link.
#[derive(Clone, Copy)]
pub struct Forms(u64);

impl Forms {
    pub fn new() -> Self {
        use std::hash::{BuildHasher, RandomState};
        Self(RandomState::new().hash_one("form"))
    }

    /// Only the isolated script for this view knows which steps report forms.
    pub fn sent(self, address: &str) -> Option<String> {
        let (tag, action) = address
            .strip_prefix("https://form.invalid/")?
            .split_once('#')?;
        let web = action.starts_with("https://") || action.starts_with("http://");
        (web && tag == self.0.to_string()).then(|| format!("form\n{action}"))
    }

    /// Never expose the private form address, even when a script requested the submission.
    pub fn navigation(self, address: String, pressed: bool, all: bool) -> Option<String> {
        if !(address.starts_with("https://") || address.starts_with("http://")) {
            return None;
        }
        if let Some(form) = self.sent(&address) {
            return pressed.then_some(form);
        }
        if pressed {
            return Some(address);
        }
        all.then(|| format!("automatic\n{address}"))
    }

    /// Capture before a handler can stop propagation. A cancelled submit builds no
    /// form data. Ignore FormData that a handler constructs during the submit itself.
    pub fn script(self, before: &str) -> String {
        let tag = self.0;
        format!(
            r#"(() => {{
const read = (el, name) => el && Element.prototype.getAttribute.call(el, name);
const sending = new WeakMap();
addEventListener("submit", event => {{
  if (!event.isTrusted) return;
  const form = event.target;
  sending.get(form)?.restore?.();
  const pending = {{event, button: event.submitter}};
  sending.set(form, pending);{before}
  setTimeout(() => {{
    if (sending.get(form) !== pending) return;
    sending.delete(form);
    pending.restore?.();
  }}, 0);
}}, true);
addEventListener("formdata", data => {{
  const form = data.target, pending = sending.get(form);
  if (!pending || pending.event.eventPhase || pending.event.defaultPrevented) return;
  sending.delete(form);
  pending.restore?.();
  const method = read(pending.button, "formmethod") ?? read(form, "method");
  if (method?.toLowerCase() === "dialog") return;
  const action = read(pending.button, "formaction") ?? read(form, "action");
  if (!action) return;
  let url;
  try {{ url = new URL(action, document.baseURI); }} catch {{ return; }}
  if (!/^https?:$/.test(url.protocol)) return;
  location = "https://form.invalid/{tag}#" + url.href;
  pending.hold?.();
}}, true);
}})()"#
        )
    }
}

#[test]
fn only_a_form_of_this_view_reports_its_action() {
    let forms = Forms(42);
    let to = "https://example.com/send?list=1#draft";
    let submission = format!("https://form.invalid/42#{to}");
    assert_eq!(forms.navigation(submission.clone(), false, true), None);
    assert_eq!(
        forms.navigation(submission, true, true),
        Some(format!("form\n{to}"))
    );
    assert_eq!(forms.navigation(to.into(), false, false), None);
    assert_eq!(
        forms.navigation(to.into(), false, true),
        Some(format!("automatic\n{to}"))
    );
    assert_eq!(forms.navigation(to.into(), true, true).as_deref(), Some(to));
    assert_eq!(
        forms.navigation("about:blank#end".into(), false, true),
        None
    );
    for address in [
        format!("https://form.invalid/#{to}"),
        format!("https://form.invalid/41#{to}"),
        format!("https://form.invalid/42?reply=text#{to}"),
        "https://form.invalid/42#file:///draft".into(),
    ] {
        assert_eq!(forms.sent(&address), None);
    }
}

impl Told {
    /// Whether the person pressed a link or sent a form, which lets the action do what a press can.
    pub fn pressed(&self) -> bool {
        let kind = self.destination.split_once('\n').map(|(kind, _)| kind);
        self.event == EventKind::Navigate && !matches!(kind, Some("automatic" | "redirect"))
    }

    /// Whether it takes the place of the last report, which the app has not read. A page can change
    /// its title, or start steps by itself, faster than the app follows.
    pub fn replaces(&self, last: &Self) -> bool {
        let alone = |told: &Self| told.destination.starts_with("automatic\n");
        self.event == last.event
            && (self.event == EventKind::Currententrychange || alone(self) && alone(last))
    }

    /// Give it to the action of the `iframe`, if that still shows this source. Returns whether a step
    /// that waits for the action may go on.
    pub(crate) fn report<
        const DATA: bool,
        const EDITS: bool,
        const ROUTES: bool,
        const SELECT: u32,
    >(
        &self,
        engine: &mut CoreEngine<DATA, EDITS, ROUTES, SELECT>,
        page: (u64, Target, u32, &str),
    ) -> Result<bool, String> {
        let state = [self.back, self.forward, self.loading];
        let texts = [
            &self.url,
            &self.destination,
            &self.title,
            self.error,
            &self.message,
        ];
        engine.webview_told(page, self.event, state, texts)
    }
}

impl<
        C: Calls,
        H: Http,
        const DATA: bool,
        const EDITS: bool,
        const ROUTES: bool,
        const SELECT: u32,
    > Host<C, H, DATA, EDITS, ROUTES, SELECT>
{
    /// What actions asked since the last call, in order, each with the one `iframe` that has
    /// the `id`. The others have nowhere to go.
    pub fn take_asks(&mut self) -> Vec<(u32, Ask)> {
        let asks = std::mem::take(&mut self.asks).into_iter();
        let companion = &self.companion;
        let sent = asks.filter_map(|(id, ask)| Some((editor_node(companion, &id)?, ask)));
        sent.collect()
    }
}
