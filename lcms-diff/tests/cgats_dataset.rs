//! Differential tests for lcms_core::cgats::data (unit cgats-dataset) against the public cmsIT8* dataset API of
//! src/cmscgats.c (DATA_FORMAT, DATA cells by row/col and by name, the LABEL table selection, the enumerations,
//! DefineDblFormat) plus the static satob, reached through c/shim_cgats.c.
//!
//! Random operation sequences run on both implementations. After every operation the return value, the SynError
//! text, `sy`, the table state, every cell of a small grid, the data-format labels and the property keys are compared.
//! NUMBER_OF_FIELDS and NUMBER_OF_SETS are set first, so the grid sizes stay consistent. The C library is not allowed to
//! read past its grid this way (DIVERGENCE(cgats-dataset)).
//!
//! The by-name setters on a table with no grid run CookPointers, which is owned by cgats-parser. The sequences
//! skip those calls on both sides, and the ignored test below covers them once that unit lands.
use core::ffi::{c_char, c_void, CStr};
use std::ffi::CString;
use std::sync::Mutex;

use lcms_core::cgats::data::satob;
use lcms_core::cgats::types::It8;
use lcms_core::context::Context;
use lcms_diff as _; // links the C reference
use proptest::prelude::*;

extern "C" {
    fn cmsIT8SetTable(h: *mut c_void, n: u32) -> i32;
    fn cmsIT8SetPropertyUncooked(h: *mut c_void, k: *const c_char, v: *const c_char) -> i32;
    fn cmsIT8SetPropertyMulti(h: *mut c_void, k: *const c_char, s: *const c_char, v: *const c_char) -> i32;
    fn cmsIT8SetDataFormat(h: *mut c_void, n: i32, s: *const c_char) -> i32;
    fn cmsIT8GetDataRowCol(h: *mut c_void, row: i32, col: i32) -> *const c_char;
    fn cmsIT8SetDataRowCol(h: *mut c_void, row: i32, col: i32, v: *const c_char) -> i32;
    fn cmsIT8SetDataRowColDbl(h: *mut c_void, row: i32, col: i32, v: f64) -> i32;
    fn cmsIT8GetDataRowColDbl(h: *mut c_void, row: i32, col: i32) -> f64;
    fn cmsIT8GetData(h: *mut c_void, p: *const c_char, s: *const c_char) -> *const c_char;
    fn cmsIT8GetDataDbl(h: *mut c_void, p: *const c_char, s: *const c_char) -> f64;
    fn cmsIT8SetData(h: *mut c_void, p: *const c_char, s: *const c_char, v: *const c_char) -> i32;
    fn cmsIT8SetDataDbl(h: *mut c_void, p: *const c_char, s: *const c_char, v: f64) -> i32;
    fn cmsIT8GetPatchName(h: *mut c_void, n: i32, buf: *mut c_char) -> *const c_char;
    fn cmsIT8GetPatchByName(h: *mut c_void, p: *const c_char) -> i32;
    fn cmsIT8TableCount(h: *mut c_void) -> u32;
    fn cmsIT8SetTableByLabel(
        h: *mut c_void,
        set: *const c_char,
        field: *const c_char,
        ty: *const c_char,
    ) -> i32;
    fn cmsIT8SetIndexColumn(h: *mut c_void, s: *const c_char) -> i32;
    fn cmsIT8DefineDblFormat(h: *mut c_void, f: *const c_char);
    fn cmsIT8FindDataFormat(h: *mut c_void, s: *const c_char) -> i32;

    fn ref_api_new() -> *mut c_void;
    fn ref_api_free(h: *mut c_void);
    fn ref_api_take_err(out: *mut c_char, cap: i32) -> i32;
    fn ref_api_sy(h: *mut c_void) -> i32;
    fn ref_satob(v: *const c_char) -> *const c_char;
    fn ref_enum_df(h: *mut c_void, out: *mut *const c_char, cap: i32, present: *mut i32) -> i32;
    fn ref_enum_props(h: *mut c_void, out: *mut *const c_char, cap: i32) -> i32;
    fn ref_enum_multi(h: *mut c_void, prop: *const c_char, out: *mut *const c_char, cap: i32) -> i32;
    fn ref_ds_info(h: *mut c_void, v: *mut i32);
}

/// The C side keeps one global log handler, so the tests that use it run one at a time.
static LOCK: Mutex<()> = Mutex::new(());

const CAP: usize = 64;

