/* Shim TU (unit test-curves-lab): compiles testbed/testcms2.c unmodified and exports the real static checks
 * CheckCurvesOnlyTransforms, CheckFloatLabTransforms, CheckEncodedLabTransforms, CheckStoredIdentities and
 * CheckSeveralLab/CheckOneLab (with the MaxDE global). Non-static symbols are renamed (lcms_cl_*) so the TU can
 * coexist with the other shims that include the same file. */
#include <string.h>
#include "lcms2.h"

#define main lcms_cl_testcms2_main
#define Die lcms_cl_Die
#define Dot lcms_cl_Dot
#define Say lcms_cl_Say
#define Fail lcms_cl_Fail
#define SubTest lcms_cl_SubTest
#define ResetFatalError lcms_cl_ResetFatalError
#define TestMemoryLeaks lcms_cl_TestMemoryLeaks
#define WatchDogContext lcms_cl_WatchDogContext
#define PluginMemHandler lcms_cl_PluginMemHandler
#define DebugMemDontCheckThis lcms_cl_DebugMemDontCheckThis
#define DumpToneCurve lcms_cl_DumpToneCurve
#define IsGoodVal lcms_cl_IsGoodVal
#define IsGoodFixed15_16 lcms_cl_IsGoodFixed15_16
#define IsGoodFixed8_8 lcms_cl_IsGoodFixed8_8
#define IsGoodWord lcms_cl_IsGoodWord
#define IsGoodWordPrec lcms_cl_IsGoodWordPrec
#define IsOriginalMHC2Matrix lcms_cl_IsOriginalMHC2Matrix
#define CheckDictionary16 lcms_cl_CheckDictionary16
#define CheckDictionary24 lcms_cl_CheckDictionary24
#include "../../littlecms/testbed/testcms2.c"
#undef main

int cl_curves_only(void) { ReasonToFailBuffer[0] = 0; return CheckCurvesOnlyTransforms(); }
int cl_float_lab(void) { ReasonToFailBuffer[0] = 0; return CheckFloatLabTransforms(); }
int cl_encoded_lab(void) { ReasonToFailBuffer[0] = 0; return CheckEncodedLabTransforms(); }
int cl_stored_identities(void) { ReasonToFailBuffer[0] = 0; return CheckStoredIdentities(); }
int cl_several_lab(cmsHTRANSFORM x) { ReasonToFailBuffer[0] = 0; return CheckSeveralLab(x); }
double cl_max_de(void) { return MaxDE; }
const char* cl_reason(void) { return ReasonToFailBuffer; }
