/* Shim TU: REPLACES src/cmsps2.c in the build. Exports the static emitters of ps2-writer-static and the
 * memory/NULL IO handles they write to, for lcms-diff/tests/ps2_writer_static.rs. Later ps2 units add their
 * own ref_* exports here. */
#include "../../../src/cmsps2.c"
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
