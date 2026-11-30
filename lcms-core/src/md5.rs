//! RFC 1321 MD5 message digest, used to compute the ICC profile ID (header bytes 84..99).
//!
//! Port of `src/cmsmd5.c` (Little CMS, Colin Plumb derivative). Only the streaming
//! primitives are here. `cmsMD5computeID` (serialize profile, hash, store ID) is owned by the
//! profile I/O unit, which calls [`Md5`] directly.
//!
//! The digest is always emitted in standard little-endian byte order, which equals the RFC 1321
//! output on every host. The C `byteReverse` helper only does work under `CMS_USE_BIG_ENDIAN`,
//! so it has no counterpart: `from_le_bytes`/`to_le_bytes` are endian-independent.

/// C: `_cmsMD5` (src/cmsmd5.c). The `ContextID` field is dropped (no allocator plugin).
#[derive(Clone, Debug)]
pub struct Md5 {
    /// Chaining state A, B, C, D (C: `buf[4]`).
    state: [u32; 4],
    /// Total message length in bits, mod 2^64 (C: `bits[2]` as lo/hi words).
    len_bits: u64,
    /// Partial block buffer (C: `in[64]`).
    buf: [u8; 64],
}

impl Default for Md5 {
    fn default() -> Self {
        Self::new()
    }
}

/// C: `F1(x, y, z)` (src/cmsmd5.c)
#[inline(always)]
fn f1(x: u32, y: u32, z: u32) -> u32 {
    z ^ (x & (y ^ z))
}

/// C: `F2(x, y, z)` = `F1(z, x, y)` (src/cmsmd5.c)
#[inline(always)]
fn f2(x: u32, y: u32, z: u32) -> u32 {
    f1(z, x, y)
}

/// C: `F3(x, y, z)` (src/cmsmd5.c)
#[inline(always)]
fn f3(x: u32, y: u32, z: u32) -> u32 {
    x ^ y ^ z
}

/// C: `F4(x, y, z)` (src/cmsmd5.c)
#[inline(always)]
fn f4(x: u32, y: u32, z: u32) -> u32 {
    y ^ (x | !z)
}

/// C: `STEP(f, w, x, y, z, data, s)` (src/cmsmd5.c)
/// `w += f(x, y, z) + data; w = w<<s | w>>(32-s); w += x`, returning the new `w`.
#[inline(always)]
fn step(f: u32, w: u32, x: u32, data: u32, s: u32) -> u32 {
    let w = w.wrapping_add(f.wrapping_add(data));
    w.rotate_left(s).wrapping_add(x)
}

/// Per-step additive constants, in the order used by the C `cmsMD5_Transform` body.
/// Each 16-step round uses its own sequence of 16 constants (the C source lists them per step).
const K: [u32; 64] = [
    // Round 1 (F1)
    0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
    0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
    // Round 2 (F2)
    0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
    0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed, 0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
    // Round 3 (F3)
    0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
    0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
    // Round 4 (F4)
    0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
    0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
];

/// Rotation amounts, in the order of the C `STEP` calls (4 per round group, repeated).
const S: [u32; 64] = [
    7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, // round 1
    5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, // round 2
    4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, // round 3
    6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, // round 4
];

/// C: `cmsMD5_Transform` (src/cmsmd5.c). Processes one 64-byte block.
///
/// The C version unrolls 64 `STEP` invocations and rotates the roles of `a,b,c,d` between them.
/// This version keeps the same schedule as a loop: the word index `g` and the round function
/// follow RFC 1321, and the rotation `(a,b,c,d) <- (d,a',b,c)` mirrors the C argument rotation.
fn md5_transform(state: &mut [u32; 4], block: &[u8; 64]) {
    let mut m = [0u32; 16];
    for (i, w) in m.iter_mut().enumerate() {
        *w = u32::from_le_bytes([block[4 * i], block[4 * i + 1], block[4 * i + 2], block[4 * i + 3]]);
    }

    let (mut a, mut b, mut c, mut d) = (state[0], state[1], state[2], state[3]);

    for i in 0..64 {
        let (f, g) = match i / 16 {
            0 => (f1(b, c, d), i),
            1 => (f2(b, c, d), (5 * i + 1) % 16),
            2 => (f3(b, c, d), (3 * i + 5) % 16),
            _ => (f4(b, c, d), (7 * i) % 16),
        };
        // C: STEP(F, a, b, c, d, in[g] + K[i], S[i]); w is `a`, x is `b`.
        let t = step(f, a, b, m[g].wrapping_add(K[i]), S[i]);
        // Next step's w is the old `d`, x is the new value, y is `b`, z is `c`.
        a = d;
        d = c;
        c = b;
        b = t;
    }

    state[0] = state[0].wrapping_add(a);
    state[1] = state[1].wrapping_add(b);
    state[2] = state[2].wrapping_add(c);
    state[3] = state[3].wrapping_add(d);
}

