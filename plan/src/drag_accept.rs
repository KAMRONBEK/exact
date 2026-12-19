//! @ref LLP 1094.002 D1, D2, D3, D4, D7, D8 — shared drop-acceptance grammar,
//! custom typed drag-data validation, `DropReject` encoding/decoding, per-item
//! offer matching, three-verdict computation, and deterministic release-time
//! custom-item budgeting.
//!
//! Zero external runtime dependencies: every host (Rust, Swift, Kotlin, Web
//! WASM, Web JS) shares these exact rules and tests against the canonical
//! fixture table in `plan/src/drag_accept/cases.json`.

/// Maximum UTF-8 byte length of a custom drag type (`x-exact/<name>`).
pub const MAX_CUSTOM_TYPE_BYTES: usize = 100;

/// Prefix of Exact's dedicated custom drag-type namespace.
pub const CUSTOM_TYPE_PREFIX: &str = "x-exact/";

/// Maximum UTF-8 byte length of `<name>` inside `x-exact/<name>` (`100 - 8`).
pub const MAX_CUSTOM_NAME_BYTES: usize = MAX_CUSTOM_TYPE_BYTES - CUSTOM_TYPE_PREFIX.len();

/// Apple UTI / pasteboard prefix corresponding bijectively to `x-exact/<name>`.
pub const APPLE_CUSTOM_TYPE_PREFIX: &str = "dev.exact.type.";

/// Maximum UTF-8 byte length of one custom `data=` value (64 KiB).
pub const MAX_CUSTOM_DATA_BYTES: usize = 65_536;

/// Maximum aggregate UTF-8 byte length of custom `items` delivered in one drop (1 MiB).
pub const MAX_DROP_CUSTOM_BYTES: usize = 1_048_576;

/// Maximum number of physical items inspected for custom extraction per drop.
pub const MAX_DROP_CUSTOM_ITEMS: usize = 256;

/// Maximum UTF-8 byte length of a file ending token (`.csv`, `.tar.gz`, D2).
pub const MAX_FILE_ENDING_BYTES: usize = 16;

/// The ten registered IANA file top-level media type families accepted in
/// `dropAccept` file MIME predicates (D2).
pub const IANA_FILE_FAMILIES: [&str; 10] = [
    "application",
    "audio",
    "font",
    "haptics",
    "image",
    "message",
    "model",
    "multipart",
    "text",
    "video",
];

/// Whether `name` matches `^[a-z0-9][a-z0-9.-]*$` and fits within
/// [`MAX_CUSTOM_NAME_BYTES`].
pub fn is_valid_custom_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    if bytes.is_empty() || bytes.len() > MAX_CUSTOM_NAME_BYTES {
        return false;
    }
    let first = bytes[0];
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return false;
    }
    bytes[1..]
        .iter()
        .all(|&b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-')
}

/// Whether `ty` is a valid custom drag type (`^x-exact/[a-z0-9][a-z0-9.-]*$`,
/// at most 100 UTF-8 bytes).
pub fn is_valid_custom_type(ty: &str) -> bool {
    custom_type_name(ty).is_some()
}

/// Extracts `<name>` from a valid `x-exact/<name>` custom drag type.
pub fn custom_type_name(ty: &str) -> Option<&str> {
    if ty.len() > MAX_CUSTOM_TYPE_BYTES {
        return None;
    }
    let name = ty.strip_prefix(CUSTOM_TYPE_PREFIX)?;
    is_valid_custom_name(name).then_some(name)
}

/// Maps a valid `x-exact/<name>` custom type to Apple's `dev.exact.type.<name>`.
pub fn apple_custom_type(ty: &str) -> Option<String> {
    let name = custom_type_name(ty)?;
    Some(format!("{APPLE_CUSTOM_TYPE_PREFIX}{name}"))
}

/// Maps a raw Apple UTI / pasteboard identifier matching
/// `^dev\.exact\.type\.([a-z0-9][a-z0-9.-]*)$` (`<= 92`-byte `<name>`) back to
/// `x-exact/<name>`. Checked strictly as a raw string before any `UTType` lookup.
pub fn from_apple_custom_type(raw: &str) -> Option<String> {
    let name = raw.strip_prefix(APPLE_CUSTOM_TYPE_PREFIX)?;
    is_valid_custom_name(name).then(|| format!("{CUSTOM_TYPE_PREFIX}{name}"))
}

/// Whether a raw Apple identifier lies in the reserved `dev.exact.type.*`
/// namespace and must be excluded from file candidate lists.
pub fn is_reserved_apple_custom_type(raw: &str) -> bool {
    raw.starts_with(APPLE_CUSTOM_TYPE_PREFIX)
}

/// Whether `data` fits within the 64 KiB UTF-8 byte bound for `DataTransfer(data=)`.
pub fn is_valid_custom_data(data: &str) -> bool {
    data.len() <= MAX_CUSTOM_DATA_BYTES
}

