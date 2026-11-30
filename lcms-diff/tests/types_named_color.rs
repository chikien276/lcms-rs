//! Differential tests for the types-named-color unit: the `clrt` and `ncl2` tag handlers of
//! `lcms_core::tagtypes::named` against the static C handlers `Type_ColorantTable_*` and `Type_NamedColor_*`
//! in src/cmstypes.c, reached through the shim TU `c/shim_cmstypes.c` (which replaces cmstypes.c in the build).
//!
//! Reads: the C handler result is compared with the Rust result by success, the stream position after the
//! call, and a canonical dump of the list (`ref_nc_read` serialises it in the same format as `rust_dump`).
//! Writes: a list is built on both sides with the same description, then the C and Rust writers are run
//! into zeroed buffers of the same size, and the success flag, position and whole buffer are compared.
#![allow(non_snake_case)]
use lcms_core::context::Context;
use lcms_core::io::{IoHandler, MemIo};
use lcms_core::named::NamedColorList;
use lcms_core::tagtypes::named::{
    read_colorant_table, read_named_color2, write_colorant_table, write_named_color2,
};
use proptest::prelude::*;
use proptest::strategy::ValueTree;

#[link(name = "lcms2ref", kind = "static", modifiers = "+whole-archive")]
extern "C" {
    fn ref_nc_read(
        kind: u32,
        buf: *const u8,
        size: u32,
        size_of_tag: u32,
        dump: *mut u8,
        dumpcap: u32,
        dump_len: *mut u32,
        pos_after: *mut u32,
    ) -> i32;
    fn ref_nc_write(
        kind: u32,
        n: u32,
        cc: u32,
        prefix: *const u8,
        suffix: *const u8,
        names: *const u8,
        pcs: *const u16,
        colorant: *const u16,
        out: *mut u8,
        outsize: u32,
        pos_after: *mut u32,
    ) -> i32;
}

const DUMP_CAP: usize = 1 << 16;
const CLRT: u32 = 0;
const NCL2: u32 = 1;

/// Canonical dump, the same format `ref_nc_read` writes (see the shim): big-endian integers,
/// length-prefixed byte strings.
fn rust_dump(l: &NamedColorList) -> Vec<u8> {
    fn put_u32(v: &mut Vec<u8>, x: u32) {
        v.extend_from_slice(&x.to_be_bytes());
    }
    fn put_str(v: &mut Vec<u8>, s: &[u8]) {
        put_u32(v, s.len() as u32);
        v.extend_from_slice(s);
    }
    let mut v = Vec::new();
    put_u32(&mut v, l.colorant_count());
    put_str(&mut v, l.prefix());
    put_str(&mut v, l.suffix());
    put_u32(&mut v, l.count());
    for i in 0..l.count() {
        let info = l.info(i).unwrap();
        put_str(&mut v, info.name);
        for p in info.pcs {
            v.extend_from_slice(&p.to_be_bytes());
        }
        for c in info.colorant {
            v.extend_from_slice(&c.to_be_bytes());
        }
    }
    v
}

/// Runs both readers on `bytes` and compares success, position and the list.
fn check_read(kind: u32, bytes: &[u8]) {
    let mut dump = vec![0u8; DUMP_CAP];
    let mut dlen = 0u32;
    let mut cpos = 0u32;
    let c = unsafe {
        ref_nc_read(
            kind,
            bytes.as_ptr(),
            bytes.len() as u32,
            bytes.len() as u32,
            dump.as_mut_ptr(),
            DUMP_CAP as u32,
            &mut dlen,
            &mut cpos,
        )
    };
    if c < 0 {
        // C cannot open a zero-length memory stream (cmsOpenIOhandlerFromMem fails), so there is no C result.
        // The only such input is the empty one, and an empty stream must fail on the Rust side too.
        assert!(bytes.is_empty(), "C could not open a non-empty buffer");
        let refused = match MemIo::open_read(bytes) {
            Err(_) => true,
            Ok(mut io) => {
                let ctx = Context::default();
                let r = if kind == CLRT {
                    read_colorant_table(&ctx, &mut io)
                } else {
                    read_named_color2(&ctx, &mut io)
                };
                r.is_err()
            }
        };
        assert!(refused, "empty stream must fail on the Rust side too");
        return;
    }
    let ctx = Context::default();
    let mut io = MemIo::open_read(bytes).unwrap();
    let r = if kind == CLRT { read_colorant_table(&ctx, &mut io) } else { read_named_color2(&ctx, &mut io) };
    assert_eq!(r.is_ok(), c == 1, "ok mismatch kind={kind} bytes={bytes:?}");
    assert_eq!(io.tell(), cpos, "position mismatch kind={kind} bytes={bytes:?}");
    if let Ok(l) = r {
        assert_ne!(dlen, 0xFFFF_FFFF, "dump overflow");
        assert_eq!(rust_dump(&l), &dump[..dlen as usize], "list mismatch kind={kind} bytes={bytes:?}");
    }
}