impl Md5 {
    /// C: `cmsMD5alloc` (src/cmsmd5.c). Creates a fresh hashing context.
    pub fn new() -> Self {
        Md5 { state: [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476], len_bits: 0, buf: [0; 64] }
    }

    /// C: `cmsMD5add` (src/cmsmd5.c). Feeds `data` into the digest. Chunking does not affect the result.
    pub fn update(&mut self, mut data: &[u8]) {
        let index = ((self.len_bits >> 3) & 0x3f) as usize;
        self.len_bits = self.len_bits.wrapping_add((data.len() as u64) << 3);

        if index != 0 {
            let fill = 64 - index;
            if data.len() < fill {
                self.buf[index..index + data.len()].copy_from_slice(data);
                return;
            }
            self.buf[index..].copy_from_slice(&data[..fill]);
            md5_transform(&mut self.state, &self.buf);
            data = &data[fill..];
        }

        let mut chunks = data.chunks_exact(64);
        for chunk in &mut chunks {
            let mut block = [0u8; 64];
            block.copy_from_slice(chunk);
            md5_transform(&mut self.state, &block);
        }
        let rest = chunks.remainder();
        self.buf[..rest.len()].copy_from_slice(rest);
    }

    /// C: `cmsMD5finish` (src/cmsmd5.c). Pads, finishes, and returns the 16-byte digest.
    /// Consumes the context, which replaces the C `_cmsFree` of the handle.
    pub fn finalize(mut self) -> [u8; 16] {
        let count = ((self.len_bits >> 3) & 0x3f) as usize;

        self.buf[count] = 0x80;
        let pad_start = count + 1;
        let pad_len = 64 - 1 - count;

        if pad_len < 8 {
            // Not enough room for the 8-byte length: pad this block, process it, then a fresh block.
            self.buf[pad_start..].fill(0);
            md5_transform(&mut self.state, &self.buf);
            self.buf[..56].fill(0);
        } else {
            self.buf[pad_start..56].fill(0);
        }

        self.buf[56..64].copy_from_slice(&self.len_bits.to_le_bytes());
        md5_transform(&mut self.state, &self.buf);

        let mut out = [0u8; 16];
        for (i, word) in self.state.iter().enumerate() {
            out[4 * i..4 * i + 4].copy_from_slice(&word.to_le_bytes());
        }
        out
    }
}

