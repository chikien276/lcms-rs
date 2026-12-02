/* Shim TU: REPLACES src/cmspack.c in the build (build.rs skips any src file
 * #included by a shim). Exposes static functions with a ref_ prefix. */
#include <stdint.h>
#include "../../littlecms/src/cmspack.c"

cmsUInt8Number* ref_UnrollChunkyBytes(_cmsTRANSFORM* info, cmsUInt16Number wIn[],
                                      cmsUInt8Number* accum, cmsUInt32Number Stride)
{
    return UnrollChunkyBytes(info, wIn, accum, Stride);
}

/* pack-helpers (unit): cmspack.c file-local helpers. */
cmsUInt16Number ref_CHANGE_ENDIAN(cmsUInt16Number w) { return CHANGE_ENDIAN(w); }
cmsUInt8Number ref_REVERSE_FLAVOR_8(cmsUInt8Number x) { return REVERSE_FLAVOR_8(x); }
cmsUInt16Number ref_REVERSE_FLAVOR_16(cmsUInt16Number x) { return REVERSE_FLAVOR_16(x); }
cmsUInt16Number ref_FomLabV2ToLabV4(cmsUInt16Number x) { return FomLabV2ToLabV4(x); }
cmsUInt16Number ref_FomLabV4ToLabV2(cmsUInt16Number x) { return FomLabV4ToLabV2(x); }
cmsBool ref_IsInkSpace(cmsUInt32Number Type) { return IsInkSpace(Type); }
cmsUInt32Number ref_PixelSize(cmsUInt32Number Format) { return PixelSize(Format); }
/* C: `ExtraFirst = DoSwap ^ SwapFirst` as written in every unroller/packer of cmspack.c. */
cmsUInt32Number ref_ExtraFirst(cmsUInt32Number Format)
{
    cmsUInt32Number DoSwap = T_DOSWAP(Format);
    cmsUInt32Number SwapFirst = T_SWAPFIRST(Format);
    cmsUInt32Number ExtraFirst = DoSwap ^ SwapFirst;
    return ExtraFirst;
}

/* unroll16-fixed (unit): fixed-layout 8/16-bit unrollers of cmspack.c. The C functions ignore `info` and
 * `Stride`, so NULL and 0 are passed. The wrapper takes a byte position and returns the new byte position. */
#define REF_UNROLL_FIXED(NAME)                                                                         \
    cmsUInt32Number ref_##NAME(const cmsUInt8Number* buf, cmsUInt32Number pos, cmsUInt16Number* w,     \
                               cmsUInt32Number stride)                                                 \
    {                                                                                                  \
        cmsUInt8Number* base = (cmsUInt8Number*)buf;                                                   \
        cmsUInt8Number* end = NAME(NULL, w, base + pos, stride);                                       \
        return (cmsUInt32Number)(end - base);                                                          \
    }

REF_UNROLL_FIXED(Unroll4Bytes)
REF_UNROLL_FIXED(Unroll4BytesReverse)
REF_UNROLL_FIXED(Unroll4BytesSwapFirst)
REF_UNROLL_FIXED(Unroll4BytesSwap)
REF_UNROLL_FIXED(Unroll4BytesSwapSwapFirst)
REF_UNROLL_FIXED(Unroll3Bytes)
REF_UNROLL_FIXED(Unroll3BytesSkip1Swap)
REF_UNROLL_FIXED(Unroll3BytesSkip1SwapSwapFirst)
REF_UNROLL_FIXED(Unroll3BytesSkip1SwapFirst)
REF_UNROLL_FIXED(Unroll3BytesSwap)
REF_UNROLL_FIXED(UnrollLabV2_8)
REF_UNROLL_FIXED(UnrollALabV2_8)
REF_UNROLL_FIXED(UnrollLabV2_16)
REF_UNROLL_FIXED(Unroll2Bytes)
REF_UNROLL_FIXED(Unroll1Byte)
REF_UNROLL_FIXED(Unroll1ByteSkip1)
REF_UNROLL_FIXED(Unroll1ByteSkip2)
REF_UNROLL_FIXED(Unroll1ByteReversed)
REF_UNROLL_FIXED(Unroll4Words)
REF_UNROLL_FIXED(Unroll4WordsReverse)
REF_UNROLL_FIXED(Unroll4WordsSwapFirst)
REF_UNROLL_FIXED(Unroll4WordsSwap)
REF_UNROLL_FIXED(Unroll4WordsSwapSwapFirst)
REF_UNROLL_FIXED(Unroll3Words)
REF_UNROLL_FIXED(Unroll3WordsSwap)
REF_UNROLL_FIXED(Unroll3WordsSkip1Swap)
REF_UNROLL_FIXED(Unroll3WordsSkip1SwapFirst)
REF_UNROLL_FIXED(Unroll1Word)
REF_UNROLL_FIXED(Unroll1WordReversed)
REF_UNROLL_FIXED(Unroll1WordSkip3)
REF_UNROLL_FIXED(Unroll2Words)

