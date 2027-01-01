//! Durable records for kept mutations (LLP 1283.000 D4).
use std::collections::BTreeMap;
use std::io;
use std::sync::{Arc, Mutex};

pub mod driver;

/// Only a completed change may be reported to the machine as stored.
pub trait Records: Send + 'static {
    fn load(&mut self) -> io::Result<Vec<(String, String)>>;
    fn save(&mut self, id: &str, text: &str) -> io::Result<()>;
    fn remove(&mut self, id: &str) -> io::Result<()>;
    fn random(&mut self) -> io::Result<[u8; 16]>;
}

/// A test keeps this handle when it replaces its process or refuses storage.
#[derive(Clone)]
pub struct Memory(Arc<Mutex<MemoryState>>);
struct MemoryState {
    records: BTreeMap<String, String>,
    seed: u64,
    fail: bool,
}
impl Memory {
    pub fn new(seed: u64) -> Self {
        Self(Arc::new(Mutex::new(MemoryState {
            records: BTreeMap::new(),
            seed,
            fail: false,
        })))
    }
    pub fn fail(&self, fail: bool) {
        self.0.lock().unwrap().fail = fail;
    }
    pub fn records(&self) -> Vec<(String, String)> {
        self.0
            .lock()
            .unwrap()
            .records
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }
}
impl Records for Memory {
    fn load(&mut self) -> io::Result<Vec<(String, String)>> {
        Ok(self.records())
    }
    fn save(&mut self, id: &str, text: &str) -> io::Result<()> {
        let mut state = self.0.lock().unwrap();
        if state.fail {
            return Err(io::ErrorKind::StorageFull.into());
        }
        state.records.insert(id.into(), text.into());
        Ok(())
    }
    fn remove(&mut self, id: &str) -> io::Result<()> {
        let mut state = self.0.lock().unwrap();
        if state.fail && state.records.contains_key(id) {
            return Err(io::ErrorKind::StorageFull.into());
        }
        state.records.remove(id);
        Ok(())
    }
    fn random(&mut self) -> io::Result<[u8; 16]> {
        let mut state = self.0.lock().unwrap();
        let mut bytes = [0; 16];
        for half in bytes.chunks_exact_mut(8) {
            state.seed = state.seed.wrapping_add(0x9e3779b97f4a7c15);
            let mut z = state.seed;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
            half.copy_from_slice(&(z ^ (z >> 31)).to_be_bytes());
        }
        Ok(bytes)
    }
}

/// Wall milliseconds occupy the first 48 bits; the remaining bits come from storage.
pub fn uuid(now: i64, mut random: [u8; 16]) -> String {
    random[..6].copy_from_slice(&now.to_be_bytes()[2..]);
    random[6] = 0x70 | (random[6] & 0x0f);
    random[8] = 0x80 | (random[8] & 0x3f);
    let mut out = String::with_capacity(36);
    use std::fmt::Write;
    for (i, byte) in random.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            out.push('-');
        }
        write!(out, "{byte:02x}").unwrap();
    }
    out
}
mod file;
pub use file::Store;

/// A missing store cannot launch or save; a rejected new id has nothing to remove.
pub struct Unavailable;
impl Records for Unavailable {
    fn load(&mut self) -> io::Result<Vec<(String, String)>> {
        Err(io::ErrorKind::PermissionDenied.into())
    }
    fn save(&mut self, _: &str, _: &str) -> io::Result<()> {
        Err(io::ErrorKind::PermissionDenied.into())
    }
    fn remove(&mut self, _: &str) -> io::Result<()> {
        Ok(())
    }
    fn random(&mut self) -> io::Result<[u8; 16]> {
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).map_err(|e| io::Error::other(e.to_string()))?;
        Ok(bytes)
    }
}
impl Default for Memory {
    fn default() -> Self {
        Self::new(0)
    }
}
