//! Differential tests for the types-profile-sequence unit: `tagtypes::pseq` (`pseq` and `psid` handlers) against
//! `Type_ProfileSequenceDesc_*` and `Type_ProfileSequenceId_*` in src/cmstypes.c, reached through the shim TU
//! `c/shim_cmstypes.c` (section types-profile-sequence). Kinds: 0 = pseq, 1 = psid.
//!
//! Covered: writes of random sequences for ICC v2 and v4 (bytes), reads of valid and mutated tags (status,
//! position after the read, re-serialized bytes), every truncation and every tag size for fixed inputs, and
//! embedded text values of each supported and unsupported base type.
extern crate lcms_diff; // links the libm exports the C objects need

use core::ffi::c_char;
use lcms_core::context::Context;
use lcms_core::io::codec::{read_type_base, write_type_base, write_u32};
use lcms_core::io::{IoHandler, MemIo};
use lcms_core::named::{Mlu, ProfileSeqDesc, Seq};
use lcms_core::sig::{TagTypeSig, TechnologySig};
use lcms_core::tagtypes::common::write_position_table;
use lcms_core::tagtypes::mluc::write_mlu;
use lcms_core::tagtypes::pseq::*;
use lcms_core::tagtypes::text::{type_text_description_write, type_text_write};
use lcms_core::tagtypes::HandlerCx;
use lcms_core::types::ProfileId;
use lcms_diff::cmp::bits_eq;
use proptest::collection::vec;
use proptest::prelude::*;
use std::ffi::CString;

#[link(name = "lcms2ref", kind = "static", modifiers = "+whole-archive")]
extern "C" {
    fn ref_ps_read(
        kind: u32,
        buf: *const u8,
        size: u32,
        sot: u32,
        icc: u32,
        out: *mut u8,
        outsize: u32,
        out_len: *mut u32,
        pos_after: *mut u32,
        n_items: *mut u32,
    ) -> i32;
    fn ref_ps_build_write(
        kind: u32,
        icc: u32,
        n: u32,
        mfg: *const u32,
        model: *const u32,
        attr: *const u64,
        tech: *const u32,
        ids: *const u8,
        texts: *const *const c_char,
        out: *mut u8,
        outsize: u32,
        out_len: *mut u32,
    ) -> i32;
}

/// Output buffer for both sides. The largest sequence here (4 records of 255-byte texts) fits.
const OUT: usize = 1 << 16;

/// ICC versions covering the `desc` side (below 4.0) and the `mluc` side (4.0 and later).
const ICCS: [u32; 5] = [0x0210_0000, 0x0300_0000, 0x0340_0000, 0x0400_0000, 0x0430_0000];

fn sig_of(kind: u32) -> TagTypeSig {
    if kind == 0 {
        TagTypeSig::PROFILE_SEQUENCE_DESC
    } else {
        TagTypeSig::PROFILE_SEQUENCE_ID
    }
}

/// One record as the C builder receives it. `texts` are manufacturer, model and description. `None` is a NULL MLU.
#[derive(Debug, Clone)]
struct Rec {
    mfg: u32,
    model: u32,
    attr: u64,
    tech: u32,
    id: [u8; 16],
    texts: [Option<Vec<u8>>; 3],
}

/// Rust-side sequence for the same records. An absent text is an empty MLU, which is C's NULL.
fn rust_seq(recs: &[Rec]) -> Seq {
    fn mk(t: &Option<Vec<u8>>) -> Mlu {
        match t {
            None => Mlu::default(),
            Some(v) => {
                let mut m = Mlu::alloc(1);
                assert!(m.set_ascii(&[0, 0], &[0, 0], v));
                m
            }
        }
    }
    let mut s = Seq::alloc(recs.len() as u32).unwrap();
    for (d, r) in s.seq.iter_mut().zip(recs) {
        *d = ProfileSeqDesc {
            device_mfg: r.mfg,
            device_model: r.model,
            attributes: r.attr,
            technology: TechnologySig(r.tech),
            profile_id: ProfileId(r.id),
            manufacturer: mk(&r.texts[0]),
            model: mk(&r.texts[1]),
            description: mk(&r.texts[2]),
        };
    }
    s
}