const NF_VALUES: [&[u8]; 8] = [b"0", b"1", b"2", b"3", b"4", b"-1", b"abc", b"2.5"];
const KEYS: [&[u8]; 5] = [b"K", b"k", b"WEIGHTING_FUNCTION", b"A B", b"ORIGINATOR"];
const SUBS: [&[u8]; 4] = [b"a", b"A", b"b", b""];
const LABELS: [&[u8]; 7] = [b"SAMPLE_ID", b"LABEL", b"rgb", b"", b"x y", b"Lab_L", b"sample_id"];
const PATCHES: [&[u8]; 5] = [b"P1", b"p1", b"P2", b"", b"X"];
const CELLS: [&[u8]; 6] = [b"", b"1.5", b"abc", b"a b", b"P1", b"42"];
const FORMATS: [&[u8]; 13] = [
    b"%.10g", b"%g", b"%.3f", b"%e", b"%10.4lf", b"%+.0f", b"%#g", b"%08.2f", b"abc", b"%%", b"x%.2fy",
    b"%.0f", b"%5.1E",
];
const DOUBLES: [f64; 11] = [0.0, -0.0, 1.5, 1e-5, 1e21, 1.0 / 3.0, 2.5, 0.5, -1e300, f64::INFINITY, f64::NAN];

/// Result of one operation, compared between the two sides.
#[derive(Clone, Debug, PartialEq)]
enum Out {
    Ints(Vec<i64>),
    Bytes(Option<Vec<u8>>),
    Dbl(u64),
    Strs(Vec<Option<Vec<u8>>>),
}

#[derive(Clone, Debug)]
enum Op {
    /// Selects table `n`, then sets NUMBER_OF_FIELDS and NUMBER_OF_SETS on it.
    NewTable {
        n: u32,
        f: Option<Vec<u8>>,
        s: Option<Vec<u8>>,
    },
    SetProp {
        key: Vec<u8>,
        val: Option<Vec<u8>>,
    },
    SetPropMulti {
        key: Vec<u8>,
        sub: Option<Vec<u8>>,
        val: Option<Vec<u8>>,
    },
    SetDf {
        n: i32,
        label: Option<Vec<u8>>,
    },
    SetCell {
        row: i32,
        col: i32,
        val: Option<Vec<u8>>,
    },
    SetCellDbl {
        row: i32,
        col: i32,
        v: f64,
    },
    SetByName {
        patch: Vec<u8>,
        sample: Vec<u8>,
        val: Option<Vec<u8>>,
    },
    SetDblByName {
        patch: Vec<u8>,
        sample: Vec<u8>,
        v: f64,
    },
    GetByName {
        patch: Vec<u8>,
        sample: Vec<u8>,
    },
    GetDblByName {
        patch: Vec<u8>,
        sample: Vec<u8>,
    },
    SetIndex(Vec<u8>),
    FindDf(Vec<u8>),
    PatchByName(Vec<u8>),
    PatchName(i32),
    EnumMulti(Vec<u8>),
    DefineFmt(Option<Vec<u8>>),
    GetRowColDbl {
        row: i32,
        col: i32,
    },
    TableCount,
}

fn opt_bytes(v: &'static [&'static [u8]]) -> impl Strategy<Value = Option<Vec<u8>>> {
    prop::option::weighted(0.9, prop::sample::select(v.iter().map(|b| b.to_vec()).collect::<Vec<_>>()))
}

fn bytes_of(v: &'static [&'static [u8]]) -> impl Strategy<Value = Vec<u8>> {
    prop::sample::select(v.iter().map(|b| b.to_vec()).collect::<Vec<_>>())
}

fn dbl() -> impl Strategy<Value = f64> {
    prop_oneof![prop::sample::select(DOUBLES.to_vec()), any::<f64>()]
}

