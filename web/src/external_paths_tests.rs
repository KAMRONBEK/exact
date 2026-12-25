//! Admission of `web_routes.external_paths` and `web_routes.external_exact`
//! against the static host (LLP 1172.011 E6).
//!
//! Admission refuses an entry if and only if the static host answers a path
//! the entry claims. The one exception is `output::external_collision`: the
//! publisher refuses an entry that collides with a published file, which the
//! host may not serve at that spelling.

use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

/// The verdicts of a run: every pair is in exactly one class.
#[derive(Debug, Default)]
pub(crate) struct Counts {
    pub pairs: usize,
    pub refused: usize,
    pub accepted: usize,
    pub exception: usize,
}

/// One redirect or route beside the fixed rows of an app, and the entries
/// tried against it. An entry is a prefix when its flag is set.
pub(crate) struct Case {
    row: String,
    /// Absent for the app of built pages. Present for the app with a client
    /// router, and set when that app publishes one client shell.
    shell: Option<bool>,
    /// The page list of a `pages=` route.
    pages: Vec<String>,
    entries: Vec<(bool, String)>,
    /// For fixed cases, check publication before trying any external entry.
    expected_exit: Option<i32>,
}

pub(crate) fn source(row: &str, shell: Option<bool>) -> String {
    if shell.is_none() {
        return format!(
            r#"routes nav:
  lookup "/lookup" render=build
  domain "/domain-extensions/:tld" render=build pages=["com"]
  {row}
  notfound render=build
component App:
  view:
    text "Search"
"#
        );
    }
    format!(
        r#"routes nav:
  home "/"
    lookup "/lookup"
    {row}
component App:
  state items = ["A"]
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=top(nav).id.toString() navigate=follow:
      for it in items key=it:
        text it
"#
    )
}

/// The manifest of a case, with one entry when given: a prefix when its flag
/// is set.
fn manifest(shell: Option<bool>, entry: Option<(bool, &str)>) -> serde_json::Value {
    let mut routes = json!({});
    if shell == Some(true) {
        routes["client_shell"] = json!(true);
    }
    if let Some((prefix, entry)) = entry {
        let key = if prefix {
            "external_paths"
        } else {
            "external_exact"
        };
        routes[key] = json!([entry]);
    }
    json!({"app":{"id":"dev.exact.search","name":"Search"},"web_routes":routes})
}

/// Regressions in the static host and external path checks.
fn reviewed() -> Vec<Case> {
    let case = |row: &str, pages: &[&str], entries: &[(bool, &str)]| Case {
        row: row.into(),
        shell: None,
        pages: pages.iter().map(|p| p.to_string()).collect(),
        entries: entries.iter().map(|(p, e)| (*p, e.to_string())).collect(),
        expected_exit: Some(0),
    };
    let redirect = |from: &str, entries: &[(bool, &str)]| {
        case(&format!("redirect \"{from}\" -> lookup"), &[], entries)
    };
    vec![
        Case {
            expected_exit: Some(1),
            ..redirect("/%zz/:a", &[(false, "/lookup")])
        },
        redirect("/a%20b//:x", &[(false, "/lookup"), (false, "/a")]),
        redirect("/a b//:x", &[(false, "/lookup"), (false, "/a")]),
        redirect("/old/../de", &[(false, "/de")]),
        redirect("/.", &[(false, "/")]),
        redirect(
            "/old/../domain-extensions/statistics",
            &[(false, "/domain-extensions/statistics")],
        ),
        redirect("/old/../de/:id", &[(false, "/de/one"), (false, "/de")]),
        redirect("/old/../whois/x", &[(true, "/whois")]),
        redirect("/old/../whois/:id", &[(true, "/whois")]),
        redirect(
            "/old/../%77hois/x",
            &[(true, "/whois"), (false, "/whois/x")],
        ),
        redirect("/old/../%77hois/:id", &[(true, "/whois")]),
        redirect(
            "/d%65/:id#note/tail",
            &[(false, "/de/one/tail"), (false, "/de/one")],
        ),
        case(
            "extra \"/DE\" render=build",
            &[],
            &[(false, "/de"), (false, "/DE")],
        ),
        case(
            "extra \"/de/:id\" render=build pages=[\"ONE\"]",
            &["ONE"],
            &[(false, "/de/one"), (false, "/de/ONE"), (true, "/de/two")],
        ),
    ]
}

struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) as usize % n
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }
}

const PLAIN: &[&str] = &[
    "de",
    "DE",
    "whois",
    "old",
    "one",
    "x",
    "docs",
    "com",
    "domain-extensions",
    "lookup",
    "a-b",
    "v1.0",
];
// Encoded letters, an encoded slash, backslash and NUL, dot segments in each
// spelling, queries, fragments, an empty segment and a malformed escape.
const ODD: &[&str] = &[
    "d%65",
    "%77hois",
    "%64%65",
    "D%45",
    "o%6Ee",
    "caf%C3%A9",
    "café",
    "a%20b",
    "a%2Fb",
    "%2F",
    "a%5Cb",
    "a\\\\b",
    "a%00b",
    ".",
    "..",
    "%2e",
    "%2E",
    ".%2e",
    "%2E.",
    "",
    "x#top",
    "one#note/tail",
    "x?q=1",
    "x?q/de",
    "%zz",
];
const CAPTURES: &[&str] = &[":id", ":a", ":b", ":c"];
const PAGES: &[&str] = &["one", "ONE", "Two", "a-b", "com"];
const FIXED: &[&str] = &[
    "lookup",
    "domain-extensions/com",
    "domain-extensions",
    "whois",
    "de",
    "",
];

/// A pattern of up to four segments: literal segments, single-segment
/// captures, dot segments, double slashes and trailing slashes.
fn pattern(random: &mut Random, odd: usize, capture: usize) -> String {
    let mut path = String::new();
    for i in 0..1 + random.below(4) {
        path.push('/');
        let kind = random.below(100);
        path.push_str(if kind < odd {
            random.pick(ODD)
        } else if kind < odd + capture {
            CAPTURES[i]
        } else if kind < odd + capture + 8 {
            "old/.."
        } else {
            random.pick(PLAIN)
        });
    }
    match random.below(16) {
        0 => path.push('/'),
        1 => path.insert(0, '/'),
        2 => path.push_str("#top"),
        _ => {}
    }
    path
}

/// A redirect of any spelling, a literal route, a route with a capture or a
/// route with a closed page list. The app with a client router also takes a
/// literal route that the client renders.
fn row(random: &mut Random, client: bool) -> (String, Vec<String>) {
    let mut pages = BTreeSet::new();
    let row = match random.below(10) {
        0..=5 => format!("redirect \"{}\" -> lookup", pattern(random, 25, 25)),
        6 if client && random.below(2) == 0 => format!("extra \"{}\"", pattern(random, 4, 0)),
        6 => format!("extra \"{}\" render=build", pattern(random, 4, 0)),
        7 => format!("extra \"{}/:id\"", pattern(random, 10, 30)),
        _ => {
            for _ in 0..random.below(4) {
                pages.insert(random.pick(PAGES).to_string());
            }
            let path = pattern(random, 4, 0) + ["/:id", "/:id/x"][random.below(2)];
            format!("extra \"{path}\" render=build pages={}", json!(pages))
        }
    };
    (row, pages.into_iter().collect())
}