/// Description of a list to write: `names`, `pcs` and `colorant` are per color, `cc` is the colorant count
/// (used by `ncl2` only). Names and affixes are raw bytes; the C side sees them NUL-terminated, exactly as
/// the Rust constructors see them.
#[derive(Clone, Debug)]
struct Desc {
    prefix: Vec<u8>,
    suffix: Vec<u8>,
    cc: u32,
    names: Vec<Vec<u8>>,
    pcs: Vec<[u16; 3]>,
    colorant: Vec<[u16; 16]>,
}

fn nul_slot(bytes: &[u8]) -> [u8; 256] {
    let mut s = [0u8; 256];
    let n = bytes.len().min(255);
    s[..n].copy_from_slice(&bytes[..n]);
    s
}

fn build_rust(kind: u32, d: &Desc) -> NamedColorList {
    let cc = if kind == CLRT { 0 } else { d.cc };
    let mut l = NamedColorList::alloc(d.names.len() as u32, cc, &d.prefix, &d.suffix).unwrap();
    for (i, name) in d.names.iter().enumerate() {
        let colorant = if kind == CLRT { None } else { Some(&d.colorant[i][..cc as usize]) };
        assert!(l.append(Some(name), Some(&d.pcs[i]), colorant));
    }
    l
}

fn check_write(kind: u32, d: &Desc, outsize: u32) {
    let n = d.names.len();
    let mut names = vec![0u8; 256 * n];
    let mut pcs = vec![0u16; 3 * n];
    let mut colorant = vec![0u16; 16 * n];
    for i in 0..n {
        names[256 * i..256 * i + 256].copy_from_slice(&nul_slot(&d.names[i]));
        pcs[3 * i..3 * i + 3].copy_from_slice(&d.pcs[i]);
        colorant[16 * i..16 * i + 16].copy_from_slice(&d.colorant[i]);
    }
    let prefix = nul_slot(&d.prefix);
    let suffix = nul_slot(&d.suffix);

    let mut c_out = vec![0u8; outsize as usize];
    let mut c_pos = 0u32;
    let c = unsafe {
        ref_nc_write(
            kind,
            n as u32,
            d.cc,
            prefix.as_ptr(),
            suffix.as_ptr(),
            names.as_ptr(),
            pcs.as_ptr(),
            colorant.as_ptr(),
            c_out.as_mut_ptr(),
            outsize,
            &mut c_pos,
        )
    };
    if c < 0 {
        panic!("C could not build or open the output stream for {d:?}, outsize={outsize}");
    }

    let l = build_rust(kind, d);
    let mut io = MemIo::open_write(outsize).unwrap();
    let r = if kind == CLRT { write_colorant_table(&mut io, &l) } else { write_named_color2(&mut io, &l) };
    assert_eq!(r.is_ok(), c == 1, "write ok mismatch kind={kind} desc={d:?} outsize={outsize}");
    assert_eq!(io.tell(), c_pos, "write position mismatch kind={kind} desc={d:?} outsize={outsize}");
    assert_eq!(io.data(), &c_out[..], "write bytes mismatch kind={kind} desc={d:?} outsize={outsize}");
}

fn be_u32(v: u32) -> [u8; 4] {
    v.to_be_bytes()
}

// ---------------------------------------------------------------------------------------------------------
// Deterministic cases

#[test]
fn colorant_table_read_counts_and_truncation() {
    // Each count from 0 to 18, with 0 to 18 entries present and the rest of the data missing.
    for count in 0u32..=18 {
        for present in 0usize..=18 {
            let mut b = be_u32(count).to_vec();
            for i in 0..present {
                let mut name = [0u8; 32];
                name[..3].copy_from_slice(b"Cy\0");
                name[3] = b'a' + i as u8;
                b.extend_from_slice(&name);
                for k in 0..3u16 {
                    b.extend_from_slice(&(i as u16 * 3 + k).to_be_bytes());
                }
            }
            check_read(CLRT, &b);
            // Also every truncation of the full 1-entry case.
            if count == 1 && present == 1 {
                for cut in 0..b.len() {
                    check_read(CLRT, &b[..cut]);
                }
            }
        }
    }
}

