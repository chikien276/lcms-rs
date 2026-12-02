/* Shim TU: REPLACES src/cmscnvrt.c in the build. Exposes the static intent helpers (intents-registry). */
#include "../../littlecms/src/cmscnvrt.c"

/* SearchIntent wrapper. Returns -2 when nothing matches, -1 for a plug-in entry, k >= 0 for DefaultIntents[k].
   The description is copied (NUL-terminated, at most cap bytes) when desc is not NULL. */
int ref_search_intent(cmsContext ctx, cmsUInt32Number intent, char* desc, cmsUInt32Number cap)
{
    cmsIntentsList* p = SearchIntent(ctx, intent);

    if (p == NULL) return -2;

    if (desc != NULL && cap > 0) {
        strncpy(desc, p->Description, cap - 1);
        desc[cap - 1] = 0;
    }

    if (p >= DefaultIntents && p < DefaultIntents + 10)
        return (int) (p - DefaultIntents);

    return -1;
}

cmsUInt32Number ref_translate_non_icc_intents(cmsUInt32Number intent)
{
    return TranslateNonICCIntents(intent);
}

int ref_color_space_is_compatible(cmsColorSpaceSignature a, cmsColorSpaceSignature b)
{
    return ColorSpaceIsCompatible(a, b);
}

int ref_is_cmyk_devicelink(cmsHPROFILE h)
{
    return is_cmyk_devicelink(h);
}

/* ---- pcs-conversion: wrappers for the static conversion helpers ---- */
void ref_pcs_bpc(const cmsCIEXYZ* in, const cmsCIEXYZ* out, cmsMAT3* m, cmsVEC3* off)
{
    ComputeBlackPointCompensation(in, out, m, off);
}

double ref_pcs_chad2temp(const cmsMAT3* chad)
{
    return CHAD2Temp(chad);
}

/* Returns 1 when cmsWhitePointFromTemp succeeded (otherwise C reads garbage; callers must not compare). */
int ref_pcs_temp2chad(cmsMAT3* chad, double t)
{
    cmsCIExyY x;
    if (!cmsWhitePointFromTemp(&x, t)) return 0;
    Temp2CHAD(chad, t);
    return 1;
}

int ref_pcs_abs_intent(double state, const cmsCIEXYZ* wi, const cmsMAT3* ci, const cmsCIEXYZ* wo, const cmsMAT3* co, cmsMAT3* m)
{
    return ComputeAbsoluteIntent(state, wi, ci, wo, co, m);
}

int ref_pcs_is_empty_layer(cmsMAT3* m, cmsVEC3* off)
{
    return IsEmptyLayer(m, off);
}

int ref_pcs_compute_conversion(cmsUInt32Number i, cmsHPROFILE h[], cmsUInt32Number intent, int bpc, double state, cmsMAT3* m, cmsVEC3* off)
{
    return ComputeConversion(i, h, intent, bpc, state, m, off);
}

/* Returns -1 on failure, else the stage count. types[] gets the stage types (up to 4); mdbl/odbl the matrix stage data. */
int ref_pcs_add_conversion(cmsColorSpaceSignature in, cmsColorSpaceSignature out, cmsMAT3* m, cmsVEC3* off,
                           cmsUInt32Number* types, double* mdbl, double* odbl)
{
    cmsPipeline* p = cmsPipelineAlloc(NULL, 3, 3);
    cmsStage* s;
    int n = 0;
    int ok = AddConversion(p, in, out, m, off);
    if (!ok) { cmsPipelineFree(p); return -1; }
    for (s = cmsPipelineGetPtrToFirstStage(p); s != NULL; s = cmsStageNext(s)) {
        if (n < 4) types[n] = (cmsUInt32Number) cmsStageType(s);
        if (cmsStageType(s) == cmsSigMatrixElemType) {
            _cmsStageMatrixData* d = (_cmsStageMatrixData*) cmsStageData(s);
            int k;
            for (k = 0; k < 9; k++) mdbl[k] = d->Double[k];
            for (k = 0; k < 3; k++) odbl[k] = d->Offset[k];
        }
        n++;
    }
    cmsPipelineFree(p);
    return n;
}
