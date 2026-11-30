//! Differential tests: tag-directory operations against the C reference (`src/cmsio0.c`). Unit: io0-tag-dir.
//!
//! Public C functions: `cmsWriteRawTag`, `cmsLinkTag`, `cmsIsTag`, `cmsTagLinkedTo`, `_cmsSearchTag`,
//! `_cmsGetTagTrueType`. Static C helpers (`SearchOneTag`, `_cmsNewTag`, `_cmsDeleteTagByPos`, `freeOneTag`,
//! `IsTypeSupported`) and the directory dump come from the wrappers in `c/shim_io0_version.c`.
//!
//! C never terminates on a cyclic link chain. A query that would follow a cycle is therefore checked on the Rust
//! side only (its `None` result is the documented DIVERGENCE), and it never reaches the C function.
use core::ffi::c_void;
use lcms_core::context::Context;
use lcms_core::profile::tagdir::is_type_supported;
use lcms_core::profile::Profile;
use lcms_core::sig::TagSig;
use lcms_core::tagtypes::registry::BUILTIN_TAG_TYPE_SIGS;
use lcms_core::tagtypes::tags::{get_tag_descriptor, SUPPORTED_TAGS};
use lcms_diff as _; // links the C reference archive
use proptest::prelude::*;

type H = *mut c_void;

extern "C" {
    fn cmsCreateProfilePlaceholder(ctx: *mut c_void) -> H;
    fn cmsCloseProfile(h: H) -> i32;
    fn cmsWriteRawTag(h: H, sig: u32, data: *const u8, size: u32) -> i32;
    fn cmsLinkTag(h: H, sig: u32, dest: u32) -> i32;
    fn cmsIsTag(h: H, sig: u32) -> i32;
    fn cmsTagLinkedTo(h: H, sig: u32) -> u32;
    fn _cmsSearchTag(h: H, sig: u32, follow: i32) -> i32;
    fn _cmsGetTagTrueType(h: H, sig: u32) -> u32;

    fn ref_search_one_tag(h: H, sig: u32) -> i32;
    fn ref_new_tag(h: H, sig: u32, pos: *mut i32) -> i32;
    fn ref_delete_tag_by_pos(h: H, i: i32);
    fn ref_free_one_tag(h: H, i: u32);
    fn ref_is_type_supported(ctx: *mut c_void, desc: u32, ty: u32) -> i32;
    fn ref_dir_entry(h: H, i: u32, out: *mut u32) -> i32;
}

/// One directory position: `[sig, linked, offset, size, save_as_raw, has_payload, has_handler]`, 0 for `None`.
type Row = [u32; 7];

/// The C profile and the Rust profile, driven in lockstep.
struct Pair {
    c: H,
    r: Profile,
}

impl Pair {
    fn new() -> Self {
        let c = unsafe { cmsCreateProfilePlaceholder(core::ptr::null_mut()) };
        assert!(!c.is_null());
        Pair { c, r: Profile::placeholder(&Context::new()) }
    }
}

impl Drop for Pair {
    fn drop(&mut self) {
        unsafe {
            cmsCloseProfile(self.c);
        }
    }
}

fn c_dir(h: H) -> Vec<Row> {
    let mut rows = Vec::new();
    for i in 0u32.. {
        let mut row = [0u32; 7];
        if unsafe { ref_dir_entry(h, i, row.as_mut_ptr()) } == 0 {
            break;
        }
        rows.push(row);
    }
    rows
}

fn rust_dir(p: &Profile) -> Vec<Row> {
    p.tag_dir_entries()
        .iter()
        .map(|e| {
            [
                e.sig.0,
                e.linked.map_or(0, |s| s.0),
                e.offset,
                e.size,
                e.save_as_raw as u32,
                e.has_payload as u32,
                e.has_handler as u32,
            ]
        })
        .collect()
}

/// Signature from the test pool. Index 6 is the zero signature (used as "no link").
fn pool(k: u8) -> u32 {
    if k >= 6 {
        0
    } else {
        0x4142_4300 + k as u32
    }
}

/// True when following links from `sig` never ends in the snapshot `rows`. An acyclic chain ends within
/// `rows.len()` links, so running past that bound means a cycle.
fn chain_is_cyclic(rows: &[Row], sig: u32) -> bool {
    let mut s = sig;
    for _ in 0..=rows.len() {
        let Some(n) = rows.iter().position(|r| r[0] == s) else { return false };
        let link = rows[n][1];
        if link == 0 {
            return false;
        }
        s = link;
    }
    true
}

macro_rules! check_eq {
    ($what:expr, $c:expr, $r:expr) => {{
        let (c, r) = ($c, $r);
        if c != r {
            return Err(format!("{}: C={:?} Rust={:?}", $what, c, r));
        }
    }};
}

impl Pair {
    /// `cmsWriteRawTag` on both sides. Compares the success flag.
    fn write_raw(&mut self, sig: u32, data: &[u8]) -> Result<(), String> {
        let c = unsafe { cmsWriteRawTag(self.c, sig, data.as_ptr(), data.len() as u32) } != 0;
        let r = self.r.dir_write_raw_tag(TagSig(sig), data).is_ok();
        check_eq!(format!("cmsWriteRawTag({sig:#x}, {} bytes)", data.len()), c, r);
        Ok(())
    }

