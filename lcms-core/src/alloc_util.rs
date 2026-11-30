//! Capped fallible allocation for sizes taken from untrusted input (PLAN 4.3).
use crate::error::Result;
use alloc::vec::Vec;

/// C: `MAX_MEMORY_FOR_ALLOC` (cmsalpha/cmserr): 512 MiB.
pub const MAX_MEMORY_FOR_ALLOC: usize = 512 * 1024 * 1024;

/// Allocates `n` default elements; fails with `ErrorCode::Range` when `n * size_of::<T>()` exceeds
/// `cap_bytes` (use [`MAX_MEMORY_FOR_ALLOC`] unless a tighter bound is known) or allocation fails.
pub fn try_vec<T: Clone + Default>(n: usize, cap_bytes: usize) -> Result<Vec<T>> {
    let bytes = n.checked_mul(core::mem::size_of::<T>().max(1));
    match bytes {
        Some(b) if b <= cap_bytes => {}
        _ => return Err(cms_err!(Range, "allocation of {} elements exceeds cap of {} bytes", n, cap_bytes)),
    }
    let mut v = Vec::new();
    v.try_reserve_exact(n).map_err(|_| cms_err!(Range, "out of memory allocating {} elements", n))?;
    v.resize(n, T::default());
    Ok(v)
}

/// C: `_cmsMallocDefaultFn` size policy. A zero-size or over-cap request fails (C returns NULL).
/// Returns the size unchanged on success.
pub fn check_alloc_size(bytes: usize) -> Result<usize> {
    if bytes == 0 || bytes > MAX_MEMORY_FOR_ALLOC {
        return Err(cms_err!(Range, "allocation of {} bytes rejected", bytes));
    }
    Ok(bytes)
}

/// C: `_cmsCallocDefaultFn`. Zero-initialised buffer of `num * size` bytes.
///
/// The C overflow tests (`Total == 0`, `num >= UINT_MAX / size`, `Total < num`, `Total > MAX`) reject
/// exactly the products that do not fit in `u32` or exceed the cap, so `checked_mul` plus the cap
/// gives the same accept/reject decision.
pub fn try_calloc(num: u32, size: u32) -> Result<Vec<u8>> {
    let total = match num.checked_mul(size) {
        Some(t) => t,
        None => return Err(cms_err!(Range, "calloc of {} x {} bytes overflows", num, size)),
    };
    let total = check_alloc_size(total as usize)?;
    try_vec::<u8>(total, MAX_MEMORY_FOR_ALLOC)
}

/// C: `_cmsDupDefaultFn` (through `_cmsMalloc`). Copies `src`. An empty or over-cap source fails,
/// because C's `_cmsMalloc(0)` returns NULL. Callers that accept an empty copy should use `to_vec`.
pub fn try_dup<T: Clone>(src: &[T]) -> Result<Vec<T>> {
    let bytes = src.len().saturating_mul(core::mem::size_of::<T>().max(1));
    check_alloc_size(bytes)?;
    let mut v = Vec::new();
    v.try_reserve_exact(src.len())
        .map_err(|_| cms_err!(Range, "out of memory duplicating {} elements", src.len()))?;
    v.extend_from_slice(src);
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps() {
        assert_eq!(try_vec::<u16>(4, 64).unwrap(), alloc::vec![0u16; 4]);
        assert!(try_vec::<u16>(100, 64).is_err());
        assert!(try_vec::<u64>(usize::MAX, MAX_MEMORY_FOR_ALLOC).is_err());
    }

    #[test]
    fn cap_constant_is_512_mib() {
        // C: MAX_MEMORY_FOR_ALLOC = 1024*1024*512 (CMS_LARGE_FILE_SUPPORT off)
        assert_eq!(MAX_MEMORY_FOR_ALLOC, 536_870_912);
    }

    #[test]
    fn malloc_policy_rejects_zero_and_over_cap() {
        assert!(check_alloc_size(0).is_err());
        assert_eq!(check_alloc_size(1).unwrap(), 1);
        assert_eq!(check_alloc_size(MAX_MEMORY_FOR_ALLOC).unwrap(), MAX_MEMORY_FOR_ALLOC);
        assert!(check_alloc_size(MAX_MEMORY_FOR_ALLOC + 1).is_err());
        assert!(check_alloc_size(u32::MAX as usize).is_err());
    }

    #[test]
    fn calloc_policy_golden() {
        // (num, size) -> accepted?  Derived by hand from _cmsCallocDefaultFn.
        assert!(try_calloc(0, 1).is_err()); // Total == 0
        assert!(try_calloc(1, 0).is_err()); // Total == 0
        assert!(try_calloc(0, 0).is_err());
        assert_eq!(try_calloc(1, 1).unwrap().len(), 1);
        // Exactly the cap is accepted, one byte over is rejected. Checked via the size policy so the
        // test does not allocate 512 MiB.
        assert_eq!(check_alloc_size(65536usize * 8192).unwrap(), 512 << 20);
        assert!(check_alloc_size(65536usize * 8193).is_err());
        assert!(try_calloc(65536, 8193).is_err()); // over the cap, rejected before allocating
        assert!(try_calloc(65536, 65536).is_err()); // 2^32 wraps to 0 in u32 -> rejected
        assert!(try_calloc(1 << 16, 1 << 16).is_err()); // 2^32 wraps to 0 -> rejected
        assert!(try_calloc(u32::MAX, 1).is_err()); // over cap
        assert!(try_calloc(0xFFFF_FFFF, 0xFFFF_FFFF).is_err()); // overflow
        assert!(try_calloc(3, 0x5555_5556).is_err()); // wraps in u32, rejected
    }

    #[test]
    fn calloc_is_zeroed() {
        assert!(try_calloc(16, 1).unwrap().iter().all(|&b| b == 0));
    }

    #[test]
    fn dup_policy() {
        assert_eq!(try_dup(&[1u16, 2, 3]).unwrap(), alloc::vec![1u16, 2, 3]);
        assert!(try_dup::<u8>(&[]).is_err()); // C: _cmsMalloc(0) == NULL
    }
}
