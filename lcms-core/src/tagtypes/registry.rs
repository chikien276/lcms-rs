//! Tag-type registry (PLAN 3.8). Unit: types-type-registry.
//!
//! C: src/cmstypes.c, `SupportedTagTypes`, `GetHandler`, `RegisterTypesPlugin`, `DupTagTypeList`,
//! `_cmsAllocTagTypePluginChunk`, `_cmsRegisterTagTypePlugin`, `_cmsGetTagTypeHandler`.
//!
//! Lookup order is C's. Plug-ins come first, newest first (`Context::register` prepends). Then the built-in rows
//! follow in C array order. The first handler whose signature matches wins.
//!
//! `DupTagTypeList` and `_cmsAllocTagTypePluginChunk` have no code of their own. The plug-in list is a field of
//! `ContextInner`, so `Context::dup` and `Clone` copy it in order, and `Context::new` starts it empty.
//!
//! Built-in rows. Each handler unit replaces its placeholder comment in [`SUPPORTED_TAG_TYPES`] with its own row,
//! at the index pre-numbered there. Index `i` is the C array index, so rows must stay in C order. The expected
//! signature at each index is in [`BUILTIN_TAG_TYPE_SIGS`].
use super::dict::DictionaryHandler;
use super::curves::{CurveHandler, ParametricCurveHandler};
use super::misc::{CrdInfoHandler, ScreeningHandler, UcrBgHandler, ViewingConditionsHandler};
use super::lut16::{Lut16Handler, Lut8Handler};
use super::lutv4::{LutA2BHandler, LutB2AHandler};
use super::mluc::MluHandler;
use super::named::{ColorantTableHandler, NamedColor2Handler};
use super::pseq::{ProfileSequenceDescHandler, ProfileSequenceIdHandler};
use super::scalars::{
    ChromaticityHandler, ColorantOrderHandler, UInt32ArrayHandler, UInt64ArrayHandler, UInt8ArrayHandler,
    XyzHandler,
};
use super::scalars2::{
    DataType, DateTimeType, MeasurementType, S15Fixed16Type, SignatureType, U16Fixed16Type,
};
use super::text::{TextDescriptionHandler, TextHandler};
use super::vcgt::VcgtHandler;
use super::video::{Mhc2Handler, VideoSignalHandler};
use super::{HandlerCx, TagTypeHandler, TagValue};
use crate::context::{Context, Plugin};
use crate::error::{Error, ErrorCode, Result};
use crate::io::IoHandler;
use crate::sig::TagTypeSig;
use alloc::sync::Arc;

/// C: `cmsCorbisBrokenXYZtype` (src/cmstypes.c). Built-in row 26 uses the `XYZ` callbacks under this signature.
pub const CORBIS_BROKEN_XYZ_TYPE: TagTypeSig = TagTypeSig(0x17A505B8);
/// C: `cmsMonacoBrokenCurveType` (src/cmstypes.c). Built-in row 27 uses the `curv` callbacks under this signature.
pub const MONACO_BROKEN_CURVE_TYPE: TagTypeSig = TagTypeSig(0x9478ee00);

