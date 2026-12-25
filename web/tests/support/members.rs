//! Sources of the covered membership pages, and the reader each page must select.

use super::*;
use std::collections::{BTreeMap, BTreeSet};

/// A shared visit template reads one membership version per route arm. A deeper test, an ordinary
/// record collection and a single arm keep the ordinary reader.
pub fn member_reader_failure(name: &str, root: &Path) -> Option<String> {
    let ordinary = [
        "member-deep-",
        "member-ordinary-panels-",
        "member-gates-",
        // Release moves the deeper test of these pages into a route module.
        "member-request-dev",
        "member-request-distinct-dev",
    ]
    .iter()
    .any(|kind| name.starts_with(kind));
    let modules = std::fs::read_dir(root.join("regions"))
        .into_iter()
        .flatten();
    let scripts: Vec<_> = modules
        .map(|module| module.unwrap().path())
        .chain([root.join("index.html")])
        .map(|script| std::fs::read_to_string(script).unwrap())
        .collect();
    // A module declares its own helpers and shares the others, so its text comes first.
    let pages: Vec<_> = scripts
        .iter()
        .map(|script| script.clone() + &scripts.concat())
        .collect();
    let panes: Vec<_> = std::iter::zip(&pages, &scripts)
        .flat_map(|(page, script)| covered_panes(page, script.len()).map(move |pane| (page, pane)))
        .collect();
    // A pane keeps its members while its version stays equal, so the version of a route arm holds
    // what the members of that arm read.
    let holds = |(page, [version, members]): &(&String, [&str; 2])| {
        let versions = version_arms(page, version);
        ["'p|'+", "'l|'+"].iter().any(|key| members.contains(key))
            && member_arms(page, members, arm(version))
                .iter()
                .all(|(name, read)| {
                    versions
                        .get(name)
                        .unwrap_or(&versions[""])
                        .is_superset(read)
                })
    };
    if let Some((_, pane)) = panes.iter().find(|pane| !holds(pane)) {
        return Some(format!(
            "{name}: the version and members of a pane are {pane:?}"
        ));
    }
    if panes.is_empty() {
        return Some(format!("{name}: no covered pane"));
    }
    // Only an arm's own version tests the visit before it tests `m`.
    let per_arm = scripts.iter().any(|script| script.contains("?m?"));
    (per_arm == ordinary).then(|| {
        format!(
            "{name}: selects a membership version per arm: {per_arm}, expected {}",
            !ordinary
        )
    })
}

/// The route name of the visit, which each arm tests. A visit in a tab stands one loop deeper.
fn arm(version: &str) -> &'static str {
    ["items[1][1]", "items[0][1]"]
        .into_iter()
        .find(|name| version.contains(name))
        .unwrap_or("items[0][1]")
}

/// The inputs of a version for a covered page, by route arm. The empty name stands for any other
/// arm.
fn version_arms(page: &str, code: &str) -> BTreeMap<String, BTreeSet<String>> {
    let code = &code.replace("m ?", "m?");
    // A covered page's list comes first, and the list of the page on top after it.
    let covered = |list: &str| inputs(page, list.split("]:[").next().unwrap());
    let mut found = BTreeMap::new();
    for piece in code.split(arm(code)).skip(1) {
        let Some((names, list)) = piece.split_once("?m?") else {
            continue;
        };
        let names = match names.strip_prefix(" in ") {
            // The arms that share a list stand in a table, which a shared module can declare.
            Some(table) => {
                let table = table.rsplit('.').next().unwrap();
                let (_, table) = page
                    .split_once(&format!("{table}={{__proto__:null,"))
                    .unwrap_or_else(|| panic!("no table of arms {table} in {code}"));
                table.split_once('}').unwrap().0
            }
            None => names,
        };
        for name in names.split('"').skip(1).step_by(2) {
            found.insert(name.to_owned(), covered(list));
        }
    }
    // More than two lists are taken out of one, and what every arm reads follows them.
    let common = match code.rsplit_once(",...n") {
        Some((_, common)) => inputs(page, common),
        None => code
            .rsplit_once("m?[")
            .map_or_else(|| inputs(page, code), |(_, list)| covered(list)),
    };
    for inputs in found.values_mut() {
        inputs.extend(common.iter().cloned());
    }
    found.insert(String::new(), common);
    found
}

/// What each route arm of a members callback reads. Code outside the arms belongs to every arm.
fn member_arms(page: &str, code: &str, arm: &str) -> BTreeMap<String, BTreeSet<String>> {
    let mut pieces = code.split(arm);
    let mut found = BTreeMap::from([(String::new(), inputs(page, pieces.next().unwrap()))]);
    for piece in pieces {
        let name = piece
            .strip_prefix("===\"")
            .and_then(|p| p.split('"').next());
        found
            .entry(name.unwrap_or_default().to_owned())
            .or_insert_with(BTreeSet::new)
            .extend(inputs(page, piece));
    }
    found
}

