//! Differential tests for lcms_core::cgats::api (unit cgats-container-api) against the public container API of
//! src/cmscgats.c (cmsIT8Alloc, cmsIT8SetTable, the property setters and getters, sheet type), plus the static
//! AllocateDataFormat and GetDataFormat, reached through c/shim_cgats.c.
//!
//! Random operation sequences run on both implementations. After every operation the return value, the SynError
//! text (captured by the C log handler), `sy`, the table count, the sheet type, the data-format state and every
//! getter over a key/subkey set are compared. Directed cases cover the table limit, NUL truncation, the
//! NUMBER_OF_FIELDS bounds and the edge doubles of `%.10g`. The sign of a NaN is compared modulo the libc
//! difference (`-nan` on glibc, `nan` on macOS).
use core::ffi::{c_char, c_void, CStr};
use std::ffi::CString;
use std::sync::Mutex;

use lcms_core::cgats::types::It8;
use lcms_core::context::Context;
use lcms_diff as _; // links the C reference
use proptest::prelude::*;

extern "C" {
    fn cmsIT8SetTable(h: *mut c_void, n: u32) -> i32;
    fn cmsIT8GetSheetType(h: *mut c_void) -> *const c_char;
    fn cmsIT8SetSheetType(h: *mut c_void, s: *const c_char) -> i32;
    fn cmsIT8SetComment(h: *mut c_void, v: *const c_char) -> i32;
    fn cmsIT8SetPropertyStr(h: *mut c_void, k: *const c_char, v: *const c_char) -> i32;
    fn cmsIT8SetPropertyDbl(h: *mut c_void, k: *const c_char, v: f64) -> i32;
    fn cmsIT8SetPropertyHex(h: *mut c_void, k: *const c_char, v: u32) -> i32;
    fn cmsIT8SetPropertyUncooked(h: *mut c_void, k: *const c_char, v: *const c_char) -> i32;
    fn cmsIT8SetPropertyMulti(h: *mut c_void, k: *const c_char, s: *const c_char, v: *const c_char) -> i32;
    fn cmsIT8GetProperty(h: *mut c_void, k: *const c_char) -> *const c_char;
    fn cmsIT8GetPropertyDbl(h: *mut c_void, k: *const c_char) -> f64;
    fn cmsIT8GetPropertyMulti(h: *mut c_void, k: *const c_char, s: *const c_char) -> *const c_char;

    fn ref_api_new() -> *mut c_void;
    fn ref_api_free(h: *mut c_void);
    fn ref_api_take_err(out: *mut c_char, cap: i32) -> i32;
    fn ref_api_sy(h: *mut c_void) -> i32;
    fn ref_api_ntables(h: *mut c_void) -> i32;
    fn ref_api_alloc_df(h: *mut c_void) -> i32;
    fn ref_api_df_info(h: *mut c_void, n_samples: *mut i32) -> i32;
    fn ref_api_get_df(h: *mut c_void, n: i32) -> *const c_char;
}

/// The C side keeps one global log handler, so the tests that use it run one at a time.
static LOCK: Mutex<()> = Mutex::new(());

const KEYS: [&[u8]; 14] = [
    b"NUMBER_OF_FIELDS",
    b"number_of_fields",
    b"NUMBER_OF_SETS",
    b"ORIGINATOR",
    b"K",
    b"k",
    b"WEIGHTING_FUNCTION",
    b"#",
    b"#x",
    b"",
    b"A B",
    b"H",
    b"T",
    b"D",
];

const SUBS: [Option<&[u8]>; 5] = [None, Some(b"a"), Some(b"A"), Some(b"b"), Some(b"")];

const VALS: [&[u8]; 9] = [b"", b"1.5", b"3", b"abc", b"0x1F", b"1e999", b"-0", b"  4", b"4294967297"];

#[derive(Clone, Debug)]
enum Op {
    SetTable(u32),
    SheetType(Vec<u8>),
    Comment(Vec<u8>),
    Str(Vec<u8>, Vec<u8>),
    Dbl(Vec<u8>, f64),
    Hex(Vec<u8>, u32),
    Uncooked(Vec<u8>, Option<Vec<u8>>),
    Multi(Vec<u8>, Option<Vec<u8>>, Option<Vec<u8>>),
    AllocDf,
    GetDf(i32),
}

fn key_s() -> impl Strategy<Value = Vec<u8>> {
    prop::sample::select(KEYS.iter().map(|k| k.to_vec()).collect::<Vec<_>>())
}

