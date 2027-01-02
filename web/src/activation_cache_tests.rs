use super::*;
use crate::{plan::ConstantDerives, prepare_recorded, Prepared};

/// The home page handles two events on one element. Each document reveals a
/// heading and a description list on a press, so only the script selects their CSS.
const GUIDE: &str = r##"type Doc = { slug: string, title: string, body: string }
fn allDocs() -> Doc[] = [ROWS].map(i => Doc(
  slug=`doc-${i}`,
  title=`Guide ${i}`,
  body=`Detailed technical reference guide ${i} covering multi-page static publication caching, CSS sheet replay, and transactional route splitting.`
))
routes nav
  home "/" render=build
  doc "/docs/:slug" render=build pages=allDocs().map(d => d.slug)
  notfound render=build
component App
  state q = ""
  state tab = "a"
  derive docs = allDocs()
  derive cur = top(nav)
  derive active = cur.name == "doc" ? first(docs.filter(d => d.slug == cur.params.slug)) : none
  action follow(u: string)
    nav = go(nav, u)
  action editQ(v: string)
    q = v
  action pick(t: string)
    tab = t
  view
    column navigationKey=`${cur.id}` navigate=follow padding=16 background-color="#ffffff"
      header padding=12 background-color="#f8fafc" backgroundMaterial=(tab == "a" ? "sidebar" : "regular")
        link href=path("home")
          text "Home"
        input type="text" value=q input=editQ aria-label="Search" padding=8
      if cur.name == "home"
        column gap=8 padding=12
          h1 "Portal Home"
          button press=pick("a") focus=pick("b")
            text "Both"
          for d in docs key=d.slug
            link href=path("doc", d.slug) padding=8
              text d.title
      elif cur.name == "doc":
        match active
          case some(d)
            column gap=8 padding=12
              head title=d.title description=d.body
              text d.title
              text d.body
              row role="tablist" gap=8
                button role="tab" press=pick("a") padding=8
                  text "A"
                button role="tab" press=pick("b") padding=8
                  :active
                    background-color=(tab == "a" ? "#112233" : "#445566")
                  text "B"
              text (tab == "a" ? d.title : d.body)
              if tab == "b"
                h2 "Details"
                dl
                  dt
                    text "Title"
                  dd
                    text d.title
          case none
            text "Missing"
      else
        text "404"
"##;

fn guide(pages: usize) -> String {
    let rows: Vec<_> = (1..=pages).map(|n| n.to_string()).collect();
    GUIDE.replace("ROWS", &rows.join(", "))
}

#[test]
fn seeded_activation_cache_tx_split_constant_derives_matches_uncached() {
    let source = guide(6);
    let (_dir, mut request) = crate::regressions_tests::fixture(&source);
    request.development = false;
    let mut c_on = Census::default();
    let on = prepare_recorded(&request, &mut c_on).unwrap();

    let mut c_off = Census::default();
    std::rc::Rc::get_mut(&mut c_off.publication_work)
        .unwrap()
        .disable_activation_cache = true;
    let off = prepare_recorded(&request, &mut c_off).unwrap();

    assert_eq!(c_on.publication_work.row_label_scans.get(), 1);
    assert_eq!(c_off.publication_work.row_label_scans.get(), 1);
    let cache = c_on.activation_cache.as_ref().unwrap().lock();
    assert!(
        cache.hits >= 5,
        "6 concrete /docs/:slug pages with folded tx_constant_derives must hit ActivationCache (hits={}, misses={})",
        cache.hits,
        cache.misses
    );
    assert_eq!(
        on.files, off.files,
        "ActivationCache output must be 100% byte-identical to uncached build"
    );

    // Seeded mutation (W1): differing tx_constant_derives must produce distinct cache keys.
    let compiled = contract::compile(&source).unwrap();
    let mut p1 = Plan::new(&compiled);
    let mut p2 = Plan::new(&compiled);
    p1.facts.tx_constant_derives = ConstantDerives::new(BTreeMap::from([(0u32, "[1]".into())]));
    p2.facts.tx_constant_derives = ConstantDerives::new(BTreeMap::from([(0u32, "[2]".into())]));
    let (mut page, mut census) = (Page::default(), Census::default());
    assert_ne!(
        ActivationCache::key(&p1, &mut page, &mut census),
        ActivationCache::key(&p2, &mut page, &mut census),
        "different folded constant derives must never share an ActivationCache entry"
    );
}