/// Entries near what a row may serve: its pattern as written and as the host
/// reads it, with each capture filled in. For each such path, the path and its
/// ancestors, a sibling at each depth, two descendants and its other letter
/// case. Then two paths that the fixed rows serve or leave free.
fn entries(row: &str, pages: &[String], random: &mut Random) -> Vec<(bool, String)> {
    let written = row.split('"').nth(1).unwrap().replace("\\\\", "\\");
    let canonical = exact_route::canonical(&written);
    let first = pages.first().map_or("com", String::as_str);
    let last = pages.last().map_or("x", String::as_str);
    let mut paths = BTreeSet::new();
    for (path, decode) in [(&canonical, true), (&canonical, false), (&written, true)] {
        for value in ["one", "index.html", first, last] {
            let segments = path.split('/').skip(1).map(|s| {
                if s.starts_with(':') {
                    Some(value.to_string())
                } else if decode {
                    exact_route::loc::fragment_id(s)
                } else {
                    Some(s.to_string())
                }
            });
            let Some(base) = segments.collect::<Option<Vec<_>>>() else {
                continue;
            };
            let whole = base.join("/");
            for at in 0..base.len() {
                paths.insert(base[..=at].join("/"));
                let mut sibling = base.clone();
                sibling[at] = "other".into();
                paths.insert(sibling.join("/"));
            }
            paths.insert(format!("{whole}/tail"));
            paths.insert(format!("{whole}/index.html"));
            paths.insert(if whole.bytes().any(|b| b.is_ascii_lowercase()) {
                whole.to_ascii_uppercase()
            } else {
                whole.to_ascii_lowercase()
            });
        }
    }
    for _ in 0..2 {
        paths.insert(random.pick(FIXED).into());
    }
    let mut out = vec![];
    for path in paths {
        for prefix in [false, true] {
            let entry = format!("/{path}");
            if contract::external_paths(&manifest(None, Some((prefix, &entry)))).is_ok() {
                out.push((prefix, entry));
            }
        }
    }
    out
}

/// The reviewed cases, then at least `entries` generated entries.
/// One generated case in eight goes to the app with a client router,
/// with and without a client shell in turn. A row the publisher refuses later
/// drops out with its entries.
pub(crate) fn cases(entries: usize) -> Vec<Case> {
    let mut random = Random(7067);
    let mut cases = reviewed();
    let mut seen = BTreeSet::new();
    let fixed = cases.len();
    let mut count = 0;
    while count < entries {
        // Keep the seeded client rows unchanged when a regression case is added.
        let shell = match (cases.len() - fixed) % 16 {
            5 => Some(true),
            13 => Some(false),
            _ => None,
        };
        let (row, pages) = row(&mut random, shell.is_some());
        if !seen.insert((row.clone(), shell)) {
            continue;
        }
        let entries = self::entries(&row, &pages, &mut random);
        count += entries.len();
        cases.push(Case {
            row,
            shell,
            pages,
            entries,
            expected_exit: None,
        });
    }
    cases
}

// For each case, a string with one digit per entry: 1 when the host answers a
// path the entry claims with a redirect or a document other than the 404 one.
// A case whose table the host refuses to load yields null.
//
// An exact entry claims one path. A prefix claims every path at or under it,
// so the host is asked for witnesses. The host answers a path through a
// published file, a redirect without a capture at one spelling, or a row whose
// literal segments must equal the decoded request segments while a capture
// takes any single segment. If such a row answers some path under a prefix,
// it also answers the path that spells the prefix's own segments first and
// then the row's remaining segments, with a plain value at each capture: the
// prefix's segments are plain, so they decode to themselves. The witnesses
// are that path for each row, with the row's literals as spelled and as their
// decoded segments encode; each row as spelled; each file and the directory
// of each `index.html`, as named and as the name encodes, since the host
// decodes a request before it looks up a file; the prefix and one path below
// it. Each capture is also tried empty, with an encoded slash and as a dot
// segment.
const HOST: &str = r#"
import {staticPublication} from './serve/static-publication.mjs';
import {canonical} from './serve/route-pattern.js';
import {existsSync, readFileSync} from 'node:fs';
const values = ['v', '', 'a%2Fb', '..'];
const capture = part => part.startsWith(':');
const encoded = part => { try { return encodeURIComponent(decodeURIComponent(part)); } catch { return part; } };
const out = [];
for (const {dir, entries} of JSON.parse(readFileSync(CASES, 'utf8'))) {
  let serve;
  try { serve = staticPublication(dir); } catch { out.push(null); continue; }
  const served = async url => { const {status, redirect, found} = await serve(url); return !!redirect || !!found && status !== 404; };
  const files = JSON.parse(readFileSync(dir + '.json', 'utf8')).result.files.map(({file}) => file);
  const table = existsSync(dir + '/routes.json') ? JSON.parse(readFileSync(dir + '/routes.json', 'utf8')) : [];
  const rows = new Map();
  for (const row of table.filter(row => !row.notfound)) {
    const form = canonical(row.url ?? row.pattern).slice(1).split('/');
    for (const value of form.some(capture) ? values : ['']) {
      for (const spell of [part => part, encoded]) {
        const parts = form.map(part => capture(part) ? value : spell(part));
        rows.set(parts.join('/'), parts);
      }
    }
  }
  const named = files.flatMap(file => [file, file.split('/').map(encodeURIComponent).join('/')]);
  const spelled = [...rows.keys(), ...named, ...named.map(file => file.replace(/\/?index\.html$/, ''))].map(path => '/' + path);
  let digits = '';
  for (const [prefix, entry] of entries) {
    const urls = new Set([entry]);
    if (prefix) {
      const depth = entry.split('/').length - 1;
      urls.add(entry + '/v');
      for (const url of spelled) if (url.startsWith(entry + '/')) urls.add(url);
      for (const parts of rows.values()) if (parts.length > depth) urls.add(entry + '/' + parts.slice(depth).join('/'));
    }
    let hit = false;
    for (const url of urls) hit ||= await served(url);
    digits += +hit;
  }
  out.push(digits);
}
console.log(JSON.stringify(out));
"#;

