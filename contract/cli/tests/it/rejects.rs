//! The reject and warning fixtures (`contract/corpus/rejects.txt`, LLP 1004 D6,
//! and `warnings.txt`): each reports exactly its diagnostic id. The compiler
//! diagnostic page (`contract/reference/DIAGNOSTICS.md`) shows the first fixture
//! of each id, and the source's own messages for an id without one.

use super::corpus::Schedule;
use super::messages;
use contract_syntax::fmt::format_canonical;
use std::collections::{BTreeMap, BTreeSet};

struct Fixture {
    id: String,
    source: String,
    report: fn(&str) -> Vec<(String, String)>,
}

fn rejects() -> Vec<Fixture> {
    fixtures("rejects.txt", |source| {
        refusal(source).into_iter().collect()
    })
}

fn warnings() -> Vec<Fixture> {
    fixtures("warnings.txt", |source| {
        let (plan, warnings) = contract::compile_warned(source);
        if plan.is_err() {
            return Vec::new();
        }
        let named = |w: contract::CompileError| (w.id.clone(), w.to_string());
        warnings.into_iter().map(named).collect()
    })
}

fn fixtures(file: &str, report: fn(&str) -> Vec<(String, String)>) -> Vec<Fixture> {
    let path = format!("{}/../corpus/{file}", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(path).unwrap();
    let lines: Vec<_> = text.lines().collect();
    lines
        .split(|line| *line == "---")
        .map(|case| {
            let mut lines = case
                .iter()
                .copied()
                .filter(|l| !l.starts_with('#'))
                .skip_while(|l| l.trim().is_empty());
            let head = lines.next().unwrap_or_default();
            let id = head.strip_prefix("== ").unwrap_or_else(|| {
                panic!("expected `== <id>` at the start of a fixture, got `{head}`")
            });
            let source: Vec<_> = lines.collect();
            assert!(
                !source.iter().any(|line| line.starts_with("== ")),
                "missing `---` after fixture `{id}`"
            );
            Fixture {
                id: id.into(),
                source: source.join("\n") + "\n",
                report,
            }
        })
        .collect()
}

fn refusal(source: &str) -> Option<(String, String)> {
    match contract::compile(source) {
        Err(error) => Some((error.id.clone(), error.to_string())),
        Ok(plan) => match contract::bake(plan, Schedule) {
            Err(error @ contract::BakeError::Lint { id, .. }) => {
                Some((id.into(), error.to_string()))
            }
            Err(error) => panic!("unexpected bake failure for {source:?}: {error}"),
            Ok(_) => None,
        },
    }
}

#[test]
fn reject_fixtures_are_refused_by_exactly_their_id() {
    let rejects = rejects();
    for reject in &rejects {
        let (id, report) =
            refusal(&reject.source).unwrap_or_else(|| panic!("fixture `{}` compiled", reject.id));
        assert_eq!(
            id, reject.id,
            "fixture `{}` was refused as `{id}`: {report}",
            reject.id
        );
    }
    assert!(rejects.len() >= 540, "{} reject fixtures", rejects.len());
}

#[test]
fn warning_fixtures_compile_and_warn_with_their_id() {
    for warning in warnings() {
        let found = (warning.report)(&warning.source);
        assert!(
            found.iter().any(|(id, _)| *id == warning.id),
            "fixture `{}` did not compile with its warning: {found:?}",
            warning.id
        );
    }
}

struct Section {
    title: &'static str,
    prefixes: &'static [&'static str],
    letters: Option<(char, char)>,
}

const fn section(title: &'static str, prefixes: &'static [&'static str]) -> Section {
    Section {
        title,
        prefixes,
        letters: None,
    }
}

const fn range(
    title: &'static str,
    prefixes: &'static [&'static str],
    from: char,
    to: char,
) -> Section {
    Section {
        title,
        prefixes,
        letters: Some((from, to)),
    }
}

impl Section {
    fn holds(&self, id: &str) -> bool {
        self.prefixes.iter().any(|prefix| {
            id.strip_prefix(prefix).is_some_and(|rest| {
                self.letters
                    .is_none_or(|(from, to)| rest.starts_with(|c| (from..=to).contains(&c)))
            })
        })
    }

    fn describe(&self) -> String {
        let named = |p: &&str| match self.letters {
            Some((from, to)) => format!("`{p}{from}*` to `{p}{to}*`"),
            None if p.ends_with('-') => format!("`{p}*`"),
            None => format!("`{p}`"),
        };
        let prefixes: Vec<_> = self.prefixes.iter().map(named).collect();
        prefixes.join(", ")
    }
}

