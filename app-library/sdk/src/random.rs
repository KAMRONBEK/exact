//! Pure-Rust ChaCha20 CSPRNG seeded from per-turn host entropy (`EXACT_CLOCK`).
//! Zero external dependencies; compiles identically on native targets and `wasm32-unknown-unknown`.

use crate::runtime;

pub(crate) struct ChaChaRng {
    key: [u32; 8],
    counter: u64,
    buf: [u8; 64],
    pos: usize,
    seeded: bool,
}

impl Default for ChaChaRng {
    fn default() -> Self {
        Self {
            key: [0u32; 8],
            counter: 0,
            buf: [0u8; 64],
            pos: 64,
            seeded: false,
        }
    }
}

impl ChaChaRng {
    pub(crate) fn reseed(&mut self, entropy: [u32; 8]) {
        // Mix new host entropy into the key while advancing counter so repeated draws within a
        // turn or across turns with identical fallback seeds never repeat output.
        for i in 0..8 {
            self.key[i] = self.key[i].rotate_left(7) ^ entropy[i];
        }
        self.counter = self.counter.wrapping_add(1);
        self.pos = 64;
        self.seeded = true;
    }

    /// Fails the call instead of answering bytes that anybody could predict.
    pub(crate) fn fill(&mut self, dest: &mut [u8]) {
        assert!(self.seeded, "Exact gave this app no random seed: name exact_app::random_bytes or random_array in the app's own code");
        let mut out = dest;
        while !out.is_empty() {
            if self.pos >= 64 {
                self.refill();
            }
            let take = (64 - self.pos).min(out.len());
            out[..take].copy_from_slice(&self.buf[self.pos..self.pos + take]);
            self.pos += take;
            out = &mut out[take..];
        }
    }

    fn refill(&mut self) {
        let c = self.counter;
        self.counter = self.counter.wrapping_add(1);
        let state = [
            0x6170_7865,
            0x3320_646e,
            0x7962_2d32,
            0x6b20_6574,
            self.key[0],
            self.key[1],
            self.key[2],
            self.key[3],
            self.key[4],
            self.key[5],
            self.key[6],
            self.key[7],
            c as u32,
            (c >> 32) as u32,
            0x6578_6163,
            0x7433_726e,
        ];
        let mut x = state;
        for _ in 0..10 {
            qr(&mut x, 0, 4, 8, 12);
            qr(&mut x, 1, 5, 9, 13);
            qr(&mut x, 2, 6, 10, 14);
            qr(&mut x, 3, 7, 11, 15);
            qr(&mut x, 0, 5, 10, 15);
            qr(&mut x, 1, 6, 11, 12);
            qr(&mut x, 2, 7, 8, 13);
            qr(&mut x, 3, 4, 9, 14);
        }
        for i in 0..16 {
            let word = x[i].wrapping_add(state[i]).to_le_bytes();
            self.buf[i * 4..i * 4 + 4].copy_from_slice(&word);
        }
        self.pos = 0;
    }
}

#[inline]
fn qr(x: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize) {
    x[a] = x[a].wrapping_add(x[b]);
    x[d] = (x[d] ^ x[a]).rotate_left(16);
    x[c] = x[c].wrapping_add(x[d]);
    x[b] = (x[b] ^ x[c]).rotate_left(12);
    x[a] = x[a].wrapping_add(x[b]);
    x[d] = (x[d] ^ x[a]).rotate_left(8);
    x[c] = x[c].wrapping_add(x[d]);
    x[b] = (x[b] ^ x[c]).rotate_left(7);
}

/// Returns `len` cryptographically secure random bytes seeded from the host OS (or deterministic
/// test entropy under `exact test`).
pub fn random_bytes(len: usize) -> Vec<u8> {
    let mut out = vec![0u8; len];
    runtime::current(|rt| rt.fill_random(&mut out));
    out
}

/// Returns a fixed-size array of cryptographically secure random bytes.
pub fn random_array<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    runtime::current(|rt| rt.fill_random(&mut out));
    out
}

#[cfg(test)]
mod tests {
    use super::ChaChaRng;

    /// `app-library/build/src/random_tests.rs` holds C, Swift and Kotlin to the same bytes.
    #[test]
    fn a_seed_gives_the_bytes_that_every_language_gives() {
        let mut rng = ChaChaRng::default();
        rng.reseed([1, 2, 3, 4, 5, 6, 7, 0xffff_fff8]);
        let mut first = [0u8; 70];
        rng.fill(&mut first);
        rng.reseed([9; 8]);
        let mut second = [0u8; 8];
        rng.fill(&mut second);
        let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
        assert_eq!(hex(&first[..8]), "c35f4de527d85fc6");
        assert_eq!(hex(&first[62..]), "ae02d170a18ff551");
        assert_eq!(hex(&second), "c048cfc4b2d6c92e");
    }

    #[test]
    #[should_panic(expected = "no random seed")]
    fn bytes_without_a_seed_are_refused() {
        ChaChaRng::default().fill(&mut [0u8; 4]);
    }
}