/// Whether `ending` is a canonical lowercase file ending (`.csv`, `.tar.gz`):
/// starts with `.`, 2 to 16 ASCII bytes of lowercase letters, digits, `+` or `.`,
/// and does not end with `.`. Shared by `dropAccept`, `file_handlers`, and picker
/// `accept` lowering (LLP 1094.002 D2).
pub fn is_valid_file_ending(ending: &str) -> bool {
    let bytes = ending.as_bytes();
    bytes.len() >= 2
        && bytes.len() <= MAX_FILE_ENDING_BYTES
        && bytes[0] == b'.'
        && bytes[bytes.len() - 1] != b'.'
        && bytes[1..]
            .iter()
            .all(|&b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'+' | b'.'))
}

/// Compare the full dot-prefixed suffix for file inputs and drops.
pub fn matches_file_ending(name: &str, ending: &str) -> bool {
    name.len() >= ending.len()
        && name.as_bytes()[name.len() - ending.len()..].eq_ignore_ascii_case(ending.as_bytes())
}

/// Whether `sub` is a valid lowercase MIME subtype (`^[a-z0-9][a-z0-9.+-]*$`).
fn is_valid_mime_subtype(sub: &str) -> bool {
    let bytes = sub.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    let first = bytes[0];
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return false;
    }
    bytes[1..].iter().all(|&b| {
        b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'+' || b == b'-'
    })
}

/// One parsed token from a `dropAccept` list (D2).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum AcceptToken {
    /// Word channel: `text/plain` (in-memory plain text).
    TextPlain,
    /// Word channel: `text/uri-list` (non-file URL).
    TextUriList,
    /// Any file (`files`).
    Files,
    /// File MIME family wildcard (`<family>/*`, lowercase).
    FileMimeWildcard(String),
    /// Concrete file MIME (`<family>/<sub>`, lowercase, excluding `text/plain`
    /// and `text/uri-list`).
    FileMimeExact(String),
    /// File ending predicate (`.csv`, `.tar.gz`, lowercase).
    Ending(String),
    /// Custom typed string channel (`x-exact/<name>`).
    Custom(String),
}

impl AcceptToken {
    /// Canonical lowercase spelling of this token.
    pub fn as_str(&self) -> String {
        match self {
            Self::TextPlain => "text/plain".into(),
            Self::TextUriList => "text/uri-list".into(),
            Self::Files => "files".into(),
            Self::FileMimeWildcard(family) => format!("{family}/*"),
            Self::FileMimeExact(mime) => mime.clone(),
            Self::Ending(ending) => ending.clone(),
            Self::Custom(ty) => ty.clone(),
        }
    }

    /// Whether this token matches a file channel (`files`, file MIME, or file ending).
    pub fn is_file_predicate(&self) -> bool {
        matches!(
            self,
            Self::Files | Self::FileMimeWildcard(_) | Self::FileMimeExact(_) | Self::Ending(_)
        )
    }

    /// Whether this token matches a custom `x-exact/*` channel.
    pub fn is_custom(&self) -> bool {
        matches!(self, Self::Custom(_))
    }

    /// Whether a concrete lowercase file MIME matches this file predicate.
    pub fn matches_file_mime(&self, mime: &str) -> bool {
        let lower = mime.to_ascii_lowercase();
        match self {
            Self::Files => true,
            Self::FileMimeWildcard(family) => lower
                .split_once('/')
                .is_some_and(|(fam, sub)| fam == family && !sub.is_empty()),
            Self::FileMimeExact(want) => lower == *want,
            Self::TextPlain | Self::TextUriList | Self::Ending(_) | Self::Custom(_) => false,
        }
    }

    /// Whether a file's name matches this file ending predicate (ASCII case-insensitive suffix).
    pub fn matches_file_name(&self, name: &str) -> bool {
        match self {
            Self::Ending(ending) => {
                debug_assert!(is_valid_file_ending(ending));
                matches_file_ending(name, ending)
            }
            _ => false,
        }
    }
}

/// Parse one trimmed, ASCII-lowercased non-empty token (other than `"none"`).
fn parse_single_token(lower: &str) -> Option<AcceptToken> {
    match lower {
        "files" => return Some(AcceptToken::Files),
        "text/plain" => return Some(AcceptToken::TextPlain),
        "text/uri-list" => return Some(AcceptToken::TextUriList),
        _ => {}
    }
    if lower.starts_with('.') {
        return is_valid_file_ending(lower).then(|| AcceptToken::Ending(lower.to_owned()));
    }
    if lower.starts_with(CUSTOM_TYPE_PREFIX) {
        return is_valid_custom_type(lower).then(|| AcceptToken::Custom(lower.to_owned()));
    }
    let (family, sub) = lower.split_once('/')?;
    if !IANA_FILE_FAMILIES.contains(&family) {
        return None;
    }
    if sub == "*" {
        return Some(AcceptToken::FileMimeWildcard(family.to_owned()));
    }
    is_valid_mime_subtype(sub).then(|| AcceptToken::FileMimeExact(lower.to_owned()))
}

/// Effective drop-acceptance rule for a `drop` node (D2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DropAcceptRule {
    /// Attribute omitted: preserves LLP 1094.001 D2 (files, plain text, links;
    /// never custom-only drags).
    Omitted,
    /// Explicit refusal (`"none"`, or empty/invalid bound expression): refuses
    /// every drag with Forbidden.
    None,
    /// Explicit deduplicated non-empty list in declaration order.
    Tokens(Vec<AcceptToken>),
}

