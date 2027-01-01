use exact_static_web::{build, Build};
use serde_json::json;
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

const APP: &str = r#"type Order = {
  id: string,
}
type Stock = {
  left: number,
}
api shop:
  url "https://shop.example"
  source buy(item: string) -> Order:
    post "/orders"
    header "Idempotency-Key" "{operation}"
    body json
  source close() -> Order?:
    post "/orders/{operation}/close"
  source stock(operation: string) -> Stock:
    get "/stock/{operation}"
    header "Item" "{operation}"
component App:
  resource stock = shop.stock("available") as shape Stock else empty(left=0)
  state message = ""
  mutation bought as shape Order
    keep 5m
    closes shop.close within 30d
    refreshes stock
    then thanks
    on failed(e):
      message = e.code
  action thanks:
    message = "done"
  action buy:
    send bought = shop.buy("ticket")
  action forget:
    bought = none
  view:
    column:
      button "Buy" press=buy testId="buy"
      button "Forget" press=forget testId="forget"
      text message testId="message"
      text pending(bought) ? "pending" : "idle" testId="pending"
      text operation(bought)?.id ?? "" testId="id"
      text operation(bought)?.state ?? "" testId="phase"
      text bought?.id ?? "" testId="answer"
      text stock.left testId="stock"
"#;

const ACCOUNT: &str = r#"type Account = {
  state: string,
  subject: string,
  error: string,
}
type AuthOutcome = {
  ok: bool,
  code: string,
  message: string,
  retryable: bool,
}
"#;
const LOGIN: &str = r#"  resource account = exactAccount() as shape Account
  mutation signing as shape AuthOutcome
  mutation leaving as shape AuthOutcome
  action signIn:
    send signing = exactSignIn()
  action signOut:
    send leaving = exactSignOut()
"#;

fn totals(result: &exact_op::Envelope, out: &Path) -> [u64; 2] {
    let files = result.result["files"].as_array().unwrap();
    let mut delivered = BTreeSet::from(["index.html".to_string()]);
    loop {
        let text = delivered
            .iter()
            .map(|name| fs::read_to_string(out.join(name)).unwrap_or_default())
            .collect::<String>();
        let before = delivered.len();
        for file in files {
            let name = file["file"].as_str().unwrap();
            if name.ends_with(".js")
                && text.contains(Path::new(name).file_name().unwrap().to_str().unwrap())
            {
                delivered.insert(name.to_string());
            }
        }
        if delivered.len() == before {
            break;
        }
    }
    ["raw", "brotli"].map(|key| {
        files
            .iter()
            .filter(|file| delivered.contains(file["file"].as_str().unwrap()))
            .map(|f| f[key].as_u64().unwrap())
            .sum()
    })
}