/* unroll16-generic (unit): dispatch to the six generic 16-bit unrollers. Returns the byte offset consumed
 * (new accum - accum). `which`: 0 ChunkyBytes, 1 PlanarBytes, 2 AnyWords, 3 AnyWordsPremul, 4 PlanarWords,
 * 5 PlanarWordsPremul. wIn must hold 16 entries. */
cmsInt64Number ref_unroll16_generic(cmsUInt32Number which, cmsUInt32Number Format, cmsUInt16Number wIn[],
                                    cmsUInt8Number* accum, cmsUInt32Number Stride)
{
    _cmsTRANSFORM info;
    cmsUInt8Number* r = NULL;
    memset(&info, 0, sizeof(info));
    info.InputFormat = Format;
    switch (which) {
    case 0: r = UnrollChunkyBytes(&info, wIn, accum, Stride); break;
    case 1: r = UnrollPlanarBytes(&info, wIn, accum, Stride); break;
    case 2: r = UnrollAnyWords(&info, wIn, accum, Stride); break;
    case 3: r = UnrollAnyWordsPremul(&info, wIn, accum, Stride); break;
    case 4: r = UnrollPlanarWords(&info, wIn, accum, Stride); break;
    case 5: r = UnrollPlanarWordsPremul(&info, wIn, accum, Stride); break;
    }
    return (cmsInt64Number)(r - accum);
}

/* unroll-to-float (unit): Unroll*ToFloat wrappers. Return the byte offset consumed (next - accum). */
#define REF_UNROLL_F(NAME) \
cmsInt32Number ref_##NAME(cmsUInt32Number Fmt, cmsFloat32Number wIn[], cmsUInt8Number* accum, cmsUInt32Number Stride) \
{ \
    _cmsTRANSFORM x; \
    memset(&x, 0, sizeof(x)); \
    x.InputFormat = Fmt; \
    return (cmsInt32Number) (NAME(&x, wIn, accum, Stride) - accum); \
}
REF_UNROLL_F(Unroll8ToFloat)
REF_UNROLL_F(Unroll16ToFloat)
REF_UNROLL_F(UnrollFloatsToFloat)
REF_UNROLL_F(UnrollDoublesToFloat)
REF_UNROLL_F(UnrollLabDoubleToFloat)
REF_UNROLL_F(UnrollLabFloatToFloat)
REF_UNROLL_F(UnrollXYZDoubleToFloat)
REF_UNROLL_F(UnrollXYZFloatToFloat)
REF_UNROLL_F(UnrollLabV2_8ToFloat)
REF_UNROLL_F(UnrollALabV2_8ToFloat)
REF_UNROLL_F(UnrollLabV2_16ToFloat)

void ref_lab4toFloat(cmsFloat32Number wIn[], cmsUInt16Number lab4[3]) { lab4toFloat(wIn, lab4); }

/* unroll-float-to16 (unit): run one of the float->16 unrollers on a zeroed transform with InputFormat=fmt.
 * which: 0 LabDouble, 1 LabFloat, 2 XYZDouble, 3 XYZFloat, 4 Double, 5 Float, 6 Double1Chan.
 * Returns the number of bytes consumed; wIn must hold 16 words. */
int64_t ref_run_unroll_f2_16(int which, cmsUInt32Number fmt, cmsUInt16Number wIn[], cmsUInt8Number* accum,
                             cmsUInt32Number Stride)
{
    _cmsTRANSFORM t;
    cmsUInt8Number* r;
    memset(&t, 0, sizeof(t));
    t.InputFormat = fmt;
    switch (which) {
    case 0: r = UnrollLabDoubleTo16(&t, wIn, accum, Stride); break;
    case 1: r = UnrollLabFloatTo16(&t, wIn, accum, Stride); break;
    case 2: r = UnrollXYZDoubleTo16(&t, wIn, accum, Stride); break;
    case 3: r = UnrollXYZFloatTo16(&t, wIn, accum, Stride); break;
    case 4: r = UnrollDoubleTo16(&t, wIn, accum, Stride); break;
    case 5: r = UnrollFloatTo16(&t, wIn, accum, Stride); break;
    default: r = UnrollDouble1Chan(&t, wIn, accum, Stride); break;
    }
    return (int64_t)(r - accum);
}

