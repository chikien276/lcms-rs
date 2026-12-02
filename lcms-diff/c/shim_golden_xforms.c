/* Shim TU (unit test-exact-golden-xforms): compiles testbed/testcms2.c unmodified so the real static C checks
 * CheckMatrixSimplify, CheckTransformLineStride, CheckPlanarHalf2int8, CheckPlanarLabDoubleFrom16, CheckSE,
 * Check_sRGB_Rountrips, CheckCenteringOfLab, CheckIntToFloatTransform and CheckSaveLinearizationDevicelink can be
 * called. Non-static symbols are renamed (prefix lcms_ge_) because other shims include the same file.
 * The checks open "ibm-t61.icc" / "test4.icc" relative to the working directory, so ge_chdir() is provided. */
#include <string.h>
#include <unistd.h>
#include "lcms2.h"

#define main lcms_ge_testcms2_main
#define Die lcms_ge_Die
#define Dot lcms_ge_Dot
#define Say lcms_ge_Say
#define Fail lcms_ge_Fail
#define SubTest lcms_ge_SubTest
#define ResetFatalError lcms_ge_ResetFatalError
#define TestMemoryLeaks lcms_ge_TestMemoryLeaks
#define WatchDogContext lcms_ge_WatchDogContext
#define PluginMemHandler lcms_ge_PluginMemHandler
#define DebugMemDontCheckThis lcms_ge_DebugMemDontCheckThis
#define DumpToneCurve lcms_ge_DumpToneCurve
#define IsGoodVal lcms_ge_IsGoodVal
#define IsGoodFixed15_16 lcms_ge_IsGoodFixed15_16
#define IsGoodFixed8_8 lcms_ge_IsGoodFixed8_8
#define IsGoodWord lcms_ge_IsGoodWord
#define IsGoodWordPrec lcms_ge_IsGoodWordPrec
#define IsOriginalMHC2Matrix lcms_ge_IsOriginalMHC2Matrix
#define CheckDictionary16 lcms_ge_CheckDictionary16
#define CheckDictionary24 lcms_ge_CheckDictionary24
#include "../../littlecms/testbed/testcms2.c"
#undef main

int ge_chdir(const char* dir) { return chdir(dir); }

#define GE_WRAP(name, fn) int name(void) { ReasonToFailBuffer[0] = 0; return fn(); }
GE_WRAP(ge_matrix_simplify, CheckMatrixSimplify)
GE_WRAP(ge_line_stride, CheckTransformLineStride)
GE_WRAP(ge_planar_half2int8, CheckPlanarHalf2int8)
GE_WRAP(ge_planar_lab_double, CheckPlanarLabDoubleFrom16)
GE_WRAP(ge_se, CheckSE)
GE_WRAP(ge_srgb_roundtrips, Check_sRGB_Rountrips)
GE_WRAP(ge_centering_of_lab, CheckCenteringOfLab)
GE_WRAP(ge_int_to_float, CheckIntToFloatTransform)
GE_WRAP(ge_save_linearization, CheckSaveLinearizationDevicelink)
const char* ge_reason(void) { return ReasonToFailBuffer; }
double ge_distance(const unsigned short* a, const unsigned short* b) { return distance(a, b); }
cmsHPROFILE ge_above_rgb(void) { return Create_AboveRGB(); }