#[test]
fn publishes_kept_mutations() {
    let temp = tempfile::tempdir().unwrap();
    let output = std::env::var_os("EXACT_KEPT_OUT").map(PathBuf::from);
    let origin = std::env::var("EXACT_KEPT_ORIGIN").unwrap_or("https://shop.example".into());
    for development in [false, true] {
        for routed in [false, true] {
            let mut plain = [0; 2];
            let name = format!(
                "{}-{}",
                if development { "dev" } else { "release" },
                if routed { "routed" } else { "page" }
            );
            for mode in [
                "plain",
                "kept",
                "auth",
                "queue",
                "lost",
                "bare",
                "pointer",
                "visit",
                "type",
                "pkce",
                "owners",
                "ownerturn",
                "unconfirmed",
                "deferred",
                "order",
                "orderqueue",
                "states",
                "cache",
                "thenonly",
                "failedonly",
                "reject",
                "badthen",
                "large",
                "viewport",
                "redirect",
            ] {
                if matches!(mode, "visit" | "deferred" | "redirect") && !routed {
                    continue;
                }
                let name = if mode == "kept" {
                    name.clone()
                } else {
                    format!("{name}-{mode}")
                };
                let app = temp.path().join(&name);
                fs::create_dir_all(&app).unwrap();
                let mut manifest = if matches!(
                    mode,
                    "auth" | "pkce" | "unconfirmed" | "thenonly" | "failedonly"
                ) {
                    serde_json::from_str(include_str!("auth-cookie/app.json")).unwrap()
                } else {
                    json!({"name":"Tickets"})
                };
                if mode == "pkce" {
                    manifest["auth"]["issuer"] = json!(origin);
                    manifest["auth"]["authorizationEndpoint"] =
                        json!(format!("{origin}/oauth/authorize"));
                    manifest["auth"]["tokenEndpoint"] = json!(format!("{origin}/oauth/token"));
                    manifest["auth"]["userInfoEndpoint"] =
                        json!(format!("{origin}/oauth/userinfo"));
                    manifest["auth"]["web"] =
                        json!({"kind":"oauth2-pkce","origin":origin,"clientId":"browser"});
                }
                manifest["app"] = json!({"id":"test.kept", "name":"Tickets"});
                fs::write(app.join("app.json"), manifest.to_string()).unwrap();
                let routes = if mode == "deferred" {
                    "routes nav:\n  home \"/\" render=build\n  other \"/other/one\" render=build\n  away \"/away\" render=build\n"
                } else if mode == "redirect" {
                    "routes nav:\n  home \"/\" render=build\n  other \"/other/:id\" render=request\n    when allowed else redirect home\n"
                } else if routed {
                    "routes nav:\n  home \"/\" render=build\n  other \"/other/:id\" render=request\n"
                } else {
                    ""
                };
                let source = APP.replace("https://shop.example", &origin);
                let source = if routed {
                    source.replace("    column:\n", "    column:\n      text top(nav).url testId=\"url\"\n      link \"Other\" href=path(\"other\", \"one\") testId=\"other\"\n")
                } else {
                    source
                };
                let source = if mode == "thenonly" {
                    source.replace("    on failed(e):\n      message = e.code\n", "")
                } else if mode == "failedonly" {
                    source.replace("    then thanks\n", "")
                } else {
                    source
                };
                let source = if matches!(mode, "viewport" | "redirect") {
                    format!("type Window = {{ width: number }}\n{}", source.replace("  state message", "  resource viewport = exactViewport() as shape Window\n  state message").replace("      text message", "      text viewport.width testId=\"width\"\n      text message"))
                } else {
                    source
                };
                let source = match mode {
                "plain" => source.replace("    keep 5m\n    closes shop.close within 30d\n", "")
                    .replace("{operation}", "plain")
                    .replace("      text operation(bought)?.id ?? \"\" testId=\"id\"\n", "")
                    .replace("      text operation(bought)?.state ?? \"\" testId=\"phase\"\n", ""),
                "redirect" => source.replace("  action thanks:", "  state allowed = true\n  action redirectHome:\n    allowed = false\n  action follow(url: string):\n    message = url\n    nav = go(nav, url)\n  action thanks:").replace("    column:\n", "    column navigationKey=top(nav).id navigate=follow:\n      button \"Redirect\" press=redirectHome testId=\"redirect-home\"\n"),
                "large" => source.replace("shop.buy(\"ticket\")", &format!("shop.buy({:?})", "x".repeat(262145))),
                "reject" | "badthen" => source.replace("  action thanks:", &format!("  derive witness = {} ? 1 / 0 : 1\n  action thanks:", if mode == "reject" { "(bought?.id ?? \"\") == \"receipt\"" } else { "message == \"done\"" }))
                    .replace("      text stock.left", "      text witness testId=\"witness\"\n      text stock.left"),
                "cache" => format!("{}\ncomponent Badge:\n  state count = 0\n  action add:\n    count = count + 1\n  view:\n    button `Badge ${{count}}` press=add\ncomponent Local:\n  state count = 0\n  action add:\n    count = count + 1\n  view:\n    button `Local ${{count}}` press=add appearance=\"auto\"\n", source.replace("      text stock.left", "      Badge()\n      Badge()\n      Badge()\n      Badge()\n      if stock.left > 0:\n        Local()\n      text stock.left")),
                "states" => source.replace("      text stock.left", r#"      text (match operation(bought) { case none => "none", case some(op) => match op.state { case "waiting" => "waiting", case "sending" => "sending", case "checking" => "checking", case "closing" => "closing", case "lost" => "lost" } }) testId="matched"
      text stock.left"#),
                "ownerturn" => source.replace("  state message", "  state who = \"one\"\n  state message")
                    .replace("keep 5m", "keep 5m for who")
                    .replace("    send bought = shop.buy(\"ticket\")", "    send bought = shop.buy(\"ticket\")\n    who = \"two\"")
                    .replace("  action forget:", "  action returnOwner:\n    who = \"one\"\n  action forget:")
                    .replace("      text stock.left", "      text who testId=\"who\"\n      button \"Return\" press=returnOwner testId=\"return\"\n      text stock.left"),
                "unconfirmed" => format!("{ACCOUNT}{}", source.replace("component App:\n", &format!("component App:\n{LOGIN}"))
                    .replace("keep 5m", "keep 5m for account.subject")
                    .replace("  state message", "  state cart = \"full\"\n  state message")
                    .replace("    on failed(e):\n      message = e.code\n", "")
                    .replace("    send bought = shop.buy(\"ticket\")", "    send bought = shop.buy(\"ticket\")\n    cart = \"\"")
                    .replace("      text stock.left", "      text cart testId=\"cart\"\n      text stock.left")),
                "deferred" => source.replace("      text stock.left", "      link \"Elsewhere\" href=path(\"away\") testId=\"elsewhere\"\n      link \"Home\" href=path(\"home\") testId=\"home\"\n      text stock.left").replace("path(\"other\", \"one\")", "path(\"other\")").replace("    message = \"done\"", "    nav = push(nav, \"/other/one\")\n    message = \"done\"")
                    .replace("      text stock.left", &format!("      for visit in stack(nav) key=visit.id:\n        if visit.name == \"other\":\n          column navigationKey=visit.id:\n            text \"arrived\" testId=\"detail\"\n{}      text stock.left", (0..80).map(|i| format!("            text `Detail {i} ${{message}}`\n")).collect::<String>())),
                "order" | "orderqueue" => source.replace("as shape Order\n", if mode == "orderqueue" { "as shape Order queue\n" } else { "as shape Order\n" })
                    .replace("  action forget:", "  action replace:\n    bought = none\n    send bought = shop.buy(\"next\")\n  action discard:\n    send bought = shop.buy(\"discard\")\n    bought = none\n  action forget:")
                    .replace("      text stock.left", "      button \"Replace\" press=replace testId=\"replace\"\n      button \"Discard\" press=discard testId=\"discard\"\n      text stock.left"),
                "owners" => source.replace("keep 5m", "keep 5m for \"one\"")
                    .replace("  action thanks:", "  mutation second as shape Order keep 5m for \"two\"\n  action buySecond:\n    send second = shop.buy(\"other\")\n  action thanks:")
                    .replace("      text stock.left", "      button \"Second\" press=buySecond testId=\"second\"\n      text second?.id ?? \"\" testId=\"second-answer\"\n      text pending(second) ? \"pending\" : \"idle\" testId=\"second-pending\"\n      text stock.left"),
                "type" => source.replacen("type Order = {\n", "type Order = {\n  changed: string,\n", 1),
                "queue" => source.replace("as shape Order\n", "as shape Order queue\n"),
                "lost" => source.replace("keep 5m", "keep 1s").replace("    closes shop.close within 30d\n", ""),
                "bare" => source.replace("  resource stock = shop.stock(\"available\") as shape Stock else empty(left=0)\n", "")
                    .replace("    refreshes stock\n", "")
                    .replace("      text stock.left testId=\"stock\"\n", ""),
                "pointer" => source.replace("keep 5m", "keep 1s")
                    .replace("    post \"/orders\"\n", "    post \"/orders\"\n    pointer \"/reply\"\n")
                    .replace("    post \"/orders/{operation}/close\"\n", "    post \"/orders/{operation}/close\"\n    pointer \"/reply\"\n"),
                "visit" => format!("{}\ncomponent Draft:\n  state draft = \"\"\n  view:\n    input bind=draft aria-label=\"Draft\" testId=\"draft\"\n", source.replace("      text stock.left testId=\"stock\"\n", "      text stock.left testId=\"stock\"\n      for visit in stack(nav) key=visit.id:\n        column navigationKey=visit.id:\n          Draft()\n")),
                "auth" | "pkce" | "thenonly" | "failedonly" => format!("{ACCOUNT}{}", source.replace("component App:\n", &format!("component App:\n{LOGIN}"))
                    .replace("keep 5m", "keep 5m for account.subject")
                    .replace("      button \"Buy\"", "      text account.subject testId=\"subject\"\n      button \"Sign in\" press=signIn testId=\"sign-in\"\n      button \"Sign out\" press=signOut testId=\"sign-out\"\n      button \"Buy\"")),
                _ => source,
            };
                fs::write(app.join("app.contract"), format!("{routes}{source}")).unwrap();
                let out = output
                    .as_ref()
                    .unwrap_or(&temp.path().join("out"))
                    .join(&name);
                let result = build(&Build {
                    app,
                    out: out.clone(),
                    development,
                    fragment: None,
                });
                assert_eq!(result.exit_code, 0, "{name}: {:?}", result.findings);
                assert!(
                    fs::read_to_string(out.join("index.html"))
                        .unwrap()
                        .contains("Buy"),
                    "{name}"
                );
                let bytes = totals(&result, &out);
                println!("{name}: raw={} brotli={}", bytes[0], bytes[1]);
                if mode == "plain" {
                    plain = bytes;
                }
                if mode == "kept" {
                    println!(
                        "{name} added: raw={} brotli={}",
                        bytes[0] as i64 - plain[0] as i64,
                        bytes[1] as i64 - plain[1] as i64
                    );
                }
            }
        }
    }
}

#[test]
fn builds_kept_runtime_forms() {
    let temp = tempfile::tempdir().unwrap();
    for bits in 0..32 {
        let (login, routed, live, keys, development) = (
            bits & 1 != 0,
            bits & 2 != 0,
            bits & 4 != 0,
            bits & 8 != 0,
            bits & 16 != 0,
        );
        let app = temp.path().join(format!("app-{bits}"));
        fs::create_dir_all(&app).unwrap();
        let manifest = if login {
            include_str!("auth-cookie/app.json")
        } else {
            r#"{"name":"Tickets"}"#
        };
        let mut manifest: serde_json::Value = serde_json::from_str(manifest).unwrap();
        manifest["app"] = json!({"id":"test.kept", "name":"Tickets"});
        fs::write(app.join("app.json"), manifest.to_string()).unwrap();
        let mut source = APP.to_owned();
        if login {
            source = format!(
                "{ACCOUNT}{}",
                source.replace("component App:\n", &format!("component App:\n{LOGIN}"))
            )
            .replace("keep 5m", "keep 5m for account.subject");
        }
        if routed {
            source = format!("routes nav:\n  home \"/\"\n  other \"/other/:id\"\n{source}");
        }
        if live {
            source = source.replace(
                "    get \"/stock/{operation}\"",
                "    post \"/stock/{operation}\"\n    readonly\n    live",
            );
        }
        if keys {
            source = source.replace("  source close()", "  source keyed(item: string) -> Order:\n    post \"/keyed\"\n    body json\n  source close()").replace("  action buy:", "  mutation keyed as shape Order parallel\n  action keyedBuy:\n    send keyed = shop.keyed(\"other\") key=\"other\"\n  action buy:").replace("      button \"Buy\"", "      button \"Keyed\" press=keyedBuy\n      button \"Buy\"");
        }
        fs::write(app.join("app.contract"), source).unwrap();
        let result = build(&Build {
            app,
            out: temp.path().join(format!("out-{bits}")),
            development,
            fragment: None,
        });
        assert_eq!(
            result.exit_code, 0,
            "login={login} routed={routed} live={live} keys={keys} development={development}: {:?}",
            result.findings
        );
    }
}
