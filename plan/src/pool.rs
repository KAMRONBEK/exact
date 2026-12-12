//! The plan's interned strings. A decoded plan reads them where its bytes
//! hold their literal bytes. A static plan lends its pool and a loaded plan
//! keeps one copy. A qualified member name is joined on its first read. A
//! compiler or a later insertion supplies an owned `String`. A `Vec<String>` cost a
//! euxy boot 1,331 allocations and some 70 KB for its life (2026-10-19).

mod members;

use crate::{
    bytes::{Reader, Writer, MAX_COUNT},
    PlanError,
};
use members::{Encoder, Members, QUALIFIED};

#[derive(Clone)]
enum Storage {
    /// Static plan bytes: literal entries slice directly into the static plan without copying or re-validating UTF-8.
    Lent {
        base: &'static [u8],
        entries: Vec<Option<&'static str>>,
        qualified: Box<[(u32, u32, u32)]>,
    },
    /// Dynamically loaded plan: validated literal strings packed into one contiguous `String`, indexed by `(start, len)` or `(name, QUALIFIED | owner)`.
    Owned {
        text: String,
        entries: Vec<(usize, u32)>,
    },
}

impl Default for Storage {
    fn default() -> Self {
        Storage::Owned {
            text: String::new(),
            entries: Vec::new(),
        }
    }
}

/// Whether `text` has the qualified member form `<name>#<64 lowercase hex>`
/// (LLP 1029.000.002 D1).
pub(crate) fn is_qualified(text: &str) -> bool {
    members::split_qualified(text).is_some()
}

/// A plan's strings by id: the pool its bytes decoded to, then those interned since.
#[derive(Clone, Default)]
pub struct Strings {
    storage: Storage,
    members: Option<Box<Members>>,
    /// Strings interned after the decode; their ids follow the pool's.
    extra: Vec<String>,
}

impl Strings {
    pub(crate) fn encode(&self, w: &mut Writer) {
        w.u32(self.len() as u32);
        let mut members = Encoder::default();
        for text in self.iter() {
            if !members.write(text, w) {
                w.string(text);
            }
        }
    }

    /// Decode the pool at `r`, which reads `whole`; `lent` is `whole` when it
    /// lives as long as the program, so the pool stays in it.
    pub(crate) fn decode(
        r: &mut Reader<'_>,
        whole: &[u8],
        lent: Option<&'static [u8]>,
    ) -> Result<Self, PlanError> {
        let n = r.count_for("strings")?;
        let start = whole.len() - r.remaining();
        let mut members = None;
        let storage = match lent {
            Some(lent) => {
                let mut entries = Vec::with_capacity(r.reserve(n, 4));
                let mut qualified = Vec::new();
                for index in 0..n {
                    let tag = r.u32()?;
                    if tag & QUALIFIED != 0 {
                        let name = members.get_or_insert_with(Box::<Members>::default).read(
                            (tag - QUALIFIED) as usize,
                            index as u32,
                            r,
                        )?;
                        qualified.push((index as u32, name, tag - QUALIFIED));
                        entries.push(None);
                    } else {
                        let len = tag as usize;
                        if len > MAX_COUNT || len > r.remaining() {
                            return Err(PlanError::BadCount {
                                table: "string",
                                count: len,
                            });
                        }
                        let pos = whole.len() - r.remaining();
                        let _ = r.bytes(len)?;
                        let text = std::str::from_utf8(&lent[pos..pos + len])
                            .map_err(|_| PlanError::BadUtf8)?;
                        entries.push(Some(text));
                    }
                }
                let end = whole.len() - r.remaining();
                Storage::Lent {
                    base: &lent[start..end],
                    entries,
                    qualified: qualified.into_boxed_slice(),
                }
            }
            None => {
                let mut entries = Vec::with_capacity(r.reserve(n, 4));
                let mut text = String::new();
                for index in 0..n {
                    let tag = r.u32()?;
                    if tag & QUALIFIED != 0 {
                        let name = members.get_or_insert_with(Box::<Members>::default).read(
                            (tag - QUALIFIED) as usize,
                            index as u32,
                            r,
                        )?;
                        entries.push((name as usize, tag));
                    } else {
                        let len = tag as usize;
                        if len > MAX_COUNT || len > r.remaining() {
                            return Err(PlanError::BadCount {
                                table: "string",
                                count: len,
                            });
                        }
                        debug_assert_eq!(tag & QUALIFIED, 0);
                        let s =
                            std::str::from_utf8(r.bytes(len)?).map_err(|_| PlanError::BadUtf8)?;
                        let offset = text.len();
                        text.push_str(s);
                        entries.push((offset, tag));
                    }
                }
                text.shrink_to_fit();
                Storage::Owned { text, entries }
            }
        };
        Ok(Strings {
            storage,
            members,
            extra: Vec::new(),
        })
    }

