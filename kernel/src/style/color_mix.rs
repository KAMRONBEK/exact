//! @ref LLP 1095 D10 — a run-time `color-mix(in srgb, …)` of two opaque sRGB
//! colours. No kernel grammar calls [`resolve`], leaving literal probes untouched.

use crate::gradient::MAX_LAYERS;
use cssparser::{ParseError, Parser, SourcePosition, Token::*};
use exact_color::{Parsed::Legacy, Space::Srgb};
use std::cmp::Ordering::{self, Equal, Greater, Less};

/// Replaces each opaque `color-mix(in srgb, A, B)` outside strings and `url()`
/// with unrounded `rgb(r g b)`.
pub fn resolve(text: &str) -> Option<String> {
    resolve_layers(text).map(|(css, _)| css)
}

/// [`resolve`], plus per-layer scheme masks (`1` light, `2` dark) for up to
/// [`MAX_LAYERS`] comma-separated top-level layers.
pub fn resolve_layers(text: &str) -> Option<(String, [u8; MAX_LAYERS])> {
    let (mut p, mut layers) = (Parser::new(text), [0u8; MAX_LAYERS]);
    let mut out = (String::new(), p.position());
    write(&mut p, &mut out, 0, (3, false), Some(&mut layers));
    (!out.0.is_empty()).then(|| (out.0 + p.slice_from(out.1), layers))
}

fn skip(p: &mut Parser) -> Result<u8, ParseError<()>> {
    while p.next_including_whitespace_and_comments().is_ok() {}
    Ok(0)
}

/// Scans a block, returning the scheme mask (`1` light, `2` dark) of resolved calls.
fn write(
    p: &mut Parser,
    out: &mut (String, SourcePosition),
    d: u8,
    (scope, in_ld): (u8, bool),
    mut layers: Option<&mut [u8; MAX_LAYERS]>,
) -> u8 {
    const MAX_DEPTH: u8 = 32;
    debug_assert!(scope <= 3);
    if d >= MAX_DEPTH {
        return 0;
    }
    let (mut schemes, mut arm, mut layer) = (0u8, if in_ld { 1u8 } else { 3 }, 0usize);
    loop {
        let start = p.position();
        let kind = match p.next_including_whitespace_and_comments() {
            Ok(Comma) if in_ld => {
                arm = (arm << 1).min(4);
                continue;
            }
            Ok(Comma) if layers.is_some() => {
                layer = layer.saturating_add(1);
                continue;
            }
            Ok(Function(n)) => match n.to_ascii_lowercase().as_str() {
                "color-mix" => 1u8,
                // Skip functions whose bodies hold URLs or web-only/role fallbacks
                // that native hosts do not evaluate as colour stops.
                "url" | "var" | "-exact-platform-color" => 2,
                "light-dark" => 3,
                _ => 0,
            },
            Ok(ParenthesisBlock | SquareBracketBlock | CurlyBracketBlock) => 0,
            Ok(_) => continue,
            Err(_) => return schemes,
        };
        let cur = scope & arm;
        let Ok((css, hit)) = p.parse_nested_block(|p| {
            Ok::<_, ParseError<()>>(match kind {
                1 => mix_srgb(p).map_or((None, 0), |css| (Some(css), cur)),
                2 => (None, skip(p).unwrap_or(0)),
                _ => (None, write(p, out, d + 1, (cur, kind == 3), None)),
            })
        }) else {
            continue;
        };
        debug_assert!(hit <= 3);
        schemes |= hit;
        if let Some(slot) = layers.as_deref_mut().and_then(|s| s.get_mut(layer)) {
            *slot |= hit;
        }
        if let Some(css) = css {
            debug_assert!(!css.is_empty());
            out.0.extend([p.slice(out.1..start), &css]);
            out.1 = p.position();
        }
    }
}

const BASE: u64 = 1_000_000_000;

fn mix_srgb(args: &mut Parser) -> Option<String> {
    let mut part = |c| take_part(args).filter(|p| p.1 == c).map(|p| p.0);
    let (m, a, b) = (part(true)?, part(true)?, part(false)?);
    matches!(m.as_slice(), [i, s] if i.eq_ignore_ascii_case("in") && s.eq_ignore_ascii_case("srgb"))
        .then_some(())?;
    let ((a, p), (b, q)) = (operand(&a)?, operand(&b)?);
    // CSS Color 5 §3.1: omitted weight is 100% less the other (50% if both); <100% stays refused.
    let channels = match (p, q) {
        (None, None) => std::array::from_fn(|i| 0.5 * (f64::from(a[i]) + f64::from(b[i]))),
        (Some(p), q) => mix_pcts(a, b, &p, q.as_ref())?,
        (None, Some(q)) => mix_pcts(b, a, &q, None)?,
    };
    debug_assert!(channels.iter().all(|v| (0.0..=255.0).contains(v)));
    let [r, g, b] = channels.map(exact_num::js);
    Some(format!("rgb({r} {g} {b})"))
}