/// C: the 36 rows of `SupportedTagTypes`, in array order. Index `i` is the row number used by
/// [`SUPPORTED_TAG_TYPES`]. The C table has no duplicated signature, so the order only matters for the placeholders.
pub const BUILTIN_TAG_TYPE_SIGS: [TagTypeSig; 36] = [
    TagTypeSig::CHROMATICITY,            // 0  cmsSigChromaticityType
    TagTypeSig::COLORANT_ORDER,          // 1  cmsSigColorantOrderType
    TagTypeSig::S15_FIXED16_ARRAY,       // 2  cmsSigS15Fixed16ArrayType
    TagTypeSig::U16_FIXED16_ARRAY,       // 3  cmsSigU16Fixed16ArrayType
    TagTypeSig::TEXT,                    // 4  cmsSigTextType
    TagTypeSig::TEXT_DESCRIPTION,        // 5  cmsSigTextDescriptionType
    TagTypeSig::CURVE,                   // 6  cmsSigCurveType
    TagTypeSig::PARAMETRIC_CURVE,        // 7  cmsSigParametricCurveType
    TagTypeSig::DATE_TIME,               // 8  cmsSigDateTimeType
    TagTypeSig::LUT8,                    // 9  cmsSigLut8Type
    TagTypeSig::LUT16,                   // 10 cmsSigLut16Type
    TagTypeSig::COLORANT_TABLE,          // 11 cmsSigColorantTableType
    TagTypeSig::NAMED_COLOR2,            // 12 cmsSigNamedColor2Type
    TagTypeSig::MULTI_LOCALIZED_UNICODE, // 13 cmsSigMultiLocalizedUnicodeType
    TagTypeSig::PROFILE_SEQUENCE_DESC,   // 14 cmsSigProfileSequenceDescType
    TagTypeSig::SIGNATURE,               // 15 cmsSigSignatureType
    TagTypeSig::MEASUREMENT,             // 16 cmsSigMeasurementType
    TagTypeSig::DATA,                    // 17 cmsSigDataType
    TagTypeSig::LUT_A_TO_B,              // 18 cmsSigLutAtoBType
    TagTypeSig::LUT_B_TO_A,              // 19 cmsSigLutBtoAType
    TagTypeSig::UCR_BG,                  // 20 cmsSigUcrBgType
    TagTypeSig::CRD_INFO,                // 21 cmsSigCrdInfoType
    TagTypeSig::MULTI_PROCESS_ELEMENT,   // 22 cmsSigMultiProcessElementType
    TagTypeSig::SCREENING,               // 23 cmsSigScreeningType
    TagTypeSig::VIEWING_CONDITIONS,      // 24 cmsSigViewingConditionsType
    TagTypeSig::XYZ,                     // 25 cmsSigXYZType
    CORBIS_BROKEN_XYZ_TYPE,              // 26 cmsCorbisBrokenXYZtype (XYZ callbacks)
    MONACO_BROKEN_CURVE_TYPE,            // 27 cmsMonacoBrokenCurveType (Curve callbacks)
    TagTypeSig::PROFILE_SEQUENCE_ID,     // 28 cmsSigProfileSequenceIdType
    TagTypeSig::DICT,                    // 29 cmsSigDictType
    TagTypeSig::CICP,                    // 30 cmsSigcicpType
    TagTypeSig::VCGT,                    // 31 cmsSigVcgtType
    TagTypeSig::MHC2,                    // 32 cmsSigMHC2Type
    TagTypeSig::U_INT8_ARRAY,            // 33 cmsSigUInt8ArrayType
    TagTypeSig::U_INT32_ARRAY,           // 34 cmsSigUInt32ArrayType
    TagTypeSig::U_INT64_ARRAY,           // 35 cmsSigUInt64ArrayType (C: the last row, Next == NULL)
];

/// A built-in row that reports another signature but delegates every call to `inner`. C: the two broken-alias
/// `TYPE_HANDLER` rows, which pair a signature with the callbacks of `XYZ` or `Curve`.
pub struct AliasHandler {
    sig: TagTypeSig,
    inner: &'static dyn TagTypeHandler,
}

impl AliasHandler {
    /// C: a `TYPE_HANDLER(sig, inner)` row. `const` so that it can sit in a `static`.
    pub const fn new(sig: TagTypeSig, inner: &'static dyn TagTypeHandler) -> Self {
        AliasHandler { sig, inner }
    }
}

impl TagTypeHandler for AliasHandler {
    fn signature(&self) -> TagTypeSig {
        self.sig
    }

