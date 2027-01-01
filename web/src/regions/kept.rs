//! What a session of `exact dev` keeps of the last split, so that a save parses only the statements
//! that it changed (LLP 1243.001 D6).
use super::data_library::{read, read_among, Activation, Statement};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(crate) struct Kept {
    /// The scripts of the last split by what reads them.
    pub(super) scripts: BTreeMap<String, Activation>,
    /// The code that each view got. It parsed as a module.
    pub(super) views: BTreeMap<String, String>,
    /// How many bytes the reads have parsed.
    #[cfg(test)]
    pub(super) parsed: usize,
}

impl Kept {
    /// Reads `source` as [`read`] does, from the last script of that name if there is one.
    pub(super) fn read(
        kept: Option<&mut Self>,
        name: &str,
        source: &str,
    ) -> Result<Activation, String> {
        let Some(kept) = kept else {
            return read(source);
        };
        let last = kept.scripts.remove(name);
        let edited = last.and_then(|last| edited(last, source));
        let (activation, _parsed) = match edited {
            Some(edited) => edited,
            None => (read(source)?, source.len()),
        };
        #[cfg(test)]
        {
            kept.parsed += _parsed;
        }
        Ok(activation)
    }
}

/// How many bytes `a` and `b` have in common at their start.
fn common<'a>(a: impl Iterator<Item = &'a u8>, b: impl Iterator<Item = &'a u8>) -> usize {
    a.zip(b).take_while(|(a, b)| a == b).count()
}

/// The activation of `source`, with every statement of `last` that stands outside the changed text,
/// and how many bytes were parsed. `None` if the edit could change what such a statement means.
fn edited(mut last: Activation, source: &str) -> Option<(Activation, usize)> {
    let (old, new) = (last.source.as_bytes(), source.as_bytes());
    let before = common(old.iter(), new.iter()).min(last.body.1);
    let rest = old.len().min(new.len()) - before;
    let after = common(old[before..].iter().rev(), new[before..].iter().rev()).min(rest);
    if before < last.body.0 || after < old.len() - last.body.1 {
        return None;
    }
    // Only one of two functions of a name declares it, and the other may be what others read.
    let doubled = |statements: &[Statement]| {
        let mut functions = statements.iter().filter(|s| s.hoisted);
        functions.any(|s| s.declares.is_empty())
    };
    if doubled(&last.statements) {
        return None;
    }
    // Nothing that follows such an end can continue the statement.
    let closed = |s: &Statement, text: &[u8]| s.hoisted || text[s.end - 1] == b';';
    let count = last.statements.len();
    let mut first = last.statements.partition_point(|s| s.end <= before);
    while first > 0 && !closed(&last.statements[first - 1], old) {
        first -= 1;
    }
    let next = last
        .statements
        .partition_point(|s| s.start < old.len() - after);
    let next = next.max(first);
    let from = first
        .checked_sub(1)
        .map_or(last.body.0, |i| last.statements[i].end);
    let to = last.statements.get(next).map_or(last.body.1, |s| s.start);
    let moved = |at: usize| at + new.len() - old.len();
    let changed = &source[from..moved(to)];

    let mut tail = last.statements.split_off(next);
    let replaced = last.statements.split_off(first);
    for s in last.statements.iter_mut().chain(&mut tail) {
        s.unsettle();
    }
    // The same function around the changed text, so what its head binds is bound there too.
    let head = &source[..last.body.0];
    let around: Vec<_> = last.statements.iter().chain(&tail).collect();
    let mut middle = read_among(&format!("{head}{changed}}}"), &around).ok()?;
    if let Some(s) = middle.statements.last() {
        if next < count && !closed(s, middle.source.as_bytes()) {
            return None;
        }
    }
    if doubled(&middle.statements) {
        return None;
    }
    let parsed = middle.source.len();
    middle.shift(head.len(), (from - head.len()) as isize);

    let names = |statements: &[Statement]| -> BTreeSet<String> {
        statements
            .iter()
            .flat_map(|s| s.declares.iter().cloned())
            .collect()
    };
    let (gone, come) = (names(&replaced), names(&middle.statements));
    // A name that two statements declare is an error, or one that `var` declares twice.
    if around
        .iter()
        .flat_map(|s| &s.declares)
        .any(|name| come.contains(name))
    {
        return None;
    }
    // Other statements read a function's parameters, and whether a name is a function.
    let functions = |statements: &[Statement]| -> BTreeMap<String, Vec<String>> {
        let functions = statements.iter().filter(|s| s.hoisted);
        let named =
            functions.filter_map(|s| Some((s.declares.first()?.clone(), s.parameters.clone())));
        named.collect()
    };
    let (were, are) = (functions(&replaced), functions(&middle.statements));
    if gone
        .intersection(&come)
        .any(|name| were.get(name) != are.get(name))
    {
        return None;
    }

    // Positions in the old text until the shift below.
    let stays = |at: usize| !(from..to).contains(&at);
    last.globals.retain(|(_, at)| stays(*at));
    last.dispatches.retain(|(_, at)| stays(*at));
    last.symbols.retain(|(_, at)| stays(*at));
    for binding in last.bound.values_mut() {
        binding.uses.retain(|u| stays(u.at));
    }
    let mut names = gone.difference(&come);
    let read_still = names.any(|name| !last.bound[name].uses.is_empty());
    if read_still || last.globals.iter().any(|(name, _)| come.contains(name)) {
        return None;
    }
    last.bound
        .retain(|name, _| !gone.contains(name) || come.contains(name));
    last.statements.append(&mut tail);
    last.shift(to, new.len() as isize - old.len() as isize);

    last.statements.splice(first..first, middle.statements);
    last.globals.append(&mut middle.globals);
    last.dispatches.append(&mut middle.dispatches);
    last.symbols
        .extend(middle.symbols.into_iter().filter(|(_, at)| *at >= from));
    for (name, mut binding) in middle.bound {
        match last.bound.get_mut(&name) {
            Some(known) => {
                known.uses.append(&mut binding.uses);
                if come.contains(&name) {
                    known.at = binding.at;
                }
            }
            None => {
                last.bound.insert(name, binding);
            }
        }
    }
    last.globals.sort_by_key(|(_, at)| *at);
    last.dispatches.sort_by_key(|(_, at)| *at);
    last.symbols.sort_by_key(|(_, at)| *at);
    last.bound
        .values_mut()
        .for_each(|b| b.uses.sort_by_key(|u| u.at));
    last.source = source.to_owned();
    Some((last, parsed))
}

#[cfg(test)]
#[path = "kept_tests.rs"]
mod tests;