const DESIGN: &str = "forma pins

axes
  density = compact | roomy

theme
  ink = #112233 scheme=fixed
    when density=roomy: #aabbcc
";

fn publish(source: &str, development: bool, threads: usize, cached: bool) -> (Prepared, Census) {
    let (_dir, mut request) = crate::regressions_tests::fixture(source);
    std::fs::write(request.app.join("app.forma"), DESIGN).unwrap();
    request.development = development;
    let mut census = Census::default();
    let work = std::rc::Rc::get_mut(&mut census.publication_work).unwrap();
    work.available_threads = Some(threads);
    work.disable_activation_cache = !cached;
    let prepared = prepare_recorded(&request, &mut census).unwrap();
    let used = census.publication_work.projection_threads.borrow().len();
    assert_eq!(used, if threads == 1 { 0 } else { threads });
    (prepared, census)
}

#[test]
fn route_workers_compute_each_script_once() {
    let source = guide(30);
    let counts = [1, 4].map(|threads| {
        let (uncached, _) = publish(&source, false, threads, false);
        let (prepared, census) = publish(&source, false, threads, true);
        for n in 1..=30 {
            let page = &prepared.files[&format!("docs/doc-{n}/index.html")];
            let page = String::from_utf8_lossy(page);
            for rule in [
                "[data-exact-layout=h]{margin-block:0}",
                "[data-exact-layout=d]{margin-block:1em}",
                ":active[data-exact-control-",
            ] {
                assert!(page.contains(rule), "page {n} has no {rule}");
            }
        }
        assert_eq!(prepared.files, uncached.files, "{threads} threads");
        let cache = census.activation_cache.as_ref().unwrap().lock();
        assert!(cache.entries.is_empty(), "projection retained scripts");
        (cache.hits, cache.misses)
    });
    assert_eq!(counts[0], counts[1]);
    assert!(counts[0].0 >= 29, "{counts:?}");
}

#[test]
fn split_templates_carry_the_defaults_of_lists_fields_and_switches() {
    let area = "                textarea value=\"\" aria-label=\"Note\"\n                input type=\"checkbox\" switch checked=true aria-label=\"Loud\"\n                dl\n";
    let source = guide(6)
        .replace("Portal Home", &"Guide ".repeat(210))
        .replace("                dl\n", area);
    let requests: String = (0..8)
        .map(|n| format!("  extra{n} \"/extra{n}/:id\" render=request\n"))
        .collect();
    let shared = source.replace("  notfound", &format!("{requests}  notfound"));
    for (source, tx) in [(&source, true), (&shared, false)] {
        let (site, census) = publish(source, false, 1, true);
        assert_eq!((census.tx_split, census.shared_region_url), (tx, !tx));
        let entries = &census.regions.as_ref().unwrap()["entries"];
        let path = entries["docs/doc-1/index.html"]["template"]
            .as_str()
            .unwrap();
        let template = String::from_utf8_lossy(&site.files[&path[1..]]);
        for rule in [
            "[data-exact-layout=d]{margin-block:1em}",
            "@layer{textarea{font-family:inherit}}",
            "@layer{input[switch]{",
        ] {
            assert!(template.contains(rule), "{path} has no {rule}");
        }
    }
}

