//! Deterministic pseudo-random content addressable by byte offset.
//!
//! The byte at offset `i` of fixture `seed` depends only on `(seed, i)`, so a
//! server can serve any range of a multi-gigabyte "file" without storing it,
//! and a client can verify integrity without a reference copy on disk.

use sha2::{Digest, Sha256};

#[inline]
fn mix(mut x: u64) -> u64 {
    // splitmix64 finalizer
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// Fill `buf` with the content of fixture `seed` starting at `offset`.
pub fn fill(seed: u64, offset: u64, buf: &mut [u8]) {
    let mut pos = offset;
    let mut i = 0;
    while i < buf.len() {
        let word_idx = pos / 8;
        let in_word = (pos % 8) as usize;
        let word = mix(word_idx ^ seed.wrapping_mul(0x9e37_79b9_7f4a_7c15)).to_le_bytes();
        let n = (8 - in_word).min(buf.len() - i);
        buf[i..i + n].copy_from_slice(&word[in_word..in_word + n]);
        i += n;
        pos += n as u64;
    }
}

/// SHA-256 (hex) of the first `len` bytes of fixture `seed`.
pub fn sha256(seed: u64, len: u64) -> String {
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut off = 0;
    while off < len {
        let n = ((len - off) as usize).min(buf.len());
        fill(seed, off, &mut buf[..n]);
        h.update(&buf[..n]);
        off += n as u64;
    }
    hex::encode(h.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_consistency() {
        let mut whole = vec![0u8; 1000];
        fill(7, 0, &mut whole);
        for (start, end) in [(0, 1), (3, 17), (8, 16), (999, 1000), (123, 777)] {
            let mut part = vec![0u8; end - start];
            fill(7, start as u64, &mut part);
            assert_eq!(&whole[start..end], &part[..]);
        }
        let mut other = vec![0u8; 1000];
        fill(8, 0, &mut other);
        assert_ne!(whole, other);
    }
}
