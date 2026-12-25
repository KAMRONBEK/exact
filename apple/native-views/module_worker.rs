//! The thread that runs an app's Rust provider (LLP 1172.008.003 D3). The build compiles this
//! file into the provider's own crate, whose lock belongs to the app, so it uses only `std`.
use std::{
    collections::BTreeMap,
    ffi::c_void,
    fmt::Write,
    iter::Peekable,
    panic::{catch_unwind, AssertUnwindSafe},
    path::{Path, PathBuf},
    str::Chars,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{channel, Receiver, Sender},
        Arc, Mutex, MutexGuard, PoisonError,
    },
    thread,
};

pub struct Context {
    data_dir: Arc<Path>,
    cancelled: Arc<AtomicBool>,
}

impl Context {
    /// The package owns this directory. Merely resolving the path creates no files.
    pub fn data_dir(&self) -> Result<&Path, String> {
        Ok(&self.data_dir)
    }

    pub fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    List(Vec<Json>),
    Object(Fields),
}

pub type Fields = BTreeMap<String, Json>;

/// The generated adapter converts fields to the provider's own argument type.
pub trait Service: Send {
    fn invoke(
        &mut self,
        context: &Context,
        operation: &str,
        fields: &Fields,
    ) -> Result<Json, String>;
}

impl Json {
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Json::Bool(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Json::Number(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::String(value) => Some(value),
            _ => None,
        }
    }

    /// Nothing when a number is infinite or NaN, which JSON cannot carry.
    fn write(&self, out: &mut String) -> Option<()> {
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
            Json::Number(value) => {
                value.is_finite().then_some(())?;
                let _ = write!(out, "{value}");
            }
            Json::String(value) => quote(value, out),
            Json::List(items) => {
                out.push('[');
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    item.write(out)?;
                }
                out.push(']');
            }
            Json::Object(fields) => {
                out.push('{');
                for (index, (name, value)) in fields.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    quote(name, out);
                    out.push(':');
                    value.write(out)?;
                }
                out.push('}');
            }
        }
        Some(())
    }
}

fn quote(text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            '\0'..='\x1f' => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            _ => out.push(c),
        }
    }
    out.push('"');
}

impl From<()> for Json {
    fn from((): ()) -> Self {
        Json::Null
    }
}

impl From<bool> for Json {
    fn from(value: bool) -> Self {
        Json::Bool(value)
    }
}

impl From<f64> for Json {
    fn from(value: f64) -> Self {
        Json::Number(value)
    }
}

impl From<String> for Json {
    fn from(value: String) -> Self {
        Json::String(value)
    }
}

impl<T: Into<Json>> From<Option<T>> for Json {
    fn from(value: Option<T>) -> Self {
        value.map_or(Json::Null, Into::into)
    }
}

impl<T: Into<Json>> From<Vec<T>> for Json {
    fn from(items: Vec<T>) -> Self {
        Json::List(items.into_iter().map(Into::into).collect())
    }
}

/// Reads the record of scalars that the session sends with a call.
struct Reader<'a>(Peekable<Chars<'a>>);

impl Reader<'_> {
    fn fields(text: &str) -> Option<Fields> {
        let mut reader = Reader(text.chars().peekable());
        let mut fields = Fields::new();
        reader.expect('{')?;
        if reader.token()? != '}' {
            loop {
                reader.expect('"')?;
                let name = reader.string()?;
                reader.expect(':')?;
                let value = reader.scalar()?;
                fields.insert(name, value);
                match reader.token()? {
                    ',' => reader.0.next(),
                    _ => break,
                };
            }
        }
        reader.expect('}')?;
        reader.token().is_none().then_some(fields)
    }

    /// The next character that is not a space, still unread.
    fn token(&mut self) -> Option<char> {
        while self.0.next_if(|c| c.is_ascii_whitespace()).is_some() {}
        self.0.peek().copied()
    }

    fn expect(&mut self, wanted: char) -> Option<()> {
        self.token();
        (self.0.next()? == wanted).then_some(())
    }

    fn scalar(&mut self) -> Option<Json> {
        if self.token()? == '"' {
            self.0.next();
            return self.string().map(Json::String);
        }
        let mut word = String::new();
        while let Some(c) = self
            .0
            .next_if(|c| !matches!(c, ',' | '}') && !c.is_whitespace())
        {
            word.push(c);
        }
        match word.as_str() {
            "null" => Some(Json::Null),
            "true" => Some(Json::Bool(true)),
            "false" => Some(Json::Bool(false)),
            _ => word.parse().ok().map(Json::Number),
        }
    }

    /// The rest of a string whose first quote was read.
    fn string(&mut self) -> Option<String> {
        let mut out = String::new();
        loop {
            match self.0.next()? {
                '"' => return Some(out),
                '\\' => out.push(match self.0.next()? {
                    'b' => '\x08',
                    'f' => '\x0c',
                    'n' => '\n',
                    'r' => '\r',
                    't' => '\t',
                    'u' => self.code_point()?,
                    c => c,
                }),
                c => out.push(c),
            }
        }
    }

    /// A character outside the first plane arrives as two units.
    fn code_point(&mut self) -> Option<char> {
        let high = self.unit()?;
        if !(0xd800..0xdc00).contains(&high) {
            return char::from_u32(high);
        }
        if (self.0.next()?, self.0.next()?) != ('\\', 'u') {
            return None;
        }
        let low = self.unit()?;
        if !(0xdc00..0xe000).contains(&low) {
            return None;
        }
        char::from_u32(0x10000 + ((high - 0xd800) << 10) + (low - 0xdc00))
    }

    fn unit(&mut self) -> Option<u32> {
        (0..4).try_fold(0, |unit, _| Some(unit << 4 | self.0.next()?.to_digit(16)?))
    }
}

