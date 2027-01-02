//! The installed process provider with test pipes for blocking work and stream delivery.
#![cfg(any(target_os = "linux", target_os = "macos", windows))]
use implementation::Provider;
#[cfg(unix)]
use std::{
    collections::VecDeque, fs, os::unix::fs::PermissionsExt, process::Command, thread,
    time::Instant,
};
use std::{
    env,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::Duration,
};

#[path = "../src/local/install/process/command.rs"]
mod implementation;
/// The number of a line, its output and its text.
type Text = (f64, String, String);

/// What the module sends.
#[derive(Clone, Debug)]
enum Json {
    Result(api::ProcessResult),
    Done,
}

mod api {
    use super::Json;
    pub struct RunOptions {
        pub command: String,
        pub args: Vec<String>,
        pub cwd: Option<String>,
        pub env: Option<String>,
        pub timeout_ms: Option<f64>,
    }

    pub struct StartOptions {
        pub command: String,
        pub args: Vec<String>,
        pub cwd: Option<String>,
        pub env: Option<String>,
        pub timeout_ms: Option<f64>,
        pub input: Option<String>,
    }

    pub struct WriteInputOptions {
        pub command: String,
        pub input: String,
        pub text: String,
    }

    pub struct CloseInputOptions {
        pub command: String,
        pub input: String,
    }

    #[derive(Clone, Debug)]
    pub struct ProcessResult {
        pub code: f64,
        pub stdout: String,
        pub stderr: String,
        pub env: String,
    }

    pub struct ProcessLine {
        pub number: f64,
        pub stream: String,
        pub text: String,
    }

    impl From<ProcessResult> for Json {
        fn from(result: ProcessResult) -> Self {
            Json::Result(result)
        }
    }

    impl From<bool> for Json {
        fn from(_: bool) -> Self {
            Json::Done
        }
    }

    impl From<()> for Json {
        fn from(_: ()) -> Self {
            Json::Done
        }
    }
}

use api::{
    CloseInputOptions, ProcessLine, ProcessResult, RunOptions, StartOptions, WriteInputOptions,
};

const LIMIT: Duration = Duration::from_secs(30);

fn asks(command: &str, args: &[&str], env: Option<&str>) -> RunOptions {
    RunOptions {
        command: command.into(),
        args: args.iter().map(|arg| arg.to_string()).collect(),
        #[cfg(unix)]
        cwd: Some("/tmp".into()),
        #[cfg(windows)]
        cwd: Some(env::temp_dir().to_string_lossy().into_owned()),
        timeout_ms: None,
        env: env.map(str::to_owned),
    }
}

/// One call, as a host makes it. Its answer can come after the function has returned.
struct Call {
    cancelled: Arc<AtomicBool>,
    answer: mpsc::Receiver<Result<Json, String>>,
    deferred: bool,
}

impl Call {
    fn new<T: Into<Json> + 'static>(
        ask: Result<Box<dyn FnOnce(&dyn Fn() -> bool) -> Result<T, String> + Send>, String>,
    ) -> Self {
        let (reply, answer) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let deferred = ask.is_ok();
        match ask {
            Ok(run) => {
                let stop = cancelled.clone();
                std::thread::spawn(move || {
                    let _ = reply.send(run(&|| stop.load(Ordering::Acquire)).map(Into::into));
                });
            }
            Err(error) => reply.send(Err(error)).unwrap(),
        }
        Self {
            cancelled,
            answer,
            deferred,
        }
    }

    fn answer(self) -> Result<Json, String> {
        let answer = self.answer.recv_timeout(LIMIT).expect("an answer");
        // No other one follows it.
        assert!(self.answer.recv_timeout(LIMIT).is_err());
        answer
    }

    fn result(self) -> Result<api::ProcessResult, String> {
        self.answer().map(|answer| match answer {
            Json::Result(result) => result,
            other => panic!("{other:?}"),
        })
    }
}

fn run(provider: &mut Provider, args: RunOptions) -> Result<api::ProcessResult, String> {
    Call::new(provider.run(&|| false, args)).result()
}

fn write(provider: &mut Provider, text: &str) -> Call {
    let args = WriteInputOptions {
        command: SHELL.into(),
        input: "lines".into(),
        text: text.into(),
    };
    Call::new(provider.write_input(args))
}