/// One-shot digest of `data`. Equivalent to `Md5::new()`, `update(data)`, `finalize()`.
pub fn digest(data: &[u8]) -> [u8; 16] {
    let mut ctx = Md5::new();
    ctx.update(data);
    ctx.finalize()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(d: &[u8; 16]) -> alloc::string::String {
        use alloc::string::String;
        use core::fmt::Write;
        let mut s = String::new();
        for b in d {
            write!(s, "{:02x}", b).unwrap();
        }
        s
    }

    /// RFC 1321 appendix A.5 test suite.
    #[test]
    fn rfc1321_vectors() {
        let cases: [(&[u8], &str); 7] = [
            (b"", "d41d8cd98f00b204e9800998ecf8427e"),
            (b"a", "0cc175b9c0f1b6a831c399e269772661"),
            (b"abc", "900150983cd24fb0d6963f7d28e17f72"),
            (b"message digest", "f96b697d7cb7938d525a2f31aaf161d0"),
            (b"abcdefghijklmnopqrstuvwxyz", "c3fcd3d76192e4007dfb496cca67e13b"),
            (
                b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789",
                "d174ab98d277d9f5a5611c2c9f419d9f",
            ),
            (
                b"12345678901234567890123456789012345678901234567890123456789012345678901234567890",
                "57edf4a22be3c955ac49da2e2107b67a",
            ),
        ];
        for (input, expect) in cases {
            assert_eq!(hex(&digest(input)), expect, "input len {}", input.len());
        }
    }

    /// Streaming must be independent of how the input is chunked, including splits that
    /// land on and around the 64-byte block boundary.
    #[test]
    fn chunking_is_irrelevant() {
        let data: alloc::vec::Vec<u8> = (0..300u32).map(|i| (i * 7 + 3) as u8).collect();
        let whole = digest(&data);
        for split in [0usize, 1, 3, 55, 56, 57, 63, 64, 65, 127, 128, 129, 299, 300] {
            let mut ctx = Md5::new();
            ctx.update(&data[..split]);
            ctx.update(&data[split..]);
            assert_eq!(ctx.finalize(), whole, "split at {split}");
        }
        // Byte-at-a-time.
        let mut ctx = Md5::new();
        for b in &data {
            ctx.update(core::slice::from_ref(b));
        }
        assert_eq!(ctx.finalize(), whole);
    }

    /// Golden digests captured from the C reference (`cmsMD5alloc`/`cmsMD5add`/`cmsMD5finish`,
    /// src/cmsmd5.c, built with -O2 -ffp-contract=off) and cross-checked with Python hashlib.
    /// Input is `data[i] = (i*7+3) as u8` for `i < n`.
    #[test]
    fn c_golden_patterned_inputs() {
        let golden: [(usize, &str); 14] = [
            (0, "d41d8cd98f00b204e9800998ecf8427e"),
            (1, "8666683506aacd900bbd5a74ac4edf68"),
            (3, "c9aee4810523ef8658121b8d492c6b41"),
            (55, "52c0e574e1198de5fe3f8f11440dcb1b"),
            (56, "46c9907fc908ee68b1e7b8e71286a518"),
            (57, "1c805dd236c35cab25fcb1bc73802c51"),
            (63, "a62f6d59e837867693f042f5b8f5a236"),
            (64, "7160b8fb5e9e4023d549c3971fbaeead"),
            (65, "70bd662e7aefbda85a0f7244167b7897"),
            (119, "e84905d4214f4d1ca56c2cdcc152b143"),
            (120, "e3eb5a6c8669ea01a8c185b8abc8a5dc"),
            (127, "acce2474d6cc8302120d09c818d17ef7"),
            (128, "10b2da1a82f16d99a81a7203fe9f02cb"),
            (300, "3ea74b65673e1390b90da3e462c02f9f"),
        ];
        for (n, expect) in golden {
            let data: alloc::vec::Vec<u8> = (0..n).map(|i| (i * 7 + 3) as u8).collect();
            assert_eq!(hex(&digest(&data)), expect, "patterned len {n}");
        }
    }

    /// Golden digests for `'a'` repeated n times. Lengths 55/56 hit the `pad_len < 8` split,
    /// 63/64 and 119/120 hit block-boundary padding.
    #[test]
    fn c_golden_padding_boundaries() {
        let golden: [(usize, &str); 6] = [
            (55, "ef1772b6dff9a122358552954ad0df65"),
            (56, "3b0c8ac703f828b04c6c197006d17218"),
            (63, "b06521f39153d618550606be297466d5"),
            (64, "014842d480b571495a4a0363793f7367"),
            (119, "8a7bd0732ed6a28ce75f6dabc90e1613"),
            (120, "5f61c0ccad4cac44c75ff505e1f1e537"),
        ];
        for (n, expect) in golden {
            let data = alloc::vec![b'a'; n];
            assert_eq!(hex(&digest(&data)), expect, "a*{n}");
        }
    }

    /// Empty updates are no-ops, and the empty message gives the RFC 1321 digest.
    #[test]
    fn empty_update_is_noop() {
        let mut ctx = Md5::new();
        ctx.update(&[]);
        ctx.update(&[]);
        assert_eq!(hex(&ctx.finalize()), "d41d8cd98f00b204e9800998ecf8427e");
    }
}
