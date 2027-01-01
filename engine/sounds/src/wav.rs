//! Reads the WAV files that the compiler admits (LLP 1096 D1): 16-bit integer or 32-bit float PCM.

/// A decoded file. `samples` interleaves its one or two channels.
#[derive(Debug, Default)]
pub struct Clip {
    pub samples: Vec<f32>,
    pub channels: usize,
    pub rate: f64,
}

impl Clip {
    pub fn frames(&self) -> usize {
        self.samples.len() / self.channels.max(1)
    }
}

pub fn read(bytes: &[u8]) -> Option<Clip> {
    let u16 = |at: usize| Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?));
    let u32 = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    if bytes.get(..4)? != b"RIFF" || bytes.get(8..12)? != b"WAVE" {
        return None;
    }
    let (mut at, mut format) = (12, None);
    loop {
        let (body, size) = (at + 8, u32(at + 4)? as usize);
        match &bytes[at..at + 4] {
            b"fmt " => {
                // An extensible header names the format in its GUID.
                let code = match u16(body)? {
                    0xFFFE => u16(body + 24)?,
                    code => code,
                };
                format = Some((code, u16(body + 2)?, u32(body + 4)?, u16(body + 14)?));
            }
            b"data" => {
                let (code, channels, rate, bits) = format?;
                // A streaming encoder can leave the size unset, so the file's end counts too.
                let data = &bytes[body..bytes.len().min(body.saturating_add(size))];
                let mut samples: Vec<f32> = match (code, bits) {
                    (1, 16) => data
                        .chunks_exact(2)
                        .map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.)
                        .collect(),
                    (3, 32) => data
                        .chunks_exact(4)
                        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                        .map(|x| if x.is_finite() { x } else { 0. })
                        .collect(),
                    _ => return None,
                };
                let channels = usize::from(channels);
                if !(1..=2).contains(&channels) || rate == 0 {
                    return None;
                }
                samples.truncate(samples.len() / channels * channels);
                return Some(Clip {
                    samples,
                    channels,
                    rate: f64::from(rate),
                });
            }
            _ => {}
        }
        at = body.checked_add(size)?.checked_add(size & 1)?;
    }
}
