//! Differential tests for the types-tag-registry unit: the built-in tag table (`SupportedTags`), the plug-in tag
//! list (`_cmsRegisterTagPlugin`, `_cmsGetTagDescriptor`, `_cmsAvoidTypeCheckOnTags`) and context duplication
//! (`DupTagList`), against the C reference built from src/cmstypes.c. The static list is reached through the shim
//! TU `c/shim_cmstypes.c`, which replaces cmstypes.c in the build.
#![allow(non_snake_case)]
use lcms_core::sig::{TagSig, TagTypeSig};
use lcms_core::tagtypes::curves::decide_curve_type;
use lcms_core::tagtypes::scalars::decide_xyz;
use lcms_core::tagtypes::tags::{
    alloc_tag_plugin_chunk, avoid_type_check_on_tags, decide_lut_type_a2b, decide_lut_type_b2a,
    get_tag_descriptor, register_tag_plugin, SUPPORTED_TAGS,
};
use lcms_core::tagtypes::text::{decide_text_desc_type, decide_text_type};
use lcms_core::tagtypes::{TagDescriptor, TagValue};
use lcms_core::Context;
use proptest::prelude::*;
use std::borrow::Cow;
use std::ffi::c_void;

#[link(name = "lcms2ref", kind = "static", modifiers = "+whole-archive")]
extern "C" {
    fn ref_tg_builtin_count() -> u32;
    fn ref_tg_builtin_sig(i: u32) -> u32;
    fn ref_tg_lookup(
        ctx: *mut c_void,
        sig: u32,
        elem: *mut u32,
        nsupp: *mut u32,
        types: *mut u32,
        decide: *mut i32,
    ) -> i32;
    fn ref_tg_register(
        ctx: *mut c_void,
        sig: u32,
        elem: u32,
        nsupp: u32,
        types: *const u32,
        decide: i32,
    ) -> i32;
    fn ref_tg_clear(ctx: *mut c_void) -> i32;
    fn ref_tg_avoid(ctx: *mut c_void) -> i32;
    fn ref_tg_ctx_new() -> *mut c_void;
    fn ref_tg_ctx_dup(ctx: *mut c_void) -> *mut c_void;
    fn ref_tg_ctx_free(ctx: *mut c_void);
}

/// Owned C context (`cmsCreateContext`), freed on drop.
struct CCtx(*mut c_void);
impl CCtx {
    fn new() -> Self {
        let p = unsafe { ref_tg_ctx_new() };
        assert!(!p.is_null());
        CCtx(p)
    }
    fn dup(&self) -> Self {
        let p = unsafe { ref_tg_ctx_dup(self.0) };
        assert!(!p.is_null());
        CCtx(p)
    }
}
impl Drop for CCtx {
    fn drop(&mut self) {
        unsafe { ref_tg_ctx_free(self.0) }
    }
}

/// Everything a lookup returns, padded to the C layout (MAX_TYPES_IN_LCMS_PLUGIN = 20 slots).
#[derive(Debug, PartialEq, Eq)]
struct Desc {
    elem: u32,
    nsupp: u32,
    types: [u32; 20],
    decide: i32,
}

/// Identity of a DecideType: 0 none, 1 A2B, 2 B2A, 3 XYZ, 4 curve, 5 text, 6 text description, -1 unknown.
/// Same numbering as `tg_decide_index` in c/shim_cmstypes.c.
fn decide_idx(f: Option<fn(f64, &TagValue) -> TagTypeSig>) -> i32 {
    let Some(p) = f else { return 0 };
    let a = p as *const () as usize;
    let table: [(usize, i32); 6] = [
        (decide_lut_type_a2b as *const () as usize, 1),
        (decide_lut_type_b2a as *const () as usize, 2),
        (decide_xyz as *const () as usize, 3),
        (decide_curve_type as *const () as usize, 4),
        (decide_text_type as *const () as usize, 5),
        (decide_text_desc_type as *const () as usize, 6),
    ];
    table.iter().find(|(addr, _)| *addr == a).map_or(-1, |(_, i)| *i)
}

fn decide_fn(idx: i32) -> Option<fn(f64, &TagValue) -> TagTypeSig> {
    let f: fn(f64, &TagValue) -> TagTypeSig = match idx {
        0 => return None,
        1 => decide_lut_type_a2b,
        2 => decide_lut_type_b2a,
        3 => decide_xyz,
        4 => decide_curve_type,
        5 => decide_text_type,
        _ => decide_text_desc_type,
    };
    Some(f)
}

fn c_lookup(c: &CCtx, sig: u32) -> Option<Desc> {
    let (mut elem, mut nsupp, mut types, mut decide) = (0u32, 0u32, [0u32; 20], 0i32);
    let found = unsafe { ref_tg_lookup(c.0, sig, &mut elem, &mut nsupp, types.as_mut_ptr(), &mut decide) };
    (found == 1).then_some(Desc { elem, nsupp, types, decide })
}