    /// Check that the string count stays within [`MAX_COUNT`], and return the
    /// first entry added since decode whose byte length exceeds [`MAX_COUNT`].
    pub(crate) fn first_over_limit(&self) -> Result<Option<(usize, usize)>, PlanError> {
        if self.len() > MAX_COUNT {
            return Err(PlanError::BadCount {
                table: "strings",
                count: self.len(),
            });
        }
        // Pooled entries were already checked during `Strings::decode`.
        let base = self.pooled_len();
        for (i, s) in self.extra.iter().enumerate() {
            if s.len() > MAX_COUNT {
                return Ok(Some((base + i, s.len())));
            }
        }
        Ok(None)
    }

    fn pooled_len(&self) -> usize {
        match &self.storage {
            Storage::Lent { entries, .. } => entries.len(),
            Storage::Owned { entries, .. } => entries.len(),
        }
    }

    /// How many strings have ids.
    pub fn len(&self) -> usize {
        self.pooled_len() + self.extra.len()
    }

    /// Whether none has.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The string with id `id`, if there is one.
    pub fn get(&self, id: usize) -> Option<&str> {
        match &self.storage {
            Storage::Owned { text, entries } => match entries.get(id) {
                Some(&(a, b)) => {
                    if b & QUALIFIED != 0 {
                        Some(self.members.as_ref()?.get(a, (b - QUALIFIED) as usize))
                    } else {
                        text.get(a..a + b as usize)
                    }
                }
                None => self.extra.get(id - entries.len()).map(String::as_str),
            },
            Storage::Lent {
                entries, qualified, ..
            } => match entries.get(id) {
                Some(Some(s)) => Some(*s),
                Some(None) => {
                    let pos = qualified
                        .binary_search_by_key(&(id as u32), |&(idx, _, _)| idx)
                        .ok()?;
                    let (_, name, owner) = qualified[pos];
                    Some(self.members.as_ref()?.get(name as usize, owner as usize))
                }
                None => self.extra.get(id - entries.len()).map(String::as_str),
            },
        }
    }

    /// Every string, by id.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &str> + DoubleEndedIterator + '_ {
        (0..self.len()).map(|id| &self[id])
    }

    /// Intern `s` with the next id, `len()` before the call.
    pub fn push(&mut self, s: impl Into<String>) {
        self.extra.push(s.into());
    }

    /// Intern each, with the ids from `len()` on.
    pub fn extend<I: IntoIterator<Item = String>>(&mut self, strings: I) {
        self.extra.extend(strings);
    }

    /// Replace the string with id `id`.
    pub fn set(&mut self, id: usize, s: impl Into<String>) {
        if id < self.pooled_len() {
            // A pooled string moves out of the pool: the ids after it stay.
            let pooled: Vec<String> = self.iter().map(str::to_owned).collect();
            self.storage = Storage::default();
            self.members = None;
            self.extra = pooled;
        }
        let pooled = self.pooled_len();
        self.extra[id - pooled] = s.into();
    }

    /// Which plan's strings these are, for a cache keyed by the plan: the
    /// address of the buffer that holds them.
    pub fn identity(&self) -> usize {
        match &self.storage {
            Storage::Lent { base, entries, .. } if !entries.is_empty() => base.as_ptr() as usize,
            Storage::Owned { text, entries } if !entries.is_empty() => {
                if !text.is_empty() {
                    text.as_ptr() as usize
                } else {
                    entries.as_ptr() as usize
                }
            }
            _ => self.extra.as_ptr() as usize,
        }
    }
}