#[test]
fn colorant_table_name_bytes() {
    // Names of each length 0..=40 with and without a NUL inside the 32-byte field, and high bytes.
    for len in 0usize..=40 {
        for &fill in &[b'x', 0xe9u8, 0xffu8] {
            let mut field = vec![fill; len];
            if len > 3 {
                field[len / 2] = 0;
            }
            let mut b = be_u32(1).to_vec();
            let mut f = [0u8; 32];
            let n = field.len().min(32);
            f[..n].copy_from_slice(&field[..n]);
            b.extend_from_slice(&f);
            b.extend_from_slice(&[0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc]);
            check_read(CLRT, &b);
        }
    }
}

#[test]
fn named_color2_read_header_and_device_coords() {
    // Device coordinate counts 0..=17 (17 is refused by the allocation), with and without entries.
    for nd in 0u32..=20 {
        for count in 0u32..=3 {
            let mut b = Vec::new();
            b.extend_from_slice(&be_u32(0x0001_0002));
            b.extend_from_slice(&be_u32(count));
            b.extend_from_slice(&be_u32(nd));
            let mut prefix = [0u8; 32];
            prefix[..6].copy_from_slice(b"Prefix");
            b.extend_from_slice(&prefix);
            let mut suffix = [0u8; 32];
            suffix[..6].copy_from_slice(b"Suffix");
            b.extend_from_slice(&suffix);
            for i in 0..count {
                let mut name = [0u8; 32];
                name[0] = b'A' + i as u8;
                b.extend_from_slice(&name);
                for k in 0..3u16 {
                    b.extend_from_slice(&(k + 10 * i as u16).to_be_bytes());
                }
                for k in 0..nd.min(16) as u16 {
                    b.extend_from_slice(&(k * 257 + i as u16).to_be_bytes());
                }
            }
            check_read(NCL2, &b);
            for cut in (0..b.len()).step_by(7) {
                check_read(NCL2, &b[..cut]);
            }
        }
    }
}

#[test]
fn named_color2_affix_byte_31() {
    // Byte 31 of prefix and suffix is dropped by C (zeroed before use), so a full 32-byte affix keeps 31.
    for &fill in &[b'p', 0u8, 0xffu8] {
        let mut b = be_u32(0).to_vec();
        b.extend_from_slice(&be_u32(0));
        b.extend_from_slice(&be_u32(0));
        b.extend_from_slice(&[fill; 32]);
        b.extend_from_slice(&[fill; 32]);
        check_read(NCL2, &b);
    }
}

#[test]
fn named_color2_count_limits() {
    // Counts at and above the 65536 cap, with a short body so the reads fail after allocation or before it.
    for count in [65535u32, 65536, 65537, 0x7fff_ffff, 0xffff_ffff] {
        let mut b = be_u32(0).to_vec();
        b.extend_from_slice(&be_u32(count));
        b.extend_from_slice(&be_u32(3));
        b.extend_from_slice(&[b'z'; 64]);
        check_read(NCL2, &b);
    }
}

#[test]
fn write_colorant_table_cases() {
    let names: Vec<Vec<u8>> = vec![
        vec![],
        b"Cyan".to_vec(),
        vec![b'L'; 31],
        vec![b'M'; 32],
        vec![b'N'; 40],
        b"ab\0cd".to_vec(),
        vec![0xe9, 0xff, b'Q'],
    ];
    for k in 0..=names.len() {
        let d = Desc {
            prefix: vec![],
            suffix: vec![],
            cc: 0,
            names: names[..k].to_vec(),
            pcs: (0..k).map(|i| [i as u16, 0x8000, 0xfffe]).collect(),
            colorant: vec![[0; 16]; k],
        };
        for outsize in [0u32, 4, 10, 37, 38, 42, 43, 64, 300] {
            check_write(CLRT, &d, outsize);
        }
    }
}

