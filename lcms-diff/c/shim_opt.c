/* Shim TU (unit opt-simple): REPLACES src/cmsopt.c in the build. Exposes the static pre-optimizer helpers
 * (_RemoveElement, _Remove1Op, _Remove2Op, CloseEnoughFloat, isFloatMatrixIdentity, _MultiplyMatrix, PreOptimize)
 * with a ref_ prefix, plus a flattening dump of a pipeline's stage list. Later opt units add their ref_ exports here. */
#include "../../littlecms/src/cmsopt.c"

cmsBool ref_RemoveElement(cmsPipeline* Lut, cmsUInt32Number idx)
{
    cmsStage** pt = &Lut->Elements;
    cmsUInt32Number i;

    for (i = 0; i < idx; i++) {
        if (*pt == NULL) return FALSE;
        pt = &((*pt)->Next);
    }
    if (*pt == NULL) return FALSE;
    _RemoveElement(pt);
    return TRUE;
}

cmsBool ref_Remove1Op(cmsPipeline* Lut, cmsStageSignature op)
{
    return _Remove1Op(Lut, op);
}

cmsBool ref_Remove2Op(cmsPipeline* Lut, cmsStageSignature op1, cmsStageSignature op2)
{
    return _Remove2Op(Lut, op1, op2);
}

cmsBool ref_MultiplyMatrix(cmsPipeline* Lut)
{
    return _MultiplyMatrix(Lut);
}

cmsBool ref_PreOptimize(cmsPipeline* Lut)
{
    return PreOptimize(Lut);
}

cmsBool ref_CloseEnoughFloat(cmsFloat64Number a, cmsFloat64Number b)
{
    return CloseEnoughFloat(a, b);
}

/* m: nine row-major coefficients. */
cmsBool ref_isFloatMatrixIdentity(const cmsFloat64Number* m)
{
    cmsMAT3 a;
    int i;

    for (i = 0; i < 9; i++)
        a.v[i / 3].n[i % 3] = m[i];
    return isFloatMatrixIdentity(&a);
}

/* Flattens the stage list of Lut. Per stage, meta gets 4 words: implements, input channels, output channels and
 * has-offset. vals gets 32 doubles: the first 16 are the matrix coefficients (rows*cols, row-major, zero padded)
 * and the next 16 are the offset (rows entries, zero padded). Non-matrix stages (Type != matf) give zeros.
 * Returns the number of stages. At most cap stages are written. Each stage is taken from the real C data. */
cmsUInt32Number ref_DumpStages(cmsPipeline* Lut, cmsUInt32Number* meta, cmsFloat64Number* vals, cmsUInt32Number cap)
{
    cmsStage* mpe;
    cmsUInt32Number n = 0;
    cmsUInt32Number i, k;

    for (mpe = Lut->Elements; mpe != NULL; mpe = mpe->Next, n++) {
        if (n >= cap) continue;

        meta[4 * n + 0] = (cmsUInt32Number) mpe->Implements;
        meta[4 * n + 1] = mpe->InputChannels;
        meta[4 * n + 2] = mpe->OutputChannels;
        for (k = 0; k < 32; k++)
            vals[32 * n + k] = 0.0;

        if (mpe->Type == cmsSigMatrixElemType) {
            _cmsStageMatrixData* d = (_cmsStageMatrixData*) mpe->Data;
            cmsUInt32Number cnt = mpe->InputChannels * mpe->OutputChannels;

            meta[4 * n + 3] = (d->Offset != NULL) ? 1 : 0;
            for (i = 0; i < cnt && i < 16; i++)
                vals[32 * n + i] = d->Double[i];
            if (d->Offset != NULL) {
                for (i = 0; i < mpe->OutputChannels && i < 16; i++)
                    vals[32 * n + 16 + i] = d->Offset[i];
            }
        }
        else {
            meta[4 * n + 3] = 0;
        }
    }
    return n;
}

/* ---- opt-evaluators-basic (appended; owner opt-evaluators-basic) ---- */
#include <stdlib.h>

