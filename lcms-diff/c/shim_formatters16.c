/* Shim TU for unit test-formatters16. Does not include a src file. Runs the exported _cmsGetFormatter
 * pack (output) then unpack (input) pair of CheckSingleFormatter16 on caller data. */
#include <stdint.h>
#include "lcms2_internal.h"

/* Returns 0 on success, -1 when either formatter is missing. pos[0] = pack end offset, pos[1] = unpack end offset.
 * buf is cleared by the caller. */
int ref_fmt16_roundtrip(cmsUInt32Number ty, const cmsUInt16Number* in, cmsUInt8Number* buf,
                        cmsUInt16Number* out, cmsUInt32Number stride, int64_t* pos)
{
    cmsFormatter f, b;
    _cmsTRANSFORM info;
    cmsUInt16Number v[cmsMAXCHANNELS];
    cmsUInt8Number* r;

    memset(&info, 0, sizeof(info));
    info.OutputFormat = info.InputFormat = ty;
    f = _cmsGetFormatter(0, ty, cmsFormatterInput, CMS_PACK_FLAGS_16BITS);
    b = _cmsGetFormatter(0, ty, cmsFormatterOutput, CMS_PACK_FLAGS_16BITS);
    if (f.Fmt16 == NULL || b.Fmt16 == NULL) return -1;

    memcpy(v, in, sizeof(v));
    r = b.Fmt16(&info, v, buf, stride);
    pos[0] = (int64_t)(r - buf);
    memset(v, 0, sizeof(v));
    r = f.Fmt16(&info, v, buf, stride);
    pos[1] = (int64_t)(r - buf);
    memcpy(out, v, sizeof(v));
    return 0;
}
