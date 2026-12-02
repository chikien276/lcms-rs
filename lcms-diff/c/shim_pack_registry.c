/* Shim TU for unit pack-registry. It does NOT include a src file, so build.rs still compiles src/cmspack.c.
 * It registers C formatter plug-in factories in several contexts and drives the exported _cmsGetFormatter, so
 * the Rust registry can be compared with C on the same plug-in lists. */
#include <stdint.h>
#include "lcms2_internal.h"

/* Probe formatters. Each one writes a marker, so the caller can tell which factory answered. The input probes
 * write Values[0] (Values is the unroll output), the output probes write Buffer[0]. Each probe returns the
 * position one byte past its start, the same as the Rust probes. */
static cmsUInt8Number* rp_a_in16(struct _cmstransform_struct* c, cmsUInt16Number w[], cmsUInt8Number* b, cmsUInt32Number s)
{
    w[0] = 0xA1;
    return b + 1;
}
static cmsUInt8Number* rp_a_out16(struct _cmstransform_struct* c, cmsUInt16Number w[], cmsUInt8Number* b, cmsUInt32Number s)
{
    b[0] = 0xA1;
    return b + 1;
}
static cmsUInt8Number* rp_b_in16(struct _cmstransform_struct* c, cmsUInt16Number w[], cmsUInt8Number* b, cmsUInt32Number s)
{
    w[0] = 0xB2;
    return b + 1;
}
static cmsUInt8Number* rp_b_out16(struct _cmstransform_struct* c, cmsUInt16Number w[], cmsUInt8Number* b, cmsUInt32Number s)
{
    b[0] = 0xB2;
    return b + 1;
}
static cmsUInt8Number* rp_any_in16(struct _cmstransform_struct* c, cmsUInt16Number w[], cmsUInt8Number* b, cmsUInt32Number s)
{
    w[0] = 0xC3;
    return b + 1;
}
static cmsUInt8Number* rp_any_out16(struct _cmstransform_struct* c, cmsUInt16Number w[], cmsUInt8Number* b, cmsUInt32Number s)
{
    b[0] = 0xC3;
    return b + 1;
}
static cmsUInt8Number* rp_any_inf(struct _cmstransform_struct* c, cmsFloat32Number w[], cmsUInt8Number* b, cmsUInt32Number s)
{
    w[0] = 212.0f;
    return b + 1;
}
static cmsUInt8Number* rp_any_outf(struct _cmstransform_struct* c, cmsFloat32Number w[], cmsUInt8Number* b, cmsUInt32Number s)
{
    b[0] = 0xD4;
    return b + 1;
}
static cmsUInt8Number* rp_f_inf(struct _cmstransform_struct* c, cmsFloat32Number w[], cmsUInt8Number* b, cmsUInt32Number s)
{
    w[0] = 229.0f;
    return b + 1;
}
static cmsUInt8Number* rp_f_outf(struct _cmstransform_struct* c, cmsFloat32Number w[], cmsUInt8Number* b, cmsUInt32Number s)
{
    b[0] = 0xE5;
    return b + 1;
}

/* Factories. Each has the C signature cmsFormatterFactory and returns a cmsFormatter union. */

/* A: 3-channel formats, 16-bit flags only. */
static cmsFormatter rp_fac_a(cmsUInt32Number T, cmsFormatterDirection D, cmsUInt32Number F)
{
    cmsFormatter r;
    r.Fmt16 = NULL;
    if (F != CMS_PACK_FLAGS_FLOAT && T_CHANNELS(T) == 3)
        r.Fmt16 = (D == cmsFormatterInput) ? rp_a_in16 : rp_a_out16;
    return r;
}

/* B: 3-channel formats with 2-byte samples, 16-bit flags only. */
static cmsFormatter rp_fac_b(cmsUInt32Number T, cmsFormatterDirection D, cmsUInt32Number F)
{
    cmsFormatter r;
    r.Fmt16 = NULL;
    if (F != CMS_PACK_FLAGS_FLOAT && T_CHANNELS(T) == 3 && T_BYTES(T) == 2)
        r.Fmt16 = (D == cmsFormatterInput) ? rp_b_in16 : rp_b_out16;
    return r;
}

/* ANY: every format, including zero channels when it is reached. */
static cmsFormatter rp_fac_any(cmsUInt32Number T, cmsFormatterDirection D, cmsUInt32Number F)
{
    cmsFormatter r;
    r.Fmt16 = NULL;
    if (F == CMS_PACK_FLAGS_FLOAT)
        r.FmtFloat = (D == cmsFormatterInput) ? rp_any_inf : rp_any_outf;
    else
        r.Fmt16 = (D == cmsFormatterInput) ? rp_any_in16 : rp_any_out16;
    return r;
}

