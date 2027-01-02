//! Kept credentials for one hostless test (LLP 1172.009 E5, E12): each test starts with its
//! own empty store, which a reload keeps (LLP 1172.009.000 D6).
use crate::test_faults::SUBJECT;
use contract::SecretNames;
use exact_service_secrets::disclosure::MIN_FOUND_CHARS;
use std::{
    cell::OnceCell,
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

#[derive(Default)]
pub(crate) struct Secrets {
    root: PathBuf,
    /// Read when the account or a request first needs a secret.
    names: OnceCell<Result<SecretNames, String>>,
    store: BTreeMap<String, String>,
    /// Each name and value that the store held or was asked to keep in this test.
    known: BTreeSet<(String, String)>,
    /// Whether somebody is signed in to an app that names no `auth.secret`.
    unnamed: bool,
}

/// A byte of the console without its white space, with the first and the last line it is from.
type Said = (u8, usize, usize);

fn said(text: &str, line: usize) -> impl Iterator<Item = Said> + '_ {
    let bytes = text.bytes().filter(|byte| !byte.is_ascii_whitespace());
    bytes.map(move |byte| (byte, line, line))
}

/// `text` with each `%` and two hexadecimal digits as the byte they stand for.
fn percent_decoded(mut text: &[Said]) -> Vec<Said> {
    let mut out = Vec::new();
    while let [first, rest @ ..] = text {
        let digit = |at: usize| (rest.get(at)?.0 as char).to_digit(16);
        let escaped = digit(0).zip(digit(1)).filter(|_| first.0 == b'%');
        if let Some((high, low)) = escaped {
            out.push(((high * 16 + low) as u8, first.1, rest[1].2));
            text = &rest[2..];
        } else {
            out.push(*first);
            text = rest;
        }
    }
    out.retain(|(byte, ..)| !byte.is_ascii_whitespace());
    out
}

/// Why a request was not signed.
pub(crate) struct Unsigned {
    /// The app declares the secret and this case's store lacks it.
    pub absent: bool,
    pub why: String,
}

impl Secrets {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            ..Self::default()
        }
    }

    fn names(&self) -> Result<&SecretNames, String> {
        let read = || SecretNames::read(&self.root);
        self.names.get_or_init(read).as_ref().map_err(Clone::clone)
    }

    /// Keep `value` out of the report of this test.
    pub fn hide(&mut self, name: &str, value: &str) {
        self.known.insert((name.into(), value.into()));
    }

    /// `lines` without those that hold part of the whole value of a secret of this test. All
    /// messages are read as one text, as written and percent-decoded. White space does not
    /// count, because the console puts a space between two arguments.
    pub fn withhold(&self, lines: &[&String]) -> Vec<String> {
        let messages = lines.iter().enumerate().flat_map(|(index, line)| {
            let message = line
                .split_once("] ")
                .map_or(line.as_str(), |(_, said)| said);
            said(message, index)
        });
        let written: Vec<_> = messages.collect();
        let decoded = percent_decoded(&written);
        let mut shown: Vec<_> = lines.iter().map(|line| line.to_string()).collect();
        for text in [written, decoded] {
            let bytes: Vec<_> = text.iter().map(|(byte, ..)| *byte).collect();
            for (name, value) in &self.known {
                let sought: Vec<_> = said(value, 0).map(|(byte, ..)| byte).collect();
                if value.chars().count() < MIN_FOUND_CHARS || sought.is_empty() {
                    continue;
                }
                let found = bytes.windows(sought.len()).enumerate();
                for (at, _) in found.filter(|(_, part)| *part == sought) {
                    let (first, last) = (text[at].1, text[at + sought.len() - 1].2);
                    shown[first..=last].fill(format!(
                        "[left out: a console line that holds part of the kept secret `{name}`]"
                    ));
                }
            }
        }
        shown
    }

    pub fn seed(&mut self, name: &str, value: &str) {
        self.hide(name, value);
        self.store.insert(name.into(), value.into());
    }

    pub fn present(&self, name: &str) -> bool {
        self.store.contains_key(name)
    }

    pub fn read(&self, name: &str) -> Option<String> {
        self.store.get(name).cloned()
    }

    /// Write `value`, or remove the item for `None`, unless the item no longer holds what the
    /// call read (`seen`).
    pub fn write(&mut self, name: &str, seen: Option<Option<&str>>, value: Option<&str>) -> bool {
        if seen.is_some_and(|seen| self.store.get(name).map(String::as_str) != seen) {
            return false;
        }
        match value {
            Some(value) => self.store.insert(name.into(), value.into()),
            None => self.store.remove(name),
        };
        true
    }

    pub fn signed_in(&self) -> Result<bool, String> {
        let account = self.names()?.account.as_ref();
        Ok(account.map_or(self.unnamed, |name| self.present(name)))
    }

    pub fn set_signed_in(&mut self, signed_in: bool) -> Result<(), String> {
        match (self.names()?.account.clone(), signed_in) {
            (Some(name), true) => drop(self.store.entry(name).or_insert_with(|| SUBJECT.into())),
            (Some(name), false) => drop(self.store.remove(&name)),
            (None, _) => self.unnamed = signed_in,
        }
        Ok(())
    }

    /// Whether the account door would fill the sealed handles in `headers`, and a label for
    /// each. The local responder needs no value, so the handles stay sealed. This crate runs
    /// for apps without an account and does not link the door (P9). The test below holds
    /// both to the same answers.
    pub fn sign(&self, headers: &[(String, String)], seal: &str) -> Result<String, Unsigned> {
        let failed = |absent, why| Err(Unsigned { absent, why });
        let names = match self.names() {
            Ok(names) => names,
            Err(why) => return failed(false, why),
        };
        let mut labels = String::new();
        for (header, value) in headers {
            for handle in value.split('\u{1}').skip(1).step_by(2) {
                let Some(name) = handle.strip_prefix(seal).filter(|name| !name.is_empty()) else {
                    return failed(false, format!("the header `{header}` carries a credential handle this session did not seal, so nothing was sent"));
                };
                let problem = match self.store.get(name) {
                    _ if !names.allows(name) => "is not granted",
                    None => "is absent",
                    Some(secret) if secret.contains(['\r', '\n', '\0', '\u{1}']) => {
                        "cannot be a header value"
                    }
                    Some(_) => {
                        labels.push_str(&format!(" {header} <secret {name}>"));
                        continue;
                    }
                };
                let why = format!("the kept secret `{name}` its header `{header}` names {problem}, so nothing was sent");
                return failed(problem == "is absent", why);
            }
        }
        Ok(labels)
    }
}

