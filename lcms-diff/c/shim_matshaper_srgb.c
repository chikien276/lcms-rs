/* Shim TU (unit test-matshaper-srgb): compiles testbed/testcms2.c unmodified so the real static
 * CheckMatrixShaperXFORMFloat/16/8, Chack_sRGB_Float, GetProfileRGBPrimaries, CheckRGBPrimaries and
 * CheckOneRGB_f can be called. External symbols of testcms2.c are renamed (prefix lcms_ms_) so this TU
 * coexists with the other shims that include the same file. */
#include <string.h>
#include "lcms2.h"

#define main lcms_ms_testcms2_main
#define Die lcms_ms_Die
#define Dot lcms_ms_Dot
#define Say lcms_ms_Say
#define Fail lcms_ms_Fail
#define SubTest lcms_ms_SubTest
#define ResetFatalError lcms_ms_ResetFatalError
#define TestMemoryLeaks lcms_ms_TestMemoryLeaks
#define WatchDogContext lcms_ms_WatchDogContext
#define PluginMemHandler lcms_ms_PluginMemHandler
#define DebugMemDontCheckThis lcms_ms_DebugMemDontCheckThis
#define DumpToneCurve lcms_ms_DumpToneCurve
#define IsGoodVal lcms_ms_IsGoodVal
#define IsGoodFixed15_16 lcms_ms_IsGoodFixed15_16
#define IsGoodFixed8_8 lcms_ms_IsGoodFixed8_8
#define IsGoodWord lcms_ms_IsGoodWord
#define IsGoodWordPrec lcms_ms_IsGoodWordPrec
#define IsOriginalMHC2Matrix lcms_ms_IsOriginalMHC2Matrix
#define CheckDictionary16 lcms_ms_CheckDictionary16
#define CheckDictionary24 lcms_ms_CheckDictionary24
#include "../../littlecms/testbed/testcms2.c"
#undef main

#define MS_WRAP(name, call) int name(void) { ReasonToFailBuffer[0] = 0; MaxErr = 0.0; return call; }
MS_WRAP(ms_matshaper_float, CheckMatrixShaperXFORMFloat())
MS_WRAP(ms_matshaper_16, CheckMatrixShaperXFORM16())
MS_WRAP(ms_matshaper_8, CheckMatrixShaperXFORM8())
MS_WRAP(ms_srgb_float, Chack_sRGB_Float())
MS_WRAP(ms_rgb_primaries, CheckRGBPrimaries())

int ms_check_one_rgb_f(cmsHTRANSFORM x, int R, int G, int B, double X, double Y, double Z, double err)
{
    ReasonToFailBuffer[0] = 0;
    return CheckOneRGB_f(x, R, G, B, X, Y, Z, err);
}
/* out: 9 doubles, XYZ of the red, green, blue primaries. */
int ms_get_primaries(cmsHPROFILE h, unsigned int intent, double* out)
{
    cmsCIEXYZTRIPLE t;
    if (!GetProfileRGBPrimaries(h, &t, intent)) return 0;
    out[0] = t.Red.X; out[1] = t.Red.Y; out[2] = t.Red.Z;
    out[3] = t.Green.X; out[4] = t.Green.Y; out[5] = t.Green.Z;
    out[6] = t.Blue.X; out[7] = t.Blue.Y; out[8] = t.Blue.Z;
    return 1;
}
const char* ms_reason(void) { return ReasonToFailBuffer; }
double ms_max_err(void) { return MaxErr; }