impl std::ops::Index<usize> for Strings {
    type Output = str;
    fn index(&self, id: usize) -> &str {
        self.get(id)
            .unwrap_or_else(|| panic!("string id {id} of {}", self.len()))
    }
}

impl<'a> IntoIterator for &'a Strings {
    type Item = &'a str;
    type IntoIter = Box<dyn Iterator<Item = &'a str> + 'a>;
    fn into_iter(self) -> Self::IntoIter {
        Box::new(self.iter())
    }
}

impl std::fmt::Debug for Strings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

impl PartialEq for Strings {
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len() && self.iter().eq(other.iter())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bytes::Writer;

    fn encoded(strings: &[&str]) -> Vec<u8> {
        let mut w = Writer::default();
        w.u32(strings.len() as u32);
        for s in strings {
            w.string(s);
        }
        w.u32(7);
        w.into_vec()
    }

    #[test]
    fn decoded_strings_read_in_place_and_extend() {
        let bytes = encoded(&["", "a", "héllo", "b"]);
        let mut r = Reader::new(&bytes);
        let mut strings = Strings::decode(&mut r, &bytes, None).unwrap();
        assert_eq!(r.remaining(), 4, "the pool ends where its last string does");
        assert_eq!(strings.len(), 4);
        assert_eq!(strings.get(2), Some("héllo"));
        assert_eq!(&strings[0], "");
        assert_eq!(strings.get(4), None);
        strings.push("after");
        assert_eq!(strings.get(4), Some("after"));
        assert_eq!(
            strings.iter().collect::<Vec<_>>(),
            ["", "a", "héllo", "b", "after"]
        );
        assert_eq!(strings.iter().position(|s| s == "b"), Some(3));
        assert_eq!(
            format!("{strings:?}"),
            r#"["", "a", "héllo", "b", "after"]"#
        );
        strings.set(1, "A");
        assert_eq!(
            strings.iter().collect::<Vec<_>>(),
            ["", "A", "héllo", "b", "after"]
        );
    }

    #[test]
    fn a_static_plan_lends_its_bytes() {
        let bytes: &'static [u8] = Box::leak(encoded(&["x", "yz"]).into_boxed_slice());
        let mut r = Reader::new(bytes);
        let strings = Strings::decode(&mut r, bytes, Some(bytes)).unwrap();
        let text = strings.get(1).unwrap();
        let range = bytes.as_ptr_range();
        assert!(
            range.contains(&text.as_ptr()),
            "the text is read from the static bytes"
        );
        assert!(matches!(strings.storage, Storage::Lent { .. }));
    }

    #[test]
    fn qualified_names_round_trip_with_literals_and_extensions() {
        let first = "0123456789abcdef".repeat(4);
        let second = "f".repeat(64);
        let names = [
            "plain".into(),
            format!("draft#{first}"),
            format!("draft#{second}"),
            format!("é#part#{first}"),
            format!("literal#{}", first.to_uppercase()),
        ];
        let mut built = Strings::default();
        built.extend(names.iter().cloned());
        let mut wire = Writer::default();
        built.encode(&mut wire);
        let bytes = wire.into_vec();
        assert!(bytes.len() < names.iter().map(|s| s.len() + 4).sum::<usize>());
        let mut decoded = Strings::decode(&mut Reader::new(&bytes), &bytes, None).unwrap();
        assert_eq!(decoded, built);
        decoded.push("after");
        decoded.set(1, "renamed");
        assert_eq!(&decoded[1], "renamed");
        assert_eq!(&decoded[2], names[2]);
        assert_eq!(&decoded[5], "after");
    }

    #[test]
    fn a_qualified_name_must_define_its_parts_in_order() {
        let mut w = Writer::default();
        w.u32(1);
        w.u32(QUALIFIED | 1);
        w.u32(0);
        let bytes = w.into_vec();
        assert!(matches!(
            Strings::decode(&mut Reader::new(&bytes), &bytes, None),
            Err(PlanError::BadReference {
                table: "strings",
                row: 0,
                ..
            })
        ));
    }

