//! Plural and select messages (LLP 1060 §3). Each arm is baked as a plain text under a key of its
//! own, and the call computes the key from its value and the table's language. A host reads the
//! chosen text as it reads any other.

use contract_types::strings::Strings;
use exact_plan::i18n::{compile_message, ArmKey, Message};
use exact_plan::{asm::Asm, builder::PlanBuilder, Opcode, SlotsId, Stdlib};
use std::collections::BTreeMap;

/// The cardinal plural rules of CLDR 48: when a number has a category other than `other`. A
/// language that is not listed has `one` for 1.
///
/// `n` is the absolute value, and a range such as `n = 2..4` holds for whole numbers only.
/// `t = 1` holds when the printed number ends so. It replaces CLDR's conditions on fraction digits.
const RULES: &[(&str, &[(&str, &str)])] = &[
    (
        "bm bo dz hnj id ig ii in ja jbo jv jw kde kea km ko lkt lo ms my nqo osa \
         sah ses sg su th to tpi vi wo yo yue zh",
        &[],
    ),
    (
        "am as bn doi fa gu hi kn kok pcm zu",
        &[("one", "n < 1 or n = 1")],
    ),
    ("ff hy kab", &[("one", "n < 2")]),
    ("si", &[("one", "n = 0,1 or n < 1 and t = 0.1,0.01,0.001")]),
    ("ak bho csw guw ln mg nso pa ti wa", &[("one", "n = 0,1")]),
    ("tzm", &[("one", "n = 0,1 or n = 11..99")]),
    ("da", &[("one", "n = 1 or n < 2 and n % 1 != 0")]),
    ("is mk", &[("one", "t = 1 and t != 11")]),
    ("ceb fil tl", &[("one", "t != 4,6,9")]),
    (
        "lv prg",
        &[
            (
                "zero",
                "n % 10 = 0 or n % 100 = 11..19 \
                 or t = .11,.12,.13,.14,.15,.16,.17,.18,.19",
            ),
            (
                "one",
                "n % 10 = 1 and n % 100 != 11 or n % 1 != 0 and t = 1 and t != .11",
            ),
        ],
    ),
    ("lag", &[("zero", "n = 0"), ("one", "n < 2 and n != 0")]),
    ("blo cv ksh", &[("zero", "n = 0"), ("one", "n = 1")]),
    (
        "he iw",
        &[("one", "n = 1 or n < 1 and n != 0"), ("two", "n = 2")],
    ),
    (
        "iu naq sat se sma smi smj smn sms",
        &[("one", "n = 1"), ("two", "n = 2")],
    ),
    ("shi", &[("one", "n < 1 or n = 1"), ("few", "n = 2..10")]),
    (
        "mo ro",
        &[
            ("one", "n = 1"),
            ("few", "n = 0 or n % 1 != 0 or n != 1 and n % 100 = 1..19"),
        ],
    ),
    (
        "bs hr sh sr",
        &[
            ("one", "t = 1 and t != 11"),
            ("few", "t = 2,3,4 and t != 12,13,14"),
        ],
    ),
    (
        "fr pt",
        &[("one", "n < 2"), ("many", "n != 0 and n % 1000000 = 0")],
    ),
    (
        "ca es it lld pt-pt scn vec",
        &[("one", "n = 1"), ("many", "n != 0 and n % 1000000 = 0")],
    ),
    (
        "gd",
        &[
            ("one", "n = 1,11"),
            ("two", "n = 2,12"),
            ("few", "n = 3..10,13..19"),
        ],
    ),
    (
        "sl",
        &[
            ("one", "n % 100 = 1"),
            ("two", "n % 100 = 2"),
            ("few", "n % 100 = 3..4 or n % 1 != 0"),
        ],
    ),
    (
        "dsb hsb",
        &[
            ("one", "n % 100 = 1 or t = 01,.1"),
            ("two", "n % 100 = 2 or t = 02,.2"),
            ("few", "n % 100 = 3..4 or t = 03,04,.3,.4"),
        ],
    ),
    (
        "cs sk",
        &[
            ("one", "n = 1"),
            ("few", "n = 2..4"),
            ("many", "n % 1 != 0"),
        ],
    ),
    (
        "pl",
        &[
            ("one", "n = 1"),
            ("few", "n % 10 = 2..4 and n % 100 != 12..14"),
            (
                "many",
                "n != 1 and n % 10 = 0..1 or n % 10 = 5..9 or n % 100 = 12..14",
            ),
        ],
    ),
    (
        "be ru uk",
        &[
            ("one", "n % 10 = 1 and n % 100 != 11"),
            ("few", "n % 10 = 2..4 and n % 100 != 12..14"),
            ("many", "n % 10 = 0 or n % 10 = 5..9 or n % 100 = 11..14"),
        ],
    ),
    (
        "lt",
        &[
            ("one", "n % 10 = 1 and n % 100 != 11..19"),
            ("few", "n % 10 = 2..9 and n % 100 != 11..19"),
            ("many", "n % 1 != 0"),
        ],
    ),
    (
        "br",
        &[
            ("one", "n % 10 = 1 and n % 100 != 11,71,91"),
            ("two", "n % 10 = 2 and n % 100 != 12,72,92"),
            ("few", "n % 10 = 3..4,9 and n % 100 != 10..19,70..79,90..99"),
            ("many", "n != 0 and n % 1000000 = 0"),
        ],
    ),
    (
        "mt",
        &[
            ("one", "n = 1"),
            ("two", "n = 2"),
            ("few", "n = 0 or n % 100 = 3..10"),
            ("many", "n % 100 = 11..19"),
        ],
    ),
    (
        "ga",
        &[
            ("one", "n = 1"),
            ("two", "n = 2"),
            ("few", "n = 3..6"),
            ("many", "n = 7..10"),
        ],
    ),
    (
        "gv",
        &[
            ("one", "n % 10 = 1"),
            ("two", "n % 10 = 2"),
            ("few", "n % 20 = 0"),
            ("many", "n % 1 != 0"),
        ],
    ),
    (
        "kw",
        &[
            ("zero", "n = 0"),
            ("one", "n = 1"),
            (
                "two",
                "n % 100 = 2,22,42,62,82 \
                 or n % 1000 = 0 and n % 100000 = 1000..20000,40000,60000,80000 \
                 or n % 1000000 = 100000",
            ),
            ("few", "n % 100 = 3,23,43,63,83"),
            ("many", "n != 1 and n % 100 = 1,21,41,61,81"),
        ],
    ),
    (
        "ar ars",
        &[
            ("zero", "n = 0"),
            ("one", "n = 1"),
            ("two", "n = 2"),
            ("few", "n % 100 = 3..10"),
            ("many", "n % 100 = 11..99"),
        ],
    ),
    (
        "cy",
        &[
            ("zero", "n = 0"),
            ("one", "n = 1"),
            ("two", "n = 2"),
            ("few", "n = 3"),
            ("many", "n = 6"),
        ],
    ),
];

