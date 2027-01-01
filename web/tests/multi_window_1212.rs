//! End-to-end Web publication, P9 zero-cost, cross-tab auth-fence, foldable CSS,
//! `openWindow`, `<a target rel>`, and embedded history-mode checks for `LLP 1212.000`.

use exact_static_web::route_embed::{embed_adapter, light_scope_css, shadow_css, HistoryMode};
use std::path::PathBuf;

fn build_site(name: &str, src: &str) -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    std::fs::copy(
        root.join("apps/hello/app.json"),
        dir.path().join("app.json"),
    )
    .expect("copy app.json");
    std::fs::write(dir.path().join("app.contract"), src).expect("write contract");
    let out = dir.path().join("dist");
    let env = exact_static_web::build(&exact_static_web::Build {
        app: dir.path().to_path_buf(),
        out: out.clone(),
        development: false,
        fragment: None,
    });
    assert_eq!(
        env.exit_code, 0,
        "build failed for {name}: {:?}",
        env.findings
    );
    let mut combined = String::new();
    for entry in std::fs::read_dir(&out).expect("read dist") {
        let path = entry.unwrap().path();
        if path.is_file() {
            if let Ok(text) = std::fs::read_to_string(&path) {
                combined.push_str(&text);
                combined.push('\n');
            }
        }
    }
    (dir, combined)
}

#[test]
fn target_rel_attributes_and_open_window_with_opaque_hash_and_p9_zero_cost() {
    let with_window = r#"
routes nav
  notes "/" NotesList
    note "/notes/:id: uint" ?edit: bool = false & rev: string = "" identity NoteDetail window=reuse
  settings "/settings" Settings window=single
  notfound NotFound

component App
  action goNote
    nav = open(nav, path("note", 7))
  action popOut
    openWindow(path("note", 7))
  action popSettings
    openWindow(path("settings"))
  provide
    goNote = goNote
    popOut = popOut
    popSettings = popSettings
  view
    main navigationKey=`${top(nav).id}`
      outlet

component NotesList
  inject
    goNote: action
    popOut: action
    popSettings: action
  view
    column
      link href="/notes/7" target="_blank" rel="noopener noreferrer"
        text "Open Tab"
      button press=goNote
        text "Go Note"
      button press=popOut
        text "Pop Out"
      button press=popSettings
        text "Pop Settings"

component Settings
  view
    text "Settings"

component NoteDetail
  props
    id: number
  view
    text `Note ${id}`

component NotFound
  props
    url: string
  view
    text url
"#;
    let (_d1, out1) = build_site("open-window-app", with_window);
    assert!(out1.contains("target=\"_blank\"") || out1.contains("target:'_blank'"));
    assert!(
        out1.contains("rel=\"noopener noreferrer\"") || out1.contains("rel:'noopener noreferrer'")
    );
    assert!(out1.contains("function routeOpenWindow("));
    assert!(out1.contains("function routeWinHash("));
    assert!(out1.contains("'exact_'+h.toString(16).padStart(16,'0')"));
    assert!(out1.contains("BroadcastChannel('exact:win:"));
    assert!(!out1.contains("BroadcastChannel('exact:win:'+scopeKey)"));
    assert!(!out1.contains("globalThis.navigation="));

    // LLP 1212.002 D3: `target="_blank"` auto-merges `rel="noopener"`, and declarative
    // `link window="reuse"` emits `target="_blank" rel="noopener" data-route-window="reuse"`
    // and activates `routeOpenWindow` click interception even with zero imperative `openWindow`.
    let link_window_app = r#"
routes nav
  notes "/" NotesList
    note "/notes/:id: uint" NoteDetail window=reuse
  notfound NotFound

component App
  action goNote
    nav = open(nav, path("note", 7))
  provide
    goNote = goNote
  view
    main navigationKey=`${top(nav).id}`
      outlet

component NotesList
  inject
    goNote: action
  view
    column
      link href="/notes/7" target="_blank"
        text "Blank Auto Noopener"
      link href="/notes/7" target="_blank" rel="nofollow"
        text "Blank Merge Noopener"
      link href="/notes/7" window="reuse"
        text "Declarative Reuse"
      button press=goNote
        text "Go Note"

component NoteDetail
  props
    id: number
  view
    text `Note ${id}`

component NotFound
  props
    url: string
  view
    text url
"#;
    let (_d_lw, out_lw) = build_site("link-window-app", link_window_app);
    assert!(
        out_lw.contains("target=\"_blank\" rel=\"noopener\"")
            || out_lw.contains("target:'_blank',rel:'noopener'"),
        "target=_blank must auto-emit rel=noopener"
    );
    assert!(
        out_lw.contains("rel=\"nofollow noopener\"")
            || out_lw.contains("rel:\"nofollow noopener\""),
        "target=_blank with rel=nofollow must merge noopener"
    );
    assert!(
        out_lw.contains("data-route-window=\"reuse\"")
            || out_lw.contains("'data-route-window':'reuse'"),
        "link window=reuse must emit data-route-window=reuse"
    );
    assert!(out_lw.contains("function routeOpenWindow("));
    assert!(out_lw.contains("n.dataset.routeWindow"));

    // P9: an ordinary routed app without `openWindow` or `split` or `guards`/`reset`
    // emits ZERO bytes for openWindow, split, foldable media, and cross-tab auth-fence.
    let plain_routed = r#"
routes nav
  home "/" Home
    item "/items/:id: uint" Item
  about "/about" About
  redirect "/old" -> home status=301
  notfound NotFound

component App
  state clicks = 0
  action goAbout
    clicks = clicks + 1
    nav = open(nav, "/about")
  provide
    goAbout = goAbout
    clicks = clicks
  view
    main navigationKey=`${top(nav).id}`
      outlet

component Home
  inject
    goAbout: action
    clicks: number
  view
    column
      text `Clicks ${clicks}`
      link href="/about"
        text "About"
      button press=goAbout
        text "Go About"

component Item
  props
    id: number
  view
    text `Item ${id}`

component About
  view
    text "About page"

component NotFound
  props
    url: string
  view
    text url
"#;
    let (_d2, out2) = build_site("plain-routed", plain_routed);
    assert!(!out2.contains("routeOpenWindow"));
    assert!(!out2.contains("routeWinHash"));
    assert!(!out2.contains("routeSplits"));
    assert!(!out2.contains("horizontal-viewport-segments"));
    assert!(!out2.contains("routeAfKey"));
    assert!(!out2.contains("globalThis.navigation="));
}