/// The states, resources and component states that a piece of a page's script reads, also through
/// a derive.
fn inputs(page: &str, code: &str) -> BTreeSet<String> {
    let digits = |text: &str| text.parse::<u32>().is_ok();
    let mut found = BTreeSet::new();
    let mut derives = BTreeSet::new();
    let mut pending = vec![code];
    while let Some(code) = pending.pop() {
        let mut words = code.split(|c: char| !c.is_ascii_alphanumeric() && !"_$.".contains(c));
        while let Some(word) = words.next() {
            // A route module reads what a turn changes through its context.
            let word = word.strip_prefix("$c.").unwrap_or(word);
            let name = word.split('.').next().unwrap();
            if word == "resources" {
                found.insert(format!("resources[{}]", words.next().unwrap()));
            } else if matches!(word, "routeLocal" | "bindingVersions") {
                found.insert(format!("bindingVersions[{}]", words.next().unwrap()));
            } else if name.strip_prefix('s').is_some_and(digits) {
                found.insert(name.to_owned());
            } else if name.strip_prefix('d').is_some_and(digits) && derives.insert(name) {
                pending.extend(function(page, name));
            }
        }
    }
    found
}

/// The text of a declared function, up to the next one.
fn function<'a>(page: &'a str, name: &str) -> Option<&'a str> {
    let (_, rest) = page.split_once(&format!("function {name}("))?;
    rest.split("}function ").next()
}

/// The version and the members callback of each covered pane in the first `length` bytes, the
/// second and fourth arguments after its key. A shared callback stands for its body.
fn covered_panes(page: &str, length: usize) -> impl Iterator<Item = [&str; 2]> {
    let pane = move |(at, _): (usize, &str)| {
        let args = &page[at + ",k,".len()..];
        let (mut depth, mut quote, mut start, mut found) = (0, None, 0, Vec::new());
        for (i, c) in args.char_indices() {
            match c {
                _ if quote.is_some() => quote = quote.filter(|&open| open != c),
                '"' | '\'' | '`' => quote = Some(c),
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' if depth > 0 => depth -= 1,
                ',' | ')' if depth == 0 && found.len() < 4 => {
                    found.push(&args[start..i]);
                    start = i + 1;
                }
                _ if found.len() == 4 => break,
                _ => {}
            }
        }
        [found[1], found[3]].map(|callback| function(page, callback).unwrap_or(callback))
    };
    page[..length].match_indices(",k,!(").map(pane)
}

#[test]
fn member_inputs_are_read_through_contexts_properties_and_derives() {
    let page = "function d1(k){return s2.length}function j3(k){return s4}";
    let read = inputs(page, "$c.s0.filter(v=>v)[d1(k)]+$c.resources[5].value.s6");
    assert_eq!(Vec::from_iter(read), ["resources[5]", "s0", "s2"]);
}

#[test]
fn seeded_member_readers_on_the_wrong_page_are_refused() {
    let shared = include_str!("../fixtures/covered-shared.contract");
    for (source, own, other) in [
        (shared, "member-shared-release", "member-gates-1-release"),
        (
            &gated_members(1),
            "member-gates-1-release",
            "member-shared-release",
        ),
    ] {
        publish_with(&format!("seeded-{own}"), source, false, |out| {
            assert_eq!(member_reader_failure(own, out), None);
            assert!(member_reader_failure(other, out)
                .unwrap()
                .starts_with(other));
            let page = out.join("index.html");
            let html = std::fs::read_to_string(&page).unwrap();
            // The arguments of the pane: its version, its rows and its members.
            let pane = html.find(",k,!(").unwrap();
            let (head, rest) = html[pane..].split_once("),j").unwrap();
            let (names, tail) = rest.split_once(",items)").unwrap();
            let [version, rows, members] = names.split(',').collect::<Vec<_>>()[..] else {
                panic!("{names}");
            };
            let mut seeds = [
                format!("j{version},{rows},null"),
                format!("j{version},{rows},()=>[]"),
                format!("()=>[],{rows},{members}"),
            ]
            .map(|seed| format!("{}{head}),{seed},items){tail}", &html[..pane]))
            .to_vec();
            // The version of the page on top still names the resource and the component's state.
            for (input, lost) in [
                ("?m?[resources[0].value,", "?m?["),
                ("?m?[bindingVersions[9],", "?m?["),
            ] {
                if own == "member-shared-release" {
                    assert_eq!(html.matches(input).count(), 1, "{input}");
                    seeds.push(html.replace(input, lost));
                }
            }
            for seed in seeds {
                std::fs::write(&page, seed).unwrap();
                assert!(member_reader_failure(own, out)
                    .unwrap()
                    .contains("the version and members of a pane"));
            }
        });
    }
}

#[test]
fn seeded_member_readers_of_a_route_module_are_refused() {
    let source = include_str!("../fixtures/covered-request.contract");
    publish_with("seeded-member-request", source, false, |out| {
        let name = "member-request-release";
        assert_eq!(member_reader_failure(name, out), None);
        // The version of the `detail` and `home` arms names the state of their gates.
        let input = "?m?[$c.s0,";
        let modules = std::fs::read_dir(out.join("regions")).unwrap();
        let (module, code) = modules
            .map(|module| module.unwrap().path())
            .map(|module| (module.clone(), std::fs::read_to_string(module).unwrap()))
            .find(|(_, code)| code.contains(input))
            .unwrap();
        std::fs::write(module, code.replace(input, "?m?[")).unwrap();
        assert!(member_reader_failure(name, out)
            .unwrap()
            .contains("the version and members of a pane"));
    });
}

