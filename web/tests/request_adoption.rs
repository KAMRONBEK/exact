//! Writes the pages that `request-adoption-browser.test.mjs` opens (LLP 1153.004 §8).
use exact_static_web::{build, request, Build};
use serde_json::json;
use std::{
    fs,
    io::Cursor,
    path::{Path, PathBuf},
    time::Duration,
};

#[path = "request-adoption/fixtures.rs"]
mod fixtures;

const FIXTURE: &str = include_str!("request-adoption/app.contract");
const LIMITS: request::Limits = request::Limits {
    requests: 8,
    waves: 4,
    reply_bytes: 1 << 20,
    total_bytes: 1 << 22,
    fetch_timeout: Duration::from_secs(10),
    render_timeout: Duration::from_secs(30),
};
/// Text that would end the data or start a comment, and a line separator.
const TEXT: &str = "a</script><!--<script>\u{2028}b & \"c\" \\ d";

fn replace(source: &str, edits: &[(&str, &str)]) -> String {
    edits.iter().fold(source.to_owned(), |source, (from, to)| {
        assert_eq!(source.matches(from).count(), 1, "{from}");
        source.replacen(from, to, 1)
    })
}

const LIST: &str = r#"        for one in more key=one.name:
          text one.name testId=`more-${one.name}`
        text current(item) ? "current" : "stale" testId="current"
"#;
const GATE: &str = r#"source gate() -> Access:
  url "https://shop.example/api/access/now"
"#;

/// A guard that waits for an answer.
fn guard(source: &str) -> String {
    let access = "  resource access = gate() as shape Access else empty()\n";
    let guarded = "render=request:\n      when access.open else redirect shop\n";
    replace(
        source,
        &[
            ("render=request\n", guarded),
            (
                "type Stock",
                "type Access = {\n  open: bool,\n}\ntype Stock",
            ),
            ("source stock", &format!("{GATE}source stock")),
            ("  resource item", &format!("{access}  resource item")),
        ],
    )
}

/// A keyed family and a reader of `current` behind the guard.
fn guarded_list() -> String {
    let more =
        "  resource more = product(id) for id in (open ? [\"1\", \"2\"] : []) as shape Product\n";
    replace(
        &guard(FIXTURE),
        &[
            ("  action again", &format!("{more}  action again")),
            (
                "        SaveButton()\n",
                &format!("{LIST}        SaveButton()\n"),
            ),
        ],
    )
}

/// Enough view for a script that loads by itself.
fn lazy() -> String {
    let part = |i| {
        format!("        column gap=4:\n          text \"Part {i}\" font-size={}\n          text item.name\n", 12 + i % 5)
    };
    let parts: String = (0..360).map(part).collect();
    let back = "        link href=\"/\" testId=\"back\"";
    replace(&root_state(), &[(back, &format!("{parts}{back}"))])
}

const ADD: &str = r#"source add(id: string) -> Cart:
  url "https://shop.example/api/cart/{id}"
  method "POST"
  body json
"#;

/// A mutation, and a button on each page. The pages load what they share from files.
fn mutation(source: &str) -> String {
    let buy = "  state bag = 0
  mutation added as shape Cart then counted
  action buy:
    send added = add(route.params.id)
  action counted:
    match added:
      case some(cart):
        bag = cart.count
      case none:
        bag = bag
  state seen = 0
  action see:
    seen = seen + 1
";
    let button = "        text `No. ${route.params.id}` testId=\"id\"
        button press=buy testId=\"buy\":
          text `Bag ${bag}`
";
    let back = "        link href=\"/\" testId=\"back\"";
    let see = "        button press=see testId=\"see\":\n          text `Seen ${seen}`\n";
    let open = "        link href=\"/products/7\"";
    replace(
        source,
        &[
            (
                "type Stock",
                "type Cart = {\n  count: number,\n}\ntype Stock",
            ),
            ("source stock", &format!("{ADD}source stock")),
            ("  action follow", &format!("{buy}  action follow")),
            (back, &format!("{button}{back}")),
            (open, &format!("{see}{open}")),
        ],
    )
}

/// The metadata and the reason of a failure, which the page and the client both show.
fn told() -> String {
    let left = r#"text failed(shelf) ? "Ask in the shop" : `${shelf.left} left`"#;
    let why = r#"text (match failure(shelf) { case some(f) => `${f.code}:${f.reason}`, case none => `${shelf.left} left` })"#;
    let head = "      if open:\n        head title=item.name description=`About ${item.name}`\n";
    replace(FIXTURE, &[(left, why), ("      if open:\n", head)])
}

/// The stock is asked with a number that is not finite.
fn numbered(source: &str) -> String {
    replace(
        source,
        &[
            ("source stock(id: string)", "source stock(id: number)"),
            ("stock(route.params.id)", "stock(0 / 0)"),
        ],
    )
}

/// A press asks the stock with a number that is not finite.
fn numbered_later() -> String {
    replace(
        &paged(),
        &[
            ("source stock(id: string)", "source stock(id: number)"),
            ("stock(route.params.id)", "stock(odd ? 0 / 0 : 1)"),
            (
                "  action again:\n",
                "  state odd = false\n  action again:\n    odd = true\n",
            ),
        ],
    )
}

/// The list is asked with a number that is not finite.
fn numbered_pages() -> String {
    replace(
        &paged(),
        &[
            ("reviews(id: string,", "reviews(id: number,"),
            ("reviews(route.params.id,", "reviews(0 / 0,"),
            (
                "text `${shown.length} reviews`",
                "text failed(feed) ? \"No reviews\" : `${shown.length} reviews`",
            ),
        ],
    )
}

/// The browser stores the answer for its next visit.
fn kept() -> String {
    let item = "as shape Product else empty()";
    replace(FIXTURE, &[(item, &format!("{item} keep"))])
}

/// A list whose later pages the reader asks for.
fn paged() -> String {
    let types = "type Review = {\n  text: string,\n}\ntype Reviews = {\n  items: Review[],\n  next: string?,\n}\ntype Stock";
    let source = r#"source reviews(id: string, cursor: string) -> Reviews:
  url "https://shop.example/api/reviews/{id}/{cursor}"
source stock"#;
    let feed = r#"  resource feed = reviews(route.params.id, cursor ?? "first")
    pages cursor: string
    next page => page.next
    limit 3
    when open
  derive shown = feed.map(page => page.items).flat()
  action further:
    more feed
  action again"#;
    let rows = r#"        for one in shown key=one.text:
          text one.text
        text `${shown.length} reviews` testId="count"
        button press=further testId="more":
          text hasMore(feed) ? "More" : "End"
        SaveButton()
"#;
    replace(
        FIXTURE,
        &[
            ("type Stock", types),
            ("source stock", source),
            ("  action again", feed),
            ("        SaveButton()\n", rows),
        ],
    )
}