/* Tabulated curves (cmsBuildTabulatedToneCurve16) from n consecutive tables of len entries. */
static cmsToneCurve** ref_build_curves(cmsUInt32Number n, cmsUInt32Number len, const cmsUInt16Number* tab)
{
    cmsUInt32Number i;
    cmsToneCurve** g = (cmsToneCurve**) malloc(n * sizeof(cmsToneCurve*));
    for (i = 0; i < n; i++)
        g[i] = cmsBuildTabulatedToneCurve16(NULL, len, tab + (size_t) i * len);
    return g;
}

static void ref_free_curves(cmsToneCurve** g, cmsUInt32Number n)
{
    cmsUInt32Number i;
    for (i = 0; i < n; i++)
        cmsFreeToneCurve(g[i]);
    free(g);
}

/* PrelinOpt16alloc + PrelinEval16 over `count` vectors. dup != 0 runs Prelin16dup first. The CLUT is
 * _cmsComputeInterpParamsEx(ns, nIn, nOut, clut, flags). has_in / has_out == 0 passes NULL curve arrays.
 * cin holds nIn tables of lin entries, cout holds nOut tables of lout entries. Returns 0 when the params fail. */
int ref_prelin16_batch(cmsUInt32Number nIn, cmsUInt32Number nOut, const cmsUInt32Number* ns, cmsUInt32Number flags,
                       const cmsUInt16Number* clut, int has_in, cmsUInt32Number lin, const cmsUInt16Number* cin,
                       int has_out, cmsUInt32Number lout, const cmsUInt16Number* cout, int dup,
                       cmsUInt32Number count, const cmsUInt16Number* in, cmsUInt16Number* out)
{
    cmsInterpParams* p = _cmsComputeInterpParamsEx(NULL, ns, nIn, nOut, (void*) clut, flags);
    cmsToneCurve** ci = NULL;
    cmsToneCurve** co = NULL;
    Prelin16Data* p16;
    cmsUInt32Number k;

    if (p == NULL) return 0;
    if (has_in) ci = ref_build_curves(nIn, lin, cin);
    if (has_out) co = ref_build_curves(nOut, lout, cout);

    p16 = PrelinOpt16alloc(NULL, p, nIn, ci, nOut, co);
    if (dup) {
        Prelin16Data* d = (Prelin16Data*) Prelin16dup(NULL, p16);
        PrelinOpt16free(NULL, p16);
        p16 = d;
    }
    for (k = 0; k < count; k++)
        PrelinEval16(in + (size_t) k * nIn, out + (size_t) k * nOut, p16);

    PrelinOpt16free(NULL, p16);
    if (ci) ref_free_curves(ci, nIn);
    if (co) ref_free_curves(co, nOut);
    _cmsFreeInterpParams(p);
    return 1;
}

/* CLUTEval16 on one vector. Returns 0 when the params cannot be built. */
int ref_CLUTEval16(const cmsUInt32Number* ns, cmsUInt32Number nIn, cmsUInt32Number nOut, cmsUInt32Number flags,
                   const cmsUInt16Number* table, const cmsUInt16Number* in, cmsUInt16Number* out)
{
    cmsInterpParams* p = _cmsComputeInterpParamsEx(NULL, ns, nIn, nOut, (void*) table, flags);
    if (p == NULL) return 0;
    CLUTEval16(in, out, p);
    _cmsFreeInterpParams(p);
    return 1;
}

/* CurvesAlloc over nCurves tabulated curves (len entries each), CurvesDup when dup != 0, then
 * FastEvaluateCurves8 (mode 8) or FastEvaluateCurves16 (any other mode) over `count` vectors. */