fn sub_s() -> impl Strategy<Value = Option<Vec<u8>>> {
    prop::sample::select(SUBS.iter().map(|s| s.map(|b| b.to_vec())).collect::<Vec<_>>())
}

fn val_s() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        prop::sample::select(VALS.iter().map(|v| v.to_vec()).collect::<Vec<_>>()),
        "[ -~]{0,12}".prop_map(|s| s.into_bytes()),
        "[0-9]{1,6}".prop_map(|s| s.into_bytes()),
    ]
}

fn sheet_s() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof!["[ -~]{0,20}".prop_map(|s| s.into_bytes()), "[a-z]{1020,1030}".prop_map(|s| s.into_bytes()),]
}

fn op_s() -> impl Strategy<Value = Op> {
    prop_oneof![
        3 => prop_oneof![0u32..5, 250u32..=256].prop_map(Op::SetTable),
        1 => sheet_s().prop_map(Op::SheetType),
        2 => val_s().prop_map(Op::Comment),
        4 => (key_s(), val_s()).prop_map(|(k, v)| Op::Str(k, v)),
        3 => (key_s(), any::<f64>()).prop_map(|(k, v)| Op::Dbl(k, v)),
        2 => (key_s(), any::<u32>()).prop_map(|(k, v)| Op::Hex(k, v)),
        3 => (key_s(), prop::option::of(val_s())).prop_map(|(k, v)| Op::Uncooked(k, v)),
        3 => (key_s(), sub_s(), prop::option::of(val_s())).prop_map(|(k, s, v)| Op::Multi(k, s, v)),
        2 => Just(Op::AllocDf),
        1 => (-2i32..40).prop_map(Op::GetDf),
    ]
}

fn cs(b: &[u8]) -> CString {
    CString::new(b).expect("generated strings carry no NUL")
}

fn opt_ptr(c: &Option<CString>) -> *const c_char {
    c.as_ref().map_or(core::ptr::null(), |c| c.as_ptr())
}

fn rust_op(it8: &mut It8, op: &Op) -> i64 {
    match op {
        Op::SetTable(n) => it8.set_table(*n) as i64,
        Op::SheetType(s) => it8.set_sheet_type(s) as i64,
        Op::Comment(v) => it8.set_comment(v) as i64,
        Op::Str(k, v) => it8.set_property_str(k, v) as i64,
        Op::Dbl(k, v) => it8.set_property_dbl(k, *v) as i64,
        Op::Hex(k, v) => it8.set_property_hex(k, *v) as i64,
        Op::Uncooked(k, v) => it8.set_property_uncooked(k, v.as_deref()) as i64,
        Op::Multi(k, s, v) => it8.set_property_multi(k, s.as_deref(), v.as_deref()) as i64,
        Op::AllocDf => it8.allocate_data_format() as i64,
        Op::GetDf(n) => it8.get_data_format(*n).is_some() as i64,
    }
}

fn c_op(h: *mut c_void, op: &Op) -> i64 {
    // SAFETY: `h` is a live handle from ref_api_new, and every string pointer lives across the call.
    unsafe {
        match op {
            Op::SetTable(n) => cmsIT8SetTable(h, *n) as i64,
            Op::SheetType(s) => {
                let s = cs(s);
                cmsIT8SetSheetType(h, s.as_ptr()) as i64
            }
            Op::Comment(v) => {
                let v = cs(v);
                cmsIT8SetComment(h, v.as_ptr()) as i64
            }
            Op::Str(k, v) => {
                let (k, v) = (cs(k), cs(v));
                cmsIT8SetPropertyStr(h, k.as_ptr(), v.as_ptr()) as i64
            }
            Op::Dbl(k, v) => {
                let k = cs(k);
                cmsIT8SetPropertyDbl(h, k.as_ptr(), *v) as i64
            }
            Op::Hex(k, v) => {
                let k = cs(k);
                cmsIT8SetPropertyHex(h, k.as_ptr(), *v) as i64
            }
            Op::Uncooked(k, v) => {
                let k = cs(k);
                let v = v.as_deref().map(cs);
                cmsIT8SetPropertyUncooked(h, k.as_ptr(), opt_ptr(&v)) as i64
            }
            Op::Multi(k, s, v) => {
                let k = cs(k);
                let s = s.as_deref().map(cs);
                let v = v.as_deref().map(cs);
                cmsIT8SetPropertyMulti(h, k.as_ptr(), opt_ptr(&s), opt_ptr(&v)) as i64
            }
            Op::AllocDf => ref_api_alloc_df(h) as i64,
            Op::GetDf(n) => (!ref_api_get_df(h, *n).is_null()) as i64,
        }
    }
}

