//! Differential tests for lcms_core::cgats::parse (unit cgats-parser) against `cmsIT8LoadFromMem` and the static
//! `IsMyBlock` of src/cmscgats.c (via c/shim_cgats.c). The shim dumps the full state of a loaded handle (tables,
//! sheet types, header lists, valid keyword lists, data format, cells, SampleID), and the test builds the same dump
//! from the Rust `It8`. Failures compare the success flag and the last SynError text.
use core::ffi::{c_char, CStr};
use std::sync::Mutex;

use lcms_core::cgats::parse::is_my_block;
use lcms_core::cgats::types::It8;
use lcms_core::context::Context;
use lcms_diff as _; // links the C reference
use proptest::prelude::*;

extern "C" {
    fn ref_IsMyBlock(b: *const u8, n: u32) -> i32;
    fn ref_parse_dump(data: *const c_char, len: u32) -> *mut c_char;
    fn ref_parse_free(p: *mut c_char);
    fn ref_api_take_err(out: *mut c_char, cap: i32) -> i32;
}

/// The C side keeps one global log handler.
static LOCK: Mutex<()> = Mutex::new(());

fn dq(out: &mut Vec<u8>, s: Option<&[u8]>) {
    match s {
        None => out.extend_from_slice(b"NULL"),
        Some(s) => {
            out.push(b'"');
            for &c in s.iter().take_while(|&&c| c != 0) {
                if (32..127).contains(&c) && c != b'"' && c != b'\\' {
                    out.push(c);
                } else {
                    out.extend_from_slice(format!("\\x{:02x}", c).as_bytes());
                }
            }
            out.push(b'"');
        }
    }
}

fn dlist(out: &mut Vec<u8>, l: &[lcms_core::cgats::types::KeyVal]) {
    for k in l {
        out.push(b'(');
        dq(out, Some(&k.keyword));
        out.push(b',');
        dq(out, k.subkey.as_deref());
        out.push(b',');
        dq(out, k.value.as_deref());
        out.extend_from_slice(format!(",{})", k.write_as as i32).as_bytes());
    }
    out.push(b'\n');
}

fn rust_dump(it8: &mut It8) -> Vec<u8> {
    let mut o = Vec::new();
    o.extend_from_slice(
        format!("tables {} cur {} sy {}\n", it8.tables.len(), it8.n_table, it8.sy as i32).as_bytes(),
    );
    o.extend_from_slice(b"VK ");
    dlist(&mut o, &it8.valid_keywords);
    o.extend_from_slice(b"VS ");
    dlist(&mut o, &it8.valid_sample_id);
    for j in 0..it8.tables.len() {
        let t = &it8.tables[j];
        o.extend_from_slice(format!("T {} ", j).as_bytes());
        dq(&mut o, Some(&t.sheet_type));
        o.extend_from_slice(
            format!(" ns={} np={} sid={}\nH ", t.n_samples, t.n_patches, t.sample_id).as_bytes(),
        );
        dlist(&mut o, &t.header);
        o.extend_from_slice(b"DF ");
        match &t.data_format {
            None => o.extend_from_slice(b"NULL"),
            Some(df) => {
                for c in 0..t.n_samples as usize {
                    dq(&mut o, df[c].as_deref());
                    o.push(b' ');
                }
            }
        }
        o.extend_from_slice(b"\nD ");
        if t.data.is_none() {
            o.extend_from_slice(b"NULL");
        } else {
            let (np, ns) = (t.n_patches, t.n_samples);
            it8.n_table = j as u32;
            for r in 0..np {
                for c in 0..ns {
                    let v = it8.get_data_row_col(r, c).map(|v| v.to_vec());
                    dq(&mut o, v.as_deref());
                    o.push(b' ');
                }
            }
            it8.n_table = 0;
        }
        o.push(b'\n');
    }
    o
}

fn c_dump(data: &[u8]) -> (Option<Vec<u8>>, Vec<u8>) {
    // SAFETY: the buffer is valid for len bytes. The dump is freed after copying.
    let p = unsafe { ref_parse_dump(data.as_ptr() as *const c_char, data.len() as u32) };
    let mut eb = vec![0u8; 2048];
    // SAFETY: eb has room for the cap, and the C side NUL-terminates inside it.
    let err = unsafe {
        ref_api_take_err(eb.as_mut_ptr() as *mut c_char, eb.len() as i32);
        CStr::from_ptr(eb.as_ptr() as *const c_char).to_bytes().to_vec()
    };
    if p.is_null() {
        return (None, err);
    }
    // SAFETY: p is a NUL-terminated malloc'd string.
    let d = unsafe { CStr::from_ptr(p).to_bytes().to_vec() };
    // SAFETY: p came from ref_parse_dump.
    unsafe { ref_parse_free(p) };
    (Some(d), err)
}