fn close(provider: &mut Provider) -> Call {
    let args = CloseInputOptions {
        command: SHELL.into(),
        input: "lines".into(),
    };
    Call::new(provider.close_input(args))
}

/// Polls, because neither a process nor a file that a script writes tells this one.
#[cfg(unix)]
fn until(what: &str, mut done: impl FnMut() -> bool) {
    let end = Instant::now() + LIMIT;
    while !done() {
        assert!(Instant::now() < end, "waited too long for {what}");
        thread::sleep(Duration::from_millis(20));
    }
}

/// Whether the process runs. One that has ended and waits for its parent does not.
#[cfg(target_os = "macos")]
fn runs(id: &str) -> bool {
    let status = Command::new("/bin/ps")
        .args(["-o", "state=", "-p", id])
        .output()
        .unwrap();
    !status.stdout.is_empty() && !status.stdout.starts_with(b"Z")
}

#[cfg(target_os = "linux")]
fn runs(id: &str) -> bool {
    let row = fs::read_to_string(format!("/proc/{id}/stat")).unwrap_or_default();
    row.rsplit_once(") ")
        .is_some_and(|(_, state)| !state.starts_with('Z'))
}

/// The page's end of a stream. Its policy is that of module.contract.
type Hook = Box<dyn FnOnce() + Send>;
struct Page {
    received: Option<mpsc::Receiver<ProcessLine>>,
    hook: Arc<std::sync::Mutex<Option<Hook>>>,
}

struct EveryStream<T> {
    send: mpsc::SyncSender<T>,
    hook: Arc<std::sync::Mutex<Option<Hook>>>,
}

impl<T> EveryStream<T> {
    fn send_blocking(&self, value: T) -> Result<(), mpsc::SendError<T>> {
        self.send.send(value)
    }

    fn on_close(&self, f: impl FnOnce() + Send + 'static) {
        *self.hook.lock().unwrap() = Some(Box::new(f));
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        self.close();
    }
}

impl Page {
    #[cfg(unix)]
    fn open(provider: &mut Provider, args: RunOptions) -> Self {
        Self::start(provider, args, None).unwrap()
    }

    fn start(
        provider: &mut Provider,
        args: RunOptions,
        input: Option<&str>,
    ) -> Result<Self, String> {
        let (send, received) = mpsc::sync_channel(64);
        let hook = Arc::default();
        let sender = EveryStream {
            send,
            hook: Arc::clone(&hook),
        };
        let args = StartOptions {
            command: args.command,
            args: args.args,
            cwd: args.cwd,
            env: args.env,
            timeout_ms: args.timeout_ms,
            input: input.map(str::to_owned),
        };
        provider.start(&|| false, args, sender)?;
        Ok(Self {
            received: Some(received),
            hook,
        })
    }

    fn close(&mut self) {
        self.received.take();
        if let Some(close) = self.hook.lock().unwrap().take() {
            close();
        }
    }

    fn line(&self) -> Option<Text> {
        self.received
            .as_ref()?
            .recv()
            .ok()
            .map(|v| (v.number, v.stream, v.text))
    }

    fn next(&self) -> (String, String) {
        let (_, output, text) = self.line().expect("another line");
        (output, text)
    }

    #[cfg(unix)]
    fn rest(self) -> VecDeque<Text> {
        std::iter::from_fn(|| self.line()).collect()
    }
}

#[cfg(unix)]
const SHELL: &str = "sh";
#[cfg(windows)]
const SHELL: &str = "powershell";

#[test]
fn a_time_limit_ends_a_silent_command() {
    let mut provider = Provider::default();
    #[cfg(unix)]
    let mut args = asks(SHELL, &["-c", "sleep 60"], None);
    #[cfg(windows)]
    let mut args = asks(
        SHELL,
        &["-NoProfile", "-Command", "Start-Sleep 60"],
        Some("login"),
    );
    args.timeout_ms = Some(100.);
    assert!(run(&mut provider, args).unwrap_err().contains("Timeout"));
}