const SECTIONS: &[Section] = &[
    range("Syntax A to K", &["syntax-"], 'a', 'k'),
    range("Syntax L to Z", &["syntax-"], 'l', 'z'),
    range("Types A to L", &["type-"], 'a', 'l'),
    range("Types M to R", &["type-"], 'm', 'r'),
    range("Types S to Z", &["type-"], 's', 'z'),
    section("Analysis", &["analyze-"]),
    section("Routes", &["route-"]),
    range("Lowering A to C", &["lower-"], 'a', 'c'),
    range("Lowering D to L", &["lower-"], 'd', 'l'),
    range("Lowering M to R", &["lower-"], 'm', 'r'),
    range("Lowering S to Z", &["lower-"], 's', 'z'),
    section("Imports and blocks", &["contract-"]),
    section("First frame", &["bake-"]),
    section(
        "App manifests",
        &[
            "manifest-",
            "app-",
            "grant-",
            "intents-",
            "module-",
            "quick-actions-",
            "search-index-",
            "strings-",
        ],
    ),
    section(
        "Hosts and targets",
        &[
            "android-",
            "character-range-",
            "event-field-",
            "event-stream-",
            "focus-",
            "ios-",
            "model-",
            "mouse-",
            "ndjson-",
            "orientationlock-",
            "page-platform-",
            "permission-",
            "screenshot-",
            "send-key-",
            "share-",
            "style-undrawn",
            "surface-",
            "target-",
            "unbounded-",
            "warn-",
            "web-plan-",
        ],
    ),
    section("Design files", &["forma-"]),
    section("Data and sources", &["data-", "source-", "call-"]),
    section(
        "Widgets, watch and terminal",
        &["snapshot-", "watch-", "terminal-"],
    ),
    section(
        "Previews, assertions and tools",
        &[
            "preview-", "assert-", "compile-", "tool-", "fmt-", "lean-", "migrate-",
        ],
    ),
];

const NOT_DIAGNOSTICS: &[&str] = &[
    "app-param",
    "app-token",
    "aria-controls",
    "background-color",
    "button-context",
    "check-calls-apart", // Starts another compile, and is never shown.
    "forma-check",
    "forma-dtcg",
    "module-schema",
    "padding-left",
    "padding-right",
    "position-area",
    "position-try-fallbacks",
    "scroll-snap-type",
    "text-entry",
    "text-transform",
    "time-zone",
    "type-projection-fallback", // A reason in the component census.
];

fn anchor(title: &str) -> String {
    title.to_lowercase().replace(',', "").replace(' ', "-")
}

fn shown(fixture: &Fixture) -> (String, String) {
    let reported = |source: &str| {
        let mut found = (fixture.report)(source).into_iter();
        found.find(|(id, _)| *id == fixture.id).map(|found| found.1)
    };
    if let Ok(source) = format_canonical(&fixture.source) {
        if let Some(report) = reported(&source) {
            return (source, report);
        }
    }
    let report = reported(&fixture.source)
        .unwrap_or_else(|| panic!("fixture `{}` does not report its id", fixture.id));
    (fixture.source.clone(), report)
}

fn context(id: &str) -> String {
    let needs_module = |tag: &str| {
        format!(
            "This example assumes `app.json` lists `{tag}` in `modules`. Without that \
             declaration, the build reports `bake-unknown-module` first.\n\n"
        )
    };
    match id {
        "analyze-handler-shape" => needs_module("step-strip"),
        "lower-hatch-module" | "lower-native-attr" => needs_module("ghostty-terminal"),
        "lower-native-prop" => needs_module("audio-panel"),
        "contract-use-unresolved" => {
            "This example passes source text to `contract::compile` without a file path. When \
             you build a file, the compiler resolves the import relative to that file.\n\n"
                .into()
        }
        _ => String::new(),
    }
}

fn entry(id: &str, fixture: Option<&Fixture>, messages: &BTreeSet<String>) -> String {
    let body = match fixture {
        Some(fixture) => {
            let (source, report) = shown(fixture);
            let context = context(id);
            let report = report.trim_end();
            format!("{context}```contract\n{source}```\n\n```text\n{report}\n```")
        }
        None if messages.is_empty() => {
            "Read the full message for this ID in the compiler output for your program.".into()
        }
        None => {
            let messages: Vec<_> = messages.iter().map(String::as_str).collect();
            format!("```text\n{}\n```", messages.join("\n"))
        }
    };
    format!("\n### `{id}`\n\n{body}\n")
}