/// The stock asks again by itself.
fn live() -> String {
    let stock = "  url \"https://shop.example/api/stock/{id}\"\n";
    replace(FIXTURE, &[(stock, &format!("{stock}  live\n"))])
}

/// The name is also Markdown, which the page reads itself.
fn markdown() -> String {
    let marked =
        "        text item.name markup=\"markdown\" testId=\"marked\"\n        SaveButton()\n";
    replace(FIXTURE, &[("        SaveButton()\n", marked)])
}

/// The answer chooses one image and gives the address of another.
fn hero() -> String {
    let images = r#"        if item.price > 0:
          image "https://shop.example/sale.png" alt="Sale" fetchpriority="high"
        else:
          image "https://shop.example/draft.png" alt="Draft" fetchpriority="high"
        image `https://shop.example/photo-${item.price}.png` alt="Photo" fetchpriority="high"
        SaveButton()
"#;
    replace(FIXTURE, &[("        SaveButton()\n", images)])
}

/// The same pages with one published document between them.
fn client(source: &str) -> String {
    replace(source, &[("render=build", "render=client")])
}

/// Enough view on the other route for a page to load that view by itself.
fn split() -> String {
    let rows: String = (0..90)
        .map(|i| format!("        text \"Offer {i}\"\n"))
        .collect();
    let open = "        link href=\"/products/7\"";
    replace(
        &mutation(&root_state()),
        &[
            (open, &format!("{rows}{open}")),
            ("      if open:", "      if top(nav).name == \"product\":"),
            ("      else:", "      if top(nav).name == \"shop\":"),
        ],
    )
}

