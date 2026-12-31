//! The fixtures `frame`, `talk`, `pages`, `browse`, `decide`, `wait`, `mail` and `chapter` in the packaged program, with the WebView2
//! of this computer. Its pages ask nothing of the network but of this test.
use super::*;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        atomic::{AtomicU32, Ordering},
        Arc, Mutex,
    },
};
use windows::{
    Wdk::System::Threading::*,
    Win32::{Foundation::UNICODE_STRING, System::Diagnostics::ToolHelp::*},
};
use windows_core::Owned;

/// WebView2 asks for nothing of its own either, as far as it can be told to.
const QUIET: (&str, &str) = (
    "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
    "--disable-background-networking --disable-component-update",
);

/// The program of every process of WebView2.
const BROWSER: &str = "msedgewebview2.exe";

/// The number of each process, that of its parent, and the name of its program.
unsafe fn processes() -> Result<Vec<(u32, u32, String)>> {
    let list = Owned::new(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?);
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut all = Vec::new();
    let mut more = Process32FirstW(*list, &mut entry);
    while more.is_ok() {
        let name = String::from_utf16_lossy(&entry.szExeFile);
        let name = name.split('\0').next().unwrap_or_default().to_owned();
        all.push((entry.th32ProcessID, entry.th32ParentProcessID, name));
        more = Process32NextW(*list, &mut entry);
    }
    Ok(all)
}

/// Every process of WebView2 that `parent` started, and those that they started, by number.
unsafe fn started_by(parent: u32) -> Result<Vec<(u32, Owned<HANDLE>)>> {
    let mut all = processes()?;
    // An older program can name a parent that ended, whose number Windows gave to one of these.
    all.retain(|(.., name)| name.eq_ignore_ascii_case(BROWSER));
    let mut found = vec![parent];
    let mut at = 0;
    while let Some(&parent) = found.get(at) {
        // Windows gives the number of a process that ended to another one.
        for &(id, ..) in all.iter().filter(|(_, p, _)| *p == parent) {
            if !found.contains(&id) {
                found.push(id);
            }
        }
        at += 1;
    }
    let open = |&id: &u32| {
        let process = OpenProcess(PROCESS_SYNCHRONIZE, false, id).ok()?;
        Some((id, Owned::new(process)))
    };
    Ok(found[1..].iter().filter_map(open).collect())
}

/// Close the window, and expect that the web views end with it.
unsafe fn close(window: Window) -> Result<()> {
    let mut process = 0;
    GetWindowThreadProcessId(window.hwnd, Some(&mut process));
    let children = started_by(process)?;
    assert!(
        !children.is_empty(),
        "WebView2 runs in processes of its own"
    );
    window.close()?;
    for (id, child) in &children {
        let ended = WaitForSingleObject(**child, ENDS);
        assert_eq!(ended, WAIT_OBJECT_0, "process {id} of WebView2 stayed");
    }
    Ok(())
}

/// Every name in reading order, as a screen reader walks to it. A window that UI Automation finds
/// in two places gives a tree without an end.
unsafe fn read(window: &Window) -> Result<Vec<String>> {
    let walker = window.client.ControlViewWalker()?;
    let mut names = Vec::new();
    let mut next = Vec::from_iter(walker.GetFirstChildElement(&window.root));
    while let Some(element) = next.pop() {
        names.push(element.CurrentName()?.to_string());
        assert!(names.len() < 200, "the tree does not end: {names:?}");
        next.extend(walker.GetNextSiblingElement(&element));
        next.extend(walker.GetFirstChildElement(&element));
    }
    Ok(names)
}

fn frame(check: unsafe fn(&HSTRING, &Path) -> Result<()>) -> Result<()> {
    packaged("frame", check)
}

fn packaged(name: &str, check: unsafe fn(&HSTRING, &Path) -> Result<()>) -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let root = root.join(name);
    let source = std::fs::read_to_string(root.join("app.contract")).unwrap();
    let program = env!("CARGO_BIN_EXE_exact-windows-web");
    installed_from(&root, program, &source, Default::default(), check)
}

