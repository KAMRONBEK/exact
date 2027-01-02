//! MF2 plural and select messages, catalog auditing, and pseudo-localization
//! (`LLP 1060`, `LLP 1209.006` D2). The compiler lowers each arm of a message to a plain text.

use crate::strings::{is_name, placeholders, validate_message};
use alloc::{
    collections::{BTreeMap, BTreeSet},
    format,
    string::{String, ToString},
    vec::Vec,
};
use exact_sort::SmallSort;

/// CLDR's plural categories.
pub const PLURAL_CATEGORIES: [&str; 6] = ["zero", "one", "two", "few", "many", "other"];

/// What the value of one arm in a `.match` message is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArmKey<'a> {
    /// This whole number.
    Number(i64),
    /// A number of this category in the table's language, one of [`PLURAL_CATEGORIES`].
    Category(&'a str),
    /// A value that prints as this text.
    Text(&'a str),
    /// `*`: every value that no other arm takes.
    Any,
}

/// A catalog entry (`LLP 1060` §3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message<'a> {
    /// One text.
    Simple(&'a str),
    /// One text of several.
    Match {
        /// The argument that chooses, without `$`.
        selector: &'a str,
        /// `.input {$selector :number}`: the arms are numbers and plural categories.
        number: bool,
        /// `select=ordinal`: the categories are those of a position, such as 1st and 2nd.
        ordinal: bool,
        /// Each arm's key and its validated text, in source order.
        arms: Vec<(ArmKey<'a>, &'a str)>,
    },
}

/// Compile a catalog entry: a text accepted by [`validate_message`], or
///
/// ```text
/// .input {$name :number} .match $name <key> {{<text>}} … * {{<text>}}
/// ```
///
/// `:number select=ordinal` chooses by the place in an order. Without `.input` the message chooses by the printed value. Any white space separates the parts.
pub fn compile_message(text: &str) -> Result<Message<'_>, String> {
    let mut rest = text.trim();
    if !rest.starts_with('.') {
        validate_message(text)?;
        return Ok(Message::Simple(text));
    }
    let (mut input, mut ordinal) = (None, false);
    if let Some(declaration) = rest.strip_prefix(".input") {
        let inner = declaration.trim_start().strip_prefix('{');
        let (inner, after) = inner
            .and_then(|inner| inner.split_once('}'))
            .ok_or("write `.input {$name :number}`")?;
        let declared = inner.split_once(":number").and_then(|(name, options)| {
            ordinal = match options.trim() {
                "" => false,
                "select=ordinal" if options.starts_with(char::is_whitespace) => true,
                _ => return None,
            };
            name.trim().strip_prefix('$').filter(|name| is_name(name))
        });
        input = Some(declared.ok_or_else(|| {
            format!("write `.input {{$name :number}}` or `.input {{$name :number select=ordinal}}`, not `{{{inner}}}`")
        })?);
        rest = after.trim_start();
    }
    let word = |text: &str| {
        text.split_whitespace()
            .next()
            .unwrap_or("nothing")
            .to_string()
    };
    let matched = rest
        .strip_prefix(".match")
        .ok_or_else(|| format!("expected `.match $name`, found `{}`", word(rest)))?;
    let selected = matched.trim_start();
    let end = selected.find(char::is_whitespace).unwrap_or(selected.len());
    let selector = selected[..end]
        .strip_prefix('$')
        .filter(|name| is_name(name));
    let selector = selector
        .ok_or_else(|| format!("`.match` needs one `$name`, found `{}`", word(selected)))?;
    if let Some(input) = input.filter(|input| *input != selector) {
        return Err(format!(
            "`.input` declares `${input}` and `.match` reads `${selector}`"
        ));
    }
    rest = &selected[end..];
    let mut arms = Vec::new();
    while !rest.trim_start().is_empty() {
        let (name, after) = rest
            .split_once("{{")
            .ok_or_else(|| format!("write the text of `{}` as `{{{{…}}}}`", word(rest)))?;
        let name = name.trim();
        let end = closing(after).ok_or_else(|| format!("the text of `{name}` has no `}}}}`"))?;
        let text = &after[..end];
        rest = &after[end + 2..];
        let key = match name {
            "*" => ArmKey::Any,
            _ if name.is_empty()
                || name.contains(|c: char| c.is_whitespace() || "{}|$".contains(c)) =>
            {
                return Err(format!("`{name}` is not one arm; write `<key> {{{{…}}}}`"));
            }
            _ if input.is_none() => ArmKey::Text(name),
            _ if PLURAL_CATEGORIES.contains(&name) => ArmKey::Category(name),
            _ => ArmKey::Number(name.parse().map_err(|_| {
                format!(
                    "`{name}` is not a plural category ({}), a whole number or `*`",
                    PLURAL_CATEGORIES.join(", ")
                )
            })?),
        };
        if arms.iter().any(|(seen, _)| *seen == key) {
            return Err(format!("`{name}` has two texts"));
        }
        validate_message(text)?;
        arms.push((key, text));
    }
    if !arms.iter().any(|(key, _)| *key == ArmKey::Any) {
        return Err("`.match` needs an arm `* {{…}}` for every other value".into());
    }
    Ok(Message::Match {
        selector,
        number: input.is_some(),
        ordinal,
        arms,
    })
}