/// Writes the Rust value with the type base, as the tag writer does.
fn rust_build(kind: u32, icc: u32, recs: &[Rec]) -> Vec<u8> {
    let ctx = Context::new();
    let cx = HandlerCx { ctx: &ctx, icc_version: icc };
    let s = rust_seq(recs);
    let mut io = MemIo::open_write(OUT as u32).unwrap();
    write_type_base(&mut io, sig_of(kind)).unwrap();
    if kind == 0 {
        write_profile_sequence_desc(&cx, &mut io, &s).unwrap();
    } else {
        write_profile_sequence_id(&cx, &mut io, &s).unwrap();
    }
    let n = io.tell() as usize;
    io.data()[..n].to_vec()
}

/// Writes the same records through the C handler. Panics when the C side does not write (it always does here).
fn c_build(kind: u32, icc: u32, recs: &[Rec]) -> Vec<u8> {
    let n = recs.len() as u32;
    let mfg: Vec<u32> = recs.iter().map(|r| r.mfg).collect();
    let model: Vec<u32> = recs.iter().map(|r| r.model).collect();
    let attr: Vec<u64> = recs.iter().map(|r| r.attr).collect();
    let tech: Vec<u32> = recs.iter().map(|r| r.tech).collect();
    let ids: Vec<u8> = recs.iter().flat_map(|r| r.id).collect();
    let strings: Vec<Option<CString>> = recs
        .iter()
        .flat_map(|r| r.texts.iter())
        .map(|t| t.as_ref().map(|v| CString::new(v.clone()).expect("texts have no NUL")))
        .collect();
    let ptrs: Vec<*const c_char> =
        strings.iter().map(|c| c.as_ref().map_or(core::ptr::null(), |c| c.as_ptr())).collect();
    let mut out = vec![0u8; OUT];
    let mut out_len = 0u32;
    let r = unsafe {
        ref_ps_build_write(
            kind,
            icc,
            n,
            mfg.as_ptr(),
            model.as_ptr(),
            attr.as_ptr(),
            tech.as_ptr(),
            ids.as_ptr(),
            ptrs.as_ptr(),
            out.as_mut_ptr(),
            OUT as u32,
            &mut out_len,
        )
    };
    assert_eq!(r, 1, "C builder failed");
    out[..out_len as usize].to_vec()
}

/// Rust side of `ref_ps_read`: `None` when the read fails. Otherwise the re-serialized tag and the position after the
/// read. The buffer starts with the type base, which is consumed first, as the tag reader does.
fn rust_read(kind: u32, icc: u32, buf: &[u8], sot: u32) -> Option<(Vec<u8>, u32)> {
    let ctx = Context::new();
    let cx = HandlerCx { ctx: &ctx, icc_version: icc };
    let mut io = MemIo::open_read(buf).ok()?;
    read_type_base(&mut io).ok()?;
    let seq = if kind == 0 {
        read_profile_sequence_desc(&cx, &mut io, sot)
    } else {
        read_profile_sequence_id(&cx, &mut io, sot)
    }
    .ok()?;
    let pos = io.tell();
    let mut w = MemIo::open_write(OUT as u32).ok()?;
    write_type_base(&mut w, sig_of(kind)).ok()?;
    if kind == 0 {
        write_profile_sequence_desc(&cx, &mut w, &seq).ok()?;
    } else {
        write_profile_sequence_id(&cx, &mut w, &seq).ok()?;
    }
    let n = w.tell() as usize;
    Some((w.data()[..n].to_vec(), pos))
}

/// C status of one read (1 when the tag reads and rewrites).
fn c_read_status(kind: u32, icc: u32, buf: &[u8], sot: u32) -> i32 {
    let mut out = vec![0u8; OUT];
    let (mut out_len, mut pos, mut n) = (0u32, 0u32, 0u32);
    unsafe {
        ref_ps_read(
            kind,
            buf.as_ptr(),
            buf.len() as u32,
            sot,
            icc,
            out.as_mut_ptr(),
            OUT as u32,
            &mut out_len,
            &mut pos,
            &mut n,
        )
    }
}

