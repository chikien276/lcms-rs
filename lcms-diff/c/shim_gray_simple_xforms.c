/* Shim TU (unit test-gray-simple-xforms): compiles testbed/testcms2.c unmodified so that the real C checks
 * CheckInputGray, CheckLabInputGray, CheckOutputGray, CheckLabOutputGray, CheckV4gamma, CheckFloatNULLxform,
 * CheckRemoveTag, CheckPlanar8opt, CheckPlanarFloat2int, CheckProofingIntersection, CheckProofingXFORMFloat,
 * CheckProofingXFORM16, CheckGamutCheck and CheckGamutCheckFloats, and the static helpers CheckGray and
 * CheckOutGray, can be called. main() and every non-static symbol of testcms2.c are renamed, because the other
 * shim TUs include the same file.
 *
 * The wrappers return the C verdict (1 = pass). The C check's Fail() text is in gsx_reason(). The gsx_*_xform
 * and gsx_*_run helpers rebuild only the transforms that the C checks build, so that Rust can compare output
 * bytes. C discards those outputs, so the bit-exact comparison has no other source. */
#include <string.h>
#include "lcms2.h"

#define main lcms_gsx_testcms2_main
#define Die lcms_gsx_Die
#define Dot lcms_gsx_Dot
#define Say lcms_gsx_Say
#define Fail lcms_gsx_Fail
#define SubTest lcms_gsx_SubTest
#define ResetFatalError lcms_gsx_ResetFatalError
#define TestMemoryLeaks lcms_gsx_TestMemoryLeaks
#define WatchDogContext lcms_gsx_WatchDogContext
#define PluginMemHandler lcms_gsx_PluginMemHandler
#define DebugMemDontCheckThis lcms_gsx_DebugMemDontCheckThis
#define DumpToneCurve lcms_gsx_DumpToneCurve
#define IsGoodVal lcms_gsx_IsGoodVal
#define IsGoodFixed15_16 lcms_gsx_IsGoodFixed15_16
#define IsGoodFixed8_8 lcms_gsx_IsGoodFixed8_8
#define IsGoodWord lcms_gsx_IsGoodWord
#define IsGoodWordPrec lcms_gsx_IsGoodWordPrec
#define IsOriginalMHC2Matrix lcms_gsx_IsOriginalMHC2Matrix
#define CheckDictionary16 lcms_gsx_CheckDictionary16
#define CheckDictionary24 lcms_gsx_CheckDictionary24
#include "../../littlecms/testbed/testcms2.c"
#undef main

/* ---- the 14 checks of the unit, plus the two static helpers. Each clears the reason buffer first. ---- */

int gsx_check_gray(cmsHTRANSFORM x, cmsUInt8Number g, double L)
{
    ReasonToFailBuffer[0] = 0;
    return CheckGray(x, g, L);
}
int gsx_check_out_gray(cmsHTRANSFORM x, double L, cmsUInt8Number g)
{
    ReasonToFailBuffer[0] = 0;
    return CheckOutGray(x, L, g);
}
int gsx_check_input_gray(void) { ReasonToFailBuffer[0] = 0; return CheckInputGray(); }
int gsx_check_lab_input_gray(void) { ReasonToFailBuffer[0] = 0; return CheckLabInputGray(); }
int gsx_check_output_gray(void) { ReasonToFailBuffer[0] = 0; return CheckOutputGray(); }
int gsx_check_lab_output_gray(void) { ReasonToFailBuffer[0] = 0; return CheckLabOutputGray(); }
int gsx_check_v4gamma(void) { ReasonToFailBuffer[0] = 0; return CheckV4gamma(); }
int gsx_check_float_null_xform(void) { ReasonToFailBuffer[0] = 0; return CheckFloatNULLxform(); }
int gsx_check_remove_tag(void) { ReasonToFailBuffer[0] = 0; return CheckRemoveTag(); }
int gsx_check_planar8opt(void) { ReasonToFailBuffer[0] = 0; return CheckPlanar8opt(); }
int gsx_check_planar_float2int(void) { ReasonToFailBuffer[0] = 0; return CheckPlanarFloat2int(); }
int gsx_check_proofing_intersection(void) { ReasonToFailBuffer[0] = 0; return CheckProofingIntersection(); }
int gsx_check_proofing_xform_float(void) { ReasonToFailBuffer[0] = 0; return CheckProofingXFORMFloat(); }
int gsx_check_proofing_xform16(void) { ReasonToFailBuffer[0] = 0; return CheckProofingXFORM16(); }
int gsx_check_gamut_check(void) { ReasonToFailBuffer[0] = 0; return CheckGamutCheck(); }
int gsx_check_gamut_check_floats(void) { ReasonToFailBuffer[0] = 0; return CheckGamutCheckFloats(); }
const char* gsx_reason(void) { return ReasonToFailBuffer; }

