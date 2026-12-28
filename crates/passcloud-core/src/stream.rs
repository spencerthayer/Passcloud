use cshake::{CShake256Reader, digest::XofReader};

use crate::kmac::{kmac256, kmacxof256};

/// Deterministic random numbers from KMACXOF256.
pub(crate) struct Stream(CShake256Reader);

impl Stream {
    /// `key = KMAC256(root, input, 512, key_domain)`, then the output of
    /// `KMACXOF256(key, "", stream_domain)`.
    pub fn derive(root: &[u8], input: &[u8], key_domain: &str, stream_domain: &str) -> Self {
        let key = kmac256::<64>(root, input, key_domain);
        Self(kmacxof256(&*key, &[], stream_domain))
    }

    fn u32(&mut self) -> u32 {
        let mut bytes = [0; 4];
        self.0.read(&mut bytes);
        u32::from_be_bytes(bytes)
    }

    /// Unbiased number in `0..n`, by rejection sampling. `n` must not be 0.
    pub fn below(&mut self, n: usize) -> usize {
        let n = n as u64;
        let limit = (1 << 32) - (1 << 32) % n;
        loop {
            let x = u64::from(self.u32());
            if x < limit {
                return (x % n) as usize;
            }
        }
    }

    pub fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())]
    }
}
