//! Differential tests for lcms_core::cgats::keylist (unit cgats-keylist) against IsAvailableOnList, AddToList,
//! AddAvailableProperty and AddAvailableSampleID of src/cmscgats.c, reached through c/shim_cgats.c.
//!
//! Random op sequences over a small key/subkey alphabet (case-mixed, with comments, NULL subkeys and NULL values)
//! are applied to both implementations. After every op the result and the C `*LastPtr` are compared, and at the
//! end the whole list (Next order, fields, NextSubkey links) is compared.
use core::ffi::{c_char, c_void, CStr};
use std::ffi::CString;

use lcms_core::cgats::keylist::*;
use lcms_core::cgats::types::*;
use lcms_diff as _; // links the C reference
use proptest::prelude::*;

extern "C" {
    fn ref_kl_new() -> *mut c_void;
    fn ref_kl_free(h: *mut c_void);
    fn ref_kl_op(
        h: *mut c_void,
        list: i32,
        op: i32,
        key: *const c_char,
        sub: *const c_char,
        val: *const c_char,
        mode: i32,
        last: *mut i32,
    ) -> i32;
    fn ref_kl_node(
        h: *mut c_void,
        list: i32,
        i: i32,
        kw: *mut *const c_char,
        sub: *mut *const c_char,
        val: *mut *const c_char,
        mode: *mut i32,
        next_sub: *mut i32,
    ) -> i32;
}

#[derive(Clone, Debug)]
struct Op {
    kind: u8, // 0 find, 1 add, 2 add property / sample id
    list: i32,
    key: Vec<u8>,
    sub: Option<Vec<u8>>,
    val: Option<Vec<u8>>,
    mode: i32,
}

fn cs(b: &[u8]) -> CString {
    CString::new(b).unwrap()
}

fn mode_of(i: i32) -> WriteMode {
    [WriteMode::Uncooked, WriteMode::Stringify, WriteMode::Hexadecimal, WriteMode::Binary, WriteMode::Pair]
        [i as usize]
}

fn opt(p: *const c_char) -> Option<Vec<u8>> {
    if p.is_null() {
        None
    } else {
        // SAFETY: non-null pointers from the C list are NUL-terminated strings that live as long as the handle.
        Some(unsafe { CStr::from_ptr(p) }.to_bytes().to_vec())
    }
}

fn run(ops: &[Op]) {
    let h = unsafe { ref_kl_new() };
    let mut it8 = It8::default();
    for op in ops {
        let key = cs(&op.key);
        let sub = op.sub.as_ref().map(|s| cs(s));
        let val = op.val.as_ref().map(|s| cs(s));
        let sub_p = sub.as_ref().map_or(core::ptr::null(), |s| s.as_ptr());
        let val_p = val.as_ref().map_or(core::ptr::null(), |s| s.as_ptr());
        let mut last = 0i32;
        // SAFETY: the handle is live and all string pointers are valid for the call.
        let c =
            unsafe { ref_kl_op(h, op.list, op.kind as i32, key.as_ptr(), sub_p, val_p, op.mode, &mut last) };
        let list = if op.list == 0 { &mut it8.valid_keywords } else { &mut it8.valid_sample_id };
        match op.kind {
            0 => {
                let (f, l) = is_available_on_list(list, &op.key, op.sub.as_deref());
                assert_eq!(f as i32, c, "found {op:?}");
                let rl = l.map_or(-2, |x| x as i32);
                assert_eq!(rl, last, "last {op:?}");
            }
            1 => {
                let r = add_to_list(list, &op.key, op.sub.as_deref(), op.val.as_deref(), mode_of(op.mode));
                assert_eq!(r.map_or(-1, |x| x as i32), c, "add {op:?}");
            }
            _ => {
                let r = if op.list == 0 {
                    add_available_property(&mut it8, &op.key, mode_of(op.mode))
                } else {
                    add_available_sample_id(&mut it8, &op.key)
                };
                assert_eq!(r.map_or(-1, |x| x as i32), c, "avail {op:?}");
                // C sets it8->sy = SSYNERROR exactly when it returns NULL.
                assert_eq!(r.is_none(), it8.sy == Symbol::SynError, "sy {op:?}");
                assert_eq!(r.is_none(), last == Symbol::SynError as i32 && c == -1, "sy C {op:?}");
                it8.sy = Symbol::Undefined;
            }
        }
    }
    for list in 0..2 {
        let rl = if list == 0 { &it8.valid_keywords } else { &it8.valid_sample_id };
        for (i, n) in rl.iter().enumerate() {
            let (mut kw, mut sb, mut vl) = (core::ptr::null(), core::ptr::null(), core::ptr::null());
            let (mut m, mut ns) = (0, 0);
            let ok = unsafe { ref_kl_node(h, list, i as i32, &mut kw, &mut sb, &mut vl, &mut m, &mut ns) };
            assert_eq!(ok, 1);
            assert_eq!(opt(kw).unwrap(), n.keyword);
            assert_eq!(opt(sb), n.subkey);
            assert_eq!(opt(vl), n.value);
            assert_eq!(m, n.write_as as i32);
            assert_eq!(ns, n.next_subkey.map_or(-1, |x| x as i32));
        }
        let (mut kw, mut sb, mut vl) = (core::ptr::null(), core::ptr::null(), core::ptr::null());
        let (mut m, mut ns) = (0, 0);
        let extra =
            unsafe { ref_kl_node(h, list, rl.len() as i32, &mut kw, &mut sb, &mut vl, &mut m, &mut ns) };
        assert_eq!(extra, 0, "C list is longer");
    }
    unsafe { ref_kl_free(h) };
}

