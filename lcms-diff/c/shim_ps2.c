/* Shim TU: REPLACES src/cmsps2.c in the build. Exports the static emitters of ps2-writer-static and the
 * memory/NULL IO handles they write to, for lcms-diff/tests/ps2_writer_static.rs. Later ps2 units add their
 * own ref_* exports here. */
#include <stdint.h>
#include "../../littlecms/src/cmsps2.c"
#include <stdlib.h>
#include <string.h>
#include <time.h>

/* ---- IO handles (write-mode memory block over a Rust buffer, or NULL counter) ---- */
void* ref_io_mem_open(void* buf, uint32_t n) { return cmsOpenIOhandlerFromMem(NULL, buf, n, "w"); }
void* ref_io_null_open(void) { return cmsOpenIOhandlerFromNULL(NULL); }
uint32_t ref_io_used(void* io) { return ((cmsIOHANDLER*) io)->UsedSpace; }
void ref_io_close(void* io) { cmsCloseIOhandler((cmsIOHANDLER*) io); }

/* ---- global column state of cmsps2.c ---- */
void ref_ps_reset_column(void) { _cmsPSActualColumn = 0; }
int32_t ref_ps_column(void) { return (int32_t) _cmsPSActualColumn; }

/* ---- profile helpers (in-memory placeholder profiles, no serialisation) ---- */

/* Placeholder profile with ProfileDescription and Copyright MLUs set (ASCII, language "\0\0"). */
void* ref_profile_text(const char* desc, const char* copy)
{
    cmsHPROFILE h = cmsCreateProfilePlaceholder(NULL);
    cmsMLU* m;
    m = cmsMLUalloc(NULL, 1);
    cmsMLUsetASCII(m, cmsNoLanguage, cmsNoCountry, desc);
    cmsWriteTag(h, cmsSigProfileDescriptionTag, m);
    cmsMLUfree(m);
    m = cmsMLUalloc(NULL, 1);
    cmsMLUsetASCII(m, cmsNoLanguage, cmsNoCountry, copy);
    cmsWriteTag(h, cmsSigCopyrightTag, m);
    cmsMLUfree(m);
    return h;
}

/* Placeholder profile with only a MediaWhitePoint tag. */
void* ref_profile_white(double x, double y, double z)
{
    cmsHPROFILE h = cmsCreateProfilePlaceholder(NULL);
    cmsCIEXYZ w;
    /* A v2 display-class profile makes _cmsReadMediaWhitePoint return D50, so use v4.3 (output class). */
    cmsSetProfileVersion(h, 4.3);
    cmsSetDeviceClass(h, cmsSigOutputClass);
    w.X = x; w.Y = y; w.Z = z;
    cmsWriteTag(h, cmsSigMediaWhitePointTag, &w);
    return h;
}

void ref_profile_close(void* h) { cmsCloseProfile((cmsHPROFILE) h); }

/* ---- static emitters ---- */
uint8_t ref_Word2Byte(uint16_t w) { return Word2Byte(w); }
void ref_WriteByte(void* io, uint8_t b) { WriteByte((cmsIOHANDLER*) io, b); }
const char* ref_RemoveCR(const char* txt) { return RemoveCR(txt); }
void ref_EmitPSEscaped(void* io, const char* txt) { EmitPSEscaped((cmsIOHANDLER*) io, txt); }
void ref_EmitHeader(void* io, const char* title, void* hProfile) { EmitHeader((cmsIOHANDLER*) io, title, (cmsHPROFILE) hProfile); }

void ref_EmitWhiteBlackD50(void* io, double x, double y, double z)
{
    cmsCIEXYZ bp;
    bp.X = x; bp.Y = y; bp.Z = z;
    EmitWhiteBlackD50((cmsIOHANDLER*) io, &bp);
}

void ref_EmitRangeCheck(void* io) { EmitRangeCheck((cmsIOHANDLER*) io); }
void ref_EmitIntent(void* io, uint32_t intent) { EmitIntent((cmsIOHANDLER*) io, intent); }
void ref_EmitLab2XYZ(void* io) { EmitLab2XYZ((cmsIOHANDLER*) io); }
void ref_EmitXYZ2Lab(void* io) { EmitXYZ2Lab((cmsIOHANDLER*) io); }

/* Bradford / BPC path: hProfile is not read unless lIsAbsolute. */
void ref_EmitPQRStage(void* io, int doBPC)
{
    EmitPQRStage((cmsIOHANDLER*) io, NULL, doBPC, 0);
}

