//! One optional monitor per loaded program. All its expansion attempts share the first
//! refusal, including attempts whose ordinary errors would cause a fallback (LLP 1243.002).

use crate::{File, Span};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// A component name and the number of calls seen so far.
pub type Counts = Vec<(String, usize)>;

/// A sample over the requested limit.
#[derive(Debug)]
pub struct Excess {
    /// Work in progress.
    pub phase: &'static str,
    /// Last selection pass, zero before selection.
    pub pass: usize,
    /// The configured limit and the reading, in sites or bytes.
    pub limit: u64,
    /// The reading that stopped the build.
    pub observed: u64,
    /// True for the memory limit.
    pub memory: bool,
    /// The busiest components, in descending order.
    pub components: Counts,
    /// The node at the sample, or the root when between nodes.
    pub span: Span,
}

struct Monitor {
    sites: Option<usize>,
    memory: Option<u64>,
    sample: Box<dyn Fn(&'static str) -> Option<u64> + Send + Sync>,
    last: Mutex<(usize, Counts)>,
    lowered: AtomicUsize,
    excess: OnceLock<Excess>,
}

/// Clones of the same file belong to one compile. A subsequent build gets a new budget.
#[derive(Clone)]
pub struct Budget(Arc<Monitor>);

impl PartialEq for Budget {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl std::fmt::Debug for Budget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Budget")
            .field("sites", &self.0.sites)
            .field("memory", &self.0.memory)
            .finish()
    }
}

impl File {
    /// The monitor, only on a compile with a requested budget.
    pub fn budget(&self) -> Option<&Budget> {
        self.vnext()?.budget.as_ref()
    }

    /// The first refusal, even when a candidate was discarded.
    pub fn excess(&self) -> Option<&Excess> {
        self.budget()?.0.excess.get()
    }
}

impl Budget {
    /// Attach limits to this compile after loading its sources.
    pub fn attach(
        file: &mut File,
        sites: Option<usize>,
        memory: Option<u64>,
        sample: impl Fn(&'static str) -> Option<u64> + Send + Sync + 'static,
    ) {
        file.names.vnext_mut().budget = Some(Self(Arc::new(Monitor {
            sites,
            memory,
            sample: Box::new(sample),
            last: Mutex::default(),
            lowered: AtomicUsize::new(0),
            excess: OnceLock::new(),
        })));
    }

    /// Keep only the five components with the most calls. Break ties by name.
    pub fn top(counts: impl Iterator<Item = (String, usize)>) -> Counts {
        let mut top: Counts = counts.filter(|(_, n)| *n != 0).collect();
        top.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        top.truncate(crate::progress::NAMED);
        top
    }

    /// Only memory limits need counts after an expansion finishes.
    pub fn tracks_memory(&self) -> bool {
        self.0.memory.is_some()
    }

    /// A complete count replaces a provisional expansion before lowering.
    pub fn components(&self, counts: Counts) {
        self.0.last.lock().unwrap().1 = counts;
    }

    /// Start a selection pass, including one reusing a previously expanded view.
    pub fn select(&self, pass: usize, span: Span) -> bool {
        self.0.last.lock().unwrap().0 = pass;
        self.sample("select", span)
    }

    /// A node can emit any number of rows. Sample by nodes visited, including nested calls.
    pub fn lower_node(&self, span: Span) -> bool {
        self.0.excess.get().is_some()
            || (self.0.lowered.fetch_add(1, Ordering::Relaxed) + 1)
                .is_multiple_of(crate::progress::FIRST_COUNT)
                && self.sample("lower", span)
    }

    /// Sample memory at a phase boundary or within lowering. True stops the compile.
    pub fn sample(&self, phase: &'static str, span: Span) -> bool {
        self.check(phase, span, 0, || None)
    }

    pub(crate) fn next(&self, sites: usize) -> usize {
        let next = if self.0.memory.is_some() {
            sites.saturating_add(crate::progress::FIRST_COUNT)
        } else {
            usize::MAX
        };
        next.min(self.0.sites.unwrap_or(usize::MAX).saturating_add(1))
    }

    pub(crate) fn check(
        &self,
        phase: &'static str,
        span: Span,
        sites: usize,
        counts: impl FnOnce() -> Option<Counts>,
    ) -> bool {
        if self.0.excess.get().is_some() {
            return true;
        }
        let (memory, observed, limit) = if let Some(limit) = self.0.sites.filter(|&n| sites > n) {
            (false, sites as u64, limit as u64)
        } else {
            let Some(limit) = self.0.memory else {
                return false;
            };
            let Some(bytes) = (self.0.sample)(phase).filter(|&n| n > limit) else {
                return false;
            };
            (true, bytes, limit)
        };
        let last = self.0.last.lock().unwrap();
        let components = counts()
            .filter(|c| !c.is_empty())
            .unwrap_or_else(|| last.1.clone());
        self.0.excess.get_or_init(|| Excess {
            phase,
            pass: last.0,
            observed,
            limit,
            memory,
            components,
            span,
        });
        true
    }
}