#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_a_document_is_read_in_its_place_and_ends_with_the_window() -> Result<()> {
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        let window = Window::open_with(desktop, program, Some(&[QUIET]))?;
        window.shows("Terms are ready");
        window.shows("Notes 1");
        // A document has its texts once a client has asked for them, also when it is scrolled away.
        window.shows("Terms of use");
        window.shows("First note");
        let names = read(&window)?;
        let texts = ["Before", "Terms of use", "After", "First note", "Notes 1"];
        let read = names.iter().filter(|name| texts.contains(&name.as_str()));
        assert_eq!(read.collect::<Vec<_>>(), texts, "{names:?}");
        let [before, words, after] =
            ["Before", "Terms of use", "After"].map(|name| area(&window, name));
        let frame = area(&window, "Terms");
        assert!(before.bottom <= frame.top && frame.bottom <= after.top);
        assert!(frame.left <= words.left && words.right <= frame.right);
        assert!(frame.top <= words.top && words.bottom <= frame.bottom);
        // A picture of 30 units, two paragraphs of 79 and the margins, inside the border.
        let scale = GetDpiForWindow(window.hwnd) as f32 / 96.;
        let height = (frame.bottom - frame.top) as f32 / scale;
        assert!((height - 206.).abs() <= 2., "{height}");
        // Two windows of one app keep the files of WebView2 in one folder.
        let other = Window::open_with(desktop, program, Some(&[QUIET]))?;
        other.shows("Terms of use");
        other.close()?;
        close(window)
    }
    frame(check)
}

#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_each_document_loads_once_and_runs_no_script() -> Result<()> {
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        let window = Window::open_with(desktop, program, Some(&[QUIET]))?;
        window.shows("First note");
        window.shows("Notes 1");
        // The link would leave the app's own document.
        let link: IUIAutomationInvokePattern = window.pattern("Outside", UIA_InvokePatternId);
        link.Invoke()?;
        window.press("Replace")?;
        window.shows("Second note");
        window.shows("Notes 2");
        assert!(window.find("First note").is_none());
        window.press("Spoil")?;
        window.shows("This document is unavailable.");
        window.shows("Terms of use");
        assert!(window.find("A script ran").is_none());
        window.shows("Notes 2");
        close(window)
    }
    frame(check)
}

#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_a_missing_runtime_is_named_in_place_of_the_document() -> Result<()> {
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        // WebView2 looks for a runtime in this folder alone.
        let empty = tempfile::tempdir().unwrap();
        let folder = empty.path().to_str().unwrap();
        let runtime = ("WEBVIEW2_BROWSER_EXECUTABLE_FOLDER", folder);
        let window = Window::open_with(desktop, program, Some(&[QUIET, runtime]))?;
        window.shows("Terms: This part needs the Microsoft Edge WebView2 Runtime. Install it from https://developer.microsoft.com/microsoft-edge/webview2, then open this app again.");
        window.shows("Notes 0");
        window.close()
    }
    frame(check)
}

/// How many messages the fixture `talk` says that it had.
unsafe fn count(window: &Window) -> Result<u32> {
    let names = window.names()?.into_iter().map(|name| name.to_string());
    let mut counts = names.filter_map(|name| name.strip_prefix("Heard ")?.parse().ok());
    Ok(counts.next().expect("the count of messages"))
}

#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_the_scripts_of_a_document_talk_with_the_app_alone() -> Result<()> {
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        let window = Window::open_with(desktop, program, Some(&[QUIET]))?;
        // Each of the two documents with scripts says a word when it opens.
        window.shows("Heard 2");
        window.press("Greet")?;
        window.shows("Heard hello");
        window.shows("Last: You said hello");
        // A minimized window goes on. A longer text and an object do not arrive.
        let size = |command: u32| {
            let command = WPARAM(command as usize);
            PostMessageW(Some(window.hwnd), WM_SYSCOMMAND, command, LPARAM(0))
        };
        size(SC_MINIMIZE)?;
        until("the window to be minimized", || {
            IsIconic(window.hwnd).as_bool().then_some(())
        });
        window.press("Measure")?;
        window.shows(&format!("Last: {}", "\u{e9}".repeat(2048)));
        window.shows("Heard 4");
        size(SC_RESTORE)?;
        // 64 of 70 in a second, and one in the next.
        window.press("Hurry")?;
        window.shows("Last: rested");
        window.shows("Heard 69");
        window.press("Leave")?;
        window.shows("Last: stayed: connect-src false 0");
        // The posts wait for the document that the same action opens.
        window.press("Replace")?;
        window.shows("Last: Second heard two");
        window.shows("Heard 72");
        window.press("End")?;
        window.shows("Ended 1");
        // The document goes on posting. Neither side hears the other again.
        let heard = count(&window)?;
        window.press("Greet")?;
        window.press("Replace")?;
        window.shows(&format!("Heard {}", heard + 2));
        window.shows("Last: Second heard two");
        assert_eq!(count(&window)?, heard + 2);
        window.shows("Ended 1");
        // A source that cannot show ends the last document. The next one starts as before.
        window.press("Spoil")?;
        window.shows("This document is unavailable.");
        window.press("Replace")?;
        window.shows(&format!("Heard {}", heard + 4));
        window.shows("Ended 1");
        close(window)
    }
    packaged("talk", check)
}

