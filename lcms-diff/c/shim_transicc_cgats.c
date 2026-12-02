/* Shim TU (unit transicc-core-cgats): compiles utils/common/vprf.c, utils/common/xgetopt.c and utils/transicc/transicc.c
   unmodified, in one translation unit, so that the static GetIT8Val, TakeCGATSValues, SetCGATSfld, PutCGATSValues and
   SetOutputDataFormat of transicc.c can be called with the file-level state they read (hIT8in, hIT8out, CGATSPatch,
   CGATSoutFilename, nMaxPatches, IncludePart, InputColorSpace, OutputColorSpace, InputNamedColor, lQuantize and hTrans).

   Every non-static symbol of those files is renamed with the tcg_ prefix, so this TU does not clash with
   shim_transicc_print.c (tpr_) or shim_utils_common.c (ref_). The C globals are process-wide, so the Rust tests take one
   lock around every call sequence.

   The state can be set in two ways. tcg_setup runs the real HandleSwitches and OpenTransforms, which also sets hTrans
   and the named-color flag. tcg_set_globals sets the color spaces and options directly, with no transform, so every
   color space (including the nCLR and the default ones) can be tested. Failures of FatalError are caught with
   longjmp, and their text is captured on stderr. */
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <setjmp.h>
#include <ctype.h>
#include <math.h>
#include <wchar.h>
#include <unistd.h>
#include "lcms2.h"

/* ---- capture buffers ---------------------------------------------------------------------------------------------- */

#define TCG_CAP (1u << 16)
static char tcg_out_buf[TCG_CAP];
static size_t tcg_out_n = 0;
static char tcg_err_buf[TCG_CAP];
static size_t tcg_err_n = 0;

static void tcg_append(char* b, size_t* n, const char* s, size_t len)
{
    size_t room = (TCG_CAP - 1) - *n;
    if (len > room) len = room;
    memcpy(b + *n, s, len);
    *n += len;
    b[*n] = 0;
}

static int tcg_vemit(FILE* f, const char* fmt, va_list ap)
{
    char tmp[4096];
    int n = vsnprintf(tmp, sizeof(tmp), fmt, ap);
    size_t len;

    if (n < 0) return n;
    len = (size_t) n < sizeof(tmp) ? (size_t) n : sizeof(tmp) - 1;
    if (f == stderr) tcg_append(tcg_err_buf, &tcg_err_n, tmp, len);
    else             tcg_append(tcg_out_buf, &tcg_out_n, tmp, len);
    return n;
}

static void tcg_capture_reset(void)
{
    tcg_out_n = 0;
    tcg_out_buf[0] = 0;
    tcg_err_n = 0;
    tcg_err_buf[0] = 0;
}

int tcg_printf(const char* fmt, ...)
{
    va_list ap;
    int r;

    va_start(ap, fmt);
    r = tcg_vemit(stdout, fmt, ap);
    va_end(ap);
    return r;
}

int tcg_fprintf(FILE* f, const char* fmt, ...)
{
    va_list ap;
    int r;

    va_start(ap, fmt);
    r = tcg_vemit(f, fmt, ap);
    va_end(ap);
    return r;
}

int tcg_vfprintf(FILE* f, const char* fmt, va_list ap)
{
    return tcg_vemit(f, fmt, ap);
}

size_t tcg_captured_out(char* dst, size_t cap)
{
    size_t n = tcg_out_n < cap - 1 ? tcg_out_n : cap - 1;
    memcpy(dst, tcg_out_buf, n);
    dst[n] = 0;
    return tcg_out_n;
}

size_t tcg_captured_err(char* dst, size_t cap)
{
    size_t n = tcg_err_n < cap - 1 ? tcg_err_n : cap - 1;
    memcpy(dst, tcg_err_buf, n);
    dst[n] = 0;
    return tcg_err_n;
}

/* ---- exit() -> longjmp ------------------------------------------------------------------------------------------- */

static jmp_buf tcg_jb;
static int tcg_armed = 0;
static int tcg_exit_code = 0;

void tcg_exit(int code)
{
    if (tcg_armed) {
        tcg_armed = 0;
        tcg_exit_code = code;
        longjmp(tcg_jb, 1);
    }
    abort();
}

/* ---- include the tools' sources with the renames ----------------------------------------------------------------- */