/* Absolute path: hProfile is a placeholder carrying the media white point. */
void ref_EmitPQRStage_abs(void* io, void* hProfile)
{
    EmitPQRStage((cmsIOHANDLER*) io, (cmsHPROFILE) hProfile, 0, 1);
}

void ref_BuildColorantList(char* out, uint32_t n, const uint16_t* arr)
{
    BuildColorantList(out, n, (cmsUInt16Number*) arr);
}

/* Gamma text of one curve, as Emit1Gamma writes it (captured by the caller and reused on the Rust side). */
void ref_Emit1Gamma(void* io, void* curve) { Emit1Gamma((cmsIOHANDLER*) io, (cmsToneCurve*) curve); }

/* Gamma text of three curves (EmitNGamma with n = 3). */
void ref_EmitNGamma3(void* io, void* c0, void* c1, void* c2)
{
    cmsToneCurve* g[3];
    g[0] = (cmsToneCurve*) c0;
    g[1] = (cmsToneCurve*) c1;
    g[2] = (cmsToneCurve*) c2;
    EmitNGamma((cmsIOHANDLER*) io, 3, g);
}

void ref_EmitCIEBasedA(void* io, void* curve, double x, double y, double z)
{
    cmsCIEXYZ bp;
    bp.X = x; bp.Y = y; bp.Z = z;
    EmitCIEBasedA((cmsIOHANDLER*) io, (cmsToneCurve*) curve, &bp);
}

void ref_EmitCIEBasedABC(void* io, const double* m, void* c0, void* c1, void* c2, double x, double y, double z)
{
    cmsToneCurve* g[3];
    cmsCIEXYZ bp;
    g[0] = (cmsToneCurve*) c0;
    g[1] = (cmsToneCurve*) c1;
    g[2] = (cmsToneCurve*) c2;
    bp.X = x; bp.Y = y; bp.Z = z;
    EmitCIEBasedABC((cmsIOHANDLER*) io, (cmsFloat64Number*) m, g, &bp);
}

/* ---- time: fixed clock is lcmsref_time (libm_export); ctime uses localtime, so pin TZ to UTC once ---- */
void ref_set_utc(void)
{
    setenv("TZ", "UTC", 1);
    tzset();
}

/* ctime of an epoch value. Returns the libc string including its trailing newline. */
const char* ref_ctime(int64_t t)
{
    time_t tt = (time_t) t;
    return ctime(&tt);
}

/* ---- ps2-gamma-clut: pipelines for WriteCLUT / EmitCIEBasedDEF ---- */

/* Builds nIn -> nOut pipeline: optional curve set of nIn curves, optional CLUT with per-input grid sizes. */
void* ref_pipeline_build(uint32_t nIn, uint32_t nOut, void** curves, const uint32_t* grid, const uint16_t* table)
{
    cmsPipeline* lut = cmsPipelineAlloc(NULL, nIn, nOut);
    if (lut == NULL) return NULL;
    if (curves != NULL)
        cmsPipelineInsertStage(lut, cmsAT_END, cmsStageAllocToneCurves(NULL, nIn, (cmsToneCurve**) curves));
    if (grid != NULL)
        cmsPipelineInsertStage(lut, cmsAT_END, cmsStageAllocCLut16bitGranular(NULL, grid, nIn, nOut, table));
    return lut;
}

void ref_pipeline_free(void* lut) { cmsPipelineFree((cmsPipeline*) lut); }

/* WriteCLUT on the first stage of the pipeline (must be a CLUT). Delimiters are chosen by `kind`. */
void ref_WriteCLUT(void* io, void* lut, const char* preMaj, const char* postMaj, const char* preMin,
                   const char* postMin, int fixWhite, uint32_t space)
{
    cmsStage* mpe = cmsPipelineGetPtrToFirstStage((cmsPipeline*) lut);
    WriteCLUT((cmsIOHANDLER*) io, mpe, preMaj, postMaj, preMin, postMin, fixWhite, (cmsColorSpaceSignature) space);
}

int ref_EmitCIEBasedDEF(void* io, void* lut, uint32_t intent, double x, double y, double z)
{
    cmsCIEXYZ bp;
    bp.X = x; bp.Y = y; bp.Z = z;
    return EmitCIEBasedDEF((cmsIOHANDLER*) io, (cmsPipeline*) lut, intent, &bp);
}

