//! Differential tests for lcms_core::cgats::write (unit cgats-writer) against the public serializer of
//! src/cmscgats.c: `cmsIT8SaveToMem` (count pass, and buffers of several sizes around the needed size) and
//! `cmsIT8SaveToFile` (the bytes the file holds, including the partial file of a failed save).
//!
//! Random header, DATA_FORMAT and DATA operations run on both sides through the public setters. The return values
//! are compared after every operation. Then the saves are compared byte for byte, with the return values and the
//! buffer contents. Values include spaces, tabs, quotes, newlines, empty strings and strings long enough to hit the
//! 4094-byte `Writef` cut. Comment keys always get a value, because C dereferences a NULL comment value
//! (DIVERGENCE(cgats-writer)).
//!
//! No C shim is needed: every function under test is exported from src/cmscgats.c.

use core::ffi::{c_char, c_void, CStr};
use std::ffi::CString;
use std::sync::Mutex;

use lcms_core::cgats::types::It8;
use lcms_core::context::Context;
use lcms_diff as _; // links the C reference
use proptest::prelude::*;

extern "C" {
    fn cmsIT8SetTable(h: *mut c_void, n: u32) -> i32;
    fn cmsIT8SetSheetType(h: *mut c_void, s: *const c_char) -> i32;
    fn cmsIT8SetComment(h: *mut c_void, s: *const c_char) -> i32;
    fn cmsIT8SetPropertyStr(h: *mut c_void, k: *const c_char, v: *const c_char) -> i32;
    fn cmsIT8SetPropertyDbl(h: *mut c_void, k: *const c_char, v: f64) -> i32;
    fn cmsIT8SetPropertyHex(h: *mut c_void, k: *const c_char, v: u32) -> i32;
    fn cmsIT8SetPropertyUncooked(h: *mut c_void, k: *const c_char, v: *const c_char) -> i32;
    fn cmsIT8SetPropertyMulti(h: *mut c_void, k: *const c_char, s: *const c_char, v: *const c_char) -> i32;
    fn cmsIT8DefineDblFormat(h: *mut c_void, f: *const c_char);
    fn cmsIT8SetDataFormat(h: *mut c_void, n: i32, s: *const c_char) -> i32;
    fn cmsIT8SetDataRowCol(h: *mut c_void, row: i32, col: i32, v: *const c_char) -> i32;
    fn cmsIT8SetDataRowColDbl(h: *mut c_void, row: i32, col: i32, v: f64) -> i32;
    fn cmsIT8SaveToMem(h: *mut c_void, mem: *mut c_void, needed: *mut u32) -> i32;
    fn cmsIT8SaveToFile(h: *mut c_void, path: *const c_char) -> i32;

    fn ref_api_new() -> *mut c_void;
    fn ref_api_free(h: *mut c_void);
}

/// The C side keeps one global log handler and one handle per test, so the tests run one at a time.
static LOCK: Mutex<()> = Mutex::new(());

const NF_VALUES: [&[u8]; 6] = [b"1", b"2", b"3", b"4", b"-1", b"abc"];
const KEYS: [&[u8]; 6] = [b"K", b"k", b"WEIGHTING_FUNCTION", b"A B", b"ORIGINATOR", b"CUSTOM"];
/// Keys of comment entries. They always get a value (see the module note).
const COMMENT_KEYS: [&[u8]; 2] = [b"#c", b"#"];
const SUBS: [&[u8]; 5] = [b"a", b"A", b"b,c", b" x ", b""];
const VALS: [&[u8]; 12] = [
    b"",
    b"1",
    b"abc",
    b"a b",
    b"x\ty",
    b"q\"q",
    b"-7",
    b"0x1F",
    b"2147483647",
    b"-2147483647",
    b"a\nb",
    b" lead",
];
const SHEETS: [&[u8]; 4] = [b"CGATS.17", b"CGATS", b"", b"A B"];
const LABELS: [&[u8]; 5] = [b"SAMPLE_ID", b"RGB_R", b"", b"a b", b"x"];
const CELLS: [&[u8]; 8] = [b"", b"1.5", b"abc", b"a b", b"P1", b"42", b"x\ty", b"q\"q"];
// Formatters with a conversion only. A formatter with no conversion ("abc") prints its literal text in C, but
// `It8::format_double` (cgats-container-api) falls back to `%.10g`. That is an open issue for that unit, so it is
// left out here.
const FORMATS: [&[u8]; 6] = [b"%.10g", b"%.3f", b"%e", b"%g", b"%08.2f", b"%+.0f"];
const DOUBLES: [f64; 10] = [0.0, -0.0, 1.5, 1e-5, 1e21, 1.0 / 3.0, 2.5, -1e300, 123456789.125, 5e-324];

