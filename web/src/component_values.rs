//! Follow values through shared component bodies (LLP 1172.007.000 D5).
use super::Graph;
use exact_plan::ComponentUsesId;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy)]
pub(super) enum Flow {
    Local,
    Enter(ComponentUsesId),
    Leave(ComponentUsesId),
    /// A delivery such as a route result can cross unrelated calls.
    Any,
}

// The vertex where the value entered the current body. A value originating
// inside the body, such as input from a password field, can be in any call.
type Entry = Option<usize>;

#[derive(Default)]
struct Binding {
    callers: Vec<Entry>,
    exits: Vec<usize>,
}

impl Graph {
    pub(super) fn connect(&mut self, read: usize, write: usize, flow: Flow) {
        if read != self.clean {
            self.edges[read].push((write, flow));
        }
    }

    // A number check belongs to the receiving end of a binding.
    pub(super) fn delivered(&mut self, value: usize, flow: Flow) -> usize {
        let received = self.value([]);
        self.connect(value, received, flow);
        received
    }

    /// Trace each input through a shared body once. Match its exits to the calls
    /// that supplied it, whether the caller or the exit is discovered first.
    /// This avoids expanding all the paths through nested shared bodies.
    pub(super) fn close(&self, seeds: &[usize]) -> Vec<bool> {
        let mut any = vec![false; self.edges.len()];
        let mut seen = HashSet::new();
        let mut bindings = HashMap::<(usize, ComponentUsesId), Binding>::new();
        let mut pending: Vec<(Entry, usize)> = seeds.iter().map(|&seed| (None, seed)).collect();
        while let Some((entry, at)) = pending.pop() {
            if any[at] {
                continue;
            }
            match entry {
                None => any[at] = true,
                Some(input) if !seen.insert((input, at)) => continue,
                Some(_) => {}
            }
            for &(to, flow) in &self.edges[at] {
                match flow {
                    Flow::Local => pending.push((entry, to)),
                    Flow::Any => pending.push((None, to)),
                    Flow::Enter(call) => {
                        let binding = bindings.entry((to, call)).or_default();
                        binding.callers.push(entry);
                        pending.extend(binding.exits.iter().map(|&exit| (entry, exit)));
                        pending.push((Some(to), to));
                    }
                    Flow::Leave(call) => {
                        let Some(input) = entry else {
                            pending.push((None, to));
                            continue;
                        };
                        let binding = bindings.entry((input, call)).or_default();
                        binding.exits.push(to);
                        pending.extend(binding.callers.iter().map(|&caller| (caller, to)));
                    }
                }
            }
        }
        for (_, vertex) in seen {
            any[vertex] = true;
        }
        any
    }
}
