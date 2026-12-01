/* Shim TU (unit test-plugin-interp-curves): the interpolation and parametric-curve plug-ins of
 * testbed/testplugin.c (Fake1Dfloat, Fake3D16, my_Interpolators_Factory, my_fns, my_fns2, Rec709Math),
 * copied verbatim, plus drivers that build the same context chains as CheckInterp1DPlugin,
 * CheckInterp3DPlugin and CheckParametricCurvePlugin. Symbols are prefixed pic_. */
#include <math.h>
#include <string.h>
#include "lcms2.h"
#include "lcms2_plugin.h"

#ifndef M_PI
#define M_PI 3.14159265358979323846
#endif

static void Fake1Dfloat(const cmsFloat32Number Value[], cmsFloat32Number Output[], const cmsInterpParams* p)
{
    cmsFloat32Number val2;
    int cell;
    const cmsFloat32Number* LutTable = (const cmsFloat32Number*) p->Table;
    if (Value[0] >= 1.0) { Output[0] = LutTable[p->Domain[0]]; return; }
    val2 = p->Domain[0] * Value[0];
    cell = (int) floor(val2);
    Output[0] = LutTable[cell];
}

static void Fake3D16(CMSREGISTER const cmsUInt16Number Input[], CMSREGISTER cmsUInt16Number Output[],
                     CMSREGISTER const struct _cms_interp_struc* p)
{
    Output[0] = 0xFFFF - Input[2];
    Output[1] = 0xFFFF - Input[1];
    Output[2] = 0xFFFF - Input[0];
}

static cmsInterpFunction my_Interpolators_Factory(cmsUInt32Number nIn, cmsUInt32Number nOut, cmsUInt32Number dwFlags)
{
    cmsInterpFunction Interpolation;
    cmsBool IsFloat = (dwFlags & CMS_LERP_FLAGS_FLOAT);
    memset(&Interpolation, 0, sizeof(Interpolation));
    if (nIn == 1 && nOut == 1 && IsFloat) Interpolation.LerpFloat = Fake1Dfloat;
    else if (nIn == 3 && nOut == 3 && !IsFloat) Interpolation.Lerp16 = Fake3D16;
    return Interpolation;
}

static cmsPluginInterpolation InterpPluginSample = {
    { cmsPluginMagicNumber, 2060, cmsPluginInterpolationSig, NULL }, my_Interpolators_Factory };

#define TYPE_SIN  1000
#define TYPE_COS  1010
#define TYPE_TAN  1020
#define TYPE_709  709

static cmsFloat64Number my_fns(cmsInt32Number Type, const cmsFloat64Number Params[], cmsFloat64Number R)
{
    cmsFloat64Number Val;
    switch (Type) {
    case TYPE_SIN:  Val = Params[0]* sin(R * M_PI); break;
    case -TYPE_SIN: Val = asin(R) / (M_PI * Params[0]); break;
    case TYPE_COS:  Val = Params[0]* cos(R * M_PI); break;
    case -TYPE_COS: Val = acos(R) / (M_PI * Params[0]); break;
    default: return -1.0;
    }
    return Val;
}

static cmsFloat64Number my_fns2(cmsInt32Number Type, const cmsFloat64Number Params[], cmsFloat64Number R)
{
    cmsFloat64Number Val;
    switch (Type) {
    case TYPE_TAN:  Val = Params[0]* tan(R * M_PI); break;
    case -TYPE_TAN: Val = atan(R) / (M_PI * Params[0]); break;
    default: return -1.0;
    }
    return Val;
}

static double Rec709Math(int Type, const double Params[], double R)
{
    double Fun = 0;
    switch (Type) {
    case 709:
        if (R <= (Params[3]*Params[4])) Fun = R / Params[3];
        else Fun = pow(((R - Params[2])/Params[1]), Params[0]);
        break;
    case -709:
        if (R <= Params[4]) Fun = R * Params[3];
        else Fun = Params[1] * pow(R, (1/Params[0])) + Params[2];
        break;
    }
    return Fun;
}

static cmsPluginParametricCurves Rec709Plugin = {
    { cmsPluginMagicNumber, 2060, cmsPluginParametricCurveSig, NULL }, 1, {TYPE_709}, {5}, Rec709Math };
static cmsPluginParametricCurves CurvePluginSample = {
    { cmsPluginMagicNumber, 2060, cmsPluginParametricCurveSig, NULL }, 2, { TYPE_SIN, TYPE_COS }, { 1, 1 }, my_fns };
static cmsPluginParametricCurves CurvePluginSample2 = {
    { cmsPluginMagicNumber, 2060, cmsPluginParametricCurveSig, NULL }, 1, { TYPE_TAN }, { 1 }, my_fns2 };

