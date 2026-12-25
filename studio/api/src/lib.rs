//! Exact Studio's board of named states, as data and operations (LLP 1172.020 E2).
//!
//! A board holds scenario descriptors: a named state's URL, the inputs replayed after it,
//! the answers its requests get, the host it runs on, and a cached preview. Declaring one
//! runs nothing. A scenario goes live when it is selected or interacted with, up to a
//! declared bound; an edit of the design lands on the live copies; every other preview made
//! at an earlier design is stale, and the scheduler refreshes it with at most a declared
//! number of refreshes running at once. A client renders [`Board`] and sends [`Op`]s; each
//! answer is one [`Said`] or one [`Refused`], by name, with its fix.
#![forbid(unsafe_code)]
pub use exact_session_host::Applied;
use serde::{Deserialize, Serialize};

/// A named state of the app on one host, without running it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scenario {
    /// Unique on a board.
    pub name: String,
    /// The host it runs on, as the session names hosts (`engine`, `web`).
    pub host: String,
    /// The URL it opens.
    pub url: String,
    /// The inputs sent after the open, in order.
    pub prefix: Vec<Input>,
    /// The answers its requests get. After the open and after each input, every outstanding
    /// request an answer names (method and URL) is answered with it, in release order, until
    /// none is; a request no answer names stays outstanding.
    pub fixture: Vec<Answer>,
    /// What its preview reads.
    pub reads: Vec<Read>,
    /// A preview made earlier, shown until a live copy or a refresh replaces it.
    pub cached: Option<Made>,
}

/// An input to a running copy, aimed by test id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Input {
    Press(String),
    Type { test_id: String, text: String },
    Back,
}

/// The answer a fixture gives every request with this method and URL.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    pub method: String,
    pub url: String,
    pub reply: Reply,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
    /// A response with this status and body.
    Response { status: u16, body: String },
    /// A request that failed before a response, as the network fails it.
    Failed(String),
}

/// One observation a preview makes of a running copy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Read {
    /// The texts under the first node with this test id.
    Texts(String),
    /// The value a style property resolves to on the first node with this test id.
    Style { test_id: String, property: String },
}

/// What a preview shows: what a host answers today. A picture joins as another [`Seen`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preview {
    pub url: String,
    pub seen: Vec<Seen>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Seen {
    Texts {
        test_id: String,
        texts: Vec<String>,
    },
    /// `#rrggbbaa` for a colour, `<n>px` for a length; none where no node has the test id.
    Style {
        test_id: String,
        property: String,
        value: Option<String>,
    },
}

/// A preview and the design revision it was made at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Made {
    pub preview: Preview,
    pub design: Revision,
}

/// A digest of the app's design and source as a host launched on them reads them, so a
/// preview cached by one board is judged by the next.
pub type Revision = String;

/// How many copies may be live, and how many refreshes may run at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bounds {
    pub live: usize,
    pub refreshes: usize,
}

impl Bounds {
    /// Four copies compare two variants on two hosts; two refreshes keep a laptop's cores
    /// for the live copies.
    pub const DECLARED: Bounds = Bounds {
        live: 4,
        refreshes: 2,
    };
}

/// The board as a client renders it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Board {
    /// The design revision the app's files stand at.
    pub design: Revision,
    pub bounds: Bounds,
    pub cards: Vec<Card>,
}

/// One scenario on the board.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    pub name: String,
    pub host: String,
    /// A copy runs, and edits land on it.
    pub live: bool,
    /// The scheduler is making its preview.
    pub refreshing: bool,
    /// None until a copy or a refresh made one, unless the descriptor carried one.
    pub preview: Option<Made>,
    /// The preview was made at the board's design revision.
    pub current: bool,
    /// Why its last refresh at this revision failed; it is not retried until the files change.
    pub refused: Option<String>,
}

/// What a client asks of a board. Each operation first re-reads the design revision from the
/// app's files, so a change saved outside the board makes previews stale.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    /// Add scenarios; launches nothing.
    Declare(Vec<Scenario>),
    /// Make a scenario live: launch its host, open its URL, replay its prefix.
    Select(String),
    /// End a live copy and release its host; its preview stays, as made.
    Deselect(String),
    /// An input to a scenario's copy, made live first if it is not.
    Input {
        scenario: String,
        input: Input,
    },
    /// A design token's new value, as `exact set-token` takes it: checked against the
    /// design, sent to every live copy, and written once they have taken it.
    Edit {
        token: String,
        value: String,
    },
    /// Take finished refreshes, start stale ones up to the bound, and wait up to `wait_ms`
    /// for one to finish.
    Tick {
        wait_ms: u64,
    },
    Read,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Said {
    /// Declare, select, deselect, input and read answer the board as it now stands.
    Board(Board),
    /// The revision the edit made, and how each live copy took it.
    Edited {
        design: Revision,
        copies: Vec<(String, Applied)>,
    },
    /// Refreshes started and finished by this tick (a failed one names why on its card),
    /// and how many still run.
    Ticked {
        started: Vec<String>,
        finished: Vec<String>,
        running: usize,
    },
}

/// A refused operation changed nothing; `fix` says what to do instead.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refused {
    pub code: Code,
    pub message: String,
    pub fix: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Code {
    /// No scenario has that name.
    Unknown,
    /// A scenario of that name is already declared.
    Declared,
    /// No launcher carries the scenario's host.
    NoHost,
    /// The live bound is reached: selecting refuses rather than evicting a copy someone is
    /// comparing.
    LiveBound,
    /// The host did not launch, or refused a record of the scenario's replay.
    NotReproduced,
    /// The design refused the edit, or every live copy did.
    Edit,
}

impl Refused {
    pub fn new(code: Code, message: impl Into<String>, fix: impl Into<String>) -> Refused {
        let (message, fix) = (message.into(), fix.into());
        Refused { code, message, fix }
    }
}

/// A board, as every client drives it.
pub trait Studio {
    fn call(&mut self, op: Op) -> Result<Said, Refused>;
}