/* ---- ps2-csa ---- */

uint32_t ref_GenerateCSA(void* io, void* hProfile, uint32_t intent, uint32_t flags)
{
    return GenerateCSA(NULL, (cmsHPROFILE) hProfile, intent, flags, (cmsIOHANDLER*) io);
}

/* ExtractGray2Y: copies the 256-entry table into out. Returns 0 when the curve could not be built. */
int ref_ExtractGray2Y(void* hProfile, uint32_t intent, uint16_t* out)
{
    cmsToneCurve* c = ExtractGray2Y(NULL, (cmsHPROFILE) hProfile, intent);
    if (c == NULL) return 0;
    memcpy(out, cmsGetToneCurveEstimatedTable(c), 256 * sizeof(uint16_t));
    cmsFreeToneCurve(c);
    return 1;
}

/* Builds a test profile and serialises it. kind:
 *  0 sRGB, 1 gray gamma p0, 2 gray tabulated (table, n), 3 RGB matrix-shaper gammas p0 p1 p2,
 *  4 Lab4, 5 XYZ, 6 sRGB->Lab device link, 7 CMYK (4 in, 2^4 grid) A2B0 from table, 8 RGB A2B0 from table
 *  (grid 2), 9 named colors (names in `names`, NUL-separated, count p0), 10 BCHS abstract,
 *  11 gray with 2 channels (space 'GR'), 12 RGB matrix-shaper, PCS Lab (invalid-ish)
 * Returns the byte size; writes to out when cap is large enough. 0 on failure. */