/// Two pages of one component. Each has a part of its own after the shared ones.
fn two_pages(shared: &str, home: &str, other: &str) -> String {
    let lines = |text: &str, indent: &str| {
        let lines = text.lines().map(|line| format!("{indent}{line}\n"));
        lines.collect::<String>()
    };
    let (shared, home, other) = (
        lines(shared, "      "),
        lines(home, "          "),
        lines(other, "          "),
    );
    format!(
        r##"routes nav
  home "/" render=build
    other "/other" render=build
  notfound render=build
component App
  state on = false
  state height = 320
  action flip
    on = !on
  action open
    nav = push(nav, "/other")
  action snap(next: number, velocity: number)
    height = next + velocity * 0
  view
    main navigationKey=`${{top(nav).id}}`
{shared}      for visit in stack(nav) key=visit.id
        if visit.name == "home"
          column navigationKey=`${{visit.id}}` position="absolute" inset=0
            button "Open" press=open
{home}        if visit.name == "other"
          column navigationKey=`${{visit.id}}` position="absolute" inset=0
            text "Other"
{other}"##
    )
}

#[test]
fn a_page_with_a_shared_script_keeps_its_own_rules() {
    let shadow = |pressed: &str| {
        format!(
            r##"  button "Lift" press=flip box-shadow=(on ? "0px 2px 4px {pressed}" : "0px 2px 4px #aaaaaa")"##
        )
    };
    let samples = [
        (
            "covering",
            include_str!("../tests/route-loading/stack-routes/app.contract").to_owned(),
            "about",
            "visibility:hidden",
        ),
        (
            "height drag",
            two_pages(
                r#"column id="sheet" height=height width=260 box-sizing="border-box"
  column heightDragFor="sheet" heightrelease=snap height=40"#,
                "",
                "",
            ),
            "other",
            "[data-exact-height-handle]",
        ),
        (
            "ink order",
            two_pages(
                r#"column color="ink"
  button "Pin" press=flip
  column -exact-mode=(on ? "density=roomy" : "density=compact")
    text "Pinned""#,
                "",
                "",
            ),
            "other",
            "data-exact-layers",
        ),
        (
            "slider",
            two_pages(
                r##"button "Show" press=flip
if on
  input type="range" value=height aria-label="Height"
    ::slider-track
      height=4"##,
                "",
                "",
            ),
            "other",
            "--exact-slider-track-height:4px",
        ),
        (
            "shadow",
            two_pages(
                "",
                &shadow("#555555"),
                &shadow("light-dark(#555555, #dddddd)"),
            ),
            "other",
            "color-scheme:light dark",
        ),
        (
            "scheme",
            two_pages(
                r##"button "Tint" press=flip color=(on ? "light-dark(#111111, #eeeeee)" : "#222222")"##,
                "",
                "",
            ),
            "other",
            "color-scheme:light dark",
        ),
    ];
    for (name, source, page, rule) in samples {
        for development in [true, false] {
            let (uncached, _) = publish(&source, development, 1, false);
            let (prepared, _) = publish(&source, development, 1, true);
            let html = &uncached.files[&format!("{page}/index.html")];
            let html = String::from_utf8_lossy(html);
            assert!(html.contains(rule), "{name}: {rule}");
            assert_eq!(prepared.files, uncached.files, "{name}, {development}");
        }
    }
}

#[test]
fn development_pages_share_a_script() {
    let source = guide(6);
    let (uncached, _) = publish(&source, true, 1, false);
    let (prepared, census) = publish(&source, true, 1, true);
    assert_eq!(prepared.files, uncached.files);
    let cache = census.activation_cache.as_ref().unwrap().lock();
    assert!(cache.hits >= 5, "{} hits", cache.hits);
}

/// A worker whose script fails, or that panics, lets a waiting worker compute it.
#[test]
fn a_failed_script_wakes_the_waiting_workers() {
    let compiled = contract::compile(&guide(1)).unwrap();
    let plan = Plan::new(&compiled);
    let key = ActivationCache::key(&plan, &mut Page::default(), &mut Census::default());
    for panics in [false, true] {
        let cache = Arc::new(SharedActivationCache::default());
        let claim = cache.output(key.clone()).err().unwrap();
        let (done, waited) = std::sync::mpsc::channel();
        let (shared, wanted) = (cache.clone(), key.clone());
        std::thread::spawn(move || {
            let claimed = shared.output(wanted).is_err();
            done.send(claimed).unwrap();
        });
        let limit = std::time::Duration::from_secs(20);
        let start = std::time::Instant::now();
        while cache.lock().waiting == 0 {
            assert!(start.elapsed() < limit, "the second worker never waited");
            std::thread::yield_now();
        }
        let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _claim = claim;
            assert!(!panics, "the script fails");
        }));
        assert_eq!(failed.is_err(), panics);
        assert_eq!(waited.recv_timeout(limit), Ok(true), "panics: {panics}");
    }
}

