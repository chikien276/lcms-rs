/* Shim TU: REPLACES src/cmsvirt.c in the build (virt-common-simple). Exposes the static SetTextTags, SetSeqDescTag
   and IsPCS. Only one shim may include cmsvirt.c (two would duplicate its symbols), so the other virt units add
   their wrappers to this file. */
#include <string.h>
#include "../../../src/cmsvirt.c"

/* SetTextTags with an ASCII description (each byte becomes one wchar_t). Returns the C BOOL. */
int ref_SetTextTags(cmsHPROFILE h, const char* ascii)
{
    wchar_t buf[256];
    size_t i, n = strlen(ascii);

    if (n > 255) n = 255;
    for (i = 0; i < n; i++) buf[i] = (wchar_t) (unsigned char) ascii[i];
    buf[n] = 0;
    return SetTextTags(h, buf);
}

/* SetSeqDescTag. Returns the C BOOL. */
int ref_SetSeqDescTag(cmsHPROFILE h, const char* model)
{
    return SetSeqDescTag(h, model);
}

/* IsPCS. Returns the C int. */
int ref_IsPCS(cmsColorSpaceSignature cs)
{
    return IsPCS(cs);
}