/// How often the browser asked for the second page, and the pages that never came: how many the
/// browser waited for, and how many it gave up.
#[derive(Default)]
struct Served {
    visits: AtomicU32,
    held: AtomicU32,
    dropped: AtomicU32,
    /// What the forms have posted, each with its path.
    posts: Mutex<Vec<String>>,
}

const PAGE_ONE: &str = r#"<p>Page one<p id="ran"></p><a href="/two">Two</a> <a href="/gone">Gone</a>
<a href="nosuch:page">Elsewhere</a> <button onclick="turn()">Turn</button><script>
  ran.textContent = "A script ran";
  const turn = () => { history.pushState(null, "", "?turned"); document.title = "Turned"; };
</script>"#;

const WAYS: &str = r#"<p>Ways</p><a href="/two">Two</a> <a href="/two?window" target="_blank">Window</a>
<button onclick="setTimeout(() => location = '/two?script', 6000)">Script</button>
<form action="/two?form" method="post"><button>Send</button></form><a href="/two?allow">Allow</a>"#;

/// The frame posts to the address of a form of the page. The last link is loaded ahead.
const FORMS: &str = r#"<p>Forms</p><form action="/two?send" method="post"><button name="reply" value="yes &amp; no">Send</button></form>
<form action="/on" method="post"><button name="reply" value="on">Pass</button></form>
<button onclick="inner.submit()">Inside</button>
<form id="inner" action="/two?send" method="post" target="inside"><input type="hidden" name="reply" value="inside"></form>
<iframe name="inside" src="/one" width="60" height="30"></iframe>
<a href="/two?refuse">Refuse</a> <a href="/two?ahead">Ahead</a>
<button onclick="const rules = document.createElement('script'); rules.type = 'speculationrules';
rules.textContent = JSON.stringify({ prefetch: [{ urls: ['/two?ahead'], eagerness: 'immediate' }] });
document.head.append(rules)">Load</button>"#;

/// Answer for `pages.test` on this computer alone, at the port that this returns.
fn serve() -> (u16, Arc<Served>) {
    let files = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pages");
    let read = |name| std::fs::read(files.join(name)).unwrap();
    let key = rustls::pki_types::PrivatePkcs8KeyDer::from(read("key.der"));
    let config = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(vec![read("cert.der").into()], key.into());
    let config = Arc::new(config.unwrap());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let served = Arc::new(Served::default());
    let counts = served.clone();
    std::thread::spawn(move || {
        // A browser can open a connection and say nothing on it.
        for stream in listener.incoming().flatten() {
            let (config, counts) = (config.clone(), counts.clone());
            std::thread::spawn(move || answer(stream, config, &counts));
        }
    });
    (port, served)
}