fn from_c(p: *const c_char) -> Option<Vec<u8>> {
    if p.is_null() {
        None
    } else {
        // SAFETY: non-null results of the C getters are NUL-terminated and valid until the next call on the handle.
        Some(unsafe { CStr::from_ptr(p) }.to_bytes().to_vec())
    }
}

/// NaN sign: glibc prints `-nan` for a NaN with the sign bit set, macOS prints `nan` (see core-cfmt). Both sides
/// are compared modulo that sign, and only for values that begin with `-nan`.
fn nan_norm(v: Option<Vec<u8>>) -> Option<Vec<u8>> {
    v.map(|mut b| {
        if b.starts_with(b"-nan") {
            b.remove(0);
        }
        b
    })
}

fn c_get(h: *mut c_void, key: &[u8]) -> Option<Vec<u8>> {
    let k = cs(key);
    // SAFETY: live handle, NUL-terminated key.
    from_c(unsafe { cmsIT8GetProperty(h, k.as_ptr()) })
}

fn c_get_multi(h: *mut c_void, key: &[u8], sub: Option<&[u8]>) -> Option<Vec<u8>> {
    let k = cs(key);
    let s = sub.map(cs);
    // SAFETY: live handle, NUL-terminated strings that outlive the call.
    from_c(unsafe { cmsIT8GetPropertyMulti(h, k.as_ptr(), opt_ptr(&s)) })
}

fn c_get_dbl(h: *mut c_void, key: &[u8]) -> f64 {
    let k = cs(key);
    // SAFETY: live handle, NUL-terminated key.
    unsafe { cmsIT8GetPropertyDbl(h, k.as_ptr()) }
}

fn c_sheet(h: *mut c_void) -> Vec<u8> {
    // SAFETY: live handle; the sheet type is a NUL-terminated string owned by the handle.
    from_c(unsafe { cmsIT8GetSheetType(h) }).unwrap_or_default()
}

fn c_take_err(h: *mut c_void) -> Vec<u8> {
    let _ = h;
    let mut buf = vec![0u8; 2048];
    // SAFETY: buf has room for the cap bytes, and the C side writes a NUL terminator inside them.
    unsafe {
        ref_api_take_err(buf.as_mut_ptr() as *mut c_char, buf.len() as i32);
        CStr::from_ptr(buf.as_ptr() as *const c_char).to_bytes().to_vec()
    }
}

struct Handle(*mut c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle came from ref_api_new and is freed exactly once.
        unsafe { ref_api_free(self.0) }
    }
}

fn check(h: *mut c_void, it8: &It8, keys: &[Vec<u8>], at: &str) {
    // SAFETY: live handle; all calls only read it.
    unsafe {
        assert_eq!(it8.sy as i32, ref_api_sy(h), "sy {at}");
        assert_eq!(it8.tables.len() as i32, ref_api_ntables(h), "tables {at}");
    }
    assert_eq!(it8.get_sheet_type(), c_sheet(h).as_slice(), "sheet type {at}");

    let mut n_samples = 0i32;
    // SAFETY: live handle, n_samples is a valid out pointer.
    let allocated = unsafe { ref_api_df_info(h, &mut n_samples) } != 0;
    let t = &it8.tables[it8.n_table as usize];
    assert_eq!(t.data_format.is_some(), allocated, "data format {at}");
    assert_eq!(t.n_samples, n_samples, "n_samples {at}");

    for n in -2..40 {
        // SAFETY: live handle, the shim only reads the table.
        let c_null = unsafe { ref_api_get_df(h, n) }.is_null();
        assert!(c_null, "C has no labels set through the API ({n}) {at}");
        assert_eq!(it8.get_data_format(n), None, "label {n} {at}");
    }

    for k in keys {
        assert_eq!(
            nan_norm(it8.get_property(k).map(|v| v.to_vec())),
            nan_norm(c_get(h, k)),
            "get {k:?} {at}"
        );
        let (rd, cd) = (it8.get_property_dbl(k), c_get_dbl(h, k));
        if rd.to_bits() != cd.to_bits() {
            // Only the NaN text of a sign difference may change the sign of the parsed zero.
            let nanish = nan_norm(it8.get_property(k).map(|v| v.to_vec())).is_some_and(|v| v == b"nan");
            assert!(nanish && rd == 0.0 && cd == 0.0, "dbl {k:?} {at}: {rd:?} vs {cd:?}");
        }
        for s in SUBS {
            assert_eq!(
                nan_norm(it8.get_property_multi(k, s).map(|v| v.to_vec())),
                nan_norm(c_get_multi(h, k, s)),
                "multi {k:?} {s:?} {at}"
            );
        }
    }
}