#[derive(Clone, Debug)]
enum WOp {
    NewTable { n: u32, f: Option<Vec<u8>>, s: Option<Vec<u8>> },
    SheetType(Vec<u8>),
    Comment(Vec<u8>),
    SetStr(Vec<u8>, Vec<u8>),
    SetUnc(Vec<u8>, Option<Vec<u8>>),
    SetHex(Vec<u8>, u32),
    SetDbl(Vec<u8>, f64),
    SetMulti(Vec<u8>, Option<Vec<u8>>, Option<Vec<u8>>),
    DefineFmt(Option<Vec<u8>>),
    SetDf { n: i32, label: Option<Vec<u8>> },
    SetCell { row: i32, col: i32, val: Option<Vec<u8>> },
    SetCellDbl { row: i32, col: i32, v: f64 },
}

fn bytes_of(v: &'static [&'static [u8]]) -> impl Strategy<Value = Vec<u8>> {
    prop::sample::select(v.iter().map(|b| b.to_vec()).collect::<Vec<_>>())
}

fn opt_bytes(v: &'static [&'static [u8]]) -> impl Strategy<Value = Option<Vec<u8>>> {
    prop::option::weighted(0.85, bytes_of(v))
}

/// Long values, so that the `Writef` cut is exercised now and then.
fn long_or(v: &'static [&'static [u8]]) -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        19 => bytes_of(v),
        1 => (4080usize..4120).prop_map(|n| vec![b'z'; n]),
        1 => Just(vec![b'w'; 5000]),
    ]
}

fn dbl() -> impl Strategy<Value = f64> {
    prop::sample::select(DOUBLES.to_vec())
}

fn op_s() -> impl Strategy<Value = WOp> {
    prop_oneof![
        2 => (0u32..3, opt_bytes(&NF_VALUES), opt_bytes(&NF_VALUES))
            .prop_map(|(n, f, s)| WOp::NewTable { n, f, s }),
        1 => bytes_of(&SHEETS).prop_map(WOp::SheetType),
        1 => prop_oneof![bytes_of(&VALS), Just(b"x\n".to_vec()), Just(vec![b'L'; 1500])].prop_map(WOp::Comment),
        2 => (prop_oneof![bytes_of(&KEYS), bytes_of(&COMMENT_KEYS)], long_or(&VALS))
            .prop_map(|(k, v)| WOp::SetStr(k, v)),
        3 => (bytes_of(&KEYS), opt_bytes(&VALS)).prop_map(|(k, v)| WOp::SetUnc(k, v)),
        1 => (bytes_of(&COMMENT_KEYS), long_or(&VALS)).prop_map(|(k, v)| WOp::SetUnc(k, Some(v))),
        1 => (bytes_of(&KEYS), prop::sample::select(vec![0u32, 1, 255, 0x7fff_ffff, 0x8000_0000, u32::MAX]))
            .prop_map(|(k, v)| WOp::SetHex(k, v)),
        1 => (bytes_of(&KEYS), dbl()).prop_map(|(k, v)| WOp::SetDbl(k, v)),
        2 => (bytes_of(&KEYS), opt_bytes(&SUBS), opt_bytes(&VALS)).prop_map(|(k, s, v)| WOp::SetMulti(k, s, v)),
        1 => prop::option::of(prop::sample::select(FORMATS.to_vec()))
            .prop_map(|f| WOp::DefineFmt(f.map(|f| f.to_vec()))),
        3 => (0i32..4, prop::option::of(bytes_of(&LABELS))).prop_map(|(n, label)| WOp::SetDf { n, label }),
        4 => (0i32..3, 0i32..4, opt_bytes(&CELLS)).prop_map(|(row, col, val)| WOp::SetCell { row, col, val }),
        2 => (0i32..3, 0i32..4, dbl()).prop_map(|(row, col, v)| WOp::SetCellDbl { row, col, v }),
    ]
}

fn cs(b: &[u8]) -> CString {
    CString::new(b).expect("generated strings carry no NUL")
}

fn opt_ptr(c: &Option<CString>) -> *const c_char {
    c.as_ref().map_or(core::ptr::null(), |c| c.as_ptr())
}