impl DropAcceptRule {
    /// Whether this rule accepts any custom `x-exact/*` type.
    pub fn accepts_custom(&self) -> bool {
        matches!(self, Self::Tokens(tokens) if tokens.iter().any(AcceptToken::is_custom))
    }

    /// Whether this rule is explicit and accepts any file or custom channel
    /// (for D2 editable-field ancestor precedence).
    pub fn explicit_takes_files_or_custom(&self) -> bool {
        matches!(
            self,
            Self::Tokens(tokens) if tokens.iter().any(|t| t.is_file_predicate() || t.is_custom())
        )
    }

    /// Whether this rule permits plain text delivery (`text`).
    pub fn allows_text(&self) -> bool {
        match self {
            Self::Omitted => true,
            Self::None => false,
            Self::Tokens(tokens) => tokens.contains(&AcceptToken::TextPlain),
        }
    }

    /// Whether this rule permits non-file link delivery (`url`).
    pub fn allows_url(&self) -> bool {
        match self {
            Self::Omitted => true,
            Self::None => false,
            Self::Tokens(tokens) => tokens.contains(&AcceptToken::TextUriList),
        }
    }

    /// Whether this rule permits any file delivery (`files`, file MIME, or file ending).
    pub fn allows_any_file(&self) -> bool {
        match self {
            Self::Omitted => true,
            Self::None => false,
            Self::Tokens(tokens) => tokens.iter().any(AcceptToken::is_file_predicate),
        }
    }

    /// Whether this rule accepts a concrete file MIME at release time.
    pub fn allows_file_mime(&self, mime: &str) -> bool {
        match self {
            Self::Omitted => true,
            Self::None => false,
            Self::Tokens(tokens) => tokens.iter().any(|t| t.matches_file_mime(mime)),
        }
    }

    /// Whether this rule accepts a regular file at release time by its concrete
    /// MIME types or its delivered name (D4). Directories are decided separately.
    pub fn allows_file(&self, mimes: &[&str], name: Option<&str>) -> bool {
        match self {
            Self::Omitted => true,
            Self::None => false,
            Self::Tokens(tokens) => tokens.iter().any(|t| match t {
                AcceptToken::Files => true,
                AcceptToken::FileMimeWildcard(_) | AcceptToken::FileMimeExact(_) => {
                    mimes.iter().any(|m| t.matches_file_mime(m))
                }
                AcceptToken::Ending(_) => name.is_some_and(|n| t.matches_file_name(n)),
                AcceptToken::TextPlain | AcceptToken::TextUriList | AcceptToken::Custom(_) => false,
            }),
        }
    }

    /// Selects the first matching custom token in declaration order from
    /// `offered_custom_types`.
    pub fn winning_custom_type<'a>(&'a self, offered_custom_types: &[String]) -> Option<&'a str> {
        let Self::Tokens(tokens) = self else {
            return None;
        };
        tokens.iter().find_map(|tok| match tok {
            AcceptToken::Custom(name) if offered_custom_types.iter().any(|o| o == name) => {
                Some(name.as_str())
            }
            _ => None,
        })
    }
}

/// Compile-time refusal reason for a literal `dropAccept` attribute (D8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DropAcceptError {
    /// Literal `""` or whitespace-only.
    EmptyLiteral,
    /// `none` mixed with another token (or empty comma slot).
    MixedNone,
    /// Invalid or empty comma-separated token.
    InvalidToken(String),
}

/// Parses a compile-time literal `dropAccept` string strictly per D2 and D8.
pub fn parse_drop_accept_literal(raw: &str) -> Result<DropAcceptRule, DropAcceptError> {
    if raw.trim_ascii().is_empty() {
        return Err(DropAcceptError::EmptyLiteral);
    }
    let parts: Vec<String> = raw
        .split(',')
        .map(|part| part.trim_ascii().to_ascii_lowercase())
        .collect();
    let has_none = parts.iter().any(|p| p == "none");
    if has_none {
        if parts.len() == 1 {
            return Ok(DropAcceptRule::None);
        }
        return Err(DropAcceptError::MixedNone);
    }
    let mut tokens = Vec::with_capacity(parts.len());
    for part in parts {
        if part.is_empty() {
            return Err(DropAcceptError::InvalidToken(String::new()));
        }
        let Some(tok) = parse_single_token(&part) else {
            return Err(DropAcceptError::InvalidToken(part));
        };
        if !tokens.contains(&tok) {
            tokens.push(tok);
        }
    }
    Ok(DropAcceptRule::Tokens(tokens))
}

