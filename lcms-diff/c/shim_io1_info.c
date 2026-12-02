/* Shim TU: REPLACES src/cmsio1.c in the build (io1-info-whitepoint). Exposes the static ReadICCMatrixRGB2XYZ, the
   static LUT tag tables and gray constants. Only one shim may include cmsio1.c (two would duplicate its symbols), so
   the other io1 units add their wrappers to this file. */
#include "../../littlecms/src/cmsio1.c"

/* Returns 1 and writes the 3x3 colorant matrix row-major, or returns 0 (C FALSE). */
int ref_ReadICCMatrixRGB2XYZ(cmsHPROFILE h, cmsFloat64Number* out9)
{
    cmsMAT3 r;
    int i, j;

    if (!ReadICCMatrixRGB2XYZ(&r, h)) return 0;
    for (i = 0; i < 3; i++)
        for (j = 0; j < 3; j++)
            out9[3*i + j] = r.v[i].n[j];
    return 1;
}

/* out[0..4] Device2PCS16, [4..8] Device2PCSFloat, [8..12] PCS2Device16, [12..16] PCS2DeviceFloat. */
void ref_io1_tables(cmsUInt32Number* out)
{
    int i;

    for (i = 0; i < 4; i++) {
        out[i]      = Device2PCS16[i];
        out[4 + i]  = Device2PCSFloat[i];
        out[8 + i]  = PCS2Device16[i];
        out[12 + i] = PCS2DeviceFloat[i];
    }
}

/* out[0] InpAdj, out[1] OutpAdj, then GrayInputMatrix, OneToThreeInputMatrix, PickYMatrix, PickLstarMatrix. */
void ref_io1_consts(cmsFloat64Number* out)
{
    int i;

    out[0] = InpAdj;
    out[1] = OutpAdj;
    for (i = 0; i < 3; i++) {
        out[2  + i] = GrayInputMatrix[i];
        out[5  + i] = OneToThreeInputMatrix[i];
        out[8  + i] = PickYMatrix[i];
        out[11 + i] = PickLstarMatrix[i];
    }
}

/* io1-matrix-shaper: the four static matrix-shaper builders. The caller owns the returned pipeline (cmsPipelineFree). */
cmsPipeline* ref_BuildGrayInputMatrixPipeline(cmsHPROFILE h) { return BuildGrayInputMatrixPipeline(h); }
cmsPipeline* ref_BuildRGBInputMatrixShaper(cmsHPROFILE h)    { return BuildRGBInputMatrixShaper(h); }
cmsPipeline* ref_BuildGrayOutputPipeline(cmsHPROFILE h)      { return BuildGrayOutputPipeline(h); }
cmsPipeline* ref_BuildRGBOutputMatrixShaper(cmsHPROFILE h)   { return BuildRGBOutputMatrixShaper(h); }

/* io1-lut-readers: the static float readers (ChangeInterpolationToTrilinear is exported). The three public readers
   _cmsReadInputLUT / _cmsReadOutputLUT / _cmsReadDevicelinkLUT are called directly. */
cmsPipeline* ref_ReadFloatInputTag(cmsHPROFILE h, cmsTagSignature t)      { return _cmsReadFloatInputTag(h, t); }
cmsPipeline* ref_ReadFloatOutputTag(cmsHPROFILE h, cmsTagSignature t)     { return _cmsReadFloatOutputTag(h, t); }
cmsPipeline* ref_ReadFloatDevicelinkTag(cmsHPROFILE h, cmsTagSignature t) { return _cmsReadFloatDevicelinkTag(h, t); }
void ref_ChangeInterpolationToTrilinear(cmsPipeline* p) { ChangeInterpolationToTrilinear(p); }