fn page(fixtures: &[Fixture], messages: &messages::Messages) -> String {
    let mut out = String::from(
        "# Compiler diagnostic reference\n\n\
         For a [`check.finding`](../../diag/REFERENCE.md#check.finding) message such as \
         `[type-unknown-name] unknown name`, look up the ID in brackets, or run \
         `exact explain type-unknown-name` to read its entry in the terminal. In the output of \
         `contract build app.contract --json`, look for the `id` field. If `exact check` \
         reports the ID directly, as it does for `analyze-read-after-assign`, see the \
         [diagnostic reference](../../diag/REFERENCE.md#compiler).\n\n\
         This reference is generated from `contract/corpus/rejects.txt`, \
         `contract/corpus/warnings.txt` and the compiler's source. An entry with an example \
         shows the first program for that ID and the report from compiling it or baking its \
         first frame. The report includes the line and column when available. For other \
         IDs, the reference shows the messages it can extract from the compiler source. \
         Each `…` stands for a value from your program. Some messages appear only in the \
         compiler output.\n\n\
         Choose a section by ID prefix.\n\n",
    );
    for section in SECTIONS {
        let title = section.title;
        out.push_str(&format!(
            "- [{title}](#{}): {}\n",
            anchor(title),
            section.describe()
        ));
    }
    let mut first = BTreeMap::new();
    for fixture in fixtures {
        first.entry(fixture.id.as_str()).or_insert(fixture);
    }
    let ids: BTreeSet<_> = first
        .keys()
        .copied()
        .chain(messages.keys().map(String::as_str))
        .filter(|id| exact_diag::catalog::find(id).is_none())
        .collect();
    let none = BTreeSet::new();
    for section in SECTIONS {
        out.push_str(&format!("\n## {}\n", section.title));
        if section.prefixes == ["bake-"] {
            out.push_str(
                "\n`exact check` catches the unknown page field during compilation. \
                 The viewport, transport and MIDI examples pass that check and fail when \
                 `contract::bake` prepares the first frame.\n",
            );
        }
        for id in ids.iter().filter(|id| section.holds(id)) {
            let messages = messages.get(*id).unwrap_or(&none);
            out.push_str(&entry(id, first.get(id).copied(), messages));
        }
    }
    out
}

#[test]
fn the_compiler_diagnostic_page_is_current() {
    let mut fixtures = rejects();
    fixtures.extend(warnings());
    let mut messages = messages::read();
    messages.retain(|id, texts| {
        let known = !texts.is_empty() || SECTIONS.iter().any(|section| section.holds(id));
        known && !NOT_DIAGNOSTICS.contains(&id.as_str())
    });
    let ids = fixtures.iter().map(|f| &f.id).chain(messages.keys());
    let holding = |id: &str| SECTIONS.iter().filter(|s| s.holds(id)).count();
    let misplaced: BTreeSet<_> = ids.filter(|id| holding(id) != 1).collect();
    assert!(
        misplaced.is_empty(),
        "each id needs one section in SECTIONS, or a name in NOT_DIAGNOSTICS: {misplaced:?}"
    );
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../reference/DIAGNOSTICS.md");
    let page = page(&fixtures, &messages);
    if std::env::var_os("EXACT_BLESS").is_some() {
        std::fs::write(path, &page).unwrap();
        return;
    }
    let committed = std::fs::read_to_string(path).unwrap_or_default();
    assert!(
        committed == page,
        "contract/reference/DIAGNOSTICS.md is not what the fixtures and the compiler's messages \
         give; regenerate it with \
         `EXACT_BLESS=1 cargo test -p contract --test all behavior::rejects::`"
    );
    let check_message = |id: &str, expected: &str, forbidden: Option<&str>| {
        let texts = messages
            .get(id)
            .unwrap_or_else(|| panic!("missing messages for `{id}`"));
        assert!(
            texts.iter().any(|text| text.contains(expected)),
            "`{id}` missing `{expected}` in {texts:?}"
        );
        if let Some(forbidden) = forbidden {
            assert!(
                !texts.iter().any(|text| text.contains(forbidden)),
                "`{id}` unexpectedly contains `{forbidden}` in {texts:?}"
            );
        }
    };
    check_message(
        "share-file-target",
        "cannot share files yet",
        Some("cannot draw SVG"),
    );
    check_message(
        "contract-members-twice",
        "is already listed by the `members` line",
        Some("lists this file"),
    );
    check_message(
        "contract-members-owner",
        "holds members of",
        Some("lists this file"),
    );
    check_message(
        "forma-axes",
        "a design has at most … axes",
        Some("`when` lines"),
    );
    check_message("manifest-unknown-key", "Remove unknown key", None);
    check_message("manifest-unknown-key", "Replace unknown key", None);
    check_message("manifest-value", "Use ….", None);
    check_message("forma-resolve-batch", "one resolve names at most", None);
    check_message(
        "route-split-empty",
        "`empty=` on split route `…` must name a component",
        None,
    );
    assert!(
        !messages["route-split-empty"].contains("split route `…`"),
        "route-split-empty should not emit bare context string"
    );
    check_message(
        "contract-package-unnamed",
        "outside the app and its `package.json` has no `name`",
        None,
    );
    check_message(
        "contract-module-stream-unsupported",
        "is not admitted from Contract",
        Some("publishedValues"),
    );
    check_message(
        "watch-calc",
        "the watch driver draws boxes at plain lengths",
        None,
    );
    check_message(
        "snapshot-row",
        "remove color-scheme; the widget follows the system's colour scheme",
        None,
    );
    check_message(
        "lower-resource-keep-method",
        "a `POST` whose source says `readonly`",
        None,
    );
    check_message("grant-missing", "answers only under one of", None);
    check_message("snapshot-border", "`…`: use one border", None);
    assert!(
        !messages["snapshot-border"].contains(
            "use one border for all four sides, with one width, one colour and a solid, dashed, dotted or none style"
        ),
        "snapshot-border should not include unprefixed fragment"
    );
    check_message("snapshot-color", "`…`: use an sRGB colour", None);
}
