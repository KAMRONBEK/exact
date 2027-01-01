//! Checked type information carried from a view to publication.

use super::{ComponentTypes, Sink, Ty};
use contract_syntax::Span;
use std::collections::BTreeMap;

pub(super) type SurfaceArguments = BTreeMap<(u32, Span), Option<Vec<Ty>>>;

impl Sink {
    pub(super) fn surface_arguments(&mut self, instance: u32, span: Span, args: Vec<Ty>) {
        if let Some(surfaces) = &mut self.surfaces {
            surfaces
                .entry((instance, span))
                .and_modify(|previous| {
                    if previous.as_ref() != Some(&args) {
                        *previous = None;
                    }
                })
                .or_insert(Some(args));
        }
    }
}

impl ComponentTypes {
    /// A checked surface's argument types at its expanded component instance.
    pub fn surface_arguments(&self, instance: u32, span: Span) -> Option<&[Ty]> {
        self.surfaces.get(&(instance, span))?.as_deref()
    }

    /// Whether a surface was checked here.
    pub fn has_surfaces(&self) -> bool {
        !self.surfaces.is_empty()
    }

    /// Key the surfaces by the instances of another expansion, each of which stands for
    /// `originals[instance]` of this one. One that stands for none takes the types on which
    /// every instance agrees.
    pub fn place_surfaces(&mut self, originals: &[Vec<usize>]) {
        let checked = std::mem::take(&mut self.surfaces);
        let mut placed: BTreeMap<usize, Vec<u32>> = BTreeMap::new();
        let mut unplaced = Vec::new();
        for (instance, originals) in (0..).zip(originals) {
            for &original in originals {
                placed.entry(original).or_default().push(instance);
            }
            if originals.is_empty() {
                unplaced.push(instance);
            }
        }
        for ((original, span), args) in checked {
            let places = placed.get(&(original as usize)).into_iter().flatten();
            for &instance in places.chain(&unplaced) {
                self.surfaces
                    .entry((instance, span))
                    .and_modify(|previous| {
                        if *previous != args {
                            *previous = None;
                        }
                    })
                    .or_insert_with(|| args.clone());
            }
        }
    }
}