#[test]
fn fixed_split_selects_only_its_list_and_authored_inertness() {
    let source = include_str!("routes/declared-split.contract");
    let (_, fixed) = build_site("fixed-split", source);
    assert!(fixed.contains("function routeScrollers(skip)"));
    assert!(!fixed.contains("routeSplitPanes"));
    assert!(!fixed.contains("_authoredInert"));
    let locked = source.replace("navigationSplit=280", "navigationSplit=280 inert=true");
    let (_, authored) = build_site("inert-list", &locked);
    assert!(authored.contains("node._authoredInert=row.attrs.inert===''"));
    assert!(authored.contains("next=next||pane._authoredInert===true"));
}

#[test]
fn an_adaptive_list_keeps_focus_when_a_detail_opens() {
    let source = include_str!("routes/declared-split.contract")
        .replace(
            r#"tab home "/" "#,
            r#"tab home "/" split width=280 minWidth=600 "#,
        )
        .replace(
            "navigationSplit=280",
            r#"navigationSplit=(label == "initial" ? "none" : "collapsed")"#,
        );
    let (_, site) = build_site("adaptive-list", &source);
    assert!(site.contains("[data-route-top=false]:not([data-route-list]) *"));
    assert!(!site.contains(":has(~[data-route-split-empty])"));
    let release = "current=new Set(stack.map";
    assert!(
        !site.contains(release),
        "one stack has no other list to release"
    );

    let tabs = r#"
routes nav
  tab one "/" split List width=240 minWidth=600 empty=Nothing
    item "/item" List
  tab two "/two" split List width=240 minWidth=600 empty=Nothing
    thing "/thing" List
  notfound NotFound
component App
  action two
    nav = select(nav, "two")
  view
    main position="relative"
      button "Two" press=two
      outlet
component List
  view
    text "List"
component Nothing
  view
    text "Nothing"
component NotFound
  props
    url: string
  view
    text url
"#;
    let (_, site) = build_site("empty-tabs", tabs);
    assert!(site.contains(release));
    assert!(
        !site.contains("_authoredInert"),
        "a panel's own inertness covers no visit"
    );
    assert!(!site.contains("row.attrs.inert"));
}