fn answer(
    stream: TcpStream,
    config: Arc<rustls::ServerConfig>,
    served: &Served,
) -> std::io::Result<()> {
    let session = rustls::ServerConnection::new(config).unwrap();
    let mut stream = BufReader::new(rustls::StreamOwned::new(session, stream));
    let mut asked = String::new();
    stream.read_line(&mut asked)?;
    let (mut line, mut length) = (String::from("more"), 0);
    while !line.trim().is_empty() {
        line.clear();
        stream.read_line(&mut line)?;
        let header = line.to_ascii_lowercase();
        if let Some(value) = header.strip_prefix("content-length:") {
            length = value.trim().parse().unwrap();
        }
    }
    let mut sent = vec![0; length];
    stream.read_exact(&mut sent)?;
    if asked.starts_with("POST ") {
        let path = asked.split(' ').nth(1).unwrap_or_default();
        let post = format!("{path} {}", String::from_utf8_lossy(&sent));
        served.posts.lock().unwrap().push(post);
    }
    // The first request for the late page waits as well.
    let held = served.held.load(Ordering::Relaxed);
    if asked.contains(" /slow ") || asked.contains(" /late ") && held < 3 {
        served.held.fetch_add(1, Ordering::Relaxed);
        // This ends, with an error or without, when the browser gives the page up.
        let _ = std::io::copy(&mut stream, &mut std::io::sink());
        served.dropped.fetch_add(1, Ordering::Relaxed);
        return Ok(());
    }
    // The browser asks for a password after this answer.
    let members = "401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"members\"";
    let (status, body) = match asked.split([' ', '?']).nth(1) {
        Some("/one") => ("200 OK", PAGE_ONE.to_owned()),
        Some("/two") => {
            let visit = served.visits.fetch_add(1, Ordering::Relaxed) + 1;
            (
                "200 OK",
                format!(
                    r#"<title>Second page</title><p>Page two, visit {visit}</p><a href="/one">One</a>"#
                ),
            )
        }
        // Every way that a page can leave.
        Some("/ways") => ("200 OK", WAYS.to_owned()),
        Some("/turn") => ("302 Found\r\nLocation: /two?allow", String::new()),
        Some("/forms") => ("200 OK", FORMS.to_owned()),
        // The server sends the form on with what it posts.
        Some("/on") => ("307 Temporary Redirect\r\nLocation: /two?on", String::new()),
        Some("/gone") => ("404 Not Found", "<p>Nothing here".to_owned()),
        Some("/late") => ("200 OK", "<p>Page late".to_owned()),
        _ => (members, "<p>Members only".to_owned()),
    };
    let stream = stream.get_mut();
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    stream.conn.send_close_notify();
    stream.flush()
}

/// The command line of a process, which Windows writes behind the description of it.
unsafe fn command(process: HANDLE) -> Result<String> {
    let mut room = vec![0u64; 8192];
    let (into, size) = (room.as_mut_ptr().cast(), (room.len() * 8) as u32);
    let class = ProcessCommandLineInformation;
    NtQueryInformationProcess(process, class, into, size, &mut 0).ok()?;
    let text = &*room.as_ptr().cast::<UNICODE_STRING>();
    let text = std::slice::from_raw_parts(text.Buffer.0, text.Length as usize / 2);
    Ok(String::from_utf16_lossy(text))
}

/// End the browser that the window's own program started. Windows can give the number of a
/// process to another one, so every check uses the handle that ends it.
unsafe fn end_browser(window: &Window) -> Result<()> {
    let mut parent = 0;
    GetWindowThreadProcessId(window.hwnd, Some(&mut parent));
    let mut found = processes()?;
    found.retain(|(_, of, name)| *of == parent && name.eq_ignore_ascii_case(BROWSER));
    let [(id, ..)] = found[..] else {
        panic!("not one browser: {found:?}");
    };
    let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE;
    let browser = Owned::new(OpenProcess(access, false, id)?);
    let mut basic = PROCESS_BASIC_INFORMATION::default();
    let (into, size) = ((&raw mut basic).cast(), size_of_val(&basic) as u32);
    NtQueryInformationProcess(*browser, ProcessBasicInformation, into, size, &mut 0).ok()?;
    assert_eq!(basic.InheritedFromUniqueProcessId, parent as usize);
    let (mut path, mut length) = ([0; 1024], 1024);
    let into = windows_core::PWSTR(path.as_mut_ptr());
    QueryFullProcessImageNameW(*browser, PROCESS_NAME_WIN32, into, &mut length)?;
    let path = String::from_utf16_lossy(&path[..length as usize]).to_lowercase();
    assert!(path.ends_with(&format!("\\{BROWSER}")), "{path}");
    let folder = kept(&format!("test.exact.desktop{}", std::process::id())).join("webview");
    let folder = folder.to_str().unwrap().to_lowercase();
    let command = command(*browser)?.to_lowercase();
    let (_, data) = command.split_once("--user-data-dir=").expect("a folder");
    let data = data.trim_start_matches('"');
    assert!(data.starts_with(&folder), "{data} is not in {folder}");
    TerminateProcess(*browser, 1)?;
    assert_eq!(WaitForSingleObject(*browser, ENDS), WAIT_OBJECT_0);
    Ok(())
}