/// Parses a runtime / bound `dropAccept` prop (`None` = omitted attribute).
/// Returns the effective rule and any refusal journal lines.
pub fn parse_drop_accept_bound(raw: Option<&str>) -> (DropAcceptRule, Vec<String>) {
    let Some(raw) = raw else {
        return (DropAcceptRule::Omitted, Vec::new());
    };
    if raw.trim_ascii().is_empty() {
        return (DropAcceptRule::None, Vec::new());
    }
    let parts: Vec<String> = raw
        .split(',')
        .map(|part| part.trim_ascii().to_ascii_lowercase())
        .collect();
    if parts.iter().any(|p| p == "none") {
        if parts.len() == 1 {
            return (DropAcceptRule::None, Vec::new());
        }
        return (
            DropAcceptRule::None,
            vec!["dropAccept: refused: `none` cannot be combined with other tokens".into()],
        );
    }
    let mut tokens = Vec::new();
    let mut refused = Vec::new();
    for part in parts {
        if part.is_empty() {
            refused.push("dropAccept: refused: empty token".into());
            continue;
        }
        match parse_single_token(&part) {
            Some(tok) => {
                if !tokens.contains(&tok) {
                    tokens.push(tok);
                }
            }
            None => refused.push(format!("dropAccept: refused: invalid token {part:?}")),
        }
    }
    if tokens.is_empty() {
        (DropAcceptRule::None, refused)
    } else {
        (DropAcceptRule::Tokens(tokens), refused)
    }
}

/// Encodes `dropReject` values into the newline-terminated percent-encoded
/// string wire format shared with `drag_encoded` (`Stdlib::EncodeURIComponent`, D7).
pub fn encode_drop_reject(values: &[&str]) -> String {
    let mut out = String::new();
    for v in values {
        for b in v.bytes() {
            if b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
                )
            {
                out.push(b as char);
            } else {
                const HEX: &[u8; 16] = b"0123456789ABCDEF";
                out.push('%');
                out.push(HEX[(b >> 4) as usize] as char);
                out.push(HEX[(b & 0x0f) as usize] as char);
            }
        }
        out.push('\n');
    }
    out
}

/// Decodes a `DropReject` prop (D7): strips **at most one** trailing `\n`
/// before splitting on `\n` and percent-decoding each entry as exact UTF-8
/// bytes so `""` -> `[]`, `"\n"` -> `[""]`, and `"\n\n"` -> `["", ""]` stay
/// distinct. Returns `None` on malformed encoding (missing trailing newline
/// on non-empty input, bad `%XX` escape, or invalid UTF-8).
pub fn decode_drop_reject(raw: &str) -> Option<Vec<String>> {
    if raw.is_empty() {
        return Some(Vec::new());
    }
    let body = raw.strip_suffix('\n')?;
    body.split('\n').map(percent_decode_utf8).collect()
}

