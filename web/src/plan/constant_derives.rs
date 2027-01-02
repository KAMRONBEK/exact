use std::{collections::BTreeMap, ops::Deref, sync::Arc};

/// Content-hashed, reference-counted map of folded constant root derives (`O(1)` clone and key).
#[derive(Clone, Default)]
pub(crate) struct ConstantDerives {
    map: Arc<BTreeMap<u32, String>>,
    hash: [u8; 32],
}

impl ConstantDerives {
    pub(crate) fn new(map: BTreeMap<u32, String>) -> Self {
        use sha2::{Digest, Sha256};
        if map.is_empty() {
            return Self::default();
        }
        let mut h = Sha256::new();
        for (&id, lit) in &map {
            h.update(id.to_le_bytes());
            h.update((lit.len() as u64).to_le_bytes());
            h.update(lit.as_bytes());
        }
        Self {
            map: Arc::new(map),
            hash: h.finalize().into(),
        }
    }

    pub(crate) fn hash(&self) -> [u8; 32] {
        self.hash
    }
}

impl Deref for ConstantDerives {
    type Target = BTreeMap<u32, String>;

    fn deref(&self) -> &Self::Target {
        &self.map
    }
}
