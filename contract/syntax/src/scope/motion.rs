//! The keyframes and timelines that animation values name, for module rescoping.

use super::*;
use exact_motion::animation::{is_easing, Role, Slots};
use exact_motion::word::split_top_level;

/// One part of an `animation` literal: text to read, or a computed value.
pub(super) enum Part<'a> {
    Text(&'a mut String),
    Computed,
}

/// What a computed part of a shorthand may be: any part.
const ROLES: [Role; 7] = [
    Role::Time,
    Role::Easing,
    Role::Count,
    Role::Direction,
    Role::Fill,
    Role::Play,
    Role::Name,
];

/// For each literal part of one animation, whether some reading `motion`
/// would accept takes it as the name, and whether some takes it as anything
/// else. A computed part (holding `hole`) whose text says its kind is that
/// kind; any other may be any kind of value, or empty (no part at all). Read
/// exactly, at any length, by the slots each prefix can leave filled: those
/// reachable from the start, and those from which the rest still reads.
pub(super) fn literal_roles(tokens: &[&str], hole: char) -> Vec<(bool, bool)> {
    // What a computed part's own text settles: a quoted one is a name, a
    // function's (`steps(${n}, …)`, in any case) an easing. Any other may be
    // any kind of value — its literal text says nothing for certain (`${x}ms`
    // may read `items`) — and one that is the value alone may also be empty.
    let known = |t: &str| {
        let quoted = t.len() >= 2
            && ((t.starts_with('"') && t.ends_with('"'))
                || (t.starts_with('\'') && t.ends_with('\'')));
        if quoted {
            Some(Role::Name)
        } else if t.contains('(') && is_easing(t) {
            Some(Role::Easing)
        } else {
            None
        }
    };
    // The slots after `token` from `state`, each with whether it was the
    // name: one for a literal, one per kind for an unknown computed part.
    let step = |state: &Slots, token: &str| -> Vec<(Slots, bool)> {
        let mut out = Vec::new();
        if !token.contains(hole) {
            let mut next = state.clone();
            if let Some(role) = next.take(token) {
                out.push((next, role == Role::Name));
            }
            return out;
        }
        match known(token) {
            Some(role) => {
                let mut next = state.clone();
                if next.fill(role) {
                    out.push((next, role == Role::Name));
                }
            }
            None => {
                // Empty: the value adds no part (only a value alone can be).
                if token.chars().all(|c| c == hole) {
                    out.push((state.clone(), false));
                }
                // A comma in the value ends this animation and begins the
                // next (`spin 1s ${sep} pulse 1s`); what it adds on either
                // side is read as more of this kind of guess, so here it is
                // a fresh animation's slots.
                out.push((Slots::default(), false));
                // …and what follows the comma in the same value fills the
                // next animation's slots.
                for role in ROLES {
                    let mut next = Slots::default();
                    if next.fill(role) {
                        out.push((next, role == Role::Name));
                    }
                }
                for role in ROLES {
                    let mut next = state.clone();
                    if next.fill(role) {
                        out.push((next, role == Role::Name));
                    }
                }
            }
        }
        out
    };
    let n = tokens.len();
    let mut forward: Vec<HashSet<Slots>> = vec![HashSet::new(); n + 1];
    forward[0].insert(Slots::default());
    for i in 0..n {
        let next: HashSet<Slots> = forward[i]
            .iter()
            .flat_map(|s| step(s, tokens[i]).into_iter().map(|(t, _)| t))
            .collect();
        forward[i + 1] = next;
    }
    // Any slots at the end read: an animation with no name is dropped by
    // `motion`, not refused.
    let mut alive: Vec<HashSet<Slots>> = vec![HashSet::new(); n + 1];
    alive[n] = forward[n].clone();
    for i in (0..n).rev() {
        let keep: HashSet<Slots> = forward[i]
            .iter()
            .filter(|s| {
                step(s, tokens[i])
                    .iter()
                    .any(|(t, _)| alive[i + 1].contains(t))
            })
            .cloned()
            .collect();
        alive[i] = keep;
    }
    (0..n)
        .map(|i| {
            let mut roles = (false, false);
            for s in &alive[i] {
                for (t, named) in step(s, tokens[i]) {
                    if alive[i + 1].contains(&t) {
                        if named {
                            roles.0 = true;
                        } else {
                            roles.1 = true;
                        }
                    }
                }
            }
            roles
        })
        .collect()
}