fn check(data: &[u8]) {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if data.is_empty() {
        return; // C asserts on len == 0
    }
    let (c, cerr) = c_dump(data);
    let mut copy = data.to_vec();
    // C copies with strncpy: the NUL cut is inside load_from_mem, nothing to do here.
    let r = It8::load_from_mem(&Context::new(), &copy);
    copy.clear();
    match (c, r) {
        (None, Err(e)) => {
            // Rejected by IsMyBlock leaves no log; a parse failure logs the SynError.
            if is_my_block(data) != 0 {
                assert_eq!(
                    String::from_utf8_lossy(&cerr),
                    e.msg.to_string(),
                    "error text for {:?}",
                    String::from_utf8_lossy(data)
                );
            }
        }
        (Some(cd), Ok(mut it8)) => {
            let rd = rust_dump(&mut it8);
            assert_eq!(
                String::from_utf8_lossy(&cd),
                String::from_utf8_lossy(&rd),
                "dump for {:?}",
                String::from_utf8_lossy(data)
            );
        }
        (c, r) => panic!(
            "success differs: C {} Rust {} for {:?}",
            c.is_some(),
            r.is_ok(),
            String::from_utf8_lossy(data)
        ),
    }
}

const BASIC: &str = "CGATS.17\n\
ORIGINATOR\t\"Test\"\n\
DESCRIPTOR\t\"d\"\n\
NUMBER_OF_FIELDS\t4\n\
BEGIN_DATA_FORMAT\n\
SAMPLE_ID\tRGB_R\tRGB_G\tRGB_B\n\
END_DATA_FORMAT\n\
NUMBER_OF_SETS\t3\n\
BEGIN_DATA\n\
A1\t1.5\t2\t3.25e2\n\
A2 0 0 0\n\
\"A 3\" 1e-3 -4 .5\n\
END_DATA\n";

const MULTI: &str = "IT8.7/2\n\
KEYWORD \"MY_KEY\"\n\
KEYWORD \"PAIRS\"\n\
DATA_FORMAT_IDENTIFIER \"MYID\"\n\
ORIGINATOR \"x\"\n\
MY_KEY 12\n\
UNKNOWN_THING \"hello world\"\n\
NUMBER_OF_FIELDS 2\n\
NUMBER_OF_SETS 2\n\
BEGIN_DATA_FORMAT\n\
LABEL MYID\n\
END_DATA_FORMAT\n\
BEGIN_DATA\n\
TBL2 1\n\
MY_KEY 2\n\
END_DATA\n\
TABLE2\n\
MY_KEY \"second\"\n\
NUMBER_OF_FIELDS 1\n\
NUMBER_OF_SETS 1\n\
BEGIN_DATA_FORMAT\n\
SAMPLE_ID\n\
END_DATA_FORMAT\n\
BEGIN_DATA\n\
P\n\
END_DATA\n\
\"quoted type\"\n\
NUMBER_OF_FIELDS 1\n\
NUMBER_OF_SETS 1\n\
BEGIN_DATA_FORMAT\n\
$ref\n\
END_DATA_FORMAT\n\
BEGIN_DATA\n\
MY_KEY\n\
END_DATA\n";