#[cfg(windows)]
#[test]
fn cancelling_a_windows_write_frees_its_turn() {
    let mut provider = Provider::default();
    let args = asks(
        SHELL,
        &[
            "-NoProfile",
            "-Command",
            "Write-Output $PID; Start-Sleep 60",
        ],
        Some("login"),
    );
    let mut page = Page::start(&mut provider, args, Some("lines")).unwrap();
    let id = page.next().1.parse::<u32>().unwrap();
    let call = write(&mut provider, &"x".repeat(MUCH));
    assert!(call.deferred);
    call.cancelled.store(true, Ordering::Release);
    assert!(call.answer().unwrap_err().contains("cancelled"));
    close(&mut provider).answer().unwrap();
    page.close();
    assert_stopped(&mut provider, id);
}

#[cfg(windows)]
fn assert_stopped(provider: &mut Provider, id: u32) {
    let check = format!("$p = Get-Process -Id {id} -ErrorAction SilentlyContinue; if ($p -and !$p.WaitForExit(10000)) {{ exit 1 }}; exit 0");
    let args = asks(SHELL, &["-NoProfile", "-Command", &check], Some("login"));
    assert_eq!(run(provider, args).unwrap().code, 0.);
}

#[cfg(windows)]
#[test]
fn windows_runs_without_a_console_and_closes_the_tree() {
    let mut provider = Provider::default();
    let shell = |script: &str| asks(SHELL, &["-NoProfile", "-Command", script], Some("login"));
    let result = run(
        &mut provider,
        shell("[Console]::Error.Write('err'); Write-Output $pwd.Path; exit 7"),
    )
    .unwrap();
    assert_eq!(result.code, 7.);
    assert_eq!(result.stderr, "err");
    assert_eq!(Path::new(result.stdout.trim()), env::temp_dir());
    assert_eq!(result.env, "login");
    let args = shell(
        r#"
Add-Type -Name Native -Namespace Test -MemberDefinition '[DllImport("kernel32.dll")] public static extern IntPtr GetConsoleWindow();'
[Test.Native]::GetConsoleWindow().ToInt64()
[Console]::ReadLine()
$p = Start-Process powershell -ArgumentList '-NoProfile -Command Start-Sleep 60' -NoNewWindow -PassThru
$p.Id
[Console]::In.ReadToEnd() | Out-Null
"#,
    );
    let page = Page::start(&mut provider, args, Some("lines")).unwrap();
    assert_eq!(page.next().1, "0");
    write(&mut provider, "hello\n").answer().unwrap();
    assert_eq!(page.next().1, "hello");
    let id = page.next().1.parse::<u32>().unwrap();
    close(&mut provider).answer().unwrap();
    assert_eq!(page.next(), ("exit".into(), "0".into()));
    assert_stopped(&mut provider, id);
}

#[cfg(unix)]
#[test]
fn a_command_answers_with_its_outputs_and_code_and_no_shell_reads_its_arguments() {
    let mut provider = Provider::default();
    let script = "echo \"$1\"; pwd; echo wrong >&2; exit 3";
    let args = asks("sh", &["-c", script, "sh", "$HOME; exit 9"], None);
    let answer = run(&mut provider, args).unwrap();
    let cwd = fs::canonicalize("/tmp").unwrap();
    assert_eq!(answer.stdout, format!("$HOME; exit 9\n{}\n", cwd.display()));
    assert_eq!((answer.code, answer.stderr.as_str()), (3., "wrong\n"));

    let answer = run(&mut provider, asks("/usr/bin/env", &[], None)).unwrap();
    assert_eq!((answer.code, answer.env.as_str()), (0., "minimal"));
    let kept = [
        "HOME=",
        "USER=",
        "LANG=",
        "TMPDIR=",
        "PATH=/usr/local/sbin:",
    ];
    for row in answer.stdout.lines() {
        assert!(kept.iter().any(|name| row.starts_with(name)), "{row}");
    }
    let killed = run(&mut provider, asks("sh", &["-c", "kill -9 $$"], None));
    assert_eq!(killed.unwrap().code, 137.);

    // A program that it leaves behind holds its output open.
    let left = run(
        &mut provider,
        asks("sh", &["-c", "sleep 60 & echo $!"], None),
    );
    let left = left.unwrap().stdout;
    assert!(runs(left.trim()));
    Command::new("kill").arg(left.trim()).status().unwrap();

    let most = ["-c", "1048576", "/dev/zero"];
    let answer = run(&mut provider, asks("head", &most, None)).unwrap();
    assert_eq!(answer.stdout.len(), 1 << 20);
    let more = ["-c", "1048577", "/dev/zero"];
    let refusal = run(&mut provider, asks("head", &more, None)).unwrap_err();
    assert!(refusal.starts_with("TooLarge"), "{refusal}");
    for (name, reason) in [
        ("no-such-tool", "was not found"),
        ("bin/sh", "a name or an absolute path"),
        ("echo one", "was not found"),
    ] {
        let refusal = run(&mut provider, asks(name, &[], None)).unwrap_err();
        assert!(refusal.contains(reason), "{refusal}");
    }
}