/// The script reads neither the launch HTML, which names the route, nor what the script before it
/// left in `mode_children`.
#[test]
fn a_key_holds_only_what_the_script_reads_of_the_launch() {
    let compiled = contract::compile(&guide(2)).unwrap();
    let plan = Plan::new(&compiled);
    let key = |html: &str, sources: &[usize], eager, mode_children| {
        let mut page = Page::default();
        page.request_head.html = html.into();
        page.request_head.sources.extend(sources);
        page.request_head.eager = eager;
        let mut census = Census::default();
        census.mode_children = mode_children;
        ActivationCache::key(&plan, &mut page, &mut census)
    };
    let home = key("home", &[0], true, false);
    assert_eq!(home, key("other", &[0], true, true));
    assert_ne!(home, key("home", &[0, 1], true, false));
    assert_ne!(home, key("home", &[0], false, false));
}

#[test]
fn pages_with_a_pinned_child_share_a_script() {
    // Only a pin on a direct child of a pinned box needs the child runtime.
    let source = guide(16).replace(
        "              head title=d.title description=d.body\n",
        r#"              head title=d.title description=d.body
              column -exact-mode=(tab == "a" ? "density=compact" : "density=roomy")
                column -exact-mode="density=roomy"
                  text "Pinned" color="ink"
"#,
    );
    for (development, threads) in [(false, 1), (false, 2), (true, 1), (true, 2)] {
        let (uncached, _) = publish(&source, development, threads, false);
        let (prepared, census) = publish(&source, development, threads, true);
        let named = format!("development {development}, {threads} threads");
        let mut files = uncached.files.values();
        let pins = |file: &Vec<u8>| String::from_utf8_lossy(file).contains("pinChildren(");
        assert!(files.any(pins), "{named}");
        assert!(prepared.files == uncached.files, "{named}");
        let cache = census.activation_cache.as_ref().unwrap().lock();
        let counts = (cache.hits, cache.misses);
        assert_eq!(counts, (15, 3), "{named}");
    }
}

#[test]
fn cache_hits_share_the_original_script_until_a_route_edits_it() {
    let compiled = contract::compile(
        r#"component App
  state n = 0
  action inc
    n = n + 1
  view
    button press=inc
      text `${n}`
"#,
    )
    .unwrap();
    let cache = Arc::new(SharedActivationCache::default());
    let project = || {
        let plan = Plan::new(&compiled);
        let mut census = Census::default();
        census.activation_cache = Some(cache.clone());
        let mut page = Page::default();
        ActivationCache::run(&plan, &mut page, &mut census).unwrap();
        page
    };
    let first = project();
    let mut second = project();
    assert!(!first.activation.is_empty());
    assert!(Arc::ptr_eq(&first.activation, &second.activation));
    second.row_helpers = "const route = 2;".into();
    crate::control::activate(&Plan::new(&compiled), &mut second).unwrap();
    assert_ne!(first.activation, second.activation);
    assert!(Arc::ptr_eq(&first.activation, &project().activation));
}