fn op_s() -> impl Strategy<Value = Op> {
    prop_oneof![
        1 => (0u32..3, opt_bytes(&NF_VALUES), opt_bytes(&NF_VALUES))
            .prop_map(|(n, f, s)| Op::NewTable { n, f, s }),
        2 => (bytes_of(&KEYS), opt_bytes(&CELLS)).prop_map(|(key, val)| Op::SetProp { key, val }),
        2 => (bytes_of(&KEYS), prop::option::of(bytes_of(&SUBS)), opt_bytes(&CELLS))
            .prop_map(|(key, sub, val)| Op::SetPropMulti { key, sub, val }),
        // C asserts n >= 0 in cmsIT8SetDataFormat (abort), so the differential ops use n >= 0 only.
        3 => (0i32..6, prop::option::of(bytes_of(&LABELS)))
            .prop_map(|(n, label)| Op::SetDf { n, label: label.map(|l| l.to_vec()) }),
        4 => (-1i32..5, -1i32..6, opt_bytes(&CELLS)).prop_map(|(row, col, val)| Op::SetCell { row, col, val }),
        3 => (-1i32..5, -1i32..6, dbl()).prop_map(|(row, col, v)| Op::SetCellDbl { row, col, v }),
        3 => (bytes_of(&PATCHES), bytes_of(&LABELS), opt_bytes(&CELLS))
            .prop_map(|(patch, sample, val)| Op::SetByName { patch, sample, val }),
        2 => (bytes_of(&PATCHES), bytes_of(&LABELS), dbl())
            .prop_map(|(patch, sample, v)| Op::SetDblByName { patch, sample, v }),
        2 => (bytes_of(&PATCHES), bytes_of(&LABELS)).prop_map(|(patch, sample)| Op::GetByName { patch, sample }),
        1 => (bytes_of(&PATCHES), bytes_of(&LABELS)).prop_map(|(patch, sample)| Op::GetDblByName { patch, sample }),
        1 => bytes_of(&LABELS).prop_map(Op::SetIndex),
        1 => bytes_of(&LABELS).prop_map(Op::FindDf),
        1 => bytes_of(&PATCHES).prop_map(Op::PatchByName),
        1 => (-1i32..5).prop_map(Op::PatchName),
        1 => bytes_of(&KEYS).prop_map(Op::EnumMulti),
        1 => prop::option::of(prop::sample::select(FORMATS.to_vec()))
            .prop_map(|f| Op::DefineFmt(f.map(|f| f.to_vec()))),
        1 => (-1i32..5, -1i32..6).prop_map(|(row, col)| Op::GetRowColDbl { row, col }),
        1 => Just(Op::TableCount),
    ]
}

fn cs(b: &[u8]) -> CString {
    CString::new(b).expect("generated strings carry no NUL")
}

fn opt_ptr(c: &Option<CString>) -> *const c_char {
    c.as_ref().map_or(core::ptr::null(), |c| c.as_ptr())
}

fn from_c(p: *const c_char) -> Option<Vec<u8>> {
    if p.is_null() {
        None
    } else {
        // SAFETY: non-null results of the C getters are NUL-terminated and valid until the next call on the handle.
        Some(unsafe { CStr::from_ptr(p) }.to_bytes().to_vec())
    }
}

/// NaN text is libc-dependent: glibc prints `+nan` for `%+f` and `-nan` for a NaN with the sign bit set, and the macOS
/// reference prints `nan` in both cases (see core-cfmt). A value whose text holds `nan` is therefore compared with its
/// signs and padding removed, and case folded. Other values are compared as they are.
fn nan_norm(v: Option<Vec<u8>>) -> Option<Vec<u8>> {
    v.map(|b| {
        let lower = b.to_ascii_lowercase();
        if lower.windows(3).any(|w| w == b"nan") {
            lower.into_iter().filter(|&c| c != b'+' && c != b'-' && c != b' ').collect()
        } else {
            b
        }
    })
}

/// Output of an operation with NaN text normalised, so both sides can be compared.
fn norm_out(o: Out) -> Out {
    match o {
        Out::Bytes(b) => Out::Bytes(nan_norm(b)),
        Out::Strs(v) => Out::Strs(v.into_iter().map(|x| nan_norm(x)).collect()),
        o => o,
    }
}