/// The ordinal rules of CLDR 49, for 1st and 2nd. A language that is not listed has only `other`.
/// `i` is the integer part of the absolute value.
const ORDINAL_RULES: &[(&str, &[(&str, &str)])] = &[
    ("bal fil fr ga hy lo mo ms ro tl vi", &[("one", "n = 1")]),
    ("hu", &[("one", "n = 1,5")]),
    ("es", &[("one", "n % 10 = 1,3 and n % 100 != 11")]),
    ("af", &[("few", "i % 100 = 2..19")]),
    ("ne", &[("one", "n = 1..4")]),
    ("sv", &[("one", "n % 10 = 1,2 and n % 100 != 11,12")]),
    ("be", &[("few", "n % 10 = 2,3 and n % 100 != 12,13")]),
    ("uk", &[("few", "n % 10 = 3 and n % 100 != 13")]),
    ("tk", &[("few", "n % 10 = 6,9 or n = 10")]),
    ("kk", &[("many", "n % 10 = 6,9 or n % 10 = 0 and n != 0")]),
    ("it lld sc vec", &[("many", "n = 8,11,80,800")]),
    ("lij scn", &[("many", "n = 8,11,80..89,800..899")]),
    (
        "ka",
        &[
            ("one", "i = 1"),
            ("many", "i = 0 or i % 100 = 2..20,40,60,80"),
        ],
    ),
    (
        "sq",
        &[("one", "n = 1"), ("many", "n % 10 = 4 and n % 100 != 14")],
    ),
    (
        "kw",
        &[
            ("one", "n % 100 = 1..4,21..24,41..44,61..64,81..84"),
            ("many", "n % 100 = 5"),
        ],
    ),
    (
        "en",
        &[
            ("one", "n % 10 = 1 and n % 100 != 11"),
            ("two", "n % 10 = 2 and n % 100 != 12"),
            ("few", "n % 10 = 3 and n % 100 != 13"),
        ],
    ),
    (
        "bg",
        &[
            ("one", "i % 10 = 1 and i % 100 != 11"),
            ("two", "i % 10 = 2 and i % 100 != 12"),
            ("few", "i % 10 = 3,4 and i % 100 != 13,14"),
        ],
    ),
    (
        "mk",
        &[
            ("one", "i % 10 = 1 and i % 100 != 11"),
            ("two", "i % 10 = 2 and i % 100 != 12"),
            ("many", "i % 10 = 7,8 and i % 100 != 17,18"),
        ],
    ),
    (
        "kok mr",
        &[("one", "n = 1"), ("two", "n = 2,3"), ("few", "n = 4")],
    ),
    (
        "gd",
        &[
            ("one", "n = 1,11"),
            ("two", "n = 2,12"),
            ("few", "n = 3,13"),
        ],
    ),
    (
        "ca",
        &[("one", "n = 1,3"), ("two", "n = 2"), ("few", "n = 4")],
    ),
    (
        "az",
        &[
            ("one", "i % 10 = 1,2,5,7,8 or i % 100 = 20,50,70,80"),
            (
                "few",
                "i % 10 = 3,4 or i % 1000 = 100,200,300,400,500,600,700,800,900",
            ),
            ("many", "i = 0 or i % 10 = 6 or i % 100 = 40,60,90"),
        ],
    ),
    (
        "gu hi",
        &[
            ("one", "n = 1"),
            ("two", "n = 2,3"),
            ("few", "n = 4"),
            ("many", "n = 6"),
        ],
    ),
    (
        "as bn",
        &[
            ("one", "n = 1,5,7..10"),
            ("two", "n = 2,3"),
            ("few", "n = 4"),
            ("many", "n = 6"),
        ],
    ),
    (
        "or",
        &[
            ("one", "n = 1,5,7..9"),
            ("two", "n = 2,3"),
            ("few", "n = 4"),
            ("many", "n = 6"),
        ],
    ),
    (
        "cy",
        &[
            ("zero", "n = 0,7..9"),
            ("one", "n = 1"),
            ("two", "n = 2"),
            ("few", "n = 3,4"),
            ("many", "n = 5,6"),
        ],
    ),
    (
        "blo",
        &[("zero", "i = 0"), ("one", "i = 1"), ("few", "i = 2..6")],
    ),
];