/// Compares one read of `buf` with tag size `sot` on both sides: status, position after the read and the
/// re-serialized bytes on success.
fn check_read(kind: u32, icc: u32, buf: &[u8], sot: u32) -> Result<(), String> {
    if buf.is_empty() {
        return Ok(()); // the memory handler rejects empty blocks (covered by the io tests)
    }
    let mut out = vec![0u8; OUT];
    let (mut out_len, mut pos, mut n) = (0u32, 0u32, 0u32);
    let c = unsafe {
        ref_ps_read(
            kind,
            buf.as_ptr(),
            buf.len() as u32,
            sot,
            icc,
            out.as_mut_ptr(),
            OUT as u32,
            &mut out_len,
            &mut pos,
            &mut n,
        )
    };
    let what = format!("kind {kind} icc {icc:#x} sot {sot} len {}", buf.len());
    match (c, rust_read(kind, icc, buf, sot)) {
        (0, None) => Ok(()),
        (1, Some((rb, rpos))) => {
            if n != 1 {
                return Err(format!("{what}: n_items {n}"));
            }
            if rpos != pos {
                return Err(format!("{what}: position after read rust {rpos} vs C {pos}"));
            }
            bits_eq(&rb, &out[..out_len as usize]).map_err(|e| format!("{what}: rewrite differs: {e}"))
        }
        (c, r) => Err(format!("{what}: C status {c}, Rust ok={}", r.is_some())),
    }
}

/// Embedded value of base kind `kind` for `m`: 0 `text`, 1 `desc`, 2 `mluc`, 3 an unknown base type.
fn embedded(kind: u8, m: &Mlu) -> Vec<u8> {
    let mut io = MemIo::open_write(OUT as u32).unwrap();
    match kind {
        0 => {
            write_type_base(&mut io, TagTypeSig::TEXT).unwrap();
            type_text_write(&mut io, m).unwrap();
        }
        1 => {
            write_type_base(&mut io, TagTypeSig::TEXT_DESCRIPTION).unwrap();
            type_text_description_write(&mut io, m).unwrap();
        }
        2 => {
            write_type_base(&mut io, TagTypeSig::MULTI_LOCALIZED_UNICODE).unwrap();
            write_mlu(&mut io, Some(m)).unwrap();
        }
        _ => {
            write_type_base(&mut io, TagTypeSig(0x6162_6364)).unwrap();
            io.write(&[0u8; 8]).unwrap();
        }
    }
    let n = io.tell() as usize;
    io.data()[..n].to_vec()
}

fn ascii_mlu(s: &[u8]) -> Mlu {
    let mut m = Mlu::alloc(1);
    assert!(m.set_ascii(&[0, 0], &[0, 0], s));
    m
}

/// A pseq tag with one record per `(manufacturer kind, model kind)` pair, each embedded value written by `embedded`.
fn pseq_mixed(kinds: &[(u8, u8)]) -> Vec<u8> {
    let mut io = MemIo::open_write(OUT as u32).unwrap();
    write_type_base(&mut io, TagTypeSig::PROFILE_SEQUENCE_DESC).unwrap();
    write_u32(&mut io, kinds.len() as u32).unwrap();
    for (i, (km, kmod)) in kinds.iter().enumerate() {
        write_u32(&mut io, 0x4150_504C + i as u32).unwrap();
        write_u32(&mut io, 0x1234_5678).unwrap();
        io.write(&0xFEED_0000_0000_0001u64.to_be_bytes()).unwrap();
        write_u32(&mut io, TechnologySig::CRT_DISPLAY.0).unwrap();
        io.write(&embedded(*km, &ascii_mlu(b"A"))).unwrap();
        io.write(&embedded(*kmod, &ascii_mlu(b"Hi"))).unwrap();
    }
    let n = io.tell() as usize;
    io.data()[..n].to_vec()
}

/// A psid tag with one record per kind, each description written by `embedded`.
fn psid_mixed(kinds: &[u8]) -> Vec<u8> {
    let mut io = MemIo::open_write(OUT as u32).unwrap();
    write_type_base(&mut io, TagTypeSig::PROFILE_SEQUENCE_ID).unwrap();
    let base = io.tell().wrapping_sub(8);
    write_u32(&mut io, kinds.len() as u32).unwrap();
    write_position_table(&mut io, 0, kinds.len() as u32, base, |io, i, _| {
        io.write(&[0x11 + i as u8; 16])?;
        io.write(&embedded(kinds[i as usize], &ascii_mlu(b"Desc")))
    })
    .unwrap();
    let n = io.tell() as usize;
    io.data()[..n].to_vec()
}

