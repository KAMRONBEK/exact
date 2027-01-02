//! A script that a save changed must read the same from the last one as it does in full.
use super::*;

const HEAD: &str = "export default function(r){";
/// Every kind of statement that the reader tells apart, each on a line.
const LINES: [&str; 12] = [
    "const a=new Map(),b=[a];",
    "let c=0;",
    "function $df0(x,$c1){return x+c+$c1}",
    "function $dt0_2(f,rows){return rows.map(f)}",
    "const $D=[];",
    "function d1(){return $df0(a,2)}",
    "var [d2,d3]=$dt0_2($df0,[2,\"é\",d1,3,\"total\",d1]);",
    "function view(k){return k?d2(k):{a,c}}",
    "function other(k){let $x=k;return k===1?view(k):window.regionThing}",
    "view(other);",
    "const last=()=>view(c);",
    "return {view,set(v){c=v;({c}=v)}};",
];

fn script(lines: &[&str]) -> String {
    format!("{HEAD}{}}}", lines.join("\n"))
}

/// The last read of `old` turned into one of `new`, and how much of `new` was parsed.
fn reread(old: &str, new: &str) -> (Activation, usize) {
    let mut kept = Kept::default();
    let mut first = read(old).unwrap();
    first.statements.iter_mut().for_each(Statement::settle);
    kept.scripts.insert("view".into(), first);
    let read = Kept::read(Some(&mut kept), "view", new).unwrap();
    (read, kept.parsed)
}

#[track_caller]
fn agrees(old: &str, new: &str) -> usize {
    let (kept, parsed) = reread(old, new);
    assert_eq!(kept, read(new).unwrap(), "from {old}\nto {new}");
    parsed
}

#[test]
fn a_changed_script_reads_as_it_does_in_full() {
    let whole = script(&LINES);
    let replacements = [
        "",
        ";",
        "function added(p){return d3(p)+Math.max(c,p)}",
        "const a=new Set();",
        "let c=1,e;",
        "function view(k){return other(k)}",
        "function view(k,extra){return k}",
        "function $df0($c1,x){return x}",
        "const view=()=>$region;",
        "const Map=1;",
        "added(c)",
        "if(c)view(1);",
        "/* a note */",
        "/* a note */ c++;",
        "var [d2,d3]=$dt0_2($df0,[2,\"count\",d1,3,\"sum\",other]);",
    ];
    for at in 0..LINES.len() {
        for text in replacements {
            let mut replaced = LINES;
            replaced[at] = text;
            let mut inserted = LINES.to_vec();
            inserted.insert(at, text);
            for new in [script(&replaced), script(&inserted)] {
                if read(&new).is_ok() {
                    agrees(&whole, &new);
                    agrees(&new, &whole);
                }
            }
        }
    }
}

#[test]
fn a_changed_script_that_does_not_parse_is_refused() {
    let old = script(&LINES);
    for broken in ["/*", "function added({", "}", "`", "let = ;"] {
        let mut lines = LINES;
        lines[5] = broken;
        let mut kept = Kept::default();
        Kept::read(Some(&mut kept), "view", &old).unwrap();
        assert!(
            Kept::read(Some(&mut kept), "view", &script(&lines)).is_err(),
            "{broken}"
        );
    }
}

#[test]
fn a_save_parses_only_the_statement_it_changed() {
    let views = |label: &str| {
        let views = (0..200).map(|i| {
            let label = if i == 70 { label } else { "A page of the app" };
            format!(
                "function view{i}(k){{return [view{}(k),\"{label}\"]}}\n",
                (i + 1) % 200
            )
        });
        format!("{HEAD}{}}}", views.collect::<String>())
    };
    let (old, new) = (views("before"), views("after the save"));
    assert!(agrees(&old, &new) < 200);
    // The same text again.
    assert!(agrees(&new, &new) < 200);
}

/// The pages of most apps print one script, so the split of an app with more routes reads no more.
#[test]
fn routes_with_one_script_read_it_once() {
    use crate::regions::data_library::share;
    let code = script(&LINES);
    let changed = code.replace("x+c", "x-c");
    let split = |routes: usize| {
        let names: Vec<_> = (0..routes).map(|i| format!("r{i:02}")).collect();
        let mut modules: BTreeMap<_, _> =
            names.iter().map(|n| (n.as_str(), code.clone())).collect();
        modules.insert("other", changed.clone());
        let mut kept = Kept::default();
        let (library, rest) = share(&modules, &[], true, Some(&mut kept))
            .unwrap()
            .unwrap();
        let rest: Vec<_> = rest.into_iter().map(|(n, m)| (n.to_owned(), m)).collect();
        (kept.parsed, library, rest)
    };
    let (few, library, rest) = split(2);
    let (many, same, more) = split(40);
    assert_eq!((few, &library), (many, &same));
    assert!(few < 3 * code.len(), "{few}");
    assert_eq!((rest.len(), more.len()), (3, 41));
    let of = |name: &str| &more.iter().find(|(n, _)| n == name).unwrap().1;
    assert!(more.iter().all(|(n, m)| n == "other" || m == of("r00")));
    assert!(of("other") == &rest[0].1 && of("r00") == &rest[1].1);
    assert_ne!(of("other"), of("r00"));
}