type Rules = &'static [(&'static str, &'static str)];

fn rules(locale: &str, ordinal: bool) -> Rules {
    let tag = locale.to_ascii_lowercase();
    let language = tag.split('-').next().unwrap_or_default();
    [&tag, language]
        .iter()
        .find_map(|name| {
            let listed = |(names, _): &&(&str, Rules)| names.split(' ').any(|n| n == *name);
            match ordinal {
                true => ORDINAL_RULES.iter().find(listed),
                false => RULES.iter().find(listed),
            }
        })
        .map_or_else(
            || match ordinal {
                true => &[][..],
                false => &[("one", "n = 1")],
            },
            |(_, rules)| rules,
        )
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Test {
    Number(i64),
    Text(String),
    Category(&'static str),
    /// `other`, although the message has no arm for these categories of the language.
    Other(Vec<&'static str>),
}

/// The texts of one catalog entry, and the tests that lead to each. The entry's own key has the
/// text for a value that no test takes.
#[derive(Default)]
pub(crate) struct Arms<'a> {
    tests: Vec<(Test, String)>,
    pub(crate) texts: Vec<(String, &'a str)>,
}

pub(crate) fn arms<'a>(key: &str, locale: &str, text: &'a str) -> Arms<'a> {
    // The loader refused every message that does not compile.
    let Ok(Message::Match { arms, ordinal, .. }) = compile_message(text) else {
        return Arms {
            texts: vec![(key.to_owned(), text)],
            ..Default::default()
        };
    };
    let text = |at| {
        arms.iter()
            .find(|(key, _)| *key == at)
            .map(|(_, text)| *text)
    };
    let mut out = Arms::default();
    let mut arm = |test, name: &str, text| {
        let key = format!("{key}\u{1f}{name}");
        out.tests.push((test, key.clone()));
        out.texts.push((key, text));
    };
    for (key, text) in &arms {
        match key {
            ArmKey::Number(n) => arm(Test::Number(*n), &n.to_string(), text),
            ArmKey::Text(value) => arm(Test::Text((*value).to_owned()), value, text),
            ArmKey::Category(_) | ArmKey::Any => {}
        }
    }
    let mut missing = Vec::new();
    for (category, rule) in rules(locale, ordinal) {
        match text(ArmKey::Category(category)) {
            Some(text) => arm(Test::Category(rule), category, text),
            None => missing.push(*rule),
        }
    }
    let mut rest = text(ArmKey::Any);
    match text(ArmKey::Category("other")) {
        Some(other) if missing.is_empty() => rest = Some(other),
        Some(other) => arm(Test::Other(missing), "other", other),
        None => {}
    }
    out.texts.push((key.to_owned(), rest.unwrap_or_default()));
    out
}

/// Changed table entries when the same checked calls and selector still apply (LLP 1060 §3).
pub fn message_edits<'a>(
    key: &str,
    locale: &str,
    before: &'a str,
    after: &'a str,
) -> Option<Vec<(String, &'a str, &'a str)>> {
    let signature = |message: Message<'a>| {
        let mut names = message.placeholders();
        names.sort_unstable();
        names.dedup();
        let selector = match message {
            Message::Simple(_) => None,
            Message::Match {
                selector, number, ..
            } => Some((selector, number)),
        };
        (names, selector)
    };
    if signature(compile_message(before).ok()?) != signature(compile_message(after).ok()?) {
        return None;
    }
    let old = arms(key, locale, before);
    let new = arms(key, locale, after);
    // The tests also name each selected arm. The remaining entry always has the original key.
    if old.tests != new.tests {
        return None;
    }
    Some(
        old.texts
            .into_iter()
            .zip(new.texts)
            .filter_map(|((key, from), (_, to))| (from != to).then_some((key, from, to)))
            .collect(),
    )
}