fn percent_decode_utf8(part: &str) -> Option<String> {
    let bytes = part.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hi = hex_nibble(bytes[i + 1])?;
            let lo = hex_nibble(bytes[i + 2])?;
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Exact UTF-8 byte membership test for `dropReject` (D2: no Unicode
/// normalization, no case folding, no trimming).
pub fn is_rejected_value(value: &str, reject: &[String]) -> bool {
    reject.iter().any(|r| r.as_bytes() == value.as_bytes())
}

/// Per-item offer record across hosts (D4).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct OfferItem {
    /// Carries plain text (`text/plain` word channel).
    pub has_text: bool,
    /// Carries a non-file URL (`text/uri-list` word channel).
    pub has_url: bool,
    /// Carries at least one file representation.
    pub has_file: bool,
    /// Concrete lowercase MIME types of candidate file representations on this
    /// item (`text/*` matches `has_file == true` items carrying any `text/*`
    /// MIME including `"text/plain"` for a real `.txt` file).
    pub file_mimes: Vec<String>,
    /// True only when the host knows this item is a file whose concrete MIME
    /// cannot be determined until drop (`CF_HDROP`, `FileGroupDescriptorW`,
    /// Wayland portal file transfer, HTML `kind === "file"` with `type === ""`).
    pub unknown_file_type: bool,
    /// True when the host sees an opaque `text/uri-list` offer whose entries
    /// might be files or links until drop (Wayland, Android).
    pub provisional_uri_list: bool,
    /// True on Android when `text/plain` may carry an `http(s)://` link on its
    /// last line (`DragIn.kt`); matches `text/plain` and `text/uri-list` only,
    /// never `files` or file MIME predicates.
    pub provisional_text_link: bool,
    /// The name the file is delivered under when the host can read it (a file URL's
    /// last path component on macOS, a same-page lift on the web, every host at drop).
    /// A folder has none.
    pub file_name: Option<String>,
    /// True when the item is a file whose name the host cannot read until drop
    /// (HTML protected mode, a UIKit item provider, an AppKit file promise).
    /// Matches ending tokens only.
    pub unknown_file_name: bool,
    /// Validated `x-exact/<name>` custom types verified by D1's carrier-kind
    /// check (populated only for physical indices `0..<256` when known).
    pub custom_types: Vec<String>,
    /// Verified local session payload `(custom_type, custom_data)` for hover
    /// `dropReject` evaluation (only for verified local sessions, index `< 256`).
    pub local_custom_data: Option<(String, String)>,
}

impl OfferItem {
    /// Whether this item matches at least one non-custom token in `rule`.
    pub fn matches_non_custom(&self, rule: &DropAcceptRule) -> bool {
        match rule {
            DropAcceptRule::Omitted => {
                self.has_file
                    || self.unknown_file_type
                    || self.provisional_uri_list
                    || self.has_text
                    || self.has_url
                    || self.provisional_text_link
            }
            DropAcceptRule::None => false,
            DropAcceptRule::Tokens(tokens) => tokens.iter().any(|tok| match tok {
                AcceptToken::TextPlain => self.has_text || self.provisional_text_link,
                AcceptToken::TextUriList => {
                    self.has_url || self.provisional_uri_list || self.provisional_text_link
                }
                AcceptToken::Files => {
                    self.has_file || self.unknown_file_type || self.provisional_uri_list
                }
                AcceptToken::FileMimeWildcard(_) | AcceptToken::FileMimeExact(_) => {
                    self.unknown_file_type
                        || self.provisional_uri_list
                        || (self.has_file
                            && self.file_mimes.iter().any(|m| tok.matches_file_mime(m)))
                }
                AcceptToken::Ending(_) => {
                    self.unknown_file_name
                        || self.provisional_uri_list
                        || (self.has_file
                            && self
                                .file_name
                                .as_deref()
                                .is_some_and(|n| tok.matches_file_name(n)))
                }
                AcceptToken::Custom(_) => false,
            }),
        }
    }

    /// Whether this item matches at least one custom token in `rule`, honoring
    /// `dropReject` when `local_provenance` is true.
    pub fn matches_custom(
        &self,
        rule: &DropAcceptRule,
        reject: &[String],
        local_provenance: bool,
    ) -> bool {
        let Some(winner) = rule.winning_custom_type(&self.custom_types) else {
            return false;
        };
        if !local_provenance {
            return true;
        }
        match &self.local_custom_data {
            Some((ty, data)) if ty == winner => !is_rejected_value(data, reject),
            _ => true,
        }
    }

    /// Whether this item matches `rule` under `reject` and `local_provenance`.
    pub fn matches(
        &self,
        rule: &DropAcceptRule,
        reject: &[String],
        local_provenance: bool,
    ) -> bool {
        self.matches_non_custom(rule) || self.matches_custom(rule, reject, local_provenance)
    }
}

/// Whether an offer of `items` is accepted by `rule` and `reject` (D2, D4).
pub fn offer_accepts(
    items: &[OfferItem],
    rule: &DropAcceptRule,
    reject: &[String],
    local_provenance: bool,
) -> bool {
    items
        .iter()
        .any(|item| item.matches(rule, reject, local_provenance))
}

/// Counts physical items in `items` accepted by `rule` and `reject` (for AppKit
/// `numberOfValidItemsForDrop` — each physical item counted at most once, and
/// items at index `>= 256` match only on non-custom channels because their
/// `custom_types` is empty).
pub fn count_matching_items(
    items: &[OfferItem],
    rule: &DropAcceptRule,
    reject: &[String],
    local_provenance: bool,
) -> usize {
    items
        .iter()
        .filter(|item| item.matches(rule, reject, local_provenance))
        .count()
}

/// Computes the target-independent, deduplicated, lexicographically sorted
/// lowercase `DragEvent.types` list from the session's canonical offer (D1).
pub fn offer_types(items: &[OfferItem]) -> Vec<String> {
    let mut set = std::collections::BTreeSet::new();
    for item in items {
        if item.has_text || item.provisional_text_link {
            set.insert("text/plain".to_owned());
        }
        if item.has_url || item.provisional_uri_list {
            set.insert("text/uri-list".to_owned());
        }
        if item.has_file || item.unknown_file_type {
            set.insert("files".to_owned());
            for mime in &item.file_mimes {
                let lower = mime.to_ascii_lowercase();
                if lower
                    .split_once('/')
                    .is_some_and(|(fam, sub)| IANA_FILE_FAMILIES.contains(&fam) && !sub.is_empty())
                {
                    set.insert(lower);
                }
            }
        }
        for custom in &item.custom_types {
            if is_valid_custom_type(custom) {
                set.insert(custom.clone());
            }
        }
    }
    set.into_iter().collect()
}

/// Semantic drop verdict at a point `(x, y)` (D3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Unclaimed: no `drop` target, native field keeps drag, or trusted own-source self-hover.
    Cancel,
    /// Accepted: `drop` target matched and source allows copy.
    Copy,
    /// Explicitly refused by target (`dropAccept`, `dropReject`, or source mask).
    Forbidden,
}

/// Computes the single semantic verdict at a point (D3).
pub fn compute_verdict(
    has_drop: bool,
    source_allows_copy: bool,
    field_keeps_native: bool,
    is_own_source_self_hover: bool,
    accepts: bool,
) -> Verdict {
    if !has_drop || field_keeps_native {
        return Verdict::Cancel;
    }
    if source_allows_copy && accepts {
        return Verdict::Copy;
    }
    if is_own_source_self_hover {
        return Verdict::Cancel;
    }
    Verdict::Forbidden
}