fn corpus() -> Vec<Vec<u8>> {
    let mut v: Vec<Vec<u8>> = vec![BASIC.as_bytes().to_vec(), MULTI.as_bytes().to_vec()];
    let hdr =
        "CGATS.17\nNUMBER_OF_FIELDS 2\nBEGIN_DATA_FORMAT\nSAMPLE_ID X\nEND_DATA_FORMAT\nNUMBER_OF_SETS 2\n";
    let pairs: &[&str] = &[
        "WEIGHTING_FUNCTION \"a,b;c , d ; ,x;y,\"",
        "WEIGHTING_FUNCTION \"a,b\"",
        "WEIGHTING_FUNCTION \"a b\"",
        "WEIGHTING_FUNCTION \"  a  ,  b  ;  c,d  ;\"",
        "WEIGHTING_FUNCTION 12",
        "WEIGHTING_FUNCTION \"a,,b\"",
        "WEIGHTING_FUNCTION \"a,b,c;d,e\"",
        "WEIGHTING_FUNCTION \"\"",
        "WEIGHTING_FUNCTION \";;;\"",
        "WEIGHTING_FUNCTION \"k,v;k,w;K,x\"",
    ];
    for p in pairs {
        // The keyword must be declared WRITE_PAIR: the predefined list has no such entry, so a plain property
        // is stored. Also try the real predefined pair-less names.
        v.push(format!("{}{}\nBEGIN_DATA\na 1\nb 2\nEND_DATA\n", hdr, p).into_bytes());
    }
    let bad: &[&str] = &[
        "CGATS.17\nNUMBER_OF_FIELDS 2\nBEGIN_DATA_FORMAT\nA B C\nEND_DATA_FORMAT\n",
        "CGATS.17\nNUMBER_OF_FIELDS 2\nBEGIN_DATA_FORMAT\nA\nEND_DATA_FORMAT\n",
        "CGATS.17\nNUMBER_OF_FIELDS 0\nBEGIN_DATA_FORMAT\nA\nEND_DATA_FORMAT\n",
        "CGATS.17\nNUMBER_OF_FIELDS 32767\nBEGIN_DATA_FORMAT\nA\nEND_DATA_FORMAT\n",
        "CGATS.17\nNUMBER_OF_FIELDS 1\nNUMBER_OF_SETS 3\nBEGIN_DATA_FORMAT\nA\nEND_DATA_FORMAT\nBEGIN_DATA\n1\n2\nEND_DATA\n",
        "CGATS.17\nNUMBER_OF_FIELDS 1\nNUMBER_OF_SETS 1\nBEGIN_DATA_FORMAT\nA\nEND_DATA_FORMAT\nBEGIN_DATA\n1\n2\nEND_DATA\n",
        "CGATS.17\nNUMBER_OF_FIELDS 1\nNUMBER_OF_SETS 1\nBEGIN_DATA\n1\nEND_DATA\n",
        "CGATS.17\nBEGIN_DATA\n1\nEND_DATA\n",
        "CGATS.17\nNUMBER_OF_FIELDS 2\nNUMBER_OF_FIELDS 3\n",
        "CGATS.17\nKEYWORD \"NUMBER_OF_SETS\"\n",
        "CGATS.17\nKEYWORD\n",
        "CGATS.17\nFOO\n",
        "CGATS.17\n123 456\n",
        "CGATS.17\nORIGINATOR\n",
        "CGATS.17\nNUMBER_OF_FIELDS 1\nNUMBER_OF_SETS 1\nBEGIN_DATA_FORMAT\nA\nEND_DATA_FORMAT\nBEGIN_DATA\n@\nEND_DATA\n",
        "CGATS.17\nNUMBER_OF_FIELDS 1\nNUMBER_OF_SETS 1\nBEGIN_DATA_FORMAT\nA\nEND_DATA_FORMAT\nBEGIN_DATA\n1\n",
        "CGATS.17\nNUMBER_OF_FIELDS 1\nNUMBER_OF_SETS 1\nBEGIN_DATA_FORMAT\nA\n",
        "CGATS.17\nNUMBER_OF_FIELDS 1\nNUMBER_OF_SETS 1\nBEGIN_DATA_FORMAT\n1\nEND_DATA_FORMAT\n",
        "SINGLE_WORD_TYPE_LONG\nNUMBER_OF_FIELDS 1\nNUMBER_OF_SETS 1\nBEGIN_DATA_FORMAT\nA\nEND_DATA_FORMAT\nBEGIN_DATA\n1\nEND_DATA\n",
        "ORIGINATOR \"x\"\nNUMBER_OF_FIELDS 1\nNUMBER_OF_SETS 1\nBEGIN_DATA_FORMAT\nA\nEND_DATA_FORMAT\nBEGIN_DATA\n1\nEND_DATA\n",
        "CGATS.17\r\nNUMBER_OF_FIELDS 1\r\nNUMBER_OF_SETS 1\r\nBEGIN_DATA_FORMAT\r\nA\r\nEND_DATA_FORMAT\r\nBEGIN_DATA\r\n1\r\nEND_DATA\r\n",
        "CGATS.17\rNUMBER_OF_FIELDS 1\rNUMBER_OF_SETS 1\rBEGIN_DATA_FORMAT\rA\rEND_DATA_FORMAT\rBEGIN_DATA\r1\rEND_DATA\r",
        "CGATS.17\n$INCLUDE \"nofile.txt\"\n",
        "CGATS.17\nNUMBER_OF_FIELDS 1\nNUMBER_OF_SETS 1\nBEGIN_DATA_FORMAT\nA\nEND_DATA_FORMAT\nBEGIN_DATA\n1\nEND_DATA\nT2\nNUMBER_OF_FIELDS 1\n",
        "CGATS.17\nNUMBER_OF_FIELDS 1\nNUMBER_OF_SETS 1\nBEGIN_DATA_FORMAT\nA\nEND_DATA_FORMAT\nBEGIN_DATA\n1\nEND_DATA\nT2 3\n",
    ];
    for b in bad {
        v.push(b.as_bytes().to_vec());
    }
    // Long identifiers and strings around MAXID and MAXSTR.
    for n in [126usize, 127, 128, 129, 1022, 1023, 1024, 1025] {
        let long = "K".repeat(n);
        v.push(format!("CGATS.17\n{} 1\nORIGINATOR \"{}\"\nNUMBER_OF_FIELDS 1\n", long, long).into_bytes());
        v.push(format!("{}\nNUMBER_OF_FIELDS 1\n", "T".repeat(n.min(120))).into_bytes());
    }
    v
}

