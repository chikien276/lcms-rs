/* Shim TU (unit test-xform-helpers): compiles testbed/testcms2.c unmodified so that the real C sweeps
 * Check8linearXFORM, Compare8bitXFORM, Check16linearXFORM, Compare16bitXFORM, CheckFloatlinearXFORM and
 * CompareFloatXFORM (static) can be called. Its main() is renamed. Every other external symbol of
 * testcms2.c is renamed too, because shim_profile_creation.c includes the same file and the two objects
 * are linked into one archive. The wrappers return the C verdict (1 = pass) and, on failure, the text
 * the C Fail() wrote. */
#include <string.h>
#include "lcms2.h"

#define main lcms_xh_testcms2_main
#define Die lcms_xh_Die
#define Dot lcms_xh_Dot
#define Say lcms_xh_Say
#define Fail lcms_xh_Fail
#define SubTest lcms_xh_SubTest
#define ResetFatalError lcms_xh_ResetFatalError
#define TestMemoryLeaks lcms_xh_TestMemoryLeaks
#define WatchDogContext lcms_xh_WatchDogContext
#define PluginMemHandler lcms_xh_PluginMemHandler
#define DebugMemDontCheckThis lcms_xh_DebugMemDontCheckThis
#define DumpToneCurve lcms_xh_DumpToneCurve
#define IsGoodVal lcms_xh_IsGoodVal
#define IsGoodFixed15_16 lcms_xh_IsGoodFixed15_16
#define IsGoodFixed8_8 lcms_xh_IsGoodFixed8_8
#define IsGoodWord lcms_xh_IsGoodWord
#define IsGoodWordPrec lcms_xh_IsGoodWordPrec
#define IsOriginalMHC2Matrix lcms_xh_IsOriginalMHC2Matrix
#define CheckDictionary16 lcms_xh_CheckDictionary16
#define CheckDictionary24 lcms_xh_CheckDictionary24
#include "../../littlecms/testbed/testcms2.c"
#undef main

/* Each wrapper clears the C fail buffer first, so a pass leaves an empty reason. */
int xh_check8(cmsHTRANSFORM x, int n)
{
    ReasonToFailBuffer[0] = 0;
    return Check8linearXFORM(x, n);
}
int xh_compare8(cmsHTRANSFORM a, cmsHTRANSFORM b, int n)
{
    ReasonToFailBuffer[0] = 0;
    return Compare8bitXFORM(a, b, n);
}
int xh_check16(cmsHTRANSFORM x, int n)
{
    ReasonToFailBuffer[0] = 0;
    return Check16linearXFORM(x, n);
}
int xh_compare16(cmsHTRANSFORM a, cmsHTRANSFORM b, int n)
{
    ReasonToFailBuffer[0] = 0;
    return Compare16bitXFORM(a, b, n);
}
int xh_checkfloat(cmsHTRANSFORM x, int n)
{
    ReasonToFailBuffer[0] = 0;
    MaxErr = 0.0;
    return CheckFloatlinearXFORM(x, n);
}
int xh_comparefloat(cmsHTRANSFORM a, cmsHTRANSFORM b, int n)
{
    ReasonToFailBuffer[0] = 0;
    MaxErr = 0.0;
    return CompareFloatXFORM(a, b, n);
}
const char* xh_reason(void) { return ReasonToFailBuffer; }
double xh_max_err(void) { return MaxErr; }