/// Where the `}}` of an arm's text starts, past escapes and placeholders.
fn closing(text: &str) -> Option<usize> {
    let mut at = 0;
    loop {
        match text.as_bytes().get(at)? {
            b'\\' => at += 2,
            b'{' => at += text[at..].find('}')? + 1,
            b'}' if text[at..].starts_with("}}") => return Some(at),
            _ => at += 1,
        }
    }
}

impl<'a> Message<'a> {
    /// The arguments the message reads: the one that chooses first, then the placeholders of
    /// every text.
    pub fn placeholders(&self) -> Vec<&'a str> {
        let mut names = Vec::new();
        self.add_placeholders(&mut names);
        names
    }

    fn add_placeholders(&self, names: &mut Vec<&'a str>) {
        match self {
            Self::Simple(text) => names.extend(placeholders(text)),
            Self::Match { selector, arms, .. } => {
                names.push(selector);
                names.extend(arms.iter().flat_map(|(_, text)| placeholders(text)));
            }
        }
    }
}

/// Replace `names` by the arguments of `text`, each once and in order.
fn argument_names<'a>(text: &'a str, names: &mut Vec<&'a str>) -> Result<(), String> {
    names.clear();
    compile_message(text)?.add_placeholders(names);
    names.small_sort();
    names.dedup();
    Ok(())
}

/// Compile-time catalog diagnostic (`LLP 1060`, `LLP 1209.006` D2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CatalogIssue {
    /// A key referenced by Contract is missing from `locale`.
    MissingKey {
        /// Locale tag missing the key.
        locale: String,
        /// Missing string key.
        key: String,
    },
    /// A catalog key is not referenced by any `t(...)` expression.
    UnusedKey {
        /// Locale tag holding the unused key.
        locale: String,
        /// Unused string key.
        key: String,
    },
    /// A catalog entry failed MF2 compilation/validation.
    InvalidMessage {
        /// Locale tag holding the invalid entry.
        locale: String,
        /// String key holding the invalid entry.
        key: String,
        /// Compiler refusal message.
        error: String,
    },
    /// Translated entry references different placeholders than the base locale.
    PlaceholderMismatch {
        /// Locale tag with mismatched placeholders.
        locale: String,
        /// String key with mismatched placeholders.
        key: String,
        /// Placeholder set in the base locale.
        expected: Vec<String>,
        /// Placeholder set in `locale`.
        found: Vec<String>,
    },
    /// Accessibility label key remained identical to the base locale text.
    UntranslatedAxLabel {
        /// Non-base locale tag.
        locale: String,
        /// Accessibility label string key.
        key: String,
    },
}