fn r_lookup(ctx: &Context, sig: u32) -> Option<Desc> {
    get_tag_descriptor(ctx, TagSig(sig)).map(|d| {
        let mut types = [0u32; 20];
        for (i, t) in d.supported_types.iter().enumerate() {
            types[i] = t.0;
        }
        Desc {
            elem: d.elem_count,
            nsupp: d.supported_types.len() as u32,
            types,
            decide: decide_idx(d.decide_type),
        }
    })
}

fn make_desc(elem: u32, types: &[u32], decide: i32) -> TagDescriptor {
    TagDescriptor {
        elem_count: elem,
        supported_types: Cow::Owned(types.iter().map(|&t| TagTypeSig(t)).collect()),
        decide_type: decide_fn(decide),
    }
}

/// C-side plug-in registration, mirrored on the Rust side. `None` is the NULL form (clears the list).
#[derive(Debug, Clone)]
enum Op {
    Reg { sig: u32, elem: u32, types: Vec<u32>, decide: i32 },
    Clear,
}

fn apply_c(c: &CCtx, op: &Op) {
    match op {
        Op::Reg { sig, elem, types, decide } => {
            let ok =
                unsafe { ref_tg_register(c.0, *sig, *elem, types.len() as u32, types.as_ptr(), *decide) };
            assert_eq!(ok, 1);
        }
        Op::Clear => assert_eq!(unsafe { ref_tg_clear(c.0) }, 1),
    }
}

fn apply_r(ctx: &mut Context, op: &Op) {
    match op {
        Op::Reg { sig, elem, types, decide } => {
            register_tag_plugin(ctx, Some((TagSig(*sig), make_desc(*elem, types, *decide)))).unwrap()
        }
        Op::Clear => register_tag_plugin(ctx, None).unwrap(),
    }
}

/// Signatures worth probing: the whole built-in table, the wildcard 0, and the signatures the ops use.
fn probe_set(ops: &[Op]) -> Vec<u32> {
    let mut v: Vec<u32> = SUPPORTED_TAGS.iter().map(|(s, _)| s.0).collect();
    v.push(0);
    v.push(u32::MAX);
    for op in ops {
        if let Op::Reg { sig, .. } = op {
            v.push(*sig);
        }
    }
    v
}

fn assert_same_lookups(c: &CCtx, r: &Context, probes: &[u32], what: &str) {
    for &sig in probes {
        assert_eq!(r_lookup(r, sig), c_lookup(c, sig), "{what}: lookup of {sig:#x}");
    }
    let avoid_c = unsafe { ref_tg_avoid(c.0) } == 1;
    assert_eq!(avoid_type_check_on_tags(r), avoid_c, "{what}: avoid flag");
}

// ---- built-in table ----

#[test]
fn builtin_table_matches_c_order() {
    assert_eq!(unsafe { ref_tg_builtin_count() } as usize, SUPPORTED_TAGS.len());
    assert_eq!(SUPPORTED_TAGS.len(), 66);
    let c = CCtx::new();
    let r = Context::new();
    for (i, (sig, _)) in SUPPORTED_TAGS.iter().enumerate() {
        assert_eq!(unsafe { ref_tg_builtin_sig(i as u32) }, sig.0, "entry {i}");
        assert_eq!(r_lookup(&r, sig.0), c_lookup(&c, sig.0), "entry {i} sig {:#x}", sig.0);
    }
    assert_eq!(unsafe { ref_tg_builtin_sig(66) }, 0, "out of range");
}

#[test]
fn builtin_fields_for_known_tags() {
    // Spot checks against the C literal table, independent of the lookup path.
    let c = CCtx::new();
    let r = Context::new();
    for sig in [
        TagSig::A_TO_B0.0,
        TagSig::RED_COLORANT.0,
        TagSig::RED_TRC.0,
        TagSig::GRAY_TRC.0,
        TagSig::MEDIA_WHITE_POINT.0,
        TagSig::CHROMATIC_ADAPTATION.0,
        TagSig::ARGYLL_ARTS.0,
        TagSig::MHC2.0,
        TagSig::VCGT.0,
        TagSig::META.0,
        TagSig::CICP.0,
        TagSig::COPYRIGHT.0,
        TagSig::PROFILE_DESCRIPTION.0,
    ] {
        assert_eq!(r_lookup(&r, sig), c_lookup(&c, sig), "{sig:#x}");
        assert!(r_lookup(&r, sig).is_some());
    }
}

#[test]
fn unknown_signature_misses_in_both() {
    let c = CCtx::new();
    let r = Context::new();
    for sig in [0u32, 1, 0xDEAD_BEEF, u32::MAX] {
        assert_eq!(r_lookup(&r, sig), c_lookup(&c, sig), "{sig:#x}");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4000))]

    /// Random signatures plus table members; both sides agree on presence and every field.
    #[test]
    fn lookup_matches_c(sig in prop_oneof![
        any::<u32>(),
        (0usize..66).prop_map(|i| SUPPORTED_TAGS[i].0 .0),
    ]) {
        let c = CCtx::new();
        let r = Context::new();
        prop_assert_eq!(r_lookup(&r, sig), c_lookup(&c, sig));
    }
}