fn forms() -> String {
    let actions = r#"  state sent = ""
  state draft = "initial"
  action edit(value: string):
    draft = value
  action saveDraft:
    sent = sent + draft
  state locked = false
  action lock:
    locked = true
  action sendName:
    sent = sent + "N"
  action signIn:
    sent = sent + "P"
  action copy:
    copyText("copied")
  action follow"#;
    let fields = r#"        input autocomplete="username" aria-label="Name" submit=sendName
        input type="password" autocomplete="current-password" aria-label="Password" submit=signIn
        button "Lock" press=lock
        input aria-label="Message" disabled=locked submit=sendName
        input aria-label="Copy" submit=copy
        input aria-label="Mixed" press=copy submit=sendName
        button "Snapshot" press=saveDraft
        input aria-label="Later" value=draft input=edit
        text sent testId="sent"
        link href="/""#;
    replace(
        &client(&split()),
        &[
            ("        text \"Offer 0\"", "        text device.pointer"),
            ("component App:", "type Device = { pointer: string }\ncomponent App:\n  resource device = exactViewport() as shape Device"),
            ("  action follow", actions),
            (r#"        link href="/""#, fields),
        ],
    )
}

fn drafts(source: &str, persist: &str) -> String {
    let state = format!(
        r#"  state draft = ""{persist}
  state kept = ""
  action edit(value: string):
    draft = value
  action keep:
    kept = draft
  action follow"#
    );
    let view = r#"        if item.name != "":
          input aria-label="Draft" value=draft input=edit
          button "Keep" press=keep
          text `${draft}/${kept}` testId="draft"
        link href="/""#;
    replace(
        source,
        &[
            ("  action follow", &state),
            (r#"        link href="/""#, view),
        ],
    )
}

fn controls() -> String {
    let state = r#"  state draft = ""
  state presses = 0
  action count:
    presses = presses + 1
  state always = false
  state here = false
  action chooseHere(value: bool):
    here = value
  state available = false
  action toggle(value: bool):
    always = value
  action mark(value: bool):
    available = value
  state checked = false
  state choice = "a"
  state failures = 0
  state loads = 0
  action edit(value: string):
    draft = value
  action tick(value: bool):
    checked = value
  action choose(value: string):
    choice = value
  action fail(message: string):
    failures = failures + 1
  action loaded:
    loads = loads + 1
  action again"#;
    let view = r#"        if item.name != "":
          input aria-label="Search" value=draft input=edit
          input type="checkbox" checked=checked change=tick aria-label="Ready"
          select value=choice change=choose aria-label="Choice":
            option "Alpha" value="a"
            option "Beta" value="b"
          details:
            summary "More"
            text "Extra"
          scroll height=40 overflow="auto" testId="pane":
            column height=300 flex-shrink=0:
              text "Tall"
          image "/missing.png" loading="eager" alt="Missing" error=fail
          image "/picture.svg" loading="eager" alt="Picture" load=loaded
          text `${draft} ${checked} ${choice} ${failures} ${loads}` testId="result"
        input type="checkbox" checked=here change=chooseHere aria-label="Here"
        text `Here ${here}` testId="here"
        if item.name != "Hidden":
          input type="checkbox" checked=available change=mark aria-label="Available"
          text `Available ${available}` testId="available"
        Child()
        SaveButton()"#;
    let tail = r#"          text "Product 7"
      button "Count" press=count
      text `Count ${presses}` testId="count"
      input type="checkbox" checked=always change=toggle aria-label="Always"
      text `Always ${always}` testId="always""#;
    replace(
        FIXTURE,
        &[
            ("  action again", state),
            ("      if open:", r#"      if top(nav).name == "product":"#),
            ("        SaveButton()", view),
            (
                "component SaveButton():",
                r#"component Child():
  state picked = false
  action pick(value: bool):
    picked = value
  view:
    column:
      input type="checkbox" checked=picked change=pick aria-label="Child"
      text `Child ${picked}` testId="child"

component SaveButton():"#,
            ),
            ("          text \"Product 7\"", tail),
        ],
    )
}

/// The state of the root, which makes a session of another kind.
fn root_state() -> String {
    let source = replace(
        FIXTURE,
        &[
            ("  action again:\n    refresh item\n", "  state saved = false\n  action save:\n    saved = !saved\n"),
            ("        SaveButton()\n", "        button press=save testId=\"save\":\n          text saved ? \"Saved\" : \"Save\"\n"),
            ("        button press=again testId=\"again\":\n          text \"Refresh\"\n", ""),
        ],
    );
    source
        .split_once("\ncomponent SaveButton")
        .unwrap()
        .0
        .to_owned()
}

fn body(url: &str, name: &str) -> String {
    match url.rsplit('/').nth(1).unwrap() {
        "product" => json!({"name": if url.ends_with('7') { name } else { url.rsplit('/').next().unwrap() }, "price": 40}),
        "access" => json!({"open": true}),
        "stock" => json!({"left": 3}),
        "7" => json!({"items": [{"text": "Bright"}, {"text": "Small"}], "next": "two"}),
        other => panic!("unexpected request for {other}"),
    }
    .to_string()
}

/// The browser adopts the markup of its own first view, so every fact of the reader must start as
/// it does on the published page.
#[test]
fn the_facts_of_a_reader_start_as_on_the_published_page() {
    let facts = r#"  resource window = exactViewport() as shape Window
  resource page = exactPage() as shape Page
  resource local = exactTime()
  resource frame = exactGeometry("box") as shape Reading
  resource chain = exactNativeChain("box") as shape Hierarchy
  action again"#;
    let texts = r#"        text `${window.width} ${window.height} ${window.prefersColorScheme} ${pending(window)}` id="box"
        text `${page.platform} ${page.visibilityState} ${pending(page)} ${current(page)}`
        text `${local.timeZone} ${local.utcOffset} ${local.direction} ${pending(local)} ${current(local)}`
        text (match frame.frame { case some(f) => `${f.width}`, case none => `no frame ${pending(frame)} ${current(frame)}` })
        text (match chain.entries { case some(e) => `${e.length}`, case none => `no chain ${pending(chain)} ${current(chain)}` })
        SaveButton()
"#;
    let types = "type Window = {\n  width: number,\n  height: number,\n  prefersColorScheme: string,\n}\ntype Page = {\n  platform: string,\n  visibilityState: string,\n}\ntype Frame = {\n  width: number,\n}\ntype Reading = {\n  frame: Frame?,\n}\ntype Link = {\n  number: number?,\n}\ntype Hierarchy = {\n  entries: Link[]?,\n}\ntype Stock";
    let source = replace(
        FIXTURE,
        &[
            ("type Stock", types),
            ("  action again", facts),
            ("        SaveButton()\n", texts),
        ],
    );
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    fs::create_dir(&app).unwrap();
    fs::write(app.join("app.contract"), source).unwrap();
    let manifest = include_str!("request-adoption/app.json");
    fs::write(app.join("app.json"), manifest).unwrap();
    let out = temp.path().join("out");
    let built = build(&Build {
        app: app.clone(),
        out: out.clone(),
        development: false,
        fragment: None,
    });
    assert_eq!(built.exit_code, 0, "{built:?}");
    let server = request::prepare(&app).unwrap_or_else(|errors| panic!("{errors:?}"));
    // The published page shows a resource without an answer like this.
    let answer = request::render_interactive(&server, "/products/7", LIMITS, |get| {
        let empty = match get.url.contains("/product/") {
            true => json!({"name": "", "price": 0}),
            false => json!({"left": 0}),
        };
        Ok(request::Upstream {
            status: 200,
            headers: vec![],
            body: Cursor::new(empty.to_string().into_bytes()),
        })
    })
    .unwrap();
    assert_eq!((answer.status, &answer.refusal), (200, &None));
    let view = |html: &str| {
        let start = html.find("<main").unwrap();
        html[start..start + html[start..].find("<script").unwrap()].to_owned()
    };
    let published = fs::read_to_string(out.join("routes/1.html")).unwrap();
    assert!(view(&published).contains("no frame"));
    assert_eq!(view(&answer.html), view(&published));
}

fn write_policies(out: &Path, name: &str, result: &serde_json::Value) {
    let mut policies = serde_json::Map::new();
    for record in [
        &result["head_policies"],
        &result["reader_policies"],
        &result["regions"]["policies"],
    ] {
        if let Some(rows) = record.as_object() {
            for (file, policy) in rows {
                if let Some(previous) = policies.insert(file.clone(), policy.clone()) {
                    assert_eq!(previous, *policy);
                }
            }
        }
    }
    fs::write(
        out.join(format!("{name}-policies.json")),
        serde_json::to_vec(&policies).unwrap(),
    )
    .unwrap();
}

#[test]
fn publish_request_adoption() {
    let temp = tempfile::tempdir().unwrap();
    let out = std::env::var_os("EXACT_REQUEST_ADOPTION_OUT")
        .map_or_else(|| temp.path().join("out"), PathBuf::from);
    let origin = std::env::var("EXACT_REQUEST_ADOPTION_ORIGIN");
    let origin = origin.unwrap_or_else(|_| "https://shop.example".into());
    let long = "long ".repeat(110_000);
    for (name, source) in [
        ("component", FIXTURE.to_owned()),
        ("words", FIXTURE.to_owned()),
        ("shell-words", client(&split())),
        ("linked-words", fixtures::linked()),
        (
            "scroll",
            include_str!("request-adoption/scroll.contract").to_owned(),
        ),
        (
            "commands",
            include_str!("request-adoption/commands.contract").to_owned(),
        ),
        (
            "stateless",
            include_str!("request-adoption/stateless.contract").to_owned(),
        ),
        ("root", root_state()),
        ("controls", controls()),
        (
            "shared-edits",
            drafts(&mutation(FIXTURE), "")
                .replace("input=edit", "input=edit submit=keep")
                .replace("kept = draft", "kept = kept + draft")
                .replace(r#"button press=see testId="see":"#, "column:"),
        ),
        ("stored", drafts(FIXTURE, " persist")),
        ("guarded", guarded_list()),
        ("lazy", lazy()),
        ("lazy-controls", drafts(&lazy(), "")),
        ("shared", mutation(FIXTURE)),
        ("split", split()),
        ("told", told()),
        ("numbered", numbered(FIXTURE)),
        (
            "numbered-with",
            replace(
                &numbered(FIXTURE),
                &[
                    ("stock(id: number)", "stock(id: number, view: string)"),
                    ("stock(0 / 0)", "stock(0 / 0) with route.name"),
                ],
            ),
        ),
        ("numbered-paged", numbered(&paged())),
        ("numbered-pages", numbered_pages()),
        ("numbered-later", numbered_later()),
        ("kept", kept()),
        ("paged", paged()),
        ("live", live()),
        ("markdown", markdown()),
        ("hero", hero()),
        ("shell", client(FIXTURE)),
        ("shell-split", client(&split())),
        ("shell-forms", forms()),
        ("shell-paged", client(&paged())),
        ("shell-live", client(&live())),
        ("shell-guarded", client(&guarded_list())),
        ("shell-guarded-split", client(&guard(&split()))),
        (
            "platform",
            include_str!("request-adoption/platform.contract").to_owned(),
        ),
    ] {
        let app = temp.path().join(name);
        fs::create_dir(&app).unwrap();
        let source = source.replace("https://shop.example", &origin);
        let words = name.ends_with("words");
        let source = if words {
            fixtures::translate(&app, &source)
        } else {
            source
        };
        fs::write(app.join("app.contract"), source).unwrap();
        let mut manifest: serde_json::Value =
            serde_json::from_str(include_str!("request-adoption/app.json")).unwrap();
        manifest["host"]["web"]["csp"] = json!({"connect-src":[origin]});
        if name == "shell-forms" {
            manifest["grants"] = json!(["clipboard.write"]);
        }
        if name == "markdown" {
            manifest["web_live_markdown"] = json!(true);
        }
        if name == "commands" {
            fixtures::commands(&app, &mut manifest);
        }
        if name.starts_with("shell") {
            manifest["web_routes"] = json!({"client_shell":true});
        }
        fs::write(app.join("app.json"), manifest.to_string()).unwrap();
        let site = out.join(name);
        let options = Build {
            app: app.clone(),
            out: site.clone(),
            development: false,
            fragment: None,
        };
        let files = matches!(
            name,
            "lazy"
                | "lazy-controls"
                | "shared"
                | "shared-edits"
                | "split"
                | "shell-split"
                | "shell-forms"
                | "shell-words"
                | "linked-words"
                | "shell-guarded-split"
        );
        let built = if files || words {
            request::build_public(&options, None, &[])
        } else {
            build(&options)
        };
        assert_eq!(built.exit_code, 0, "{name} {:?}", built.findings);
        if name == "linked-words" {
            assert_eq!(built.result["regions"]["single_session"], true);
        }
        write_policies(&out, name, &built.result);
        let server = if files || words {
            let archive = &built.result["request_server"];
            request::load_public(
                &site,
                archive["path"].as_str().unwrap().as_ref(),
                archive["sha256"].as_str().unwrap(),
                &[],
            )
            .unwrap()
        } else {
            request::prepare(&app).unwrap_or_else(|errors| panic!("{errors:?}"))
        };
        assert_eq!(site.join("regions").is_dir(), files, "{name}");
        if name == "shared-edits" {
            let home = fs::read_to_string(site.join("index.html")).unwrap();
            assert!(
                !home.contains("d.held=[]"),
                "the list has no press or submit"
            );
        }
        for (page, value, left_out) in [
            ("answered", "Lamp 7", 0),
            ("text", TEXT, 0),
            ("long", long.as_str(), 1),
            ("failed", "Lamp 7", 0),
            ("broken", "Lamp 7", 0),
            ("wide", "Lamp 7", 0),
            ("private", "Lamp 7", 0),
            ("linked", "Lamp 7", 0),
            ("bare", "Lamp 7", 0),
        ] {
            if words && !matches!(page, "answered" | "bare")
                || matches!(name, "scroll" | "commands" | "stateless" | "shell-forms")
                    && page != "answered"
            {
                continue;
            }
            let url = match page {
                "linked" => "/products/7?utm_source=mail",
                "bare" if !words => "/products/7?",
                _ => "/products/7",
            };
            let localized = words && page == "answered";
            let target = request::Target {
                url,
                languages: if localized { &["de-AT"] } else { &[] },
            };
            let answer = request::render_interactive(&server, target, LIMITS, |get| {
                let (status, body) = match page {
                    "failed" if get.url.ends_with("/stock/7") => {
                        (503, json!({"reason": "Sold out"}).to_string())
                    }
                    "broken" if get.url.ends_with("/stock/7") => {
                        (200, "<title>internal detail</title>".into())
                    }
                    "wide" if get.url.contains("/access/") => {
                        (200, json!({"open": true, "note": long}).to_string())
                    }
                    "answered" if name == "markdown" => (200, body(get.url, "**Lamp** 7")),
                    _ => (200, body(get.url, value)),
                };
                let headers = match page {
                    "private" => vec![("cache-control".into(), "no-store".into())],
                    _ if name.ends_with("live") => vec![("ETag".into(), "W/\"3\"".into())],
                    _ => vec![],
                };
                Ok(request::Upstream {
                    status,
                    headers,
                    body: Cursor::new(body.into_bytes()),
                })
            })
            .unwrap();
            assert_eq!((answer.status, &answer.refusal), (200, &None), "{name}");
            // The browser asks for the three resources that depend on the window.
            assert_eq!(
                answer.left_out.len(),
                left_out + 3 * usize::from(name == "platform")
            );
            if localized {
                assert!(answer.html.contains("Deutscher Text"));
                assert!(!answer.html.contains("English label"));
            }
            assert!(!answer.html.contains("internal detail"));
            fs::write(out.join(format!("{name}-{page}.html")), answer.html).unwrap();
        }
    }
}

fn scrolling_details(offsets: &str) -> String {
    let source = include_str!("request-public/app.contract");
    let (app, rest) = source.split_once(" gap=12 padding=16:\n").unwrap();
    let (body, button) = rest.split_once("\ncomponent SaveButton").unwrap();
    let body = body
        .lines()
        .map(|line| format!("  {line}\n"))
        .collect::<String>();
    format!("{app}:\n      scroll document height=\"100dvh\" id=\"page\" scroll-restoration=\"auto\" {offsets}:\n{body}\ncomponent SaveButton{button}")
}

#[test]
fn request_document_offsets() {
    let lookup = &["lookup"][..];
    for (offset, state, public, accepted) in [
        ("scrollTop=0", "", lookup, true),
        ("scrollLeft=24", "", lookup, true),
        ("scrollTop=position", "  state position = 0\n", lookup, true),
        (
            "scrollLeft=position",
            "  state position = 0 persist\n",
            lookup,
            false,
        ),
        (
            "scrollTop=(item.title == \"Seven\" ? 80 : 0)",
            "",
            &[],
            false,
        ),
    ] {
        let source = scrolling_details(offset)
            .replace("component App:\n", &format!("component App:\n{state}"));
        check_offset(&source, offset, public, accepted);
    }
}

fn check_offset(source: &str, offset: &str, public: &[&str], accepted: bool) {
    let temp = tempfile::tempdir().unwrap();
    let site = request_site(&temp, source);
    fs::write(
        site.app.join("app.ts"),
        include_str!("request-public/app.ts"),
    )
    .unwrap();
    let built = request::build_public(&site, None, public);
    assert_eq!(
        built.exit_code == 0,
        accepted,
        "{offset} {:?}",
        built.findings
    );
    if !accepted {
        let message = &built.findings[0].message;
        let axis = offset.split_once('=').unwrap().0;
        let line = source
            .lines()
            .position(|line| line.contains(offset))
            .unwrap()
            + 1;
        assert!(
            message.contains(axis) && message.contains(&format!("app.contract:{line}")),
            "{message}"
        );
    }
}

#[test]
fn document_offset_in_match() {
    let source = scrolling_details("scrollTop=position");
    let (main, _) = source.split_once("      scroll document").unwrap();
    let source = format!(
        r#"{main}      match [window.width].at(0):
        some(value):
          Page(position=value)
        none:
          text "Missing"

component Page(position: number):
  view:
    scroll document height="100dvh" scrollTop=position:
      text "Page"
"#
    );
    check_offset(
        &source.replace("window.width", "24"),
        "scrollTop=position",
        &["lookup"],
        true,
    );
    check_offset(
        &with_window(&source),
        "scrollTop=position",
        &["lookup"],
        false,
    );
}

fn with_window(source: &str) -> String {
    source.replace("component App:", "type Window = { width: number }\ncomponent App:\n  resource window = exactViewport() as shape Window")
}

#[test]
fn document_offset_from_viewport() {
    let offset = "scrollLeft=window.width";
    check_offset(
        &with_window(&scrolling_details(offset)),
        offset,
        &["lookup"],
        false,
    );
}

#[test]
fn document_offset_from_image() {
    let offset = "scrollTop=cover.height";
    let source = scrolling_details(offset).replace(
        "component App:",
        r#"source thumb() -> Image:
  url "https://shop.example/cover"
component App:
  resource cover = thumb()"#,
    );
    check_offset(&source, offset, &["lookup"], false);
}

#[test]
fn document_offset_from_fragment() {
    for field in ["top(nav).fragment", "route.fragment", "fragment(route)"] {
        let offset = format!(r#"scrollTop=({field} == "top" ? 0 : 15)"#);
        check_offset(&scrolling_details(&offset), &offset, &["lookup"], false);
    }
}

#[test]
fn document_offset_in_stack() {
    let app = include_str!("request-public/app.contract");
    let (head, _) = app.split_once("    main navigationKey").unwrap();
    let source = format!(
        r#"{head}    column height="100%" navigationKey=`${{top(nav).id}}` navigate=follow:
      for e in stack(nav) key=e.id:
        if e.name == "list":
          column navigationKey=`${{e.id}}` position="absolute" inset=0:
            scroll document flex=1 min-height=0 scrollTop=position:
              link "Detail" href="/details/7"
        if e.name == "detail":
          column navigationKey=`${{e.id}}` position="absolute" inset=0:
            scroll document flex=1 min-height=0 scrollTop=(item.title == "Seven" ? 80 : 0):
              text item.title
"#
    )
    .replace(
        "component App:",
        "component App:\n  state position = 0 persist",
    );
    check_offset(
        &source.replace(
            "scrollTop=(item.title == \"Seven\" ? 80 : 0)",
            "scrollLeft=position",
        ),
        "scrollLeft=position",
        &["lookup"],
        false,
    );
    check_offset(&source, "scrollTop=position", &["lookup"], true);
}

/// An app whose reads of `app.ts` the host answers (LLP 1153.004 §9). `keyed` also reads one
/// answer for each item of a list, with a record among the arguments. A guard of `guarded` waits for
/// the host. The browser asks for the later pages of `pages`, for `paged`, which the host does not
/// name, and for the values of `stream` and `shared`, which no host can answer.
#[test]
fn publish_public_sources() {
    const PIN: &str = "EXACT_TEST_REQUEST_PIN";
    if let Ok(pin) = std::env::var(PIN) {
        let root = std::env::current_dir().unwrap();
        assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
        let server = request::load_public(
            &root.join("public"),
            &root.join("private"),
            &pin,
            &["lookup"],
        )
        .unwrap();
        return render_pages(&server, &root, "public");
    }
    let temp = tempfile::tempdir().unwrap();
    let out = std::env::var_os("EXACT_REQUEST_ADOPTION_OUT")
        .map_or_else(|| temp.path().join("out"), PathBuf::from);
    let source = include_str!("request-public/app.contract");
    let size =
        "type Size = {\n  width: number,\n  unit: string,\n  note: string?,\n}\ncomponent App:";
    let costs = r#"  resource costs = price(id, Size(width=-0.0000005, unit="\"é", note=none)) for id in (open ? ["1", "2"] : []) as shape number
  action again"#;
    let shown = r#"        text costs.map(cost => `${cost}`).join(" ") testId="costs"
        SaveButton()"#;
    let keyed = replace(
        source,
        &[
            ("component App:", size),
            ("  action again", costs),
            ("        SaveButton()", shown),
        ],
    );
    let paged = replace(
        source,
        &[
            ("  title: string,", "  title: string,\n  next: string?,"),
            (
                "lookup(route.params.id) when open as shape Detail else empty()",
                "lookup(cursor ?? route.params.id)\n    pages cursor: string\n    next page => page.next\n    limit 3\n    when open\n    as shape Detail",
            ),
            ("text item.title", "text item.map(page => page.title).join(\" \")"),
            ("  action again", "  action further:\n    more item\n  action again"),
            (
                "        SaveButton()",
                "        button press=further testId=\"more\":\n          text hasMore(item) ? \"More\" : \"End\"\n        SaveButton()",
            ),
        ],
    );
    let numbered = |source: &str| {
        let cost = "  resource cost = price([0 / 0]) when open as shape number\n  action again";
        let shown = "        text failed(cost) ? \"No price\" : `${cost}` testId=\"cost\"\n        SaveButton()";
        replace(
            source,
            &[("  action again", cost), ("        SaveButton()", shown)],
        )
    };
    let (number, number_paged) = (numbered(source), numbered(&paged));
    let optional = replace(
        &number,
        &[
            ("price([0 / 0])", "price(bad ? some(0 / 0) : none)"),
            (
                "  action again:",
                "  state bad = false\n  action again:\n    bad = !bad",
            ),
            (
                r#"failed(cost) ? "No price" : `${cost}`"#,
                r#"`${cost} ${current(cost)} ${failed(cost)}`"#,
            ),
        ],
    );
    let members = replace(
        &number,
        &[
            (
                "price([0 / 0]) when open",
                "price(id == 0 ? some(0 / 0) : none) for id in (open ? [0, 1] : [])",
            ),
            (
                r#"failed(cost) ? "No price" : `${cost}`"#,
                r#"`${failed(cost)} ${cost.map(n => n.toString()).join(" ")}`"#,
            ),
        ],
    );
    let number_pages = replace(
        &number_paged,
        &[(
            "price([0 / 0]) when open as shape number",
            "costs(cursor ?? 0 / 0)\n    pages cursor: number\n    next page => page.next\n    limit 3\n    when open\n    as shape Cost",
        ), ("component App:", "type Cost = {\n  next: number?,\n}\ncomponent App:"),
        ("`${cost}`", "`${cost.length}`")],
    );
    let guarded = replace(
        source,
        &[
            (
                "render=request\n",
                "render=request:\n      when allowed else redirect list\n",
            ),
            (
                "  resource item",
                "  resource allowed = access() as shape bool else empty()\n  resource item",
            ),
        ],
    );
    let live = replace(source, &[("render=build", "render=client")]);
    let app = include_str!("request-public/app.ts");
    let pages = "export async function lookup(id: string) { return {title: `Browser ${id}`, next: null}; }\n";
    let access =
        format!("{app}export async function access(): Promise<boolean> {{ return true; }}\n");
    let price = "export async function price(of: number[]) { return of.length; }\nexport async function costs(from: number) { return {next: null}; }\n";
    let (priced, priced_pages) = (format!("export async function lookup(id: string) {{ return {{title: `Browser ${{id}}`}}; }}\n{price}"), format!("{pages}{price}"));
    let priced_members = priced.replace(
        "of: number[]) { return of.length;",
        "of: number | null) { return of ?? 9;",
    );
    let stream = "import {titles} from \"local/link\";\nexport async function* lookup(id: string) { for await (const title of titles()) yield {title: `${title} ${id}`}; }\n";
    let manifest = include_str!("request-public/app.json");
    let mixed = include_str!("../../modules/packages/notifications/tests/request/app.json")
        .replacen('{', r#"{"modules":["app-sources"],"#, 1);
    let package = include_str!("../../modules/packages/notifications/tests/request/app.contract");
    let import = package.lines().next().unwrap();
    let notifications = replace(source, &[
        ("routes nav:", &format!("{import}\n\nroutes nav:")),
        ("  action again:", "  resource status = notificationStatus() when !open as shape NotificationStatus else empty()\n  action again:"),
        ("        link href=\"/details/7\"", "        text status.state testId=\"permission\"\n        link href=\"/details/7\""),
    ]);
    let linked = manifest.replacen('{', r#"{"packages":["local/link"],"#, 1);
    let shared = manifest.replacen(
        '{',
        r#"{"dataActor":{"scope":"session-reset","sources":["lookup"]},"#,
        1,
    );
    let scrolling = scrolling_details(
        r#"min-height=2400 scrollLeft=24 scrollTop=(item.title == "Host 7" ? 120 : 0)"#,
    );
    for (name, source, app_ts, manifest, public) in [
        ("public", scrolling.as_str(), app, manifest, &["lookup"][..]),
        (
            "public-mixed",
            &notifications,
            "export {lookup} from './detail';",
            &mixed,
            &["lookup"],
        ),
        ("public-keyed", &keyed, app, manifest, &["lookup", "price"]),
        ("public-part", &keyed, app, manifest, &["lookup"]),
        ("public-paged", &paged, pages, manifest, &[]),
        ("public-pages", &paged, pages, manifest, &["lookup"]),
        (
            "public-guarded",
            &guarded,
            &access,
            manifest,
            &["lookup", "access"],
        ),
        (
            "public-numbered",
            &number,
            &priced,
            manifest,
            &["lookup", "price"],
        ),
        (
            "public-optional",
            &optional,
            &priced_members,
            manifest,
            &["lookup", "price"],
        ),
        (
            "public-numbered-members",
            &members,
            &priced_members,
            manifest,
            &["lookup", "price"],
        ),
        (
            "public-numbered-paged",
            &number_paged,
            &priced_pages,
            manifest,
            &["lookup", "price"],
        ),
        (
            "public-numbered-pages",
            &number_pages,
            &priced_pages,
            manifest,
            &["lookup", "costs"],
        ),
        ("public-stream", &live, stream, &linked, &[]),
        ("public-shared", &live, app, &shared, &[]),
    ] {
        let mut manifest: serde_json::Value = serde_json::from_str(manifest).unwrap();
        manifest["host"]["web"]["csp"] = json!({"img-src":["https://images.example"]});
        let manifest = manifest.to_string();
        let app = temp.path().join(name);
        fs::create_dir_all(app.join("modules/link/web")).unwrap();
        if name == "public-mixed" {
            fs::write(app.join("detail.ts"), include_str!("request-public/app.ts")).unwrap();
        }
        for (file, text) in [
            ("app.contract", source),
            ("app.ts", app_ts),
            ("app.json", manifest.as_str()),
            (
                "modules/link/module.contract",
                "module:\n  stream titles: string latest-value\n",
            ),
            (
                "modules/link/web/index.mjs",
                "export async function* titles() { yield 'Browser'; await new Promise(() => {}); }\n",
            ),
        ] {
            fs::write(app.join(file), text).unwrap();
        }
        let options = Build {
            app,
            out: temp.path().join("site"),
            development: false,
            fragment: None,
        };
        let built = request::build_public(&options, None, public);
        assert_eq!(built.exit_code, 0, "{name} {:?}", built.findings);
        let archive = &built.result["request_server"];
        let pin = archive["sha256"].as_str().unwrap();
        let file = archive["path"].as_str().unwrap();
        if name == "public" {
            let server = request::load_public(&options.out, file.as_ref(), pin, public).unwrap();
            let answer = request::render_public::<std::io::Empty>(
                &server,
                "/details/7",
                LIMITS,
                |_| panic!(),
                |_| Ok(json!({"title": format!("Host 7{}", "x".repeat(524288))})),
            )
            .unwrap();
            assert!(answer.left_out.is_empty(), "{:?}", answer.left_out);
            assert!(answer.html.contains("Host 7"));
            let narrowed = request::load_public(&options.out, file.as_ref(), pin, &[]).unwrap();
            let page = request::render_interactive::<std::io::Empty>(
                &narrowed,
                "/details/7",
                LIMITS,
                |_| panic!("expected the published shell"),
            );
            assert!(page.is_none());
        }
        if name == "public-part" {
            // The same app admits both names when built as public-keyed.
            let wider =
                request::load_public(&options.out, file.as_ref(), pin, &["lookup", "price"]);
            assert!(wider.err().unwrap().contains("did not allow price"));
        }
        fs::create_dir_all(&out).unwrap();
        write_policies(&out, name, &built.result);
        if name == "public" {
            let host = tempfile::tempdir_in(&out).unwrap();
            fs::rename(&options.out, host.path().join(name)).unwrap();
            fs::rename(file, host.path().join("private")).unwrap();
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "request_adoption::publish_public_sources"])
                .current_dir(host.path())
                .env(PIN, pin)
                .env("PATH", "")
                .output()
                .unwrap();
            assert!(result.status.success(), "{result:?}");
            for part in [name, "public-answered.html", "public-failed.html"] {
                fs::rename(host.path().join(part), out.join(part)).unwrap();
            }
        } else {
            let server = request::load_public(&options.out, file.as_ref(), pin, public).unwrap();
            fs::rename(&options.out, out.join(name)).unwrap();
            render_pages(&server, &out, name);
        }
    }
}

fn render_pages(server: &request::Server, out: &std::path::Path, name: &str) {
    for page in ["answered", "failed"] {
        let answer = request::render_public(
            server,
            "/details/7",
            LIMITS,
            |get| -> std::io::Result<request::Upstream<std::io::Empty>> {
                panic!("unexpected GET {}", get.url)
            },
            |ask| match (page, ask.source) {
                ("failed", "lookup") => Err(request::CallFailure::new(
                    request::CallFailureKind::Unavailable,
                    "not in the map",
                )),
                (_, "access") => Ok(json!(true)),
                (_, "price") if matches!(name, "public-numbered-members" | "public-optional") => {
                    assert_eq!(ask.args[0], json!(null));
                    Ok(json!(1))
                }
                (_, "lookup") => Ok(json!({
                    "title": format!("Host {}", ask.args[0].as_str().unwrap()),
                    "next": "two",
                })),
                _ => Ok(json!(
                    ask.args[0].as_str().unwrap().parse::<f64>().unwrap() * 100.0
                )),
            },
        )
        .unwrap();
        assert_eq!((answer.status, &answer.refusal), (200, &None), "{name}");
        let left_out = matches!(
            name,
            "public-part" | "public-paged" | "public-stream" | "public-shared"
        );
        assert_eq!(answer.left_out.len(), usize::from(left_out), "{name}");
        fs::write(out.join(format!("{name}-{page}.html")), answer.html).unwrap();
    }
}

#[test]
fn a_split_shell_records_the_published_import_map_for_its_source_worker() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    let modules = app.join("modules/web");
    fs::create_dir_all(&modules).unwrap();
    let source = replace(&client(&split()), &[(ADD, "")]);
    let manifest = json!({"app":{"id":"test.notes","name":"Notes"}, "modules":["app-sources"],
        "web_routes":{"client_shell":true}, "web_source_worker":"notes.mjs"});
    fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    fs::write(app.join("app.contract"), source).unwrap();
    fs::write(
        modules.join("index.mjs"),
        r#"export function implementation(){return {add:()=>({count:1})}}"#,
    )
    .unwrap();
    fs::write(modules.join("notes.mjs"), "postMessage('ready')").unwrap();
    let mut options = Build {
        app,
        out: temp.path().join("ordinary"),
        development: false,
        fragment: None,
    };
    let ordinary = build(&options);
    assert_eq!(ordinary.exit_code, 0, "{:?}", ordinary.findings);
    let page = fs::read_to_string(options.out.join("index.html")).unwrap();
    options.out = temp.path().join("dist");
    let built = request::build_public(&options, None, &[]);
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    assert_eq!(
        built.result["reader_policies"],
        ordinary.result["reader_policies"]
    );
    let published = fs::read_to_string(options.out.join("index.html")).unwrap();
    assert!(page == published);
    assert_eq!(built.result["reader_worker"], "notes.mjs");
    let body = published.split_once("</head>").unwrap().1;
    let map = body
        .split_once(r#"<script type="importmap">"#)
        .unwrap()
        .1
        .split_once("</script>")
        .unwrap()
        .0;
    let hash = exact_static_web::chunk_api::inline_digest(map.as_bytes());
    let policy = &built.result["reader_policies"]["index.html"];
    assert_eq!(policy, &built.result["regions"]["policies"]["index.html"]);
    assert!(policy
        .as_str()
        .unwrap()
        .contains(&format!("'sha256-{hash}'")));
}

fn request_site(temp: &tempfile::TempDir, source: &str) -> Build {
    let options = Build {
        app: temp.path().join("app"),
        out: temp.path().join("site"),
        development: false,
        fragment: None,
    };
    fs::create_dir(&options.app).unwrap();
    fs::write(options.app.join("app.contract"), source).unwrap();
    fs::write(
        options.app.join("app.json"),
        include_str!("request-adoption/app.json"),
    )
    .unwrap();
    options
}

fn compare_request_markup(source: &str, marker: &str) {
    let temp = tempfile::tempdir().unwrap();
    let options = request_site(&temp, source);
    let render = |server: &request::Server| {
        let page = request::render_interactive(server, "/products/7", LIMITS, |get| {
            Ok(request::Upstream {
                status: 200,
                headers: vec![],
                body: Cursor::new(body(get.url, "Lamp").into_bytes()),
            })
        })
        .unwrap();
        assert_eq!(page.status, 200, "{marker} {:?}", page.refusal);
        page.html
    };
    let expected = render(&request::prepare(&options.app).unwrap());
    let built = request::build_public(&options, None, &[]);
    assert_eq!(built.exit_code, 0, "{marker} {:?}", built.findings);
    assert!(
        expected.contains(marker)
            || built.artifacts.iter().any(|a| {
                a.path.ends_with(".js") && fs::read_to_string(&a.path).unwrap().contains(marker)
            }),
        "{marker}"
    );
    let private = &built.result["request_server"];
    let server = request::load_public(
        &options.out,
        Path::new(private["path"].as_str().unwrap()),
        private["sha256"].as_str().unwrap(),
        &[],
    )
    .unwrap();
    assert!(render(&server) == expected, "{marker}");
}

#[test]
fn request_markup_preserves_motion() {
    for (view, marker) in [
        (
            r#"button "Try" press=again -exact-layout-transition="200ms ease""#,
            "data-exact-move=\"0\"",
        ),
        (
            r#"button "Try" press=again transition="opacity 300ms linear""#,
            "transition:opacity",
        ),
        (
            r#"button "Try" press=again animation="fade 1s linear both""#,
            "animation:",
        ),
        (
            r#"button "Try" press=again -exact-exit-animation="fade 2s""#,
            "exitCopies",
        ),
        (
            r#"dialog id="confirm" aria-label="Leave" -exact-exit-animation="fade 2s":
          text "Leaving""#,
            "data-exact-exit=\"0\"",
        ),
        (
            r#"button "Try" press=again id="card" -exact-layout-transition="200ms ease""#,
            "id=\"card\"",
        ),
        (
            r#"view gesture="swipe(right)" swiperight=again height=40 width=200"#,
            "exact-motion.",
        ),
        (
            r#"column timeline-scope="--feed":
          scroll height=100 scroll-timeline-name="--feed":
            view height=400
          view animation="fade 1s linear both" animation-timeline="--feed" animation-range="0% 50%" width=10 height=10"#,
            "animation-timeline:--feed",
        ),
        (
            r#"if item.name == "Lamp":
          button "Try" press=again -exact-layout-transition="200ms ease""#,
            "data-exact-move=\"0\"",
        ),
    ] {
        let mut source = FIXTURE.replace(
            "        SaveButton()",
            &format!("        {view}\n        SaveButton()"),
        );
        if view.contains("fade") {
            source = format!("keyframes fade:\n  from opacity=1\n  to opacity=0\n{source}");
        }
        compare_request_markup(&source, marker);
    }
}

#[test]
fn request_markup_keeps_the_keys_selected_for_its_document() {
    let source = FIXTURE.replace(
        "        SaveButton()",
        r#"        row role="toolbar":
          button "One"
          button "Two"
        SaveButton()"#,
    );
    compare_request_markup(&source, "data-exact-arrows");
}

#[test]
fn loading_checks_each_request_document_before_serving_any() {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    use sha2::{Digest, Sha256};
    let temp = tempfile::tempdir().unwrap();
    let source = FIXTURE
        .replace("render=build", "render=request")
        .replace("render=request\n", "render=request\n    saved \"/saved\" render=request:\n      when allowed else redirect shop\n")
        .replace("  action again", "  state allowed = true persist\n  action again");
    let site = request_site(&temp, &source);
    let manifest = site.app.join("app.json");
    let mut settings: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    settings["web_entries"] = json!(["/products/7"]);
    fs::write(manifest, settings.to_string()).unwrap();
    let built = request::build_public(&site, None, &[]);
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    let private = Path::new(built.result["request_server"]["path"].as_str().unwrap());
    let archive: serde_json::Value = serde_json::from_slice(&fs::read(private).unwrap()).unwrap();
    let check = |edited: &serde_json::Value| {
        let bytes = edited.to_string();
        fs::write(private, &bytes).unwrap();
        let pin = format!("{:x}", Sha256::digest(bytes));
        request::load_public(&site.out, private, &pin, &[])
    };
    fs::create_dir(site.out.join("empty")).unwrap();
    check(&archive).unwrap();
    let mut edited = archive.clone();
    let bytes = STANDARD.decode(edited["plan"].as_str().unwrap()).unwrap();
    let mut plan = exact_plan::Plan::decode(&bytes).unwrap();
    for route in &mut plan.routes {
        route.render = exact_plan::RenderPolicy::Build;
    }
    edited["plan"] = json!(STANDARD.encode(plan.encode()));
    let why = check(&edited).err().expect("missing request route");
    assert!(why.contains("render=request"), "{why}");

    // A valid file digest alone cannot establish that the plan projects the same markup.
    for name in ["routes/1.html", "head/3.html", "saved/index.html"] {
        let path = site.out.join(name);
        let old = fs::read_to_string(&path).unwrap();
        let changed = old.replacen("<main", "<main hidden", 1);
        assert_ne!(old, changed);
        fs::write(&path, &changed).unwrap();
        let mut edited = archive.clone();
        edited["files"][name] = json!(format!("{:x}", Sha256::digest(&changed)));
        let why = check(&edited).err().expect(name);
        fs::write(path, old).unwrap();
        assert!(
            why.contains("published view") && why.contains(name),
            "{name}: {why}"
        );
    }
}

/// The host sends the policy of `index.html` with each request page of a client shell.
#[test]
fn a_request_page_of_a_client_shell_has_the_guard_script_of_the_shell() {
    let temp = tempfile::tempdir().unwrap();
    let options = request_site(&temp, &client(&guard(FIXTURE)));
    let manifest = options.app.join("app.json");
    let mut settings: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    settings["web_routes"] = json!({"client_shell": true});
    settings["web_entries"] = json!(["/products/7"]);
    fs::write(manifest, settings.to_string()).unwrap();
    let built = request::build_public(&options, None, &[]);
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    let private = &built.result["request_server"];
    let server = request::load_public(
        &options.out,
        Path::new(private["path"].as_str().unwrap()),
        private["sha256"].as_str().unwrap(),
        &[],
    )
    .unwrap();
    let page = request::render_interactive(&server, "/products/7", LIMITS, |get| {
        let text = match get.url.contains("/access/") {
            true => r#"{"open":true}"#.to_owned(),
            false => body(get.url, "Lamp"),
        };
        Ok(request::Upstream {
            status: 200,
            headers: vec![],
            body: Cursor::new(text.into_bytes()),
        })
    })
    .unwrap();
    assert_eq!(page.status, 200, "{:?}", page.refusal);
    let (_, script) = page.html.split_once("<script data-exact-at=").unwrap();
    let script = script.split_once('>').unwrap().1;
    let script = format!(
        "<script>{}</script>",
        script.split_once("</script>").unwrap().0
    );
    let published = |file: &str| fs::read_to_string(options.out.join(file)).unwrap();
    assert!(published("index.html").contains(&script), "{script}");
    assert!(!published("head/1.html").contains(&script));
}