fn text_strat() -> impl Strategy<Value = Option<Vec<u8>>> {
    // 1..=255 keeps every byte NUL-free (C strings). High bytes exercise the sign extension of cmsMLUsetASCII.
    prop::option::weighted(0.8, vec(1u8..=255, 0..=40))
}

fn rec_strat() -> impl Strategy<Value = Rec> {
    (
        any::<u32>(),
        any::<u32>(),
        any::<u64>(),
        any::<u32>(),
        any::<[u8; 16]>(),
        text_strat(),
        text_strat(),
        text_strat(),
    )
        .prop_map(|(mfg, model, attr, tech, id, a, b, c)| Rec {
            mfg,
            model,
            attr,
            tech,
            id,
            texts: [a, b, c],
        })
}

fn recs_strat() -> impl Strategy<Value = Vec<Rec>> {
    vec(rec_strat(), 1..=4)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20000))]

    /// Random sequences written by the Rust and C handlers produce the same bytes for every ICC version.
    #[test]
    fn build_write_matches_c(kind in 0u32..2, icc in prop::sample::select(ICCS.to_vec()), recs in recs_strat()) {
        let c = c_build(kind, icc, &recs);
        let r = rust_build(kind, icc, &recs);
        if let Err(e) = bits_eq(&r, &c) {
            prop_assert!(false, "kind {} icc {:#x}: {}", kind, icc, e);
        }
    }

    /// Valid tags, cut at a random length, with a random tag size near the true one and an optional byte flip.
    /// Status, position and re-serialized bytes must agree.
    #[test]
    fn read_of_mutated_tags_matches_c(
        kind in 0u32..2,
        icc in prop::sample::select(ICCS.to_vec()),
        recs in recs_strat(),
        cut_sel in any::<u32>(),
        sot_delta in -12i64..=12,
        flip in any::<Option<(u32, u8)>>(),
    ) {
        let bytes = c_build(kind, icc, &recs);
        let len = bytes.len();
        let cut = 1 + (cut_sel as usize) % len;
        let mut buf = bytes[..cut].to_vec();
        if let Some((pos, v)) = flip {
            if v != 0 && cut > 8 {
                let p = 8 + (pos as usize) % (cut - 8);
                buf[p] ^= v;
            }
        }
        let sot = ((len as i64 - 8) + sot_delta).max(0) as u32;
        if let Err(e) = check_read(kind, icc, &buf, sot) {
            prop_assert!(false, "{}", e);
        }
    }

    /// Random sequences read back at the exact tag size: status and rewrite agree (no mutation).
    #[test]
    fn read_of_valid_tags_matches_c(kind in 0u32..2, icc in prop::sample::select(ICCS.to_vec()), recs in recs_strat()) {
        let bytes = c_build(kind, icc, &recs);
        let sot = bytes.len() as u32 - 8;
        if let Err(e) = check_read(kind, icc, &bytes, sot) {
            prop_assert!(false, "{}", e);
        }
        // Not vacuous: psid and v4 pseq (mluc values) always parse back, so both sides must succeed there.
        if kind == 1 || icc >= 0x0400_0000 {
            prop_assert!(rust_read(kind, icc, &bytes, sot).is_some(), "kind {} icc {:#x} must read back", kind, icc);
            prop_assert!(c_read_status(kind, icc, &bytes, sot) == 1, "C must read back");
        }
    }
}

