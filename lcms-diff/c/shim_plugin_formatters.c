/* Shim TU (unit test-plugin-formatters-pack): the RGB565 formatter plug-ins of testbed/testplugin.c
 * (my_Unroll565, my_Pack565, my_FormatterFactory, my_FormatterFactory2, FormattersPluginSample(2)),
 * copied verbatim, with the CheckFormattersPlugin body exposed as pf_check_formatters_plugin().
 * testplugin.c itself is not included because it needs the whole testcms2.c harness. Symbols are
 * prefixed pf_ so they cannot clash with other shims. */
#include <math.h>
#include "lcms2.h"
#include "lcms2_plugin.h"

#define TYPE_RGB_565  (COLORSPACE_SH(PT_RGB)|CHANNELS_SH(3)|BYTES_SH(0) | (1 << 23))

static cmsUInt8Number* my_Unroll565(CMSREGISTER struct _cmstransform_struct* nfo,
                            CMSREGISTER cmsUInt16Number wIn[],
                            CMSREGISTER cmsUInt8Number* accum,
                            CMSREGISTER cmsUInt32Number Stride)
{
    cmsUInt16Number pixel = *(cmsUInt16Number*) accum;
    double r = floor(((double) (pixel & 31) * 65535.0) / 31.0 + 0.5);
    double g = floor((((pixel >> 5) & 63) * 65535.0) / 63.0 + 0.5);
    double b = floor((((pixel >> 11) & 31) * 65535.0) / 31.0 + 0.5);
    wIn[2] = (cmsUInt16Number) r;
    wIn[1] = (cmsUInt16Number) g;
    wIn[0] = (cmsUInt16Number) b;
    return accum + 2;
}

static cmsUInt8Number* my_Pack565(CMSREGISTER struct _cmstransform_struct* info,
                           CMSREGISTER cmsUInt16Number wOut[],
                           CMSREGISTER cmsUInt8Number* output,
                           CMSREGISTER cmsUInt32Number Stride)
{
    CMSREGISTER cmsUInt16Number pixel;
    int r, g, b;
    r = (int) floor(( wOut[2] * 31) / 65535.0 + 0.5);
    g = (int) floor(( wOut[1] * 63) / 65535.0 + 0.5);
    b = (int) floor(( wOut[0] * 31) / 65535.0 + 0.5);
    pixel = (r & 31)  | (( g & 63) << 5) | ((b & 31) << 11);
    *(cmsUInt16Number*) output = pixel;
    return output + 2;
}

static cmsFormatter my_FormatterFactory(cmsUInt32Number Type, cmsFormatterDirection Dir, cmsUInt32Number dwFlags)
{
    cmsFormatter Result = { NULL };
    if ((Type == TYPE_RGB_565) && !(dwFlags & CMS_PACK_FLAGS_FLOAT) && (Dir == cmsFormatterInput))
        Result.Fmt16 = my_Unroll565;
    return Result;
}

static cmsFormatter my_FormatterFactory2(cmsUInt32Number Type, cmsFormatterDirection Dir, cmsUInt32Number dwFlags)
{
    cmsFormatter Result = { NULL };
    if ((Type == TYPE_RGB_565) && !(dwFlags & CMS_PACK_FLAGS_FLOAT) && (Dir == cmsFormatterOutput))
        Result.Fmt16 = my_Pack565;
    return Result;
}

static cmsPluginFormatters FormattersPluginSample  = { {cmsPluginMagicNumber, 2060, cmsPluginFormattersSig, NULL}, my_FormatterFactory };
static cmsPluginFormatters FormattersPluginSample2 = { {cmsPluginMagicNumber, 2060, cmsPluginFormattersSig, NULL}, my_FormatterFactory2 };

/* C: CheckFormattersPlugin with the stream and result exposed. n pixels of RGB565 (u16 each).
 * Returns 1 when the transform was created. */
int pf_check_formatters_plugin(const cmsUInt16Number* stream, cmsUInt16Number* result, unsigned n)
{
    cmsContext ctx = cmsCreateContext(NULL, NULL);
    cmsContext cpy, cpy2;
    cmsHTRANSFORM xform;
    cmsPluginTHR(ctx, &FormattersPluginSample);
    cpy = cmsDupContext(ctx, NULL);
    cmsPluginTHR(cpy, &FormattersPluginSample2);
    cpy2 = cmsDupContext(cpy, NULL);
    xform = cmsCreateTransformTHR(cpy2, NULL, TYPE_RGB_565, NULL, TYPE_RGB_565, INTENT_PERCEPTUAL, cmsFLAGS_NULLTRANSFORM);
    if (xform == NULL) {
        cmsDeleteContext(ctx); cmsDeleteContext(cpy); cmsDeleteContext(cpy2);
        return 0;
    }
    cmsDoTransform(xform, stream, result, n);
    cmsDeleteTransform(xform);
    cmsDeleteContext(ctx);
    cmsDeleteContext(cpy);
    cmsDeleteContext(cpy2);
    return 1;
}

/* Unroll/pack in isolation through the C functions, exhaustive over all 2^16 pixels:
 * out[i] = pack(unroll(i)). Also exports the unrolled words. */
void pf_unroll_all(cmsUInt16Number* w3_out /* 65536*3 */)
{
    unsigned i;
    for (i = 0; i < 65536; i++) {
        cmsUInt16Number px = (cmsUInt16Number) i;
        my_Unroll565(NULL, w3_out + 3*i, (cmsUInt8Number*) &px, 0);
    }
}
void pf_pack_all(const cmsUInt16Number* w3_in /* n*3 */, cmsUInt16Number* out, unsigned n)
{
    unsigned i;
    for (i = 0; i < n; i++)
        my_Pack565(NULL, (cmsUInt16Number*)(w3_in + 3*i), (cmsUInt8Number*)(out + i), 0);
}