#[test]
fn write_named_color2_cases() {
    let names: Vec<Vec<u8>> = vec![b"Red".to_vec(), vec![b'R'; 33], b"x\0y".to_vec()];
    for cc in 0u32..=16 {
        for prefix in [&b""[..], b"P", &[b'p'; 31][..], &[b'q'; 32][..], &[b'r'; 40][..], b"a\0b"] {
            let d = Desc {
                prefix: prefix.to_vec(),
                suffix: b"-S".to_vec(),
                cc,
                names: names.clone(),
                pcs: vec![[1, 2, 3], [0xffff, 0, 7], [9, 9, 9]],
                colorant: vec![[0x1111; 16], [0x2222; 16], [0x3333; 16]],
            };
            check_write(NCL2, &d, 1024);
            check_write(NCL2, &d, 80);
            check_write(NCL2, &d, 100);
        }
    }
}

// ---------------------------------------------------------------------------------------------------------
// Property tests

fn byte() -> impl Strategy<Value = u8> {
    prop_oneof![3 => Just(0u8), 5 => 0x20u8..0x7f, 2 => any::<u8>()]
}

fn field32() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(byte(), 32)
}

fn clrt_bytes() -> impl Strategy<Value = Vec<u8>> {
    (
        prop_oneof![0u32..=18, 17u32..=17, any::<u32>()],
        prop::collection::vec((field32(), any::<[u16; 3]>()), 0..=20),
        0usize..40,
    )
        .prop_map(|(count, entries, cut)| {
            let mut b = be_u32(count).to_vec();
            for (name, pcs) in entries {
                b.extend_from_slice(&name);
                for p in pcs {
                    b.extend_from_slice(&p.to_be_bytes());
                }
            }
            let keep = b.len().saturating_sub(cut);
            b.truncate(keep);
            b
        })
}

fn ncl2_bytes() -> impl Strategy<Value = Vec<u8>> {
    (
        any::<u32>(),
        prop_oneof![0u32..=20, Just(65536u32), Just(65537u32), any::<u32>()],
        prop_oneof![0u32..=18, Just(0xffff_ffffu32), any::<u32>()],
        field32(),
        field32(),
        prop::collection::vec(
            (field32(), any::<[u16; 3]>(), prop::collection::vec(any::<u16>(), 16)),
            0..=12,
        ),
        0usize..80,
    )
        .prop_map(|(vendor, count, nd, prefix, suffix, entries, cut)| {
            let mut b = be_u32(vendor).to_vec();
            b.extend_from_slice(&be_u32(count));
            b.extend_from_slice(&be_u32(nd));
            b.extend_from_slice(&prefix);
            b.extend_from_slice(&suffix);
            for (name, pcs, colorant) in entries {
                b.extend_from_slice(&name);
                for p in pcs {
                    b.extend_from_slice(&p.to_be_bytes());
                }
                for c in colorant.iter().take(nd.min(16) as usize) {
                    b.extend_from_slice(&c.to_be_bytes());
                }
            }
            let keep = b.len().saturating_sub(cut);
            b.truncate(keep);
            b
        })
}

fn desc_strategy() -> impl Strategy<Value = Desc> {
    (
        prop::collection::vec(any::<u8>(), 0..=40),
        prop::collection::vec(any::<u8>(), 0..=40),
        0u32..=16,
        prop::collection::vec(
            prop::collection::vec(prop_oneof![Just(0u8), 0x20u8..0x7f, any::<u8>()], 0..=40),
            0..=6,
        ),
    )
        .prop_flat_map(|(prefix, suffix, cc, names)| {
            let n = names.len();
            (
                Just(prefix),
                Just(suffix),
                Just(cc),
                Just(names),
                prop::collection::vec(any::<[u16; 3]>(), n..=n),
                prop::collection::vec(any::<[u16; 16]>(), n..=n),
            )
        })
        .prop_map(|(prefix, suffix, cc, names, pcs, colorant)| Desc {
            prefix,
            suffix,
            cc,
            names,
            pcs,
            colorant,
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(3000))]

    #[test]
    fn read_colorant_table_matches_c(b in clrt_bytes()) {
        check_read(CLRT, &b);
    }

    #[test]
    fn read_named_color2_matches_c(b in ncl2_bytes()) {
        check_read(NCL2, &b);
    }

    #[test]
    fn write_colorant_table_matches_c(d in desc_strategy(), outsize in 0u32..400) {
        check_write(CLRT, &d, outsize);
    }

    #[test]
    fn write_named_color2_matches_c(d in desc_strategy(), outsize in 0u32..600) {
        check_write(NCL2, &d, outsize);
    }

    #[test]
    fn round_trip_matches_c_bytes(d in desc_strategy()) {
        // Rust write, then read back with both readers: the dump must match the C dump of the same bytes.
        let l = build_rust(NCL2, &d);
        let mut io = MemIo::open_write(1024).unwrap();
        write_named_color2(&mut io, &l).unwrap();
        let wrote = io.tell() as usize;
        let data = io.into_data();
        check_read(NCL2, &data[..wrote]);
        let l = build_rust(CLRT, &d);
        let mut io = MemIo::open_write(1024).unwrap();
        write_colorant_table(&mut io, &l).unwrap();
        let wrote = io.tell() as usize;
        let data = io.into_data();
        check_read(CLRT, &data[..wrote]);
    }
}