#[cfg(unix)]
#[test]
fn a_line_arrives_while_the_command_goes_on_and_the_code_comes_last() {
    let dir = tempfile::tempdir().unwrap();
    let go = dir.path().join("go");
    let script = "echo one; echo; echo; i=0; until [ -e \"$1\" ]; do i=$((i+1)); [ $i -lt 400 ] || exit 9; sleep 0.05; done; echo two >&2; printf three; exit 4";
    let args = asks("sh", &["-c", script, "sh", go.to_str().unwrap()], None);
    let page = Page::open(&mut Provider::default(), args);
    assert_eq!(page.next(), ("stdout".into(), "one".into()));
    fs::write(go, "").unwrap();
    let mut rest = Vec::from(page.rest());
    // Both outputs can be ready at once.
    rest[2..4].sort_by(|a, b| a.1.cmp(&b.1));
    let rest: Vec<_> = rest.iter().map(|(_, o, text)| (&**o, &**text)).collect();
    assert_eq!(
        rest,
        [
            ("stdout", ""),
            ("stdout", ""),
            ("stderr", "two"),
            ("stdout", "three"),
            ("exit", "4"),
        ]
    );
}

#[cfg(unix)]
#[test]
fn a_slow_command_lets_the_next_call_run() {
    let dir = tempfile::tempdir().unwrap();
    let go = dir.path().join("go");
    let script = "i=0; until [ -e \"$1\" ]; do i=$((i+1)); [ $i -lt 400 ] || exit 9; sleep 0.05; done; echo out; echo err >&2; exit 3";
    let args = asks("sh", &["-c", script, "sh", go.to_str().unwrap()], None);
    let mut provider = Provider::default();
    let slow = Call::new(provider.run(&|| false, args));
    let quick = run(&mut provider, asks("echo", &["quick"], None)).unwrap();
    assert_eq!(quick.stdout, "quick\n");
    assert!(slow.answer.try_recv().is_err());
    fs::write(go, "").unwrap();
    let slow = slow.result().unwrap();
    let said = (slow.code, &*slow.stdout, &*slow.stderr);
    assert_eq!(said, (3., "out\n", "err\n"));
}

#[cfg(unix)]
#[test]
fn a_command_reads_what_the_page_writes_until_the_page_ends_it() {
    let script = "echo ready; while read -r line; do echo \"got $line\"; done; echo over; exit 5";
    let script = asks("sh", &["-c", script], None);
    let mut provider = Provider::default();
    let refusal = write(&mut provider, "early\n").answer().unwrap_err();
    assert!(refusal.contains("has no input \"lines\""), "{refusal}");
    let page = Page::start(&mut provider, script, Some("lines")).unwrap();
    let said = |text: &str| assert_eq!(page.next(), ("stdout".into(), text.into()));
    said("ready");
    for (text, reply) in [("one\n", "got one"), ("two\n", "got two")] {
        write(&mut provider, text).answer().unwrap();
        said(reply);
    }
    // The name belongs to this command, which still runs.
    let second = Page::start(&mut provider, asks("cat", &[], None), Some("lines"));
    assert!(second.err().unwrap().contains("another command"));
    let args = WriteInputOptions {
        command: "cat".into(),
        input: "lines".into(),
        text: "three\n".into(),
    };
    let other = Call::new(provider.write_input(args));
    assert!(other.answer().unwrap_err().contains("`cat` has no input"));

    close(&mut provider).answer().unwrap();
    said("over");
    assert_eq!(page.next(), ("exit".into(), "5".into()));
    for late in [write(&mut provider, "late\n"), close(&mut provider)] {
        assert!(late.answer().unwrap_err().contains("has ended"));
    }
    // Without a name, a command has an empty input.
    let empty = Page::open(&mut provider, asks("cat", &[], None));
    assert_eq!(empty.next(), ("exit".into(), "0".into()));
}