/// Exact decimal weighted average over 8-bit sRGB channels, rounded once to `f64`.
fn mix_pcts(a: [u8; 3], b: [u8; 3], p: &Pct, q: Option<&Pct>) -> Option<[f64; 3]> {
    // A weight <= 10^-350 beside >= 100% shifts a channel by < 2.55e-349 << 2^-1075.
    let tiny = |x: &Pct| x.0.is_empty() || x.1 <= -350;
    let lo_of = |x: &Pct| x.1.saturating_sub(x.0.len() as i64 - 1);
    let (pv, qv, d) = match q {
        q if tiny(p) && q.is_none_or(|q| q.1 == 2) => return Some(b.map(f64::from)),
        q if p.1 == 2 && q.is_none_or(tiny) => return Some(a.map(f64::from)),
        None => {
            let (pv, d) = (limbs(&p.0, 0), limbs("1", (2 - lo_of(p)) as usize));
            let mut qv = d.clone();
            sub_one(&mut qv, &pv);
            (pv, qv, d)
        }
        Some(q) => {
            let (pl, ql, lt) = (lo_of(p), lo_of(q), p.1 < 2 && q.1 < 2);
            if lt && (p.0.is_empty() || q.0.is_empty() || p.1.max(q.1) < 1 || q.1 < pl || p.1 < ql)
            {
                return None;
            }
            let lo = pl.min(ql);
            let pv = limbs(&p.0, (pl - lo) as usize);
            let qv = limbs(&q.0, (ql - lo) as usize);
            let d = add_scaled(&pv, 1, &qv, 1);
            (!lt || cmp_limbs(&d, &limbs("1", (2 - lo) as usize)) != Less).then_some(())?;
            (pv, qv, d)
        }
    };
    let d8 = add_scaled(&d, 256, &[], 0);
    Some(std::array::from_fn(|i| match a[i] == b[i] {
        true => f64::from(a[i]),
        false => div_f64(add_scaled(&pv, u64::from(a[i]), &qv, u64::from(b[i])), &d8),
    }))
}

fn limbs(sig: &str, shift: usize) -> Vec<u32> {
    debug_assert!(!sig.is_empty() && sig.as_bytes()[0] != b'0');
    let mut out = vec![0u32; (sig.len() + shift).div_ceil(9)];
    for (i, &b) in sig.as_bytes().iter().rev().enumerate() {
        let p = i + shift;
        out[p / 9] += u32::from(b - b'0') * 10u32.pow((p % 9) as u32);
    }
    out
}

fn cmp_limbs(a: &[u32], b: &[u32]) -> Ordering {
    a.len()
        .cmp(&b.len())
        .then_with(|| a.iter().rev().cmp(b.iter().rev()))
}

fn add_scaled(a: &[u32], ma: u64, b: &[u32], mb: u64) -> Vec<u32> {
    let get = |v: &[u32], i| u64::from(*v.get(i).unwrap_or(&0));
    let (mut out, mut carry) = (Vec::with_capacity(a.len().max(b.len()) + 1), 0u64);
    for i in 0..a.len().max(b.len()) {
        let s = get(a, i) * ma + get(b, i) * mb + carry;
        out.push((s % BASE) as u32);
        carry = s / BASE;
    }
    out.extend((carry > 0).then_some(carry as u32));
    out.truncate(out.iter().rposition(|&x| x != 0).map_or(0, |i| i + 1));
    out
}

fn sub_one(a: &mut Vec<u32>, b: &[u32]) {
    let mut borrow = 0i64;
    for (i, slot) in a.iter_mut().enumerate() {
        let d = i64::from(*slot) - i64::from(*b.get(i).unwrap_or(&0)) - borrow;
        borrow = i64::from(d < 0);
        *slot = (d + borrow * BASE as i64) as u32;
    }
    debug_assert_eq!(borrow, 0);
    a.truncate(a.iter().rposition(|&x| x != 0).map_or(0, |i| i + 1));
}