pub fn member_selector(arms: usize, distinct: bool) -> String {
    use std::fmt::Write;
    let mut source = String::from("routes nav:\n  tab zhome \"/\"");
    source.push_str(if arms > 1 { ":\n" } else { "\n" });
    for arm in 1..arms {
        writeln!(source, "    arm{arm:02} \"/arm{arm:02}\"").unwrap();
    }
    source.push_str(
        r#"  tab away "/away"
  notfound

component App:
  state count = 0
  state enabled = true
"#,
    );
    if distinct {
        for gate in 1..arms {
            writeln!(source, "  state enabled{gate} = true").unwrap();
        }
    }
    source.push_str(
        r#"  action visit(path: string):
    nav = push(nav, path)
  action cover:
    nav = select(nav, "away")
  action increment:
    count = count + 1
  action toggle:
    enabled = !enabled
"#,
    );
    if distinct {
        for gate in 1..arms {
            writeln!(
                source,
                "  action toggle{gate}:\n    enabled{gate} = !enabled{gate}"
            )
            .unwrap();
        }
    }
    source.push_str(
        r#"  view:
    main navigationKey=`${top(nav).id}`:
      button press=cover testId="away":
        text "Cover"
      button press=increment testId="increment":
        text "Increment"
      button press=toggle testId="toggle":
        text "Toggle"
      text `${count}` testId="count"
"#,
    );
    for arm in 1..arms {
        writeln!(
            source,
            "      button press=visit(\"/arm{arm:02}\") testId=\"go-{arm}\":\n        text \"Open\""
        )
        .unwrap();
        if distinct {
            writeln!(
                source,
                "      button press=toggle{arm} testId=\"toggle-{arm}\":\n        text \"Toggle {arm}\""
            )
            .unwrap();
        }
    }
    source.push_str("      for tab in nav.tabs key=tab.name:\n        for visit in tab.stack key=visit.id:\n          column navigationKey=`${visit.id}`:\n");
    for arm in (1..arms).chain([0]) {
        let name = if arm == 0 {
            "zhome".into()
        } else {
            format!("arm{arm:02}")
        };
        let gate = if distinct && arm != 0 {
            format!("enabled{arm}")
        } else {
            "enabled".into()
        };
        writeln!(
            source,
            r#"            if visit.name == "{name}":
              text `${{count}}`
              if {gate}:
                for row in [0] key=row:
                  text "{name}" testId=`visit-${{visit.id}}`"#
        )
        .unwrap();
    }
    source
}

pub fn stack_members(source: &str) -> String {
    let stack = replace_fixture(
        source,
        "  tab home \"/\"\n  tab search \"/search\"",
        "  home \"/\" render=build:\n    search \"/search\" render=build",
    );
    let stack = replace_fixture(
        &stack,
        "    nav = select(nav, name)",
        "    nav = name == \"home\" ? back(nav) : push(nav, \"/search\")",
    );
    stack_visit_loop(&stack)
}

pub fn stack_visit_loop(source: &str) -> String {
    let tabs =
        "      for tab in nav.tabs key=tab.name:\n        for visit in tab.stack key=visit.id:\n";
    assert_eq!(source.matches(tabs).count(), 1);
    let (root, views) = source.split_once(tabs).unwrap();
    let end = views
        .lines()
        .take_while(|line| line.starts_with("          "))
        .map(|line| line.len() + 1)
        .sum();
    let (visits, rest) = views.split_at(end);
    let visits = visits
        .lines()
        .map(|line| &line[2..])
        .collect::<Vec<_>>()
        .join("\n");
    format!("{root}      for visit in stack(nav) key=visit.id:\n{visits}\n{rest}")
}

pub fn window_members(source: &str) -> String {
    let viewport = replace_fixture(
        source,
        "component App:\n",
        "type Window = {\n  height: number,\n}\n\ncomponent App:\n  resource window = exactViewport() as shape Window\n",
    );
    let viewport = replace_fixture(
        &viewport,
        "for row in members key=",
        "for row in members.slice(0, window.height >= 600 ? 8 : 1) key=",
    );
    replace_fixture(
        &viewport,
        "      text `${rows.length}` testId=\"loaded\"",
        "      text `${rows.length}` testId=\"loaded\"\n      text (window.height >= 600 ? \"tall\" : \"short\") testId=\"height\"",
    )
}

pub fn gated_members(gates: usize) -> String {
    let mut source = include_str!("../fixtures/covered-gates.contract").to_owned();
    for i in 0..gates {
        source = replace_fixture(
            &source,
            "  state count = 0",
            &format!("  state gate{i} = true\n  state count = 0"),
        );
        source.push_str(&format!(
            "                if gate{i}:\n                  for id in [0] key=id:\n                    button press=increment testId=`row-${{id + {i}}}`:\n                      text `${{id}}`\n"
        ));
    }
    source
}