/* 1D float tabulated curve evaluated at xs[0..n). use_plugin selects the CheckInterp1DPlugin ctx chain
 * (plugin on ctx, curve built in a dup) or the default context. Returns 1 on success. */
int pic_interp1d(int use_plugin, const float* tab, unsigned nentries, const float* xs, float* out, unsigned n)
{
    cmsContext ctx = NULL, cpy = NULL;
    cmsToneCurve* c;
    unsigned i;
    if (use_plugin) {
        ctx = cmsCreateContext(NULL, NULL);
        cmsPluginTHR(ctx, &InterpPluginSample);
        cpy = cmsDupContext(ctx, NULL);
    }
    c = cmsBuildTabulatedToneCurveFloat(cpy, nentries, tab);
    if (c == NULL) { if (ctx) { cmsDeleteContext(ctx); cmsDeleteContext(cpy); } return 0; }
    for (i = 0; i < n; i++) out[i] = cmsEvalToneCurveFloat(c, xs[i]);
    cmsFreeToneCurve(c);
    if (ctx) { cmsDeleteContext(ctx); cmsDeleteContext(cpy); }
    return 1;
}

/* 3->3 16-bit CLUT (2 grid points) pipeline, evaluated at ins (n triples). */
int pic_interp3d(int use_plugin, const unsigned short* table24, const unsigned short* ins, unsigned short* outs, unsigned n)
{
    cmsContext ctx = NULL;
    cmsPipeline* p;
    cmsStage* clut;
    unsigned i;
    if (use_plugin) {
        ctx = cmsCreateContext(NULL, NULL);
        cmsPluginTHR(ctx, &InterpPluginSample);
    }
    p = cmsPipelineAlloc(ctx, 3, 3);
    clut = cmsStageAllocCLut16bit(ctx, 2, 3, 3, table24);
    if (p == NULL || clut == NULL) return 0;
    cmsPipelineInsertStage(p, cmsAT_BEGIN, clut);
    for (i = 0; i < n; i++) cmsPipelineEval16(ins + 3*i, outs + 3*i, p);
    cmsPipelineFree(p);
    if (ctx) cmsDeleteContext(ctx);
    return 1;
}

/* CheckParametricCurvePlugin context chain. Builds the curve of `type` (params, 5 used for 709) in cpy2
 * (which has all three plug-ins), optionally reversed, and evaluates it at xs. Returns 1 when evaluated,
 * 0 when the curve could not be built. */
int pic_param(int type, const double* params, int reverse, const float* xs, float* out, unsigned n)
{
    cmsContext ctx = cmsCreateContext(NULL, NULL), cpy, cpy2;
    cmsToneCurve *c, *r = NULL;
    unsigned i;
    int rc = 0;
    cmsPluginTHR(ctx, &CurvePluginSample);
    cpy = cmsDupContext(ctx, NULL);
    cmsPluginTHR(cpy, &CurvePluginSample2);
    cpy2 = cmsDupContext(cpy, NULL);
    cmsPluginTHR(cpy2, &Rec709Plugin);
    c = cmsBuildParametricToneCurve(cpy2, type, params);
    if (c != NULL) {
        const cmsToneCurve* e = c;
        if (reverse) { r = cmsReverseToneCurve(c); e = r; }
        if (e != NULL) {
            for (i = 0; i < n; i++) out[i] = cmsEvalToneCurveFloat(e, xs[i]);
            rc = 1;
        }
        if (r) cmsFreeToneCurve(r);
        cmsFreeToneCurve(c);
    }
    cmsDeleteContext(ctx); cmsDeleteContext(cpy); cmsDeleteContext(cpy2);
    return rc;
}

/* Layering check: can `type` be built in ctx level 0 (SIN/COS), 1 (+TAN) or 2 (+709)? */
int pic_param_builds(int level, int type)
{
    cmsContext ctx = cmsCreateContext(NULL, NULL), cpy, cpy2, use;
    double p[10] = {1,1,1,1,1,0,0,0,0,0};
    cmsToneCurve* c;
    int ok;
    cmsPluginTHR(ctx, &CurvePluginSample);
    cpy = cmsDupContext(ctx, NULL);
    cmsPluginTHR(cpy, &CurvePluginSample2);
    cpy2 = cmsDupContext(cpy, NULL);
    cmsPluginTHR(cpy2, &Rec709Plugin);
    use = level == 0 ? ctx : level == 1 ? cpy : cpy2;
    c = cmsBuildParametricToneCurve(use, type, p);
    ok = c != NULL;
    if (c) cmsFreeToneCurve(c);
    cmsDeleteContext(ctx); cmsDeleteContext(cpy); cmsDeleteContext(cpy2);
    return ok;
}