/// Audit all declared locale catalogs at compile time for missing keys, unused
/// keys, invalid MF2 messages, placeholder mismatches, and untranslated
/// accessibility labels (`LLP 1060`, `LLP 1209.006` D2).
pub fn audit_locale_catalogs(
    base_locale: &str,
    catalogs: &BTreeMap<String, BTreeMap<String, String>>,
    referenced_keys: &BTreeSet<String>,
    ax_label_keys: &BTreeSet<String>,
) -> Vec<CatalogIssue> {
    let mut issues = Vec::new();
    let Some(base) = catalogs.get(base_locale) else {
        for key in referenced_keys {
            issues.push(CatalogIssue::MissingKey {
                locale: base_locale.to_string(),
                key: key.clone(),
            });
        }
        return issues;
    };

    let mut base_placeholders: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut names = Vec::new();
    for (key, msg) in base {
        if !referenced_keys.contains(key) {
            issues.push(CatalogIssue::UnusedKey {
                locale: base_locale.to_string(),
                key: key.clone(),
            });
        }
        match argument_names(msg, &mut names) {
            Ok(()) => {
                base_placeholders.insert(key.as_str(), names.clone());
            }
            Err(error) => issues.push(CatalogIssue::InvalidMessage {
                locale: base_locale.to_string(),
                key: key.clone(),
                error,
            }),
        }
    }
    for key in referenced_keys {
        if !base.contains_key(key) {
            issues.push(CatalogIssue::MissingKey {
                locale: base_locale.to_string(),
                key: key.clone(),
            });
        }
    }

    for (locale, entries) in catalogs {
        if locale == base_locale {
            continue;
        }
        for key in referenced_keys {
            match entries.get(key) {
                None => issues.push(CatalogIssue::MissingKey {
                    locale: locale.clone(),
                    key: key.clone(),
                }),
                Some(translated) => {
                    match argument_names(translated, &mut names) {
                        Ok(()) => {
                            if let Some(expected) = base_placeholders.get(key.as_str()) {
                                if names != *expected {
                                    issues.push(CatalogIssue::PlaceholderMismatch {
                                        locale: locale.clone(),
                                        key: key.clone(),
                                        expected: expected.iter().map(|s| s.to_string()).collect(),
                                        found: names.iter().map(|s| s.to_string()).collect(),
                                    });
                                }
                            }
                        }
                        Err(error) => issues.push(CatalogIssue::InvalidMessage {
                            locale: locale.clone(),
                            key: key.clone(),
                            error,
                        }),
                    }
                    if ax_label_keys.contains(key)
                        && base.get(key).is_some_and(|b| b.trim() == translated.trim())
                    {
                        issues.push(CatalogIssue::UntranslatedAxLabel {
                            locale: locale.clone(),
                            key: key.clone(),
                        });
                    }
                }
            }
        }
        for key in entries.keys() {
            if !referenced_keys.contains(key) {
                issues.push(CatalogIssue::UnusedKey {
                    locale: locale.clone(),
                    key: key.clone(),
                });
            }
        }
    }

    issues
}