#[test]
fn every_truncation_and_tag_size_matches_c() {
    // Fixed tags, all cut points and all tag sizes from 0 to the full size plus 4.
    let short = [Rec {
        mfg: 1,
        model: 2,
        attr: 3,
        tech: 4,
        id: [5; 16],
        texts: [Some(b"A".to_vec()), Some(b"B".to_vec()), Some(b"Dd".to_vec())],
    }];
    let long = [
        Rec {
            mfg: 0x4150_504C,
            model: 0x1234_5678,
            attr: u64::MAX,
            tech: 0x6463_616D,
            id: [7; 16],
            texts: [Some(b"Acme".to_vec()), Some(b"Model X".to_vec()), None],
        },
        Rec {
            mfg: 9,
            model: 10,
            attr: 0,
            tech: 0,
            id: [0xEE; 16],
            texts: [None, Some(vec![0x80, 0xFF, b'z']), Some(b"description".to_vec())],
        },
    ];
    for kind in 0..2u32 {
        for icc in [0x0210_0000u32, 0x0400_0000] {
            for recs in [&short[..], &long[..]] {
                let bytes = c_build(kind, icc, recs);
                for cut in 1..=bytes.len() {
                    for sot in 0..=(bytes.len() as u32 + 4) {
                        if let Err(e) = check_read(kind, icc, &bytes[..cut], sot) {
                            panic!("{e}");
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn count_and_size_edges_match_c() {
    for kind in 0..2u32 {
        for icc in ICCS {
            for count in [0u32, 1, 2, 254, 255, 256, 0x7FFF_FFFF, u32::MAX] {
                let mut bytes = Vec::new();
                bytes.extend_from_slice(&TagTypeSig::PROFILE_SEQUENCE_DESC.0.to_be_bytes());
                bytes.extend_from_slice(&[0u8; 4]);
                bytes.extend_from_slice(&count.to_be_bytes());
                bytes.extend_from_slice(&[0u8; 128]);
                for sot in [0u32, 3, 4, 8, 12, 20, 24, 40, 60, 64, 100, 200] {
                    if let Err(e) = check_read(kind, icc, &bytes, sot) {
                        panic!("count {count}: {e}");
                    }
                }
            }
        }
    }
}

#[test]
fn embedded_base_types_match_c() {
    // Every combination of manufacturer and model base types, ICC v2 and v4, read at every tag size.
    for icc in [0x0210_0000u32, 0x0400_0000] {
        for km in 0..4u8 {
            for kmod in 0..4u8 {
                let bytes = pseq_mixed(&[(km, kmod)]);
                for sot in 0..=(bytes.len() as u32 - 8 + 4) {
                    if let Err(e) = check_read(0, icc, &bytes, sot) {
                        panic!("pseq manufacturer kind {km} model kind {kmod}: {e}");
                    }
                }
            }
        }
        for pair in [[0u8, 1u8], [2, 0], [1, 2], [3, 1]] {
            let bytes = pseq_mixed(&[(pair[0], pair[1]), (pair[1], pair[0])]);
            for sot in (0..=bytes.len() as u32).step_by(1) {
                if let Err(e) = check_read(0, icc, &bytes, sot) {
                    panic!("pseq two records {pair:?}: {e}");
                }
            }
        }
        for kinds in [vec![0u8], vec![1], vec![2], vec![3], vec![0, 1, 2], vec![2, 2, 1]] {
            let bytes = psid_mixed(&kinds);
            for sot in 0..=bytes.len() as u32 {
                if let Err(e) = check_read(1, icc, &bytes, sot) {
                    panic!("psid kinds {kinds:?}: {e}");
                }
            }
        }
    }
}

#[test]
fn v2_desc_padding_is_not_consumed_by_the_reader() {
    // A v2 pseq record whose `desc` manufacturer needs writer padding. The C reader does not consume the padding,
    // so the model value is read from the wrong place. The rewrite and the status must still agree with C, whatever
    // the outcome is. The C side is the reference, so this test checks the agreement and does not assume a result.
    let recs = [Rec {
        mfg: 1,
        model: 2,
        attr: 3,
        tech: 4,
        id: [0; 16],
        texts: [Some(b"Acme".to_vec()), Some(b"Model X".to_vec()), None],
    }];
    let bytes = c_build(0, 0x0210_0000, &recs);
    let sot = bytes.len() as u32 - 8;
    check_read(0, 0x0210_0000, &bytes, sot).unwrap();
}

#[test]
fn text_embedded_reads_the_full_size_of_tag() {
    // A 'text' value reads SizeOfTag bytes, which can run past the record it belongs to (a C quirk, replicated).
    let bytes = pseq_mixed(&[(0, 0)]);
    for sot in 0..=(bytes.len() as u32 + 16) {
        if let Err(e) = check_read(0, 0x0400_0000, &bytes, sot) {
            panic!("{e}");
        }
    }
}