/// The Rust side of an operation. The by-name setters are skipped (`-2`) on a table with no grid, which would run
/// CookPointers, and the C side skips the same way.
fn rust_op(it8: &mut It8, op: &Op) -> Out {
    match op {
        Op::NewTable { n, f, s } => {
            let r = it8.set_table(*n) as i64;
            let a = it8.set_property_uncooked(b"NUMBER_OF_FIELDS", f.as_deref()) as i64;
            let b = it8.set_property_uncooked(b"NUMBER_OF_SETS", s.as_deref()) as i64;
            Out::Ints(vec![r, a, b])
        }
        Op::SetProp { key, val } => Out::Ints(vec![it8.set_property_uncooked(key, val.as_deref()) as i64]),
        Op::SetPropMulti { key, sub, val } => {
            Out::Ints(vec![it8.set_property_multi(key, sub.as_deref(), val.as_deref()) as i64])
        }
        Op::SetDf { n, label } => Out::Ints(vec![it8.set_data_format(*n, label.as_deref()) as i64]),
        Op::SetCell { row, col, val } => {
            Out::Ints(vec![it8.set_data_row_col(*row, *col, val.as_deref()) as i64])
        }
        Op::SetCellDbl { row, col, v } => Out::Ints(vec![it8.set_data_row_col_dbl(*row, *col, *v) as i64]),
        Op::SetByName { patch, sample, val } => {
            let t = it8.n_table as usize;
            if it8.tables[t].n_patches == 0 {
                return Out::Ints(vec![-2]);
            }
            Out::Ints(vec![it8.set_data(patch, sample, val.as_deref()) as i64])
        }
        Op::SetDblByName { patch, sample, v } => {
            let t = it8.n_table as usize;
            if it8.tables[t].n_patches == 0 {
                return Out::Ints(vec![-2]);
            }
            Out::Ints(vec![it8.set_data_dbl(patch, sample, *v) as i64])
        }
        Op::GetByName { patch, sample } => Out::Bytes(it8.get_data(patch, sample).map(|s| s.to_vec())),
        Op::GetDblByName { patch, sample } => Out::Dbl(it8.get_data_dbl(patch, sample).to_bits()),
        Op::SetIndex(s) => Out::Ints(vec![it8.set_index_column(s) as i64]),
        Op::FindDf(s) => Out::Ints(vec![it8.find_data_format(s) as i64]),
        Op::PatchByName(p) => Out::Ints(vec![it8.get_patch_by_name(p) as i64]),
        Op::PatchName(n) => Out::Bytes(it8.get_patch_name(*n).map(|s| s.to_vec())),
        Op::EnumMulti(p) => {
            Out::Strs(it8.enum_property_multi(p).into_iter().map(|s| s.map(|b| b.to_vec())).collect())
        }
        Op::DefineFmt(f) => {
            it8.define_dbl_format(f.as_deref());
            Out::Ints(vec![])
        }
        Op::GetRowColDbl { row, col } => Out::Dbl(it8.get_data_row_col_dbl(*row, *col).to_bits()),
        Op::TableCount => Out::Ints(vec![it8.table_count() as i64]),
    }
}

/// The C side of an operation. Mirrors [`rust_op`], including the skip on a table with no grid.
fn c_op(h: *mut c_void, it8_patches: i32, op: &Op) -> Out {
    // SAFETY: `h` is a live handle from ref_api_new. Every string pointer lives across the call, and the C getters'
    // results are copied out before the next call on the handle.
    unsafe {
        match op {
            Op::NewTable { n, f, s } => {
                let r = cmsIT8SetTable(h, *n) as i64;
                let (f, s) = (f.as_deref().map(cs), s.as_deref().map(cs));
                let k1 = cs(b"NUMBER_OF_FIELDS");
                let k2 = cs(b"NUMBER_OF_SETS");
                let a = cmsIT8SetPropertyUncooked(h, k1.as_ptr(), opt_ptr(&f)) as i64;
                let b = cmsIT8SetPropertyUncooked(h, k2.as_ptr(), opt_ptr(&s)) as i64;
                Out::Ints(vec![r, a, b])
            }
            Op::SetProp { key, val } => {
                let (k, v) = (cs(key), val.as_deref().map(cs));
                Out::Ints(vec![cmsIT8SetPropertyUncooked(h, k.as_ptr(), opt_ptr(&v)) as i64])
            }
            Op::SetPropMulti { key, sub, val } => {
                let (k, s, v) = (cs(key), sub.as_deref().map(cs), val.as_deref().map(cs));
                Out::Ints(vec![cmsIT8SetPropertyMulti(h, k.as_ptr(), opt_ptr(&s), opt_ptr(&v)) as i64])
            }
            Op::SetDf { n, label } => {
                let l = label.as_deref().map(cs);
                Out::Ints(vec![cmsIT8SetDataFormat(h, *n, opt_ptr(&l)) as i64])
            }
            Op::SetCell { row, col, val } => {
                let v = val.as_deref().map(cs);
                Out::Ints(vec![cmsIT8SetDataRowCol(h, *row, *col, opt_ptr(&v)) as i64])
            }
            Op::SetCellDbl { row, col, v } => {
                Out::Ints(vec![cmsIT8SetDataRowColDbl(h, *row, *col, *v) as i64])
            }
            Op::SetByName { patch, sample, val } => {
                if it8_patches == 0 {
                    return Out::Ints(vec![-2]);
                }
                let (p, s, v) = (cs(patch), cs(sample), val.as_deref().map(cs));
                Out::Ints(vec![cmsIT8SetData(h, p.as_ptr(), s.as_ptr(), opt_ptr(&v)) as i64])
            }
            Op::SetDblByName { patch, sample, v } => {
                if it8_patches == 0 {
                    return Out::Ints(vec![-2]);
                }
                let (p, s) = (cs(patch), cs(sample));
                Out::Ints(vec![cmsIT8SetDataDbl(h, p.as_ptr(), s.as_ptr(), *v) as i64])
            }
            Op::GetByName { patch, sample } => {
                let (p, s) = (cs(patch), cs(sample));
                Out::Bytes(from_c(cmsIT8GetData(h, p.as_ptr(), s.as_ptr())))
            }
            Op::GetDblByName { patch, sample } => {
                let (p, s) = (cs(patch), cs(sample));
                Out::Dbl(cmsIT8GetDataDbl(h, p.as_ptr(), s.as_ptr()).to_bits())
            }
            Op::SetIndex(s) => {
                let s = cs(s);
                Out::Ints(vec![cmsIT8SetIndexColumn(h, s.as_ptr()) as i64])
            }
            Op::FindDf(s) => {
                let s = cs(s);
                Out::Ints(vec![cmsIT8FindDataFormat(h, s.as_ptr()) as i64])
            }
            Op::PatchByName(p) => {
                let p = cs(p);
                Out::Ints(vec![cmsIT8GetPatchByName(h, p.as_ptr()) as i64])
            }
            Op::PatchName(n) => Out::Bytes(from_c(cmsIT8GetPatchName(h, *n, core::ptr::null_mut()))),
            Op::EnumMulti(p) => {
                let p = cs(p);
                let mut out: [*const c_char; CAP] = [core::ptr::null(); CAP];
                let n = ref_enum_multi(h, p.as_ptr(), out.as_mut_ptr(), CAP as i32);
                Out::Strs((0..(n as usize).min(CAP)).map(|i| from_c(out[i])).collect())
            }
            Op::DefineFmt(f) => {
                let f = f.as_deref().map(cs);
                cmsIT8DefineDblFormat(h, opt_ptr(&f));
                Out::Ints(vec![])
            }
            Op::GetRowColDbl { row, col } => Out::Dbl(cmsIT8GetDataRowColDbl(h, *row, *col).to_bits()),
            Op::TableCount => Out::Ints(vec![cmsIT8TableCount(h) as i64]),
        }
    }
}