fn collect_keys(ops: &[Op]) -> Vec<Vec<u8>> {
    let mut keys: Vec<Vec<u8>> = KEYS.iter().map(|k| k.to_vec()).collect();
    for op in ops {
        let key = match op {
            Op::Str(k, _) | Op::Dbl(k, _) | Op::Hex(k, _) | Op::Uncooked(k, _) | Op::Multi(k, _, _) => {
                Some(k)
            }
            _ => None,
        };
        if let Some(k) = key {
            if !keys.contains(k) {
                keys.push(k.clone());
            }
        }
    }
    keys
}

fn run(ops: &[Op]) {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the shim returns a fresh handle; Handle frees it on every exit path.
    let h = Handle(unsafe { ref_api_new() });
    let mut it8 = It8::new(&Context::new());
    let keys = collect_keys(ops);
    check(h.0, &it8, &keys, "initial");
    for (i, op) in ops.iter().enumerate() {
        let at = format!("after op {i} {op:?}");
        it8.last_error = None;
        let r_rust = rust_op(&mut it8, op);
        let r_c = c_op(h.0, op);
        assert_eq!(r_rust, r_c, "return {at}");
        let err_r: Vec<u8> = it8.last_error.as_ref().map(|e| e.msg.as_bytes().to_vec()).unwrap_or_default();
        assert_eq!(err_r, c_take_err(h.0), "SynError text {at}");
        check(h.0, &it8, &keys, &at);
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 30000, ..ProptestConfig::default() })]

    #[test]
    fn random_operation_sequences_match_c(ops in prop::collection::vec(op_s(), 1..40)) {
        run(&ops);
    }
}

#[test]
fn table_sequence_and_limit_match_c() {
    let ops: Vec<Op> = (0..=260u32)
        .map(Op::SetTable)
        .chain([Op::SetTable(0), Op::SetTable(253), Op::SetTable(254)])
        .collect();
    run(&ops);
}

#[test]
fn nul_truncation_matches_c() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let h = Handle(unsafe { ref_api_new() });
    let mut it8 = It8::new(&Context::new());
    let raw = b"ab\0cd\0";
    // SAFETY: raw is NUL-terminated and lives across the calls.
    unsafe {
        assert_eq!(cmsIT8SetSheetType(h.0, raw.as_ptr() as *const c_char), 1);
        assert_eq!(
            cmsIT8SetPropertyStr(h.0, raw.as_ptr() as *const c_char, raw.as_ptr() as *const c_char),
            1
        );
    }
    assert!(it8.set_sheet_type(b"ab\0cd"));
    assert!(it8.set_property_str(b"ab\0cd", b"ab\0cd"));
    assert_eq!(it8.get_sheet_type(), c_sheet(h.0).as_slice());
    assert_eq!(nan_norm(it8.get_property(b"ab").map(|v| v.to_vec())), nan_norm(c_get(h.0, b"ab")));
    let keys = vec![b"ab".to_vec()];
    check(h.0, &it8, &keys, "nul");
}

#[test]
fn number_of_fields_bounds_match_c() {
    for v in ["0", "3", "32766", "32767", "-1", "abc", "4294967297", "+5", " 7", "7abc", "2147483647"] {
        let val = v.as_bytes().to_vec();
        run(&[
            Op::Uncooked(b"NUMBER_OF_FIELDS".to_vec(), Some(val.clone())),
            Op::AllocDf,
            Op::GetDf(0),
            Op::GetDf(3),
            Op::Uncooked(b"NUMBER_OF_FIELDS".to_vec(), Some(b"9".to_vec())),
            Op::AllocDf,
        ]);
    }
}

#[test]
fn edge_doubles_match_c() {
    let vals = [
        0.0,
        -0.0,
        1.5,
        0.1,
        1e-4,
        1e-5,
        1e10,
        1e15,
        123456789012.0,
        9999999999.5,
        1e-300,
        5e-324,
        f64::MAX,
        f64::MIN_POSITIVE,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
        -f64::NAN,
    ];
    let ops: Vec<Op> = vals.iter().map(|&v| Op::Dbl(b"D".to_vec(), v)).collect();
    run(&ops);
}
