//! The number and date data the formatters read, baked for the locales an
//! app ships strings tables for (LLP 1054.000.003 D6).
//!
//! `cldr/formats.json` is `Intl`'s, written by `cldr/formats.mjs` from the
//! pinned Bun (ICU 78.1, CLDR 48). It is a compiler dependency only, as the
//! script directions are (LLP 1060 D4): a plan carries the record of each
//! table, and a host carries none.
//!
//! A record is one string, its fields in [`FIELDS`] order and separated by
//! U+001E; a list's items by U+001F, and an item's parts by U+001D. The
//! evaluator and web publisher read it through `format::locale`. In a
//! template, `{#}` is a number's digits, `{¤}` its currency symbol, `{D}`
//! and `{T}` a date and a time; `{y}` the year, `{yy}` its last two digits,
//! `{M}` `{MM}` the month, `{N}` its name, `{d}` `{dd}` the day, `{E}` the
//! weekday's name, `{h}` `{hh}`
//! (1–12), `{H}` `{HH}` (0–23), `{K}` `{KK}` (0–11), `{k}` `{kk}` (1–24) the
//! hour, `{m}` `{mm}` the minute and `{a}` the day period. Other text is
//! literal.
//!
//! | field | holds |
//! |---|---|
//! | `digits` | the ten digits, `""` for ASCII |
//! | `decimal`, `group` | the symbols |
//! | `grouping` | three digits: the primary and secondary group sizes, the fewest integer digits grouped |
//! | `decimalStyle` | a positive and a negative template |
//! | `percent` | those, then a percentage's decimal and group symbols and grouping (as `grouping`) |
//! | `currencyTemplates` | such pairs, by index |
//! | `currencies` | the roster's 24 codes in its order: a template index, the symbol, and an amount's decimal and group symbols and grouping (as `grouping`; the group `""` when it is not grouped) |
//! | `compact` | from 10⁰ to the last magnitude with a pattern of its own (a larger number takes the last): none, or the integer digits shown, the template, and each plural category's own that differs, after its letter (`f{#} آلاف`) |
//! | `plurals` | none, or the plural category letters of 0–199 and of 1.0–9.9 by tenths |
//! | `medium`, `monthYear`, `short` | a date template, then its month names |
//! | `weekdays` | Sunday's first |
//! | `time`, `time12`, `time23` | a time template, then its day periods: their first minute and their name |
//! | `dateTime` | the medium date with the short time |
//! | `days` | today, yesterday and tomorrow, in a label's case |
//! | `weekdayDate`, `weekdayYear` | `formatDay`'s `"section"` dates (CLDR's `MMMEd` and `yMMMEd`): a template, then its twelve month names and its seven weekday names, Sunday's first; the template's first text, or the names that begin it, with a capital |
//! | `weekdayLabels` | `"section"`'s weekdays, Sunday's first, with a capital |
//! | `monthDay` | `formatDate`'s `"month-day"` (`{ month: "short", day: "numeric" }`): a template, then its month names |
//! | `time2Digit`, `time2Digit12`, `time2Digit23` | `formatTime`'s `"2-digit"` (`{ hour: "2-digit", minute: "2-digit" }`), as `time`: a locale's own pattern and day periods, not the short time's hour padded |
//! | `weekdaysNarrow`, `months`, `monthsShort`, `weekdaysShort` | Standalone names, January or Sunday first. Unused fields are empty and trailing empty fields are omitted. |
//! | `ranges` | `formatDateRange`'s forms, only when it is used: `"medium"`, `"month-year"` and `"month-day"`, each for two dates in one month, in one year and in two years; a template for the first date and one for the second, with the month names of the style |

use std::collections::BTreeMap;
use std::sync::OnceLock;

pub use tzdb::TZ_NAMES;

impl super::Lowerer<'_> {
    /// All calls on a web page read one keyboard, including calls inside components.
    pub(crate) fn keyboard(&mut self) -> Result<exact_plan::ResourcesId, super::LowerError> {
        use exact_plan::page::{KEYBOARD, SOURCE};
        let plan = self.b.plan();
        if let Some(i) = plan
            .resources
            .iter()
            .position(|r| plan.str(r.name) == KEYBOARD)
        {
            return Ok(exact_plan::ResourcesId(i as u32));
        }
        let declared = plan.sources.iter().any(|s| plan.str(s.name) == SOURCE);
        let text = self.ty_id(&contract_types::Ty::String)?;
        let ty = self.b.record(KEYBOARD, &[(KEYBOARD, text)]);
        if !declared {
            self.b.source(SOURCE, &[], ty);
        }
        Ok(self.b.resource(KEYBOARD, SOURCE, &[], ty, None))
    }
}

pub(crate) fn time_zones(
    builder: &mut exact_plan::builder::PlanBuilder,
    zone: &contract_syntax::Expr,
) {
    if builder.plan().time_zones.len() == TZ_NAMES.len() {
        return;
    }
    let literal;
    let names = match zone {
        contract_syntax::Expr::Str(name, _) => {
            literal = [name.as_str()];
            &literal
        }
        _ => TZ_NAMES,
    };
    builder.time_zones(
        names
            .iter()
            .filter_map(|&name| Some((name, tzdb::raw_tz_by_name(name)?))),
    );
}