void ref_curves_batch(cmsUInt32Number nCurves, cmsUInt32Number nElements, cmsUInt32Number len,
                      const cmsUInt16Number* tab, int mode, int dup, cmsUInt32Number count,
                      const cmsUInt16Number* in, cmsUInt16Number* out)
{
    cmsToneCurve** g = ref_build_curves(nCurves, len, tab);
    Curves16Data* c = CurvesAlloc(NULL, nCurves, nElements, g);
    cmsUInt32Number k;

    if (dup) {
        Curves16Data* d = (Curves16Data*) CurvesDup(NULL, c);
        CurvesFree(NULL, c);
        c = d;
    }
    for (k = 0; k < count; k++) {
        if (mode == 8)
            FastEvaluateCurves8(in + (size_t) k * nCurves, out + (size_t) k * nCurves, c);
        else
            FastEvaluateCurves16(in + (size_t) k * nCurves, out + (size_t) k * nCurves, c);
    }
    CurvesFree(NULL, c);
    ref_free_curves(g, nCurves);
}

/* FastIdentity16 through a pipeline with n channels (the pipeline is its data pointer). */
void ref_FastIdentity16(const cmsUInt16Number* in, cmsUInt16Number* out, cmsUInt32Number n)
{
    cmsPipeline* lut = cmsPipelineAlloc(NULL, n, n);
    FastIdentity16(in, out, lut);
    cmsPipelineFree(lut);
}

/* IsDegenerated on a tabulated curve of len entries. */
int ref_IsDegenerated(cmsUInt32Number len, const cmsUInt16Number* tab)
{
    cmsToneCurve* g = cmsBuildTabulatedToneCurve16(NULL, len, tab);
    int r = IsDegenerated(g);
    cmsFreeToneCurve(g);
    return r;
}

/* AllCurvesAreLinear. kind 0: curve-set stage of nCurves tabulated curves (len entries). kind 1: a 3x3 identity
 * matrix stage, which is not a curve set. */
int ref_AllCurvesAreLinear(int kind, cmsUInt32Number nCurves, cmsUInt32Number len, const cmsUInt16Number* tab)
{
    cmsToneCurve** g;
    cmsStage* s;
    int r;

    if (kind == 1) {
        static const cmsFloat64Number m[9] = { 1, 0, 0, 0, 1, 0, 0, 0, 1 };
        s = cmsStageAllocMatrix(NULL, 3, 3, m, NULL);
        r = AllCurvesAreLinear(s);
        cmsStageFree(s);
        return r;
    }
    g = ref_build_curves(nCurves, len, tab);
    s = cmsStageAllocToneCurves(NULL, nCurves, g);
    r = AllCurvesAreLinear(s);
    cmsStageFree(s);
    ref_free_curves(g, nCurves);
    return r;
}

/* ---- opt-prelin8 (appended; owner opt-prelin8) ---- */
/* PrelinOpt8alloc + PrelinEval8 over `count` vectors. The CLUT is _cmsComputeInterpParamsEx(ns, 3, nOut, clut,
 * flags). has_g == 0 passes NULL curves; otherwise tab holds 3 tables of len entries. dup != 0 runs Prelin8dup.
 * tabs receives X0,Y0,Z0 (3*256 u32) and rtabs rx,ry,rz (3*256 u16). Returns 0 when the params fail. */
int ref_prelin8_batch(const cmsUInt32Number* ns, cmsUInt32Number nOut, cmsUInt32Number flags,
                      const cmsUInt16Number* clut, int has_g, cmsUInt32Number len, const cmsUInt16Number* tab,
                      int dup, cmsUInt32Number count, const cmsUInt16Number* in, cmsUInt16Number* out,
                      cmsUInt32Number* tabs, cmsUInt16Number* rtabs)
{
    cmsInterpParams* p = _cmsComputeInterpParamsEx(NULL, ns, 3, nOut, (void*) clut, flags);
    cmsToneCurve** g = NULL;
    Prelin8Data* p8;
    cmsUInt32Number k, i;

    if (p == NULL) return 0;
    if (has_g) g = ref_build_curves(3, len, tab);

    p8 = PrelinOpt8alloc(NULL, p, g);
    if (dup) {
        Prelin8Data* d = (Prelin8Data*) Prelin8dup(NULL, p8);
        Prelin8free(NULL, p8);
        p8 = d;
    }
    for (i = 0; i < 256; i++) {
        tabs[i] = p8->X0[i]; tabs[256 + i] = p8->Y0[i]; tabs[512 + i] = p8->Z0[i];
        rtabs[i] = p8->rx[i]; rtabs[256 + i] = p8->ry[i]; rtabs[512 + i] = p8->rz[i];
    }
    for (k = 0; k < count; k++)
        PrelinEval8(in + (size_t) k * 3, out + (size_t) k * nOut, p8);

    Prelin8free(NULL, p8);
    if (g) ref_free_curves(g, 3);
    _cmsFreeInterpParams(p);
    return 1;
}