    fn read(&self, cx: &HandlerCx, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<(TagValue, u32)> {
        self.inner.read(cx, io, size_of_tag)
    }

    fn write(&self, cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, n_items: u32) -> Result<()> {
        self.inner.write(cx, io, v, n_items)
    }

    fn dup(&self, v: &TagValue, n_items: u32) -> Result<TagValue> {
        self.inner.dup(v, n_items)
    }
}

/// C: `SupportedTagTypes`, the built-in list. Rows are appended by the handler units in the order of
/// [`BUILTIN_TAG_TYPE_SIGS`]. Each placeholder comment names the row's C handler and the unit that fills it.
pub static SUPPORTED_TAG_TYPES: &[&dyn TagTypeHandler] = &[
    &ChromaticityHandler, // [0]  cmsSigChromaticityType              Chromaticity          types-scalars-1
    &ColorantOrderHandler, // [1]  cmsSigColorantOrderType             ColorantOrderType     types-scalars-1
    &S15Fixed16Type,      // [2]  cmsSigS15Fixed16ArrayType           S15Fixed16            types-scalars-2
    &U16Fixed16Type,      // [3]  cmsSigU16Fixed16ArrayType           U16Fixed16            types-scalars-2
    &TextHandler,         // [4]  cmsSigTextType                      Text                  types-text-desc
    &TextDescriptionHandler, // [5]  cmsSigTextDescriptionType           Text_Description      types-text-desc
    &CurveHandler,        // [6]  cmsSigCurveType                     Curve                 types-curves
    &ParametricCurveHandler, // [7]  cmsSigParametricCurveType           ParametricCurve       types-curves
    &DateTimeType,        // [8]  cmsSigDateTimeType                  DateTime              types-scalars-2
    &Lut8Handler,  // [9]  cmsSigLut8Type                      LUT8                  types-lut8-lut16
    &Lut16Handler, // [10] cmsSigLut16Type                     LUT16                 types-lut8-lut16
    &ColorantTableHandler, // [11] cmsSigColorantTableType             ColorantTable         types-named-color
    &NamedColor2Handler,   // [12] cmsSigNamedColor2Type               NamedColor            types-named-color
    &MluHandler,           // [13] cmsSigMultiLocalizedUnicodeType     MLU                   types-mlu
    &ProfileSequenceDescHandler, // [14] cmsSigProfileSequenceDescType       ProfileSequenceDesc   types-profile-sequence
    &SignatureType, // [15] cmsSigSignatureType                 Signature             types-scalars-2
    &MeasurementType, // [16] cmsSigMeasurementType               Measurement           types-scalars-2
    &DataType,      // [17] cmsSigDataType                      Data                  types-scalars-2
    &LutA2BHandler, // [18] cmsSigLutAtoBType                   LUTA2B                types-lut-atob-btoa
    &LutB2AHandler, // [19] cmsSigLutBtoAType                   LUTB2A                types-lut-atob-btoa
    &UcrBgHandler, // [20] cmsSigUcrBgType                     UcrBg                 types-ps-misc
    &CrdInfoHandler, // [21] cmsSigCrdInfoType                   CrdInfo               types-ps-misc
    &crate::tagtypes::mpe::MpeHandler, // [22] cmsSigMultiProcessElementType       MPE                   types-mpe-dispatch
    &ScreeningHandler, // [23] cmsSigScreeningType                 Screening             types-ps-misc
    &ViewingConditionsHandler, // [24] cmsSigViewingConditionsType         ViewingConditions     types-ps-misc
    &XyzHandler,       // [25] cmsSigXYZType                       XYZ                   types-scalars-1
    &AliasHandler::new(CORBIS_BROKEN_XYZ_TYPE, &XyzHandler), // [26] cmsCorbisBrokenXYZtype              XYZ (AliasHandler)    types-scalars-1
    &AliasHandler::new(MONACO_BROKEN_CURVE_TYPE, &CurveHandler), // [27] cmsMonacoBrokenCurveType            Curve (AliasHandler)  types-curves
    &ProfileSequenceIdHandler, // [28] cmsSigProfileSequenceIdType         ProfileSequenceId     types-profile-sequence
    &DictionaryHandler, // [29] cmsSigDictType                      Dictionary            types-dictionary
    &VideoSignalHandler, // [30] cmsSigcicpType                      VideoSignal           types-cicp-mhc2
    &VcgtHandler,        // [31] cmsSigVcgtType                      vcgt                  types-vcgt
    &Mhc2Handler,        // [32] cmsSigMHC2Type                      MHC2                  types-cicp-mhc2
    &UInt8ArrayHandler,  // [33] cmsSigUInt8ArrayType                UInt8                 types-scalars-1
    &UInt32ArrayHandler, // [34] cmsSigUInt32ArrayType               UInt32                types-scalars-1
    &UInt64ArrayHandler, // [35] cmsSigUInt64ArrayType               UInt64                types-scalars-1
];

/// C: `GetHandler`. Searches the plug-in list first (newest first), then the built-in rows in C order, and returns
/// the first handler whose signature matches. Shared with the MPE list, which uses the same rule.
pub(crate) fn find_handler<'a>(
    plugins: &'a [Arc<dyn TagTypeHandler>],
    builtins: &'a [&'static dyn TagTypeHandler],
    sig: TagTypeSig,
) -> Option<&'a dyn TagTypeHandler> {
    for h in plugins {
        let h: &dyn TagTypeHandler = h.as_ref();
        if h.signature() == sig {
            return Some(h);
        }
    }
    for h in builtins {
        if h.signature() == sig {
            return Some(*h);
        }
    }
    None
}

/// C: `_cmsGetTagTypeHandler`. Returns the handler for `sig` in this context, or `None` if neither the plug-ins nor
/// the built-in rows define it.
pub fn get_tag_type_handler(ctx: &Context, sig: TagTypeSig) -> Option<&dyn TagTypeHandler> {
    find_handler(ctx.tag_type_plugins(), SUPPORTED_TAG_TYPES, sig)
}