#[test]
fn declarative_split_emits_mobile_first_per_minwidth_foldable_rtl_and_empty_placeholder() {
    let split_app = r#"
routes nav
  folders "/" split Folders width=260 minWidth=600 empty=NoFolder
    notes "/folders/:fid: uint" split NotesList width=320 minWidth=960 empty=NoNote
      note "/folders/:fid: uint/notes/:id: uint" NoteDetail
      compose "/folders/:fid: uint/new" modal Compose
  notfound NotFound

component App
  action goNote
    nav = open(nav, path("note", 1, 2))
  provide
    goNote = goNote
  view
    main navigationKey=`${top(nav).id}`
      outlet

component Folders
  inject
    goNote: action
  view
    button press=goNote
      text "Open Note"

component NotesList
  props
    fid: number
  view
    text `Folder ${fid}`

component NoteDetail
  props
    fid: number
    id: number
  view
    text `Note ${fid}/${id}`

component Compose
  view
    text "Compose"

component NoFolder
  view
    text "Pick a folder"

component NoNote
  view
    text "Pick a note"

component NotFound
  props
    url: string
  view
    text url
"#;
    let (_d, out) = build_site("declarative-split", split_app);
    let automatic = split_app.replacen(" minWidth=600", "", 1);
    let (_auto, html) = build_site("automatic-split", &automatic);
    assert!(html.contains("@container exact-split (min-width:600px)"));
    assert!(html.contains("data-route-list=\"260\" data-route-min=\"600\" data-route-col=\"0\""));
    assert!(html.contains("\"folders\":[260,600]"));
    assert!(out.contains("container:exact-split exact-unfolded/inline-size;min-inline-size:0"));
    assert!(out.contains("@container exact-split (min-width:600px)"));
    assert!(out.contains("@container exact-split (min-width:960px)"));
    assert!(!out.contains("@media not"));
    assert!(!out.contains("@media (min-width:600px)"));
    assert!(!out.contains("@media (min-width:960px)"));
    assert!(!out.contains("@media (width<"));
    assert!(out.contains("@media (horizontal-viewport-segments:2)"));
    assert!(out.contains("inset-inline:auto!important"));
    assert!(out.contains("env(viewport-segment-left 0 0)"));
    assert!(out.contains(":dir(rtl) [data-route-list][data-route-top=false]"));
    assert!(out.contains("[data-route-col=\"0\"][data-route-split-fold-hide]"));
    assert!(out.contains("data-route-split-empty"));
    assert!(out.contains("data-route-list=\"260\" data-route-min=\"600\" data-route-col=\"0\""));
    assert!(out.contains("inset-inline-start:var(--exact-detail-offset,580px)!important"));
    let detail = r#"[data-route-list="260"][data-route-min="600"][data-route-top=false]~"#;
    let (css, _) = out.split_once("</style>").unwrap();
    assert_eq!(css.matches(detail).count(), 1, "one rule for the detail");
    assert!(out.contains("ResizeObserver"));
    assert!(!out.contains("typeof innerWidth==='number'?innerWidth"));
    assert!(out.contains("routeSplits="));
    assert!(out.contains("routeFoldMedia=matchMedia('(horizontal-viewport-segments:2)')"));
    assert!(out.contains("routeSplitDeclCommit"));
    assert!(!out.contains("routeSplitOpen"));
    assert!(out.contains(":not([data-route-list])"));
    // P9 (LLP 1212.002 D2): fixed split emits 0 B splitter code.
    assert!(!out.contains("routeSplitSyncRail"));
    assert!(!out.contains("data-route-split-rail"));
    assert!(!out.contains("routeSplitKeyPrefix"));
    assert!(!out.contains("routeSplitRestore"));

    // Opt-in resizable split (`minPane=`/`maxPane=`) emits accessible patch()-safe splitter.
    let resizable_app = split_app.replace(
        "width=260 minWidth=600 empty=NoFolder",
        "width=260 minWidth=600 minPane=180 maxPane=420 empty=NoFolder",
    );
    let (_d_res, out_res) = build_site("resizable-split", &resizable_app);
    assert!(out_res.contains("routeSplitSyncRail"));
    assert!(out_res.contains("routeSplitRestore(node,row.attrs.style);if(row.text"));
    assert!(out_res.contains("routeSplitKeyPrefix='exact:pane:"));
    assert!(out_res.contains("role','separator'"));
    assert!(out_res.contains("setPointerCapture"));
    assert!(out_res.contains("routeSplitRail===undefined"));
    assert!(out_res.contains("[data-route-split-rail]{display:none!important}"));
}

