/* Shim TU: REPLACES src/cmsxform.c in the build. Unit xform-runners: builds a _cmsTRANSFORM by hand (no profile
 * linking) from a CLUT pipeline and the stock formatters, selects one of the static kernels, and runs it through
 * the public cmsDoTransform* entry points. */
#include "../../littlecms/src/cmsxform.c"

/* kind: 0 Float, 1 NullFloat, 2 Null, 3 Precalculated, 4 PrecalculatedGamutCheck, 5 Cached, 6 CachedGamutCheck.
 * api: 0 cmsDoTransformLineStride, 1 cmsDoTransform (ppl = Size), 2 cmsDoTransformStride (bpp_in = Stride).
 * gtab == NULL means no gamut pipeline. cache_seed != 0 seeds CacheOut like cmsCreateExtendedTransform.
 * Returns 0 on success, nonzero when a formatter is missing. */
int ref_xform_run(cmsContext ctx, int kind, cmsUInt32Number flags, cmsUInt32Number infmt, cmsUInt32Number outfmt,
                  cmsUInt32Number nin, cmsUInt32Number nout, cmsUInt32Number grid, const cmsUInt16Number* tab,
                  cmsUInt32Number ggrid, const cmsUInt16Number* gtab,
                  const void* in, void* out, cmsUInt32Number ppl, cmsUInt32Number lines,
                  cmsUInt32Number bli, cmsUInt32Number blo, cmsUInt32Number bpi, cmsUInt32Number bpo,
                  int api, int cache_seed)
{
    _cmsTRANSFORM p;
    cmsPipeline* lut = cmsPipelineAlloc(ctx, nin, nout);
    cmsPipeline* gc = NULL;
    int float_kernel = (kind == 0 || kind == 1);
    cmsFormatter fi, fo;

    memset(&p, 0, sizeof(p));
    cmsPipelineInsertStage(lut, cmsAT_END, cmsStageAllocCLut16bit(ctx, grid, nin, nout, tab));
    if (gtab != NULL) {
        gc = cmsPipelineAlloc(ctx, nin, 1);
        cmsPipelineInsertStage(gc, cmsAT_END, cmsStageAllocCLut16bit(ctx, ggrid, nin, 1, gtab));
    }
    p.ContextID = ctx;
    p.InputFormat = infmt;
    p.OutputFormat = outfmt;
    p.dwOriginalFlags = flags;
    p.Lut = lut;
    p.GamutCheck = gc;

    if (float_kernel) {
        fi = _cmsGetFormatter(ctx, infmt, cmsFormatterInput, CMS_PACK_FLAGS_FLOAT);
        fo = _cmsGetFormatter(ctx, outfmt, cmsFormatterOutput, CMS_PACK_FLAGS_FLOAT);
        p.FromInputFloat = fi.FmtFloat;
        p.ToOutputFloat = fo.FmtFloat;
        if (!p.FromInputFloat || !p.ToOutputFloat) return 1;
    }
    else {
        if (infmt == 0 && outfmt == 0) {
            p.FromInput = UnrollNothing;
            p.ToOutput = PackNothing;
        }
        else {
            fi = _cmsGetFormatter(ctx, infmt, cmsFormatterInput, CMS_PACK_FLAGS_16BITS);
            fo = _cmsGetFormatter(ctx, outfmt, cmsFormatterOutput, CMS_PACK_FLAGS_16BITS);
            p.FromInput = fi.Fmt16;
            p.ToOutput = fo.Fmt16;
            if (!p.FromInput || !p.ToOutput) return 1;
        }
    }

    switch (kind) {
    case 0: p.xform = FloatXFORM; break;
    case 1: p.xform = NullFloatXFORM; break;
    case 2: p.xform = NullXFORM; break;
    case 3: p.xform = PrecalculatedXFORM; break;
    case 4: p.xform = PrecalculatedXFORMGamutCheck; break;
    case 5: p.xform = CachedXFORM; break;
    default: p.xform = CachedXFORMGamutCheck; break;
    }

    if (cache_seed && (kind == 5 || kind == 6)) {
        if (gc != NULL) TransformOnePixelWithGamutCheck(&p, p.Cache.CacheIn, p.Cache.CacheOut);
        else lut->Eval16Fn(p.Cache.CacheIn, p.Cache.CacheOut, lut->Data);
    }

    if (api == 0) cmsDoTransformLineStride(&p, in, out, ppl, lines, bli, blo, bpi, bpo);
    else if (api == 1) cmsDoTransform(&p, in, out, ppl);
    else cmsDoTransformStride(&p, in, out, ppl, bpi);

    cmsPipelineFree(lut);
    if (gc) cmsPipelineFree(gc);
    return 0;
}