/* ---- opt-join-curves (appended; owner opt-join-curves) ---- */
/* Builds a pipeline of nStages curve-set stages (n channels each, tabulated 16-bit curves of len entries, tables
 * concatenated stage-major then channel-major), runs OptimizeByJoiningCurves, then evaluates the result with
 * cmsPipelineEval16 and cmsPipelineEvalFloat over `count` vectors. Returns the C result (0/1). *flags_io is the
 * dwFlags in/out, *nstages_out the result stage count, *eval_set whether an optimized 16-bit evaluator is set. */
int ref_join_curves(cmsUInt32Number n, cmsUInt32Number nStages, cmsUInt32Number len, const cmsUInt16Number* tab,
                    cmsUInt32Number fmt_in, cmsUInt32Number fmt_out, cmsUInt32Number* flags_io,
                    cmsUInt32Number* nstages_out, cmsUInt32Number count, const cmsUInt16Number* in,
                    cmsUInt16Number* out, const cmsFloat32Number* fin, cmsFloat32Number* fout)
{
    cmsPipeline* lut = cmsPipelineAlloc(NULL, n, n);
    cmsUInt32Number s, k, r;
    int res;

    for (s = 0; s < nStages; s++) {
        cmsToneCurve** g = ref_build_curves(n, len, tab + (size_t) s * n * len);
        cmsPipelineInsertStage(lut, cmsAT_END, cmsStageAllocToneCurves(NULL, n, g));
        ref_free_curves(g, n);
    }
    res = OptimizeByJoiningCurves(&lut, 0, &fmt_in, &fmt_out, flags_io);
    *nstages_out = cmsPipelineStageCount(lut);
    for (k = 0; k < count; k++) {
        cmsPipelineEval16(in + (size_t) k * n, out + (size_t) k * n, lut);
        cmsPipelineEvalFloat(fin + (size_t) k * n, fout + (size_t) k * n, lut);
    }
    (void) r;
    cmsPipelineFree(lut);
    return res;
}

/* ---- opt-resample-support (appended; owner opt-resample-support) ---- */

/* Builds [pre curves][CLUT][post curves] (tabulated 16-bit curves, uniform grid of g nodes). has_pre / has_post == 0
 * skip the curve stages. pre holds nIn tables of lpre entries, post holds nOut tables of lpost entries. */
static cmsPipeline* ref_build_pipe(cmsUInt32Number nIn, cmsUInt32Number nOut, cmsUInt32Number g,
                                   const cmsUInt16Number* clut, int has_pre, cmsUInt32Number lpre,
                                   const cmsUInt16Number* pre, int has_post, cmsUInt32Number lpost,
                                   const cmsUInt16Number* post)
{
    cmsPipeline* p = cmsPipelineAlloc(NULL, nIn, nOut);
    cmsUInt32Number ns[16];
    cmsUInt32Number i;
    for (i = 0; i < 16; i++) ns[i] = g;
    if (has_pre) {
        cmsToneCurve** c = ref_build_curves(nIn, lpre, pre);
        cmsPipelineInsertStage(p, cmsAT_END, cmsStageAllocToneCurves(NULL, nIn, c));
        ref_free_curves(c, nIn);
    }
    cmsPipelineInsertStage(p, cmsAT_END, cmsStageAllocCLut16bitGranular(NULL, ns, nIn, nOut, clut));
    if (has_post) {
        cmsToneCurve** c = ref_build_curves(nOut, lpost, post);
        cmsPipelineInsertStage(p, cmsAT_END, cmsStageAllocToneCurves(NULL, nOut, c));
        ref_free_curves(c, nOut);
    }
    return p;
}