#[cfg(unix)]
#[test]
fn a_command_that_closes_its_input_refuses_further_calls_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let go = dir.path().join("go");
    let script = "until [ -e \"$1\" ]; do sleep 0.05; done; exec 0<&-; exec sleep 60";
    let args = asks("sh", &["-c", script, "sh", go.to_str().unwrap()], None);
    let mut provider = Provider::default();
    let mut page = Page::start(&mut provider, args, Some("lines")).unwrap();
    let blocked = write(&mut provider, &"a".repeat(MUCH));
    let waiting = [write(&mut provider, "one"), close(&mut provider)];
    assert!(waiting.iter().all(|call| call.answer.try_recv().is_err()));
    fs::write(go, "").unwrap();
    let first = blocked.answer().unwrap_err();
    // Without the end that the blocked write found, this close would succeed.
    for call in waiting {
        assert_eq!(call.answer().unwrap_err(), first);
    }
    let next = write(&mut provider, "two");
    let end = close(&mut provider);
    page.close();
    assert!(first.contains("has ended"));
    for call in [next, end] {
        assert!(!call.deferred);
        assert_eq!(call.answer().unwrap_err(), first);
    }
}

/// More than a pipe holds.
const MUCH: usize = 1 << 20;

#[cfg(unix)]
#[test]
fn writes_keep_their_order_when_the_command_reads_slowly() {
    let dir = tempfile::tempdir().unwrap();
    let go = dir.path().join("go");
    let script = "until [ -e \"$1\" ]; do sleep 0.05; done; tr -d a";
    let args = asks("sh", &["-c", script, "sh", go.to_str().unwrap()], None);
    let mut provider = Provider::default();
    let page = Page::start(&mut provider, args, Some("lines")).unwrap();
    let mut calls = vec![write(&mut provider, &"a".repeat(MUCH))];
    calls.extend((0..20).map(|n| write(&mut provider, &format!("{n}\n"))));
    calls.push(close(&mut provider));
    assert!(calls.iter().all(|call| call.answer.try_recv().is_err()));
    fs::write(go, "").unwrap();
    for call in calls {
        call.answer().unwrap();
    }
    let lines: Vec<_> = page.rest().into_iter().map(|line| line.2).collect();
    let mut expected: Vec<_> = (0..20).map(|n| n.to_string()).collect();
    expected.push("0".into());
    assert_eq!(lines, expected);
}

#[cfg(unix)]
#[test]
fn a_blocked_write_ends_with_its_call_or_its_command() {
    // The command reads nothing.
    let sleeps = || asks("sh", &["-c", "echo $$; exec sleep 600"], None);
    let mut provider = Provider::default();
    let mut page = Page::start(&mut provider, sleeps(), Some("lines")).unwrap();
    let id = page.next().1;
    let much = "a".repeat(MUCH);
    let blocked = write(&mut provider, &much);
    let next = write(&mut provider, &much);
    // The rest of the module goes on.
    let quick = run(&mut provider, asks("echo", &["quick"], None)).unwrap();
    assert_eq!(quick.code, 0.);
    let fast = Page::start(&mut provider, asks("cat", &[], None), Some("fast")).unwrap();
    let write = WriteInputOptions {
        command: "cat".into(),
        input: "fast".into(),
        text: "hello\n".into(),
    };
    Call::new(provider.write_input(write)).answer().unwrap();
    let close = CloseInputOptions {
        command: "cat".into(),
        input: "fast".into(),
    };
    Call::new(provider.close_input(close)).answer().unwrap();
    assert_eq!(fast.next(), ("stdout".into(), "hello".into()));
    assert_eq!(fast.next(), ("exit".into(), "0".into()));
    assert!(blocked.answer.try_recv().is_err());
    blocked.cancelled.store(true, Ordering::Release);
    assert!(blocked.answer().unwrap_err().contains("cancelled"));
    assert!(runs(&id) && next.answer.try_recv().is_err());

    page.close();
    // The next command takes the name at once. Several tries show a name that is free too late.
    for _ in 0..30 {
        let mut page = Page::start(&mut provider, sleeps(), Some("lines")).unwrap();
        page.close();
    }
    assert!(next.answer().unwrap_err().contains("has ended"));
    until("the end of the first", || !runs(&id));
}