/// The comparisons above return early when the C reference cannot open its buffer. This checks that the
/// reference is actually reached and gives both outcomes, so the tests above are not vacuous.
#[test]
fn reference_is_exercised_both_ways() {
    let mut dump = vec![0u8; DUMP_CAP];
    let (mut dlen, mut cpos) = (0u32, 0u32);
    // One color: count 1, a 32-byte name field "Cy", then PCS 1, 2, 3. 42 bytes in all.
    let mut ok_body = be_u32(1).to_vec();
    ok_body.extend_from_slice(b"Cy");
    ok_body.extend_from_slice(&[0u8; 30]);
    ok_body.extend_from_slice(&[0, 1, 0, 2, 0, 3]);
    let c = unsafe {
        ref_nc_read(
            CLRT,
            ok_body.as_ptr(),
            ok_body.len() as u32,
            ok_body.len() as u32,
            dump.as_mut_ptr(),
            DUMP_CAP as u32,
            &mut dlen,
            &mut cpos,
        )
    };
    assert_eq!(c, 1, "C reference must accept a valid colorant table");
    assert_eq!(cpos, 42);
    let c = unsafe {
        ref_nc_read(CLRT, ok_body.as_ptr(), 10, 10, dump.as_mut_ptr(), DUMP_CAP as u32, &mut dlen, &mut cpos)
    };
    assert_eq!(c, 0, "C reference must reject a short colorant table");

    let mut out = vec![0u8; 64];
    let mut wpos = 0u32;
    let mut names = vec![0u8; 256];
    names[..3].copy_from_slice(b"Cy\0");
    let pcs = [1u16, 2, 3];
    let colorant = [0u16; 16];
    let prefix = [0u8; 256];
    let c = unsafe {
        ref_nc_write(
            CLRT,
            1,
            0,
            prefix.as_ptr(),
            prefix.as_ptr(),
            names.as_ptr(),
            pcs.as_ptr(),
            colorant.as_ptr(),
            out.as_mut_ptr(),
            64,
            &mut wpos,
        )
    };
    assert_eq!(c, 1);
    assert_eq!(wpos, 42);
    assert_eq!(&out[..8], &[0, 0, 0, 1, b'C', b'y', 0, 0]);

    // Zero-length inputs and outputs must reach the reference too, not take the early-return path.
    let c = unsafe {
        ref_nc_read(NCL2, ok_body.as_ptr(), 0, 0, dump.as_mut_ptr(), DUMP_CAP as u32, &mut dlen, &mut cpos)
    };
    assert_eq!(c, -1, "C cannot open a zero-length memory stream; check_read handles that case");
    let c = unsafe {
        ref_nc_write(
            CLRT,
            0,
            0,
            prefix.as_ptr(),
            prefix.as_ptr(),
            names.as_ptr(),
            pcs.as_ptr(),
            colorant.as_ptr(),
            out.as_mut_ptr(),
            0,
            &mut wpos,
        )
    };
    assert_eq!(c, 1, "a zero-size output stream is accepted by C and writes nothing");
    assert_eq!(wpos, 0);

    // Both outcomes must occur in the generated inputs.
    let mut runner = proptest::test_runner::TestRunner::deterministic();
    let mut oks = 0u32;
    let mut errs = 0u32;
    for _ in 0..400 {
        let b = clrt_bytes().new_tree(&mut runner).unwrap().current();
        let mut dl = 0u32;
        let mut cp = 0u32;
        let c = unsafe {
            ref_nc_read(
                CLRT,
                b.as_ptr(),
                b.len() as u32,
                b.len() as u32,
                dump.as_mut_ptr(),
                DUMP_CAP as u32,
                &mut dl,
                &mut cp,
            )
        };
        if c == 1 {
            oks += 1
        } else if c == 0 {
            errs += 1
        }
    }
    assert!(oks > 20 && errs > 20, "generated colorant tables must give both outcomes (ok={oks} err={errs})");
}