/// C: `_cmsRegisterTagTypePlugin` with a non-NULL plug-in. The handler is prepended, so the newest registration
/// shadows older ones and the built-in rows. The C NULL form, which clears the list, is covered by
/// `Context::unregister_plugins`, which clears every list.
pub fn register_tag_type(ctx: &mut Context, h: Arc<dyn TagTypeHandler>) -> Result<()> {
    ctx.register(Plugin::TagType(h))
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    /// Test handler. Its `dup` reports `mark`, so a test can tell which handler answered.
    struct Probe {
        sig: TagTypeSig,
        mark: u32,
    }

    impl TagTypeHandler for Probe {
        fn signature(&self) -> TagTypeSig {
            self.sig
        }
        fn read(&self, _cx: &HandlerCx, _io: &mut dyn IoHandler, _size: u32) -> Result<(TagValue, u32)> {
            Err(Error::new(ErrorCode::Internal, "probe read"))
        }
        fn write(&self, _cx: &HandlerCx, _io: &mut dyn IoHandler, _v: &TagValue, _n: u32) -> Result<()> {
            Err(Error::new(ErrorCode::Internal, "probe write"))
        }
        fn dup(&self, _v: &TagValue, _n: u32) -> Result<TagValue> {
            Ok(TagValue::Signature(self.mark))
        }
    }

    fn mark_of(h: Option<&dyn TagTypeHandler>) -> Option<u32> {
        match h?.dup(&TagValue::Signature(0), 0).ok()? {
            TagValue::Signature(m) => Some(m),
            _ => None,
        }
    }

    const S1: TagTypeSig = TagTypeSig(0x52545831);
    const S2: TagTypeSig = TagTypeSig(0x52545832);

    static PROBE_BUILTIN: Probe = Probe { sig: S1, mark: 99 };
    static TEST_BUILTINS: &[&dyn TagTypeHandler] = &[&PROBE_BUILTIN];
    static INNER: Probe = Probe { sig: S1, mark: 7 };

    #[test]
    fn table_rows_follow_c_order() {
        assert!(SUPPORTED_TAG_TYPES.len() <= BUILTIN_TAG_TYPE_SIGS.len());
        // Rows of units that are not done are placeholders, so the table is a subsequence of the C order.
        let mut at = 0;
        for h in SUPPORTED_TAG_TYPES {
            let p = BUILTIN_TAG_TYPE_SIGS[at..].iter().position(|s| *s == h.signature()).expect("C order");
            at += p + 1;
        }
    }

    #[test]
    fn builtin_lookup_agrees_with_table() {
        let c = Context::new();
        for sig in BUILTIN_TAG_TYPE_SIGS {
            let in_table = SUPPORTED_TAG_TYPES.iter().any(|h| h.signature() == sig);
            assert_eq!(get_tag_type_handler(&c, sig).is_some(), in_table, "{sig:?}");
        }
        assert!(get_tag_type_handler(&c, S2).is_none());
    }

    #[test]
    fn plugins_precede_builtins() {
        let plugins: Vec<Arc<dyn TagTypeHandler>> = Vec::new();
        assert_eq!(mark_of(find_handler(&plugins, TEST_BUILTINS, S1)), Some(99));
        let plugins: Vec<Arc<dyn TagTypeHandler>> = alloc::vec![Arc::new(Probe { sig: S1, mark: 5 })];
        assert_eq!(mark_of(find_handler(&plugins, TEST_BUILTINS, S1)), Some(5));
        assert!(find_handler(&plugins, TEST_BUILTINS, S2).is_none());
    }

    #[test]
    fn newest_plugin_wins() {
        let mut c = Context::new();
        register_tag_type(&mut c, Arc::new(Probe { sig: S1, mark: 1 })).unwrap();
        register_tag_type(&mut c, Arc::new(Probe { sig: S1, mark: 2 })).unwrap();
        assert_eq!(mark_of(get_tag_type_handler(&c, S1)), Some(2));
    }

    #[test]
    fn dup_keeps_order_and_unregister_clears() {
        let mut c = Context::new();
        register_tag_type(&mut c, Arc::new(Probe { sig: S1, mark: 1 })).unwrap();
        register_tag_type(&mut c, Arc::new(Probe { sig: S1, mark: 2 })).unwrap();
        let mut d = c.dup(None);
        assert_eq!(mark_of(get_tag_type_handler(&d, S1)), Some(2));
        register_tag_type(&mut d, Arc::new(Probe { sig: S1, mark: 3 })).unwrap();
        assert_eq!(mark_of(get_tag_type_handler(&d, S1)), Some(3));
        assert_eq!(mark_of(get_tag_type_handler(&c, S1)), Some(2), "the original is unaffected");
        c.unregister_plugins();
        assert!(get_tag_type_handler(&c, S1).is_none());
    }

    #[test]
    fn alias_reports_its_signature_and_delegates() {
        let a = AliasHandler::new(S2, &INNER);
        assert_eq!(a.signature(), S2);
        assert_eq!(mark_of(Some(&a as &dyn TagTypeHandler)), Some(7));
    }
}