/// How the browser reaches [`serve`] and nothing else.
fn mapped(port: u16) -> String {
    let rules = format!("MAP pages.test:443 127.0.0.1:{port}, MAP * ~NOTFOUND");
    format!(
        r#"{} --ignore-certificate-errors --host-resolver-rules="{rules}""#,
        QUIET.1
    )
}

unsafe fn follow(window: &Window, link: &str) -> Result<()> {
    let link: IUIAutomationInvokePattern = window.pattern(link, UIA_InvokePatternId);
    link.Invoke()
}

#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_a_web_page_loads_and_starts_again() -> Result<()> {
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        let (port, _) = serve();
        let window = Window::open_with(desktop, program, Some(&[(QUIET.0, &mapped(port))]))?;
        window.shows("Page one");
        window.shows("A script ran");
        window.shows("Loaded 1");
        window.shows("Notes 1");
        // Nobody is asked for a password.
        window.shows("Members only");
        follow(&window, "Two")?;
        window.shows("Page two, visit 1");
        window.shows("Loaded 2");
        // The app loads the page again that the person went to.
        window.press("Again")?;
        window.shows("Page two, visit 2");
        window.shows("Loaded 3");
        window.press("Fresh")?;
        window.shows("Page two, visit 3");
        window.shows("Loaded 4");

        // Each `iframe` starts again when the app reloads it or gives it another source.
        end_browser(&window)?;
        window.shows("Page: This page stopped working.");
        window.shows("Members: This page stopped working.");
        window.press("Renote")?;
        window.shows("A note");
        window.shows("Notes 2");
        window.shows("Page: This page stopped working.");
        window.press("Enter")?;
        window.shows("Members only");
        window.press("Second")?;
        window.shows("Page two, visit 4");
        window.shows("Loaded 5");
        follow(&window, "One")?;
        window.shows("Loaded 6");
        window.press("Again")?;
        window.shows("Loaded 7");
        window.shows("Page one");

        // A reload in the action that names another page does not bring back the last one.
        follow(&window, "Two")?;
        window.shows("Page two, visit 5");
        window.shows("Loaded 8");
        window.press("First")?;
        window.shows("Loaded 9");
        window.shows("Page one");
        close(window)
    }
    packaged("pages", check)
}

#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_the_app_moves_a_web_page() -> Result<()> {
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        let (port, served) = serve();
        let window = Window::open_with(desktop, program, Some(&[(QUIET.0, &mapped(port))]))?;
        window.shows("Page one");
        window.shows("Notes 1");
        // The history of another source.
        window.press("Second")?;
        window.shows("Page two, visit 1");
        window.shows("Loaded 2");
        window.press("First")?;
        window.shows("Loaded 3");
        window.shows("Page one");

        // The app moves the page. Its history starts with the source that the app has just named.
        window.press("Go")?;
        window.shows("Page two, visit 2");
        window.shows("Loaded 4");
        window.press("Back")?;
        window.shows("Loaded 5");
        window.shows("Page one");
        window.press("Back")?;
        window.press("Far back")?;
        window.press("Forward")?;
        window.shows("Page two, visit 3");
        window.shows("Loaded 6");
        follow(&window, "One")?;
        window.shows("Loaded 7");
        window.press("Far back")?;
        window.shows("Loaded 8");
        window.press("Forward")?;
        window.shows("Page two, visit 4");
        window.shows("Loaded 9");
        // The page there stays when the app stops the next one, and a place in it is no other page.
        let halt = |after: &str, times: u32| -> Result<()> {
            let reaches =
                |count: &AtomicU32| (count.load(Ordering::Relaxed) == times).then_some(());
            window.press(after)?;
            until("the server to hold a page", || reaches(&served.held));
            window.press("Halt")?;
            until("the browser to give it up", || reaches(&served.dropped));
            Ok(())
        };
        halt("Wait", 1)?;
        window.press("Place")?;
        window.press("Again")?;
        window.shows("Page two, visit 5");
        window.shows("Loaded 10");
        // The last command of an action counts.
        window.press("Leap")?;
        window.shows("Page two, visit 6");
        window.shows("Loaded 11");
        // An empty page is a page too.
        window.press("Blank")?;
        window.shows("Loaded 12");
        halt("Wait", 2)?;
        window.press("Back")?;
        window.shows("Page two, visit 7");
        window.shows("Loaded 13");
        // A new source has no history before its page comes, and `reload` loads it after a stop.
        halt("Late", 3)?;
        window.press("Back")?;
        window.press("Again")?;
        window.shows("Page late");
        window.shows("Loaded 14");
        window.press("Back")?;
        window.press("Go")?;
        window.shows("Page two, visit 8");
        window.shows("Loaded 15");
        window.press("Back")?;
        window.shows("Page late");
        window.shows("Loaded 16");
        // No page ran `load` twice, and one that failed did not run it.
        window.press("Renote")?;
        window.shows("Notes 2");
        window.shows("Loaded 16");
        window.shows("Entered 0");
        close(window)
    }
    packaged("pages", check)
}