/* pack16-generic (unit): generic packers. Output is returned as an offset from `output`. */
#define REF_PACK(NAME)                                                                          \
    cmsUInt32Number ref_##NAME(cmsUInt32Number OutFmt, const cmsUInt16Number* wOut,             \
                               cmsUInt8Number* output, cmsUInt32Number Stride)                  \
    {                                                                                           \
        _cmsTRANSFORM info;                                                                     \
        cmsUInt16Number w[cmsMAXCHANNELS];                                                      \
        memset(&info, 0, sizeof(info));                                                         \
        memcpy(w, wOut, sizeof(w));                                                             \
        info.OutputFormat = OutFmt;                                                             \
        return (cmsUInt32Number)(NAME(&info, w, output, Stride) - output);                      \
    }
REF_PACK(PackChunkyBytes)
REF_PACK(PackChunkyWords)
REF_PACK(PackPlanarBytes)
REF_PACK(PackPlanarWords)

/* pack16-4ch-6ch-lab (unit): fixed 4-channel, 6-channel and Lab V2 packers. Same wrapper as REF_PACK:
 * wOut must hold cmsMAXCHANNELS (16) entries, output is returned as an offset from `output`. */
REF_PACK(Pack6Bytes)
REF_PACK(Pack6BytesSwap)
REF_PACK(Pack6Words)
REF_PACK(Pack6WordsSwap)
REF_PACK(Pack4Bytes)
REF_PACK(Pack4BytesReverse)
REF_PACK(Pack4BytesSwapFirst)
REF_PACK(Pack4BytesSwap)
REF_PACK(Pack4BytesSwapSwapFirst)
REF_PACK(Pack4Words)
REF_PACK(Pack4WordsReverse)
REF_PACK(Pack4WordsSwap)
REF_PACK(Pack4WordsBigEndian)
REF_PACK(PackLabV2_8)
REF_PACK(PackALabV2_8)
REF_PACK(PackLabV2_16)

/* pack16-3ch-1ch (unit): fixed 3-channel and 1-channel packers. Same REF_PACK wrapper: wOut holds 16 entries,
 * output is returned as an offset from `output`. */
REF_PACK(Pack3Bytes)
REF_PACK(Pack3BytesOptimized)
REF_PACK(Pack3BytesSwap)
REF_PACK(Pack3BytesSwapOptimized)
REF_PACK(Pack3Words)
REF_PACK(Pack3WordsSwap)
REF_PACK(Pack3WordsBigEndian)
REF_PACK(Pack1Byte)
REF_PACK(Pack1ByteReversed)
REF_PACK(Pack1ByteSkip1)
REF_PACK(Pack1ByteSkip1SwapFirst)
REF_PACK(Pack1Word)
REF_PACK(Pack1WordReversed)
REF_PACK(Pack1WordBigEndian)
REF_PACK(Pack1WordSkip1)
REF_PACK(Pack1WordSkip1SwapFirst)

/* pack16-3ch-skip1 (unit): 3-channel packers with a padding byte or 2-byte gap. Same REF_PACK wrapper. */
REF_PACK(Pack3BytesAndSkip1)
REF_PACK(Pack3BytesAndSkip1Optimized)
REF_PACK(Pack3BytesAndSkip1SwapFirst)
REF_PACK(Pack3BytesAndSkip1SwapFirstOptimized)
REF_PACK(Pack3BytesAndSkip1Swap)
REF_PACK(Pack3BytesAndSkip1SwapOptimized)
REF_PACK(Pack3BytesAndSkip1SwapSwapFirst)
REF_PACK(Pack3BytesAndSkip1SwapSwapFirstOptimized)
REF_PACK(Pack3WordsAndSkip1)
REF_PACK(Pack3WordsAndSkip1Swap)
REF_PACK(Pack3WordsAndSkip1SwapFirst)
REF_PACK(Pack3WordsAndSkip1SwapSwapFirst)