uint32_t ref_make_profile(int kind, double p0, double p1, double p2, const uint16_t* table, uint32_t n,
                          const char* names, uint8_t* out, uint32_t cap)
{
    cmsHPROFILE h = NULL;
    uint32_t needed = 0;
    cmsToneCurve* c[3] = { NULL, NULL, NULL };
    cmsCIExyY D65 = { 0.3127, 0.3290, 1.0 };
    cmsCIExyYTRIPLE Rec709 = { {0.64, 0.33, 1.0}, {0.30, 0.60, 1.0}, {0.15, 0.06, 1.0} };

    switch (kind) {
    case 0: h = cmsCreate_sRGBProfile(); break;
    case 1:
        c[0] = cmsBuildGamma(NULL, p0);
        h = cmsCreateGrayProfile(cmsD50_xyY(), c[0]);
        break;
    case 2:
        c[0] = cmsBuildTabulatedToneCurve16(NULL, n, table);
        h = cmsCreateGrayProfile(cmsD50_xyY(), c[0]);
        break;
    case 3:
    case 12:
        c[0] = cmsBuildGamma(NULL, p0);
        c[1] = cmsBuildGamma(NULL, p1);
        c[2] = cmsBuildGamma(NULL, p2);
        h = cmsCreateRGBProfile(&D65, &Rec709, c);
        if (kind == 12 && h) cmsSetPCS(h, cmsSigLabData);
        break;
    case 4: h = cmsCreateLab4Profile(NULL); break;
    case 5: h = cmsCreateXYZProfile(); break;
    case 6: {
        cmsHPROFILE s = cmsCreate_sRGBProfile(), l = cmsCreateLab4Profile(NULL);
        cmsHTRANSFORM x = cmsCreateTransform(s, TYPE_RGB_16, l, TYPE_Lab_16, INTENT_PERCEPTUAL, 0);
        if (x) { h = cmsTransform2DeviceLink(x, 4.3, 0); cmsDeleteTransform(x); }
        cmsCloseProfile(s); cmsCloseProfile(l);
        break; }
    case 7:
    case 8: {
        uint32_t nin = (kind == 7) ? 4 : 3;
        cmsPipeline* p = cmsPipelineAlloc(NULL, nin, 3);
        cmsStage* st = cmsStageAllocCLut16bit(NULL, 2, nin, 3, table);
        h = cmsCreateProfilePlaceholder(NULL);
        cmsSetProfileVersion(h, 2.1);
        cmsSetDeviceClass(h, cmsSigOutputClass);
        cmsSetColorSpace(h, kind == 7 ? cmsSigCmykData : cmsSigRgbData);
        cmsSetPCS(h, cmsSigLabData);
        cmsPipelineInsertStage(p, cmsAT_END, cmsStageAllocToneCurves(NULL, nin, NULL));
        cmsPipelineInsertStage(p, cmsAT_END, st);
        cmsWriteTag(h, cmsSigAToB0Tag, p);
        cmsWriteTag(h, cmsSigAToB1Tag, p);
        cmsWriteTag(h, cmsSigAToB2Tag, p);
        cmsPipelineFree(p);
        break; }
    case 13:
    case 14: {
        /* ps2-crd-api: Lab -> device B2A (grid 2, 3 in, 3 or 4 out) */
        uint32_t nout = (kind == 13) ? 3 : 4;
        cmsPipeline* p = cmsPipelineAlloc(NULL, 3, nout);
        cmsStage* st = cmsStageAllocCLut16bit(NULL, 2, 3, nout, table);
        h = cmsCreateProfilePlaceholder(NULL);
        cmsSetProfileVersion(h, 2.1);
        cmsSetDeviceClass(h, cmsSigOutputClass);
        cmsSetColorSpace(h, kind == 13 ? cmsSigRgbData : cmsSigCmykData);
        cmsSetPCS(h, cmsSigLabData);
        cmsPipelineInsertStage(p, cmsAT_END, cmsStageAllocToneCurves(NULL, 3, NULL));
        cmsPipelineInsertStage(p, cmsAT_END, st);
        cmsWriteTag(h, cmsSigBToA0Tag, p);
        cmsWriteTag(h, cmsSigBToA1Tag, p);
        cmsWriteTag(h, cmsSigBToA2Tag, p);
        cmsPipelineFree(p);
        break; }
    case 9: {
        cmsNAMEDCOLORLIST* nc = cmsAllocNamedColorList(NULL, 0, 3, "", "");
        int i; const char* s = names;
        for (i = 0; i < (int) p0; i++) {
            cmsUInt16Number pcs[3], col[3] = { 100, 200, 300 };
            pcs[0] = (cmsUInt16Number)(10000 + 5000 * i); pcs[1] = (cmsUInt16Number)(32768 + 700 * i); pcs[2] = (cmsUInt16Number)(30000 - 900 * i);
            cmsAppendNamedColor(nc, s, pcs, col);
            s += strlen(s) + 1;
        }
        h = cmsCreateProfilePlaceholder(NULL);
        cmsSetProfileVersion(h, 4.3);
        cmsSetDeviceClass(h, cmsSigNamedColorClass);
        cmsSetColorSpace(h, cmsSigRgbData);
        cmsSetPCS(h, cmsSigLabData);
        cmsWriteTag(h, cmsSigNamedColor2Tag, nc);
        cmsFreeNamedColorList(nc);
        break; }
    case 10: h = cmsCreateBCHSWabstractProfile(17, p0, p1, 0, 0, 5000, 6000); break;
    case 11:
        c[0] = cmsBuildGamma(NULL, 2.2);
        h = cmsCreateGrayProfile(cmsD50_xyY(), c[0]);
        if (h) cmsSetColorSpace(h, cmsSig2colorData);
        break;
    }
    if (c[0]) cmsFreeToneCurve(c[0]);
    if (c[1]) cmsFreeToneCurve(c[1]);
    if (c[2]) cmsFreeToneCurve(c[2]);
    if (h == NULL) { fprintf(stderr, "null profile kind %d\n", kind); return 0; }
    if (!cmsSaveProfileToMem(h, NULL, &needed)) { fprintf(stderr, "save failed kind %d\n", kind); cmsCloseProfile(h); return 0; }
    if (out != NULL && cap >= needed) cmsSaveProfileToMem(h, out, &needed);
    cmsCloseProfile(h);
    return needed;
}

/* ---- ps2-crd-api: public entry points (NULL context) ---- */
uint32_t ref_GetPostScriptCRD(void* hProfile, uint32_t intent, uint32_t flags, void* buf, uint32_t len)
{
    return cmsGetPostScriptCRD(NULL, (cmsHPROFILE) hProfile, intent, flags, buf, len);
}
uint32_t ref_GetPostScriptCSA(void* hProfile, uint32_t intent, uint32_t flags, void* buf, uint32_t len)
{
    return cmsGetPostScriptCSA(NULL, (cmsHPROFILE) hProfile, intent, flags, buf, len);
}
uint32_t ref_GetPostScriptResource(int type, void* hProfile, uint32_t intent, uint32_t flags, void* io)
{
    return cmsGetPostScriptColorResource(NULL, (cmsPSResourceType) type, (cmsHPROFILE) hProfile, intent, flags, (cmsIOHANDLER*) io);
}