/* ---- transforms built the way the checks build them ---- */

/* kind 0: CheckInputGray (gray 2.2 to Lab), 1: CheckLabInputGray (Lab-PCS gray to Lab),
 * 2: CheckOutputGray (Lab to gray 2.2), 3: CheckLabOutputGray (Lab to Lab-PCS gray). */
cmsHTRANSFORM gsx_gray_xform(int kind)
{
    cmsHPROFILE g, lab;
    cmsHTRANSFORM x;

    g = (kind == 1 || kind == 3) ? Create_GrayLab() : Create_Gray22();
    lab = cmsCreateLab4Profile(NULL);
    if (kind < 2)
        x = cmsCreateTransform(g, TYPE_GRAY_8, lab, TYPE_Lab_DBL, INTENT_RELATIVE_COLORIMETRIC, 0);
    else
        x = cmsCreateTransform(lab, TYPE_Lab_DBL, g, TYPE_GRAY_8, INTENT_RELATIVE_COLORIMETRIC, 0);
    cmsCloseProfile(g);
    cmsCloseProfile(lab);
    return x;
}

/* kind 0: CheckGamutCheckFloats. The caller sets the alarms after creation, as the check does.
 * kind 1: CheckGamutCheck float. kind 2: CheckGamutCheck 16 bits. Both set the alarms before creation. */
cmsHTRANSFORM gsx_gamut_xform(int kind)
{
    cmsHPROFILE hsRGB = cmsCreate_sRGBProfile();
    cmsHPROFILE hAbove = Create_AboveRGB();
    cmsHPROFILE hLab, hNull;
    cmsHTRANSFORM x;
    cmsUInt16Number alarm[16] = { 0xDEAD, 0xBABE, 0xFACE };

    if (kind == 0) {
        hLab = cmsCreateLab4Profile(NULL);
        hNull = cmsCreateNULLProfile();
        x = cmsCreateProofingTransform(hLab, TYPE_Lab_DBL, hNull, TYPE_GRAY_8, hsRGB,
                                       INTENT_RELATIVE_COLORIMETRIC, INTENT_ABSOLUTE_COLORIMETRIC,
                                       cmsFLAGS_GAMUTCHECK);
        cmsCloseProfile(hLab);
        cmsCloseProfile(hNull);
    }
    else if (kind == 1) {
        cmsSetAlarmCodes(alarm);
        x = cmsCreateProofingTransform(hAbove, TYPE_RGB_FLT, hAbove, TYPE_RGB_FLT, hAbove,
                                       INTENT_RELATIVE_COLORIMETRIC, INTENT_RELATIVE_COLORIMETRIC,
                                       cmsFLAGS_GAMUTCHECK);
    }
    else {
        cmsSetAlarmCodes(alarm);
        x = cmsCreateProofingTransform(hAbove, TYPE_RGB_16, hAbove, TYPE_RGB_16, hsRGB,
                                       INTENT_RELATIVE_COLORIMETRIC, INTENT_RELATIVE_COLORIMETRIC,
                                       cmsFLAGS_GAMUTCHECK);
    }
    cmsCloseProfile(hsRGB);
    cmsCloseProfile(hAbove);
    return x;
}