/// One decoded custom item before release-time `dropReject` filtering and
/// aggregate 1 MiB budget charging.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedCustomItem {
    /// 0-based physical/logical source item index (`0..=255`).
    pub index: u16,
    /// Validated `x-exact/<name>` custom type.
    pub custom_type: String,
    /// Validated UTF-8 payload (`<= 64 KiB`).
    pub data: String,
}

/// Applies D1's deterministic release-time custom-item pipeline:
/// 1. Validates individual item bounds (`index < 256`, valid custom type,
///    `data.len() <= 64 KiB`) and sorts by ascending `index` (keeping the first
///    entry if duplicate indices appear).
/// 2. Filters out `dropReject` values (exact UTF-8 byte equality) **before**
///    charging the 1 MiB aggregate delivery budget.
/// 3. Charges [`MAX_DROP_CUSTOM_BYTES`] in strict ascending `index` order,
///    returning `(admitted, skipped_for_budget)`.
pub fn filter_and_budget_custom_items(
    mut decoded: Vec<DecodedCustomItem>,
    reject: &[String],
) -> (Vec<DecodedCustomItem>, usize) {
    decoded.retain(|item| {
        (item.index as usize) < MAX_DROP_CUSTOM_ITEMS
            && is_valid_custom_type(&item.custom_type)
            && is_valid_custom_data(&item.data)
    });
    decoded.sort_by_key(|item| item.index);
    decoded.dedup_by_key(|item| item.index);

    let mut admitted = Vec::with_capacity(decoded.len());
    let mut used = 0usize;
    let mut skipped_budget = 0usize;
    for item in decoded {
        if is_rejected_value(&item.data, reject) {
            continue;
        }
        let len = item.data.len();
        if used.saturating_add(len) > MAX_DROP_CUSTOM_BYTES {
            skipped_budget += 1;
            continue;
        }
        used += len;
        admitted.push(item);
    }
    (admitted, skipped_budget)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Deserialize)]
    struct Cases {
        custom_types: Vec<CustomTypeCase>,
        apple_types: Vec<AppleTypeCase>,
        drop_accept_literals: Vec<DropAcceptLiteralCase>,
        drop_accept_bound: Vec<DropAcceptBoundCase>,
        drop_reject_wire: Vec<DropRejectWireCase>,
        drop_reject_equality: Vec<DropRejectEqCase>,
        offer_matching: Vec<OfferMatchCase>,
        golden_items: Vec<GoldenItemsCase>,
        budget_ordering: Vec<BudgetCase>,
        ending_literals: Vec<DropAcceptLiteralCase>,
        ending_bound: Vec<DropAcceptBoundCase>,
        ending_matching: Vec<OfferMatchCase>,
    }

    #[derive(Deserialize)]
    struct CustomTypeCase {
        input: String,
        valid: bool,
    }

    #[derive(Deserialize)]
    struct AppleTypeCase {
        raw: String,
        exact: Option<String>,
        reserved: bool,
    }

    #[derive(Deserialize)]
    struct DropAcceptLiteralCase {
        input: String,
        ok: bool,
        tokens: Option<Vec<String>>,
        is_none: Option<bool>,
    }

    #[derive(Deserialize)]
    struct DropAcceptBoundCase {
        input: Option<String>,
        kind: String,
        tokens: Vec<String>,
        refusals: usize,
    }

    #[derive(Deserialize)]
    struct DropRejectWireCase {
        wire: String,
        decoded: Option<Vec<String>>,
    }

    #[derive(Deserialize)]
    struct DropRejectEqCase {
        value: String,
        reject: Vec<String>,
        rejected: bool,
    }

    #[derive(Deserialize)]
    struct OfferItemJson {
        #[serde(default)]
        has_text: bool,
        #[serde(default)]
        has_url: bool,
        #[serde(default)]
        has_file: bool,
        #[serde(default)]
        file_mimes: Vec<String>,
        #[serde(default)]
        unknown_file_type: bool,
        #[serde(default)]
        provisional_uri_list: bool,
        #[serde(default)]
        provisional_text_link: bool,
        #[serde(default)]
        file_name: Option<String>,
        #[serde(default)]
        unknown_file_name: bool,
        #[serde(default)]
        custom_types: Vec<String>,
        #[serde(default)]
        local_custom_data: Option<[String; 2]>,
    }

    impl From<OfferItemJson> for OfferItem {
        fn from(j: OfferItemJson) -> Self {
            OfferItem {
                has_text: j.has_text,
                has_url: j.has_url,
                has_file: j.has_file,
                file_mimes: j.file_mimes,
                unknown_file_type: j.unknown_file_type,
                provisional_uri_list: j.provisional_uri_list,
                provisional_text_link: j.provisional_text_link,
                file_name: j.file_name,
                unknown_file_name: j.unknown_file_name,
                custom_types: j.custom_types,
                local_custom_data: j.local_custom_data.map(|[a, b]| (a, b)),
            }
        }
    }

    #[derive(Deserialize)]
    struct OfferMatchCase {
        name: String,
        accept: Option<String>,
        #[serde(default)]
        reject: Vec<String>,
        #[serde(default)]
        local_provenance: bool,
        items: Vec<OfferItemJson>,
        expected: bool,
        expected_types: Option<Vec<String>>,
        expected_count: Option<usize>,
    }

    #[derive(Deserialize)]
    struct GoldenItemsCase {
        name: String,
        accept: String,
        offered: Vec<Vec<String>>,
        expected_winners: Vec<Option<String>>,
    }

    #[derive(Deserialize)]
    struct RepeatStringJson {
        #[serde(rename = "char")]
        ch: String,
        len: usize,
    }

    #[derive(Deserialize)]
    struct BudgetItemJson {
        index: u16,
        #[serde(rename = "type")]
        custom_type: String,
        data_len: usize,
        #[serde(default)]
        data: Option<String>,
        #[serde(default)]
        data_char: Option<String>,
    }

    #[derive(Deserialize)]
    struct BudgetCase {
        name: String,
        reject: Vec<String>,
        #[serde(default)]
        reject_repeat: Vec<RepeatStringJson>,
        items: Vec<BudgetItemJson>,
        expected_indices: Vec<u16>,
        expected_skipped_budget: usize,
    }

    #[test]
    fn shared_cases_json_matches_rust_reference() {
        let raw = include_str!("drag_accept/cases.json");
        let cases: Cases = serde_json::from_str(raw).expect("valid cases.json");

        for c in cases.custom_types {
            assert_eq!(
                is_valid_custom_type(&c.input),
                c.valid,
                "custom_type {:?}",
                c.input
            );
            if c.valid {
                let apple = apple_custom_type(&c.input).expect("apple mapping");
                assert_eq!(
                    from_apple_custom_type(&apple).as_deref(),
                    Some(c.input.as_str())
                );
            }
        }

        for c in cases.apple_types {
            assert_eq!(
                from_apple_custom_type(&c.raw),
                c.exact,
                "apple_type {:?}",
                c.raw
            );
            assert_eq!(
                is_reserved_apple_custom_type(&c.raw),
                c.reserved,
                "apple reserved {:?}",
                c.raw
            );
        }

        for c in cases
            .drop_accept_literals
            .into_iter()
            .chain(cases.ending_literals)
        {
            let parsed = parse_drop_accept_literal(&c.input);
            assert_eq!(parsed.is_ok(), c.ok, "literal {:?}", c.input);
            if let Ok(rule) = parsed {
                if c.is_none == Some(true) {
                    assert_eq!(rule, DropAcceptRule::None, "literal {:?}", c.input);
                } else if let Some(expected_tokens) = c.tokens {
                    let DropAcceptRule::Tokens(got) = rule else {
                        panic!("expected tokens for {:?}", c.input);
                    };
                    let got: Vec<String> = got.iter().map(AcceptToken::as_str).collect();
                    assert_eq!(got, expected_tokens, "literal {:?}", c.input);
                }
            }
        }

        for c in cases
            .drop_accept_bound
            .into_iter()
            .chain(cases.ending_bound)
        {
            let (rule, refusals) = parse_drop_accept_bound(c.input.as_deref());
            assert_eq!(refusals.len(), c.refusals, "bound refusals {:?}", c.input);
            match c.kind.as_str() {
                "omitted" => assert_eq!(rule, DropAcceptRule::Omitted),
                "none" => assert_eq!(rule, DropAcceptRule::None),
                "tokens" => {
                    let DropAcceptRule::Tokens(got) = rule else {
                        panic!("expected tokens for {:?}", c.input);
                    };
                    let got: Vec<String> = got.iter().map(AcceptToken::as_str).collect();
                    assert_eq!(got, c.tokens, "bound tokens {:?}", c.input);
                }
                other => panic!("unknown kind {other}"),
            }
        }

        for c in cases.drop_reject_wire {
            let got = decode_drop_reject(&c.wire);
            assert_eq!(got, c.decoded, "dropReject wire {:?}", c.wire);
            if let Some(ref vals) = c.decoded {
                let refs: Vec<&str> = vals.iter().map(String::as_str).collect();
                let reencoded = encode_drop_reject(&refs);
                assert_eq!(reencoded, c.wire, "canonical encode for {:?}", vals);
                assert_eq!(decode_drop_reject(&reencoded).as_ref(), Some(vals));
            }
        }

        for c in cases.drop_reject_equality {
            assert_eq!(
                is_rejected_value(&c.value, &c.reject),
                c.rejected,
                "reject eq {:?} in {:?}",
                c.value,
                c.reject
            );
        }

        for c in cases
            .offer_matching
            .into_iter()
            .chain(cases.ending_matching)
        {
            let (rule, _) = parse_drop_accept_bound(c.accept.as_deref());
            let items: Vec<OfferItem> = c.items.into_iter().map(Into::into).collect();
            assert_eq!(
                offer_accepts(&items, &rule, &c.reject, c.local_provenance),
                c.expected,
                "offer_matching {}",
                c.name
            );
            if let Some(expected_types) = c.expected_types {
                assert_eq!(
                    offer_types(&items),
                    expected_types,
                    "offer_types {}",
                    c.name
                );
            }
            if let Some(expected_count) = c.expected_count {
                assert_eq!(
                    count_matching_items(&items, &rule, &c.reject, c.local_provenance),
                    expected_count,
                    "count_matching_items {}",
                    c.name
                );
            }
        }

        for c in cases.golden_items {
            let rule = parse_drop_accept_literal(&c.accept).expect("valid accept");
            let winners: Vec<Option<String>> = c
                .offered
                .iter()
                .map(|offered| rule.winning_custom_type(offered).map(str::to_owned))
                .collect();
            assert_eq!(winners, c.expected_winners, "golden {}", c.name);
        }

        for c in cases.budget_ordering {
            let mut reject = c.reject;
            for r in c.reject_repeat {
                reject.push(r.ch.repeat(r.len));
            }
            let decoded: Vec<DecodedCustomItem> = c
                .items
                .into_iter()
                .map(|it| DecodedCustomItem {
                    index: it.index,
                    custom_type: it.custom_type,
                    data: it.data.unwrap_or_else(|| {
                        it.data_char.as_deref().unwrap_or("a").repeat(it.data_len)
                    }),
                })
                .collect();
            let (admitted, skipped) = filter_and_budget_custom_items(decoded, &reject);
            let indices: Vec<u16> = admitted.iter().map(|i| i.index).collect();
            assert_eq!(indices, c.expected_indices, "budget {}", c.name);
            assert_eq!(skipped, c.expected_skipped_budget, "budget skip {}", c.name);
        }
    }

    #[test]
    fn custom_type_100_byte_boundary() {
        let ok_name = "a".repeat(MAX_CUSTOM_NAME_BYTES);
        let ok = format!("x-exact/{ok_name}");
        assert_eq!(ok.len(), 100);
        assert!(is_valid_custom_type(&ok));
        let too_long = format!("x-exact/{ok_name}b");
        assert_eq!(too_long.len(), 101);
        assert!(!is_valid_custom_type(&too_long));
    }

    #[test]
    fn sixteen_rejected_64k_items_do_not_crowd_out_seventeenth() {
        let excluded = "r".repeat(MAX_CUSTOM_DATA_BYTES);
        let mut items: Vec<DecodedCustomItem> = (0u16..16)
            .map(|index| DecodedCustomItem {
                index,
                custom_type: "x-exact/landmark".into(),
                data: excluded.clone(),
            })
            .collect();
        items.push(DecodedCustomItem {
            index: 16,
            custom_type: "x-exact/landmark".into(),
            data: "1017".into(),
        });
        let (admitted, skipped) = filter_and_budget_custom_items(items, &[excluded]);
        assert_eq!(skipped, 0);
        assert_eq!(admitted.len(), 1);
        assert_eq!(admitted[0].index, 16);
        assert_eq!(admitted[0].data, "1017");
    }

    #[test]
    fn allows_file_decides_release_by_mime_and_name() {
        let csv_only = parse_drop_accept_literal(".csv").unwrap();
        assert!(csv_only.allows_any_file());
        assert!(csv_only.explicit_takes_files_or_custom());
        assert!(!csv_only.allows_file_mime("text/csv"));
        assert!(csv_only.allows_file(&["application/vnd.ms-excel"], Some("rows.csv")));
        assert!(csv_only.allows_file(&[], Some("ROWS.CSV")));
        assert!(!csv_only.allows_file(&["text/csv"], Some("notes.txt")));
        assert!(!csv_only.allows_file(&["text/csv"], None));
        assert!(!csv_only.allows_file(&[], Some("README")));

        let both = parse_drop_accept_literal("text/csv, .csv").unwrap();
        assert!(both.allows_file(&["text/csv"], Some("export.dat")));
        assert!(both.allows_file(&["application/vnd.ms-excel"], Some("rows.csv")));
        assert!(!both.allows_file(&["text/plain"], Some("notes.txt")));

        let kelvin = parse_drop_accept_literal(".k").unwrap();
        assert!(!kelvin.allows_file(&[], Some("report.\u{212A}")));
        assert!(kelvin.allows_file(&[], Some("report.K")));

        let files = parse_drop_accept_literal("files").unwrap();
        assert!(files.allows_file(&[], None));
        assert!(DropAcceptRule::Omitted.allows_file(&[], None));
        assert!(!DropAcceptRule::None.allows_file(&["text/csv"], Some("rows.csv")));
    }

    #[test]
    fn verdict_rules() {
        assert_eq!(
            compute_verdict(false, true, false, false, true),
            Verdict::Cancel
        );
        assert_eq!(
            compute_verdict(true, true, true, false, true),
            Verdict::Cancel
        );
        assert_eq!(
            compute_verdict(true, true, false, false, true),
            Verdict::Copy
        );
        assert_eq!(
            compute_verdict(true, true, false, false, false),
            Verdict::Forbidden
        );
        assert_eq!(
            compute_verdict(true, false, false, false, true),
            Verdict::Forbidden
        );
        assert_eq!(
            compute_verdict(true, true, false, true, false),
            Verdict::Cancel
        );
        assert_eq!(
            compute_verdict(true, true, false, true, true),
            Verdict::Copy
        );
    }
}