const GUARDED: &str = r#"
routes nav
  home "/" Home
    secret "/secret" Secret
      when signedIn else redirect login
  login "/login" Login
  notfound NotFound

component App
  state signedIn = true
  action signOut
    signedIn = false
    nav = reset(nav, "/login")
  provide
    signOut = signOut
  view
    main navigationKey=`${top(nav).id}`
      outlet

component Home
  inject
    signOut: action
  view
    button press=signOut
      text "Sign Out"

component Secret
  view
    text "Secret"

component Login
  view
    text "Login"

component NotFound
  props
    url: string
  view
    text url
"#;

#[test]
fn cross_tab_auth_fence_emits_structured_storage_broadcast_and_clear_site_data_fail_closed() {
    let (_d, out) = build_site("guarded-auth-fence", GUARDED);
    assert!(out.contains("routeAfKey='exact:af:"));
    assert!(!out.contains("routeAfKey='exact:af:'+scopeKey"));
    assert!(out.contains("routeFenceBump"));
    assert!(out.contains("routeFenceSync"));
    assert!(out.contains("e.key===null"));
    assert!(out.contains("visibilitychange"));
    assert!(out.contains("routeFencePoll()"));
    assert!(out.contains("typeof curRec.authGen!=='string'||curRec.authGen!==routeAuthGen"));

    // W1 (LLP 1212.001 D4): reset(...) without route guards marks the reset, but tells no other tab.
    let unguarded_reset = r#"
routes nav
  home "/" Home
    item "/items/:id: uint" Item
  login "/login" Login
  redirect "/old" -> home status=301
  notfound NotFound

component App
  state count = 0
  action goHome
    count = count + 1
    nav = reset(nav, "/login")
  provide
    goHome = goHome
    count = count
  view
    main navigationKey=`${top(nav).id}`
      outlet

component Home
  inject
    goHome: action
    count: number
  view
    column
      text `Count ${count}`
      link href="/login"
        text "Login"
      button press=goHome
        text "Reset"

component Login
  view
    text "Login"

component Item
  props
    id: number
  view
    text `Item ${id}`

component NotFound
  props
    url: string
  view
    text url
"#;
    let (_d2, out2) = build_site("unguarded-reset", unguarded_reset);
    for part in [
        "BroadcastChannel",
        "visibilitychange",
        "routeTabNonce",
        "routeFenceBusy",
        "routeAfBc",
    ] {
        assert!(!out2.contains(part), "{part}");
    }
    assert!(out2.contains("routeFenceBump"));
    // A turn that is refused takes its mark back.
    assert!(out2.contains("fence:routeFenceNext"));
    // Every document compares its mark, also one whose route never calls `reset`.
    let documents = out2.matches("<!doctype html>").count();
    assert!(documents > 1);
    assert_eq!(out2.matches("<plaintext hidden>").count(), documents);
    let (_d3, out3) = build_site(
        "unguarded-go",
        &unguarded_reset.replace("reset(nav,", "go(nav,"),
    );
    assert!(!out3.contains("routeAfKey") && !out3.contains("routeFence"));
    assert!(!out3.contains("<plaintext"));
}