/* The alarm codes as the library default sets them. */
void gsx_set_default_alarms(void)
{
    cmsUInt16Number a[16] = { 0x7F00, 0x7F00, 0x7F00 };
    cmsSetAlarmCodes(a);
}

void gsx_set_alarms(const cmsUInt16Number* a)
{
    cmsSetAlarmCodes(a);
}

/* The CheckFloatNULLxform transform, run on n floats. */
void gsx_null_float_run(const cmsFloat32Number* in, cmsFloat32Number* out, cmsUInt32Number n)
{
    cmsHTRANSFORM x = cmsCreateTransform(NULL, TYPE_GRAY_FLT, NULL, TYPE_GRAY_FLT,
                                         INTENT_PERCEPTUAL, cmsFLAGS_NULLTRANSFORM);
    cmsDoTransform(x, in, out, n);
    cmsDeleteTransform(x);
}

/* The CheckPlanar8opt transform, run on n pixels of planar data. */
void gsx_planar8_run(const cmsUInt8Number* in, cmsUInt8Number* out, cmsUInt32Number n)
{
    cmsHPROFILE aboveRGB = Create_AboveRGB();
    cmsHPROFILE sRGB = cmsCreate_sRGBProfile();
    cmsHTRANSFORM t = cmsCreateTransform(sRGB, TYPE_RGB_8_PLANAR, aboveRGB, TYPE_RGB_8_PLANAR,
                                         INTENT_PERCEPTUAL, 0);
    cmsDoTransform(t, in, out, n);
    cmsDeleteTransform(t);
    cmsCloseProfile(aboveRGB);
    cmsCloseProfile(sRGB);
}

/* The CheckPlanarFloat2int transform, run on n pixels of planar float data. */
void gsx_planar_float2int_run(const cmsFloat32Number* in, cmsUInt16Number* out, cmsUInt32Number n)
{
    cmsHPROFILE sRGB = cmsCreate_sRGBProfile();
    cmsHTRANSFORM t = cmsCreateTransform(sRGB, TYPE_RGB_FLT_PLANAR, sRGB, TYPE_RGB_16_PLANAR,
                                         INTENT_PERCEPTUAL, 0);
    cmsDoTransform(t, in, out, n);
    cmsDeleteTransform(t);
    cmsCloseProfile(sRGB);
}

/* CheckV4gamma's profile, without the file: placeholder, version 4.3, GrayTRC from a 2-entry table. The C check
 * writes it with cmsOpenProfileFromFile("w"), which starts from the same placeholder. */
cmsHPROFILE gsx_v4gamma_profile(void)
{
    cmsUInt16Number Lin[] = { 0, 0xffff };
    cmsToneCurve* g = cmsBuildTabulatedToneCurve16(NULL, 2, Lin);
    cmsHPROFILE h = cmsCreateProfilePlaceholder(NULL);
    cmsSetProfileVersion(h, 4.3);
    cmsWriteTag(h, cmsSigGrayTRCTag, g);
    cmsFreeToneCurve(g);
    return h;
}

/* CheckRemoveTag's profile after the write and the NULL write. The caller saves it and closes it. */
cmsHPROFILE gsx_remove_tag_profile(void)
{
    cmsHPROFILE p = cmsCreate_sRGBProfileTHR(NULL);
    cmsMLU* mlu = cmsMLUalloc(NULL, 1);
    cmsMLUsetASCII(mlu, "en", "US", "bar");
    cmsWriteTag(p, cmsSigDeviceMfgDescTag, mlu);
    cmsMLUfree(mlu);
    cmsWriteTag(p, cmsSigDeviceMfgDescTag, NULL);
    return p;
}
