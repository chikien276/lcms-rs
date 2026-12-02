/* Shim TU: REPLACES src/cmsalpha.c in the build. Exposes the static FormatterPos and the alpha formatter table
 * (_cmsGetFormatterAlpha) so the Rust converters can be compared bit for bit. Owners: alpha-convert (this part)
 * and alpha-quantize-extra (quantizers and _cmsHandleExtraChannels, to be added here). */
#include "../../littlecms/src/cmsalpha.c"

/* FormatterPos: 0..5, or -1 when the format is not recognised. */
int ref_formatter_pos(cmsUInt32Number frm)
{
    return FormatterPos(frm);
}

/* Looks up the converter with _cmsGetFormatterAlpha (NULL context) and runs it on one sample.
 * Returns 0 when the lookup fails (C returns NULL), 1 after a conversion. */
int ref_alpha_convert(cmsUInt32Number in, cmsUInt32Number out, cmsUInt8Number* dst, const cmsUInt8Number* src)
{
    cmsFormatterAlphaFn f = _cmsGetFormatterAlpha(NULL, in, out);
    if (f == NULL) return 0;
    f(dst, src);
    return 1;
}

/* ---- alpha-quantize-extra ---- */
cmsUInt8Number ref_quick_saturate_byte(cmsFloat64Number d)
{
    return _cmsQuickSaturateByte(d);
}

cmsUInt32Number ref_true_bytes_size(cmsUInt32Number fmt)
{
    return trueBytesSize(fmt);
}

/* Fills start[16] and inc[16] (only the first T_EXTRA entries are defined; the rest are zeroed here).
 * Returns the C cmsBool. */
int ref_compute_increments(cmsUInt32Number fmt, cmsUInt32Number plane, cmsUInt32Number* start, cmsUInt32Number* inc)
{
    memset(start, 0, 16 * sizeof(cmsUInt32Number));
    memset(inc, 0, 16 * sizeof(cmsUInt32Number));
    return ComputeComponentIncrements(fmt, plane, start, inc);
}

/* Runs _cmsHandleExtraChannels with a zeroed transform that has only the four fields it reads. */
void ref_handle_extra(cmsUInt32Number flags, cmsUInt32Number infmt, cmsUInt32Number outfmt,
                      const void* in, void* out, cmsUInt32Number ppl, cmsUInt32Number lines,
                      cmsUInt32Number bli, cmsUInt32Number blo, cmsUInt32Number bpi, cmsUInt32Number bpo)
{
    static _cmsTRANSFORM p;
    cmsStride s;
    memset(&p, 0, sizeof(p));
    p.dwOriginalFlags = flags;
    p.InputFormat = infmt;
    p.OutputFormat = outfmt;
    p.ContextID = NULL;
    s.BytesPerLineIn = bli; s.BytesPerLineOut = blo; s.BytesPerPlaneIn = bpi; s.BytesPerPlaneOut = bpo;
    _cmsHandleExtraChannels(&p, in, out, ppl, lines, &s);
}
