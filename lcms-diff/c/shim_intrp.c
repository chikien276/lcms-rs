/* Shim TU: REPLACES src/cmsintrp.c. Exposes static interpolators. */
#include "../../littlecms/src/cmsintrp.c"

void ref_LinLerp1D(const cmsUInt16Number Value[], cmsUInt16Number Output[], const cmsInterpParams* p)
{
    LinLerp1D(Value, Output, p);
}
void ref_Eval1Input(const cmsUInt16Number Input[], cmsUInt16Number Output[], const cmsInterpParams* p)
{
    Eval1Input(Input, Output, p);
}

/* intrp-float-1d-3d: run the public float interpolator chosen by _cmsComputeInterpParamsEx. */
int ref_eval_float(const cmsUInt32Number nSamples[], cmsUInt32Number nIn, cmsUInt32Number nOut,
                   cmsUInt32Number flags, const cmsFloat32Number* table,
                   const cmsFloat32Number* in, cmsFloat32Number* out)
{
    cmsInterpParams* p = _cmsComputeInterpParamsEx(NULL, nSamples, nIn, nOut, (void*) table, flags);
    if (p == NULL) return 0;
    p->Interpolation.LerpFloat(in, out, p);
    _cmsFreeInterpParams(p);
    return 1;
}

/* Wrappers for static inline helpers (fixed-domain tests). */
cmsUInt16Number ref_LinearInterp(cmsS15Fixed16Number a, cmsS15Fixed16Number l, cmsS15Fixed16Number h)
{
    return LinearInterp(a, l, h);
}
cmsFloat32Number ref_fclamp(cmsFloat32Number v) { return fclamp(v); }

/* intrp-params-factory: factory dispatch and params fields, via the public _cmsComputeInterpParamsEx.
 * info[] layout: [0]=ok, [1]=kind (0 none, 1 Lerp16, 2 LerpFloat), [2]=nIn, [3]=nOut, [4]=flags,
 * [5..20]=nSamples, [20..35]=Domain, [35..50]=opta. ns must hold at least nIn entries (nIn<=15 is read). */
int ref_params_info(const cmsUInt32Number* ns, cmsUInt32Number nIn, cmsUInt32Number nOut,
                    cmsUInt32Number flags, cmsUInt32Number* info)
{
    cmsInterpParams* p;
    cmsUInt32Number i;
    memset(info, 0, 50 * sizeof(cmsUInt32Number));
    p = _cmsComputeInterpParamsEx(NULL, ns, nIn, nOut, NULL, flags);
    if (p == NULL) return 0;
    info[0] = 1;
    info[1] = (p->Interpolation.Lerp16 == NULL) ? 0 : ((flags & CMS_LERP_FLAGS_FLOAT) ? 2 : 1);
    info[2] = p->nInputs;
    info[3] = p->nOutputs;
    info[4] = p->dwFlags;
    for (i = 0; i < MAX_INPUT_DIMENSIONS; i++) {
        info[5 + i] = p->nSamples[i];
        info[20 + i] = p->Domain[i];
        info[35 + i] = p->opta[i];
    }
    _cmsFreeInterpParams(p);
    return 1;
}

/* 16-bit eval through the factory-chosen Lerp16 (not valid for float flags). */
int ref_eval16(const cmsUInt32Number* ns, cmsUInt32Number nIn, cmsUInt32Number nOut, cmsUInt32Number flags,
               const cmsUInt16Number* table, const cmsUInt16Number* in, cmsUInt16Number* out)
{
    cmsInterpParams* p;
    if (flags & CMS_LERP_FLAGS_FLOAT) return 0;
    p = _cmsComputeInterpParamsEx(NULL, ns, nIn, nOut, (void*) table, flags);
    if (p == NULL) return 0;
    p->Interpolation.Lerp16(in, out, p);
    _cmsFreeInterpParams(p);
    return 1;
}

/* Re-run of _cmsSetInterpolationRoutine after OR-ing TRILINEAR into dwFlags, as cmsio1.c does. */
int ref_eval16_retrilinear(const cmsUInt32Number* ns, cmsUInt32Number nIn, cmsUInt32Number nOut,
                           const cmsUInt16Number* table, const cmsUInt16Number* in, cmsUInt16Number* out)
{
    cmsInterpParams* p = _cmsComputeInterpParamsEx(NULL, ns, nIn, nOut, (void*) table, 0);
    if (p == NULL) return 0;
    p->dwFlags |= CMS_LERP_FLAGS_TRILINEAR;
    if (!_cmsSetInterpolationRoutine(NULL, p)) { _cmsFreeInterpParams(p); return 0; }
    p->Interpolation.Lerp16(in, out, p);
    _cmsFreeInterpParams(p);
    return 1;
}