#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_the_app_hears_what_a_web_page_does() -> Result<()> {
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        let (port, served) = serve();
        let window = Window::open_with(desktop, program, Some(&[(QUIET.0, &mapped(port))]))?;
        let at = |page: &str, title: &str, back: bool, forward: bool| {
            window.shows(&format!(
                "At https://pages.test/{page} \"{title}\" back {back} forward {forward} loading false"
            ));
        };
        // A page without a title has none, whatever the browser calls it.
        at("one", "", false, false);
        follow(&window, "Two")?;
        at("two", "Second page", true, false);
        window.shows("Link https://pages.test/two from https://pages.test/one");
        window.press("Back")?;
        at("one", "", false, true);
        // The page changes its title and its address, and stays the same page.
        window.press("Turn")?;
        at("one?turned", "Turned", true, false);
        // A link that no web page has leads nowhere and says nothing.
        follow(&window, "Elsewhere")?;
        // What the app asks for is no link.
        window.press("Refuse")?;
        window
            .shows("Problem NotSupportedError: navigate takes an http or https address, back true");
        at("one?turned", "Turned", true, false);
        window.press("Go to two")?;
        at("two", "Second page", true, false);
        window.press("Far")?;
        window.shows("Problem InvalidStateError: no history entry at 9, back true");
        window.press("Wait")?;
        until("the server to hold a page", || {
            (served.held.load(Ordering::Relaxed) == 1).then_some(())
        });
        window.press("Halt")?;
        window.shows("Problem AbortError: stopLoading, back true");
        at("two", "Second page", true, false);
        // It stops nothing now, nor after a move within the page.
        window.press("Clear")?;
        window.press("Halt")?;
        window.press("Place")?;
        at("two#place", "Second page", true, false);
        window.press("Halt")?;
        follow(&window, "One")?;
        at("one", "", true, false);
        window.shows("Link https://pages.test/one from https://pages.test/two#place");
        window.press("Back")?;
        at("two#place", "Second page", true, true);
        window.press("Back")?;
        at("two", "Second page", true, true);
        window.press("Halt")?;
        window.press("Back")?;
        at("one?turned", "", true, true);
        window.shows("Problem none");
        window.shows("2 links");
        follow(&window, "Gone")?;
        window.shows("Problem NetworkError: HTTP 404, back true");
        window.shows("3 links");
        window.press("Nowhere")?;
        window.shows("Problem NetworkError: no server has this name, back true");
        window.shows("At https://nowhere.test/ \"\" back true forward false loading false");
        // The history of the last source is gone before the app hears of the new page.
        window.press("Second")?;
        at("two", "Second page", false, false);
        window.press("Back")?;
        window.shows("Problem InvalidStateError: no history entry at -1, back false");
        let trail = window
            .names()?
            .iter()
            .map(BSTR::to_string)
            .find(|n| n.starts_with("Trail"));
        let trail = trail.unwrap();
        assert!(!trail.contains('+'), "{trail}");
        window.shows("3 links");
        end_browser(&window)?;
        window.shows("Page: This page stopped working.");
        window.shows("Problem crashed: the page's process ended, back false");
        // The app hears of the page that starts it again.
        window.press("Place")?;
        at("two#place", "Second page", false, false);
        close(window)
    }
    packaged("browse", check)
}

