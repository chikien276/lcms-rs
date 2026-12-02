/* Shim TU (unit samples-tools): includes utils/samples/roundtrip.c and utils/samples/mktiff8.c unmodified, with
   their main() renamed, so that the static VecDist, CreateStep and CreateLinear can be called. The wrappers below
   repeat the body of each sample on in-memory profiles (no file I/O, no stdout), so the Rust port can be compared
   bit for bit. Also exports snprintf and the wtpt numeric path (cmsXYZ2Lab / cmsLab2LCh / Ssens of wtpt.c). */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>
#include "lcms2.h"

#define main ref_roundtrip_sample_main
#include "../../littlecms/utils/samples/roundtrip.c"
#undef main

#define main ref_mktiff8_sample_main
#include "../../littlecms/utils/samples/mktiff8.c"
#undef main

double ref_vecdist(const cmsUInt8Number* a, const cmsUInt8Number* b)
{
    cmsUInt8Number x[3], y[3];
    memcpy(x, a, 3);
    memcpy(y, b, 3);
    return VecDist(x, y);
}

/* The inner loop of roundtrip.c main over r < rmax (all g and b). out = { Average, Max, Std }. */
int ref_roundtrip_sample_stats(const cmsUInt8Number* prof, cmsUInt32Number len, int rmax, double* out)
{
    cmsHPROFILE hProfile = cmsOpenProfileFromMem(prof, len);
    cmsHTRANSFORM xform;
    int r, g, b;
    cmsUInt8Number RGB[3], RGB_OUT[3];
    double err, SumX = 0, SumX2 = 0, Peak = 0, n = 0;

    if (hProfile == NULL) return 0;
    xform = cmsCreateTransform(hProfile, TYPE_RGB_8, hProfile, TYPE_RGB_8, INTENT_RELATIVE_COLORIMETRIC, cmsFLAGS_NOOPTIMIZE);
    if (xform == NULL) return 0;

    for (r = 0; r < rmax; r++) {
        for (g = 0; g < 256; g++) {
            for (b = 0; b < 256; b++) {
                RGB[0] = r;
                RGB[1] = g;
                RGB[2] = b;
                cmsDoTransform(xform, RGB, RGB_OUT, 1);
                err = VecDist(RGB, RGB_OUT);
                SumX  += err;
                SumX2 += err * err;
                n += 1.0;
                if (err > Peak)
                    Peak = err;
            }
        }
    }
    out[0] = SumX / n;
    out[1] = Peak;
    out[2] = sqrt((n*SumX2 - SumX * SumX) / (n*(n-1)));
    cmsDeleteTransform(xform);
    cmsCloseProfile(hProfile);
    return 1;
}

/* mktiff8.c main, with the profile saved to memory instead of lcmstiff8.icm. Returns 0 if the buffer is too small. */
int ref_mktiff8_bytes(cmsUInt8Number* out, cmsUInt32Number cap, cmsUInt32Number* len)
{
    cmsHPROFILE hProfile = cmsCreateProfilePlaceholder(NULL);
    cmsPipeline* AToB0;
    cmsToneCurve* PreLinear[3];
    cmsToneCurve *Lin, *Step;
    cmsUInt32Number need = 0;

    Lin  = CreateLinear();
    Step = CreateStep();

    PreLinear[0] = Lin;
    PreLinear[1] = Step;
    PreLinear[2] = Step;

    AToB0 = cmsPipelineAlloc(NULL, 3, 3);

    cmsPipelineInsertStage(AToB0, cmsAT_BEGIN, cmsStageAllocToneCurves(NULL, 3, PreLinear));

    cmsSetColorSpace(hProfile, cmsSigLabData);
    cmsSetPCS(hProfile, cmsSigLabData);
    cmsSetDeviceClass(hProfile, cmsSigLinkClass);
    cmsSetProfileVersion(hProfile, 4.2);

    cmsWriteTag(hProfile, cmsSigAToB0Tag, AToB0);

    SetTextTags(hProfile);

    cmsSaveProfileToMem(hProfile, NULL, &need);
    if (need > cap) {
        cmsFreeToneCurve(Lin);
        cmsFreeToneCurve(Step);
        cmsPipelineFree(AToB0);
        cmsCloseProfile(hProfile);
        return 0;
    }
    {
        cmsUInt32Number written = need;
        cmsSaveProfileToMem(hProfile, out, &written);
        *len = need;
    }

    cmsCloseProfile(hProfile);
    cmsFreeToneCurve(Lin);
    cmsFreeToneCurve(Step);
    cmsPipelineFree(AToB0);
    return 1;
}

/* vericc.c main on a memory profile: set the version, save to memory. Returns 0 if the input does not open or the
   save fails (C rejects some versions), -1 if the buffer is too small. */
int ref_vericc_bytes(const cmsUInt8Number* in, cmsUInt32Number len, double version,
                     cmsUInt8Number* out, cmsUInt32Number cap, cmsUInt32Number* outlen)
{
    cmsHPROFILE h = cmsOpenProfileFromMem(in, len);
    cmsUInt32Number need = 0;
    if (h == NULL) return 0;
    cmsSetProfileVersion(h, version);
    if (!cmsSaveProfileToMem(h, NULL, &need)) {
        cmsCloseProfile(h);
        return 0;
    }
    if (need > cap) {
        cmsCloseProfile(h);
        return -1;
    }
    {
        cmsUInt32Number written = need;
        if (!cmsSaveProfileToMem(h, out, &written)) {
            cmsCloseProfile(h);
            return 0;
        }
        *outlen = need;
    }
    cmsCloseProfile(h);
    return 1;
}

/* wtpt.c ShowWhitePoint, numeric part: out = { L, a, b, LCh.L, LCh.C, LCh.h, Ssens }. */
void ref_wtpt_numbers(double X, double Y, double Z, double* out)
{
    cmsCIEXYZ WtPt;
    cmsCIELab Lab;
    cmsCIELCh LCh;
    WtPt.X = X;
    WtPt.Y = Y;
    WtPt.Z = Z;
    cmsXYZ2Lab(NULL, &Lab, &WtPt);
    cmsLab2LCh(&LCh, &Lab);
    out[0] = Lab.L;
    out[1] = Lab.a;
    out[2] = Lab.b;
    out[3] = LCh.L;
    out[4] = LCh.C;
    out[5] = LCh.h;
    out[6] = (LCh.C * 100.0) / sqrt(LCh.C*LCh.C + LCh.L * LCh.L);
}

/* The C printf of one double with a format string (used to check the Rust formatter against C). */
int ref_fmt_double(const char* fmt, double v, char* out, cmsUInt32Number cap)
{
    return snprintf(out, cap, fmt, v);
}