fn key_strat() -> impl Strategy<Value = Vec<u8>> {
    prop::sample::select(vec![
        "A",
        "a",
        "B",
        "b",
        "NUMBER_OF_FIELDS",
        "number_of_sets",
        "# ",
        "#x",
        "ORIGINATOR",
        "Zed",
    ])
    .prop_map(|s| s.as_bytes().to_vec())
}

fn sub_strat() -> impl Strategy<Value = Option<Vec<u8>>> {
    prop::option::of(prop::sample::select(vec!["s", "S", "t", "u"]).prop_map(|s| s.as_bytes().to_vec()))
}

fn op_strat() -> impl Strategy<Value = Op> {
    (
        0u8..3,
        0i32..2,
        key_strat(),
        sub_strat(),
        prop::option::of(prop::sample::select(vec!["1", "two", ""]).prop_map(|s| s.as_bytes().to_vec())),
        0i32..5,
    )
        .prop_map(|(kind, list, key, sub, val, mode)| Op { kind, list, key, sub, val, mode })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20000))]
    #[test]
    fn random_sequences_match_c(ops in prop::collection::vec(op_strat(), 1..30)) {
        run(&ops);
    }
}

fn add(key: &str, sub: Option<&str>, val: Option<&str>, mode: i32) -> Op {
    Op {
        kind: 1,
        list: 0,
        key: key.as_bytes().to_vec(),
        sub: sub.map(|s| s.as_bytes().to_vec()),
        val: val.map(|s| s.as_bytes().to_vec()),
        mode,
    }
}

#[test]
fn directed_cases() {
    // plain then subkey of the same key, subkey for an absent key chained off the tail, then lookups of the tail
    run(&[
        add("K", None, Some("v"), 0),
        add("K", Some("a"), Some("1"), 4),
        add("K", Some("b"), Some("2"), 4),
        add("X", None, Some("x"), 1),
        add("Y", Some("a"), Some("y"), 4),
        add("X", Some("a"), Some("again"), 4),
        add("K", Some("a"), None, 4),
        add("# ", None, Some("c"), 0),
        add("#", Some("q"), Some("c"), 4),
        Op { kind: 0, list: 0, key: b"X".to_vec(), sub: Some(b"A".to_vec()), val: None, mode: 0 },
        Op { kind: 0, list: 0, key: b"Q".to_vec(), sub: None, val: None, mode: 0 },
    ]);
    run(&[]);
}