    #[test]
    fn bad_utf8_is_refused_at_decode() {
        let mut w = Writer::default();
        w.u32(1);
        w.u32(2);
        w.bytes(&[0xff, 0xfe]);
        let bytes = w.into_vec();
        let mut r = Reader::new(&bytes);
        assert!(matches!(
            Strings::decode(&mut r, &bytes, None),
            Err(PlanError::BadUtf8)
        ));
    }

    #[test]
    fn equal_by_content_whatever_holds_them() {
        let bytes = encoded(&["p", "q"]);
        let decoded = Strings::decode(&mut Reader::new(&bytes), &bytes, None).unwrap();
        let mut built = Strings::default();
        built.extend(["p".to_string(), "q".to_string()]);
        assert_eq!(decoded, built);
        built.push("r");
        assert_ne!(decoded, built);
    }

    #[test]
    fn owned_pool_uses_usize_offsets_matching_static_decoding() {
        let bytes = encoded(&["alpha", "beta"]);
        let decoded = Strings::decode(&mut Reader::new(&bytes), &bytes, None).unwrap();
        let Storage::Owned { entries, .. } = &decoded.storage else {
            panic!("expected owned storage");
        };
        let pairs: &[(usize, u32)] = entries;
        assert_eq!(pairs, &[(0usize, 5u32), (5usize, 4u32)]);
    }

    #[test]
    fn qualified_split_checks_hash_and_hex_boundaries() {
        let hex = "0123456789abcdef".repeat(4);
        assert_eq!(members::split_qualified("short"), None);
        assert_eq!(
            members::split_qualified(&format!("#{hex}")),
            Some(("", hex.as_str()))
        );
        assert_eq!(
            members::split_qualified(&format!("é#part#{hex}")),
            Some(("é#part", hex.as_str()))
        );
        assert_eq!(
            members::split_qualified(&format!("x#{}", hex.to_uppercase())),
            None
        );
        assert_eq!(members::split_qualified(&format!("x!{hex}")), None);
    }

    #[test]
    fn expanded_member_names_past_max_count_name_member_names_and_limit() {
        // Each qualified record with a 65,471-byte name expands to 65,471 + 65 = 65,536 bytes:
        // 1,024 records land exactly on MAX_COUNT (67,108,864); 1,025 cross it in ~74 KiB of wire.
        let build = |records: u32| -> Vec<u8> {
            let mut w = Writer::default();
            w.u32(records);
            w.u32(QUALIFIED);
            w.u32(0);
            w.string(&"m".repeat(65_536 - 65));
            w.bytes(&[0xab; 32]);
            for _ in 1..records {
                w.u32(QUALIFIED);
                w.u32(0);
            }
            w.into_vec()
        };
        let at_limit = build(1_024);
        assert!(Strings::decode(&mut Reader::new(&at_limit), &at_limit, None).is_ok());

        let over = build(1_025);
        let err = Strings::decode(&mut Reader::new(&over), &over, None).unwrap_err();
        assert_eq!(
            err,
            PlanError::BadCount {
                table: "member_names",
                count: MAX_COUNT + 65_536,
            }
        );
        assert_eq!(
            err.to_string(),
            "the plan's expanded member names come to 67,174,400 bytes, over the plan format's limit of 67,108,864 bytes (MAX_COUNT)"
        );

        // A qualified record whose name prefix itself announces past MAX_COUNT names `member_name`.
        let mut bad_prefix = Writer::default();
        bad_prefix.u32(1);
        bad_prefix.u32(QUALIFIED);
        bad_prefix.u32(0);
        bad_prefix.u32((MAX_COUNT + 1) as u32);
        let wire = bad_prefix.into_vec();
        assert_eq!(
            Strings::decode(&mut Reader::new(&wire), &wire, None),
            Err(PlanError::BadCount {
                table: "member_name",
                count: MAX_COUNT + 1,
            })
        );
    }
}
