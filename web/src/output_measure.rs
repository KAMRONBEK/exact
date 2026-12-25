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
/// in parallel using scoped worker threads (largest-first scheduling, capped at 8 threads).
pub(crate) fn measure_brotli_parallel(
    mut blobs: Vec<(String, &[u8])>,
) -> Result<(BTreeMap<String, usize>, usize), Box<Diagnostic>> {
    let total_bytes = blobs.iter().map(|(_, bytes)| bytes.len()).sum();
    // Longest-job-first scheduling bounds tail latency by the largest single artifact.
    blobs.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.0.cmp(&b.0)));
    let threads = match blobs.len() {
        0 | 1 => 1,
        count => std::thread::available_parallelism()
            .map(std::num::NonZeroUsize::get)
            .unwrap_or(1)
            .min(8)
            .min(count),
    };
    if threads == 1 {
        let mut sizes = BTreeMap::new();
        for (rev, bytes) in blobs {
            sizes.insert(rev, brotli_bytes(bytes)?);
        }
        return Ok((sizes, total_bytes));
    }

    let next = AtomicUsize::new(0);
    let measure = || {
        let mut local = Vec::new();
        while let Some((rev, bytes)) = blobs.get(next.fetch_add(1, Ordering::Relaxed)) {
            local.push((rev.clone(), brotli_bytes(bytes)?));
        }
        Ok::<_, Box<Diagnostic>>(local)
    };
    std::thread::scope(|scope| {
        let workers: Vec<_> = (1..threads).map(|_| scope.spawn(measure)).collect();
        let mut sizes = BTreeMap::from_iter(measure()?);
        for worker in workers {
            sizes.extend(worker.join().expect("Brotli worker panicked")?);
        }
        Ok((sizes, total_bytes))
    })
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