#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_the_app_decides_where_a_web_page_goes() -> Result<()> {
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        let (port, served) = serve();
        let window = Window::open_with(desktop, program, Some(&[(QUIET.0, &mapped(port))]))?;
        window.shows("Ways");
        window.shows("1 arrived");
        let press = |name: &str| -> Result<()> {
            let button: IUIAutomationInvokePattern = window.pattern(name, UIA_InvokePatternId);
            button.Invoke()
        };
        let asks = |count: u32, step: &str| {
            window.shows(&format!(
                "Asked {count} {step} from https://pages.test/ways"
            ));
        };
        press("Two")?;
        asks(1, "push https://pages.test/two");
        press("Window")?;
        asks(2, "push https://pages.test/two?window");
        press("Send")?;
        asks(3, "push https://pages.test/two?form");
        // By then the press before it counts no longer.
        press("Script")?;
        asks(4, "automatic https://pages.test/two?script");
        window.shows("Ways");
        window.shows("1 arrived");
        assert_eq!(served.visits.load(Ordering::Relaxed), 0);
        press("Allow")?;
        window.shows("Page two, visit 1");
        window.shows("2 arrived");
        asks(5, "push https://pages.test/two?allow");
        // What the app allowed before needs no answer.
        window.press("Return")?;
        window.shows("Ways");
        window.shows("3 arrived");
        // The app asks for a page whose server sends it on.
        window.press("Turn")?;
        asks(6, "redirect https://pages.test/two?allow");
        window.shows("Page two, visit 2");
        window.shows("4 arrived");
        close(window)
    }
    packaged("decide", check)
}

#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_a_page_goes_on_with_its_own_request_when_the_app_lets_it() -> Result<()> {
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        let (port, served) = serve();
        let window = Window::open_with(desktop, program, Some(&[(QUIET.0, &mapped(port))]))?;
        let posts = || std::mem::take(&mut *served.posts.lock().unwrap());
        let visits = || served.visits.load(Ordering::Relaxed);
        window.shows("Forms");
        window.shows("1 arrived");
        // A refusal keeps the page and sends nothing.
        window.press("Send")?;
        window.shows("Asked 1 push https://pages.test/two?send");
        follow(&window, "Refuse")?;
        window.shows("Asked 2 push https://pages.test/two?refuse");
        assert_eq!((posts().len(), visits()), (0, 0));
        // A frame of the page asks for nothing.
        window.press("Inside")?;
        window.shows("Page two, visit 1");
        assert_eq!(posts(), ["/two?send reply=inside"]);
        // The server gets the form once, with what it posts, and may send it on.
        window.press("Allow")?;
        window.shows("Allowed");
        window.press("Send")?;
        window.shows("Asked 3 push https://pages.test/two?send");
        window.shows("Page two, visit 2");
        window.shows("2 arrived");
        assert_eq!(posts(), ["/two?send reply=yes+%26+no"]);
        window.press("Start")?;
        window.shows("3 arrived");
        window.press("Pass")?;
        window.shows("Asked 5 redirect https://pages.test/two?on");
        window.shows("Page two, visit 3");
        window.shows("4 arrived");
        assert_eq!(posts(), ["/on reply=on", "/two?on reply=on"]);
        window.press("Refuse all")?;
        window.shows("Refused");
        window.press("Start")?;
        window.shows("5 arrived");
        // The browser asks for a page ahead by itself. It still opens only if the app lets it.
        window.press("Load")?;
        let start = Instant::now();
        while visits() < 4 {
            assert!(start.elapsed() < Duration::from_secs(10), "loads ahead");
            std::thread::sleep(Duration::from_millis(20));
        }
        follow(&window, "Ahead")?;
        window.shows("Asked 6 push https://pages.test/two?ahead");
        window.shows("Forms");
        window.shows("5 arrived");
        close(window)
    }
    packaged("wait", check)
}

#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_the_app_takes_the_links_of_a_document() -> Result<()> {
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        let (port, served) = serve();
        let window = Window::open_with(desktop, program, Some(&[(QUIET.0, &mapped(port))]))?;
        window.shows("Loads 1");
        follow(&window, "Same")?;
        window.shows("Link 1 push https://pages.test/two from about:blank");
        follow(&window, "Window")?;
        window.shows(
            "Link 2 push https://form.invalid/#https://pages.test/two?window from about:blank",
        );
        // A form reports its own address, or that of its button, without what it would send.
        window.press("Send")?;
        window.shows("Link 3 form https://pages.test/two?list=1 from about:blank");
        window.press("Save")?;
        window.shows("Link 4 form https://pages.test/two?second from about:blank");
        window.press("Order")?;
        window.shows("Link 5 form https://pages.test/two?order from about:blank");
        // A link that no web page has reports nothing. A place in the document is no other page.
        follow(&window, "Elsewhere")?;
        follow(&window, "Place")?;
        follow(&window, "Same")?;
        window.shows("Link 6 push https://pages.test/two from about:blank");
        window.shows("Loads 1");
        assert_eq!(served.visits.load(Ordering::Relaxed), 0);
        // The next document has no history either.
        window.press("Next")?;
        window.shows("Loads 2");
        follow(&window, "Second")?;
        window.shows("Link 7 push https://pages.test/two?second from about:blank");
        assert_eq!(served.visits.load(Ordering::Relaxed), 0);
        close(window)
    }
    packaged("mail", check)
}