#[cfg(unix)]
#[test]
fn a_long_line_comes_in_parts_that_keep_their_characters() {
    let script =
        "printf a; i=0; while [ $i -lt 40000 ]; do printf 'éé'; i=$((i+1)); done; echo; echo end";
    let page = Page::open(&mut Provider::default(), asks("sh", &["-c", script], None));
    let lines = page.rest();
    let long: String = lines.iter().rev().skip(2).rev().map(|l| &*l.2).collect();
    assert_eq!(long, format!("a{}", "é".repeat(80_000)));
    assert_eq!(lines.len(), 5);
    assert_eq!(lines[3].2, "end");
}

#[cfg(unix)]
#[test]
fn a_line_of_the_greatest_length_is_one_line() {
    let script = "line() { head -c $1 /dev/zero | tr '\\0' a; }; line 65536; echo; line 65536; printf '\\r\\n'; line 65537; echo; echo; printf end";
    let page = Page::open(&mut Provider::default(), asks("sh", &["-c", script], None));
    let lengths: Vec<_> = page.rest().iter().map(|line| line.2.len()).collect();
    assert_eq!(lengths, [65_536, 65_536, 65_536, 1, 0, 3, 1]);
}

#[cfg(target_os = "linux")]
unsafe extern "C" {
    fn signal(number: i32, handler: extern "C" fn(i32)) -> usize;
    fn siginterrupt(number: i32, flag: i32) -> i32;
    fn tgkill(process: i32, thread: i32, number: i32) -> i32;
}

#[cfg(target_os = "linux")]
#[test]
fn a_signal_to_the_app_does_not_end_the_reading() {
    use std::sync::atomic::AtomicUsize;
    const SIGNALLED: &str = "EXACT_PROCESS_SIGNALLED";
    if env::var_os(SIGNALLED).is_none() {
        let mut test = Command::new(env::current_exe().unwrap());
        test.args(["--exact", "a_signal_to_the_app_does_not_end_the_reading"]);
        let ran = test.env(SIGNALLED, "").output().unwrap();
        return assert!(ran.status.success(), "{ran:?}");
    }
    static HANDLED: AtomicUsize = AtomicUsize::new(0);
    extern "C" fn count(_: i32) {
        HANDLED.fetch_add(1, Ordering::SeqCst);
    }
    const SIGUSR1: i32 = 10;
    // SAFETY: the handler changes an atomic alone. The second call makes system calls end early.
    unsafe {
        signal(SIGUSR1, count);
        assert_eq!(siginterrupt(SIGUSR1, 1), 0);
    }
    let dir = tempfile::tempdir().unwrap();
    let go = dir.path().join("go");
    let script = "echo one; until [ -e \"$1\" ]; do sleep 0.05; done; echo two; exit 3";
    let args = ["-c", script, "sh", go.to_str().unwrap()];
    let page = Page::open(&mut Provider::default(), asks("sh", &args, None));
    assert_eq!(page.next().1, "one");

    let me = fs::read_link("/proc/thread-self").unwrap();
    let me = me.file_name().unwrap().to_str().unwrap();
    let mut others: Vec<String> = fs::read_dir("/proc/self/task")
        .unwrap()
        .map(|task| task.unwrap().file_name().into_string().unwrap())
        .collect();
    others.retain(|id| id != me);
    let sleeps = |id: &String| {
        let row = fs::read_to_string(format!("/proc/self/task/{id}/stat"));
        row.map_or(true, |row| {
            row.rsplit_once(") ").unwrap().1.starts_with('S')
        })
    };
    until("each thread to wait", || others.iter().all(sleeps));
    for id in &others {
        let process = std::process::id() as i32;
        // SAFETY: the call takes numbers alone.
        assert_eq!(unsafe { tgkill(process, id.parse().unwrap(), SIGUSR1) }, 0);
    }
    until("each handler", || {
        HANDLED.load(Ordering::SeqCst) == others.len()
    });
    // By then, a reader that took the signal for the end of the command has stopped.
    until("each thread to wait again or end", || {
        others.iter().all(sleeps)
    });
    fs::write(go, "").unwrap();
    let rest = page.rest();
    let rest: Vec<_> = rest.iter().map(|(_, o, text)| (&**o, &**text)).collect();
    assert_eq!(rest, [("stdout", "two"), ("exit", "3")]);
}