    /// `cmsLinkTag` on both sides. Compares the success flag.
    fn link(&mut self, sig: u32, dest: u32) -> Result<(), String> {
        let c = unsafe { cmsLinkTag(self.c, sig, dest) } != 0;
        let r = self.r.dir_link_tag(TagSig(sig), TagSig(dest)).is_ok();
        check_eq!(format!("cmsLinkTag({sig:#x}, {dest:#x})"), c, r);
        Ok(())
    }

    /// `_cmsNewTag` on both sides. Compares the flag and, on success, the slot index.
    fn new_tag(&mut self, sig: u32) -> Result<(), String> {
        let mut pos = -1i32;
        let c_ok = unsafe { ref_new_tag(self.c, sig, &mut pos) } != 0;
        let r = self.r.new_tag(TagSig(sig));
        check_eq!(format!("_cmsNewTag({sig:#x}) flag"), c_ok, r.is_ok());
        if let Ok(rp) = r {
            check_eq!(format!("_cmsNewTag({sig:#x}) position"), pos as i64, rp as i64);
        }
        Ok(())
    }

    /// Runs one operation on both sides, then compares the whole directory.
    fn step(&mut self, op: &Op) -> Result<(), String> {
        let count = c_dir(self.c).len();
        match *op {
            Op::WriteRaw(s, ref d) => self.write_raw(pool(s), d)?,
            Op::Link(s, d) => self.link(pool(s), pool(d))?,
            Op::NewTag(s) => self.new_tag(pool(s))?,
            Op::Delete(i) => {
                if count > 0 {
                    let idx = i as usize % count;
                    unsafe { ref_delete_tag_by_pos(self.c, idx as i32) };
                    self.r.delete_tag_by_pos(idx);
                }
            }
            Op::FreeOne(i) => {
                if count > 0 {
                    let idx = i as usize % count;
                    unsafe { ref_free_one_tag(self.c, idx as u32) };
                    self.r.free_one_tag(idx);
                }
            }
            Op::Query(s) => self.query(pool(s))?,
        }
        let (cd, rd) = (c_dir(self.c), rust_dir(&self.r));
        check_eq!(format!("directory after {op:?}"), &cd, &rd);
        Ok(())
    }

    /// Read-only queries on one signature.
    fn query(&self, sig: u32) -> Result<(), String> {
        let rows = c_dir(self.c);

        let c_one = unsafe { ref_search_one_tag(self.c, sig) };
        let r_one = self.r.search_one_tag(TagSig(sig)).map_or(-1, |n| n as i32);
        check_eq!(format!("SearchOneTag({sig:#x})"), c_one, r_one);

        let c_is = unsafe { cmsIsTag(self.c, sig) } != 0;
        check_eq!(format!("cmsIsTag({sig:#x})"), c_is, self.r.is_tag(TagSig(sig)));

        let c_link = unsafe { cmsTagLinkedTo(self.c, sig) };
        let r_link = self.r.tag_linked_to(TagSig(sig)).map_or(0, |s| s.0);
        check_eq!(format!("cmsTagLinkedTo({sig:#x})"), c_link, r_link);

        let c_nofollow = unsafe { _cmsSearchTag(self.c, sig, 0) };
        let r_nofollow = self.r.search_tag(TagSig(sig), false).map_or(-1, |n| n as i32);
        check_eq!(format!("_cmsSearchTag({sig:#x}, nofollow)"), c_nofollow, r_nofollow);

        if chain_is_cyclic(&rows, sig) {
            // C would not return. Rust must report not found.
            check_eq!(format!("cyclic chain from {sig:#x}"), None, self.r.search_tag(TagSig(sig), true));
            check_eq!(format!("cyclic true type {sig:#x}"), None, self.r.tag_true_type(TagSig(sig)));
            return Ok(());
        }
        let c_follow = unsafe { _cmsSearchTag(self.c, sig, 1) };
        let r_follow = self.r.search_tag(TagSig(sig), true).map_or(-1, |n| n as i32);
        check_eq!(format!("_cmsSearchTag({sig:#x}, follow)"), c_follow, r_follow);

        let c_type = unsafe { _cmsGetTagTrueType(self.c, sig) };
        let r_type = self.r.tag_true_type(TagSig(sig)).map_or(0, |t| t.0);
        check_eq!(format!("_cmsGetTagTrueType({sig:#x})"), c_type, r_type);
        Ok(())
    }
}

#[derive(Debug, Clone)]
enum Op {
    /// (signature index 0..6, payload bytes; empty exercises the failed-dup placeholder)
    WriteRaw(u8, Vec<u8>),
    /// (signature index 0..6, destination index 0..=6; 6 means "no link")
    Link(u8, u8),
    NewTag(u8),
    /// position index, taken modulo the directory size
    Delete(u8),
    /// position index, taken modulo the directory size
    FreeOne(u8),
    Query(u8),
}