/// The call that runs and those that wait for it.
const CAPACITY: usize = 32;

pub const ANSWERED: u32 = 0;
pub const REFUSED: u32 = 1;
pub const BUSY: u32 = 2;

pub type Answer = unsafe extern "C" fn(*mut c_void, u32, *const u8, usize);

/// Swift's end of one call. It gets one answer, even when the call never runs.
pub struct Reply {
    owner: *mut c_void,
    answer: Option<Answer>,
}

// SAFETY: Swift passes an owned object and a function that any thread may call.
unsafe impl Send for Reply {}

impl Reply {
    /// # Safety
    /// `answer` must accept `owner` once, on any thread.
    pub unsafe fn new(owner: *mut c_void, answer: Answer) -> Self {
        Self {
            owner,
            answer: Some(answer),
        }
    }

    fn send(&mut self, status: u32, text: &str) {
        if let Some(answer) = self.answer.take() {
            // SAFETY: `new` promised both, and `take` makes this the only call.
            unsafe { answer(self.owner, status, text.as_ptr(), text.len()) }
        }
    }
}

impl Drop for Reply {
    fn drop(&mut self) {
        self.send(REFUSED, "provider retired");
    }
}

struct Job {
    ticket: u64,
    context: Context,
    operation: String,
    fields: String,
    reply: Reply,
}

/// The calls that have no answer yet, by ticket.
type Calls = Mutex<BTreeMap<u64, Arc<AtomicBool>>>;

fn lock(calls: &Calls) -> MutexGuard<'_, BTreeMap<u64, Arc<AtomicBool>>> {
    calls.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One session's provider, on a thread of its own. When this is dropped, the thread finishes the
/// calls that it has, drops the provider and ends.
pub struct Worker {
    jobs: Sender<Job>,
    data_dir: Arc<Path>,
    calls: Arc<Calls>,
}

impl Worker {
    /// Start the thread. The first call makes the provider itself.
    pub fn open<P: Service + Default>(data_dir: PathBuf) -> Self {
        let (jobs, queue) = channel();
        let calls = Arc::<Calls>::default();
        let answered = calls.clone();
        // Without a thread the queue has no reader, which refuses each call.
        let _ = thread::Builder::new()
            .name("module".into())
            .spawn(move || run::<P>(queue, &answered));
        Self {
            jobs,
            data_dir: data_dir.into(),
            calls,
        }
    }

    /// Run one operation after those before it. `ticket` names the call to `cancel`.
    pub fn call(&self, ticket: u64, operation: String, fields: String, mut reply: Reply) {
        let cancelled = Arc::new(AtomicBool::new(false));
        let mut calls = lock(&self.calls);
        // Answer without the lock, because the answer runs Swift.
        if calls.len() == CAPACITY {
            drop(calls);
            return reply.send(BUSY, "provider busy");
        }
        let sent = self.jobs.send(Job {
            ticket,
            context: Context {
                data_dir: self.data_dir.clone(),
                cancelled: cancelled.clone(),
            },
            operation,
            fields,
            reply,
        });
        if sent.is_ok() {
            calls.insert(ticket, cancelled);
        }
        drop(calls);
        drop(sent);
    }

    /// Tell a running call to stop, and refuse one that waits when its turn comes.
    pub fn cancel(&self, ticket: u64) {
        if let Some(cancelled) = lock(&self.calls).get(&ticket) {
            cancelled.store(true, Ordering::Release);
        }
    }
}

fn run<P: Service + Default>(queue: Receiver<Job>, calls: &Calls) {
    let mut provider = None;
    let mut retired = false;
    for mut job in queue {
        let result: Result<String, String> = if retired || job.context.cancelled() {
            Err("provider retired".into())
        } else {
            catch_unwind(AssertUnwindSafe(|| {
                let fields = Reader::fields(&job.fields).ok_or("invalid module arguments")?;
                let result = provider.get_or_insert_with(P::default).invoke(
                    &job.context,
                    &job.operation,
                    &fields,
                )?;
                let mut text = String::new();
                result
                    .write(&mut text)
                    .ok_or("invalid number in the result")?;
                Ok(text)
            }))
            .unwrap_or_else(|_| {
                retired = true;
                Err("provider panicked".into())
            })
        };
        lock(calls).remove(&job.ticket);
        match result {
            Ok(text) => job.reply.send(ANSWERED, &text),
            Err(reason) => job.reply.send(REFUSED, &reason),
        }
    }
}