/// The value that a message chooses by: a local with the value, one with its absolute value for
/// a plural, and whether it is a string already.
pub(crate) struct Selector {
    pub(crate) value: u16,
    pub(crate) size: Option<u16>,
    pub(crate) text: bool,
}

/// How the tables choose a text for one key, with the tables that choose alike.
pub(crate) struct Choice<'a> {
    pub(crate) selector: &'a str,
    pub(crate) plural: bool,
    groups: Vec<(Vec<(Test, String)>, Vec<&'a str>)>,
}

/// `None` when every table has one text for `key`.
pub(crate) fn choice<'a>(strings: &'a Strings, key: &str) -> Option<Choice<'a>> {
    let base = &strings.base_table()[key];
    let mut selector = None;
    let mut groups: BTreeMap<_, Vec<&str>> = BTreeMap::new();
    for (locale, table) in &strings.tables {
        // A table without the key shows the base's text, chosen as the base chooses it.
        let (locale_of_text, text) = match table.get(key) {
            Some(text) => (locale, text),
            None => (&strings.base, base),
        };
        if let Ok(Message::Match { selector: name, .. }) = compile_message(text) {
            selector = Some(name);
        }
        let tests = arms(key, locale_of_text, text).tests;
        groups.entry(tests).or_default().push(locale);
    }
    let mut groups: Vec<_> = groups.into_iter().collect();
    groups.sort_by_key(|(_, locales)| locales.len());
    let mut tests = groups.iter().flat_map(|(tests, _)| tests).peekable();
    tests.peek()?;
    let plural = tests.any(|(test, _)| matches!(test, Test::Category(_) | Test::Other(_)));
    Some(Choice {
        selector: selector?,
        plural,
        groups,
    })
}

impl Choice<'_> {
    /// Leave the key of the chosen text on the stack.
    pub(crate) fn emit(
        &self,
        key: &str,
        locale: SlotsId,
        at: &Selector,
        asm: &mut Asm,
        b: &mut PlanBuilder,
    ) {
        let mut ends = Vec::new();
        let (common, others) = self.groups.split_last().expect("a table");
        for (tests, locales) in others {
            fold(asm, locales, true, &mut |asm, name| {
                asm.load_slot(locale).str(b.str(name)).simple(Opcode::Eq);
            });
            let (next, end) = (asm.label(), asm.label());
            asm.jump_if_false(next);
            arm(key, tests, at, asm, b);
            asm.jump(end).place(next);
            ends.push(end);
        }
        arm(key, &common.0, at, asm, b);
        for end in ends {
            asm.place(end);
        }
    }
}