/* pack-from-float-generic (unit): float packers. Returns the output offset from `output`. */
#define REF_PACK_FF(NAME)                                                                       \
    cmsUInt32Number ref_##NAME(cmsUInt32Number OutFmt, const cmsFloat32Number* wOut,            \
                               cmsUInt8Number* output, cmsUInt32Number Stride)                  \
    {                                                                                           \
        _cmsTRANSFORM info;                                                                     \
        cmsFloat32Number w[cmsMAXCHANNELS];                                                     \
        memset(&info, 0, sizeof(info));                                                         \
        memcpy(w, wOut, sizeof(w));                                                             \
        info.OutputFormat = OutFmt;                                                             \
        return (cmsUInt32Number)(NAME(&info, w, output, Stride) - output);                      \
    }
REF_PACK_FF(PackBytesFromFloat)
REF_PACK_FF(PackWordsFromFloat)
REF_PACK_FF(PackFloatsFromFloat)
REF_PACK_FF(PackDoublesFromFloat)

/* pack-from16-float-dest (unit): 16-bit -> float/double packers (same REF_PACK wrapper). */
REF_PACK(PackLabDoubleFrom16)
REF_PACK(PackLabFloatFrom16)
REF_PACK(PackXYZDoubleFrom16)
REF_PACK(PackXYZFloatFrom16)
REF_PACK(PackDoubleFrom16)
REF_PACK(PackFloatFrom16)

/* pack-lab-xyz-from-float (unit): same wrapper as REF_PACK_FF (defined above). */
REF_PACK_FF(PackLabFloatFromFloat)
REF_PACK_FF(PackLabDoubleFromFloat)
REF_PACK_FF(PackEncodedBytesLabV2FromFloat)
REF_PACK_FF(PackEncodedWordsLabV2FromFloat)
REF_PACK_FF(PackXYZFloatFromFloat)
REF_PACK_FF(PackXYZDoubleFromFloat)

/* pack-half (unit): half-float formatters. Return bytes consumed/produced. */
cmsInt32Number ref_UnrollHalfTo16(cmsUInt32Number Fmt, cmsUInt16Number wIn[], cmsUInt8Number* accum, cmsUInt32Number Stride)
{
    _cmsTRANSFORM x; memset(&x, 0, sizeof(x)); x.InputFormat = Fmt;
    return (cmsInt32Number)(UnrollHalfTo16(&x, wIn, accum, Stride) - accum);
}
cmsInt32Number ref_UnrollHalfToFloat(cmsUInt32Number Fmt, cmsFloat32Number wIn[], cmsUInt8Number* accum, cmsUInt32Number Stride)
{
    _cmsTRANSFORM x; memset(&x, 0, sizeof(x)); x.InputFormat = Fmt;
    return (cmsInt32Number)(UnrollHalfToFloat(&x, wIn, accum, Stride) - accum);
}
cmsInt32Number ref_PackHalfFrom16(cmsUInt32Number Fmt, cmsUInt16Number wOut[], cmsUInt8Number* out, cmsUInt32Number Stride)
{
    _cmsTRANSFORM x; memset(&x, 0, sizeof(x)); x.OutputFormat = Fmt;
    return (cmsInt32Number)(PackHalfFrom16(&x, wOut, out, Stride) - out);
}
cmsInt32Number ref_PackHalfFromFloat(cmsUInt32Number Fmt, cmsFloat32Number wOut[], cmsUInt8Number* out, cmsUInt32Number Stride)
{
    _cmsTRANSFORM x; memset(&x, 0, sizeof(x)); x.OutputFormat = Fmt;
    return (cmsInt32Number)(PackHalfFromFloat(&x, wOut, out, Stride) - out);
}

/* pack-tables (unit): access to the stock formatter tables and getters of cmspack.c. The shim includes the
 * whole TU, so the static tables and _cmsGetStock{Input,Output}Formatter are reachable. */
cmsUInt32Number ref_stock_input16_len(void) { return (cmsUInt32Number)(sizeof(InputFormatters16) / sizeof(InputFormatters16[0])); }
cmsUInt32Number ref_stock_inputf_len(void) { return (cmsUInt32Number)(sizeof(InputFormattersFloat) / sizeof(InputFormattersFloat[0])); }
cmsUInt32Number ref_stock_output16_len(void) { return (cmsUInt32Number)(sizeof(OutputFormatters16) / sizeof(OutputFormatters16[0])); }
cmsUInt32Number ref_stock_outputf_len(void) { return (cmsUInt32Number)(sizeof(OutputFormattersFloat) / sizeof(OutputFormattersFloat[0])); }

