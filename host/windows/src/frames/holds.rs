//! The step of a web page that waits for the action of the app (LLP 1271.009 D12).
//!
//! `NavigationStarting` comes first and says what kind of step it is. The request of the step then
//! pauses in the `Fetch` domain of the DevTools protocol, where it can wait.
//! https://chromedevtools.github.io/devtools-protocol/tot/Fetch/
use serde_json::Value;

/// Asks for the frames of the page.
pub const TREE: &str = "Page.getFrameTree";

/// What a view turns on before its first page, in this order: the DevTools method and its parameters.
/// A service worker and a preloaded page would answer a step without a request that can pause.
/// The last one answers with the frame of the page, which stays the same for the whole view. While a
/// request waits, it would have no answer.
pub const START: [(&str, &str); 5] = [
    (
        "Network.enable",
        r#"{"maxTotalBufferSize":0,"maxResourceBufferSize":0}"#,
    ),
    ("Network.setBypassServiceWorker", r#"{"bypass":true}"#),
    ("Preload.enable", "{}"),
    (
        "Fetch.enable",
        r#"{"patterns":[{"resourceType":"Document","requestStage":"Request"}]}"#,
    ),
    (TREE, "{}"),
];

/// A request that waits in the browser: the page's own, or that of a frame in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Paused {
    pub request: String,
    frame: String,
}

impl Paused {
    /// Read the parameters of `Fetch.requestPaused`.
    pub fn read(json: &str) -> Option<Self> {
        let event: Value = serde_json::from_str(json).ok()?;
        let text = |name: &str| event[name].as_str().map(str::to_owned);
        Some(Self {
            request: text("requestId")?,
            frame: text("frameId")?,
        })
    }

    pub fn goes(request: &str) -> (&'static str, String) {
        let request = serde_json::json!({ "requestId": request });
        ("Fetch.continueRequest", request.to_string())
    }

    /// The browser then stays on the page that is there.
    pub fn stops(request: &str) -> (&'static str, String) {
        let request = serde_json::json!({ "requestId": request, "errorReason": "Aborted" });
        ("Fetch.failRequest", request.to_string())
    }
}

/// A step that the app decides about.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub kind: &'static str,
    pub to: String,
    /// The number of its navigation.
    pub navigation: u64,
}

/// A step that waits for the action, under its number.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    pub number: u64,
    pub step: Step,
    /// The browser still holds its request. Without one, the step was refused as it came.
    pub request: Option<String>,
}

/// What to do with a request that has paused.
#[derive(Clone, Debug, PartialEq)]
pub enum Turn {
    Goes,
    Stops,
    /// The app decides about this step.
    Asks(Step),
    /// The app has been asked already.
    Waits,
}

/// The steps of one web view. A page takes one at a time.
#[derive(Default)]
pub struct Holds {
    /// The frame of the page itself.
    page: String,
    /// The step that has started, if its request has not paused yet. It has none inside if the app
    /// needs no answer.
    next: Option<Option<Step>>,
    /// The last step may go on.
    goes: bool,
    held: Option<Held>,
    /// The page there can have loaded other pages ahead, which open without a request.
    preloads: bool,
    numbers: u64,
}

impl Holds {
    /// Learn the frame of the page from the answer to [`TREE`]. Whether it is there.
    pub fn knows(&mut self, tree: &str) -> bool {
        let tree: Value = serde_json::from_str(tree).unwrap_or_default();
        let page = tree["frameTree"]["frame"]["id"].as_str();
        self.page = page.unwrap_or_default().into();
        page.is_some()
    }

    /// Another page is there.
    pub fn arrives(&mut self) {
        self.preloads = false;
    }

    /// The page has rules for what the browser loads ahead.
    pub fn preloads(&mut self) {
        self.preloads = true;
    }

    /// A step starts, or none that the app decides about. Whether its request will pause: a page
    /// loaded ahead takes the place of a GET alone. A step that waits comes to nothing.
    pub fn starts(&mut self, step: Option<Step>, posts: bool) -> bool {
        self.held = None;
        let pauses = step.is_none() || posts || !self.preloads;
        self.next = pauses.then_some(step);
        self.goes = false;
        pauses
    }

    /// The page goes to a place in it, which takes no request, or loads again at one. A step that
    /// has started before it can still go on, and the app decides about that.
    pub fn starts_here(&mut self) {
        if self.held.is_none() {
            self.next.get_or_insert(None);
        }
    }

    /// A request has paused. That of a frame goes on, and so does one of the page if the app needs no
    /// answer. The page can start another step before the request of the last one pauses, and the
    /// browser then gives up the first request. So the last request belongs to the last step.
    pub fn paused(&mut self, paused: &Paused) -> Turn {
        if paused.frame != self.page {
            return Turn::Goes;
        }
        match self.next.take() {
            Some(Some(step)) => return Turn::Asks(step),
            Some(None) => self.goes = true,
            None => (),
        }
        if self.goes {
            return Turn::Goes;
        }
        let held = self.held.as_mut().and_then(|held| held.request.as_mut());
        held.map_or(Turn::Stops, |request| {
            request.clone_from(&paused.request);
            Turn::Waits
        })
    }

    /// Let a step wait, and give its number.
    pub fn hold(&mut self, step: Step, request: Option<String>) -> u64 {
        self.numbers += 1;
        self.held = Some(Held {
            number: self.numbers,
            step,
            request,
        });
        self.numbers
    }

    /// The step that this answer is for, if it still waits.
    pub fn answered(&mut self, number: u64, goes: bool) -> Option<Held> {
        let held = self.held.take_if(|held| held.number == number)?;
        self.goes = goes && held.request.is_some();
        Some(held)
    }

    /// The step that waits comes to nothing. Its request, if the browser has it.
    pub fn drops(&mut self) -> Option<String> {
        self.next.take_if(|next| next.is_some());
        self.held.take()?.request
    }
}
