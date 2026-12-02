/* Shim TU: REPLACES src/cmssamp.c in the build. Exposes the static black point helpers (bp-helpers). */
#include "../../littlecms/src/cmssamp.c"

int ref_is_ink_colorspace(cmsUInt32Number sig)
{
    return isInkColorspace((cmsColorSpaceSignature) sig);
}

double ref_root_lsq_quadratic(int n, cmsFloat64Number* x, cmsFloat64Number* y)
{
    return RootOfLeastSquaresFitQuadraticCurve(n, x, y);
}

int ref_black_as_darker_colorant(cmsHPROFILE h, cmsUInt32Number intent, cmsFloat64Number* out)
{
    cmsCIEXYZ bp = { 7.0, 7.0, 7.0 };
    int ok = BlackPointAsDarkerColorant(h, intent, &bp, 0);
    out[0] = bp.X; out[1] = bp.Y; out[2] = bp.Z;
    return ok;
}

int ref_black_using_perceptual_black(cmsHPROFILE h, cmsFloat64Number* out)
{
    cmsCIEXYZ bp = { 7.0, 7.0, 7.0 };
    int ok = BlackPointUsingPerceptualBlack(&bp, h);
    out[0] = bp.X; out[1] = bp.Y; out[2] = bp.Z;
    return ok;
}

/* Runs `n` Lab double pixels (3 doubles each) through the round-trip transform. Returns 0 when it cannot be built. */
int ref_roundtrip_apply(cmsHPROFILE h, cmsUInt32Number intent, const cmsFloat64Number* in, cmsFloat64Number* out, cmsUInt32Number n)
{
    cmsHTRANSFORM x = CreateRoundtripXForm(h, intent);
    if (x == NULL) return 0;
    cmsDoTransform(x, in, out, n);
    cmsDeleteTransform(x);
    return 1;
}