/// Error text logged by the last C operation (taken, so it is per operation).
fn c_take_err() -> Option<Vec<u8>> {
    let mut buf = vec![0u8; 2048];
    // SAFETY: buf has room for the cap bytes, and the C side writes a NUL terminator inside them.
    unsafe {
        ref_api_take_err(buf.as_mut_ptr() as *mut c_char, buf.len() as i32);
        let s = CStr::from_ptr(buf.as_ptr() as *const c_char).to_bytes().to_vec();
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }
}

struct Handle(*mut c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle came from ref_api_new and is freed exactly once.
        unsafe { ref_api_free(self.0) }
    }
}

/// Compares the table state, the grid, the labels and the keys of both sides.
fn check_state(h: *mut c_void, it8: &It8, at: &str) {
    let t = &it8.tables[it8.n_table as usize];
    let mut info = [0i32; 7];
    // SAFETY: live handle, info has 7 slots.
    unsafe {
        ref_ds_info(h, info.as_mut_ptr());
        assert_eq!(it8.sy as i32, ref_api_sy(h), "sy {at}");
    }
    assert_eq!(
        [
            it8.n_table as i32,
            t.sample_id,
            t.n_samples,
            t.n_patches,
            t.data_format.is_some() as i32,
            t.data.is_some() as i32,
            it8.tables.len() as i32
        ],
        info,
        "table state {at}"
    );

    for row in -1..=5 {
        for col in -1..=6 {
            let c = nan_norm(from_c(unsafe_get(h, row, col)));
            let r = nan_norm(it8.get_data_row_col(row, col).map(|s| s.to_vec()));
            assert_eq!(r, c, "cell ({row},{col}) {at}");
        }
    }

    let mut present = 0i32;
    let mut labels: [*const c_char; CAP] = [core::ptr::null(); CAP];
    // SAFETY: live handle, the out array has CAP slots.
    let n = unsafe { ref_enum_df(h, labels.as_mut_ptr(), CAP as i32, &mut present) };
    let (rn, rdf) = it8.enum_data_format();
    assert_eq!(rn, n, "EnumDataFormat count {at}");
    assert_eq!(rdf.is_some(), present != 0, "EnumDataFormat presence {at}");
    if let Some(rdf) = rdf {
        for i in 0..(n.max(0) as usize).min(CAP) {
            assert_eq!(
                nan_norm(rdf.get(i).cloned().flatten()),
                nan_norm(from_c(labels[i])),
                "label {i} {at}"
            );
        }
    }

    let mut props: [*const c_char; 256] = [core::ptr::null(); 256];
    // SAFETY: live handle, the out array has 256 slots.
    let np = unsafe { ref_enum_props(h, props.as_mut_ptr(), 256) };
    let rprops = it8.enum_properties();
    assert_eq!(rprops.len() as i32, np, "EnumProperties count {at}");
    for (i, k) in rprops.iter().enumerate().take(256) {
        assert_eq!(k.to_vec(), from_c(props[i]).unwrap_or_default(), "property {i} {at}");
    }
}

