use crate::commands::selected;

fn chosen(login: bool, send: bool) -> String {
    let files = super::select_template(
        &super::select_template(include_str!("app-files.js"), "client", false),
        "login",
        login,
    );
    let script =
        files + include_str!("show-file.js") + &super::with_address(include_str!("outbound.js"));
    let script = super::select_template(&script, "account", false);
    super::select_template(&script, "send", send)
}

#[test]
fn a_picture_is_shared_only_where_the_page_can_share_one() {
    let entry = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/viewport/app.contract");
    let app = |action: &str| {
        r##"type Page = { canSharePictures: bool, canShare: bool, platform: string }
component App:
  resource page = exactPage() as shape Page
  action send:
    ACTION
  view:
    column:
      text "12 reviewed" id="report"
      button "Share" press=send
"##
        .replace("ACTION", action)
    };
    let sends = |action: &str| {
        app(&action.replace("share(", "send outcome = share(")).replace(
            "  action send:",
            "  mutation outcome as shape string queue\n  action send:",
        )
    };
    let findings = |action: &str| crate::check_source(&entry, &app(action));
    let sent = |action: &str| crate::check_source(&entry, &sends(action));
    let picture = "share(files=[\"#report\"])";
    let text = "share(text=\"12 reviewed\")";
    for action in [
        format!(
            "if page.canSharePictures:\n      {picture}\n    elif page.canShare:\n      {text}"
        ),
        format!("if !page.canSharePictures:\n      {text}\n    else:\n      {picture}"),
        format!("if page.platform == \"ios\":\n      {picture}\n    else:\n      {text}"),
        format!("if \"ios\" == page.platform:\n      {picture}"),
        format!("if page.platform != \"web\":\n      if page.canShare:\n        {picture}"),
        format!("if page.platform == \"web\":\n      {text}\n    else:\n      {picture}"),
    ] {
        let found = findings(&action);
        assert!(found.is_empty(), "{action}\n{found:?}");
        let plan = contract::compile(&app(&action)).unwrap();
        let plan = crate::plan::Plan::new(&plan);
        assert_eq!(selected(&plan).outbound, action.contains(text), "{action}");
        let found = sent(&action);
        assert!(found.is_empty(), "{action}\n{found:?}");
        let plan = contract::compile(&sends(&action)).unwrap();
        let sends = crate::commands::sends_share(&crate::plan::Plan::new(&plan));
        assert_eq!(sends, action.contains(text), "{action}");
    }
    for action in [
            picture.to_owned(),
            format!("if page.canSharePictures:\n      {text}\n    {picture}"),
            format!("if page.canSharePictures:\n      {text}\n    else:\n      {picture}"),
            format!("if page.canShare:\n      {picture}"),
            format!("if page.platform == \"web\":\n      {picture}"),
            format!("if page.platform != \"web\":\n      {text}\n    else:\n      {picture}"),
            format!("if (page.canShare ? true : page.canSharePictures):\n      {picture}"),
            format!("if (page.canShare || page.canSharePictures):\n      {picture}"),
            format!("if (page.canShare && !page.canSharePictures):\n      {text}\n    else:\n      {picture}"),
            format!("if !(page.canShare ? false : page.canSharePictures):\n      {picture}"),
            format!("if (page.canShare ? \"ios\" : page.platform) == \"ios\":\n      {picture}"),
        ] {
            for found in [findings(&action), sent(&action)] {
                assert!(
                    matches!(&found[..], [one] if one.message.contains("`canSharePictures`")),
                    "{action}\n{found:?}"
                );
            }
        }
}

