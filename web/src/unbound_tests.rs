//! Every name in a published script is declared there, or is one that the browser has.
//! `publish` runs `check` in this crate's tests, so it reads every app that they build.
use std::collections::{BTreeMap, BTreeSet};

/// What a page, a worker or the language has. Add a name here when a script needs another one.
const BROWSER: &str =
    "AbortController AbortSignal Animation Array ArrayBuffer BigInt BigUint64Array Blob Boolean \
    BroadcastChannel CSS CSSAnimation CSSStyleSheet Comment CustomEvent DOMException DataView Date DecompressionStream Element Error \
    ErrorEvent Event EventTarget File Float32Array Float64Array FontFace Function HTMLAnchorElement HTMLDialogElement HTMLElement \
    HTMLImageElement HTMLVideoElement Headers IDBKeyRange Image Infinity InputEvent Int32Array Int8Array \
    IntersectionObserver Intl JSON KeyframeEffect Map Math MediaMetadata \
    MessageChannel MessageEvent MouseEvent MutationObserver NaN Node Number Object \
    OffscreenCanvas Promise Proxy RangeError ReadableStream Reflect RegExp Request ResizeObserver \
    Response Set ShadowRoot String Symbol TextDecoder TextEncoder TypeError URL URLSearchParams \
    Uint16Array Uint32Array Uint8Array Uint8ClampedArray WeakMap WeakSet WebAssembly WebSocket \
    WheelEvent Worker WritableStream XMLHttpRequest \
    addEventListener arguments atob btoa caches cancelAnimationFrame clearInterval clearTimeout \
    clients console createImageBitmap crypto customElements decodeURIComponent devicePixelRatio document \
    encodeURIComponent eval fetch getComputedStyle getSelection globalThis history indexedDB innerHeight \
    innerWidth isFinite isNaN localStorage location matchMedia navigation navigator onmessage \
    parseFloat parseInt performance postMessage queueMicrotask registration removeEventListener \
    requestAnimationFrame scheduler screen scrollTo scrollX scrollY self sessionStorage setInterval \
    setTimeout structuredClone undefined unescape window";
/// Functions and tables of the runtime that a page can leave out, although a function that nothing
/// calls or a branch that its rows never take still names them. An expression of the app names none.
const RUNTIME: &str =
    "attachEvent cacheEqual clockDelay complete deriveCache forced heightSpringConfig \
    hostAdoptionAgrees hostStyleOwner mediaErrorCode regionLoaded regionModule scopeCovered send";

/// The inline scripts of a document that the browser runs, and whether each is a module.
fn inline(html: &str) -> Vec<(&str, bool)> {
    let mut scripts = vec![];
    for (open, _) in html.match_indices("<script") {
        let Some((tag, rest)) = html[open..].split_once('>') else {
            continue;
        };
        let module = tag.contains("type=\"module\"");
        if (module || !tag.contains("type=")) && !tag.contains("src=") {
            scripts.push((rest.split("</script>").next().unwrap(), module));
        }
    }
    scripts
}

/// The names that `script` reads without a declaration or a `typeof` test, and those that it
/// declares outside a function.
fn names(script: &str, module: bool) -> [BTreeSet<String>; 2] {
    let allocator = oxc_allocator::Allocator::default();
    let kind = if module {
        oxc_span::SourceType::mjs()
    } else {
        oxc_span::SourceType::cjs()
    };
    let parsed = oxc_parser::Parser::new(&allocator, script, kind).parse();
    assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
    let built = oxc_semantic::SemanticBuilder::new()
        .with_build_nodes(true)
        .build(&parsed.program);
    let (scoping, nodes) = (built.semantic.scoping(), built.semantic.nodes());
    let tested = |id| match nodes.parent_kind(scoping.get_reference(id).node_id()) {
        oxc_ast::AstKind::UnaryExpression(test) => test.operator.is_typeof(),
        _ => false,
    };
    let free = scoping.root_unresolved_references().iter();
    let free = free.filter(|(_, refs)| !refs.iter().any(|&id| tested(id)));
    let own = scoping.get_bindings(scoping.root_scope_id()).keys();
    [
        free.map(|(name, _)| name.as_str().to_owned()).collect(),
        own.map(|name| name.as_str().to_owned()).collect(),
    ]
}