/// `cmsIT8GetDataRowCol` for a cell, as a raw pointer. Kept separate so the state check reads cleanly.
fn unsafe_get(h: *mut c_void, row: i32, col: i32) -> *const c_char {
    // SAFETY: live handle; the result is copied out by the caller before the next call.
    unsafe { cmsIT8GetDataRowCol(h, row, col) }
}

fn run_sequence(prefix: (Option<Vec<u8>>, Option<Vec<u8>>), ops: &[Op]) -> Result<(), TestCaseError> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the handle is freed by Drop. The log handler is installed by ref_api_new.
    let h = Handle(unsafe { ref_api_new() });
    let mut it8 = It8::new(&Context::new());

    // Prefix: both properties of table 0, before any data is allocated.
    let pf = [prefix.0.as_deref(), prefix.1.as_deref()];
    let ck = [b"NUMBER_OF_FIELDS".as_slice(), b"NUMBER_OF_SETS".as_slice()];
    for (k, v) in ck.iter().zip(pf) {
        let r = it8.set_property_uncooked(k, v) as i64;
        let (kc, vc) = (cs(k), v.map(cs));
        // SAFETY: live handle, NUL-terminated strings that outlive the call.
        let cr = unsafe { cmsIT8SetPropertyUncooked(h.0, kc.as_ptr(), opt_ptr(&vc)) } as i64;
        prop_assert_eq!(r, cr);
        prop_assert_eq!(c_take_err(), it8.last_error.take().map(|e| e.msg.as_bytes().to_vec()));
    }

    for (i, op) in ops.iter().enumerate() {
        let at = format!("op {i}: {op:?}");
        it8.last_error = None;
        let patches = it8.tables[it8.n_table as usize].n_patches;
        let rust = norm_out(rust_op(&mut it8, op));
        let c = norm_out(c_op(h.0, patches, op));
        prop_assert_eq!(&rust, &c, "{}", at);
        let c_err = c_take_err();
        let r_err = it8.last_error.as_ref().map(|e| e.msg.as_bytes().to_vec());
        prop_assert_eq!(&c_err, &r_err, "error text {}", at);
        check_state(h.0, &it8, &at);
    }
    Ok(())
}

