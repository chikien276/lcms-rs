/* Shim TU for unit types-type-registry. It does NOT include a src file: cmstypes.c is compiled through
 * shim_cmstypes.c, which replaces src/cmstypes.c, and this file calls the non-static registry functions there.
 * Plug-ins are registered through the public cmsPluginTHR path, with a marker in cmsTagTypeHandler.ICCVersion,
 * so the answer of _cmsGetTagTypeHandler can be compared by marker. Built-in rows have ICCVersion 0 (TYPE_HANDLER). */
#include "lcms2_internal.h"
#include <string.h>

#define TREG_VARIANTS 8
#define TREG_NONE 0xFFFFFFFFu

static cmsContext treg_ctx[TREG_VARIANTS];

static void treg_register(cmsContext ctx, cmsUInt32Number sig, cmsUInt32Number marker)
{
    cmsPluginTagType p;
    memset(&p, 0, sizeof(p));
    p.base.Magic = cmsPluginMagicNumber;
    p.base.ExpectedVersion = 2000;
    p.base.Type = cmsPluginTagTypeSig;
    p.base.Next = NULL;
    p.Handler.Signature = (cmsTagTypeSignature) sig;
    p.Handler.ICCVersion = marker;
    cmsPluginTHR(ctx, &p);
}

/* Variants (same numbering as the Rust side):
 *  0 no plug-ins
 *  1 [S1=11]
 *  2 [S1=11, S1=12]                 S1=12 is newest and shadows
 *  3 [S1=11, S2=12]
 *  4 [XYZ=21]                       shadows the built-in XYZ row
 *  5 [S1=11], then cmsUnregisterPluginsTHR
 *  6 [S1=11, S1=12] in a base context, then cmsDupContext
 *  7 dup of variant 1, then S1=13 registered in the dup only */
void ref_treg_init(void)
{
    cmsContext base;
    int i;

    for (i = 0; i < TREG_VARIANTS; i++)
        treg_ctx[i] = cmsCreateContext(NULL, NULL);

    treg_register(treg_ctx[1], 0x52545831, 11);

    treg_register(treg_ctx[2], 0x52545831, 11);
    treg_register(treg_ctx[2], 0x52545831, 12);

    treg_register(treg_ctx[3], 0x52545831, 11);
    treg_register(treg_ctx[3], 0x52545832, 12);

    treg_register(treg_ctx[4], 0x58595A20, 21);

    treg_register(treg_ctx[5], 0x52545831, 11);
    cmsUnregisterPluginsTHR(treg_ctx[5]);

    base = cmsCreateContext(NULL, NULL);
    treg_register(base, 0x52545831, 11);
    treg_register(base, 0x52545831, 12);
    cmsDeleteContext(treg_ctx[6]);
    treg_ctx[6] = cmsDupContext(base, NULL);
    cmsDeleteContext(base);

    cmsDeleteContext(treg_ctx[7]);
    treg_ctx[7] = cmsDupContext(treg_ctx[1], NULL);
    treg_register(treg_ctx[7], 0x52545831, 13);
}

/* Marker of the handler _cmsGetTagTypeHandler returns in the given variant, or 0xFFFFFFFF when it returns NULL. */
cmsUInt32Number ref_treg_lookup(cmsUInt32Number variant, cmsUInt32Number sig)
{
    cmsTagTypeHandler* h;

    if (variant >= TREG_VARIANTS) return TREG_NONE;
    h = _cmsGetTagTypeHandler(treg_ctx[variant], (cmsTagTypeSignature) sig);
    return h == NULL ? TREG_NONE : (cmsUInt32Number) h->ICCVersion;
}

/* 1 when the built-in table (no plug-ins, variant 0) defines the signature, else 0. */
int ref_treg_builtin_present(cmsUInt32Number sig)
{
    return _cmsGetTagTypeHandler(treg_ctx[0], (cmsTagTypeSignature) sig) != NULL;
}