#[test]
fn corpus_matches_c() {
    for d in corpus() {
        check(&d);
    }
}

#[test]
fn mutated_corpus_matches_c() {
    // Deterministic xorshift mutations of the corpus: byte flips, deletions, insertions, truncations.
    let mut s: u64 = 0x9E3779B97F4A7C15;
    let mut rnd = move || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        s
    };
    let base = corpus();
    let alphabet: &[u8] = b"\n\r\t \"';,.-+eE0123456789ABxyzXYZ_$#<>/";
    for _ in 0..6000 {
        let mut d = base[(rnd() % base.len() as u64) as usize].clone();
        for _ in 0..(1 + rnd() % 4) {
            if d.is_empty() {
                break;
            }
            let i = (rnd() % d.len() as u64) as usize;
            match rnd() % 5 {
                0 => d[i] = alphabet[(rnd() % alphabet.len() as u64) as usize],
                1 => {
                    d.remove(i);
                }
                2 => d.insert(i, alphabet[(rnd() % alphabet.len() as u64) as usize]),
                3 => d.truncate(i),
                _ => d[i] = rnd() as u8,
            }
        }
        check(&d);
    }
}

#[test]
fn is_my_block_matches_c_exhaustive_short() {
    let alpha: [u8; 8] = [b'a', b' ', b'\t', b'"', b'\n', b'\r', 0x01, 0x80];
    for len in 0..=7usize {
        let total = 8usize.pow(len as u32);
        for code in 0..total {
            let mut b = Vec::new();
            let mut c = code;
            for _ in 0..len {
                b.push(alpha[c % 8]);
                c /= 8;
            }
            // pad to >= 10 bytes with a printable filler, so the scan logic runs
            let mut padded = b.clone();
            while padded.len() < 10 {
                padded.push(b'x');
            }
            for buf in [&b, &padded] {
                if buf.is_empty() {
                    continue;
                }
                // SAFETY: buf is valid for its length.
                let c = unsafe { ref_IsMyBlock(buf.as_ptr(), buf.len() as u32) };
                assert_eq!(is_my_block(buf), c, "{:?}", buf);
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20000))]
    #[test]
    fn is_my_block_matches_c_random(v in proptest::collection::vec(
        prop_oneof![Just(b'a'), Just(b' '), Just(b'\t'), Just(b'"'), Just(b'\n'), Just(b'\r'), Just(1u8), Just(0x80u8), any::<u8>()],
        0..140usize)) {
        // SAFETY: v is valid for its length.
        let c = unsafe { ref_IsMyBlock(v.as_ptr(), v.len() as u32) };
        prop_assert_eq!(is_my_block(&v), c);
    }

    #[test]
    fn random_token_streams_match_c(toks in proptest::collection::vec(prop_oneof![
        Just("NUMBER_OF_FIELDS"), Just("NUMBER_OF_SETS"), Just("BEGIN_DATA"), Just("END_DATA"),
        Just("BEGIN_DATA_FORMAT"), Just("END_DATA_FORMAT"), Just("KEYWORD"), Just("DATA_FORMAT_IDENTIFIER"),
        Just("SAMPLE_ID"), Just("LABEL"), Just("\n"), Just("\n"), Just("\n"), Just(" "), Just("1"), Just("2"),
        Just("3.5"), Just("\"str\""), Just("\"a,b;c,d\""), Just("ID1"), Just("ORIGINATOR"), Just("X_Y"),
        Just("$FOO"), Just("0x10"), Just("-7")], 0..60usize)) {
        let mut s = String::from("CGATS.17\n");
        for t in &toks {
            s.push_str(t);
            if *t != "\n" { s.push(' '); }
        }
        check(s.as_bytes());
    }
}

#[test]
fn embedded_nul_and_short_inputs() {
    check(b"CGATS.17\nNUMBER_OF_FIELDS 1\0NUMBER_OF_SETS 2\n");
    check(b"short");
    check(b"0123456789");
    check(b"CGATS.17");
    check(b"CGATS.17 extra words here\nNUMBER_OF_FIELDS 1\n");
    check(b"\"CGATS.17\nNUMBER_OF_FIELDS 1\n");
    check(&[0x80; 20]);
}