/// The Rust side of an operation. Returns the values C returns, in the same order.
fn rust_apply(it8: &mut It8, op: &WOp) -> Vec<i64> {
    match op {
        WOp::NewTable { n, f, s } => {
            let r = it8.set_table(*n) as i64;
            let a = it8.set_property_uncooked(b"NUMBER_OF_FIELDS", f.as_deref()) as i64;
            let b = it8.set_property_uncooked(b"NUMBER_OF_SETS", s.as_deref()) as i64;
            vec![r, a, b]
        }
        WOp::SheetType(s) => vec![it8.set_sheet_type(s) as i64],
        WOp::Comment(v) => vec![it8.set_comment(v) as i64],
        WOp::SetStr(k, v) => vec![it8.set_property_str(k, v) as i64],
        WOp::SetUnc(k, v) => vec![it8.set_property_uncooked(k, v.as_deref()) as i64],
        WOp::SetHex(k, v) => vec![it8.set_property_hex(k, *v) as i64],
        WOp::SetDbl(k, v) => vec![it8.set_property_dbl(k, *v) as i64],
        WOp::SetMulti(k, s, v) => vec![it8.set_property_multi(k, s.as_deref(), v.as_deref()) as i64],
        WOp::DefineFmt(f) => {
            it8.define_dbl_format(f.as_deref());
            vec![]
        }
        WOp::SetDf { n, label } => vec![it8.set_data_format(*n, label.as_deref()) as i64],
        WOp::SetCell { row, col, val } => vec![it8.set_data_row_col(*row, *col, val.as_deref()) as i64],
        WOp::SetCellDbl { row, col, v } => vec![it8.set_data_row_col_dbl(*row, *col, *v) as i64],
    }
}

/// The C side of an operation, through the public setters.
fn c_apply(h: *mut c_void, op: &WOp) -> Vec<i64> {
    // SAFETY: `h` is a live handle from ref_api_new. Every string pointer lives across its call.
    unsafe {
        match op {
            WOp::NewTable { n, f, s } => {
                let r = cmsIT8SetTable(h, *n) as i64;
                let (f, s) = (f.as_deref().map(cs), s.as_deref().map(cs));
                let k1 = cs(b"NUMBER_OF_FIELDS");
                let k2 = cs(b"NUMBER_OF_SETS");
                let a = cmsIT8SetPropertyUncooked(h, k1.as_ptr(), opt_ptr(&f)) as i64;
                let b = cmsIT8SetPropertyUncooked(h, k2.as_ptr(), opt_ptr(&s)) as i64;
                vec![r, a, b]
            }
            WOp::SheetType(s) => {
                let s = cs(s);
                vec![cmsIT8SetSheetType(h, s.as_ptr()) as i64]
            }
            WOp::Comment(v) => {
                let v = cs(v);
                vec![cmsIT8SetComment(h, v.as_ptr()) as i64]
            }
            WOp::SetStr(k, v) => {
                let (k, v) = (cs(k), cs(v));
                vec![cmsIT8SetPropertyStr(h, k.as_ptr(), v.as_ptr()) as i64]
            }
            WOp::SetUnc(k, v) => {
                let (k, v) = (cs(k), v.as_deref().map(cs));
                vec![cmsIT8SetPropertyUncooked(h, k.as_ptr(), opt_ptr(&v)) as i64]
            }
            WOp::SetHex(k, v) => {
                let k = cs(k);
                vec![cmsIT8SetPropertyHex(h, k.as_ptr(), *v) as i64]
            }
            WOp::SetDbl(k, v) => {
                let k = cs(k);
                vec![cmsIT8SetPropertyDbl(h, k.as_ptr(), *v) as i64]
            }
            WOp::SetMulti(k, s, v) => {
                let (k, s, v) = (cs(k), s.as_deref().map(cs), v.as_deref().map(cs));
                vec![cmsIT8SetPropertyMulti(h, k.as_ptr(), opt_ptr(&s), opt_ptr(&v)) as i64]
            }
            WOp::DefineFmt(f) => {
                let f = f.as_deref().map(cs);
                cmsIT8DefineDblFormat(h, opt_ptr(&f));
                vec![]
            }
            WOp::SetDf { n, label } => {
                let l = label.as_deref().map(cs);
                vec![cmsIT8SetDataFormat(h, *n, opt_ptr(&l)) as i64]
            }
            WOp::SetCell { row, col, val } => {
                let v = val.as_deref().map(cs);
                vec![cmsIT8SetDataRowCol(h, *row, *col, opt_ptr(&v)) as i64]
            }
            WOp::SetCellDbl { row, col, v } => vec![cmsIT8SetDataRowColDbl(h, *row, *col, *v) as i64],
        }
    }
}