impl Rewriter<'_> {
    /// The keyframes an `animation` literal names, where it is written (D5).
    /// In a shorthand that is each comma-separated animation's first word
    /// that is not one of CSS's animation keywords or a number, as CSS reads
    /// it; in `animation-name`, each item. A name computed as the app runs is
    /// matched against the table as it is today: no file can be said to have
    /// written it.
    pub(super) fn animation(&mut self, value: &mut Expr, shorthand: bool) -> R {
        match value {
            Expr::Str(text, span) => {
                let span = *span;
                let mut parts = [Part::Text(text)];
                self.keyframes_in(&mut parts, shorthand, span)
            }
            Expr::Template(template, span) => {
                let span = *span;
                let mut parts: Vec<Part<'_>> = template
                    .iter_mut()
                    .map(|part| match part {
                        TemplatePart::Text(text) => Part::Text(text),
                        TemplatePart::Expr(_) => Part::Computed,
                    })
                    .collect();
                self.keyframes_in(&mut parts, shorthand, span)
            }
            Expr::Ternary(_, yes, no, _) => {
                self.animation(yes, shorthand)?;
                self.animation(no, shorthand)
            }
            Expr::Match { some, none, .. } => {
                self.animation(some, shorthand)?;
                self.animation(none, shorthand)
            }
            _ => Ok(()),
        }
    }

    /// Resolve and rename the keyframes names in a literal's text parts,
    /// using the motion parser's rules for commas, CSS whitespace and
    /// keywords. A keyword can be the name when its slot is already full.
    fn keyframes_in(&self, parts: &mut [Part<'_>], shorthand: bool, span: Span) -> R {
        const HOLE: char = '\u{1}';
        let combined: String = parts
            .iter()
            .map(|part| match part {
                Part::Text(text) => text.as_str(),
                Part::Computed => "\u{1}",
            })
            .collect();
        let mut edits = Vec::new();
        for decl in split_top_level(&combined, ',') {
            let tokens: Vec<_> = split_top_level(decl.trim(), ' ')
                .filter(|t| !t.is_empty())
                .collect();
            // A computed part's slot is known when its text says it
            // (`steps(${n}, …)`, `${d}ms`); otherwise it may be any. Every
            // reading `motion` would accept is tried: a literal is renamed
            // when it is the name in every one, left when it is the name in
            // none, and where it is the name in some but not others and also
            // renamed keyframes, no rename is right, so the compile is
            // refused (LLP 1091 §20).
            let names = if shorthand {
                let roles = literal_roles(&tokens, HOLE);
                // A computed comma may make more than one animation here, each
                // with its name: every literal that is always a name.
                let mut names = Vec::new();
                for (t, (can_name, can_other)) in tokens.into_iter().zip(roles) {
                    if !can_name || t.contains(HOLE) {
                        continue;
                    }
                    if !can_other {
                        names.push(t);
                    } else {
                        let bare = t.trim_matches(|c| c == '"' || c == '\'');
                        if self
                            .scope
                            .get(Kind::Keyframes, bare)
                            .is_some_and(|to| to != bare)
                        {
                            return Err(SyntaxError {
                                id: "contract-animation-ambiguous",
                                message: format!(
                                    "`{t}` beside a computed value is the animation's name or a keyword depending on the value when it runs, and `{t}` here is keyframes another file's `{t}` renamed; quote the name (`'{bare}'`) or name the keyframes otherwise"
                                ),
                                span,
                            });
                        }
                    }
                }
                names
            } else {
                // In `animation-name` each item is one name; a computed comma
                // may separate literals, so every literal is a name.
                tokens.into_iter().filter(|t| !t.contains(HOLE)).collect()
            };
            for token in names {
                let quoted = token.len() >= 2
                    && ((token.starts_with('"') && token.ends_with('"'))
                        || (token.starts_with('\'') && token.ends_with('\'')));
                let name = if quoted {
                    &token[1..token.len() - 1]
                } else {
                    token
                };
                // `none` is no name, in any case unquoted (`motion` drops it).
                if name == "none" || (!quoted && name.eq_ignore_ascii_case("none")) {
                    continue;
                }
                if let Some(to) = self.scope.resolve(Kind::Keyframes, name, span)? {
                    if to != name {
                        let range = combined
                            .substr_range(name)
                            .expect("keyframes names borrow the animation text");
                        edits.push((range, to.to_owned()));
                    }
                }
            }
        }
        if edits.is_empty() {
            return Ok(());
        }
        let mut out = combined;
        for (range, to) in edits.into_iter().rev() {
            out.replace_range(range, &to);
        }
        let mut segments = out.split(HOLE);
        let mut segment = segments.next();
        for part in parts.iter_mut() {
            match part {
                Part::Text(text) => {
                    if let Some(to) = segment.take() {
                        if text.as_str() != to {
                            **text = to.to_owned();
                        }
                    }
                }
                Part::Computed => segment = segments.next(),
            }
        }
        Ok(())
    }

    /// A `-exact-clock(Name)` literal names a timeline where it is written (D5); a
    /// bare name is the clock pass's.
    pub(super) fn timeline(&mut self, value: &mut Expr) -> R {
        match value {
            // A bare name is the clock pass's to rewrite; one another file
            // declares and this file neither names nor binds is recorded with
            // the file's other missing names (§21).
            Expr::Ident(name, span) => {
                if !self.local(name) && self.scope.get(Kind::Timeline, name).is_none() {
                    self.scope.resolve(Kind::Timeline, name, *span)?;
                }
                Ok(())
            }
            Expr::Str(text, span) => {
                let Some(name) = text
                    .trim()
                    .strip_prefix("-exact-clock(")
                    .and_then(|rest| rest.strip_suffix(')'))
                    .map(str::trim)
                else {
                    return Ok(());
                };
                if let Some(to) = self.scope.resolve(Kind::Timeline, name, *span)? {
                    if to != name {
                        *text = format!("-exact-clock({to})");
                    }
                }
                Ok(())
            }
            Expr::Ternary(_, yes, no, _) => {
                self.timeline(yes)?;
                self.timeline(no)
            }
            Expr::Match { some, none, .. } => {
                self.timeline(some)?;
                self.timeline(none)
            }
            // A template with no interpolation is a literal too.
            Expr::Template(parts, span) => {
                if let [TemplatePart::Text(text)] = parts.as_slice() {
                    let mut literal = Expr::Str(text.clone(), *span);
                    self.timeline(&mut literal)?;
                    if let Expr::Str(to, _) = literal {
                        parts[0] = TemplatePart::Text(to);
                    }
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
}
