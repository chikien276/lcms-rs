//! ICC signatures, pixel-independent flag/intent/error constants and limits. Unit: core-sig-consts.
//!
//! Signatures are `u32` newtypes with associated consts, never closed enums: ICC files may carry values
//! this library does not know. Names drop the `cmsSig` prefix and the category suffix (`cmsSigAToB0Tag`
//! becomes `TagSig::A_TO_B0`). Every const carries a `/// C:` line with the original C name.
//! Plain `#define`s keep their C name, minus the `cms` prefix where the PLAN asks for it.

macro_rules! sig_newtype {
    ($($(#[$m:meta])* $name:ident),* $(,)?) => {$(
        $(#[$m])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, PartialOrd, Ord)]
        #[repr(transparent)]
        pub struct $name(pub u32);
        impl $name {
            /// Builds a signature from four ASCII bytes, big-endian like the C `'abcd'` literal.
            pub const fn from_bytes(b: [u8; 4]) -> Self { $name(u32::from_be_bytes(b)) }
            pub const fn to_bytes(self) -> [u8; 4] { self.0.to_be_bytes() }
        }
    )*};
}

sig_newtype!(
    /// `cmsTagSignature`
    TagSig,
    /// `cmsTagTypeSignature`
    TagTypeSig,
    /// `cmsColorSpaceSignature`
    ColorSpaceSig,
    /// `cmsProfileClassSignature`
    ProfileClassSig,
    /// `cmsPlatformSignature`
    PlatformSig,
    /// `cmsTechnologySignature`
    TechnologySig,
    /// `cmsStageSignature`
    StageSig,
    /// `cmsCurveSegSignature`
    CurveSegSig,
    /// Values of the `cmsSigStatus*` and `cmsSigDN*` `#define`s (ResponseCurveType / measurement status).
    StatusSig,
    /// Values of the image-state `#define`s (`cmsSigSceneColorimetryEstimates` etc.) and
    /// `cmsSigPerceptualReferenceMediumGamut`.
    ImageStateSig,
);

// ---- ICC signature values -------------------------------------------------------------------------

impl TagTypeSig {
    /// C: `cmsSigChromaticityType`
    pub const CHROMATICITY: TagTypeSig = TagTypeSig(0x6368726D);
    /// C: `cmsSigcicpType`
    pub const CICP: TagTypeSig = TagTypeSig(0x63696370);
    /// C: `cmsSigColorantOrderType`
    pub const COLORANT_ORDER: TagTypeSig = TagTypeSig(0x636C726F);
    /// C: `cmsSigColorantTableType`
    pub const COLORANT_TABLE: TagTypeSig = TagTypeSig(0x636C7274);
    /// C: `cmsSigCrdInfoType`
    pub const CRD_INFO: TagTypeSig = TagTypeSig(0x63726469);
    /// C: `cmsSigCurveType`
    pub const CURVE: TagTypeSig = TagTypeSig(0x63757276);
    /// C: `cmsSigDataType`
    pub const DATA: TagTypeSig = TagTypeSig(0x64617461);
    /// C: `cmsSigDictType`
    pub const DICT: TagTypeSig = TagTypeSig(0x64696374);
    /// C: `cmsSigDateTimeType`
    pub const DATE_TIME: TagTypeSig = TagTypeSig(0x6474696D);
    /// C: `cmsSigDeviceSettingsType`
    pub const DEVICE_SETTINGS: TagTypeSig = TagTypeSig(0x64657673);
    /// C: `cmsSigLut16Type`
    pub const LUT16: TagTypeSig = TagTypeSig(0x6D667432);
    /// C: `cmsSigLut8Type`
    pub const LUT8: TagTypeSig = TagTypeSig(0x6D667431);
    /// C: `cmsSigLutAtoBType`
    pub const LUT_A_TO_B: TagTypeSig = TagTypeSig(0x6D414220);
    /// C: `cmsSigLutBtoAType`
    pub const LUT_B_TO_A: TagTypeSig = TagTypeSig(0x6D424120);
    /// C: `cmsSigMeasurementType`
    pub const MEASUREMENT: TagTypeSig = TagTypeSig(0x6D656173);
    /// C: `cmsSigMultiLocalizedUnicodeType`
    pub const MULTI_LOCALIZED_UNICODE: TagTypeSig = TagTypeSig(0x6D6C7563);
    /// C: `cmsSigMultiProcessElementType`
    pub const MULTI_PROCESS_ELEMENT: TagTypeSig = TagTypeSig(0x6D706574);
    /// C: `cmsSigNamedColorType`
    pub const NAMED_COLOR: TagTypeSig = TagTypeSig(0x6E636F6C);
    /// C: `cmsSigNamedColor2Type`
    pub const NAMED_COLOR2: TagTypeSig = TagTypeSig(0x6E636C32);
    /// C: `cmsSigParametricCurveType`
    pub const PARAMETRIC_CURVE: TagTypeSig = TagTypeSig(0x70617261);
    /// C: `cmsSigProfileSequenceDescType`
    pub const PROFILE_SEQUENCE_DESC: TagTypeSig = TagTypeSig(0x70736571);
    /// C: `cmsSigProfileSequenceIdType`
    pub const PROFILE_SEQUENCE_ID: TagTypeSig = TagTypeSig(0x70736964);
    /// C: `cmsSigResponseCurveSet16Type`
    pub const RESPONSE_CURVE_SET16: TagTypeSig = TagTypeSig(0x72637332);
    /// C: `cmsSigS15Fixed16ArrayType`
    pub const S15_FIXED16_ARRAY: TagTypeSig = TagTypeSig(0x73663332);
    /// C: `cmsSigScreeningType`
    pub const SCREENING: TagTypeSig = TagTypeSig(0x7363726E);
    /// C: `cmsSigSignatureType`
    pub const SIGNATURE: TagTypeSig = TagTypeSig(0x73696720);
    /// C: `cmsSigTextType`
    pub const TEXT: TagTypeSig = TagTypeSig(0x74657874);
    /// C: `cmsSigTextDescriptionType`
    pub const TEXT_DESCRIPTION: TagTypeSig = TagTypeSig(0x64657363);
    /// C: `cmsSigU16Fixed16ArrayType`
    pub const U16_FIXED16_ARRAY: TagTypeSig = TagTypeSig(0x75663332);
    /// C: `cmsSigUcrBgType`
    pub const UCR_BG: TagTypeSig = TagTypeSig(0x62666420);
    /// C: `cmsSigUInt16ArrayType`
    pub const U_INT16_ARRAY: TagTypeSig = TagTypeSig(0x75693136);
    /// C: `cmsSigUInt32ArrayType`
    pub const U_INT32_ARRAY: TagTypeSig = TagTypeSig(0x75693332);
    /// C: `cmsSigUInt64ArrayType`
    pub const U_INT64_ARRAY: TagTypeSig = TagTypeSig(0x75693634);
    /// C: `cmsSigUInt8ArrayType`
    pub const U_INT8_ARRAY: TagTypeSig = TagTypeSig(0x75693038);
    /// C: `cmsSigVcgtType`
    pub const VCGT: TagTypeSig = TagTypeSig(0x76636774);
    /// C: `cmsSigViewingConditionsType`
    pub const VIEWING_CONDITIONS: TagTypeSig = TagTypeSig(0x76696577);
    /// C: `cmsSigXYZType`
    pub const XYZ: TagTypeSig = TagTypeSig(0x58595A20);
    /// C: `cmsSigMHC2Type`
    pub const MHC2: TagTypeSig = TagTypeSig(0x4D484332);
}

impl TagSig {
    /// C: `cmsSigAToB0Tag`
    pub const A_TO_B0: TagSig = TagSig(0x41324230);
    /// C: `cmsSigAToB1Tag`
    pub const A_TO_B1: TagSig = TagSig(0x41324231);
    /// C: `cmsSigAToB2Tag`
    pub const A_TO_B2: TagSig = TagSig(0x41324232);
    /// C: `cmsSigBlueColorantTag`
    pub const BLUE_COLORANT: TagSig = TagSig(0x6258595A);
    /// C: `cmsSigBlueMatrixColumnTag`
    pub const BLUE_MATRIX_COLUMN: TagSig = TagSig(0x6258595A);
    /// C: `cmsSigBlueTRCTag`
    pub const BLUE_TRC: TagSig = TagSig(0x62545243);
    /// C: `cmsSigBToA0Tag`
    pub const B_TO_A0: TagSig = TagSig(0x42324130);
    /// C: `cmsSigBToA1Tag`
    pub const B_TO_A1: TagSig = TagSig(0x42324131);
    /// C: `cmsSigBToA2Tag`
    pub const B_TO_A2: TagSig = TagSig(0x42324132);
    /// C: `cmsSigCalibrationDateTimeTag`
    pub const CALIBRATION_DATE_TIME: TagSig = TagSig(0x63616C74);
    /// C: `cmsSigCharTargetTag`
    pub const CHAR_TARGET: TagSig = TagSig(0x74617267);
    /// C: `cmsSigChromaticAdaptationTag`
    pub const CHROMATIC_ADAPTATION: TagSig = TagSig(0x63686164);
    /// C: `cmsSigChromaticityTag`
    pub const CHROMATICITY: TagSig = TagSig(0x6368726D);
    /// C: `cmsSigColorantOrderTag`
    pub const COLORANT_ORDER: TagSig = TagSig(0x636C726F);
    /// C: `cmsSigColorantTableTag`
    pub const COLORANT_TABLE: TagSig = TagSig(0x636C7274);
    /// C: `cmsSigColorantTableOutTag`
    pub const COLORANT_TABLE_OUT: TagSig = TagSig(0x636C6F74);
    /// C: `cmsSigColorimetricIntentImageStateTag`
    pub const COLORIMETRIC_INTENT_IMAGE_STATE: TagSig = TagSig(0x63696973);
    /// C: `cmsSigCopyrightTag`
    pub const COPYRIGHT: TagSig = TagSig(0x63707274);
    /// C: `cmsSigCrdInfoTag`
    pub const CRD_INFO: TagSig = TagSig(0x63726469);
    /// C: `cmsSigDataTag`
    pub const DATA: TagSig = TagSig(0x64617461);
    /// C: `cmsSigDateTimeTag`
    pub const DATE_TIME: TagSig = TagSig(0x6474696D);
    /// C: `cmsSigDeviceMfgDescTag`
    pub const DEVICE_MFG_DESC: TagSig = TagSig(0x646D6E64);
    /// C: `cmsSigDeviceModelDescTag`
    pub const DEVICE_MODEL_DESC: TagSig = TagSig(0x646D6464);
    /// C: `cmsSigDeviceSettingsTag`
    pub const DEVICE_SETTINGS: TagSig = TagSig(0x64657673);
    /// C: `cmsSigDToB0Tag`
    pub const D_TO_B0: TagSig = TagSig(0x44324230);
    /// C: `cmsSigDToB1Tag`
    pub const D_TO_B1: TagSig = TagSig(0x44324231);
    /// C: `cmsSigDToB2Tag`
    pub const D_TO_B2: TagSig = TagSig(0x44324232);
    /// C: `cmsSigDToB3Tag`
    pub const D_TO_B3: TagSig = TagSig(0x44324233);
    /// C: `cmsSigBToD0Tag`
    pub const B_TO_D0: TagSig = TagSig(0x42324430);
    /// C: `cmsSigBToD1Tag`
    pub const B_TO_D1: TagSig = TagSig(0x42324431);
    /// C: `cmsSigBToD2Tag`
    pub const B_TO_D2: TagSig = TagSig(0x42324432);
    /// C: `cmsSigBToD3Tag`
    pub const B_TO_D3: TagSig = TagSig(0x42324433);
    /// C: `cmsSigGamutTag`
    pub const GAMUT: TagSig = TagSig(0x67616D74);
    /// C: `cmsSigGrayTRCTag`
    pub const GRAY_TRC: TagSig = TagSig(0x6B545243);
    /// C: `cmsSigGreenColorantTag`
    pub const GREEN_COLORANT: TagSig = TagSig(0x6758595A);
    /// C: `cmsSigGreenMatrixColumnTag`
    pub const GREEN_MATRIX_COLUMN: TagSig = TagSig(0x6758595A);
    /// C: `cmsSigGreenTRCTag`
    pub const GREEN_TRC: TagSig = TagSig(0x67545243);
    /// C: `cmsSigLuminanceTag`
    pub const LUMINANCE: TagSig = TagSig(0x6C756D69);
    /// C: `cmsSigMeasurementTag`
    pub const MEASUREMENT: TagSig = TagSig(0x6D656173);
    /// C: `cmsSigMediaBlackPointTag`
    pub const MEDIA_BLACK_POINT: TagSig = TagSig(0x626B7074);
    /// C: `cmsSigMediaWhitePointTag`
    pub const MEDIA_WHITE_POINT: TagSig = TagSig(0x77747074);
    /// C: `cmsSigNamedColorTag`
    pub const NAMED_COLOR: TagSig = TagSig(0x6E636F6C);
    /// C: `cmsSigNamedColor2Tag`
    pub const NAMED_COLOR2: TagSig = TagSig(0x6E636C32);
    /// C: `cmsSigOutputResponseTag`
    pub const OUTPUT_RESPONSE: TagSig = TagSig(0x72657370);
    /// C: `cmsSigPerceptualRenderingIntentGamutTag`
    pub const PERCEPTUAL_RENDERING_INTENT_GAMUT: TagSig = TagSig(0x72696730);
    /// C: `cmsSigPreview0Tag`
    pub const PREVIEW0: TagSig = TagSig(0x70726530);
    /// C: `cmsSigPreview1Tag`
    pub const PREVIEW1: TagSig = TagSig(0x70726531);
    /// C: `cmsSigPreview2Tag`
    pub const PREVIEW2: TagSig = TagSig(0x70726532);
    /// C: `cmsSigProfileDescriptionTag`
    pub const PROFILE_DESCRIPTION: TagSig = TagSig(0x64657363);
    /// C: `cmsSigProfileDescriptionMLTag`
    pub const PROFILE_DESCRIPTION_ML: TagSig = TagSig(0x6473636D);
    /// C: `cmsSigProfileSequenceDescTag`
    pub const PROFILE_SEQUENCE_DESC: TagSig = TagSig(0x70736571);
    /// C: `cmsSigProfileSequenceIdTag`
    pub const PROFILE_SEQUENCE_ID: TagSig = TagSig(0x70736964);
    /// C: `cmsSigPs2CRD0Tag`
    pub const PS2_CRD0: TagSig = TagSig(0x70736430);
    /// C: `cmsSigPs2CRD1Tag`
    pub const PS2_CRD1: TagSig = TagSig(0x70736431);
    /// C: `cmsSigPs2CRD2Tag`
    pub const PS2_CRD2: TagSig = TagSig(0x70736432);
    /// C: `cmsSigPs2CRD3Tag`
    pub const PS2_CRD3: TagSig = TagSig(0x70736433);
    /// C: `cmsSigPs2CSATag`
    pub const PS2_CSA: TagSig = TagSig(0x70733273);
    /// C: `cmsSigPs2RenderingIntentTag`
    pub const PS2_RENDERING_INTENT: TagSig = TagSig(0x70733269);
    /// C: `cmsSigRedColorantTag`
    pub const RED_COLORANT: TagSig = TagSig(0x7258595A);
    /// C: `cmsSigRedMatrixColumnTag`
    pub const RED_MATRIX_COLUMN: TagSig = TagSig(0x7258595A);
    /// C: `cmsSigRedTRCTag`
    pub const RED_TRC: TagSig = TagSig(0x72545243);
    /// C: `cmsSigSaturationRenderingIntentGamutTag`
    pub const SATURATION_RENDERING_INTENT_GAMUT: TagSig = TagSig(0x72696732);
    /// C: `cmsSigScreeningDescTag`
    pub const SCREENING_DESC: TagSig = TagSig(0x73637264);
    /// C: `cmsSigScreeningTag`
    pub const SCREENING: TagSig = TagSig(0x7363726E);
    /// C: `cmsSigTechnologyTag`
    pub const TECHNOLOGY: TagSig = TagSig(0x74656368);
    /// C: `cmsSigUcrBgTag`
    pub const UCR_BG: TagSig = TagSig(0x62666420);
    /// C: `cmsSigViewingCondDescTag`
    pub const VIEWING_COND_DESC: TagSig = TagSig(0x76756564);
    /// C: `cmsSigViewingConditionsTag`
    pub const VIEWING_CONDITIONS: TagSig = TagSig(0x76696577);
    /// C: `cmsSigVcgtTag`
    pub const VCGT: TagSig = TagSig(0x76636774);
    /// C: `cmsSigMetaTag`
    pub const META: TagSig = TagSig(0x6D657461);
    /// C: `cmsSigcicpTag`
    pub const CICP: TagSig = TagSig(0x63696370);
    /// C: `cmsSigArgyllArtsTag`
    pub const ARGYLL_ARTS: TagSig = TagSig(0x61727473);
    /// C: `cmsSigMHC2Tag`
    pub const MHC2: TagSig = TagSig(0x4D484332);
}

impl TechnologySig {
    /// C: `cmsSigDigitalCamera`
    pub const DIGITAL_CAMERA: TechnologySig = TechnologySig(0x6463616D);
    /// C: `cmsSigFilmScanner`
    pub const FILM_SCANNER: TechnologySig = TechnologySig(0x6673636E);
    /// C: `cmsSigReflectiveScanner`
    pub const REFLECTIVE_SCANNER: TechnologySig = TechnologySig(0x7273636E);
    /// C: `cmsSigInkJetPrinter`
    pub const INK_JET_PRINTER: TechnologySig = TechnologySig(0x696A6574);
    /// C: `cmsSigThermalWaxPrinter`
    pub const THERMAL_WAX_PRINTER: TechnologySig = TechnologySig(0x74776178);
    /// C: `cmsSigElectrophotographicPrinter`
    pub const ELECTROPHOTOGRAPHIC_PRINTER: TechnologySig = TechnologySig(0x6570686F);
    /// C: `cmsSigElectrostaticPrinter`
    pub const ELECTROSTATIC_PRINTER: TechnologySig = TechnologySig(0x65737461);
    /// C: `cmsSigDyeSublimationPrinter`
    pub const DYE_SUBLIMATION_PRINTER: TechnologySig = TechnologySig(0x64737562);
    /// C: `cmsSigPhotographicPaperPrinter`
    pub const PHOTOGRAPHIC_PAPER_PRINTER: TechnologySig = TechnologySig(0x7270686F);
    /// C: `cmsSigFilmWriter`
    pub const FILM_WRITER: TechnologySig = TechnologySig(0x6670726E);
    /// C: `cmsSigVideoMonitor`
    pub const VIDEO_MONITOR: TechnologySig = TechnologySig(0x7669646D);
    /// C: `cmsSigVideoCamera`
    pub const VIDEO_CAMERA: TechnologySig = TechnologySig(0x76696463);
    /// C: `cmsSigProjectionTelevision`
    pub const PROJECTION_TELEVISION: TechnologySig = TechnologySig(0x706A7476);
    /// C: `cmsSigCRTDisplay`
    pub const CRT_DISPLAY: TechnologySig = TechnologySig(0x43525420);
    /// C: `cmsSigPMDisplay`
    pub const PM_DISPLAY: TechnologySig = TechnologySig(0x504D4420);
    /// C: `cmsSigAMDisplay`
    pub const AM_DISPLAY: TechnologySig = TechnologySig(0x414D4420);
    /// C: `cmsSigPhotoCD`
    pub const PHOTO_CD: TechnologySig = TechnologySig(0x4B504344);
    /// C: `cmsSigPhotoImageSetter`
    pub const PHOTO_IMAGE_SETTER: TechnologySig = TechnologySig(0x696D6773);
    /// C: `cmsSigGravure`
    pub const GRAVURE: TechnologySig = TechnologySig(0x67726176);
    /// C: `cmsSigOffsetLithography`
    pub const OFFSET_LITHOGRAPHY: TechnologySig = TechnologySig(0x6F666673);
    /// C: `cmsSigSilkscreen`
    pub const SILKSCREEN: TechnologySig = TechnologySig(0x73696C6B);
    /// C: `cmsSigFlexography`
    pub const FLEXOGRAPHY: TechnologySig = TechnologySig(0x666C6578);
    /// C: `cmsSigMotionPictureFilmScanner`
    pub const MOTION_PICTURE_FILM_SCANNER: TechnologySig = TechnologySig(0x6D706673);
    /// C: `cmsSigMotionPictureFilmRecorder`
    pub const MOTION_PICTURE_FILM_RECORDER: TechnologySig = TechnologySig(0x6D706672);
    /// C: `cmsSigDigitalMotionPictureCamera`
    pub const DIGITAL_MOTION_PICTURE_CAMERA: TechnologySig = TechnologySig(0x646D7063);
    /// C: `cmsSigDigitalCinemaProjector`
    pub const DIGITAL_CINEMA_PROJECTOR: TechnologySig = TechnologySig(0x64636A70);
}

impl ColorSpaceSig {
    /// C: `cmsSigXYZData`
    pub const XYZ: ColorSpaceSig = ColorSpaceSig(0x58595A20);
    /// C: `cmsSigLabData`
    pub const LAB: ColorSpaceSig = ColorSpaceSig(0x4C616220);
    /// C: `cmsSigLuvData`
    pub const LUV: ColorSpaceSig = ColorSpaceSig(0x4C757620);
    /// C: `cmsSigYCbCrData`
    pub const YCBCR: ColorSpaceSig = ColorSpaceSig(0x59436272);
    /// C: `cmsSigYxyData`
    pub const YXY: ColorSpaceSig = ColorSpaceSig(0x59787920);
    /// C: `cmsSigRgbData`
    pub const RGB: ColorSpaceSig = ColorSpaceSig(0x52474220);
    /// C: `cmsSigGrayData`
    pub const GRAY: ColorSpaceSig = ColorSpaceSig(0x47524159);
    /// C: `cmsSigHsvData`
    pub const HSV: ColorSpaceSig = ColorSpaceSig(0x48535620);
    /// C: `cmsSigHlsData`
    pub const HLS: ColorSpaceSig = ColorSpaceSig(0x484C5320);
    /// C: `cmsSigCmykData`
    pub const CMYK: ColorSpaceSig = ColorSpaceSig(0x434D594B);
    /// C: `cmsSigCmyData`
    pub const CMY: ColorSpaceSig = ColorSpaceSig(0x434D5920);
    /// C: `cmsSigMCH1Data`
    pub const MCH1: ColorSpaceSig = ColorSpaceSig(0x4D434831);
    /// C: `cmsSigMCH2Data`
    pub const MCH2: ColorSpaceSig = ColorSpaceSig(0x4D434832);
    /// C: `cmsSigMCH3Data`
    pub const MCH3: ColorSpaceSig = ColorSpaceSig(0x4D434833);
    /// C: `cmsSigMCH4Data`
    pub const MCH4: ColorSpaceSig = ColorSpaceSig(0x4D434834);
    /// C: `cmsSigMCH5Data`
    pub const MCH5: ColorSpaceSig = ColorSpaceSig(0x4D434835);
    /// C: `cmsSigMCH6Data`
    pub const MCH6: ColorSpaceSig = ColorSpaceSig(0x4D434836);
    /// C: `cmsSigMCH7Data`
    pub const MCH7: ColorSpaceSig = ColorSpaceSig(0x4D434837);
    /// C: `cmsSigMCH8Data`
    pub const MCH8: ColorSpaceSig = ColorSpaceSig(0x4D434838);
    /// C: `cmsSigMCH9Data`
    pub const MCH9: ColorSpaceSig = ColorSpaceSig(0x4D434839);
    /// C: `cmsSigMCHAData`
    pub const MCHA: ColorSpaceSig = ColorSpaceSig(0x4D434841);
    /// C: `cmsSigMCHBData`
    pub const MCHB: ColorSpaceSig = ColorSpaceSig(0x4D434842);
    /// C: `cmsSigMCHCData`
    pub const MCHC: ColorSpaceSig = ColorSpaceSig(0x4D434843);
    /// C: `cmsSigMCHDData`
    pub const MCHD: ColorSpaceSig = ColorSpaceSig(0x4D434844);
    /// C: `cmsSigMCHEData`
    pub const MCHE: ColorSpaceSig = ColorSpaceSig(0x4D434845);
    /// C: `cmsSigMCHFData`
    pub const MCHF: ColorSpaceSig = ColorSpaceSig(0x4D434846);
    /// C: `cmsSigNamedData`
    pub const NAMED: ColorSpaceSig = ColorSpaceSig(0x6E6D636C);
    /// C: `cmsSig1colorData`
    pub const COLOR_1: ColorSpaceSig = ColorSpaceSig(0x31434C52);
    /// C: `cmsSig2colorData`
    pub const COLOR_2: ColorSpaceSig = ColorSpaceSig(0x32434C52);
    /// C: `cmsSig3colorData`
    pub const COLOR_3: ColorSpaceSig = ColorSpaceSig(0x33434C52);
    /// C: `cmsSig4colorData`
    pub const COLOR_4: ColorSpaceSig = ColorSpaceSig(0x34434C52);
    /// C: `cmsSig5colorData`
    pub const COLOR_5: ColorSpaceSig = ColorSpaceSig(0x35434C52);
    /// C: `cmsSig6colorData`
    pub const COLOR_6: ColorSpaceSig = ColorSpaceSig(0x36434C52);
    /// C: `cmsSig7colorData`
    pub const COLOR_7: ColorSpaceSig = ColorSpaceSig(0x37434C52);
    /// C: `cmsSig8colorData`
    pub const COLOR_8: ColorSpaceSig = ColorSpaceSig(0x38434C52);
    /// C: `cmsSig9colorData`
    pub const COLOR_9: ColorSpaceSig = ColorSpaceSig(0x39434C52);
    /// C: `cmsSig10colorData`
    pub const COLOR_10: ColorSpaceSig = ColorSpaceSig(0x41434C52);
    /// C: `cmsSig11colorData`
    pub const COLOR_11: ColorSpaceSig = ColorSpaceSig(0x42434C52);
    /// C: `cmsSig12colorData`
    pub const COLOR_12: ColorSpaceSig = ColorSpaceSig(0x43434C52);
    /// C: `cmsSig13colorData`
    pub const COLOR_13: ColorSpaceSig = ColorSpaceSig(0x44434C52);
    /// C: `cmsSig14colorData`
    pub const COLOR_14: ColorSpaceSig = ColorSpaceSig(0x45434C52);
    /// C: `cmsSig15colorData`
    pub const COLOR_15: ColorSpaceSig = ColorSpaceSig(0x46434C52);
    /// C: `cmsSigLuvKData`
    pub const LUV_K: ColorSpaceSig = ColorSpaceSig(0x4C75764B);
}

impl ProfileClassSig {
    /// C: `cmsSigInputClass`
    pub const INPUT: ProfileClassSig = ProfileClassSig(0x73636E72);
    /// C: `cmsSigDisplayClass`
    pub const DISPLAY: ProfileClassSig = ProfileClassSig(0x6D6E7472);
    /// C: `cmsSigOutputClass`
    pub const OUTPUT: ProfileClassSig = ProfileClassSig(0x70727472);
    /// C: `cmsSigLinkClass`
    pub const LINK: ProfileClassSig = ProfileClassSig(0x6C696E6B);
    /// C: `cmsSigAbstractClass`
    pub const ABSTRACT: ProfileClassSig = ProfileClassSig(0x61627374);
    /// C: `cmsSigColorSpaceClass`
    pub const COLOR_SPACE: ProfileClassSig = ProfileClassSig(0x73706163);
    /// C: `cmsSigNamedColorClass`
    pub const NAMED_COLOR: ProfileClassSig = ProfileClassSig(0x6E6D636C);
    /// C: `cmsSigColorEncodingSpaceClass`
    pub const COLOR_ENCODING_SPACE: ProfileClassSig = ProfileClassSig(0x63656E63);
    /// C: `cmsSigMultiplexIdentificationClass`
    pub const MULTIPLEX_IDENTIFICATION: ProfileClassSig = ProfileClassSig(0x6D696420);
    /// C: `cmsSigMultiplexLinkClass`
    pub const MULTIPLEX_LINK: ProfileClassSig = ProfileClassSig(0x6D6C6E6B);
    /// C: `cmsSigMultiplexVisualizationClass`
    pub const MULTIPLEX_VISUALIZATION: ProfileClassSig = ProfileClassSig(0x6D766973);
}

impl PlatformSig {
    /// C: `cmsSigMacintosh`
    pub const MACINTOSH: PlatformSig = PlatformSig(0x4150504C);
    /// C: `cmsSigMicrosoft`
    pub const MICROSOFT: PlatformSig = PlatformSig(0x4D534654);
    /// C: `cmsSigSolaris`
    pub const SOLARIS: PlatformSig = PlatformSig(0x53554E57);
    /// C: `cmsSigSGI`
    pub const SGI: PlatformSig = PlatformSig(0x53474920);
    /// C: `cmsSigTaligent`
    pub const TALIGENT: PlatformSig = PlatformSig(0x54474E54);
    /// C: `cmsSigUnices`
    pub const UNICES: PlatformSig = PlatformSig(0x2A6E6978);
}

impl StageSig {
    /// C: `cmsSigCurveSetElemType`
    pub const CURVE_SET: StageSig = StageSig(0x63767374);
    /// C: `cmsSigMatrixElemType`
    pub const MATRIX: StageSig = StageSig(0x6D617466);
    /// C: `cmsSigCLutElemType`
    pub const C_LUT: StageSig = StageSig(0x636C7574);
    /// C: `cmsSigBAcsElemType`
    pub const B_ACS: StageSig = StageSig(0x62414353);
    /// C: `cmsSigEAcsElemType`
    pub const E_ACS: StageSig = StageSig(0x65414353);
    /// C: `cmsSigXYZ2LabElemType`
    pub const XYZ2_LAB: StageSig = StageSig(0x6C327820);
    /// C: `cmsSigLab2XYZElemType`
    pub const LAB2_XYZ: StageSig = StageSig(0x78326C20);
    /// C: `cmsSigNamedColorElemType`
    pub const NAMED_COLOR: StageSig = StageSig(0x6E636C20);
    /// C: `cmsSigLabV2toV4`
    pub const LAB_V2TO_V4: StageSig = StageSig(0x32203420);
    /// C: `cmsSigLabV4toV2`
    pub const LAB_V4TO_V2: StageSig = StageSig(0x34203220);
    /// C: `cmsSigIdentityElemType`
    pub const IDENTITY: StageSig = StageSig(0x69646E20);
    /// C: `cmsSigLab2FloatPCS`
    pub const LAB2_FLOAT_PCS: StageSig = StageSig(0x64326C20);
    /// C: `cmsSigFloatPCS2Lab`
    pub const FLOAT_PCS2_LAB: StageSig = StageSig(0x6C326420);
    /// C: `cmsSigXYZ2FloatPCS`
    pub const XYZ2_FLOAT_PCS: StageSig = StageSig(0x64327820);
    /// C: `cmsSigFloatPCS2XYZ`
    pub const FLOAT_PCS2_XYZ: StageSig = StageSig(0x78326420);
    /// C: `cmsSigClipNegativesElemType`
    pub const CLIP_NEGATIVES: StageSig = StageSig(0x636C7020);
}

impl CurveSegSig {
    /// C: `cmsSigFormulaCurveSeg`
    pub const FORMULA: CurveSegSig = CurveSegSig(0x70617266);
    /// C: `cmsSigSampledCurveSeg`
    pub const SAMPLED: CurveSegSig = CurveSegSig(0x73616D66);
    /// C: `cmsSigSegmentedCurve`
    pub const SEGMENTED_CURVE: CurveSegSig = CurveSegSig(0x63757266);
}

impl StatusSig {
    /// C: `cmsSigStatusA`
    pub const STATUS_A: StatusSig = StatusSig(0x53746141);
    /// C: `cmsSigStatusE`
    pub const STATUS_E: StatusSig = StatusSig(0x53746145);
    /// C: `cmsSigStatusI`
    pub const STATUS_I: StatusSig = StatusSig(0x53746149);
    /// C: `cmsSigStatusT`
    pub const STATUS_T: StatusSig = StatusSig(0x53746154);
    /// C: `cmsSigStatusM`
    pub const STATUS_M: StatusSig = StatusSig(0x5374614D);
    /// C: `cmsSigDN`
    pub const DN: StatusSig = StatusSig(0x444E2020);
    /// C: `cmsSigDNP`
    pub const DNP: StatusSig = StatusSig(0x444E2050);
    /// C: `cmsSigDNN`
    pub const DNN: StatusSig = StatusSig(0x444E4E20);
    /// C: `cmsSigDNNP`
    pub const DNNP: StatusSig = StatusSig(0x444E4E50);
}

impl ImageStateSig {
    /// C: `cmsSigSceneColorimetryEstimates`
    pub const SCENE_COLORIMETRY_ESTIMATES: ImageStateSig = ImageStateSig(0x73636F65);
    /// C: `cmsSigSceneAppearanceEstimates`
    pub const SCENE_APPEARANCE_ESTIMATES: ImageStateSig = ImageStateSig(0x73617065);
    /// C: `cmsSigFocalPlaneColorimetryEstimates`
    pub const FOCAL_PLANE_COLORIMETRY_ESTIMATES: ImageStateSig = ImageStateSig(0x66706365);
    /// C: `cmsSigReflectionHardcopyOriginalColorimetry`
    pub const REFLECTION_HARDCOPY_ORIGINAL_COLORIMETRY: ImageStateSig = ImageStateSig(0x72686F63);
    /// C: `cmsSigReflectionPrintOutputColorimetry`
    pub const REFLECTION_PRINT_OUTPUT_COLORIMETRY: ImageStateSig = ImageStateSig(0x72706F63);
    /// C: `cmsSigPerceptualReferenceMediumGamut`
    pub const PERCEPTUAL_REFERENCE_MEDIUM_GAMUT: ImageStateSig = ImageStateSig(0x70726D67);
}

// ---- Rendering intents (lcms2.h, "Intents") -----------------------------------------------------

/// C: `INTENT_PERCEPTUAL`
pub const INTENT_PERCEPTUAL: u32 = 0;
/// C: `INTENT_RELATIVE_COLORIMETRIC`
pub const INTENT_RELATIVE_COLORIMETRIC: u32 = 1;
/// C: `INTENT_SATURATION`
pub const INTENT_SATURATION: u32 = 2;
/// C: `INTENT_ABSOLUTE_COLORIMETRIC`
pub const INTENT_ABSOLUTE_COLORIMETRIC: u32 = 3;
/// C: `INTENT_PRESERVE_K_ONLY_PERCEPTUAL` (non-ICC)
pub const INTENT_PRESERVE_K_ONLY_PERCEPTUAL: u32 = 10;
/// C: `INTENT_PRESERVE_K_ONLY_RELATIVE_COLORIMETRIC` (non-ICC)
pub const INTENT_PRESERVE_K_ONLY_RELATIVE_COLORIMETRIC: u32 = 11;
/// C: `INTENT_PRESERVE_K_ONLY_SATURATION` (non-ICC)
pub const INTENT_PRESERVE_K_ONLY_SATURATION: u32 = 12;
/// C: `INTENT_PRESERVE_K_PLANE_PERCEPTUAL` (non-ICC)
pub const INTENT_PRESERVE_K_PLANE_PERCEPTUAL: u32 = 13;
/// C: `INTENT_PRESERVE_K_PLANE_RELATIVE_COLORIMETRIC` (non-ICC)
pub const INTENT_PRESERVE_K_PLANE_RELATIVE_COLORIMETRIC: u32 = 14;
/// C: `INTENT_PRESERVE_K_PLANE_SATURATION` (non-ICC)
pub const INTENT_PRESERVE_K_PLANE_SATURATION: u32 = 15;

// ---- Transform flags (lcms2.h "Flags", lcms2_internal.h) ----------------------------------------

/// C: `cmsFLAGS_NOCACHE`
pub const FLAGS_NOCACHE: u32 = 0x0040;
/// C: `cmsFLAGS_NOOPTIMIZE`
pub const FLAGS_NOOPTIMIZE: u32 = 0x0100;
/// C: `cmsFLAGS_NULLTRANSFORM`
pub const FLAGS_NULLTRANSFORM: u32 = 0x0200;
/// C: `cmsFLAGS_GAMUTCHECK`
pub const FLAGS_GAMUTCHECK: u32 = 0x1000;
/// C: `cmsFLAGS_SOFTPROOFING`
pub const FLAGS_SOFTPROOFING: u32 = 0x4000;
/// C: `cmsFLAGS_BLACKPOINTCOMPENSATION`
pub const FLAGS_BLACKPOINTCOMPENSATION: u32 = 0x2000;
/// C: `cmsFLAGS_NOWHITEONWHITEFIXUP`
pub const FLAGS_NOWHITEONWHITEFIXUP: u32 = 0x0004;
/// C: `cmsFLAGS_HIGHRESPRECALC`
pub const FLAGS_HIGHRESPRECALC: u32 = 0x0400;
/// C: `cmsFLAGS_LOWRESPRECALC`
pub const FLAGS_LOWRESPRECALC: u32 = 0x0800;
/// C: `cmsFLAGS_8BITS_DEVICELINK`
pub const FLAGS_8BITS_DEVICELINK: u32 = 0x0008;
/// C: `cmsFLAGS_GUESSDEVICECLASS`
pub const FLAGS_GUESSDEVICECLASS: u32 = 0x0020;
/// C: `cmsFLAGS_KEEP_SEQUENCE`
pub const FLAGS_KEEP_SEQUENCE: u32 = 0x0080;
/// C: `cmsFLAGS_FORCE_CLUT`
pub const FLAGS_FORCE_CLUT: u32 = 0x0002;
/// C: `cmsFLAGS_CLUT_POST_LINEARIZATION`
pub const FLAGS_CLUT_POST_LINEARIZATION: u32 = 0x0001;
/// C: `cmsFLAGS_CLUT_PRE_LINEARIZATION`
pub const FLAGS_CLUT_PRE_LINEARIZATION: u32 = 0x0010;
/// C: `cmsFLAGS_NONEGATIVES`
pub const FLAGS_NONEGATIVES: u32 = 0x8000;
/// C: `cmsFLAGS_COPY_ALPHA`
pub const FLAGS_COPY_ALPHA: u32 = 0x04000000;
/// C: `cmsFLAGS_NODEFAULTRESOURCEDEF`
pub const FLAGS_NODEFAULTRESOURCEDEF: u32 = 0x01000000;
/// C: `cmsFLAGS_CAN_CHANGE_FORMATTER` (lcms2_internal.h)
pub const FLAGS_CAN_CHANGE_FORMATTER: u32 = 0x02000000;

/// C: `cmsFLAGS_GRIDPOINTS(n)`: grid points for CLUT, stored in bits 16..24.
pub const fn flags_gridpoints(n: u32) -> u32 {
    (n & 0xFF) << 16
}

/// C: `SAMPLER_INSPECT`: the sampler must not write to its output.
pub const SAMPLER_INSPECT: u32 = 0x01000000;

// ---- Error codes (lcms2.h). Numeric twins of `error::ErrorCode`. --------------------------------

/// C: `cmsERROR_UNDEFINED`
pub const ERROR_UNDEFINED: u32 = 0;
/// C: `cmsERROR_FILE`
pub const ERROR_FILE: u32 = 1;
/// C: `cmsERROR_RANGE`
pub const ERROR_RANGE: u32 = 2;
/// C: `cmsERROR_INTERNAL`
pub const ERROR_INTERNAL: u32 = 3;
/// C: `cmsERROR_NULL`
pub const ERROR_NULL: u32 = 4;
/// C: `cmsERROR_READ`
pub const ERROR_READ: u32 = 5;
/// C: `cmsERROR_SEEK`
pub const ERROR_SEEK: u32 = 6;
/// C: `cmsERROR_WRITE`
pub const ERROR_WRITE: u32 = 7;
/// C: `cmsERROR_UNKNOWN_EXTENSION`
pub const ERROR_UNKNOWN_EXTENSION: u32 = 8;
/// C: `cmsERROR_COLORSPACE_CHECK`
pub const ERROR_COLORSPACE_CHECK: u32 = 9;
/// C: `cmsERROR_ALREADY_DEFINED`
pub const ERROR_ALREADY_DEFINED: u32 = 10;
/// C: `cmsERROR_BAD_SIGNATURE`
pub const ERROR_BAD_SIGNATURE: u32 = 11;
/// C: `cmsERROR_CORRUPTION_DETECTED`
pub const ERROR_CORRUPTION_DETECTED: u32 = 12;
/// C: `cmsERROR_NOT_SUITABLE`
pub const ERROR_NOT_SUITABLE: u32 = 13;

// ---- Illuminants (lcms2.h, "Illuminant types for structs below") --------------------------------

/// C: `cmsILLUMINANT_TYPE_UNKNOWN`
pub const ILLUMINANT_TYPE_UNKNOWN: u32 = 0x0000000;
/// C: `cmsILLUMINANT_TYPE_D50`
pub const ILLUMINANT_TYPE_D50: u32 = 0x0000001;
/// C: `cmsILLUMINANT_TYPE_D65`
pub const ILLUMINANT_TYPE_D65: u32 = 0x0000002;
/// C: `cmsILLUMINANT_TYPE_D93`
pub const ILLUMINANT_TYPE_D93: u32 = 0x0000003;
/// C: `cmsILLUMINANT_TYPE_F2`
pub const ILLUMINANT_TYPE_F2: u32 = 0x0000004;
/// C: `cmsILLUMINANT_TYPE_D55`
pub const ILLUMINANT_TYPE_D55: u32 = 0x0000005;
/// C: `cmsILLUMINANT_TYPE_A`
pub const ILLUMINANT_TYPE_A: u32 = 0x0000006;
/// C: `cmsILLUMINANT_TYPE_E`
pub const ILLUMINANT_TYPE_E: u32 = 0x0000007;
/// C: `cmsILLUMINANT_TYPE_F8`
pub const ILLUMINANT_TYPE_F8: u32 = 0x0000008;

// ---- Device attributes (lcms2.h). Not owned by another unit; kept with the other plain defines. ---

/// C: `cmsReflective`
pub const REFLECTIVE: u64 = 0;
/// C: `cmsTransparency`
pub const TRANSPARENCY: u64 = 1;
/// C: `cmsGlossy`
pub const GLOSSY: u64 = 0;
/// C: `cmsMatte`
pub const MATTE: u64 = 2;

// ---- Limits and version --------------------------------------------------------------------------
// MAX_CHANNELS (cmsMAXCHANNELS), MAX_INPUT_DIMENSIONS, MAX_TABLE_TAG and MAX_STAGE_CHANNELS live in
// `types` (core-structs). MAX_ENCODEABLE_* live in `fixed`/`math` (core-numeric).

/// C: `cmsMAX_PATH`
pub const MAX_PATH: usize = 256;
/// C: `MAX_TYPES_IN_LCMS_PLUGIN` (lcms2_plugin.h)
pub const MAX_TYPES_IN_LCMS_PLUGIN: usize = 20;

/// C: `LCMS_VERSION` (2.20 as 2200)
pub const LCMS_VERSION: u32 = 2200;

// ---- Lerp and pack flags (lcms2_plugin.h) --------------------------------------------------------

/// C: `CMS_LERP_FLAGS_16BITS` (the default)
pub const CMS_LERP_FLAGS_16BITS: u32 = 0x0000;
/// C: `CMS_LERP_FLAGS_FLOAT`
pub const CMS_LERP_FLAGS_FLOAT: u32 = 0x0001;
/// C: `CMS_LERP_FLAGS_TRILINEAR` (hint only)
pub const CMS_LERP_FLAGS_TRILINEAR: u32 = 0x0100;
/// C: `CMS_PACK_FLAGS_16BITS`
pub const CMS_PACK_FLAGS_16BITS: u32 = 0x0000;
/// C: `CMS_PACK_FLAGS_FLOAT`
pub const CMS_PACK_FLAGS_FLOAT: u32 = 0x0001;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorCode;

    #[test]
    fn roundtrip() {
        let t = TagSig::from_bytes(*b"bXYZ");
        assert_eq!(t.0, 0x6258595A);
        assert_eq!(t.to_bytes(), *b"bXYZ");
    }

    #[test]
    fn named_consts_match_fourcc() {
        assert_eq!(TagSig::A_TO_B0, TagSig::from_bytes(*b"A2B0"));
        assert_eq!(TagSig::BLUE_COLORANT, TagSig::from_bytes(*b"bXYZ"));
        assert_eq!(TagSig::BLUE_MATRIX_COLUMN, TagSig::BLUE_COLORANT);
        assert_eq!(TagTypeSig::CURVE, TagTypeSig::from_bytes(*b"curv"));
        assert_eq!(TagTypeSig::MHC2, TagTypeSig::from_bytes(*b"MHC2"));
        assert_eq!(ColorSpaceSig::RGB, ColorSpaceSig::from_bytes(*b"RGB "));
        assert_eq!(ColorSpaceSig::YCBCR, ColorSpaceSig::from_bytes(*b"YCbr"));
        assert_eq!(ColorSpaceSig::COLOR_15, ColorSpaceSig::from_bytes(*b"FCLR"));
        assert_eq!(ColorSpaceSig::COLOR_10, ColorSpaceSig::from_bytes(*b"ACLR"));
        assert_eq!(ProfileClassSig::DISPLAY, ProfileClassSig::from_bytes(*b"mntr"));
        assert_eq!(PlatformSig::UNICES, PlatformSig::from_bytes(*b"*nix"));
        assert_eq!(TechnologySig::CRT_DISPLAY, TechnologySig::from_bytes(*b"CRT "));
        assert_eq!(StageSig::C_LUT, StageSig::from_bytes(*b"clut"));
        assert_eq!(StageSig::CLIP_NEGATIVES, StageSig::from_bytes(*b"clp "));
        assert_eq!(CurveSegSig::SEGMENTED_CURVE, CurveSegSig::from_bytes(*b"curf"));
        assert_eq!(StatusSig::STATUS_A, StatusSig::from_bytes(*b"StaA"));
        assert_eq!(StatusSig::DNNP, StatusSig::from_bytes(*b"DNNP"));
        assert_eq!(ImageStateSig::PERCEPTUAL_REFERENCE_MEDIUM_GAMUT, ImageStateSig::from_bytes(*b"prmg"));
    }

    #[test]
    fn error_numbers_match_error_code() {
        assert_eq!(ErrorCode::Undefined as u32, ERROR_UNDEFINED);
        assert_eq!(ErrorCode::File as u32, ERROR_FILE);
        assert_eq!(ErrorCode::Range as u32, ERROR_RANGE);
        assert_eq!(ErrorCode::Internal as u32, ERROR_INTERNAL);
        assert_eq!(ErrorCode::Null as u32, ERROR_NULL);
        assert_eq!(ErrorCode::Read as u32, ERROR_READ);
        assert_eq!(ErrorCode::Seek as u32, ERROR_SEEK);
        assert_eq!(ErrorCode::Write as u32, ERROR_WRITE);
        assert_eq!(ErrorCode::UnknownExtension as u32, ERROR_UNKNOWN_EXTENSION);
        assert_eq!(ErrorCode::ColorspaceCheck as u32, ERROR_COLORSPACE_CHECK);
        assert_eq!(ErrorCode::AlreadyDefined as u32, ERROR_ALREADY_DEFINED);
        assert_eq!(ErrorCode::BadSignature as u32, ERROR_BAD_SIGNATURE);
        assert_eq!(ErrorCode::CorruptionDetected as u32, ERROR_CORRUPTION_DETECTED);
        assert_eq!(ErrorCode::NotSuitable as u32, ERROR_NOT_SUITABLE);
    }

    #[test]
    fn flag_and_intent_values() {
        assert_eq!(FLAGS_NOCACHE, 0x40);
        assert_eq!(FLAGS_COPY_ALPHA, 0x0400_0000);
        assert_eq!(FLAGS_NODEFAULTRESOURCEDEF, 0x0100_0000);
        assert_eq!(flags_gridpoints(17), 17 << 16);
        assert_eq!(flags_gridpoints(0x1FF), 0xFF << 16); // masked to 8 bits
        assert_eq!(INTENT_PRESERVE_K_PLANE_SATURATION, 15);
        assert_eq!(SAMPLER_INSPECT, 0x0100_0000);
        assert_eq!(LCMS_VERSION, 2200);
        assert_eq!(ILLUMINANT_TYPE_F8, 8);
        assert_eq!(CMS_LERP_FLAGS_TRILINEAR, 0x100);
        assert_eq!(CMS_PACK_FLAGS_FLOAT, 1);
        assert_eq!(MAX_PATH, 256);
        assert_eq!(MAX_TYPES_IN_LCMS_PLUGIN, 20);
    }
}