/// Runs the operations on both sides, then compares every save: the count pass, buffers around the needed size,
/// and the file bytes with the save result.
fn check(ops: &[WOp]) -> Result<(), TestCaseError> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut it8 = It8::new(&Context::new());
    // SAFETY: ref_api_new returns a fresh handle, released once below.
    let h = unsafe { ref_api_new() };

    for op in ops {
        let r = rust_apply(&mut it8, op);
        let c = c_apply(h, op);
        prop_assert_eq!(&r, &c, "return values after {:?}", op);
    }

    // Count pass: C with a NULL buffer, Rust with no buffer.
    let mut needed_c: u32 = 0;
    // SAFETY: a NULL MemPtr counts only, and `needed_c` is a valid out pointer.
    let ok = unsafe { cmsIT8SaveToMem(h, core::ptr::null_mut(), &mut needed_c) };
    prop_assert_eq!(ok, 1);
    let needed_r = it8.save_to_mem(None, 0);
    prop_assert_eq!(needed_r, needed_c);
    // An empty buffer with a zero size is also a count pass.
    let mut empty: [u8; 0] = [];
    prop_assert_eq!(it8.save_to_mem(Some(&mut empty), 0), needed_c);

    // Buffers of several sizes. The C caller passes the buffer size in BytesNeeded, as C requires.
    let needed = needed_c as usize;
    let sizes = [1usize, needed.saturating_sub(1).max(1), needed, needed + 1, needed + 7];
    for k in sizes {
        let mut buf_c = vec![0xEEu8; k];
        let mut io = k as u32;
        // SAFETY: buf_c holds k bytes and io == k, so C writes at most k bytes (its Max is k - 1).
        let ok = unsafe { cmsIT8SaveToMem(h, buf_c.as_mut_ptr() as *mut c_void, &mut io) };
        prop_assert_eq!(ok, 1);

        let mut buf_r = vec![0xEEu8; k];
        let ret = it8.save_to_mem(Some(&mut buf_r), k as u32);
        prop_assert_eq!(ret, io, "BytesNeeded for buffer {}", k);
        prop_assert_eq!(&buf_r, &buf_c, "buffer contents for size {}", k);
    }

    // The file: C writes through fopen("wt"), and the file holds what C wrote, even after a failed save.
    let path = format!("{}/cgats_writer_diff.it8", env!("CARGO_TARGET_TMPDIR"));
    let cpath = cs(path.as_bytes());
    let _ = std::fs::remove_file(&path);
    // SAFETY: cpath is NUL-terminated and lives across the call.
    let ok_c = unsafe { cmsIT8SaveToFile(h, cpath.as_ptr()) };
    let file_c = std::fs::read(&path).unwrap_or_default();
    let (bytes_r, ok_r) = it8.save_to_vec_partial();
    prop_assert_eq!(ok_r, ok_c != 0, "save result");
    prop_assert_eq!(&bytes_r, &file_c, "file bytes");
    prop_assert_eq!(it8.save_to_vec().is_ok(), ok_c != 0);

    // SAFETY: h came from ref_api_new and is freed exactly once.
    unsafe { ref_api_free(h) };
    let _ = CStr::from_bytes_with_nul(b"\0");
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1500))]

    /// Random operation sequences on both sides, then every save compared byte for byte.
    #[test]
    fn random_saves_match_c(ops in prop::collection::vec(op_s(), 0..30)) {
        check(&ops)?;
    }
}

/// Fixed cases: the comment layout, the hex clamp, the 4094-byte cut, the NULL cell, and a table with no DATA.
#[test]
fn fixed_cases_match_c() {
    let long = vec![b'x'; 5000];
    let cases: Vec<Vec<WOp>> = vec![
        vec![],
        vec![WOp::Comment(b"a\nb".to_vec()), WOp::SetHex(b"H".to_vec(), u32::MAX)],
        vec![
            WOp::SetUnc(b"A".to_vec(), Some(b"-1".to_vec())),
            WOp::SetUnc(b"B".to_vec(), Some(b"2147483647".to_vec())),
            WOp::SetUnc(b"C".to_vec(), Some(b"-2147483647".to_vec())),
            WOp::SetUnc(b"L".to_vec(), Some(long.clone())),
            WOp::SetStr(b"S".to_vec(), long),
        ],
        vec![
            WOp::NewTable { n: 0, f: Some(b"2".to_vec()), s: Some(b"1".to_vec()) },
            WOp::SetDf { n: 0, label: Some(b"SAMPLE_ID".to_vec()) },
            WOp::SetDf { n: 1, label: None },
            WOp::SetCell { row: 0, col: 0, val: Some(b"P 1".to_vec()) },
            WOp::SetCellDbl { row: 0, col: 1, v: 1.0 / 3.0 },
        ],
        vec![
            WOp::NewTable { n: 0, f: Some(b"2".to_vec()), s: Some(b"1".to_vec()) },
            WOp::SetMulti(b"WEIGHTING_FUNCTION".to_vec(), None, Some(b"x".to_vec())),
            WOp::SetMulti(b"WEIGHTING_FUNCTION".to_vec(), Some(b"a".to_vec()), Some(b"b,c".to_vec())),
            WOp::NewTable { n: 1, f: Some(b"1".to_vec()), s: Some(b"1".to_vec()) },
            WOp::SetDbl(b"D".to_vec(), 5e-324),
        ],
    ];
    for ops in &cases {
        check(ops).unwrap_or_else(|e| panic!("{ops:?}: {e}"));
    }
}