static cmsStage* ref_find_clut(cmsPipeline* p)
{
    cmsStage* s;
    for (s = cmsPipelineGetPtrToFirstStage(p); s != NULL; s = cmsStageNext(s))
        if (cmsStageType(s) == cmsSigCLutElemType) return s;
    return NULL;
}

/* XFormSampler16 over `count` input vectors of the built pipeline. */
void ref_XFormSampler16_batch(cmsUInt32Number nIn, cmsUInt32Number nOut, cmsUInt32Number g, const cmsUInt16Number* clut,
                              int has_pre, cmsUInt32Number lpre, const cmsUInt16Number* pre, int has_post,
                              cmsUInt32Number lpost, const cmsUInt16Number* post, cmsUInt32Number count,
                              const cmsUInt16Number* in, cmsUInt16Number* out)
{
    cmsPipeline* p = ref_build_pipe(nIn, nOut, g, clut, has_pre, lpre, pre, has_post, lpost, post);
    cmsUInt32Number k;
    for (k = 0; k < count; k++)
        XFormSampler16(in + (size_t) k * nIn, out + (size_t) k * nOut, p);
    cmsPipelineFree(p);
}

/* FixWhiteMisalignment on the built pipeline. Writes the (possibly patched) CLUT table to out_tab and returns the result. */
int ref_FixWhiteMisalignment(cmsUInt32Number nIn, cmsUInt32Number nOut, cmsUInt32Number g, const cmsUInt16Number* clut,
                             cmsUInt32Number tab_len, int has_pre, cmsUInt32Number lpre, const cmsUInt16Number* pre,
                             int has_post, cmsUInt32Number lpost, const cmsUInt16Number* post,
                             cmsUInt32Number space_in, cmsUInt32Number space_out, cmsUInt16Number* out_tab)
{
    cmsPipeline* p = ref_build_pipe(nIn, nOut, g, clut, has_pre, lpre, pre, has_post, lpost, post);
    int r = FixWhiteMisalignment(p, (cmsColorSpaceSignature) space_in, (cmsColorSpaceSignature) space_out);
    _cmsStageCLutData* d = (_cmsStageCLutData*) cmsStageData(ref_find_clut(p));
    cmsUInt32Number i;
    for (i = 0; i < tab_len; i++) out_tab[i] = d->Tab.T[i];
    cmsPipelineFree(p);
    return r;
}

/* PatchLUT on a standalone CLUT stage (granular grid ns). Writes the table to out_tab and returns the result. */
int ref_PatchLUT(cmsUInt32Number nIn, cmsUInt32Number nOut, const cmsUInt32Number* ns, const cmsUInt16Number* clut,
                 cmsUInt32Number tab_len, const cmsUInt16Number* at, const cmsUInt16Number* value,
                 cmsUInt16Number* out_tab)
{
    cmsStage* s = cmsStageAllocCLut16bitGranular(NULL, ns, nIn, nOut, clut);
    cmsUInt16Number a[16], v[16];
    _cmsStageCLutData* d;
    cmsUInt32Number i;
    int r;
    for (i = 0; i < 16; i++) { a[i] = i < nIn ? at[i] : 0; v[i] = i < nOut ? value[i] : 0; }
    r = PatchLUT(s, a, v, nOut, nIn);
    d = (_cmsStageCLutData*) cmsStageData(s);
    for (i = 0; i < tab_len; i++) out_tab[i] = d->Tab.T[i];
    cmsStageFree(s);
    return r;
}