fn arm(key: &str, tests: &[(Test, String)], at: &Selector, asm: &mut Asm, b: &mut PlanBuilder) {
    let mut ends = Vec::new();
    for (test, text) in tests {
        match test {
            Test::Number(n) => {
                asm.load_local(at.value)
                    .number(*n as f64)
                    .simple(Opcode::Eq);
            }
            Test::Text(value) => {
                asm.load_local(at.value);
                if !at.text {
                    asm.call(Stdlib::ToString);
                }
                asm.str(b.str(value)).simple(Opcode::Eq);
            }
            Test::Category(rule) => holds(asm, b, rule, at),
            Test::Other(rules) => {
                fold(asm, rules, true, &mut |asm, rule| holds(asm, b, rule, at));
                asm.simple(Opcode::Not);
            }
        }
        let (next, end) = (asm.label(), asm.label());
        asm.jump_if_false(next)
            .str(b.str(text))
            .jump(end)
            .place(next);
        ends.push(end);
    }
    asm.str(b.str(key));
    for end in ends {
        asm.place(end);
    }
}

/// Whether any of the tests holds, or whether all of them do.
fn fold<T>(asm: &mut Asm, tests: &[T], any: bool, emit: &mut dyn FnMut(&mut Asm, &T)) {
    let [test, rest @ ..] = tests else {
        return;
    };
    emit(asm, test);
    if rest.is_empty() {
        return;
    }
    let (other, end) = (asm.label(), asm.label());
    asm.jump_if_false(other);
    if any {
        asm.bool(true).jump(end).place(other);
        fold(asm, rest, any, emit);
    } else {
        fold(asm, rest, any, emit);
        asm.jump(end).place(other).bool(false);
    }
    asm.place(end);
}

fn holds(asm: &mut Asm, b: &mut PlanBuilder, rule: &str, at: &Selector) {
    let size = at.size.expect("a plural reads the absolute value");
    let any: Vec<_> = rule.split(" or ").collect();
    fold(asm, &any, true, &mut |asm, all| {
        let all: Vec<_> = all.split(" and ").collect();
        fold(asm, &all, false, &mut |asm, test| {
            relation(asm, b, test, size)
        });
    });
}

fn relation(asm: &mut Asm, b: &mut PlanBuilder, test: &str, size: u16) {
    let number = |text: &str| text.parse::<f64>().expect("a number in a plural rule");
    let words: Vec<_> = test.split(' ').collect();
    let (left, op, right) = (
        &words[..words.len() - 2],
        words[words.len() - 2],
        words[words.len() - 1],
    );
    let value = |asm: &mut Asm| {
        asm.load_local(size);
        if left[0] == "i" {
            asm.call(Stdlib::Floor);
        }
        if let [_, "%", modulus] = left {
            asm.number(number(modulus)).simple(Opcode::Rem);
        }
    };
    if op == "<" {
        value(asm);
        asm.number(number(right)).simple(Opcode::Lt);
        return;
    }
    let right: Vec<_> = right.split(',').collect();
    fold(asm, &right, true, &mut |asm, one| {
        if left == ["t"] {
            asm.load_local(size).call(Stdlib::ToString);
            asm.str(b.str(one)).call(Stdlib::EndsWith);
        } else if let Some((low, high)) = one.split_once("..") {
            fold(
                asm,
                &[Opcode::Ge, Opcode::Le, Opcode::Rem],
                false,
                &mut |asm, op| {
                    value(asm);
                    asm.number(match op {
                        Opcode::Ge => number(low),
                        Opcode::Le => number(high),
                        _ => 1.0,
                    })
                    .simple(*op);
                    if *op == Opcode::Rem {
                        asm.number(0.0).simple(Opcode::Eq);
                    }
                },
            );
        } else {
            value(asm);
            asm.number(number(one)).simple(Opcode::Eq);
        }
    });
    if op == "!=" {
        asm.simple(Opcode::Not);
    }
}