#define printf tcg_printf
#define fprintf tcg_fprintf
#define vfprintf tcg_vfprintf
#define exit tcg_exit
#define main tcg_main_unused
#define Verbose tcg_Verbose
#define InitUtils tcg_InitUtils
#define FatalError tcg_FatalError
#define OpenStockProfile tcg_OpenStockProfile
#define PrintProfileInformation tcg_PrintProfileInformation
#define PrintRenderingIntents tcg_PrintRenderingIntents
#define PrintBuiltins tcg_PrintBuiltins
#define SaveMemoryBlock tcg_SaveMemoryBlock
#define PixelTypeFromChanCount tcg_PixelTypeFromChanCount
#define ChanCountFromPixelType tcg_ChanCountFromPixelType
#define xoptind tcg_xoptind
#define xoptarg tcg_xoptarg
#define xgetopt tcg_xgetopt
#include "../../littlecms/utils/common/utils.h"
#include "../../littlecms/utils/common/vprf.c"
#include "../../littlecms/utils/common/xgetopt.c"
#include "../../littlecms/utils/transicc/transicc.c"

/* ---- wrappers ----------------------------------------------------------------------------------------------------- */

/* Resets every file-level global of transicc.c and the process-wide library state to a fresh process's values. The
   IT8 handles and transforms of an earlier case are leaked, not freed. */
static void tcg_reset_globals(void)
{
    static const cmsUInt16Number default_alarm[cmsMAXCHANNELS] = {0x7F00, 0x7F00, 0x7F00, 0, 0, 0, 0, 0,
                                                                  0, 0, 0, 0, 0, 0, 0, 0};
    tcg_capture_reset();
    InitUtils("transicc");

    InHexa = FALSE;
    GamutCheck = FALSE;
    Width16 = FALSE;
    BlackPointCompensation = FALSE;
    lIsDeviceLink = FALSE;
    lQuantize = FALSE;
    lUnbounded = TRUE;
    lIsFloat = TRUE;
    Intent = INTENT_PERCEPTUAL;
    ProofingIntent = INTENT_PERCEPTUAL;
    PrecalcMode = 0;
    cInProf = NULL;
    cOutProf = NULL;
    cProofing = NULL;
    IncludePart = NULL;
    hIT8in = NULL;
    hIT8out = NULL;
    nMaxPatches = 0;
    CGATSPatch[0] = 0;
    CGATSoutFilename[0] = 0;
    InputColorSpace = 0;
    OutputColorSpace = 0;
    hTrans = NULL;
    hTransXYZ = NULL;
    hTransLab = NULL;
    InputNamedColor = FALSE;
    InputColorant = NULL;
    OutputColorant = NULL;

    Verbose = 1;
    tcg_xoptind = 1;
    nextArg = NULL;
    cmsSetAdaptationState(1.0);
    cmsSetAlarmCodes(default_alarm);
}

/* Clears the globals only (the capture is cleared too). */
void tcg_reset(void)
{
    tcg_reset_globals();
}

/* The real front end: HandleSwitches and OpenTransforms of transicc.c. Returns 1 when both returned, 0 when
   OpenTransforms returned FALSE, and 2 when a FatalError (exit) was caught. The argv strings must stay alive as long
   as the globals point into them. */
int tcg_setup(int argc, char** argv)
{
    volatile int status = 0;
    cmsBool ok = FALSE;

    tcg_reset_globals();
    tcg_armed = 1;
    if (setjmp(tcg_jb) == 0) {
        HandleSwitches(argc, argv);
        ok = OpenTransforms();
        tcg_armed = 0;
        status = ok ? 1 : 0;
    } else {
        status = 2;
    }
    return status;
}

/* Sets the color spaces, -q, -! and the named-color flag directly. hTrans stays NULL, so the named-color path is not
   reachable with this call. include is NULL for no -! option. */
void tcg_set_globals(unsigned in_sig, unsigned out_sig, int quantize, const char* include, int named)
{
    InputColorSpace = (cmsColorSpaceSignature) in_sig;
    OutputColorSpace = (cmsColorSpaceSignature) out_sig;
    lQuantize = quantize ? TRUE : FALSE;
    IncludePart = (char*) include;
    InputNamedColor = named ? TRUE : FALSE;
}