/// A check keeps the newest scripts within its limit, and a script that a worker is computing
/// again stays claimed while older ones leave.
#[test]
fn a_check_keeps_a_bounded_amount_of_script() {
    let compiled = contract::compile(&guide(1)).unwrap();
    let plan = Plan::new(&compiled);
    let key = |n: usize| {
        let mut key = ActivationCache::key(&plan, &mut Page::default(), &mut Census::default());
        key.fragment_mode = Some(n.to_string());
        key
    };
    let cache = SharedActivationCache::for_check();
    let keep = |n| {
        let mut claim = cache.output(key(n)).err().expect("a script not kept");
        claim.output = Some(ActivationOutput {
            activation: Arc::new("x".repeat(CHECK_BYTES / 2)),
            ..Default::default()
        });
    };
    (0..3).for_each(keep);
    assert!(cache.output(key(1)).is_ok() && cache.output(key(2)).is_ok());
    let again = cache.output(key(0)).err().expect("the oldest script left");
    (3..5).for_each(keep);
    assert!(matches!(cache.lock().entries.get(&key(0)), Some(None)));
    assert_eq!(cache.lock().entries.len(), 3);
    drop(again);

    cache.clear_entries();
    let bounded = cache.lock().bounded.clone().unwrap();
    assert_eq!((bounded.order.len(), bounded.bytes), (0, 0));
    (0..2).for_each(keep);
    assert!(
        cache.output(key(0)).is_ok(),
        "a cleared cache has its whole limit"
    );
}

/// A check prints scripts alone until one is finished. Then as many are printed at once as the limit
/// holds of the longest one.
#[test]
fn a_check_prints_a_bounded_amount_of_script_at_once() {
    let compiled = contract::compile(&guide(1)).unwrap();
    let plan = Plan::new(&compiled);
    let key = |n: usize| {
        let mut key = ActivationCache::key(&plan, &mut Page::default(), &mut Census::default());
        key.fragment_mode = Some(n.to_string());
        key
    };
    for (length, together) in [(CHECK_BYTES / 2 + 1, 1), (CHECK_BYTES / 3, 3), (0, 9)] {
        let cache = SharedActivationCache::for_check();
        let mut first = cache.output(key(0)).err().expect("a script to print");
        assert!(!cache.lock().can_print());
        first.output = Some(ActivationOutput {
            activation: Arc::new("x".repeat(length)),
            ..Default::default()
        });
        drop(first);
        let mut claims = Vec::new();
        while cache.lock().can_print() && claims.len() < 9 {
            claims.push(cache.output(key(claims.len() + 1)).err().unwrap());
        }
        assert_eq!(claims.len(), together, "{length} bytes");
    }
    let refused = SharedActivationCache::for_check();
    drop(refused.output(key(0)).err());
    let _one = refused.output(key(1)).err().unwrap();
    assert!(
        !refused.lock().can_print(),
        "a refused script does not tell how long the others are"
    );
}

#[test]
fn a_repeated_script_adds_its_records_to_those_of_the_page() {
    let records = |rows: &[(&str, &'static str)]| {
        let mut census = Census::default();
        for (key, class) in rows {
            census.record((*key).to_owned(), class);
        }
        census.emitted
    };
    let page = [("binding 1:1", "markup"), ("binding 3:1", "markup")];
    let script = [
        ("binding 0:1", "script"),
        ("binding 2:1", "script"),
        ("binding 3:1", "script"),
        ("binding 4:1", "script"),
    ];
    let mut together = records(&page);
    include(&mut together, &records(&script));
    assert_eq!(together, records(&[&page[..], &script[..]].concat()));
    assert!(
        together["binding 3:1"].contains("markup") && together["binding 3:1"].contains("script")
    );
}

#[test]
fn cached_pages_keep_the_targets_of_row_commands() {
    let source = r#"routes nav:
  home "/" render=build
  doc "/docs/:slug" render=build pages=["a", "b", "c"]
component App:
  action edit:
    focus("entry")
  view:
    column:
      for item in ["first", "second"] key=item:
        button item press=edit
        input id="entry" aria-label="Entry"
"#;
    let (uncached, _) = publish(source, false, 1, false);
    let (cached, census) = publish(source, false, 1, true);
    assert!(census.activation_cache.as_ref().unwrap().lock().hits >= 2);
    assert_eq!(cached.files, uncached.files);
}
