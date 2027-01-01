use super::*;

pub enum StreamOp {
    Opened(Ticket, bool),
    Sample(Ticket, u64, exact_library_session::StreamSampleData),
    Ended(Ticket),
    Failed(Ticket, CallFailure),
}

impl library::Libraries {
    pub fn stream_ops(&mut self, flush_latest: bool) -> Vec<StreamOp> {
        let mut ops = Vec::new();
        self.drain_streams(flush_latest, |notice| {
            ops.push(match notice {
                exact_library_session::StreamNotice::Opened { cap, lossless } => {
                    StreamOp::Opened(cap.clone(), lossless)
                }
                exact_library_session::StreamNotice::Sample {
                    cap,
                    sequence,
                    sample,
                } => StreamOp::Sample(cap.clone(), sequence, sample),
                exact_library_session::StreamNotice::Ended { cap } => StreamOp::Ended(cap),
                exact_library_session::StreamNotice::Failed { cap, failure } => {
                    StreamOp::Failed(cap, failure)
                }
            });
        });
        ops
    }
}

impl StreamOp {
    pub fn deliver<const D: bool, const E: bool, const R: bool, const S: u32>(
        self,
        engine: &mut exact_core_engine::CoreEngine<D, E, R, S>,
        libraries: &mut library::Libraries,
    ) {
        match self {
            StreamOp::Opened(cap, lossless) => {
                if engine.open_stream_read(&cap, lossless) == exact_engine_api::Verdict::AppRefused
                {
                    let rejected = Interim::info(&cap).ticket;
                    libraries.retain(|live| Interim::info(live).ticket != rejected);
                    let _ = engine.deliver(
                        &cap,
                        Reply::Called(Err(CallFailure::new(
                            CallFailureKind::Unavailable,
                            "compiled source opened a stream, which this caller cannot receive",
                        ))),
                    );
                }
            }
            StreamOp::Sample(cap, seq, sample) => {
                use exact_library_session::StreamSampleData;
                match sample {
                    StreamSampleData::Bytes(b) => {
                        let _ = engine.publish_stream_value_bytes(&cap, seq, &b);
                    }
                    StreamSampleData::Table(t) => {
                        let _ = engine.publish_stream_table(&cap, seq, &t);
                    }
                    StreamSampleData::RawBytes(b) => {
                        let _ = engine.publish_stream_bytes(&cap, seq, &b);
                    }
                }
            }
            StreamOp::Ended(cap) => {
                let _ = engine.finish_actor_read(&cap);
            }
            StreamOp::Failed(cap, failure) => {
                let _ = engine.deliver(&cap, Reply::Called(Err(failure)));
            }
        }
    }
}