/// A published case: its directory, and for each entry whether the two
/// compile-time checks refuse it and whether the publisher's file rule does.
type Published = (tempfile::TempDir, Vec<(bool, bool)>);

fn publish(case: &Case, index: usize) -> Option<Published> {
    let source = source(&case.row, case.shell);
    let build = |manifest: serde_json::Value| {
        crate::tests::build_app(&manifest.to_string(), &source, false)
    };
    let (dir, envelope) = build(manifest(case.shell, None));
    if let Some(expected) = case.expected_exit {
        assert_eq!(
            envelope.exit_code, expected,
            "{}: {:?}",
            case.row, envelope.findings
        );
        let checked = contract::check_path(&dir.path().join("app.contract"));
        assert_eq!(checked.ok, expected == 0, "{}", case.row);
    }
    if envelope.exit_code != 0 {
        return None;
    }
    let record = serde_json::to_vec(&envelope).unwrap();
    std::fs::write(dir.path().join("out.json"), record).unwrap();
    let files = envelope.result["files"].as_array().unwrap().iter();
    let files: Vec<_> = files
        .map(|f| f["file"].as_str().unwrap().to_string())
        .collect();
    // The checks as the compiler runs them: on the manifest, then on the
    // route table with each evaluated page list.
    let mut file = contract_syntax::parse(&source).unwrap();
    let mut table = contract_types::routes::table(file.routes.as_ref().unwrap());
    let pages = BTreeMap::from([
        ("domain", vec!["com".to_string()]),
        ("extra", case.pages.clone()),
    ]);
    for route in &mut table.routes {
        let listed = case.row.contains("pages=") || route.name == "domain";
        route.allowed_values = pages.get(&*route.name).filter(|_| listed).cloned();
    }
    let verdict = |(at, (prefix, entry)): (usize, &(bool, String))| {
        let manifest = manifest(case.shell, Some((*prefix, entry)));
        let compile = contract::admit_external_paths(&mut file, &manifest).is_err()
            || contract_types::routes::check_table(&file, &table).is_err();
        let paths = contract::external_paths(&manifest).unwrap();
        let collides = crate::output::external_collision(&paths, files.iter()).is_some();
        // The whole publisher on each reviewed pair and on a sample of the rest.
        let sample = index % 13 == 0 && at == index / 13 % case.entries.len();
        if case.expected_exit.is_some() || sample {
            let findings = build(manifest).1.findings;
            let named = |d: &exact_diag::Diagnostic| d.message.contains("web_routes.external_");
            let refused = findings.iter().any(named);
            assert_eq!(refused, compile || collides, "{} {entry}", case.row);
        }
        (compile, collides)
    };
    let verdicts = case.entries.iter().enumerate().map(verdict).collect();
    Some((dir, verdicts))
}

/// For each case the publisher accepts, the verdicts of `publish` and the
/// host's digits, or no digits when the host refuses to load the table.
type Checked = Option<(Vec<(bool, bool)>, Option<String>)>;

