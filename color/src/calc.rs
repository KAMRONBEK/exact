//! `calc()`, `min()`, `max()` and `clamp()` in a canvas colour or font
//! (CSS Values 4 §10). The caller reads the literals, so each value keeps
//! the units and the number syntax it has outside a function.
//! `canvas/calc.js` is the TypeScript recorder's copy; the shared cases in
//! `canvas/tests/cases.txt` hold both to Chrome's answers.

/// What a value measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A number.
    Number,
    /// A percentage, where the caller does not resolve it.
    Percent,
    /// An angle, in degrees.
    Angle,
    /// A length, in px.
    Length,
}

/// A value and what it measures.
pub type Quantity = (f64, Kind);

/// How deep functions and parentheses nest, as in the kernel's lengths.
const MAX_DEPTH: u32 = 32;

/// The value of the math function `text` starts with, and the function's
/// length in bytes. `literal` reads one number, percentage or dimension.
pub fn math(text: &str, literal: fn(&str) -> Option<Quantity>) -> Option<(Quantity, usize)> {
    let mut r = Reader {
        text,
        at: 0,
        depth: 0,
        literal,
    };
    let name = r.word();
    if name.is_empty() || !r.eat(b'(') {
        return None;
    }
    let (value, kind) = r.function(name)?;
    // A NaN that leaves the outermost function is zero.
    let value = if value.is_nan() {
        0.0
    } else {
        value.clamp(f32::MIN.into(), f32::MAX.into())
    };
    Some(((value, kind), r.at))
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
    depth: u32,
    literal: fn(&str) -> Option<Quantity>,
}

impl<'a> Reader<'a> {
    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    fn eat(&mut self, byte: u8) -> bool {
        let found = self.peek() == Some(byte);
        self.at += usize::from(found);
        found
    }

    /// Skip white space and comments. A comment alone does not separate `+`
    /// or `-` from its operands.
    fn space(&mut self) -> bool {
        let mut found = false;
        loop {
            if matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r' | b'\x0c')) {
                found = true;
                self.at += 1;
            } else if let Some(comment) = self.text[self.at..].strip_prefix("/*") {
                self.at = match comment.find("*/") {
                    Some(end) => self.at + end + 4,
                    None => self.text.len(),
                };
            } else {
                return found;
            }
        }
    }

    /// A name, or a number with its sign and unit.
    fn word(&mut self) -> &'a str {
        let rest = &self.text[self.at..];
        let len = rest
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || b"_.%+-".contains(b))
            .count();
        self.at += len;
        &rest[..len]
    }

    fn sum(&mut self) -> Option<Quantity> {
        let mut sum = self.product()?;
        loop {
            let start = self.at;
            let spaced = self.space();
            let sign = match self.peek() {
                Some(b'+') if spaced => 1.0,
                Some(b'-') if spaced => -1.0,
                _ => {
                    self.at = start;
                    return Some(sum);
                }
            };
            self.at += 1;
            if !self.space() {
                return None;
            }
            let (value, kind) = self.product()?;
            if kind != sum.1 {
                return None;
            }
            sum.0 += sign * value;
        }
    }

    fn product(&mut self) -> Option<Quantity> {
        let mut product = self.value()?;
        loop {
            let start = self.at;
            self.space();
            if self.eat(b'*') {
                let (value, kind) = self.value()?;
                product = match (product.1, kind) {
                    (kind, Kind::Number) | (Kind::Number, kind) => (product.0 * value, kind),
                    _ => return None,
                };
            } else if self.eat(b'/') {
                let (value, kind) = self.value()?;
                product = match (product.1, kind) {
                    (kind, Kind::Number) => (product.0 / value, kind),
                    (over, under) if over == under => (product.0 / value, Kind::Number),
                    _ => return None,
                };
            } else {
                self.at = start;
                return Some(product);
            }
        }
    }

    fn value(&mut self) -> Option<Quantity> {
        self.space();
        let word = self.word();
        if self.eat(b'(') {
            return self.function(word);
        }
        let constants = [
            ("e", core::f64::consts::E),
            ("pi", core::f64::consts::PI),
            ("infinity", f64::INFINITY),
            ("-infinity", f64::NEG_INFINITY),
            ("nan", f64::NAN),
        ];
        match constants
            .iter()
            .find(|(name, _)| word.eq_ignore_ascii_case(name))
        {
            Some(&(_, value)) => Some((value, Kind::Number)),
            None => (self.literal)(word),
        }
    }

    /// What follows `name(`, up to its `)`. Bare parentheses have no name.
    fn function(&mut self, name: &str) -> Option<Quantity> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return None;
        }
        let is = |other: &str| name.eq_ignore_ascii_case(other);
        let value = if name.is_empty() || is("calc") {
            self.sum()?
        } else if is("min") {
            self.fold(min)?
        } else if is("max") {
            self.fold(max)?
        } else if is("clamp") {
            self.clamp()?
        } else {
            return None;
        };
        self.space();
        self.depth -= 1;
        self.eat(b')').then_some(value)
    }

    fn comma(&mut self) -> bool {
        self.space();
        self.eat(b',')
    }

    fn fold(&mut self, pick: fn(f64, f64) -> f64) -> Option<Quantity> {
        let mut picked = self.sum()?;
        while self.comma() {
            let (value, kind) = self.sum()?;
            if kind != picked.1 {
                return None;
            }
            picked.0 = pick(picked.0, value);
        }
        Some(picked)
    }

    /// `clamp()`'s arguments; `none` leaves its side open.
    fn clamp(&mut self) -> Option<Quantity> {
        let low = self.bound()?;
        let (mut value, kind) = self.comma().then(|| self.sum())??;
        let high = self.comma().then(|| self.bound())??;
        if [low, high].iter().flatten().any(|bound| bound.1 != kind) {
            return None;
        }
        if let Some((high, _)) = high {
            value = min(value, high);
        }
        if let Some((low, _)) = low {
            value = max(value, low);
        }
        Some((value, kind))
    }

    fn bound(&mut self) -> Option<Option<Quantity>> {
        self.space();
        let start = self.at;
        if self.word().eq_ignore_ascii_case("none") {
            return Some(None);
        }
        self.at = start;
        self.sum().map(Some)
    }
}

/// As `f64::min`, but a NaN on either side is the answer.
fn min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

fn max(a: f64, b: f64) -> f64 {
    -min(-a, -b)
}
