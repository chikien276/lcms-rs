/* Shim TU (unit bench-speed). Reproduces the input loops and the single in-place transform of testbed/testcms2.c
 * SpeedTest* (lines 9062-9550) without clock() and printf. testcms2.c is NOT included here: its non-static symbols
 * (Die, Fail, ...) would clash with the copy included by shim_profile_creation.c. The loops are copied line for line,
 * with the stride `step` in place of the constant Interval for the integer loops (step 1 is the C code).
 * Built-in profiles come from shim_pb_create (shim_profile_creation.c). */
#include <stdlib.h>
#include <string.h>
#include "lcms2.h"

cmsHPROFILE shim_pb_create(int which); /* shim_profile_creation.c: 0 AboveRGB, 1 Gray22, 2 Gray30, 3 GrayLab */

typedef struct {cmsUInt8Number r, g, b, a;}    ref_rgba8;
typedef struct {cmsUInt16Number r, g, b, a;}   ref_rgba16;
typedef struct {cmsFloat32Number r, g, b, a;}  ref_rgba32;
typedef struct {cmsUInt8Number r, g, b;}       ref_rgb8;
typedef struct {cmsUInt16Number r, g, b;}      ref_rgb16;

/* kind: 0 RGB8, 1 RGB16, 2 RGBA float (also CMYK float), 3 CMYK8, 4 CMYK16, 5 Gray float, 6 Gray16, 7 Gray8.
 * Writes the pixels of the C loops into out (pixel size of the kind) and returns their number. */
cmsUInt32Number ref_speed_fill(int kind, cmsUInt32Number step, void* out)
{
    cmsInt32Number r, g, b, j = 0;
    cmsInt32Number Interval = (cmsInt32Number) step;

    switch (kind) {
    case 0: {
        ref_rgb8* In = (ref_rgb8*) out;
        for (r=0; r < 256; r += Interval)
            for (g=0; g < 256; g += Interval)
                for (b=0; b < 256; b += Interval) {
                    In[j].r = (cmsUInt8Number) r;
                    In[j].g = (cmsUInt8Number) g;
                    In[j].b = (cmsUInt8Number) b;
                    j++;
                }
        break;
    }
    case 1: {
        ref_rgb16* In = (ref_rgb16*) out;
        for (r=0; r < 256; r += Interval)
            for (g=0; g < 256; g += Interval)
                for (b=0; b < 256; b += Interval) {
                    In[j].r = (cmsUInt16Number) ((r << 8) | r);
                    In[j].g = (cmsUInt16Number) ((g << 8) | g);
                    In[j].b = (cmsUInt16Number) ((b << 8) | b);
                    j++;
                }
        break;
    }
    case 2: {
        ref_rgba32* In = (ref_rgba32*) out;
        for (r=0; r < 256; r += Interval)
            for (g=0; g < 256; g += Interval)
                for (b=0; b < 256; b += Interval) {
                    In[j].r = r / 256.0f;
                    In[j].g = g / 256.0f;
                    In[j].b = b / 256.0f;
                    In[j].a = (In[j].r + In[j].g + In[j].b) / 3;
                    j++;
                }
        break;
    }
    case 3: {
        ref_rgba8* In = (ref_rgba8*) out;
        for (r=0; r < 256; r += Interval)
            for (g=0; g < 256; g += Interval)
                for (b=0; b < 256; b += Interval) {
                    In[j].r = (cmsUInt8Number) r;
                    In[j].g = (cmsUInt8Number) g;
                    In[j].b = (cmsUInt8Number) b;
                    In[j].a = (cmsUInt8Number) 0;
                    j++;
                }
        break;
    }
    case 4: {
        ref_rgba16* In = (ref_rgba16*) out;
        for (r=0; r < 256; r += Interval)
            for (g=0; g < 256; g += Interval)
                for (b=0; b < 256; b += Interval) {
                    In[j].r = (cmsUInt16Number) ((r << 8) | r);
                    In[j].g = (cmsUInt16Number) ((g << 8) | g);
                    In[j].b = (cmsUInt16Number) ((b << 8) | b);
                    In[j].a = 0;
                    j++;
                }
        break;
    }
    case 5: {
        cmsFloat32Number* In = (cmsFloat32Number*) out;
        for (r = 0; r < 256; r += Interval)
            for (g = 0; g < 256; g += Interval)
                for (b = 0; b < 256; b += Interval) {
                    In[j] = ((r + g + b) / 768.0f);
                    j++;
                }
        break;
    }
    case 6: {
        cmsUInt16Number* In = (cmsUInt16Number*) out;
        for (r=0; r < 256; r += Interval)
            for (g=0; g < 256; g += Interval)
                for (b=0; b < 256; b += Interval) {
                    In[j] = (cmsUInt16Number) ((r + g + b) / 3);
                    j++;
                }
        break;
    }
    case 7: {
        cmsUInt8Number* In = (cmsUInt8Number*) out;
        for (r=0; r < 256; r += Interval)
            for (g=0; g < 256; g += Interval)
                for (b=0; b < 256; b += Interval) {
                    In[j] = (cmsUInt8Number) r;
                    j++;
                }
        break;
    }
    default:
        return 0;
    }
    return (cmsUInt32Number) j;
}

/* SpeedTest*: cmsCreateTransform(in, fmt, out, fmt, intent, cmsFLAGS_NOCACHE), then cmsDoTransform(x, buf, buf, n).
 * Returns 1 on success, 0 when the transform cannot be built. The caller closes the profiles. */
int ref_speed_inplace(cmsHPROFILE in, cmsHPROFILE out, cmsUInt32Number fmt, cmsUInt32Number intent,
                      void* buf, cmsUInt32Number n)
{
    cmsHTRANSFORM x = cmsCreateTransform(in, fmt, out, fmt, intent, cmsFLAGS_NOCACHE);
    if (x == NULL) return 0;
    cmsDoTransform(x, buf, buf, n);
    cmsDeleteTransform(x);
    return 1;
}

/* CreateCurves (testcms2.c 9546-9559). */
cmsHPROFILE ref_speed_create_curves(void)
{
    cmsToneCurve* Gamma = cmsBuildGamma(NULL, 1.1);
    cmsToneCurve* Transfer[3];
    cmsHPROFILE h;
    Transfer[0] = Transfer[1] = Transfer[2] = Gamma;
    h = cmsCreateLinearizationDeviceLink(cmsSigRgbData, Transfer);
    cmsFreeToneCurve(Gamma);
    return h;
}

/* OneVirtual: save a built-in profile to memory and reopen it. Closes h. The byte buffer is kept alive for the rest
 * of the process, because cmsOpenProfileFromMem reads tags from it lazily. The leak is a few kilobytes per call. */
cmsHPROFILE ref_speed_roundtrip(cmsHPROFILE h)
{
    cmsUInt32Number n = 0;
    cmsHPROFILE r = NULL;
    unsigned char* b;
    if (h == NULL) return NULL;
    if (!cmsSaveProfileToMem(h, NULL, &n)) { cmsCloseProfile(h); return NULL; }
    b = (unsigned char*) malloc(n);
    if (b != NULL && cmsSaveProfileToMem(h, b, &n)) r = cmsOpenProfileFromMem(b, n);
    cmsCloseProfile(h);
    return r;
}