/// Classic scripts of one publication share the names they declare outside a function, while each
/// ES module keeps its own top-level bindings private to itself.
fn unbound(files: &BTreeMap<String, Vec<u8>>) -> BTreeMap<String, String> {
    let (mut free, mut classic_own) = (BTreeMap::new(), BTreeSet::new());
    for (file, bytes) in files {
        let Ok(text) = std::str::from_utf8(bytes) else {
            continue;
        };
        let scripts = match file.rsplit_once('.') {
            Some((_, "html")) => inline(text),
            Some((_, "js" | "mjs")) => vec![(text, true)],
            _ => continue,
        };
        for (script, module) in scripts {
            let [reads, declares] = names(script, module);
            free.extend(reads.into_iter().map(|name| (name, file.clone())));
            if !module {
                classic_own.extend(declares);
            }
        }
    }
    let mut known: BTreeSet<_> = BROWSER.split(' ').chain(RUNTIME.split(' ')).collect();
    known.extend(classic_own.iter().map(String::as_str));
    free.retain(|name, _| !known.contains(name.as_str()));
    free
}

pub(crate) fn check(files: &BTreeMap<String, Vec<u8>>) {
    let unbound = unbound(files);
    assert!(
        unbound.is_empty(),
        "A script reads undeclared names: {unbound:?}"
    );
}

#[test]
fn seeded_a_name_that_no_script_declares_is_refused() {
    let page = |script: &str| {
        let html = format!(
            "<script type=\"application/json\">[v]</script><script>const shared=1;</script><script>{script}</script>"
        );
        let module = b"var require = 1; export const modulePrivate = 2;".to_vec();
        let files = [
            ("index.html", html.into_bytes()),
            ("assets/app-imports.mjs", module),
        ];
        unbound(&files.map(|(name, text)| (name.to_owned(), text)).into())
    };
    let handler =
        "const then=(k,[items])=>{const v=items[0];return [shared,v[0],typeof k,document]};";
    assert_eq!(page(handler), BTreeMap::new());
    let refused = page(&handler.replace("const v=items[0];", ""));
    assert_eq!(refused, [("v".to_owned(), "index.html".to_owned())].into());
    // A module's top-level `var require` or `const modulePrivate` must not satisfy another script.
    let leaked_require = page("const x = require;");
    assert_eq!(
        leaked_require,
        [("require".to_owned(), "index.html".to_owned())].into()
    );
    let leaked_const = page("const x = modulePrivate;");
    assert_eq!(
        leaked_const,
        [("modulePrivate".to_owned(), "index.html".to_owned())].into()
    );
}

/// Actions, replies, failures and views that read items, in arms inside each other.
const BOARD: &str = r#"type Item = { id: string, start: number, end: number }
type Reply = { ok: bool, note: string }

api notes:
  url "https://api.example.com"
  source save(id: string, at: number) -> Reply:
    post "/save"
    body json

component Leaf(id: string, at: number, onDone: action(string)):
  state seen = ""
  derive key = `${id}:${at}`
  mutation kept as shape Reply
    then landed
    on failed(e):
      seen = `${key}:${at}:${e.code}`
  action keep:
    send kept = notes.save(id, at)
  action landed:
    seen = `${key}/${kept?.note ?? ""}`
    onDone(key)
  view:
    row:
      button press=keep:
        text "Keep"
      if seen != "":
        text `${seen} ${key}`

component Child(item: Item, trimStart: number, trimEnd: number, onDone: action(string)):
  state lastKey = ""
  derive currentKey = `${item.id}:${trimStart}:${trimEnd}`
  mutation check as shape Reply then checked
  mutation many as shape Reply parallel then landed
  action run:
    send check = notes.save(item.id, trimStart)
    send many = notes.save(item.id, trimEnd)
  action checked:
    lastKey = `${currentKey} ${item.start}`
  action landed(reply: Reply):
    lastKey = `${reply.note} ${currentKey} ${trimEnd}`
  view:
    column:
      button press=run:
        text "Check"
      if lastKey == currentKey:
        text lastKey
        for n in [trimStart, trimEnd] key=n:
          Leaf(id=currentKey, at=n + item.end, onDone=onDone)