/// The record's fields, in order.
pub const FIELDS: [&str; 43] = [
    "digits",
    "decimal",
    "group",
    "grouping",
    "decimalStyle",
    "percent",
    "currencyTemplates",
    "currencies",
    "compact",
    "plurals",
    "medium",
    "mediumNames",
    "monthYear",
    "monthYearNames",
    "short",
    "shortNames",
    "weekdays",
    "time",
    "timePeriods",
    "time12",
    "time12Periods",
    "time23",
    "time23Periods",
    "dateTime",
    "days",
    "weekdayDate",
    "weekdayDateNames",
    "weekdayYear",
    "weekdayYearNames",
    "weekdayLabels",
    "monthDay",
    "monthDayNames",
    "time2Digit",
    "time2DigitPeriods",
    "time2Digit12",
    "time2Digit12Periods",
    "time2Digit23",
    "time2Digit23Periods",
    "weekdaysNarrow",
    "months",
    "monthsShort",
    "weekdaysShort",
    "ranges",
];

#[derive(Default, Clone, Copy)]
pub(crate) struct DateFields {
    narrow: bool,
    pub styles: u8,
    pub ranges: bool,
}

impl DateFields {
    const ALL: Self = Self {
        narrow: true,
        styles: (1 << exact_plan::DATE_STYLES.len()) - 1,
        ranges: true,
    };

    pub fn select(&mut self, style: &str) {
        self.narrow |= style == "weekday-narrow";
        if let Some(i) = exact_plan::DATE_STYLES.iter().position(|&s| s == style) {
            self.styles |= 1 << i;
        }
    }
}

type Locales = BTreeMap<String, serde_json::Map<String, serde_json::Value>>;

fn locales() -> &'static Locales {
    static LOCALES: OnceLock<Locales> = OnceLock::new();
    LOCALES.get_or_init(|| {
        let text = include_str!("../cldr/formats.json");
        let mut file: serde_json::Value = serde_json::from_str(text).expect("formats.json parses");
        serde_json::from_value(file["locales"].take()).expect("formats.json's locales")
    })
}

/// The listed locale a table's tag formats as: RFC 4647 lookup without
/// case (`de-CH-x`, `de-CH`, `de`), as a table is chosen for a viewer.
fn lookup(tag: &str) -> Option<&'static str> {
    let mut tag = tag.split("-u-").next().unwrap_or(tag);
    loop {
        if let Some(name) = locales().keys().find(|l| l.eq_ignore_ascii_case(tag)) {
            return Some(name);
        }
        tag = &tag[..tag.rfind('-')?];
    }
}

/// A listed locale's fields, its parents' (the tag less its last subtag)
/// under its own; a list of the parent's length is patched by index.
fn fields(name: &str) -> serde_json::Map<String, serde_json::Value> {
    let mut merged = name
        .rsplit_once('-')
        .and_then(|(parent, _)| lookup(parent))
        .map(fields)
        .unwrap_or_default();
    for (key, value) in &locales()[name] {
        match (merged.get_mut(key), value) {
            (Some(serde_json::Value::Array(items)), serde_json::Value::Object(patch)) => {
                for (i, item) in patch {
                    let i: usize = i.parse().expect("an index");
                    items[i] = item.clone();
                }
            }
            _ => {
                merged.insert(key.clone(), value.clone());
            }
        }
    }
    merged
}

fn join(value: &serde_json::Value, depth: usize, out: &mut String) {
    match value {
        serde_json::Value::String(s) => out.push_str(s),
        serde_json::Value::Array(items) => {
            let separator = ['\u{1f}', '\u{1d}'][depth.min(1)];
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(separator);
                }
                join(item, depth + 1, out);
            }
        }
        other => panic!("formats.json holds {other}"),
    }
}

/// The record a table named `tag` formats with: its locale's, or `en`'s
/// when CLDR lists none of its prefixes.
pub fn record(tag: &str) -> String {
    record_for(tag, DateFields::ALL)
}

fn record_for(tag: &str, selected: DateFields) -> String {
    let fields = fields(lookup(tag).unwrap_or("en"));
    let mut out = String::new();
    let ranges = 1 + exact_plan::DATE_STYLES.len();
    let optional = FIELDS.len() - 1 - ranges;
    let mask =
        u8::from(selected.ranges) << ranges | selected.styles << 1 | u8::from(selected.narrow);
    let count = optional + (u8::BITS - mask.leading_zeros()) as usize;
    for (i, name) in FIELDS[..count].iter().enumerate() {
        if i > 0 {
            out.push('\u{1e}');
        }
        if i < optional || mask & (1 << (i - optional)) != 0 {
            join(&fields[*name], 0, &mut out);
        }
    }
    out
}

/// Each table's record, in `tables` order, when some table formats
/// otherwise than `en`, which the runner's own `en-US` forms print
/// (LLP 1054.000.003 D6); `None` when none does.
pub fn records<'a>(tables: impl IntoIterator<Item = &'a str>) -> Option<Vec<String>> {
    records_for(tables, DateFields::ALL)
}

pub(crate) fn records_for<'a>(
    tables: impl IntoIterator<Item = &'a str>,
    selected: DateFields,
) -> Option<Vec<String>> {
    let record = |tag| record_for(tag, selected);
    let all: Vec<String> = tables.into_iter().map(record).collect();
    all.first()?;
    let en = record("en");
    all.iter().any(|r| *r != en).then_some(all)
}

#[test]
fn no_tables_need_no_format_data() {
    assert_eq!(records([]), None);
}