#[cfg(unix)]
#[test]
fn a_closed_stream_and_a_cancelled_call_end_the_command_and_what_it_started() {
    // The second script ignores the request to end.
    for ignores in ["", "trap '' TERM;"] {
        let script = format!("{ignores} sleep 600 & echo $!; echo $$; wait; sleep 600");
        let mut provider = Provider::default();
        let mut page = Page::open(&mut provider, asks("sh", &["-c", &script], None));
        let ids = [page.next().1, page.next().1];
        assert!(ids.iter().all(|id| runs(id)));
        page.close();
        until("the end of both", || !ids.iter().any(|id| runs(id)));
    }

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("ids");
    let script = "sleep 600 & echo $! $$ > \"$1.new\"; mv \"$1.new\" \"$1\"; wait";
    let args = asks("sh", &["-c", script, "sh", file.to_str().unwrap()], None);
    let call = Call::new(Provider::default().run(&|| false, args));
    until("the command", || file.exists());
    let ids = fs::read_to_string(&file).unwrap();
    assert!(ids.split_whitespace().all(runs));
    call.cancelled.store(true, Ordering::Release);
    assert!(call.result().unwrap_err().contains("cancelled"));
    until("the end of both", || !ids.split_whitespace().any(runs));
}

/// Names the file where a second process of this test says what it started.
#[cfg(unix)]
const STARTED: &str = "EXACT_PROCESS_STARTED";

#[cfg(unix)]
#[test]
fn the_commands_of_an_app_that_was_killed_end_too() {
    if let Some(file) = env::var_os(STARTED) {
        let mut provider = Provider::default();
        let script = "sleep 600 & echo $! $$; wait";
        let page = Page::open(&mut provider, asks("sh", &["-c", script], None));
        fs::write(file, page.next().1).unwrap();
        std::process::abort();
    }
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("ids");
    let mut app = Command::new(env::current_exe().unwrap());
    app.args(["--exact", "the_commands_of_an_app_that_was_killed_end_too"]);
    assert!(!app.env(STARTED, &file).output().unwrap().status.success());
    let ids = fs::read_to_string(file).unwrap();
    assert_eq!(ids.split_whitespace().count(), 2);
    until("the end of both", || !ids.split_whitespace().any(runs));
}

#[cfg(unix)]
#[test]
fn a_command_waits_when_the_page_does_not_take_its_lines() {
    const TOTAL: usize = 100;
    let dir = tempfile::tempdir().unwrap();
    let written = dir.path().join("written");
    // Each round writes a megabyte in lines of 1000 bytes.
    let script = "line=$(printf '%0999d' 0); i=0; while [ $i -lt $2 ]; do i=$((i+1)); yes $line | head -n 1000; echo $i > \"$1\"; done";
    let count = TOTAL.to_string();
    let args = ["-c", script, "sh", written.to_str().unwrap(), &count];
    let page = Page::open(&mut Provider::default(), asks("sh", &args, None));
    let mut taken = 0;
    while let Some((_, output, text)) = page.line() {
        if output == "exit" {
            assert_eq!(text, "0");
            break;
        }
        taken += text.len() + 1;
        if taken % 100_000 == 0 {
            let written = fs::read_to_string(&written).unwrap_or_default();
            let written = written.trim().parse().unwrap_or(0) * 1_000_000;
            assert!(written <= taken + 1_000_000, "{written} of {taken}");
        }
    }
    assert_eq!(taken, TOTAL * 1_000_000);
}