int ref_WhitesAreEqual(cmsUInt32Number n, const cmsUInt16Number* w1, const cmsUInt16Number* w2)
{
    cmsUInt16Number a[16], b[16];
    cmsUInt32Number i;
    for (i = 0; i < 16; i++) { a[i] = i < n ? w1[i] : 0; b[i] = i < n ? w2[i] : 0; }
    return WhitesAreEqual(n, a, b);
}

/* SlopeLimiting on a tabulated curve of len entries; writes the resulting table to out. */
void ref_SlopeLimiting(cmsUInt32Number len, const cmsUInt16Number* tab, cmsUInt16Number* out)
{
    cmsToneCurve* g = cmsBuildTabulatedToneCurve16(NULL, len, tab);
    cmsUInt32Number i;
    SlopeLimiting(g);
    for (i = 0; i < len; i++) out[i] = g->Table16[i];
    cmsFreeToneCurve(g);
}

/* ---- opt-resample (appended; owner opt-resample) ---- */
/* OptimizeByResampling on the built pipeline. Afterwards (success or restored source) evaluates `count` inputs through
 * cmsPipelineEval16, reports the stage count, the CLUT table (up to tab_cap entries, its length in *tab_len; the
 * first CLUT stage found) and the updated flags. Returns the optimizer's result. */
int ref_OptimizeByResampling(cmsUInt32Number nIn, cmsUInt32Number nOut, cmsUInt32Number g, const cmsUInt16Number* clut,
                             int has_pre, cmsUInt32Number lpre, const cmsUInt16Number* pre, int has_post,
                             cmsUInt32Number lpost, const cmsUInt16Number* post, cmsUInt32Number intent,
                             cmsUInt32Number inFmt, cmsUInt32Number outFmt, cmsUInt32Number* flags,
                             cmsUInt32Number count, const cmsUInt16Number* in, cmsUInt16Number* out,
                             cmsUInt32Number* nstages, cmsUInt16Number* tab, cmsUInt32Number tab_cap,
                             cmsUInt32Number* tab_len)
{
    cmsPipeline* p = ref_build_pipe(nIn, nOut, g, clut, has_pre, lpre, pre, has_post, lpost, post);
    int r = OptimizeByResampling(&p, intent, &inFmt, &outFmt, flags);
    cmsUInt32Number k, i;
    cmsStage* c;
    for (k = 0; k < count; k++)
        cmsPipelineEval16(in + (size_t) k * nIn, out + (size_t) k * nOut, p);
    *nstages = cmsPipelineStageCount(p);
    c = ref_find_clut(p);
    *tab_len = 0;
    if (c != NULL) {
        _cmsStageCLutData* d = (_cmsStageCLutData*) cmsStageData(c);
        *tab_len = d->nEntries;
        for (i = 0; i < d->nEntries && i < tab_cap; i++) tab[i] = d->Tab.T[i];
    }
    cmsPipelineFree(p);
    return r;
}

/* ---- opt-registry (appended; owner opt-registry) ---- */
/* _cmsOptimizePipeline on the NULL context (no plug-ins). *lut may be replaced by the optimizer, as in C. */
cmsBool ref_OptimizePipeline(cmsPipeline** lut, cmsUInt32Number intent, cmsUInt32Number* in, cmsUInt32Number* out,
                             cmsUInt32Number* flags)
{
    return _cmsOptimizePipeline(NULL, lut, intent, in, out, flags);
}

static cmsBool ref_reg_plugin_a(cmsPipeline** Lut, cmsUInt32Number Intent, cmsUInt32Number* InputFormat,
                                cmsUInt32Number* OutputFormat, cmsUInt32Number* dwFlags)
{
    (void) Lut; (void) Intent; (void) InputFormat; (void) OutputFormat;
    *dwFlags |= 0x1000;
    return TRUE;
}