#[test]
fn embedded_memory_and_hash_history_adapters_and_shadow_css_isolate_host_page() {
    let mem = embed_adapter(HistoryMode::Memory, "/docs/1");
    assert!(mem.contains("routeEmbedAc=new AbortController()"));
    assert!(mem.contains("routeEmbedRoot=()=>r.getRootNode()"));
    assert!(mem.contains("routeMemOrigin="));
    assert!(mem.contains("r.exactDestroy="));
    assert!(!mem.contains("history.pushState"));
    assert!(!mem.contains("globalThis.navigation"));

    let hash = embed_adapter(HistoryMode::Hash, "/");
    assert!(hash.contains("hashchange"));
    assert!(hash.contains("Symbol.for('exact.hash')"));
    assert!(hash.contains("routeLastStampedHash"));
    assert!(hash.contains("routeEmbedAc.signal"));
    assert!(!hash.contains("history.replaceState"));

    assert!(embed_adapter(HistoryMode::Document, "/").is_empty());

    let css =
        shadow_css(":root{color:red}html,body{margin:0}@media (min-width:600px){.a{display:flex}}");
    assert!(css.contains(":host{display:block}"));
    assert!(!css.contains(":host{container-type:inline-size"));
    assert!(css.contains(":host{color:red}"));
    assert!(css.contains(":host{margin:0}"));
    assert!(css.contains("@container (min-width:600px)"));
    assert!(!css.contains(":root"));

    let fixed = "html{color-scheme:dark}";
    assert!(shadow_css(fixed).contains(":host{color-scheme:dark;color:CanvasText}"));
    assert!(light_scope_css("app", fixed).contains(":scope{color-scheme:dark;color:CanvasText}"));
    assert!(!shadow_css("html{color-scheme:light dark}").contains(":host{color-scheme"));
}

#[test]
fn first_class_embed_build_emits_isolated_es_module_without_host_leaks_1212_002() {
    let split_app = r#"
routes nav
  folders "/" split Folders width=260 minWidth=600 empty=NoFolder
    notes "/folders/:fid: uint" NotesList
  notfound NotFound

component App
  action goFolder
    nav = open(nav, path("notes", 7))
  provide
    goFolder = goFolder
  view
    main navigationKey=`${top(nav).id}`
      outlet

component Folders
  inject
    goFolder: action
  view
    column
      text (splitCollapsed(nav, "folders") ? "List" : "Shortcuts")
      link href="/folders/7"
        text "Folder 7"
      button press=goFolder
        text "Go 7"

component NotesList
  props
    fid: number
  view
    text `Folder ${fid}`

component NoFolder
  view
    text "Pick a folder"

component NotFound
  props
    url: string
  view
    text url
"#;
    let build_embed_site = |source: &str, embed: exact_static_web::EmbedBuild| {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
        std::fs::copy(
            root.join("apps/hello/app.json"),
            dir.path().join("app.json"),
        )
        .expect("copy app.json");
        std::fs::write(dir.path().join("app.contract"), source).expect("write contract");
        let out = dir.path().join("dist");
        let env = exact_static_web::build_embed(
            &exact_static_web::Build {
                app: dir.path().to_path_buf(),
                out: out.clone(),
                development: false,
                fragment: None,
            },
            &embed,
        );
        assert_eq!(env.exit_code, 0, "embed build failed: {:?}", env.findings);
        assert!(out.join("index.js").is_file(), "must emit index.js");
        assert!(!out.join("404.html").exists(), "embed must omit 404.html");
        assert!(
            !out.join("routes.json").exists(),
            "embed must omit routes.json"
        );
        assert!(
            !out.join("index.html").exists(),
            "embed must omit index.html"
        );
        let module = std::fs::read_to_string(out.join("index.js")).expect("read index.js");
        let arena = oxc_allocator::Allocator::default();
        let parsed = oxc_parser::Parser::new(&arena, &module, oxc_span::SourceType::mjs()).parse();
        assert!(
            parsed.diagnostics.is_empty(),
            "index.js: {:?}",
            parsed.diagnostics
        );
        module
    };

    let mem_js = build_embed_site(
        split_app,
        exact_static_web::EmbedBuild {
            history: HistoryMode::Memory,
            custom_element: Some("x-notes-embed".into()),
        },
    );
    assert!(mem_js.contains("export function mount(host,opts={})"));
    // Registration runs on import, where a custom element registry can exist without a window.
    assert!(mem_js.contains("customElements.define(\"x-notes-embed\",class extends HTMLElement"));
    assert!(mem_js.contains("@container exact-split (min-width:600px)"));
    assert!(mem_js.contains("routeSplitOpen"));
    assert!(mem_js.contains("@scope ([data-exact-app="));
    assert!(mem_js.contains("const doc=r.getRootNode()"));
    assert!(mem_js.contains("a&&r.contains(a)"));
    assert!(mem_js.contains("e.composedPath"));
    assert!(mem_js.contains("'exact-navigate'"));
    assert!(mem_js.contains("routeEmbedAc.abort()"));
    // W1 leak closure checks: zero host globals or foldable viewport-segments media in --embed!
    assert!(
        !mem_js.contains("document.currentScript"),
        "leaked document.currentScript"
    );
    assert!(!mem_js.contains("document.head"), "leaked document.head");
    assert!(
        !mem_js.contains("document.body.dataset"),
        "leaked document.body.dataset"
    );
    assert!(
        !mem_js.contains("document.activeElement"),
        "leaked raw document.activeElement"
    );
    assert!(
        !mem_js.contains("document.getElementById"),
        "leaked raw document.getElementById"
    );
    assert!(
        !mem_js.contains("horizontal-viewport-segments"),
        "leaked foldable @media into --embed"
    );
    assert!(!mem_js.contains("exact-unfolded"));
    assert!(
        !mem_js.contains("routeFoldMedia"),
        "leaked routeFoldMedia into --embed"
    );
    assert!(
        !mem_js.contains("history.pushState"),
        "memory mode leaked history.pushState"
    );

    // An embed has no head script that reads the tab's mark.
    let guarded_js = build_embed_site(
        GUARDED,
        exact_static_web::EmbedBuild {
            history: HistoryMode::Hash,
            custom_element: None,
        },
    );
    assert!(guarded_js.contains("routeFenceBump") && !guarded_js.contains("exact:tab:"));

    let hash_js = build_embed_site(
        split_app,
        exact_static_web::EmbedBuild {
            history: HistoryMode::Hash,
            custom_element: None,
        },
    );
    assert!(hash_js.contains("Symbol.for('exact.hash')"));
    assert!(hash_js.contains("routeLastStampedHash"));
    assert!(!hash_js.contains("history.replaceState"));

    // Invalid custom element tag is refused fail-closed.
    let dir = tempfile::tempdir().expect("tempdir");
    let bad = exact_static_web::build_embed(
        &exact_static_web::Build {
            app: dir.path().to_path_buf(),
            out: dir.path().join("dist"),
            development: false,
            fragment: None,
        },
        &exact_static_web::EmbedBuild {
            history: HistoryMode::Memory,
            custom_element: Some("notvalid".into()),
        },
    );
    assert_ne!(bad.exit_code, 0, "tag without hyphen must be refused");
}