#[test]
fn a_picture_beside_computed_paths_is_refused_at_its_share() {
    let app = tempfile::tempdir().unwrap();
    let entry = app.path().join("app.contract");
    let manifest = r#"{"app":{"id":"test.share","name":"Share"},"modules":["app-sources"]}"#;
    std::fs::write(app.path().join("app.json"), manifest).unwrap();
    std::fs::write(
        app.path().join("app.ts"),
        "export function shareFiles(paths: string[]) { return paths.map(path => new File([], path)) }",
    )
    .unwrap();
    let source = |setup: &str, files: &str| {
        r##"type Page = { canSharePictures: bool }
component App:
  resource page = exactPage() as shape Page
  state report = "app:/data/1"
  mutation outcome as shape string queue
  action rename:
    report = "app:/data/2"
  action send:
    SETUP
    CALL
  view:
    column:
      text "12 reviewed" id="card"
      button "Rename" press=rename
      button "Share" press=send
"##
        .replace("SETUP", setup)
        .replace("CALL", &format!("share(title=\"Report\", files={files})"))
    };
    let picture = r##"let picture = "#card""##;
    let plain = "let picture = report";
    for (setup, files) in [
        (plain, r##"[report, "#card"]"##),
        (plain, r##"["#card", report]"##),
        (plain, r##"["app:/data/1", "#card", report]"##),
        (picture, "[report, picture]"),
    ] {
        let source = source(setup, files);
        for source in [
            source.replace("    share(", "    send outcome = share("),
            source,
        ] {
            let found = crate::check_source(&entry, &source);
            let [one] = &found[..] else {
                panic!("{source}\n{found:?}")
            };
            assert!(one.message.contains("cannot share `#card`"), "{one:?}");
            let line = source
                .lines()
                .position(|line| line.contains("share("))
                .unwrap()
                + 1;
            let at = one.range.as_ref().unwrap();
            assert_eq!(at.line, line, "{source}\n{one:?}");
        }
    }
    for (at, files) in [
        r#"["app:/data/1", report]"#,
        r##"[page.canSharePictures ? "#card" : report, "app:/data/1"]"##,
    ]
    .into_iter()
    .enumerate()
    {
        let source = source(plain, files);
        let found = crate::check_source(&entry, &source);
        assert!(found.is_empty(), "{source}\n{found:?}");
        std::fs::write(&entry, source).unwrap();
        crate::tests::publish(app.path(), &app.path().join(format!("out{at}")));
    }
}

#[test]
fn a_refused_share_or_link_says_why_and_a_closed_sheet_says_nothing() {
    let said = crate::tests::run_js(&format!(
        r#"{}
const said=[],turn=(share,active=true)=>Object.defineProperty(globalThis,'navigator',{{configurable:true,value:{{share,userActivation:{{isActive:active}}}}}});
globalThis.location={{href:'https://app.example/'}};console.warn=line=>said.push(line);
const fails=name=>async()=>{{throw Object.assign(Error('Denied'),{{name}})}};
const share=(raw,...given)=>{{turn(...given);outbound(['share',null,'Invite',raw])}};
share('/a',fails('AbortError'));share('/b',async()=>{{}});
share('/c',fails('NotAllowedError'));await new Promise(r=>setTimeout(r));
share('/d',undefined);share('/e',undefined,false);share('https://me:secret@app.example/');
openHere(['//secret.example/']);
console.log(said.join('\n'));"#,
        chosen(false, false)
            + &crate::control_emission::select(
                &super::with_address(include_str!("open-here.js")),
                &[("answer", false), ("routed", false)],
            )
    ));
    assert_eq!(
            String::from_utf8(said).unwrap(),
            "share did nothing. NotAllowedError: Denied\n\
             share did nothing. This browser has no share sheet. Offer copyText where canShare of exactPage() is false.\n\
             share did nothing. Call it directly from a press.\n\
             share did nothing. Use an http or https URL or a path starting with a single /.\n\
             openURL did nothing. Use an http or https URL or a path starting with a single /.\n"
        );
}

#[test]
fn only_a_share_that_runs_on_the_web_with_files_asks_the_app_for_them() {
    let shares = |call: &str| {
        let source = r##"type Page = { canShareFiles: bool, canSharePictures: bool }
component App:
  resource page = exactPage() as shape Page
  state paths = ["app:/data/report.pdf"]
  action send:
    CALL
  view:
    button "Share" id="card" press=send
"##;
        let plan = contract::compile(&source.replace("CALL", call)).unwrap();
        let mut plan = crate::plan::Plan::new(&plan);
        let shares = super::shares_files(&plan);
        plan.facts.modules.shares_files = shares;
        // A page that shares no files pays nothing for those that do.
        assert_eq!(
            super::script(&plan).contains("shareFiles"),
            shares,
            "{call}"
        );
        assert_eq!(super::script(&plan).contains("paths"), shares, "{call}");
        shares
    };
    let html = r#"html=(page.canShareFiles ? "<b>Yes</b>" : "<i>No</i>")"#;
    for call in [
        "share(files=paths)".to_owned(),
        "if page.canShareFiles:\n      share(title=\"Report\", files=paths)".into(),
        format!("share(text=\"Report\", files=paths, {html})"),
    ] {
        assert!(shares(&call), "{call}");
    }
    for call in [
        "share(text=\"Report\")".to_owned(),
        format!("share(text=\"Report\", {html})"),
        "if page.canSharePictures:\n      share(files=[\"#card\"])".into(),
    ] {
        assert!(!shares(&call), "{call}");
    }
}

#[test]
fn a_share_of_files_waits_for_the_app_and_says_why_it_did_nothing() {
    let said = |on, script: &str| {
        let said = crate::tests::run_js(&format!(
            r#"{}
globalThis.location={{href:'https://app.example/'}};console.warn=line=>console.log(line);
let answer=paths=>paths.map(path=>new File([],path)),accountGen=0,accountHold=false;
const $modReady=Promise.resolve({{dataSources:async()=>({{shareFiles:answer&&(paths=>answer(paths))}})}});
Object.defineProperty(globalThis,'navigator',{{configurable:true,value:{{
  canShare:data=>data.files.every(file=>file.name.endsWith('.pdf')),
  share:async data=>console.log(JSON.stringify({{...data,files:data.files?.map(file=>file.name)}})),
}}}});
let text=null;
const share=async(...paths)=>{{outbound(['share','Report',text,null,paths]);await new Promise(r=>setTimeout(r))}};
{script}"#,
            chosen(on, false)
        ));
        String::from_utf8(said).unwrap()
    };
    assert_eq!(
        said(
            false,
            "await share('app:/a.pdf','app:/b.pdf');await share();\
                 text='Late';await share();text=null;await share('app:/a.exe');await share('#card');\
                 for(const given of [[],[undefined],'x',null]){answer=()=>given;await share('app:/a.pdf')}\
                 answer=null;await share('app:/a.pdf');"
        ),
        r#"{"title":"Report","files":["app:/a.pdf","app:/b.pdf"]}
share did nothing. There is no file to share.
{"title":"Report","text":"Late"}
share did nothing. Error: This browser cannot share these files. Offer saveFile where canShareFiles of exactPage() is false.
share did nothing. Error: The web cannot share a picture of an element.
share did nothing. Error: Return a File for each path from shareFiles.
share did nothing. Error: Return a File for each path from shareFiles.
share did nothing. Error: Return a File for each path from shareFiles.
share did nothing. Error: Return a File for each path from shareFiles.
share did nothing. Error: Provide shareFiles on app-sources.
"#
    );
    // The files of one login never reach the sheet of the next.
    assert_eq!(
        said(
            true,
            "answer=async paths=>{accountGen++;return paths.map(path=>new File([],path))};\
                 await share('app:/a.pdf');"
        ),
        "share did nothing. Error: login changed\n"
    );
}

#[test]
fn a_share_that_a_mutation_sent_ends_once_whatever_the_browser_does() {
    let said = crate::tests::run_js(&format!(
        r#"{}
globalThis.location={{href:'https://app.example/'}};console.warn=line=>console.log('warned '+line);
const complete=(ticket,{{kind,value,message}})=>console.log(ticket,kind??value,message??'');
let opened;
const share=async(name,browser,given={{}},active=true)=>{{
  Object.defineProperty(globalThis,'navigator',{{configurable:true,value:{{share:browser,userActivation:{{isActive:active}}}}}});
  opened=null;
  shareStart({{capability:name,request:{{share:[null,given.text??null,given.url??null,given.files]}}}});
  console.log(name,'opened',opened);
  await new Promise(r=>setTimeout(r));
}};
const ends=(name,message)=>data=>{{opened=JSON.stringify(data);return name?Promise.reject(Object.assign(Error(message),{{name}})):Promise.resolve()}};
await share('sent',ends(),{{url:'/word'}});
await share('chromium',ends('AbortError','Share canceled'),{{text:'Word'}});
await share('webkit',ends('AbortError','Abort due to cancellation of share.'),{{text:'Word'}});
await share('unclear',ends('AbortError','Share failed'),{{text:'Word'}});
await share('denied',ends('NotAllowedError','Permission denied'),{{text:'Word'}});
await share('nothing',()=>Promise.reject(),{{text:'Word'}});
await share('relative',ends(),{{url:'word/1'}});
await share('late',ends(),{{text:'Word'}},false);
await share('files',ends(),{{files:['#card']}});
await share('missing',undefined,{{text:'Word'}});
outbound(['share',null,'Word',null]);await new Promise(r=>setTimeout(r));"#,
        chosen(false, true)
    ));
    assert_eq!(
        String::from_utf8(said).unwrap(),
        r##"sent opened {"url":"https://app.example/word"}
sent handoff 
chromium opened {"text":"Word"}
chromium cancelled 
webkit opened {"text":"Word"}
webkit cancelled 
unclear opened {"text":"Word"}
unclear Refused AbortError: Share failed
denied opened {"text":"Word"}
denied Refused NotAllowedError: Permission denied
nothing opened null
nothing Refused undefined
relative opened null
relative Refused Use an http or https URL or a path starting with a single /.
late opened null
late Refused Call it directly from a press.
files opened null
files Refused Error: The web cannot share a picture of an element.
missing opened null
missing Refused This browser has no share sheet. Offer copyText where canShare of exactPage() is false.
warned share did nothing. This browser has no share sheet. Offer copyText where canShare of exactPage() is false.
"##
    );
}

/// The page has one script of `share` for its statements and its sends, and a page without a
/// send has no code for an answer.
#[test]
fn only_a_page_that_sends_a_share_carries_its_answer() {
    let page = |actions: &str| {
        let source = r#"component App:
  mutation outcome as shape string
ACTIONS
  view:
    column:
      button "Send" press=send
      button "Tell" press=tell
      text outcome ?? "none"
"#;
        let app = tempfile::tempdir().unwrap();
        let path = app.path().join("app.contract");
        let manifest = r#"{"app":{"id":"test.share","name":"Share"}}"#;
        std::fs::write(app.path().join("app.json"), manifest).unwrap();
        std::fs::write(&path, source.replace("ACTIONS", actions)).unwrap();
        crate::tests::publish(app.path(), &app.path().join("out"))
    };
    let tell = "  action tell:\n    share(text=\"Word\")\n";
    let sends = page(&format!(
        "{tell}  action send:\n    send outcome = share(text=\"Word\")"
    ));
    assert_eq!(sends.matches("function outbound(").count(), 1);
    assert!(sends.contains("function shareStart("));
    let tells = page(&format!("{tell}  action send:\n    outcome = none"));
    assert_eq!(tells.matches("function outbound(").count(), 1);
    assert!(!tells.contains("shareStart") && !tells.contains("cancelled"));
}

/// What the browser gets for a `File` with a type and a name: a tab or a download.
#[test]
fn a_shown_file_opens_in_a_tab_only_if_its_type_runs_no_script() {
    let shown = crate::tests::run_js(&format!(
        r#"{}
const made=[],said=[],gone=[];
let active=true,given,accountGen=0,accountHold=false;
const $modReady=Promise.resolve({{dataSources:async()=>({{shareFiles:async()=>{{const files=given;await 0;return files}}}})}});
Object.defineProperty(globalThis,'navigator',{{configurable:true,value:{{userActivation:{{get isActive(){{return active}}}}}}}});
console.warn=line=>said.push(line);
URL.createObjectURL=blob=>{{made.push(blob);return 'blob:'+made.length}};URL.revokeObjectURL=url=>gone.push(url);
globalThis.setTimeout=(run,ms)=>ms===60000&&run();
let went,blocks=false;
globalThis.window={{open:(...args)=>{{if(blocks)return null;const tab={{opener:'page'}};went=['tab',args[1],{{toString:()=>tab.opener}}];return tab}}}};
globalThis.document={{createElement:()=>({{click(){{went=['save',this.download]}}}})}};
const turns=async()=>{{for(let i=0;i<20;i++)await 0}};
const show=async(type,name='plan.pdf',title=null,path='app:/data/plan')=>{{
  went=null;given=[new File(['x'],name,{{type}})];showFile([path,title]);await turns();
  return went&&[...went,made.at(-1).type].join(' ');
}};
const out=[];
for(const type of ['application/pdf','text/plain','TEXT/PLAIN;charset=latin1','image/png','image/jpeg','image/gif','image/webp','image/avif','image/bmp','audio/mpeg','video/mp4',
  'text/html','image/svg+xml','application/xhtml+xml','text/xml','application/xml','application/zip',''])out.push(type+' > '+await show(type));
out.push(gone.length);
out.push(await show('text/html','page.html','Report'),await show('text/html','page.HTML','Report.html'),await show('text/html','page','Report'));
blocks=true;out.push(await show('application/pdf'));blocks=false;
active=false;out.push(await show('application/pdf'));active=true;
const late=show('application/pdf');active=false;out.push(await late);active=true;
out.push(await show('application/pdf','a.pdf',null,'/data/plan'));
given=[];showFile(['app:/data/plan',null]);await turns();
console.log([...out,...said].map(String).join('\n'));"#,
        chosen(true, false)
    ));
    let shown = String::from_utf8(shown).unwrap();
    assert_eq!(
        shown,
        r#"application/pdf > tab _blank null application/pdf
text/plain > tab _blank null text/plain;charset=utf-8
TEXT/PLAIN;charset=latin1 > tab _blank null text/plain;charset=utf-8
image/png > tab _blank null image/png
image/jpeg > tab _blank null image/jpeg
image/gif > tab _blank null image/gif
image/webp > tab _blank null image/webp
image/avif > tab _blank null image/avif
image/bmp > tab _blank null image/bmp
audio/mpeg > tab _blank null audio/mpeg
video/mp4 > tab _blank null video/mp4
text/html > save plan.pdf application/octet-stream
image/svg+xml > save plan.pdf application/octet-stream
application/xhtml+xml > save plan.pdf application/octet-stream
text/xml > save plan.pdf application/octet-stream
application/xml > save plan.pdf application/octet-stream
application/zip > save plan.pdf application/octet-stream
 > save plan.pdf application/octet-stream
7
save Report.html application/octet-stream
save Report.html application/octet-stream
save Report application/octet-stream
save plan.pdf application/octet-stream
null
save plan.pdf application/octet-stream
null
showFile did nothing. Call it directly from a press.
showFile did nothing. Name a file of the app, such as app:/data/plan.pdf.
showFile did nothing. Error: Return a File for each path from shareFiles.
"#
    );
}

#[test]
fn only_a_page_that_shows_a_file_carries_the_script_and_asks_the_app() {
    let page = |call: &str| {
        let source = format!(
            r#"type Page = {{ platform: string }}
component App:
  resource page = exactPage() as shape Page
  action go:
    {call}
  view:
    button "Go" press=go
"#
        );
        let plan = contract::compile(&source).unwrap();
        let mut plan = crate::plan::Plan::new(&plan);
        plan.facts.modules.shows_file = super::shows_file(&plan);
        super::script(&plan)
    };
    let shows = page("showFile(\"app:/data/plan.pdf\")");
    assert!(shows.contains("function showFile(") && shows.contains("function filesToShare("));
    assert!(!shows.contains("function outbound("));
    for call in [
        "openURL(\"https://example.com\")",
        "if page.platform != \"web\":\n      showFile(\"app:/data/plan.pdf\")",
    ] {
        let script = page(call);
        assert!(
            !script.contains("showFile") && !script.contains("shareFiles"),
            "{call}"
        );
    }
}