static cmsBool ref_reg_plugin_b(cmsPipeline** Lut, cmsUInt32Number Intent, cmsUInt32Number* InputFormat,
                                cmsUInt32Number* OutputFormat, cmsUInt32Number* dwFlags)
{
    (void) Lut; (void) Intent; (void) InputFormat; (void) OutputFormat;
    *dwFlags |= 0x2000;
    return TRUE;
}

/* _cmsOptimizePipeline on a fresh context. Plug-in A (sets 0x1000, returns TRUE) is registered first. When use_b
 * is non-zero, plug-in B (sets 0x2000, returns TRUE) is registered second, so B is the newest and runs first. */
cmsBool ref_OptimizePipelinePlugins(int use_b, cmsPipeline** lut, cmsUInt32Number intent, cmsUInt32Number* in,
                                    cmsUInt32Number* out, cmsUInt32Number* flags)
{
    cmsPluginOptimization pa, pb;
    cmsContext ctx;
    cmsBool r;

    memset(&pa, 0, sizeof(pa));
    memset(&pb, 0, sizeof(pb));
    pa.base.Magic = cmsPluginMagicNumber;
    pa.base.ExpectedVersion = 2200;
    pa.base.Type = cmsPluginOptimizationSig;
    pa.base.Next = NULL;
    pa.OptimizePtr = ref_reg_plugin_a;
    pb.base.Magic = cmsPluginMagicNumber;
    pb.base.ExpectedVersion = 2200;
    pb.base.Type = cmsPluginOptimizationSig;
    pb.base.Next = NULL;
    pb.OptimizePtr = ref_reg_plugin_b;
    if (use_b) pa.base.Next = &pb.base;

    ctx = cmsCreateContext(&pa, NULL);
    r = _cmsOptimizePipeline(ctx, lut, intent, in, out, flags);
    cmsDeleteContext(ctx);
    return r;
}

/* Inserts a named-color stage (3 colorants, empty list, 1 -> 3 or 1 -> 3 channels) at the end. */
int ref_insert_named(cmsPipeline* lut, cmsUInt32Number use_pcs)
{
    cmsNAMEDCOLORLIST* nc = cmsAllocNamedColorList(NULL, 2, 3, "", "");
    cmsStage* s;
    int ok;

    if (nc == NULL) return 0;
    s = _cmsStageAllocNamedColor(nc, use_pcs);
    cmsFreeNamedColorList(nc);
    if (s == NULL) return 0;
    ok = cmsPipelineInsertStage(lut, cmsAT_END, s);
    return ok;
}

/* Inserts n tabulated gamma curves (cmsBuildGamma) as one curve-set stage at the end. */
int ref_insert_gamma(cmsPipeline* lut, cmsFloat64Number gamma, cmsUInt32Number n)
{
    cmsToneCurve* g[3];
    cmsUInt32Number i;
    cmsStage* s;
    int ok;

    for (i = 0; i < n; i++)
        g[i] = cmsBuildGamma(NULL, gamma);
    s = cmsStageAllocToneCurves(NULL, n, g);
    for (i = 0; i < n; i++)
        cmsFreeToneCurve(g[i]);
    ok = cmsPipelineInsertStage(lut, cmsAT_END, s);
    return ok;
}

/* ---- opt-matshaper (appended; owner opt-matshaper) ---- */

/* Builds [gamma curves g1][nm matrices][gamma curves g2] (RGB), runs OptimizeMatrixShaper and evaluates the result
 * with cmsPipelineEval16 over `count` vectors. mats holds nm*9 coefficients, offs holds nm*3 offsets, has_off bit k
 * set means matrix k has an offset. Returns the C result. fmts_io = {in, out}. */