#[test]
fn route_split_two_resizable_panes_reserve_detail_min_width_on_load_shrink_and_drag() {
    let source = r#"
routes nav
  folders "/" split Folders width=300 minWidth=600 minPane=200 maxPane=600
    notes "/folders/:fid: uint" split NotesList width=300 minWidth=900 minPane=200 maxPane=600
      note "/folders/:fid: uint/notes/:id: uint" NoteDetail
  notfound NotFound

component App
  action goNote
    nav = open(nav, path("note", 1, 2))
  provide
    goNote = goNote
  view
    main navigationKey=`${top(nav).id}`
      outlet

component Folders
  inject
    goNote: action
  view
    button press=goNote
      text "Open"

component NotesList
  props
    fid: number
  view
    text `Folder ${fid}`

component NoteDetail
  props
    fid: number
    id: number
  view
    text `Note ${fid}/${id}`

component NotFound
  props
    url: string
  view
    text url
"#;
    let (_d, combined) = build_site("resizable-two-panes", source);
    let script = combined
        .rsplit_once("<script>")
        .and_then(|(_, rest)| rest.split_once("</script>"))
        .map(|(body, _)| body)
        .expect("resizable split emits script");
    let start = script
        .find("const routeSplitMedia=")
        .expect("routeSplitMedia in emitted script");
    let marker = "routeFoldMedia.addEventListener('change',routeSplitChanged);";
    let end = script
        .find(marker)
        .expect("routeFoldMedia listener in emitted script")
        + marker.len();
    let split_runtime = &script[start..end];

    let runner = format!(
        r#"
        const store = new Map();
        globalThis.localStorage = {{
          getItem: k => (store.has(k) ? store.get(k) : null),
          setItem: (k, v) => store.set(k, String(v)),
        }};
        globalThis.matchMedia = () => ({{ matches: false, addEventListener() {{}} }});
        globalThis.getComputedStyle = () => ({{ direction: 'ltr' }});
        let roCallback = null;
        globalThis.ResizeObserver = class {{
          constructor(cb) {{ roCallback = cb; }}
          observe() {{}}
          disconnect() {{}}
        }};
        const makeEl = (tag) => {{
          const props = new Map(), attrs = new Map(), events = new EventTarget();
          const el = {{
            tagName: tag.toUpperCase(),
            dataset: {{}},
            children: [],
            parentElement: null,
            isConnected: true,
            inert: false,
            tabIndex: -1,
            clientWidth: 1000,
            style: {{
              display: '',
              insetInlineStart: '',
              setProperty(k, v) {{ props.set(k, String(v)); }},
              getPropertyValue(k) {{ return props.get(k) ?? ''; }},
            }},
            setAttribute(k, v) {{ attrs.set(k, String(v)); }},
            getAttribute(k) {{ return attrs.get(k) ?? null; }},
            addEventListener: events.addEventListener.bind(events),
            removeEventListener: events.removeEventListener.bind(events),
            dispatch(type, ev) {{
              events.dispatchEvent(Object.assign(new Event(type), ev));
            }},
            appendChild(child) {{
              child.remove();
              child.parentElement = this;
              this.children.push(child);
              return child;
            }},
            insertBefore(child, next) {{
              this.appendChild(child);
              if (next) this.children.splice(this.children.indexOf(next), 0, this.children.pop());
              return child;
            }},
            remove() {{
              if (!this.parentElement) return;
              const idx = this.parentElement.children.indexOf(this);
              if (idx >= 0) this.parentElement.children.splice(idx, 1);
              this.parentElement = null;
            }},
            matches() {{ return false; }},
            contains() {{ return false; }},
          }};
          return el;
        }};
        globalThis.document = {{ createElement: makeEl, activeElement: null }};
        let host = makeEl('div');
        const r = host;
        const routeRows = [
          {{ name: 'folders' }},
          {{ name: 'notes', up: 0 }},
          {{ name: 'note', up: 1 }},
        ];
        const nav = {{
          stack: [
            [1, 'folders', '/'],
            [2, 'notes', '/folders/1'],
            [3, 'note', '/folders/1/notes/2'],
          ],
        }};
        const api = new Function('r', 'nav', 'routeRows', {rt} + `
          return {{ routeSplitKeyPrefix, routeSplitRemember, routeSplitDeclCommit }};
        `)(r, nav, routeRows);
        const [fNode, nNode, dNode] = nav.stack.map(([id]) => {{
          const node = makeEl('div');
          node.dataset.routeTop = String(id === nav.stack.at(-1)[0]);
          host.appendChild(node);
          api.routeSplitRemember(node, {{ attrs: {{ 'data-exact-visit': String(id) }} }});
          return node;
        }});

        store.set(api.routeSplitKeyPrefix + 'folders', '500');
        store.set(api.routeSplitKeyPrefix + 'notes', '500');

        const px = (el, prop) => Number(el.style.getPropertyValue(prop).replace('px', ''));
        const rail = () => host.children.find(c => c.dataset.routeSplitRail === '');
        const sepFor = name => rail().children.find(c => c.dataset.routeSplitSep === name);

        // 1. Saved preferences (500, 500) in 1,000 px container: detail retains >= 240 px.
        api.routeSplitDeclCommit();
        let w0 = px(fNode, '--exact-col-width');
        let w1 = px(nNode, '--exact-col-width');
        let detailOffset = px(dNode, '--exact-detail-offset');
        if (w0 < 200 || w1 < 200) throw Error(`minPane violated at 1000px: w0=${{w0}} w1=${{w1}}`);
        if (detailOffset !== w0 + w1) throw Error(`offset mismatch: ${{detailOffset}} vs ${{w0}}+${{w1}}`);
        if (1000 - detailOffset < 240) throw Error(`detail width starved at 1000px: detail=${{1000 - detailOffset}} (w0=${{w0}}, w1=${{w1}})`);
        if (host.style.getPropertyValue('--exact-detail-offset')) throw Error('the detail offset reaches unrelated siblings');
        const max0 = Number(sepFor('folders').getAttribute('aria-valuemax'));
        const max1 = Number(sepFor('notes').getAttribute('aria-valuemax'));
        // The second list gives way to the first, down to its minimum.
        if (max0 !== 1000 - 200 - 240) throw Error(`sep0 aria-valuemax=${{max0}}, expected ${{1000 - 200 - 240}}`);
        if (max1 !== Math.min(600, 1000 - w0 - 240)) throw Error(`sep1 aria-valuemax=${{max1}}, expected ${{Math.min(600, 1000 - w0 - 240)}}`);

        // 2. The last measurement excludes 40 px of padding from the host width.
        host.clientWidth = 960;
        const measurement = inlineSize => ({{ target: host, contentBoxSize: [{{ inlineSize }}] }});
        roCallback([measurement(1000), measurement(920)]);
        w0 = px(fNode, '--exact-col-width');
        w1 = px(nNode, '--exact-col-width');
        detailOffset = px(dNode, '--exact-detail-offset');
        if (w0 < 200 || w1 < 200 || 920 - detailOffset < 240) {{
          throw Error(`shrink to 920px broke layout: w0=${{w0}}, w1=${{w1}}, detail=${{920 - detailOffset}}`);
        }}
        if (store.get(api.routeSplitKeyPrefix + 'folders') !== '500' || store.get(api.routeSplitKeyPrefix + 'notes') !== '500') {{
          throw Error('container shrink overwrote persisted preferences');
        }}
        sepFor('notes').dispatch('dblclick', {{}});
        if (store.get(api.routeSplitKeyPrefix + 'notes') !== '200') throw Error('reset saved a width outside the separator range');

        // 3. Expand to 1,200 px and drag/keyboard-resize both separators aggressively.
        host.clientWidth = 1200;
        roCallback([]);
        if (px(fNode, '--exact-col-width') !== 500) throw Error('empty delivery missed the host width');
        roCallback([measurement(1200)]);
        const checkDetail = action => {{
          const width = host.clientWidth - px(dNode, '--exact-detail-offset');
          if (!(width >= 240)) throw Error(`${{action}} left only ${{width}}px for detail`);
        }};
        const gripX = sep => parseFloat(sep.style.insetInlineStart);
        const dragRight = (name, pointerId) => {{
          const sep = sepFor(name);
          sep.dispatch('pointerdown', {{ button: 0, pointerId, clientX: gripX(sep), preventDefault() {{}} }});
          const before = gripX(sep);
          sep.dispatch('pointermove', {{ pointerId: pointerId + 1, clientX: 1800, buttons: 1 }});
          if (gripX(sep) !== before) throw Error('a second pointer moved the separator');
          sep.dispatch('pointermove', {{ pointerId, clientX: 2000, buttons: 1 }});
          checkDetail(`drag ${{name}}`);
        }};
        const start = gripX(sepFor('notes'));
        dragRight('notes', 1);
        if (gripX(sepFor('notes')) <= start) throw Error('the captured pointer did not move the separator');
        sepFor('notes').dispatch('pointerup', {{ pointerId: 1 }});
        dragRight('folders', 2);

        // Replace the panel mid-drag, release over the note, then hover on the new divider.
        host = makeEl('div');
        host.clientWidth = 1200;
        for (const pane of [fNode, nNode, dNode]) host.appendChild(pane);
        api.routeSplitDeclCommit();
        dNode.dispatch('pointerup', {{ pointerId: 2, buttons: 0 }});
        const key = api.routeSplitKeyPrefix + 'folders';
        const released = store.get(key);
        const next = sepFor('folders');
        next.dispatch('pointermove', {{ pointerId: 2, buttons: 0, clientX: gripX(next) - 1 }});
        if (store.get(key) !== released) throw Error(`Hover resized folders from ${{released}} to ${{store.get(key)}}`);
        sepFor('notes').dispatch('keydown', {{ key: 'End', preventDefault() {{}} }});
        checkDetail('End on notes');
        "#,
        rt = serde_json::to_string(split_runtime).unwrap(),
    );
    let out = std::process::Command::new("bun")
        .args(["-e", &runner])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
