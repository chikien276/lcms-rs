/* Shim TU (unit test-plugin-opt-intent-xform): the optimization, rendering-intent and full-transform
 * plug-ins of testbed/testplugin.c (FastEvaluateCurves, MyOptimize, MyNewIntent, TrancendentalTransform,
 * TransformFactory and the plug-in samples), copied verbatim. poi_gray8() / poi_rgb8() are the bodies of
 * CheckOptimizationPlugin / CheckIntentPlugin / CheckTransformPlugin, parameterised. */
#include "lcms2.h"
#include "lcms2_plugin.h"

static void FastEvaluateCurves(CMSREGISTER const cmsUInt16Number In[], CMSREGISTER cmsUInt16Number Out[],
                               CMSREGISTER const void* Data)
{
    Out[0] = In[0];
}

static cmsBool MyOptimize(cmsPipeline** Lut, cmsUInt32Number Intent, cmsUInt32Number* InputFormat,
                          cmsUInt32Number* OutputFormat, cmsUInt32Number* dwFlags)
{
    cmsStage* mpe;
    _cmsStageToneCurvesData* Data;
    for (mpe = cmsPipelineGetPtrToFirstStage(*Lut); mpe != NULL; mpe = cmsStageNext(mpe)) {
        if (cmsStageType(mpe) != cmsSigCurveSetElemType) return FALSE;
        Data = (_cmsStageToneCurvesData*) cmsStageData(mpe);
        if (Data ->nCurves != 1) return FALSE;
        if (cmsEstimateGamma(Data->TheCurves[0], 0.1) > 1.0) return FALSE;
    }
    *dwFlags |= cmsFLAGS_NOCACHE;
    _cmsPipelineSetOptimizationParameters(*Lut, FastEvaluateCurves, NULL, NULL, NULL);
    return TRUE;
}

static cmsPluginOptimization OptimizationPluginSample = {
    {cmsPluginMagicNumber, 2060, cmsPluginOptimizationSig, NULL}, MyOptimize };

#define INTENT_DECEPTIVE   300

static cmsPipeline* MyNewIntent(cmsContext ContextID, cmsUInt32Number nProfiles, cmsUInt32Number TheIntents[],
                                cmsHPROFILE hProfiles[], cmsBool BPC[], cmsFloat64Number AdaptationStates[],
                                cmsUInt32Number dwFlags)
{
    cmsPipeline* Result;
    cmsUInt32Number ICCIntents[256];
    cmsUInt32Number i;

    for (i=0; i < nProfiles; i++)
        ICCIntents[i] = (TheIntents[i] == INTENT_DECEPTIVE) ? INTENT_PERCEPTUAL : TheIntents[i];

    if (cmsGetColorSpace(hProfiles[0]) != cmsSigGrayData ||
        cmsGetColorSpace(hProfiles[nProfiles-1]) != cmsSigGrayData)
        return _cmsDefaultICCintents(ContextID, nProfiles, ICCIntents, hProfiles, BPC, AdaptationStates, dwFlags);

    Result = cmsPipelineAlloc(ContextID, 1, 1);
    if (Result == NULL) return NULL;
    cmsPipelineInsertStage(Result, cmsAT_BEGIN, cmsStageAllocIdentity(ContextID, 1));
    return Result;
}

static cmsPluginRenderingIntent IntentPluginSample = {
    {cmsPluginMagicNumber, 2060, cmsPluginRenderingIntentSig, NULL},
    INTENT_DECEPTIVE, MyNewIntent, "bypass gray to gray rendering intent" };

static void TrancendentalTransform(struct _cmstransform_struct * CMM, const void* InputBuffer,
                                   void* OutputBuffer, cmsUInt32Number Size, cmsUInt32Number Stride)
{
    cmsUInt32Number i;
    for (i=0; i < Size; i++) ((cmsUInt8Number*) OutputBuffer)[i] = 0x42;
}

static cmsBool TransformFactory(_cmsTransformFn* xformPtr, void** UserData, _cmsFreeUserDataFn* FreePrivateDataFn,
                                cmsPipeline** Lut, cmsUInt32Number* InputFormat, cmsUInt32Number* OutputFormat,
                                cmsUInt32Number* dwFlags)
{
    if (*OutputFormat == TYPE_GRAY_8) {
        *xformPtr = TrancendentalTransform;
        return TRUE;
    }
    return FALSE;
}

static cmsPluginTransform FullTransformPluginSample = {
    { cmsPluginMagicNumber, 2060, cmsPluginTransformSig, NULL}, { TransformFactory } };

static cmsContext make_ctx(int plugin)
{
    cmsContext ctx = cmsCreateContext(NULL, NULL);
    cmsContext cpy, cpy2;
    if (plugin == 1) cmsPluginTHR(ctx, &OptimizationPluginSample);
    if (plugin == 2) cmsPluginTHR(ctx, &IntentPluginSample);
    if (plugin == 3) cmsPluginTHR(ctx, &FullTransformPluginSample);
    cpy = cmsDupContext(ctx, NULL);
    cpy2 = cmsDupContext(cpy, NULL);
    cmsDeleteContext(ctx);
    cmsDeleteContext(cpy);
    return cpy2;
}

/* plugin: 0 none, 1 optimization, 2 intent, 3 full transform. g2 < 0: reuse the first profile. Returns 1 on success. */
int poi_gray8(int plugin, double g1, double g2, unsigned intent, const unsigned char* in, unsigned char* out,
              unsigned n)
{
    cmsContext ctx = make_ctx(plugin);
    cmsToneCurve* l1 = cmsBuildGamma(ctx, g1);
    cmsToneCurve* l2 = NULL;
    cmsHPROFILE h1 = cmsCreateLinearizationDeviceLinkTHR(ctx, cmsSigGrayData, &l1);
    cmsHPROFILE h2 = h1;
    cmsHTRANSFORM x;
    int ok;
    if (g2 >= 0) {
        l2 = cmsBuildGamma(ctx, g2);
        h2 = cmsCreateLinearizationDeviceLinkTHR(ctx, cmsSigGrayData, &l2);
    }
    cmsFreeToneCurve(l1);
    if (l2) cmsFreeToneCurve(l2);
    x = cmsCreateTransformTHR(ctx, h1, TYPE_GRAY_8, h2, TYPE_GRAY_8, intent, 0);
    ok = x != NULL;
    if (ok) { cmsDoTransform(x, in, out, n); cmsDeleteTransform(x); }
    cmsCloseProfile(h1);
    if (h2 != h1) cmsCloseProfile(h2);
    cmsDeleteContext(ctx);
    return ok;
}

int poi_rgb8(int plugin, unsigned intent, const unsigned char* in, unsigned char* out, unsigned n)
{
    cmsContext ctx = make_ctx(plugin);
    cmsHPROFILE p = cmsCreate_sRGBProfileTHR(ctx);
    cmsHTRANSFORM x = cmsCreateTransformTHR(ctx, p, TYPE_RGB_8, p, TYPE_RGB_8, intent, 0);
    int ok = x != NULL;
    if (ok) { cmsDoTransform(x, in, out, n); cmsDeleteTransform(x); }
    cmsCloseProfile(p);
    cmsDeleteContext(ctx);
    return ok;
}