fn check(cases: &[Case], first: usize) -> Vec<Checked> {
    let publish = |(at, case)| publish(case, first + at);
    let published: Vec<_> = cases.iter().enumerate().map(publish).collect();
    let asked = cases
        .iter()
        .zip(&published)
        .filter_map(|(case, published)| {
            let out = published.as_ref()?.0.path().join("out");
            Some(json!({"dir": out, "entries": case.entries}))
        });
    let list = tempfile::NamedTempFile::new().unwrap();
    serde_json::to_writer(&list, &asked.collect::<Vec<_>>()).unwrap();
    let output = crate::tests::run_js(&HOST.replace("CASES", &json!(list.path()).to_string()));
    let host: Vec<Option<String>> = serde_json::from_slice(&output).unwrap();
    let mut host = host.into_iter();
    let published = published.into_iter();
    published
        .map(|p| p.map(|(_, verdicts)| (verdicts, host.next().unwrap())))
        .collect()
}

/// Compare the host and admission on every entry of every case. A pair the
/// host serves must be refused; a pair it does not serve must be admitted, or
/// refused by the publisher's file rule alone. The compile-time checks also
/// refuse a prefix that names a route's `index.html`, which is such a file.
pub(crate) fn differential(cases: &[Case]) -> Counts {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
    let chunk = cases.len().div_ceil(threads);
    let checked: Vec<Checked> = std::thread::scope(|scope| {
        let chunks = cases.chunks(chunk).enumerate();
        let threads: Vec<_> = chunks
            .map(|(at, cases)| scope.spawn(move || check(cases, at * chunk)))
            .collect();
        threads
            .into_iter()
            .flat_map(|t| t.join().unwrap())
            .collect()
    });
    let mut counts = Counts::default();
    let (mut unpublished, mut unloaded, mut disagreements) = (0, 0, vec![]);
    let (mut router, mut shell) = (0, 0);
    for (case, checked) in cases.iter().zip(checked) {
        let Some((verdicts, digits)) = checked else {
            unpublished += 1;
            continue;
        };
        let Some(digits) = digits else {
            unloaded += 1;
            disagreements.push(format!("{} | host could not load the table", case.row));
            continue;
        };
        router += case.shell.map_or(0, |_| case.entries.len());
        shell += case
            .shell
            .map_or(0, |shell| usize::from(shell) * case.entries.len());
        let verdicts = case.entries.iter().zip(verdicts);
        for (((prefix, entry), (compile, collides)), served) in verdicts.zip(digits.bytes()) {
            let document = *prefix && entry.ends_with("/index.html");
            counts.pairs += 1;
            match (served == b'1', compile, collides) {
                (true, true, _) | (true, _, true) => counts.refused += 1,
                (false, false, false) => counts.accepted += 1,
                (false, compile, true) if !compile || document => counts.exception += 1,
                (served, ..) => disagreements.push(format!(
                    "{} | {} {entry} | host serves {served}, checks refuse {compile}, file rule refuses {collides}",
                    case.row,
                    if *prefix { "prefix" } else { "exact" },
                )),
            }
        }
    }
    println!(
        "pairs generated: {}; refused by both: {}; accepted by both: {}; refused by the exception: {}; pairs in the app with a client router: {router}, of which with a client shell: {shell}; rows the publisher refuses: {unpublished}; tables the host refuses to load: {unloaded}",
        counts.pairs, counts.refused, counts.accepted, counts.exception
    );
    assert!(
        disagreements.is_empty(),
        "{} disagreements:\n{}",
        disagreements.len(),
        disagreements[..disagreements.len().min(40)].join("\n")
    );
    counts
}

/// The run of 100,000 pairs. It builds one publication per row, which
/// exceeds the processor allowance of the units with a budget;
/// `output::` runs the first cases with each commit.
#[test]
#[ignore = "hourly: 100,000 generated pairs of an external entry and a row"]
fn static_host_agrees_on_generated_external_pairs() {
    let counts = differential(&cases(160_000));
    assert!(
        counts.pairs >= 100_000
            && counts.refused * 5 >= counts.pairs
            && counts.accepted * 5 >= counts.pairs,
        "{counts:?}"
    );
}
