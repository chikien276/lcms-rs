/* Shim TU for unit test-formatters-float-half. Drives the exported _cmsGetFormatter float pack (output) then
 * unpack (input) pair of CheckSingleFormatterFloat on caller data. */
#include <stdint.h>
#include "lcms2_internal.h"

/* Returns 0 on success, -1 when either formatter is missing. pos[0] = pack end offset, pos[1] = unpack end offset. */
int ref_fmtflt_roundtrip(cmsUInt32Number ty, const cmsFloat32Number* in, cmsUInt8Number* buf,
                         cmsFloat32Number* out, cmsUInt32Number stride, int64_t* pos)
{
    cmsFormatter f, b;
    _cmsTRANSFORM info;
    cmsFloat32Number v[cmsMAXCHANNELS];
    cmsUInt8Number* r;

    memset(&info, 0, sizeof(info));
    info.OutputFormat = info.InputFormat = ty;
    f = _cmsGetFormatter(0, ty, cmsFormatterInput, CMS_PACK_FLAGS_FLOAT);
    b = _cmsGetFormatter(0, ty, cmsFormatterOutput, CMS_PACK_FLAGS_FLOAT);
    if (f.FmtFloat == NULL || b.FmtFloat == NULL) return -1;

    memcpy(v, in, sizeof(v));
    r = b.FmtFloat(&info, v, buf, stride);
    pos[0] = (int64_t)(r - buf);
    memset(v, 0, sizeof(v));
    r = f.FmtFloat(&info, v, buf, stride);
    pos[1] = (int64_t)(r - buf);
    memcpy(out, v, sizeof(v));
    return 0;
}