int ref_matshaper(const cmsFloat64Number* g1, const cmsFloat64Number* g2, cmsUInt32Number nm,
                  const cmsFloat64Number* mats, const cmsFloat64Number* offs, cmsUInt32Number has_off,
                  cmsUInt32Number* fmts_io, cmsUInt32Number* flags_io, cmsUInt32Number* nstages_out,
                  cmsUInt32Number count, const cmsUInt16Number* in, cmsUInt16Number* out)
{
    cmsPipeline* lut = cmsPipelineAlloc(NULL, 3, 3);
    cmsToneCurve* c[3];
    cmsUInt32Number k, i;
    int res;

    for (i = 0; i < 3; i++) c[i] = cmsBuildGamma(NULL, g1[i]);
    cmsPipelineInsertStage(lut, cmsAT_END, cmsStageAllocToneCurves(NULL, 3, c));
    for (i = 0; i < 3; i++) cmsFreeToneCurve(c[i]);
    for (k = 0; k < nm; k++)
        cmsPipelineInsertStage(lut, cmsAT_END,
            cmsStageAllocMatrix(NULL, 3, 3, mats + 9 * k, (has_off >> k) & 1 ? offs + 3 * k : NULL));
    for (i = 0; i < 3; i++) c[i] = cmsBuildGamma(NULL, g2[i]);
    cmsPipelineInsertStage(lut, cmsAT_END, cmsStageAllocToneCurves(NULL, 3, c));
    for (i = 0; i < 3; i++) cmsFreeToneCurve(c[i]);

    res = OptimizeMatrixShaper(&lut, 0, &fmts_io[0], &fmts_io[1], flags_io);
    *nstages_out = cmsPipelineStageCount(lut);
    for (k = 0; k < count; k++)
        cmsPipelineEval16(in + 3 * (size_t) k, out + 3 * (size_t) k, lut);
    cmsPipelineFree(lut);
    return res;
}

/* ---- opt-linearize (appended; owner opt-linearize) ---- */
/* Builds [pre curves][CLUT][post curves] with 3 channels, runs OptimizeByComputingLinearization directly and dumps
 * the result: return value, flags, stage count, the first-stage curve tables (3 x 4096), the CLUT table (up to
 * clut_cap entries; *clut_len_out is its length) and the cmsPipelineEval16 output of `count` vectors. */
int ref_linearize(cmsUInt32Number g, const cmsUInt16Number* clut, int has_pre, cmsUInt32Number lpre,
                  const cmsUInt16Number* pre, int has_post, cmsUInt32Number lpost, const cmsUInt16Number* post,
                  cmsUInt32Number intent, cmsUInt32Number fmt_in, cmsUInt32Number fmt_out,
                  cmsUInt32Number* flags_io, cmsUInt32Number* nstages_out, cmsUInt16Number* curves_out,
                  cmsUInt16Number* clut_out, cmsUInt32Number clut_cap, cmsUInt32Number* clut_len_out,
                  cmsUInt32Number count, const cmsUInt16Number* in, cmsUInt16Number* out)
{
    cmsPipeline* lut = ref_build_pipe(3, 3, g, clut, has_pre, lpre, pre, has_post, lpost, post);
    cmsPipeline* orig = lut;
    int res = OptimizeByComputingLinearization(&lut, intent, &fmt_in, &fmt_out, flags_io);
    cmsUInt32Number k, i, t;

    *nstages_out = cmsPipelineStageCount(lut);
    *clut_len_out = 0;
    if (res) {
        cmsStage* s0 = cmsPipelineGetPtrToFirstStage(lut);
        cmsStage* sc = ref_find_clut(lut);
        _cmsStageToneCurvesData* d = (_cmsStageToneCurvesData*) cmsStageData(s0);
        _cmsStageCLutData* cd = (_cmsStageCLutData*) cmsStageData(sc);
        for (t = 0; t < 3; t++)
            for (i = 0; i < 4096; i++) curves_out[t * 4096 + i] = d->TheCurves[t]->Table16[i];
        *clut_len_out = cd->nEntries;
        for (i = 0; i < cd->nEntries && i < clut_cap; i++) clut_out[i] = cd->Tab.T[i];
        for (k = 0; k < count; k++) cmsPipelineEval16(in + (size_t) k * 3, out + (size_t) k * 3, lut);
    }
    cmsPipelineFree(lut);
    if (!res) (void) orig;
    return res;
}