/// Deterministic pseudo-localization (`LLP 1209.006` D2): accents literal text,
/// expands length by ~35% with padding, and wraps in `[...]` while preserving
/// `{name}` / `{$name}` placeholders intact for `exact verify --pseudo-locale`.
pub fn pseudo_localize(text: &str) -> String {
    let mut out = String::with_capacity(text.len().saturating_mul(2).saturating_add(8));
    out.push('[');
    let mut literal_chars = 0usize;
    let mut start = 0;
    let mut chars = text.char_indices();
    while let Some((i, c)) = chars.next() {
        if c == '{' {
            chars.find(|&(_, c)| c == '}');
            continue;
        }
        literal_chars += 1;
        let accent = match c {
            'a' => 'á',
            'e' => 'é',
            'i' => 'í',
            'o' => 'ó',
            'u' => 'ú',
            'A' => 'Á',
            'E' => 'É',
            'I' => 'Í',
            'O' => 'Ó',
            'U' => 'Ú',
            _ => continue,
        };
        out.push_str(&text[start..i]);
        out.push(accent);
        start = i + c.len_utf8();
    }
    out.push_str(&text[start..]);
    let extra = (literal_chars * 35).div_ceil(100);
    if extra > 0 {
        out.push(' ');
        for _ in 0..extra / 2 {
            out.push_str("·x");
        }
        if extra % 2 != 0 {
            out.push('·');
        }
    }
    out.push(']');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plural_message_compiles_on_one_line_or_many() {
        let lines = ".input {$count :number}\n.match $count\n0 {{None}}\none {{1 card \\}}}\n* {{Due: {$count}}}";
        let message = compile_message(lines).unwrap();
        assert_eq!(
            message,
            Message::Match {
                selector: "count",
                number: true,
                ordinal: false,
                arms: [
                    (ArmKey::Number(0), "None"),
                    (ArmKey::Category("one"), "1 card \\}"),
                    (ArmKey::Any, "Due: {$count}"),
                ]
                .into(),
            }
        );
        assert_eq!(message.placeholders(), ["count", "count"]);
        assert_eq!(compile_message(&lines.replace('\n', " ")).unwrap(), message);
        let select = compile_message(".match $role admin {{Hello {name}}} * {{Hi}}").unwrap();
        assert_eq!(select.placeholders(), ["role", "name"]);
    }

    #[test]
    fn ordinal_selection_requires_the_number_option() {
        let message =
            |function: &str| format!(".input {{$n :{function}}} .match $n * {{{{rank}}}}");
        assert!(matches!(
            compile_message(&message("number  select=ordinal")),
            Ok(Message::Match {
                number: true,
                ordinal: true,
                ..
            })
        ));
        for function in [
            "numberselect=ordinal",
            "number select=cardinal",
            "number select=ordinal extra",
            " number",
            " number select=ordinal",
        ] {
            assert!(compile_message(&message(function)).is_err(), "{function}");
        }
    }

    #[test]
    fn a_message_that_cannot_choose_is_refused_by_name() {
        let plural = |arms: &str| format!(".input {{$n :number}} .match $n {arms}");
        for (text, says) in [
            (plural("one {{1}}"), "needs an arm `* {{…}}`"),
            (
                plural("several {{1}} * {{2}}"),
                "`several` is not a plural category (zero, one,",
            ),
            (
                plural("1.5 {{1}} * {{2}}"),
                "`1.5` is not a plural category",
            ),
            (plural("one {{1}} one {{2}} * {{3}}"), "`one` has two texts"),
            (plural("1 {{1}} 01 {{2}} * {{3}}"), "`01` has two texts"),
            (plural("one {{1} * {{3}}"), "the text of `one` has no `}}`"),
            (plural("one 1 * {{3}}"), "`one 1 *` is not one arm"),
            (
                plural("one {{1}} other"),
                "write the text of `other` as `{{…}}`",
            ),
            (plural("one {{1}} * {{2"), "the text of `*` has no `}}`"),
            (
                ".input {$n :string} .match $n * {{1}}".into(),
                "not `{$n :string}`",
            ),
            (
                ".input {$n :number} .match $m * {{1}}".into(),
                "declares `$n` and `.match` reads `$m`",
            ),
            (".match $a $b * * {{1}}".into(), "`$b * *` is not one arm"),
            (
                ".local $n = {1} {{1}}".into(),
                "expected `.match $name`, found `.local`",
            ),
        ] {
            let error = compile_message(&text).unwrap_err();
            assert!(error.contains(says), "{text}: {error}");
        }
    }

    #[test]
    fn catalog_audit_catches_missing_unused_mismatch_and_untranslated_ax_labels() {
        let mut catalogs = BTreeMap::new();
        catalogs.insert(
            "en".to_string(),
            BTreeMap::from([
                ("greeting".to_string(), "Hello {name}".to_string()),
                ("close.ax".to_string(), "Close dialog".to_string()),
                ("dead.key".to_string(), "Unused".to_string()),
            ]),
        );
        catalogs.insert(
            "ar".to_string(),
            BTreeMap::from([
                ("greeting".to_string(), "مرحبا {wrong_arg}".to_string()),
                ("close.ax".to_string(), "Close dialog".to_string()),
            ]),
        );
        let referenced = BTreeSet::from([
            "greeting".to_string(),
            "close.ax".to_string(),
            "missing.key".to_string(),
        ]);
        let ax = BTreeSet::from(["close.ax".to_string()]);
        let issues = audit_locale_catalogs("en", &catalogs, &referenced, &ax);
        assert!(issues.contains(&CatalogIssue::UnusedKey {
            locale: "en".into(),
            key: "dead.key".into(),
        }));
        assert!(issues.contains(&CatalogIssue::MissingKey {
            locale: "en".into(),
            key: "missing.key".into(),
        }));
        assert!(issues.contains(&CatalogIssue::MissingKey {
            locale: "ar".into(),
            key: "missing.key".into(),
        }));
        assert!(issues.contains(&CatalogIssue::UntranslatedAxLabel {
            locale: "ar".into(),
            key: "close.ax".into(),
        }));
        assert!(issues.iter().any(|i| matches!(
            i,
            CatalogIssue::PlaceholderMismatch { locale, key, .. } if locale == "ar" && key == "greeting"
        )));
    }

    #[test]
    fn pseudo_localize_expands_text_and_preserves_placeholders() {
        assert_eq!(pseudo_localize(""), "[]");
        let out = pseudo_localize("Save {count} items");
        assert!(out.starts_with('[') && out.ends_with(']'));
        assert!(out.contains("{count}"));
        assert!(out.chars().count() >= "Save {count} items".chars().count() + 4);
    }
}