#[cfg(unix)]
fn shell(dir: &Path, name: &str, script: &str) -> std::path::PathBuf {
    let path = dir.join(name);
    fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// Only this test reads or changes `SHELL`.
#[cfg(unix)]
#[test]
fn the_login_shell_gives_its_environment_once_or_the_minimal_one_stands_in() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let tools = root.join("tools");
    fs::create_dir(&tools).unwrap();
    shell(&tools, "my-tool", "echo \"$GREETING\"");
    let setup = format!(
        "echo asked >> {root}/asked; echo 'Welcome! A=B'; echo noise >&2\nexport PATH={root}/tools:$PATH GREETING='two\nlines'\n[ \"$1 $2 $3\" = '-l -i -c' ] || exit 1\neval \"$4\"; echo Bye",
        root = root.display()
    );
    let chatty = shell(root, "chatty", &setup);
    env::set_var("SHELL", chatty);
    let mut provider = Provider::default();
    for _ in 0..2 {
        let answer = run(&mut provider, asks("my-tool", &[], Some("login"))).unwrap();
        assert_eq!((&*answer.stdout, &*answer.env), ("two\nlines\n", "login"));
    }
    let answer = run(&mut provider, asks("env", &[], Some("login"))).unwrap();
    assert!(!answer.stdout.contains("Welcome"), "{}", answer.stdout);
    assert_eq!(fs::read_to_string(root.join("asked")).unwrap(), "asked\n");
    let refusal = run(&mut provider, asks("my-tool", &[], None)).unwrap_err();
    assert!(refusal.contains("was not found"), "{refusal}");
    let refusal = run(&mut provider, asks("sh", &[], Some("host"))).unwrap_err();
    assert!(refusal.contains("\"minimal\" or \"login\""), "{refusal}");

    let slow = if cfg!(target_os = "macos") {
        "exec sleep 60"
    } else {
        "echo Welcome"
    };
    env::set_var("SHELL", shell(root, "useless", slow));
    let began = Instant::now();
    let mut provider = Provider::default();
    let page = Page::open(&mut provider, asks("echo", &["on"], Some("login")));
    let lines = page.rest();
    let lines: Vec<_> = lines.iter().map(|(n, o, t)| (*n, &**o, &**t)).collect();
    let expected = [
        (1., "env", "minimal"),
        (2., "stdout", "on"),
        (3., "exit", "0"),
    ];
    assert_eq!(lines, expected);
    if cfg!(target_os = "macos") {
        assert!((Duration::from_secs(5)..LIMIT).contains(&began.elapsed()));
    }
}

#[cfg(unix)]
#[test]
fn a_full_stream_does_not_prevent_a_timeout() {
    let mut args = asks("sh", &["-c", "echo $$; exec yes"], None);
    args.timeout_ms = Some(1000.);
    let page = Page::open(&mut Provider::default(), args);
    let pid = page.next().1;
    until("the timeout while delivery waits", || !runs(&pid));
    assert_eq!(page.rest().back().unwrap().1, "timeout");
}

const PROCESS_PROGRAMS: &[&str] = &[
    SHELL,
    "echo",
    "cat",
    "head",
    "env",
    "/usr/bin/env",
    "my-tool",
    "no-such-tool",
    "bin/sh",
    "echo one",
];

#[test]
fn a_computed_program_must_match_a_grant_before_any_operation() {
    let mut provider = Provider::default();
    let denied = if cfg!(windows) {
        "powershell.exe"
    } else {
        "/bin/echo"
    };
    let args = || asks(denied, &["hello"], None);
    let input = || "fast".to_string();
    let write = WriteInputOptions {
        command: denied.into(),
        input: input(),
        text: "hello".into(),
    };
    let close = CloseInputOptions {
        command: denied.into(),
        input: input(),
    };
    for error in [
        provider.run(&|| false, args()).err(),
        Page::start(&mut provider, args(), Some("fast")).err(),
        provider.write_input(write).err(),
        provider.close_input(close).err(),
    ] {
        assert!(error.is_some_and(|s| s.contains("process.run")));
    }
}