component Board:
  state item: Item? = some(Item(id="a", start=1, end=10))
  state rows: Item[] = [Item(id="b", start=2, end=20)]
  state open = true
  state done = ""
  action finish(key: string):
    done = key
  view:
    column:
      text done
      match item:
        some(it):
          Child(item=it, trimStart=it.start, trimEnd=it.end, onDone=finish)
          for r in rows key=r.id:
            if open && r.start > it.start:
              Child(item=r, trimStart=it.start, trimEnd=r.end, onDone=finish)
              button press=finish(`${r.id}${it.id}`):
                text r.id
        none:
          text "empty"
      for r in rows key=r.id:
        Leaf(id=r.id, at=r.end, onDone=finish)
"#;
/// Timers are not allowed in the arms of `Board`.
const PAGE: &str = r#"type Pair = { id: string, at: number }
component App:
  state pairs: Pair[] = [Pair(id="a", at=2)]
  view:
    column:
      Board()
      for p in pairs key=p.id:
        Clock(id=p.id, at=p.at)
component Clock(id: string, at: number):
  state ticks = 0
  state last = ""
  derive key = `${id}:${at}`
  task beat when at > 0 key=key:
    every(1000, tick)
  task changed key=key:
    change(note)
  task later when ticks < 3 key=id:
    after(at * 10, note)
  action tick:
    ticks = ticks + at
    last = key
  action note:
    last = `${key}!`
  view:
    text `${last} ${ticks}`

"#;
const ROUTES: &str = r#"routes nav:
  home "/" Home render=build
  board "/board/:id" Board render=request
  notfound render=build
component App:
  view:
    column:
      outlet
component Home:
  view:
    link(href=path("board", "a")):
      text "Open"
"#;

#[test]
fn bodies_declare_the_items_they_read() {
    let manifest = r#"{"name":"Test","app":{"id":"dev.exact.test","name":"Test"}}"#;
    for app in [PAGE, ROUTES] {
        for development in [false, true] {
            let source = format!("{app}{BOARD}");
            let (_dir, built) = crate::tests::build_app(manifest, &source, development);
            assert_eq!(built.exit_code, 0, "{:?}", built.findings);
        }
    }
}

/// A list whose rows hold an element builds a row when the row comes into view.
const LIST: &str = r#"component App:
  state open = true
  state rows: string[] = ["a", "b", "c", "d"]
  action add:
    rows = rows.concat([`${rows.length}`])
  view:
    column:
      button press=add:
        text "Add"
      list listStyle="none" virtualized=true height=96 width=120:
        for row in rows key=row:
          view height=24:
            ROW
"#;

#[test]
fn seeded_a_list_helper_without_its_definition_is_refused() {
    let manifest = r#"{"name":"Test","app":{"id":"dev.exact.test","name":"Test"}}"#;
    let row = LIST.replace("ROW", "text row");
    let flat = LIST.replace(
        "          view height=24:\n            ROW",
        "          text row height=24",
    );
    let both = ["windowItemKey", "windowResolve"];
    for (source, development, helpers) in [
        (&row, true, &both[..]),
        (&row, false, &both),
        (&flat, true, &both[..1]),
        (&flat, false, &both[..1]),
    ] {
        let (dir, built) = crate::tests::build_app(manifest, source, development);
        assert_eq!(built.exit_code, 0, "{:?}", built.findings);
        let page = std::fs::read_to_string(dir.path().join("out/index.html")).unwrap();
        let read = |page: String| unbound(&[("index.html".to_owned(), page.into_bytes())].into());
        assert_eq!(read(page.clone()), BTreeMap::new());
        for helper in both {
            let used = helpers.contains(&helper);
            assert_eq!(
                page.contains(helper),
                used,
                "{helper} {development} {source}"
            );
            if used {
                let absent = page.replace(&format!("function {helper}("), "function absent(");
                assert_eq!(read(absent).keys().collect::<Vec<_>>(), [helper]);
            }
        }
    }
}