#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_a_document_with_scripts_reports_only_what_the_person_presses() -> Result<()> {
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        let (port, served) = serve();
        let window = Window::open_with(desktop, program, Some(&[(QUIET.0, &mapped(port))]))?;
        // The scripts have tried to leave by themselves.
        window.shows("Said tried");
        window.shows("Link 0 none");
        window.press("Turn")?;
        window.shows("Page two");
        follow(&window, "Same")?;
        window.shows("Link 1 push https://pages.test/two from about:blank");
        follow(&window, "Window")?;
        window.shows("Link 2 push https://pages.test/two?window from about:blank");
        window.press("Send")?;
        window.shows("Link 3 form https://pages.test/two?send from about:blank");
        // A script can press a link while it answers a press.
        window.press("Script")?;
        window.shows("Link 4 push https://pages.test/two from about:blank");
        window.shows("Page two");
        // This document has no `message` handler.
        follow(&window, "Endnotes")?;
        window.shows("Link 5 push https://pages.test/two?notes from about:blank");
        assert_eq!(served.visits.load(Ordering::Relaxed), 0);
        close(window)
    }
    packaged("chapter", check)
}

/// The window that takes the keys of the document in the `iframe` with this name. The search
/// stays below the app's own window.
unsafe fn browser(window: &Window, name: &str) -> HWND {
    let below = |parent: HWND, after: Option<HWND>, class| {
        FindWindowExW(Some(parent), after, class, None).expect("a window in the app's own")
    };
    let frame = area(window, name);
    let mut place = None;
    let place = loop {
        let next = below(window.hwnd, place, windows_core::w!("STATIC"));
        let mut at = RECT::default();
        GetWindowRect(next, &mut at).unwrap();
        if frame.top <= at.top && at.bottom <= frame.bottom {
            break next;
        }
        place = Some(next);
    };
    let outer = below(place, None, windows_core::w!("Chrome_WidgetWin_0"));
    let inner = below(outer, None, windows_core::w!("Chrome_WidgetWin_1"));
    assert!(IsChild(window.hwnd, inner).as_bool());
    inner
}

#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_tab_goes_through_a_document() -> Result<()> {
    const TAB: (usize, isize) = (0x09, 0x0f);
    const ENTER: (usize, isize) = (0x0d, 0x1c);
    const F8: (usize, isize) = (0x77, 0x42);
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        let window = Window::open_with(desktop, program, Some(&[QUIET]))?;
        let app = window.hwnd;
        window.shows("Links: ready");
        window.shows("Nothing to press");
        let (links, empty) = (browser(&window, "Links"), browser(&window, "Empty"));
        // To the first button, and on into the document.
        key(app, TAB)?;
        key(app, TAB)?;
        window.shows("Links: focus first");
        key(links, TAB)?;
        window.shows("Links: focus second");
        key(links, TAB)?;
        // A document without a link is one stop.
        window.shows("Empty: entered");
        key(empty, TAB)?;
        window.shows("Empty: left");
        until("the page to have the keyboard", || keyboard(&window));
        key(app, ENTER)?;
        window.shows("Presses 1");

        // The document gets the keyboard without Tab. A shortcut of the app opens a dialog, which
        // takes the keyboard and gives it back.
        until("Second", || window.find("Second")).SetFocus()?;
        window.shows("Links: focus second");
        key(links, F8)?;
        window.shows("Behind: left");
        until("the page to have the keyboard", || keyboard(&window));
        key(app, ENTER)?;
        window.shows("Remove");
        window.shows("Links: focus second");
        assert!(keyboard(&window).is_none());
        // A shortcut removes the document that has the keyboard.
        key(links, F8)?;
        until("the document to go", || {
            window.find("Links").is_none().then_some(())
        });
        until("the page to have the keyboard", || keyboard(&window));
        window.shows("Presses 1");
        close(window)
    }
    packaged("tab", check)
}