/* Row index of the table entry the getter returned, found by function-pointer identity (no C table has two
 * rows with the same function). -1 when the getter returns NULL. */
int32_t ref_stock_input_index(cmsUInt32Number dwInput, cmsUInt32Number dwFlags)
{
    cmsFormatter fr = _cmsGetStockInputFormatter(dwInput, dwFlags);
    cmsUInt32Number i;
    if (dwFlags == CMS_PACK_FLAGS_FLOAT) {
        if (fr.FmtFloat == NULL) return -1;
        for (i = 0; i < sizeof(InputFormattersFloat) / sizeof(InputFormattersFloat[0]); i++)
            if (InputFormattersFloat[i].Frm == fr.FmtFloat) return (int32_t)i;
    } else {
        if (fr.Fmt16 == NULL) return -1;
        for (i = 0; i < sizeof(InputFormatters16) / sizeof(InputFormatters16[0]); i++)
            if (InputFormatters16[i].Frm == fr.Fmt16) return (int32_t)i;
    }
    return -2; /* getter returned a function that is not in its table: must not happen */
}

int32_t ref_stock_output_index(cmsUInt32Number dwOutput, cmsUInt32Number dwFlags)
{
    cmsFormatter fr = _cmsGetStockOutputFormatter(dwOutput, dwFlags);
    cmsUInt32Number i;
    if (dwFlags == CMS_PACK_FLAGS_FLOAT) {
        if (fr.FmtFloat == NULL) return -1;
        for (i = 0; i < sizeof(OutputFormattersFloat) / sizeof(OutputFormattersFloat[0]); i++)
            if (OutputFormattersFloat[i].Frm == fr.FmtFloat) return (int32_t)i;
    } else {
        if (fr.Fmt16 == NULL) return -1;
        for (i = 0; i < sizeof(OutputFormatters16) / sizeof(OutputFormatters16[0]); i++)
            if (OutputFormatters16[i].Frm == fr.Fmt16) return (int32_t)i;
    }
    return -2;
}

/* Calls row `row` of a table directly (the table's own function, not the getter). The transform carries `fmt`
 * as both InputFormat and OutputFormat. Returns bytes consumed (input) or produced (output). `w` holds 16
 * entries and is read and written in place. */
int64_t ref_stock_input16_run(cmsUInt32Number row, cmsUInt32Number fmt, cmsUInt16Number* w, cmsUInt8Number* accum, cmsUInt32Number stride)
{
    _cmsTRANSFORM info;
    cmsUInt8Number* r;
    memset(&info, 0, sizeof(info));
    info.InputFormat = fmt;
    info.OutputFormat = fmt;
    r = InputFormatters16[row].Frm(&info, w, accum, stride);
    return (int64_t)(r - accum);
}

int64_t ref_stock_inputf_run(cmsUInt32Number row, cmsUInt32Number fmt, cmsFloat32Number* w, cmsUInt8Number* accum, cmsUInt32Number stride)
{
    _cmsTRANSFORM info;
    cmsUInt8Number* r;
    memset(&info, 0, sizeof(info));
    info.InputFormat = fmt;
    info.OutputFormat = fmt;
    r = InputFormattersFloat[row].Frm(&info, w, accum, stride);
    return (int64_t)(r - accum);
}

int64_t ref_stock_output16_run(cmsUInt32Number row, cmsUInt32Number fmt, cmsUInt16Number* w, cmsUInt8Number* out, cmsUInt32Number stride)
{
    _cmsTRANSFORM info;
    cmsUInt8Number* r;
    memset(&info, 0, sizeof(info));
    info.InputFormat = fmt;
    info.OutputFormat = fmt;
    r = OutputFormatters16[row].Frm(&info, w, out, stride);
    return (int64_t)(r - out);
}

int64_t ref_stock_outputf_run(cmsUInt32Number row, cmsUInt32Number fmt, cmsFloat32Number* w, cmsUInt8Number* out, cmsUInt32Number stride)
{
    _cmsTRANSFORM info;
    cmsUInt8Number* r;
    memset(&info, 0, sizeof(info));
    info.InputFormat = fmt;
    info.OutputFormat = fmt;
    r = OutputFormattersFloat[row].Frm(&info, w, out, stride);
    return (int64_t)(r - out);
}