// ---- plug-in list ----

fn op_strategy() -> impl Strategy<Value = Op> {
    let sig_pool: Vec<u32> =
        SUPPORTED_TAGS.iter().map(|(s, _)| s.0).chain([0u32, 0x4141_4141, 0x4242_4242, u32::MAX]).collect();
    let reg = (
        prop::sample::select(sig_pool),
        prop_oneof![Just(1u32), Just(9u32), any::<u32>()],
        prop::collection::vec(any::<u32>(), 0..=20),
        0i32..=6,
    )
        .prop_map(|(sig, elem, types, decide)| Op::Reg { sig, elem, types, decide });
    prop_oneof![
        7 => reg,
        1 => Just(Op::Clear),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    /// Sequences of plug-in registrations and NULL clears: newest wins, shadowing, wildcard flag.
    #[test]
    fn plugin_sequence_matches_c(ops in prop::collection::vec(op_strategy(), 0..=12)) {
        let c = CCtx::new();
        let mut r = Context::new();
        let probes = probe_set(&ops);
        assert_same_lookups(&c, &r, &probes, "empty");
        for (k, op) in ops.iter().enumerate() {
            apply_c(&c, op);
            apply_r(&mut r, op);
            assert_same_lookups(&c, &r, &probes, &format!("after op {k} {op:?}"));
        }
    }

    /// Context duplication copies the plug-in list in order. Later registrations on the original do not leak.
    #[test]
    fn dup_context_matches_c(
        before in prop::collection::vec(op_strategy(), 0..=8),
        after in prop::collection::vec(op_strategy(), 0..=8),
    ) {
        let c = CCtx::new();
        let mut r = Context::new();
        for op in &before {
            apply_c(&c, op);
            apply_r(&mut r, op);
        }
        let c2 = c.dup();
        let r2 = r.clone();
        let mut probes = probe_set(&before);
        probes.extend(probe_set(&after));
        assert_same_lookups(&c2, &r2, &probes, "dup right after copy");
        for op in &after {
            apply_c(&c, op);
            apply_r(&mut r, op);
        }
        assert_same_lookups(&c2, &r2, &probes, "dup after original changed");
        assert_same_lookups(&c, &r, &probes, "original after changes");
    }
}

#[test]
fn plugin_shadows_builtin_then_null_restores() {
    let c = CCtx::new();
    let mut r = Context::new();
    let ops = [
        Op::Reg { sig: TagSig::RED_TRC.0, elem: 1, types: vec![TagTypeSig::DATA.0], decide: 0 },
        Op::Reg { sig: TagSig::RED_TRC.0, elem: 2, types: vec![TagTypeSig::TEXT.0, 0x1234_5678], decide: 5 },
        Op::Clear,
    ];
    let probes = probe_set(&ops);
    for op in &ops {
        apply_c(&c, op);
        apply_r(&mut r, op);
        assert_same_lookups(&c, &r, &probes, &format!("{op:?}"));
    }
    // After the NULL clear, the built-in red TRC is back.
    assert_eq!(r_lookup(&r, TagSig::RED_TRC.0).unwrap().nsupp, 3);
}

#[test]
fn signature_zero_plugin_sets_flag_and_matches_lookup_of_zero() {
    let c = CCtx::new();
    let mut r = Context::new();
    let op = Op::Reg { sig: 0, elem: 1, types: vec![], decide: 0 };
    let probes = probe_set(std::slice::from_ref(&op));
    assert_same_lookups(&c, &r, &probes, "before");
    apply_c(&c, &op);
    apply_r(&mut r, &op);
    assert_same_lookups(&c, &r, &probes, "after");
    assert_eq!(unsafe { ref_tg_avoid(c.0) }, 1);
    assert!(r_lookup(&r, 0).is_some());
}

#[test]
fn alloc_chunk_matches_c_dup_order() {
    let c = CCtx::new();
    let mut r = Context::new();
    for sig in [0x4141_4141u32, 0x4242_4242, 0x4343_4343] {
        let op = Op::Reg { sig, elem: 1, types: vec![TagTypeSig::DATA.0], decide: 0 };
        apply_c(&c, &op);
        apply_r(&mut r, &op);
    }
    let c2 = c.dup();
    let list = alloc_tag_plugin_chunk(Some(&r));
    let sigs: Vec<u32> = list.iter().map(|(s, _)| s.0).collect();
    assert_eq!(sigs, vec![0x4343_4343, 0x4242_4242, 0x4141_4141], "newest first");
    let probes: Vec<u32> = sigs.clone();
    assert_same_lookups(&c2, &r, &probes, "dup chunk");
}