#[test]
fn a_request_is_signed_or_refused_as_the_account_door_does() {
    let mut secrets = Secrets {
        names: OnceCell::from(Ok(SecretNames {
            account: None,
            kept: ["good", "bad", "absent"].map(String::from).into(),
        })),
        ..Secrets::default()
    };
    secrets.seed("good", "abc");
    secrets.seed("bad", "abc\n");
    for (value, labels) in [
        (
            "Bearer \u{1}sealgood\u{1} \u{1}sealgood\u{1}",
            Some(" X <secret good> X <secret good>"),
        ),
        ("plain", Some("")),
        ("\u{1}sealbad\u{1}", None),
        ("\u{1}sealabsent\u{1}", None),
        ("\u{1}sealungranted\u{1}", None),
        ("\u{1}othergood\u{1}", None),
        ("\u{1}seal\u{1}", None),
    ] {
        let headers = vec![("X".to_string(), value.to_string())];
        let signed = secrets.sign(&headers, "seal");
        assert_eq!(
            signed.as_ref().ok().map(String::as_str),
            labels,
            "{value:?}"
        );
        let granted = |name: &str| secrets.names().unwrap().allows(name);
        let read = |name: &str| Ok(secrets.store.get(name).cloned());
        let filled = exact_auth_door::fill(headers, "seal", granted, read);
        assert_eq!(signed.err().map(|e| e.why), filled.err(), "{value:?}");
    }
}

#[test]
fn a_write_after_another_writer_changed_the_item_changes_nothing() {
    let mut secrets = Secrets::default();
    assert!(secrets.write("k", Some(None), Some("[1]")));
    assert!(!secrets.write("k", Some(None), Some("[2]")));
    assert!(!secrets.write("k", Some(Some("[0]")), None));
    assert_eq!(secrets.read("k").as_deref(), Some("[1]"));
    assert!(secrets.write("k", Some(Some("[1]")), None));
    assert!(secrets.write("k", None, Some("[3]")));
    assert_eq!(secrets.read("k").as_deref(), Some("[3]"));
}

#[test]
fn a_whole_secret_is_found_across_arguments_lines_and_percent_escapes() {
    let mut secrets = Secrets::default();
    secrets.hide("token", "abc+de/fg");
    secrets.hide("words", "a b c d e");
    secrets.hide("short", "1234567");
    let token = "[left out: a console line that holds part of the kept secret `token`]";
    let words = "[left out: a console line that holds part of the kept secret `words`]";
    for (lines, expected) in [
        (vec!["[log] abc+ de/fg"], vec![token]),
        (
            vec!["[log] first", "[log] x abc+", "[warn] de/", "[log] fg y"],
            vec!["[log] first", token, token, token],
        ),
        (vec!["[log] /?t=abc%2Bde%2ffg&u=50%"], vec![token]),
        // An escape can itself be split.
        (
            vec!["[log] abc%2", "[log] Bde%2Ffg", "[log] %20"],
            vec![token, token, "[log] %20"],
        ),
        (vec!["[log] a b", "[log] c%20d e"], vec![words, words]),
        // A part of a secret and a short one are shown.
        (
            vec!["[log] abc+de/f", "[log] 1234567"],
            vec!["[log] abc+de/f", "[log] 1234567"],
        ),
    ] {
        let lines: Vec<_> = lines.into_iter().map(String::from).collect();
        let shown = secrets.withhold(&lines.iter().collect::<Vec<_>>());
        assert_eq!(shown, expected, "{lines:?}");
    }
}