fn prefix_s() -> impl Strategy<Value = (Option<Vec<u8>>, Option<Vec<u8>>)> {
    (opt_bytes(&NF_VALUES), opt_bytes(&NF_VALUES))
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 2000, ..ProptestConfig::default() })]

    /// Random dataset operation sequences: the results, errors, table state, grid, labels and keys match C after every
    /// step.
    #[test]
    fn random_dataset_sequences_match_c(
        prefix in prefix_s(),
        ops in prop::collection::vec(op_s(), 1..40),
    ) {
        run_sequence(prefix, &ops)?;
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 20000, ..ProptestConfig::default() })]

    /// satob matches C for NULL, decimal integers in and beyond the int range, and arbitrary text.
    #[test]
    fn satob_matches_c(v in prop_oneof![
        Just(None::<Vec<u8>>),
        any::<i64>().prop_map(|n| Some(n.to_string().into_bytes())),
        any::<i32>().prop_map(|n| Some(format!("  {n}x").into_bytes())),
        "[ -~\t]{0,12}".prop_map(|s| Some(s.into_bytes())),
    ]) {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let rust = satob(v.as_deref());
        let c = match &v {
            None => unsafe { ref_satob(core::ptr::null()) },
            Some(b) => {
                let c = cs(b);
                // SAFETY: NUL-terminated input that lives across the call.
                unsafe { ref_satob(c.as_ptr()) }
            }
        };
        let c = from_c(c).unwrap_or_default();
        prop_assert_eq!(rust, c);
    }

    /// SetTableByLabel parses the LABEL cell as sscanf does, and selects the table. Strings are built from the characters
    /// that matter to sscanf: words, signs, digits and white space.
    #[test]
    fn scan_label_matches_c(
        cell in "[a-zA-Z0-9+\\- \t\n\r\u{b}\u{c}]{0,40}",
        expected in prop::option::of(prop::sample::select(vec!["", "Ref", "ref", "x"])),
    ) {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let cell = cell.into_bytes();
        let expected = expected.map(|e| e.as_bytes().to_vec());
        // SAFETY: the handle is freed by Drop.
        let h = Handle(unsafe { ref_api_new() });
        let mut it8 = It8::new(&Context::new());
        let (nf, ns) = (b"2".as_slice(), b"1".as_slice());
        let r = it8.set_property_uncooked(b"NUMBER_OF_FIELDS", Some(nf)) as i64;
        let (kc, vc) = (cs(b"NUMBER_OF_FIELDS"), cs(nf));
        // SAFETY: live handle, NUL-terminated.
        let cr = unsafe { cmsIT8SetPropertyUncooked(h.0, kc.as_ptr(), vc.as_ptr()) } as i64;
        prop_assert_eq!(r, cr);
        let r = it8.set_property_uncooked(b"NUMBER_OF_SETS", Some(ns)) as i64;
        let (kc, vc) = (cs(b"NUMBER_OF_SETS"), cs(ns));
        // SAFETY: as above.
        let cr = unsafe { cmsIT8SetPropertyUncooked(h.0, kc.as_ptr(), vc.as_ptr()) } as i64;
        prop_assert_eq!(r, cr);
        let _ = c_take_err();
        it8.last_error = None;

        // SAMPLE_ID at column 0, LABEL at column 1, patch "P" in row 0.
        let labels: [&[u8]; 2] = [b"SAMPLE_ID", b"LABEL"];
        for (i, l) in labels.iter().enumerate() {
            let rr = it8.set_data_format(i as i32, Some(l));
            let l = cs(l);
            // SAFETY: as above.
            let cr = unsafe { cmsIT8SetDataFormat(h.0, i as i32, l.as_ptr()) } != 0;
            prop_assert_eq!(rr, cr);
        }
        let rr = it8.set_data_row_col(0, 0, Some(b"P"));
        let p = cs(b"P");
        // SAFETY: as above.
        let cr = unsafe { cmsIT8SetDataRowCol(h.0, 0, 0, p.as_ptr()) } != 0;
        prop_assert_eq!(rr, cr);
        let rr = it8.set_data_row_col(0, 1, Some(cell.as_slice()));
        let cc = cs(&cell);
        // SAFETY: as above.
        let cr = unsafe { cmsIT8SetDataRowCol(h.0, 0, 1, cc.as_ptr()) } != 0;
        prop_assert_eq!(rr, cr);
        it8.last_error = None;
        let _ = c_take_err();

        let ec = expected.as_ref().map(|e| cs(e));
        let rust = it8.set_table_by_label(b"P", None, expected.as_deref());
        let pc = cs(b"P");
        // SAFETY: as above; a NULL field selects the LABEL column.
        let c = unsafe { cmsIT8SetTableByLabel(h.0, pc.as_ptr(), core::ptr::null(), opt_ptr(&ec)) };
        prop_assert_eq!(rust, c, "cell {:?} expected {:?}", String::from_utf8_lossy(&cell), expected);
        let mut info = [0i32; 7];
        // SAFETY: live handle, info has 7 slots.
        unsafe { ref_ds_info(h.0, info.as_mut_ptr()) };
        prop_assert_eq!(it8.n_table as i32, info[0], "n_table");
        prop_assert_eq!(it8.table_count() as i32, info[6], "table count");
    }

    /// Real-valued cells: the DoubleFormatter layout, with the 254-byte cap of the cell buffer, and the parse back.
    #[test]
    fn double_cells_match_c(fmt in prop::option::of(prop::sample::select(FORMATS.to_vec())), v in dbl(), row in 0i32..2, col in 0i32..2) {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // SAFETY: the handle is freed by Drop.
        let h = Handle(unsafe { ref_api_new() });
        let mut it8 = It8::new(&Context::new());
        let (kc, vc) = (cs(b"NUMBER_OF_FIELDS"), cs(b"2"));
        it8.set_property_uncooked(b"NUMBER_OF_FIELDS", Some(b"2"));
        // SAFETY: live handle.
        unsafe { cmsIT8SetPropertyUncooked(h.0, kc.as_ptr(), vc.as_ptr()) };
        let (kc, vc) = (cs(b"NUMBER_OF_SETS"), cs(b"2"));
        it8.set_property_uncooked(b"NUMBER_OF_SETS", Some(b"2"));
        // SAFETY: live handle.
        unsafe { cmsIT8SetPropertyUncooked(h.0, kc.as_ptr(), vc.as_ptr()) };
        let fc = fmt.map(cs);
        it8.define_dbl_format(fmt);
        // SAFETY: live handle.
        unsafe { cmsIT8DefineDblFormat(h.0, opt_ptr(&fc)) };
        let _ = c_take_err();
        it8.last_error = None;

        let rr = it8.set_data_row_col_dbl(row, col, v);
        // SAFETY: live handle.
        let cr = unsafe { cmsIT8SetDataRowColDbl(h.0, row, col, v) } != 0;
        prop_assert_eq!(rr, cr);
        let rust = it8.get_data_row_col(row, col).map(|s| s.to_vec());
        // SAFETY: live handle; copied out at once.
        let c = from_c(unsafe { cmsIT8GetDataRowCol(h.0, row, col) });
        prop_assert_eq!(nan_norm(rust), nan_norm(c));
        // SAFETY: live handle.
        let cd = unsafe { cmsIT8GetDataRowColDbl(h.0, row, col) };
        prop_assert_eq!(it8.get_data_row_col_dbl(row, col).to_bits(), cd.to_bits());
    }
}