int tcg_set_input(const unsigned char* data, unsigned len)
{
    hIT8in = cmsIT8LoadFromMem(NULL, data, len);
    return hIT8in != NULL;
}

void tcg_new_output(void)
{
    hIT8out = cmsIT8Alloc(NULL);
}

/* C: nMaxPatches = max_patches; SetOutputDataFormat(). */
int tcg_set_output_format(int max_patches)
{
    nMaxPatches = max_patches;
    SetOutputDataFormat();
    return 1;
}

void tcg_set_out_filename(const char* name)
{
    strncpy(CGATSoutFilename, name, sizeof(CGATSoutFilename) - 1);
    CGATSoutFilename[sizeof(CGATSoutFilename) - 1] = 0;
}

void tcg_set_patch(const char* name)
{
    strncpy(CGATSPatch, name, sizeof(CGATSPatch) - 1);
    CGATSPatch[sizeof(CGATSPatch) - 1] = 0;
}

size_t tcg_patch_name(char* dst, size_t cap)
{
    size_t n = strlen(CGATSPatch);
    if (cap == 0) return n;
    if (n > cap - 1) n = cap - 1;
    memcpy(dst, CGATSPatch, n);
    dst[n] = 0;
    return strlen(CGATSPatch);
}

/* C: GetIT8Val(name, max) into *out. Returns 1 when it returned, 2 when FatalError was caught. */
int tcg_get_it8_val(const char* name, double max, double* out)
{
    volatile int status = 0;

    tcg_capture_reset();
    tcg_armed = 1;
    if (setjmp(tcg_jb) == 0) {
        *out = GetIT8Val(name, max);
        tcg_armed = 0;
        status = 1;
    } else {
        status = 2;
    }
    return status;
}

/* C: TakeCGATSValues(n, Float). The caller's 16 doubles are copied in, the function runs, and they are copied back, so
   the entries that C does not write keep their values. */
int tcg_take(int n, double* f)
{
    volatile int status = 0;
    cmsFloat64Number buf[cmsMAXCHANNELS];

    memcpy(buf, f, sizeof(buf));
    tcg_capture_reset();
    tcg_armed = 1;
    if (setjmp(tcg_jb) == 0) {
        TakeCGATSValues(n, buf);
        tcg_armed = 0;
        status = 1;
    } else {
        status = 2;
    }
    memcpy(f, buf, sizeof(buf));
    return status;
}

/* C: PutCGATSValues(Float). */
int tcg_put(const double* f)
{
    volatile int status = 0;
    cmsFloat64Number buf[cmsMAXCHANNELS];

    memcpy(buf, f, sizeof(buf));
    tcg_capture_reset();
    tcg_armed = 1;
    if (setjmp(tcg_jb) == 0) {
        PutCGATSValues(buf);
        tcg_armed = 0;
        status = 1;
    } else {
        status = 2;
    }
    return status;
}

/* C: SetCGATSfld(col, val). */
int tcg_set_fld(const char* col, double val)
{
    volatile int status = 0;

    tcg_capture_reset();
    tcg_armed = 1;
    if (setjmp(tcg_jb) == 0) {
        SetCGATSfld(col, val);
        tcg_armed = 0;
        status = 1;
    } else {
        status = 2;
    }
    return status;
}

/* The output table as cmsIT8SaveToMem writes it. Copies up to cap bytes and returns the full length (0 when the table
   does not save). cmsIT8SaveToMem counts a terminating NUL in its length. That NUL is not part of the table text that
   cmsIT8SaveToFile writes, so it is dropped here. */
unsigned tcg_save_output(unsigned char* dst, unsigned cap)
{
    cmsUInt32Number needed = 0;
    unsigned char* buf;
    unsigned n;

    if (hIT8out == NULL) return 0;
    if (!cmsIT8SaveToMem(hIT8out, NULL, &needed)) return 0;
    buf = (unsigned char*) malloc(needed ? needed : 1);
    if (buf == NULL) return 0;
    if (!cmsIT8SaveToMem(hIT8out, buf, &needed)) {
        free(buf);
        return 0;
    }
    if (needed > 0 && buf[needed - 1] == 0) needed--;
    n = needed < cap ? needed : cap;
    memcpy(dst, buf, n);
    free(buf);
    return needed;
}