/// Exact `f64` for `0 < r * 256 / d8 <= 255`, preserving the exact side of half-bytes.
fn div_f64(mut r: Vec<u32>, d8: &[u32]) -> f64 {
    debug_assert_eq!(cmp_limbs(&r, d8), Less);
    let mut exp = 8i32;
    while cmp_limbs(&r, d8) == Less && exp > -1075 {
        let s = if r.len() + 1 < d8.len() { 29 } else { 1 }.min(exp + 1075);
        r = add_scaled(&r, 1 << s, &[], 0);
        exp -= s;
    }
    let bits = (exp + 1075).min(53) as u32;
    let (mut sig, mut k, mut rem2) = (0u64, 0u64, Less);
    for i in 0..bits {
        if exp - i as i32 == -1 {
            (k, rem2) = (sig, cmp_limbs(&r, d8));
        }
        sig <<= 1;
        if cmp_limbs(&r, d8) != Less {
            sub_one(&mut r, d8);
            sig |= 1;
        }
        r = add_scaled(&r, 2, &[], 0);
    }
    let round = cmp_limbs(&r, d8);
    sig += u64::from(round == Greater || (round == Equal && sig & 1 != 0));
    let shift = exp - bits as i32 + 1;
    let pow2 = |e: i32| f64::from_bits(((e + 1023) as u64) << 52);
    let v = sig as f64 * pow2(shift.max(-1022)) * pow2((shift + 1022).min(0));
    let half = k as f64 + 0.5;
    match rem2 {
        Less if v >= half => half.next_down(),
        Greater if v < half => half,
        _ => v,
    }
}

/// Reads up to 2 tokens until `,` or EOF, returning `(words, saw_comma)`.
fn take_part<'i>(p: &mut Parser<'i>) -> Option<(Vec<&'i str>, bool)> {
    let mut words = Vec::with_capacity(2);
    loop {
        let start = p.position();
        match p.next_including_whitespace_and_comments() {
            Ok(WhiteSpace(_)) => continue,
            Ok(Comment(_)) => return None,
            Ok(Comma) => return Some((words, true)),
            Ok(Function(_) | ParenthesisBlock | SquareBracketBlock | CurlyBracketBlock) => {
                p.parse_nested_block(skip).ok()?;
            }
            Ok(_) => {}
            Err(_) => return Some((words, false)),
        }
        (words.len() < 2).then_some(())?;
        words.push(p.slice_from(start));
    }
}

/// Exact decimal percentage in `0..=100`: trimmed nonzero-bounded ASCII digits
/// and most-significant place `10^pos` (or empty/`0` for zero).
struct Pct(String, i64);

/// An opaque legacy sRGB colour (hex, named, `rgb()`) as 8-bit RGB channels.
fn operand(words: &[&str]) -> Option<([u8; 3], Option<Pct>)> {
    let srgb = |w: &str| match exact_color::parse(w)? {
        Legacy(c, w) if w.space == Srgb && w.alpha == 1.0 && w.missing == [false; 4] => {
            Some([c.r, c.g, c.b])
        }
        _ => None,
    };
    let pair = |c, w| Some((srgb(c)?, Some(parse_pct(w)?)));
    match words {
        [c] => Some((srgb(c)?, None)),
        [x, y] => pair(x, y).or_else(|| pair(y, x)),
        _ => None,
    }
}

/// Parses a CSS `<percentage>` token and validates exact range `0..=100`.
fn parse_pct(w: &str) -> Option<Pct> {
    let raw = w.strip_suffix('%')?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let u = raw.strip_prefix(['+', '-']).unwrap_or(raw);
    let (mant, exp_s) = u.split_once(['e', 'E']).unwrap_or((u, "0"));
    digits(exp_s.strip_prefix(['+', '-']).unwrap_or(exp_s)).then_some(())?;
    let (whole, frac) = mant.split_once('.').unwrap_or((mant, "0"));
    let whole = if mant.starts_with('.') { "0" } else { whole };
    (digits(whole) && digits(frac)).then_some(())?;
    let (whole, frac) = (whole.trim_start_matches('0'), frac.trim_end_matches('0'));
    let (sig, shift) = match (whole, frac.bytes().position(|b| b != b'0')) {
        ("", None) => return Some(Pct(String::new(), 0)),
        ("", Some(lead)) => (frac[lead..].to_string(), -(lead as i64) - 1),
        (w, None) => (w.trim_end_matches('0').to_string(), w.len() as i64 - 1),
        (w, Some(_)) => (format!("{w}{frac}"), w.len() as i64 - 1),
    };
    (!raw.starts_with('-')).then_some(())?;
    let cap = if exp_s.starts_with('-') { -1 } else { 1 } * (i64::MAX / 2);
    let pos = shift.saturating_add(exp_s.parse::<i64>().unwrap_or(cap));
    (pos < 2 || (pos == 2 && sig == "1")).then_some(())?;
    Some(Pct(sig, pos))
}

#[cfg(test)]
#[path = "color_mix_tests.rs"]
mod tests;