/* Exposes the one-pixel gamut check for a CLUT pipeline pair. wOut holds the previous contents on entry. */
void ref_gamut_one_pixel(cmsContext ctx, cmsUInt32Number nin, cmsUInt32Number nout, cmsUInt32Number grid,
                         const cmsUInt16Number* tab, cmsUInt32Number ggrid, const cmsUInt16Number* gtab,
                         const cmsUInt16Number* wIn, cmsUInt16Number* wOut)
{
    _cmsTRANSFORM p;
    memset(&p, 0, sizeof(p));
    p.ContextID = ctx;
    p.Lut = cmsPipelineAlloc(ctx, nin, nout);
    cmsPipelineInsertStage(p.Lut, cmsAT_END, cmsStageAllocCLut16bit(ctx, grid, nin, nout, tab));
    p.GamutCheck = cmsPipelineAlloc(ctx, nin, 1);
    cmsPipelineInsertStage(p.GamutCheck, cmsAT_END, cmsStageAllocCLut16bit(ctx, ggrid, nin, 1, gtab));
    TransformOnePixelWithGamutCheck(&p, wIn, wOut);
    cmsPipelineFree(p.Lut);
    cmsPipelineFree(p.GamutCheck);
}

/* ---- Unit xform-create-helpers: wrappers over the static helpers of cmsxform.c ---- */
int ref_is_proper_color_space(cmsUInt32Number sig, cmsUInt32Number fmt)
{
    return IsProperColorSpace((cmsColorSpaceSignature) sig, fmt) ? 1 : 0;
}

void ref_normalize_xyz(cmsFloat64Number* xyz)
{
    cmsCIEXYZ v; v.X = xyz[0]; v.Y = xyz[1]; v.Z = xyz[2];
    NormalizeXYZ(&v);
    xyz[0] = v.X; xyz[1] = v.Y; xyz[2] = v.Z;
}

/* src == NULL exercises the D50 default. */
void ref_set_white_point(cmsFloat64Number* out, const cmsFloat64Number* src)
{
    cmsCIEXYZ d, s;
    d.X = d.Y = d.Z = -1.0;
    if (src != NULL) { s.X = src[0]; s.Y = src[1]; s.Z = src[2]; }
    SetWhitePoint(&d, src != NULL ? &s : NULL);
    out[0] = d.X; out[1] = d.Y; out[2] = d.Z;
}

int ref_get_xform_color_spaces(cmsUInt32Number n, cmsHPROFILE* profiles, cmsUInt32Number* in, cmsUInt32Number* out)
{
    cmsColorSpaceSignature a = 0, b = 0;
    int r = GetXFormColorSpaces(n, profiles, &a, &b) ? 1 : 0;
    *in = (cmsUInt32Number) a; *out = (cmsUInt32Number) b;
    return r;
}

static int kernel_id(_cmsTransform2Fn f)
{
    if (f == FloatXFORM) return 0;
    if (f == NullFloatXFORM) return 1;
    if (f == NullXFORM) return 2;
    if (f == PrecalculatedXFORM) return 3;
    if (f == PrecalculatedXFORMGamutCheck) return 4;
    if (f == CachedXFORM) return 5;
    if (f == CachedXFORMGamutCheck) return 6;
    return 99;
}

/* res: [0] kernel id (-1 = creation failed), [1] in fmt, [2] out fmt, [3] flags, [4] original flags,
 * [5] has FromInput (16-bit), [6] has ToOutput (16-bit), [7] has FromInputFloat, [8] has ToOutputFloat,
 * [9] pipeline stage count (-1 none), [10] ChangeBuffers result (-1 not tried), [11] in fmt after, [12] out fmt after.
 * nin == 0: no pipeline. try_change: second pair of formats to hand to cmsChangeBuffersFormat. */
void ref_alloc_empty_transform(cmsContext ctx, cmsUInt32Number nin, cmsUInt32Number nout, cmsUInt32Number grid,
                               const cmsUInt16Number* tab, cmsUInt32Number intent, cmsUInt32Number infmt,
                               cmsUInt32Number outfmt, cmsUInt32Number flags, int try_change,
                               cmsUInt32Number nin2, cmsUInt32Number nout2, cmsUInt32Number* res)
{
    cmsPipeline* lut = NULL;
    _cmsTRANSFORM* p;
    int i;
    for (i = 0; i < 13; i++) res[i] = (cmsUInt32Number) -1;
    if (nin != 0) {
        lut = cmsPipelineAlloc(ctx, nin, nout);
        cmsPipelineInsertStage(lut, cmsAT_END, cmsStageAllocCLut16bit(ctx, grid, nin, nout, tab));
    }
    p = AllocEmptyTransform(ctx, lut, intent, &infmt, &outfmt, &flags);
    if (p == NULL) return;
    res[0] = (cmsUInt32Number) kernel_id(p->xform);
    res[1] = infmt; res[2] = outfmt; res[3] = flags; res[4] = p->dwOriginalFlags;
    res[5] = p->FromInput != NULL; res[6] = p->ToOutput != NULL;
    res[7] = p->FromInputFloat != NULL; res[8] = p->ToOutputFloat != NULL;
    res[9] = p->Lut ? cmsPipelineStageCount(p->Lut) : (cmsUInt32Number) -1;
    if (try_change) {
        res[10] = cmsChangeBuffersFormat(p, nin2, nout2) ? 1 : 0;
        res[11] = p->InputFormat; res[12] = p->OutputFormat;
        res[5] = p->FromInput != NULL; res[6] = p->ToOutput != NULL;
    }
    cmsDeleteTransform(p);
}