fn op_strategy() -> impl Strategy<Value = Op> {
    prop_oneof![
        3 => (0u8..6, prop::collection::vec(any::<u8>(), 0..=6)).prop_map(|(s, d)| Op::WriteRaw(s, d)),
        3 => (0u8..6, 0u8..=6).prop_map(|(s, d)| Op::Link(s, d)),
        2 => (0u8..6).prop_map(Op::NewTag),
        1 => any::<u8>().prop_map(Op::Delete),
        1 => any::<u8>().prop_map(Op::FreeOne),
        2 => (0u8..=6).prop_map(Op::Query),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(3000))]

    /// Random operation sequences on a small signature pool, so that names collide, links form and break, and
    /// slots are deleted and reused. The directory is compared after every step.
    #[test]
    fn dir_ops_match_c(ops in prop::collection::vec(op_strategy(), 1..40)) {
        let mut pair = Pair::new();
        for op in &ops {
            pair.step(op).map_err(TestCaseError::fail)?;
        }
    }
}

#[test]
fn cap_of_one_hundred_slots_matches_c() {
    let mut pair = Pair::new();
    for k in 0..100u32 {
        pair.write_raw(0x4150_0000 + k, &[1]).unwrap();
    }
    assert_eq!(c_dir(pair.c).len(), 100);
    // 101st distinct name: both refuse.
    pair.new_tag(0x4151_0000).unwrap();
    assert_eq!(c_dir(pair.c).len(), 100);
    // Existing name at the cap: both reuse the position.
    pair.new_tag(0x4150_0007).unwrap();
    assert_eq!(c_dir(pair.c), rust_dir(&pair.r));
    // Raw and link writers refuse at the cap too.
    pair.write_raw(0x4152_0000, &[1, 2, 3]).unwrap();
    pair.link(0x4152_0001, 0x4150_0000).unwrap();
    assert_eq!(c_dir(pair.c), rust_dir(&pair.r));
}

#[test]
fn longest_acyclic_chain_matches_c() {
    // 100 slots: sig k links to k + 1 for k < 99, sig 99 is a raw payload.
    let mut pair = Pair::new();
    let sig = |k: u32| 0x4160_0000 + k;
    for k in 0..99u32 {
        pair.link(sig(k), sig(k + 1)).unwrap();
    }
    pair.write_raw(sig(99), &[7; 4]).unwrap();
    assert_eq!(c_dir(pair.c), rust_dir(&pair.r));
    let c = unsafe { _cmsSearchTag(pair.c, sig(0), 1) };
    let r = pair.r.search_tag(TagSig(sig(0)), true).map(|n| n as i32).unwrap_or(-1);
    assert_eq!(c, 99);
    assert_eq!(r, 99);
}

#[test]
fn write_empty_raw_tag_leaves_placeholder_like_c() {
    let mut pair = Pair::new();
    pair.write_raw(0x4170_0000, &[]).unwrap();
    let rows = c_dir(pair.c);
    assert_eq!(rows, vec![[0, 0, 0, 0, 1, 0, 0]]);
    assert_eq!(rust_dir(&pair.r), rows);
    assert_eq!(unsafe { cmsIsTag(pair.c, 0x4170_0000) }, 0);
    assert!(!pair.r.is_tag(TagSig(0x4170_0000)));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(3000))]

    /// `IsTypeSupported` for every built-in descriptor, against every built-in type and random type words, plus
    /// signatures with no descriptor (C returns -1 there).
    #[test]
    fn is_type_supported_matches_c(
        desc_idx in 0usize..SUPPORTED_TAGS.len(),
        ty_idx in 0usize..BUILTIN_TAG_TYPE_SIGS.len(),
        raw_ty in any::<u32>(),
        raw_sig in any::<u32>(),
        use_raw in any::<bool>(),
    ) {
        let (desc_sig, desc_sig_for_r) = if use_raw {
            (raw_sig, TagSig(raw_sig))
        } else {
            (SUPPORTED_TAGS[desc_idx].0 .0, SUPPORTED_TAGS[desc_idx].0)
        };
        let ty = if use_raw { raw_ty } else { BUILTIN_TAG_TYPE_SIGS[ty_idx].0 };
        let ctx = Context::new();
        let c = unsafe { ref_is_type_supported(core::ptr::null_mut(), desc_sig, ty) };
        let r = match get_tag_descriptor(&ctx, desc_sig_for_r) {
            Some(d) => is_type_supported(d, lcms_core::sig::TagTypeSig(ty)) as i32,
            None => -1,
        };
        prop_assert_eq!(c, r);
    }
}

#[test]
fn is_type_supported_all_builtin_pairs_match_c() {
    let ctx = Context::new();
    for (sig, _) in SUPPORTED_TAGS.iter() {
        for ty in BUILTIN_TAG_TYPE_SIGS.iter() {
            let c = unsafe { ref_is_type_supported(core::ptr::null_mut(), sig.0, ty.0) };
            let r = is_type_supported(get_tag_descriptor(&ctx, *sig).unwrap(), *ty) as i32;
            assert_eq!(c, r, "descriptor {:#x} type {:#x}", sig.0, ty.0);
        }
    }
}