/* F: one-channel formats, float flags only. */
static cmsFormatter rp_fac_f(cmsUInt32Number T, cmsFormatterDirection D, cmsUInt32Number F)
{
    cmsFormatter r;
    r.Fmt16 = NULL;
    if (F == CMS_PACK_FLAGS_FLOAT && T_CHANNELS(T) == 1)
        r.FmtFloat = (D == cmsFormatterInput) ? rp_f_inf : rp_f_outf;
    return r;
}

/* N: never answers. */
static cmsFormatter rp_fac_none(cmsUInt32Number T, cmsFormatterDirection D, cmsUInt32Number F)
{
    cmsFormatter r;
    r.Fmt16 = NULL;
    return r;
}

static void rp_register(cmsContext ctx, cmsFormatterFactory f)
{
    cmsPluginFormatters p;
    memset(&p, 0, sizeof(p));
    p.base.Magic = cmsPluginMagicNumber;
    p.base.ExpectedVersion = 2000;
    p.base.Type = cmsPluginFormattersSig;
    p.base.Next = NULL;
    p.FormattersFactory = f;
    cmsPluginTHR(ctx, &p);
}

/* Variants (index into rp_ctx):
 *  0 no plug-ins
 *  1 [A]
 *  2 [A, B]      B is newest, so B is asked first
 *  3 [B, A]      A is newest
 *  4 [A, B, N]   N is newest and declines everything
 *  5 [ANY]
 *  6 [A, B], then cmsUnregisterPluginsTHR
 *  7 [A, B], then cmsDupContext
 *  8 [ANY, F, A] A is newest, then F, then ANY */
#define RP_VARIANTS 9
static cmsContext rp_ctx[RP_VARIANTS];

void ref_registry_init(void)
{
    cmsContext base;
    int i;

    for (i = 0; i < RP_VARIANTS; i++)
        rp_ctx[i] = cmsCreateContext(NULL, NULL);

    rp_register(rp_ctx[1], rp_fac_a);

    rp_register(rp_ctx[2], rp_fac_a);
    rp_register(rp_ctx[2], rp_fac_b);

    rp_register(rp_ctx[3], rp_fac_b);
    rp_register(rp_ctx[3], rp_fac_a);

    rp_register(rp_ctx[4], rp_fac_a);
    rp_register(rp_ctx[4], rp_fac_b);
    rp_register(rp_ctx[4], rp_fac_none);

    rp_register(rp_ctx[5], rp_fac_any);

    rp_register(rp_ctx[6], rp_fac_a);
    rp_register(rp_ctx[6], rp_fac_b);
    cmsUnregisterPluginsTHR(rp_ctx[6]);

    base = cmsCreateContext(NULL, NULL);
    rp_register(base, rp_fac_a);
    rp_register(base, rp_fac_b);
    cmsDeleteContext(rp_ctx[7]);
    rp_ctx[7] = cmsDupContext(base, NULL);

    rp_register(rp_ctx[8], rp_fac_any);
    rp_register(rp_ctx[8], rp_fac_f);
    rp_register(rp_ctx[8], rp_fac_a);
}

/* Calls _cmsGetFormatter in the given variant and runs the returned formatter once at position 0.
 * Float flags use `w` as cmsFloat32Number[16], other flags as cmsUInt16Number[16]. Returns the position
 * reached (byte offset from buf), or -1 for the NULL formatter. */
int64_t ref_registry_run(cmsUInt32Number variant, cmsUInt32Number ty, cmsUInt32Number dir, cmsUInt32Number flags,
                         void* w, cmsUInt8Number* buf, cmsUInt32Number stride)
{
    cmsFormatter f;
    _cmsTRANSFORM info;
    cmsUInt8Number* r;

    if (variant >= RP_VARIANTS) return -2;

    f = _cmsGetFormatter(rp_ctx[variant], ty, (cmsFormatterDirection)dir, flags);
    memset(&info, 0, sizeof(info));
    info.InputFormat = ty;
    info.OutputFormat = ty;

    if (flags == CMS_PACK_FLAGS_FLOAT) {
        if (f.FmtFloat == NULL) return -1;
        r = f.FmtFloat(&info, (cmsFloat32Number*)w, buf, stride);
    }
    else {
        if (f.Fmt16 == NULL) return -1;
        r = f.Fmt16(&info, (cmsUInt16Number*)w, buf, stride);
    }
    return (int64_t)(r - buf);
}
