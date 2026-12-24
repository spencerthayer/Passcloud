use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use zeroize::Zeroizing;

fn hmac(key: &[u8; 32], message: &[u8]) -> Zeroizing<[u8; 32]> {
    let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(key).expect("HMAC takes any key length");
    mac.update(message);
    Zeroizing::new(mac.finalize().into_bytes().into())
}

/// HMAC-SHA256(key, label): a 32-byte key for one purpose.
pub(crate) fn subkey(key: &[u8; 32], label: &str) -> Zeroizing<[u8; 32]> {
    hmac(key, label.as_bytes())
}

/// Deterministic random numbers: block i is HMAC-SHA256(key, i as big-endian u32).
pub(crate) struct Stream {
    key: Zeroizing<[u8; 32]>,
    next_block: u32,
    block: Zeroizing<[u8; 32]>,
    pos: usize,
}

impl Stream {
    pub fn new(key: Zeroizing<[u8; 32]>) -> Self {
        Self { key, next_block: 0, block: Zeroizing::new([0; 32]), pos: 32 }
    }

    /// 32 is a multiple of 4, so a draw never spans two blocks.
    fn u32(&mut self) -> u32 {
        if self.pos == self.block.len() {
            self.block = hmac(&self.key, &self.next_block.to_be_bytes());
            self.next_block += 1;
            self.pos = 0;
        }
        let bytes = self.block[self.pos..self.pos + 4].try_into().expect("four bytes");
        self.pos += 4;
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

    /// Fisher–Yates, from the end.
    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            items.swap(i, self.below(i + 1));
        }
    }
}
