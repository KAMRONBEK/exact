//! Parallel deduplicated Brotli-11 artifact measurement and raw-only dev mode (`LLP 1243.001` D1).

use crate::diagnostic::{refusal, IO};
use exact_diag::Diagnostic;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Explicit artifact compression measurement policy (`P13`: no hidden default).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Measure {
    /// Measure exact quality-11 / window-22 Brotli byte counts for every distinct artifact.
    ExactBrotli,
    /// Skip Brotli compression (dev builds); omit `"brotli"` from measured file entries.
    RawOnly,
}

/// Measure exact quality-11 / window-22 Brotli sizes across distinct `(revision, bytes)` blobs
/// in parallel.
pub(crate) fn measure_brotli_parallel(
    blobs: Vec<(String, &[u8])>,
) -> Result<(BTreeMap<String, usize>, usize), Box<Diagnostic>> {
    let total_bytes = blobs.iter().map(|(_, bytes)| bytes.len()).sum();
    let sizes = in_parallel(
        &blobs,
        &CheckJobs::default(),
        |(_, bytes)| bytes.len(),
        |(_, bytes)| brotli_bytes(bytes),
    );
    let sizes = blobs.into_iter().zip(sizes);
    let sizes = sizes.map(|((revision, _), size)| Ok::<_, Box<Diagnostic>>((revision, size?)));
    Ok((sizes.collect::<Result<_, _>>()?, total_bytes))
}

/// The concurrency budget and the listener of a web check, shared by every admission attempt.
#[derive(Clone, Default)]
pub struct CheckJobs {
    pub limit: Option<std::num::NonZeroUsize>,
    /// Hears the findings as the check comes to them.
    pub listen: Option<crate::Listen>,
    /// Report progress for this check even when the caller shares a process with other checks.
    pub progress: bool,
    #[cfg(feature = "worker-counts")]
    pub counts: Option<std::sync::Arc<std::sync::Mutex<Vec<(&'static str, usize)>>>>,
}

impl crate::census::Census {
    pub(crate) fn large_plan(&self, nodes: usize) -> bool {
        let large = nodes > crate::build_prepare::LARGE_PLAN;
        #[cfg(test)]
        let large = large || self.publication_work.large_plan;
        large
    }

    pub(crate) fn projection_workers(&self, nodes: usize) -> usize {
        let available = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
        #[cfg(test)]
        let available = self.publication_work.available_threads.unwrap_or(available);
        let workers = self.jobs.workers(available);
        if self.large_plan(nodes) {
            workers.min(2)
        } else {
            workers
        }
    }
}

impl CheckJobs {
    pub(crate) fn workers(&self, available: usize) -> usize {
        #[cfg(feature = "worker-counts")]
        let available = if self.counts.is_some() { 8 } else { available };
        available
            .min(8)
            .min(self.limit.map_or(available, std::num::NonZeroUsize::get))
    }

    #[cfg(feature = "worker-counts")]
    pub(crate) fn record(&self, work: &'static str, workers: usize) {
        if let Some(counts) = &self.counts {
            counts.lock().unwrap().push((work, workers));
        }
    }
}

/// Do `work` for each item on at most 8 threads, and return the results in the order of the
/// items. The largest goes first, so that it does not run alone at the end.
pub(crate) fn in_parallel<T: Sync, R: Send>(
    items: &[T],
    jobs: &CheckJobs,
    size: impl Fn(&T) -> usize,
    work: impl Fn(&T) -> R + Sync,
) -> Vec<R> {
    let mut order: Vec<_> = items.iter().enumerate().collect();
    order.sort_by_key(|(_, item)| std::cmp::Reverse(size(item)));
    let threads = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
    let next = AtomicUsize::new(0);
    let run = || {
        let mut done = Vec::new();
        while let Some((index, item)) = order.get(next.fetch_add(1, Ordering::Relaxed)) {
            done.push((*index, work(item)));
        }
        done
    };
    let mut results = std::thread::scope(|scope| {
        let workers = 1..jobs.workers(threads).min(items.len());
        let workers: Vec<_> = workers.map(|_| scope.spawn(run)).collect();
        #[cfg(feature = "worker-counts")]
        if !items.is_empty() {
            jobs.record("encode", workers.len() + 1);
        }
        let mut results = run();
        for worker in workers {
            results.extend(worker.join().expect("a worker panicked"));
        }
        results
    });
    results.sort_unstable_by_key(|(index, _)| *index);
    results.into_iter().map(|(_, result)| result).collect()
}

/// Count the quality-11 / window-22 Brotli encoded stream without retaining a second copy.
pub(crate) fn brotli_bytes(bytes: &[u8]) -> Result<usize, Box<Diagnostic>> {
    encoded_bytes(bytes, brotlic::Quality::best())
}

/// Add the size of the largest HTML file to the report of a site built in `out`.
pub fn report_largest_page(envelope: &mut exact_op::Envelope, out: &Path) {
    let files = envelope.result["files"].as_array().into_iter().flatten();
    let Some((raw, file)) = files
        .filter_map(|f| Some((f["raw"].as_u64()?, f["file"].as_str()?)))
        .filter(|(_, file)| file.ends_with(".html"))
        .max()
    else {
        return;
    };
    // A server that compresses each reply uses a quality near 5, which is far faster than 11.
    let quality = brotlic::Quality::new(5).expect("5 is a valid Brotli quality");
    let compressed =
        (std::fs::read(out.join(file)).ok()).and_then(|bytes| encoded_bytes(&bytes, quality).ok());
    let Some(compressed) = compressed else {
        return;
    };
    let [kb, small] = [raw as f64, compressed as f64].map(|n| n / 1000.);
    envelope.text += &format!("\nLargest page: {file}, {kb:.1} kB, {small:.1} kB compressed");
    envelope.result["largest_page"] =
        serde_json::json!({"file": file, "raw": raw, "compressed": compressed});
}

fn encoded_bytes(bytes: &[u8], quality: brotlic::Quality) -> Result<usize, Box<Diagnostic>> {
    let encoder = brotlic::BrotliEncoderOptions::new()
        .quality(quality)
        .window_size(brotlic::WindowSize::new(22).expect("22 is a valid Brotli window"))
        .build()
        .map_err(|e| {
            refusal(
                IO,
                format!("Cannot configure Brotli: {e}"),
                "Use a Brotli quality from 0 to 11 and window 22",
            )
        })?;
    let mut encoder = brotlic::CompressorReader::with_encoder(encoder, bytes);
    std::io::copy(&mut encoder, &mut std::io::sink())
        .map(|count| count as usize)
        .map_err(|e| {
            refusal(
                IO,
                format!("Cannot measure Brotli output: {e}"),
                "Retry the build with readable artifact bytes",
            )
            .into()
        })
}
