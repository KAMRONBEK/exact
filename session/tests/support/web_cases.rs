//! Run the installed CLI with mutations confined to its copy of the browser helper.
use serde_json::{json, Value};
use std::{
    fs,
    net::TcpListener,
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

const APP: &str = r#"routes nav:
  tab home "/":
    detail "/detail"
component Probe:
  state hit = "none"
  state value = ""
  state amount = 2
  action slide(v: number):
    amount = v
  action under:
    hit = "bottom"
  action over:
    hit = "top"
  action edit(v: string):
    value = v
  action go:
    nav = push(nav, "/detail")
  view:
    column:
      column position="relative" height=60:
        button "A" testId="bottom" press=under position="absolute" inset=0
        button "B" testId="top" press=over position="absolute" inset=0 z-index=2
      text hit testId="hit"
      column position="relative" height=60:
        input value=hit input=edit aria-label="Under" testId="under" position="absolute" inset=0
        input value=value input=edit maxlength=1 aria-label="Query" testId="q" position="absolute" inset=0 z-index=2
      text value testId="echo"
      button "Go" press=go testId="go"
      text "exists" testId="now"
      text "old" testId="status"
      button "Disabled" testId="disabled" disabled=true press=under
      input type="password" value=value input=edit aria-label="PIN" testId="pin"
      column role="button" testId="outer" press=under width="12rem" height=42:
        button "Inner" testId="inner" press=over width="12rem" height=42
      column role="button" testId="parent" press=under width="12rem" height=42:
        text "Label" testId="label" width="12rem" height=42
      column testId="box":
        input input=edit submit=under aria-label="Unbound" testId="free"
      column testId="group":
        text "Control"
        input type="range" value=amount min=0 max=9 step=3 change=slide testId="range" aria-label="Range"
      button "Far" testId="far" press=under position="absolute" top=-4000
"#;

fn run(steps: &str, seed: &str) -> Value {
    let source = format!("{APP}\ntest \"case\"\n{steps}\n");
    run_files(seed, "Probe.contract", &[("Probe.contract", &source)])
}

fn run_files(seed: &str, suite: &str, files: &[(&str, &str)]) -> Value {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let pin = "a".repeat(64);
    let tools = root.join(&pin);
    fs::create_dir_all(tools.join("session/web")).unwrap();
    fs::create_dir_all(root.join("core/bin")).unwrap();
    let exe = root.join("core/bin/exact");
    let cli = &super::support::exact_binary();
    // On another file system a child makes the copy. A process that another test starts meanwhile
    // would inherit this one's open file, and Linux refuses to run a program open for writing.
    if fs::hard_link(cli, &exe).is_err() {
        assert!(Command::new("cp")
            .arg(cli)
            .arg(&exe)
            .status()
            .unwrap()
            .success());
    }
    fs::write(
        root.join("core/manifest.json"),
        json!({"parts":{"browser":{"sha256":pin}}}).to_string(),
    )
    .unwrap();
    let transport = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../tools/browser/launch.mjs")
        .canonicalize()
        .unwrap();
    let mut requests = include_str!("../../../session/web/requests.mjs").to_owned();
    let mut helper = include_str!("../../../session/web/helper.mjs")
        .replace(
            "'../../tools/browser/launch.mjs'",
            &json!(transport).to_string(),
        )
        .replace(
            "writeFileSync(join(dir,'resources.json'),",
            "for(const file of ['started',join(dir,'resources.json')])writeFileSync(file,",
        );
    if seed == "paint" {
        helper = helper.replace(
            "'--headless=new'",
            "'--headless=new','--force-device-scale-factor=1.5'",
        );
    }
    let (anchor, mutation) = match seed {
        "blur" => (
            "const result=await act(record,receipt);",
            r#"if(record.enter)await evaluate("addEventListener('focus',e=>e.target.blur(),true)");
            const result=await act(record,receipt).catch(async error=>{
              if(await evaluate('!!document.body.sessionHost.delivery'))throw Error('delivery still active');
              throw error;
            });"#,
        ),
        "cancel-enter" => (
            "if(verb==='enter'){",
            "if(verb==='enter'){node.onkeydown=e=>e.preventDefault();",
        ),
        "move-crop" => (
            "const after=await observe(op,value);",
            r#"await evaluate("document.body.sessionHost.node('top').style.left='5px'");
            const after=await observe(op,value);"#,
        ),
        "change-frame" => (
            "const after=await observe(op,value);",
            r#"await evaluate(`(()=>{
              const h=document.body.sessionHost,frame=h.frame;
              h.frame=()=>({...frame(),at:{applied:1000,presented:1000}});
            })()`);
            const after=await observe(op,value);"#,
        ),
        "shadow-password" => (
            "const before=await observe(op,value);",
            r#"await evaluate(`(()=>{
              const h=document.body.sessionHost,slot=document.createElement('span');
              slot.style.cssText='position:absolute;inset:0';
              h.node('top').append(slot);
              const field=document.createElement('input');
              field.type='password';
              field.style.cssText='position:absolute;inset:0;width:100%;height:100%';
              slot.attachShadow({mode:'closed'}).append(field);
            })()`);
            const before=await observe(op,value);"#,
        ),
        "failed-search" => (
            "const before=await observe(op,value);",
            r#"const send=cdp.send.bind(cdp);
            let disabled=false;
            cdp.send=async(method,...args)=>{
              if(method==='DOM.performSearch')throw Error('search failed');
              const result=await send(method,...args);
              if(method==='DOM.disable')disabled=true;
              return result;
            };
            const before=await observe(op,value).finally(()=>{
              if(!disabled)throw Error('DOM still enabled');
            });"#,
        ),
        // The browser publication has no Rust surface. Paint on a real canvas
        // after the input's submit handler has removed it.
        "paint" => (
            "const result=await act(record,receipt);",
            r#"const result=await act(record,receipt);
            if(record.enter)await evaluate(`(()=>{
              const host=document.body.sessionHost, canvas=document.createElement('canvas');
              canvas.width=400;
              canvas.height=200;
              host.node('stage').append(canvas);
              // Match the opaque input background for the same text antialiasing.
              const ctx=canvas.getContext('2d',{alpha:false});
              ctx.fillStyle='white';
              ctx.fillRect(0,0,canvas.width,canvas.height);
              ctx.fillStyle='black';
              ctx.font='600 24px system-ui';
              const m=ctx.measureText('Hi');
              const baseline=100+(24+m.fontBoundingBoxAscent-m.fontBoundingBoxDescent)/2;
              ctx.fillText('Hi',100+Number(host.node('dx').textContent),baseline+Number(host.node('dy').textContent));
            })()`);"#,
        ),
        // Draw the letters eight times larger and scale the picture down, for other edges than
        // the field's.
        "scaled-paint" => (
            "const result=await act(record,receipt);",
            r#"const result=await act(record,receipt);
            if(record.enter)await evaluate(`(()=>{
              const host=document.body.sessionHost, large=new OffscreenCanvas(3200,1600);
              const big=large.getContext('2d',{alpha:false});
              big.scale(8,8);
              big.fillStyle='white';
              big.fillRect(0,0,400,200);
              big.fillStyle='black';
              big.font='600 24px system-ui';
              const m=big.measureText('Ink');
              const baseline=100+(24+m.fontBoundingBoxAscent-m.fontBoundingBoxDescent)/2;
              big.fillText('Ink',100+Number(host.node('dx').textContent),Math.round(baseline)+Number(host.node('dy').textContent));
              const canvas=document.createElement('canvas');
              canvas.width=400;
              canvas.height=200;
              host.node('stage').append(canvas);
              const ctx=canvas.getContext('2d',{alpha:false});
              ctx.imageSmoothingQuality='high';
              ctx.drawImage(large,0,0,400,200);
            })()`);"#,
        ),
        "inert" => (
            "const result=await act(record,receipt);",
            "if(record.press)await evaluate(`document.body.sessionHost.node('top').inert=true`);const result=await act(record,receipt);",
        ),
        "retarget" => (
            "const box=await input(verb,id);",
            r#"await input(verb,id);
            const box=await evaluate(`(()=>{
              const r=document.body.sessionHost.node('go').getBoundingClientRect();
              return {x:r.x+5,y:r.y+5};
            })()`);"#,
        ),
        "rejected" => (
            "const result=await act(record,receipt);",
            "if(record.type)await evaluate(`addEventListener('beforeinput',e=>e.preventDefault(),true)`);const result=await act(record,receipt);",
        ),
        "transformed" => (
            "const result=await act(record,receipt);",
            "if(record.type)await evaluate(`addEventListener('input',e=>requestAnimationFrame(()=>e.target.value='Z'),true)`);const result=await act(record,receipt);",
        ),
        "suspended" => (
            "browser=spawn(executable,",
            r#"browser=spawn('/bin/sleep',['120'],{stdio:'ignore'});
            writeFileSync('started',JSON.stringify({helper:process.pid,browser:browser.pid,port:server.address().port}));
            process.kill(process.pid,'SIGSTOP');
            await new Promise(()=>{});
            browser=spawn(executable,"#,
        ),
        "stopped" => (
            "const result=await act(record,receipt);",
            r#"if(record.press)await evaluate(`document.body.sessionHost.node('label').addEventListener('click',e=>e.stopPropagation())`);
            const result=await act(record,receipt);"#,
        ),
        "timeout" => (
            "if(op==='open'){",
            "if(op==='open'){await new Promise(()=>{});",
        ),
        "hang" => (
            "case 'back': {",
            "case 'back': {await new Promise(()=>{});",
        ),
        "interrupt" => (
            "if(op==='open'){",
            "if(op==='open'){process.kill(process.ppid,'SIGINT');await new Promise(()=>{});",
        ),
        "quit" => (
            "if(browser)await quitBrowser(browser,cdp,exited,{kill:()=>browser.kill('SIGKILL')});",
            "if(browser)throw Error('persistent quit failure');",
        ),
        "back" => (
            "await call('Page.navigateToHistoryEntry',{entryId:entry.id});",
            "await evaluate('history.replaceState(null,\"\",\"/\")');",
        ),
        "unanswered" => (
            "emit({answered:await answerRequest(record.answer_request)});",
            "emit({answered:true});",
        ),
        "unread" => (
            "emit({request:booted?await nextRequest(record.next_request):null});",
            "emit({request:null});",
        ),
        "unconfirmed" => ("const login=own['exact-login'];", "const login='';"),
        "real-worker" => ("if(url!=='/exact-oauth-worker.js')", ""),
        "declared-only" => (
            "const result=await act(record,receipt);",
            r#"if(record.texts)await evaluate(`document.body.sessionHost.node('free').remove()`);
            const result=await act(record,receipt);"#,
        ),
        "mounted-only" => (
            "const result=await act(record,receipt);",
            r#"if(record.texts)await evaluate(`document.body.sessionHost.node('label').insertAdjacentHTML('afterend',
              '<div><select data-testid="choice"></select></div><textarea data-testid="later"></textarea>')`);
            const result=await act(record,receipt);"#,
        ),
        "disappear" => (
            "const result=await act(record,receipt);",
            r#"if(record.texts)await evaluate(`(()=>{
              const h=document.body.sessionHost;
              h.node('now').remove();
              h.texts=()=>[];
            })()`);
            const result=await act(record,receipt);"#,
        ),
        "late" => (
            "const result=await act(record,receipt);",
            r#"if(record.texts)await evaluate(`(()=>{
              const h=document.body.sessionHost,frame=h.frame;
              const raf=requestAnimationFrame;
              let pending=true;
              h.frame=()=>{
                const f=frame();
                if(pending)f.at.presented=0;
                return f;
              };
              self.requestAnimationFrame=callback=>raf(t=>{
                pending=false;
                h.texts=()=>['new'];
                callback(t);
              });
            })()`);
            const result=await act(record,receipt);"#,
        ),
        // Let both the tap and the text read see stable frames before the import resolves.
        "slow-import" => (
            "readFileSync(file)",
            r#"(req.url.endsWith('/m1.mjs')?'for(let i=0;i<12;i++)await new Promise(requestAnimationFrame);':'')+readFileSync(file)"#,
        ),
        "" | "held" => ("", ""),
        _=>panic!("Unknown mutation {seed}"),
    };
    if !anchor.is_empty() {
        let file = if helper.contains(anchor) {
            &mut helper
        } else {
            &mut requests
        };
        assert!(file.contains(anchor));
        *file = file.replacen(anchor, mutation, 1);
    }
    fs::write(tools.join("session/web/helper.mjs"), helper).unwrap();
    let gestures = include_str!("../../../session/web/gestures.mjs");
    fs::write(tools.join("session/web/gestures.mjs"), gestures).unwrap();
    fs::write(tools.join("session/web/requests.mjs"), requests).unwrap();
    let work = include_str!("../../../session/web/work.mjs");
    fs::write(tools.join("session/web/work.mjs"), work).unwrap();
    for (name, source) in files {
        let file = root.join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, source).unwrap();
    }
    let scratch = root.join("scratch");
    fs::create_dir(&scratch).unwrap();
    let stdout = root.join("stdout");
    let mut cli = Command::new(exe)
        .args(["test", "web", suite, "--json"])
        .current_dir(root)
        .env("TMPDIR", &scratch)
        .env(
            "EXACT_SESSION_HOLD_PRESENTATION",
            if seed == "held" { "1" } else { "" },
        )
        .env_remove("EXACT_TOOLCHAIN_ROOT")
        .stdout(fs::File::create(&stdout).unwrap())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(75);
    let mut stalled = false;
    while cli.try_wait().unwrap().is_none() {
        if Instant::now() >= deadline {
            stalled = true;
            cli.kill().unwrap();
            cli.wait().unwrap();
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let output = fs::read(stdout).unwrap();
    let resources: Value =
        serde_json::from_slice(&fs::read(root.join("started")).unwrap_or_else(|_| {
            panic!(
                "no {seed} launch receipt: {}",
                String::from_utf8_lossy(&output)
            )
        }))
        .unwrap();
    // A regression must leave no suspended helper or browser double behind.
    let mut survivors = Vec::new();
    for key in ["helper", "browser"] {
        let pid = resources[key].as_u64().unwrap() as u32;
        if exact_session_host::lease::process_identity(pid)
            .unwrap()
            .is_some()
        {
            survivors.push((key, pid));
            let pid = rustix::process::Pid::from_raw(pid as i32).unwrap();
            let _ = rustix::process::kill_process(pid, rustix::process::Signal::KILL);
        }
    }
    assert!(
        !stalled && survivors.is_empty(),
        "{seed} stalled={stalled}, still running {survivors:?}"
    );
    let result: Value = serde_json::from_slice(&output).unwrap();
    let port = resources["port"].as_u64().unwrap() as u16;
    TcpListener::bind(("127.0.0.1", port)).unwrap();
    assert_eq!(fs::read_dir(scratch).unwrap().count(), 0);
    eprintln!("{seed} {suite} left 0 helpers, browsers, listeners or directories");
    result
}

#[test]
#[ignore = "real Chrome and TypeScript development publications"]
fn seeded_web_loads_local_mutations() {
    let app = r#"component App:
  state status = "Waiting"
  mutation reply as shape string then display
  action start:
    send reply = load()
  action display:
    match reply:
      some(value):
        status = value
      none:
        status = "No reply"
  view:
    column:
      button "Read" press=start testId="start"
      text status testId="status"
"#;
    let test = r#"test "Read":
  expect text "status" == "Waiting"
  tap "start"
  expect text "status" == "Hello"
"#;
    for (seed, source) in [
        ("", r#"export function load(): string { return "Hello" }"#),
        (
            "slow-import",
            r#"import { greeting } from "./message"
export function load(): string { return greeting() }"#,
        ),
    ] {
        let out = run_files(
            seed,
            "app.test.contract",
            &[
                ("app.json", include_str!("../../../apps/hello/app.json")),
                ("app.contract", app),
                ("app.ts", source),
                (
                    "message.ts",
                    r#"export function greeting() { return "Hello" }"#,
                ),
                ("app.test.contract", test),
            ],
        );
        assert_eq!(out["exit_code"], 0, "{seed}: {out}");
    }
}

#[test]
#[ignore = "real Chrome and development publications"]
fn seeded_web_answers_requests_beside_web_sign_in() {
    let app = r#"type Account = { state: string, subject: string, error: string }
type Outcome = { ok: bool, code: string, message: string, retryable: bool }
type Note = { text: string }
source note() -> Note:
  origin serving
  url "/api/note"
source keep(text: string) -> Note:
  origin serving
  url "/api/note"
  method "POST"
  body json
component Notebook:
  resource account = exactAccount() as shape Account
  resource shown = note() as shape Note
  mutation opened as shape Outcome
  mutation kept as shape Note
  action signIn:
    send opened = exactSignIn()
  action save:
    send kept = keep("new")
  view:
    column:
      text account.state testId="state"
      text (pending(shown) ? "waiting" : failed(shown) ? "failed" : shown.text) testId="note"
      text (match opened { case some(o) => o.code, case none => "" }) testId="code"
      text (match kept { case some(n) => n.text, case none => "" }) testId="kept"
      button "Sign in" press=signIn testId="sign-in"
      button "Save" press=save testId="save"
"#;
    let test = r#"answer fetch "/api/note" method GET with 200 {"text":"old"}
test "requests":
  expect text "state" == "signed-out"
  expect request GET "/api/note"
  answer fetch "/api/note" method POST with 200 {"text":"new"}
  tap "save"
  expect request POST "/api/note" {"text":"new"}
  expect fetch "/" times == 2
  expect text "note" == "old"
  expect text "kept" == "new"
test "sign-in":
  defer send opened
  tap "sign-in"
  expect text "code" == ""
  release send opened
  expect text "code" == "cancelled"
  expect text "state" == "signed-out"
  expect request GET "/api/note"
test "signed in":
  answer call "exactAccount" with {"state":"signed-in","subject":"Ömer","error":""}
  answer call "exactSignIn" with {"ok":true,"code":"done","message":"","retryable":false}
  answer fetch "/api/note" method POST with 200 {"text":"new"}
  expect text "state" == "signed-in"
  tap "save"
  expect request POST "/api/note" {"text":"new"}
  expect text "note" == "old"
  tap "sign-in"
  expect text "code" == "done"
test "sign-in dropped by a reload":
  answer call "exactSignIn" with {"ok":true,"code":"","message":"","retryable":false}
  defer send opened
  tap "sign-in"
  reload
  expect text "state" == "signed-out"
  tap "sign-in"
  expect text "state" == "signed-in"
test "failed sign-in":
  fail call "exactSignIn" as unavailable times 1
  tap "sign-in"
  expect no failures
  expect refusal "opened"
"#;
    let manifest = |web: Value| {
        json!({"name":"Notebook","app":{"id":"example.notebook","name":"Notebook"},
            "grants":["net.fetch https://api.example"],
            "auth":{"kind":"oauth2-pkce","issuer":"https://issuer.example",
                "authorizationEndpoint":"https://issuer.example/authorize",
                "tokenEndpoint":"https://issuer.example/token",
                "userInfoEndpoint":"https://issuer.example/profile",
                "clientId":"notebook","scopes":["openid"],"callback":"example.notebook:/oauth",
                "secret":"auth.access_token","web":web}})
        .to_string()
    };
    let cookie = manifest(json!({"kind":"cookie-session","session":"/auth/session",
        "signIn":"/auth/sign-in","signOut":"/auth/sign-out"}));
    let client = manifest(
        json!({"kind":"oauth2-pkce","clientId":"web-client","origin":"https://api.example"}),
    );
    // A public client has no server of its own.
    let elsewhere = |text: &str| {
        text.replace("  origin serving\n", "")
            .replace("\"/", "\"https://api.example/")
    };
    let server = [cookie.clone(), app.into(), test.into()];
    let client = [client, elsewhere(app), elsewhere(test)];
    // The page asks for its session although the app reads no account.
    let unread = |text: &str| {
        let lines = text
            .lines()
            .filter(|l| !l.contains("ccount") && !l.contains("state"));
        lines.map(|line| format!("{line}\n")).collect::<String>()
    };
    let unread = [cookie, unread(app), unread(test)];
    for (seed, [manifest, app, test], wrong) in [
        ("", &server, None),
        ("unanswered", &server, Some(9)),
        ("unread", &server, Some(3)),
        ("unconfirmed", &server, Some(3)),
        ("", &unread, None),
        ("", &client, None),
        ("real-worker", &client, Some(4)),
    ] {
        let files = [
            ("app.json", manifest),
            ("app.contract", app),
            ("app.test.contract", test),
        ];
        let out = run_files(
            seed,
            "app.test.contract",
            &files.map(|(f, t)| (f, t.as_str())),
        );
        let first = out["findings"].as_array().unwrap().first();
        let line = first.map(|f| f["range"]["line"].as_u64().unwrap());
        assert_eq!(line, wrong, "{seed}: {out}");
    }
}

/// The page takes the whole account record, also for an app that declares some of its fields. The
/// account comes from the manifest of the app, not from that of the folder the command runs in.
#[test]
#[ignore = "real Chrome and development publications"]
fn web_sign_in_takes_an_account_with_some_of_its_fields() {
    let manifest = json!({"name":"Reader","app":{"id":"example.reader","name":"Reader"},
        "auth":{"kind":"oauth2-pkce","issuer":"https://issuer.example",
            "authorizationEndpoint":"https://issuer.example/authorize",
            "tokenEndpoint":"https://issuer.example/token",
            "userInfoEndpoint":"https://issuer.example/profile",
            "clientId":"reader","scopes":["openid"],"callback":"example.reader:/oauth",
            "secret":"auth.access_token","web":{"kind":"cookie-session","session":"/auth/session",
                "signIn":"/auth/sign-in","signOut":"/auth/sign-out"}}})
    .to_string();
    let app = r#"type Account = { state: string }
type Outcome = { ok: bool }
component Reader:
  resource account = exactAccount() as shape Account
  mutation entered as shape Outcome
  mutation left as shape Outcome
  action signIn:
    send entered = exactSignIn()
  action signOut:
    send left = exactSignOut()
  view:
    column:
      text account.state testId="state"
      button "Sign in" press=signIn testId="sign-in"
      button "Sign out" press=signOut testId="sign-out"
"#;
    let test = r#"test "in and out":
  answer call "exactSignIn" with { "ok": true }
  expect text "state" == "signed-out"
  tap "sign-in"
  expect text "state" == "signed-in"
  tap "sign-out"
  expect text "state" == "signed-out"
test "answered":
  answer call "exactAccount" with { "state": "signed-in" }
  expect text "state" == "signed-in"
"#;
    let by_subject = |text: &str| {
        text.replace("{ state: string }", "{ subject: string }")
            .replace("account.state", "account.subject")
            .replace("\"state\": \"signed-in\"", "\"subject\": \"fixture\"")
            .replace("== \"signed-in\"", "== \"fixture\"")
            .replace("== \"signed-out\"", "== \"\"")
    };
    std::thread::scope(|scope| {
        for [app, test] in [[app, test].map(String::from), [app, test].map(by_subject)] {
            let manifest = &manifest;
            scope.spawn(move || {
                let files = [
                    ("app.json", r#"{"auth":7}"#),
                    ("reader/app.json", manifest),
                    ("reader/app.contract", &app),
                    ("reader/app.test.contract", &test),
                ];
                let out = run_files("", "reader/app.test.contract", &files);
                assert_eq!(out["exit_code"], 0, "{out}");
            });
        }
    });
}

#[test]
#[ignore = "real Chrome and development publications"]
fn seeded_web_inputs_need_the_intended_control_and_value() {
    let enter = r#"  type "free" key "Enter""#;
    for (seed, steps, reason) in [
        ("", r#"  expect tree has "absent""#, "tree to have"),
        ("", r#"  expect tree missing "now""#, "tree to omit"),
        ("", r#"  type "q" key "Enter""#, "does not have the focus"),
        ("cancel-enter", enter, "did not submit"),
        (
            "blur",
            enter,
            "enter `free`: the target did not receive focus",
        ),
        (
            "",
            "  tap \"bottom\"\n  expect text \"hit\" == \"top\"",
            "covered",
        ),
        (
            "",
            "  type \"under\" \"X\"\n  expect text \"echo\" == \"X\"",
            "covered",
        ),
        (
            "",
            "  type \"q\" \"AB\"\n  expect text \"echo\" == \"A\"",
            "at most 1 characters, its `maxlength`",
        ),
        (
            "",
            r#"  tap "outer"
  expect text "hit" == "top""#,
            "inner",
        ),
        ("stopped", r#"  tap "parent""#, "trusted press"),
        ("", "  tap \"far\"", "viewport"),
        ("", "  tap \"disabled\"", "disabled"),
        ("inert", "  tap \"top\"", "inert"),
        ("retarget", "  tap \"top\"", "trusted press"),
        ("rejected", "  type \"q\" \"X\"", "expected \"X\", got \"\""),
        (
            "transformed",
            "  type \"q\" \"X\"",
            "expected \"X\", got \"Z\"",
        ),
        (
            "transformed",
            "  type \"pin\" \"private\"",
            "secure value withheld",
        ),
    ] {
        let out = run(steps, seed);
        assert_eq!(out["findings"][0]["id"], "verify.false", "{out}");
        let first_step = APP.lines().count() + 3;
        assert_eq!(out["findings"][0]["range"]["line"], first_step, "{out}");
        assert!(!out.to_string().contains("private"), "{out}");
        let row = &out["result"]["tests"][0];
        assert_eq!(row["inputs"], json!(["open /"]), "{out}");
        assert!(
            row["failures"][0].as_str().unwrap().contains(reason),
            "{out}"
        );
    }
}

#[test]
#[ignore = "real Chrome and development publications"]
fn seeded_web_presses_an_element_with_several_handlers() {
    let app = r#"component Probe:
  state hit = "none"
  action card:
    hit = "card"
  action around:
    hit = "around"
  action key(value: string):
    hit = value
  view:
    column:
      column role="button" testId="around" press=around width="12rem" height=42:
        column role="menuitem" testId="card" press=card keydown=key width="12rem" height=42:
          text "Card"
      text hit testId="hit"

test "card"
  tap "card"
  expect text "hit" == "card"

test "around"
  tap "around"
"#;
    let out = run_files("", "Probe.contract", &[("Probe.contract", app)]);
    let tests = &out["result"]["tests"];
    assert_eq!(tests[0]["failures"], json!([]), "{out}");
    let refusal = tests[1]["failures"][0].as_str().unwrap();
    assert!(
        refusal.contains("would activate nested control card"),
        "{out}"
    );
}

#[test]
#[ignore = "real Chrome and development publications"]
fn seeded_web_observes_the_presented_document() {
    let out = run(
        r#"  expect text "parent" == "Label"
  tap "parent"
  expect text "hit" == "bottom"
  type "free" "X"
  expect text "echo" == "X"
  expect text "free" == "X""#,
        "",
    );
    assert_eq!(out["exit_code"], 0, "{out}");
    let out = run("  tap \"go\"\n  expect text \"status\" == \"new\"", "late");
    assert_eq!(out["exit_code"], 0, "{out}");
    for (seed, steps, why) in [
        (
            "disappear",
            "  tap \"go\"\n  expect text \"now\" == \"\"",
            "no node has testId",
        ),
        ("back", "  tap \"go\"\n  back", "history"),
        ("", "  expect text \"now\" == \"wrong\"", "exists"),
        ("", r#"  expect text "parent" == """#, "Label"),
        ("", "  at \"/refused\"", "/refused"),
        (
            "",
            r#"  type "free" "X"
  expect text "echo" == "X"
  expect text "free" == """#,
            r#"got Some("X")"#,
        ),
    ] {
        let out = run(steps, seed);
        assert_eq!(out["exit_code"], 1, "{out}");
        assert!(
            out["findings"][0]["message"]
                .as_str()
                .unwrap()
                .contains(why),
            "{out}"
        );
    }
}

#[test]
#[ignore = "real Chrome and development publications"]
fn seeded_web_container_text_with_fields_is_unknown() {
    for (seed, steps, field) in [
        (
            "",
            r#"  type "free" "X"
  expect text "echo" == "X"
  expect text "free" == "X"
  expect text "box" == """#,
            "free",
        ),
        (
            "",
            r#"  expect text "range" == "3"
  expect text "group" == "Control2""#,
            "range",
        ),
        ("declared-only", r#"  expect text "box" == """#, "free"),
        (
            "mounted-only",
            r#"  expect text "parent" == "Label""#,
            "choice",
        ),
    ] {
        let out = run(steps, seed);
        assert_eq!(out["exit_code"], 1, "{out}");
        assert_eq!(out["verdict"], "findings", "{out}");
        let finding = &out["findings"][0];
        assert_eq!(finding["id"], "verify.incomplete", "{out}");
        assert_eq!(
            finding["range"]["line"],
            APP.lines().count() + 2 + steps.lines().count(),
            "{out}"
        );
        let row = &out["result"]["tests"][0];
        assert_eq!(row["checkpoint"], Value::Null, "{out}");
        assert_eq!(row["failures"], json!([]), "{out}");
        let why = row["unknown"].as_str().unwrap();
        assert!(why.contains(&format!("field `{field}`")), "{out}");
        assert!(
            why.contains("Assert on the field or on the text node directly"),
            "{out}"
        );
        assert!(finding["message"].as_str().unwrap().contains(why), "{out}");
    }
}

#[test]
#[ignore = "real Chrome and a failing browser close"]
fn seeded_web_cleanup_keeps_the_failed_step() {
    let out = run("  tap \"top\"\n  expect text \"hit\" == \"bottom\"", "quit");
    let findings = &out["findings"];
    assert_eq!(findings[0]["id"], "verify.false", "{out}");
    assert_eq!(findings[0]["range"]["line"], APP.lines().count() + 4);
    assert!(
        findings[0]["actual"]
            .as_str()
            .is_some_and(|trace| trace.starts_with("open /; press top -> checkpoint ")),
        "{out}"
    );
    assert_eq!(findings[1]["id"], "verify.incomplete", "{out}");
    assert_eq!(findings[1]["range"]["line"], APP.lines().count() + 2);
    let row = &out["result"]["tests"][0];
    assert!(row["failures"][0]
        .as_str()
        .unwrap()
        .contains("expected text"));
    assert!(row["unknown"]
        .as_str()
        .unwrap()
        .contains("persistent quit failure"));
}

#[test]
#[ignore = "real Chrome and private browser helpers"]
fn seeded_web_incomplete_observations() {
    let crop = r#"  remember screenshot "top" at 8 8 size 4 4 as image"#;
    for (seed, steps, why) in [
        ("move-crop", crop, "changed during capture"),
        ("change-frame", crop, "changed during capture"),
        ("shadow-password", crop, "password"),
        ("failed-search", crop, "search failed"),
        (
            "",
            r#"  type "pin" "Ω"
  expect text "pin" == """#,
            "value present",
        ),
        ("", r#"  expect text "pin" == """#, "empty"),
        ("held", r#"  expect text "now" == "exists""#, "present"),
        ("interrupt", "  tap \"go\"", "interrupted"),
        (
            "quit",
            "  expect text \"now\" == \"exists\"",
            "persistent quit failure",
        ),
    ] {
        let out = run(steps, seed);
        assert_eq!(out["exit_code"], 1, "{out}");
        assert_eq!(out["findings"][0]["id"], "verify.incomplete", "{out}");
        assert_eq!(out["result"]["tests"][0]["failures"], json!([]), "{out}");
        assert!(out["findings"][0]["range"]["line"].is_number(), "{out}");
        assert!(out["result"]["tests"][0]["unknown"].is_string(), "{out}");
        assert!(!out.to_string().contains('Ω'), "{out}");
        assert!(
            out["findings"][0]["message"]
                .as_str()
                .unwrap()
                .contains(why),
            "{out}"
        );
    }
}

#[test]
#[ignore = "real Chrome and a silent browser helper"]
fn seeded_web_timeout_reaps_the_browser() {
    check_timeout("timeout", "open");
}

#[test]
#[ignore = "suspended helper and browser double"]
fn seeded_web_timeout_before_browser_receipt() {
    check_timeout("suspended", "setup");
}

#[test]
#[ignore = "real Chrome and a helper that hangs in one case"]
fn seeded_web_hung_case_costs_only_itself() {
    let out = run_files(
        "hang",
        "app.test.contract",
        &[
            ("app.json", include_str!("../../../apps/hello/app.json")),
            (
                "app.contract",
                "component App:\n  view:\n    text \"Hello\" testId=\"now\"\n",
            ),
            (
                "app.test.contract",
                r#"test "first":
  expect text "now" == "Hello"
test "hangs":
  back
test "third":
  expect text "now" == "Bye"
"#,
            ),
        ],
    );
    let tests = &out["result"]["tests"];
    assert_eq!(tests[0]["failures"], json!([]), "{out}");
    assert!(tests[0]["unknown"].is_null(), "{out}");
    let why = tests[1]["unknown"].as_str().unwrap();
    assert!(
        why.contains(":4:3: Browser back") && why.contains("timed out"),
        "{why}"
    );
    let third = tests[2]["failures"][0].as_str().unwrap();
    assert!(third.contains("got Some(\"Hello\")"), "{out}");
}

fn check_timeout(seed: &str, stage: &str) {
    let out = run(r#"  expect text "now" == "exists""#, seed);
    assert_eq!(out["exit_code"], 1, "{out}");
    assert_eq!(out["findings"][0]["id"], "verify.incomplete", "{out}");
    let message = out["result"]["tests"][0]["unknown"].as_str().unwrap();
    assert!(
        message.contains("timed out") && message.contains(stage),
        "{out}"
    );
}

#[test]
#[ignore = "real Chrome and routed publication"]
fn seeded_web_encoded_launch() {
    let out = run(
        r#"  at "/%64etail"
  expect text "hit" == "none""#,
        "",
    );
    assert_eq!(out["exit_code"], 0, "{out}");
}

#[test]
#[ignore = "real Chromium input and canvas pixels"]
fn seeded_web_screenshot_catches_a_one_pixel_shift_after_submit() {
    let source = r#"component App:
  state writing = true
  action put:
    writing = false
  view:
    column:
      box testId="stage" position="relative" width=400 height=200 margin=12:
        if writing
          input aria-label="Words" testId="words" value="Hi" submit=put
            position="absolute" left=100 top=(100 - 24 * 0.1) height=(24 * 1.2) padding=0 border="none"
            font-family="system-ui" font-size=24 font-weight=600 line-height=1.2
      text "DX" testId="dx"
      text "DY" testId="dy"
test "handoff" on web:
  expect tree has "words"
  expect text "words" == "Hi"
  remember screenshot "stage" at 96 88 size 120 40 as typed
  type "words" key "Enter"
  expect tree missing "words"
  expect screenshot "stage" at 96 88 size 120 40 matches typed within 2
"#;
    for (dx, dy) in [("0", "0"), ("1", "0"), ("0", "1")] {
        let case = source.replace("DX", dx).replace("DY", dy);
        let out = run_files("paint", "App.contract", &[("App.contract", &case)]);
        let row = &out["result"]["tests"][0];
        assert_eq!(row["inputs"], json!(["open /", "enter words"]), "{out}");
        if dx == "0" && dy == "0" {
            assert_eq!(out["exit_code"], 0, "{out}");
        } else {
            assert_eq!(out["findings"][0]["id"], "verify.false", "{out}");
            assert!(
                row["failures"][0].as_str().unwrap().contains("typed"),
                "{out}"
            );
        }
    }
}

#[test]
#[ignore = "real Chromium input and canvas pixels"]
fn seeded_web_screenshot_share_tells_aligned_letters_from_shifted_ones() {
    let app = r#"component App:
  state writing = true
  state dx = 0
  state dy = 0
  action put:
    writing = false
  action left:
    dx = -1
  action right:
    dx = 1
  action up:
    dy = -1
  action down:
    dy = 1
  view:
    column:
      box testId="stage" position="relative" width=400 height=200 margin=12:
        if writing
          input aria-label="Words" testId="words" value="Ink" submit=put
            position="absolute" left=100 top=(100 - 24 * 0.1) height=(24 * 1.2) padding=0 border="none"
            font-family="system-ui" font-size=24 font-weight=600 line-height=1.2
      text dx testId="dx"
      text dy testId="dy"
      button "Left" testId="left" press=left
      button "Right" testId="right" press=right
      button "Up" testId="up" press=up
      button "Down" testId="down" press=down
"#;
    let case = |shift: &str, except: &str| {
        let tap = match shift {
            "" => String::new(),
            shift => format!("  tap \"{shift}\"\n"),
        };
        format!(
            r#"test "aligned {shift}" on web:
{tap}  remember screenshot "stage" at 96 98 size 48 28 as typed
  type "words" key "Enter"
  expect screenshot "stage" at 96 98 size 48 28 matches typed{except}
"#
        )
    };
    let run = |cases: String| {
        let source = format!("{app}{cases}");
        run_files("scaled-paint", "App.contract", &[("App.contract", &source)])
    };
    let failure = |out: &Value, row: usize| {
        let failures = &out["result"]["tests"][row]["failures"];
        failures[0].as_str().map(str::to_owned)
    };
    // The fonts of the host decide the count, so the limit is the share that an exact match reports.
    let out = run(case("", ""));
    let why = failure(&out, 0).unwrap_or_else(|| panic!("the renderers agree: {out}"));
    let share = why.split("of 1344 pixels differ (").nth(1);
    let share = share.and_then(|s| s.split(')').next()).expect(&why);
    let limit = format!(" except {share}");
    let names = ["", "left", "right", "up", "down"];
    let out = run(names.map(|shift| case(shift, &limit)).concat());
    assert_eq!(failure(&out, 0), None, "{out}");
    for row in 1..names.len() {
        let why = failure(&out, row).unwrap_or_else(|| panic!("{} passed: {out}", names[row]));
        assert!(why.contains(&format!("({share})")), "{why}");
    }
}

#[test]
#[ignore = "real Chromium screenshot colors and clipping"]
fn seeded_web_screenshot_checks_each_channel_only_inside_the_crop() {
    let source = r##"component App:
  state up = false
  action change:
    up = true
  view:
    column:
      box testId="stage" position="relative" width=30 height=30 margin=10 background-color=(up ? "#000000" : "#ffffff"):
        box position="absolute" left=20 top=10 width=10 height=10 background-color=(up ? "#050302" : "#050300")
      button "Press" testId="go" press=change
      input testId="pin" aria-label="PIN" type="PASSWORD"
      box testId="edge" position="absolute" left=10.6 top=100 width=10 height=10
      input aria-label="Hidden" type="password" opacity=0 position="absolute" left=10 top=10 width=30 height=30
test "channel boundary":
  remember screenshot "stage" at 20 10 size 10 10 as swatch
  expect screenshot "stage" at 20 10 size 10 10 matches swatch
  tap "go"
  expect screenshot "stage" at 20 10 size 10 10 matches swatch within 2
  expect screenshot "stage" at 20 10 size 10 10 matches swatch within 1
test "outside":
  remember screenshot "stage" at 21 10 size 10 10 as swatch
test "secure":
  remember screenshot "pin" at 0 0 size 1 1 as swatch
test "fractional edge":
  remember screenshot "edge" at 0 0 size 10 10 as swatch
"##;
    let out = run_files("", "Swatch.contract", &[("Swatch.contract", source)]);
    let findings = &out["findings"];
    for (i, (line, why)) in [
        (18, "(0, 0)"),
        (20, "visible target"),
        (22, "password"),
        (24, "visible target"),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(findings[i]["range"]["line"], line, "{out}");
        assert!(
            findings[i]["message"].as_str().unwrap().contains(why),
            "{out}"
        );
    }
    assert_eq!(findings[2]["id"], "verify.incomplete", "{out}");
}
