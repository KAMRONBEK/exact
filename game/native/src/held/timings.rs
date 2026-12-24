//! Device replies can arrive before the commit or during a later submission.
use super::json_escape;
use exact_gpu_device::{Reply, ReplyBody};
use std::borrow::Cow;
use std::fmt::Write;

/// Identity of the latest submission and all replies since the previous drain.
pub struct PassTimes<'a> {
    pub generation: u32,
    pub submission: u64,
    pub supported: bool,
    pub replies: std::vec::Drain<'a, Reply>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Measurement {
    Unsupported,
    Missing,
    Unavailable,
    Nanos(u64),
}

pub struct FrameTimes {
    pub generation: u32,
    pub submission: u64,
    /// Indexed by the pass id in the device commands.
    pub passes: Vec<(Cow<'static, str>, Measurement)>,
}

impl FrameTimes {
    pub(super) fn shown(
        frames: &mut Vec<Self>,
        names: Vec<Cow<'static, str>>,
        batch: Option<PassTimes<'_>>,
    ) {
        let (generation, submission, initial) = match &batch {
            Some(b) if b.supported => (b.generation, b.submission, Measurement::Missing),
            Some(b) => (b.generation, b.submission, Measurement::Unsupported),
            None => (0, 0, Measurement::Unsupported),
        };
        frames.push(Self {
            generation,
            submission,
            passes: names.into_iter().map(|name| (name, initial)).collect(),
        });
        let Some(batch) = batch else { return };
        // Only shown submissions are in the report. Uploads, retries and previous
        // captures leave gaps, and submission ids increase across recoveries.
        for reply in batch.replies {
            let ReplyBody::PassTime { pass, nanos } = reply.body else {
                continue;
            };
            let Ok(at) = frames.binary_search_by_key(&reply.submission.0, |f| f.submission) else {
                continue;
            };
            let frame = &mut frames[at];
            if frame.generation != reply.generation {
                continue;
            }
            if let Some((_, value @ Measurement::Missing)) = frame.passes.get_mut(pass as usize) {
                *value = nanos.map_or(Measurement::Unavailable, Measurement::Nanos);
            }
        }
    }

    pub(super) fn json(&self) -> String {
        let mut out = format!(
            r#","gpu_timings":{{"generation":{},"submission":{},"passes":["#,
            self.generation, self.submission
        );
        for (pass, (name, value)) in self.passes.iter().enumerate() {
            if pass != 0 {
                out.push(',');
            }
            let name = json_escape(name);
            write!(out, r#"{{"pass":{pass},"name":{name},"nanos":"#).unwrap();
            match value {
                Measurement::Nanos(ns) => write!(out, "{ns}").unwrap(),
                Measurement::Missing => out.push_str(r#"null,"status":"missing""#),
                Measurement::Unavailable => out.push_str(r#"null,"status":"unavailable""#),
                Measurement::Unsupported => out.push_str(r#"null,"status":"unsupported""#),
            }
            out.push('}');
        }
        out.push_str("]}");
        out
    }
}
