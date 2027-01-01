//! Ids no outsider can guess, from one seed: same seed, same call in a test.

use std::io::{self, Read as _};

use hmac::{Hmac, Mac};
use sha1::Sha1;

/// Seed from the system: never blocks once phone is up.
pub(crate) fn seed() -> io::Result<[u8; 32]> {
    let mut seed = [0; 32];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut seed)?;
    Ok(seed)
}

/// Transaction ids, tie breaker.
#[derive(Debug)]
pub(crate) struct Random {
    seed: [u8; 32],
    count: u64,
}

impl Random {
    pub(crate) fn new(seed: [u8; 32]) -> Self {
        Self { seed, count: 0 }
    }

    /// Next 12 bytes.
    pub(crate) fn id(&mut self) -> [u8; 12] {
        self.count = self.count.wrapping_add(1);
        let mut id = [0; 12];
        // Key of any length is taken.
        if let Ok(mut mac) = <Hmac<Sha1> as Mac>::new_from_slice(&self.seed) {
            mac.update(&self.count.to_be_bytes());
            for (to, from) in id.iter_mut().zip(mac.finalize().into_bytes()) {
                *to = from;
            }
        }
        id
    }
}