/// The formatter cut: a formatter longer than 127 bytes is truncated, and a formatter with no conversion prints its
/// literal text, both as C does.
#[test]
fn long_and_literal_formatters_match_c() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let long: Vec<u8> = {
        let mut v = vec![b' '; 140];
        v.extend_from_slice(b"%g");
        v
    };
    let cases: Vec<Option<Vec<u8>>> =
        vec![Some(long), Some(b"no conversion".to_vec()), Some(b"%%%%".to_vec()), None];
    for f in cases {
        // SAFETY: the handle is freed by Drop.
        let h = Handle(unsafe { ref_api_new() });
        let mut it8 = It8::new(&Context::new());
        it8.set_property_uncooked(b"NUMBER_OF_FIELDS", Some(b"1"));
        it8.set_property_uncooked(b"NUMBER_OF_SETS", Some(b"1"));
        let (kc, vc) = (cs(b"NUMBER_OF_FIELDS"), cs(b"1"));
        let (kc2, vc2) = (cs(b"NUMBER_OF_SETS"), cs(b"1"));
        // SAFETY: live handle.
        unsafe {
            cmsIT8SetPropertyUncooked(h.0, kc.as_ptr(), vc.as_ptr());
            cmsIT8SetPropertyUncooked(h.0, kc2.as_ptr(), vc2.as_ptr());
        }
        it8.define_dbl_format(f.as_deref());
        let fc = f.as_deref().map(cs);
        // SAFETY: live handle.
        unsafe { cmsIT8DefineDblFormat(h.0, opt_ptr(&fc)) };
        let rr = it8.set_data_row_col_dbl(0, 0, 2.5);
        // SAFETY: live handle.
        let cr = unsafe { cmsIT8SetDataRowColDbl(h.0, 0, 0, 2.5) } != 0;
        assert_eq!(rr, cr);
        let rust = it8.get_data_row_col(0, 0).map(|s| s.to_vec());
        // SAFETY: live handle.
        let c = from_c(unsafe { cmsIT8GetDataRowCol(h.0, 0, 0) });
        assert_eq!(rust, c, "formatter {:?}", f.as_ref().map(|f| String::from_utf8_lossy(f).into_owned()));
        let _ = c_take_err();
    }
}

/// By-name setters on a table with no grid run CookPointers (cgats-parser). 
#[test]
fn set_by_name_on_fresh_table_matches_c() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the handle is freed by Drop.
    let h = Handle(unsafe { ref_api_new() });
    let mut it8 = It8::new(&Context::new());
    it8.set_property_uncooked(b"NUMBER_OF_FIELDS", Some(b"2"));
    it8.set_property_uncooked(b"NUMBER_OF_SETS", Some(b"1"));
    let (kc, vc) = (cs(b"NUMBER_OF_FIELDS"), cs(b"2"));
    let (kc2, vc2) = (cs(b"NUMBER_OF_SETS"), cs(b"1"));
    // SAFETY: live handle.
    unsafe {
        cmsIT8SetPropertyUncooked(h.0, kc.as_ptr(), vc.as_ptr());
        cmsIT8SetPropertyUncooked(h.0, kc2.as_ptr(), vc2.as_ptr());
    }
    it8.set_data_format(0, Some(b"SAMPLE_ID"));
    it8.set_data_format(1, Some(b"Lab_L"));
    let (s0, s1) = (cs(b"SAMPLE_ID"), cs(b"Lab_L"));
    // SAFETY: live handle.
    unsafe {
        cmsIT8SetDataFormat(h.0, 0, s0.as_ptr());
        cmsIT8SetDataFormat(h.0, 1, s1.as_ptr());
    }
    let (p, s) = (cs(b"P1"), cs(b"Lab_L"));
    let v = cs(b"42");
    let rust = it8.set_data(b"P1", b"Lab_L", Some(b"42"));
    // SAFETY: live handle.
    let c = unsafe { cmsIT8SetData(h.0, p.as_ptr(), s.as_ptr(), v.as_ptr()) } != 0;
    assert_eq!(rust, c);
}
