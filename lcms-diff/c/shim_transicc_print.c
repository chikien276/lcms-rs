/* Shim TU (unit transicc-core-print): compiles utils/common/vprf.c, utils/common/xgetopt.c and utils/transicc/transicc.c
   unmodified, in one translation unit, so that the static HandleSwitches, OpenTransforms, PrintFloatResults,
   PrintEncodedResults, PrintPCSFloat and PrintPCSEncoded of transicc.c can be called.

   Every non-static symbol of those three files is renamed with the tpr_ prefix, so this TU does not clash with
   shim_utils_common.c, which holds the same sources under the ref_ names. The renaming is what makes the two shims
   independent.

   The C globals (Verbose, the transicc option globals, hTrans, InputRange, ...) are process-wide, so the Rust tests
   take one lock around every call sequence. Each wrapper resets the capture buffers first.

   Process streams are redirected to capture buffers (stdout and stderr, read back with tpr_captured_*). exit() is
   replaced by tpr_exit, which longjmps back to the wrapper that armed it, so FatalError returns a status instead of
   ending the test process. */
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

#define TPR_CAP (1u << 16)
static char tpr_out_buf[TPR_CAP];
static size_t tpr_out_n = 0;
static char tpr_err_buf[TPR_CAP];
static size_t tpr_err_n = 0;

static void tpr_put(char* b, size_t* n, const char* s, size_t len)
{
    size_t room = (TPR_CAP - 1) - *n;
    if (len > room) len = room;
    memcpy(b + *n, s, len);
    *n += len;
    b[*n] = 0;
}

static int tpr_vemit(FILE* f, const char* fmt, va_list ap)
{
    char tmp[4096];
    int n = vsnprintf(tmp, sizeof(tmp), fmt, ap);
    size_t len;

    if (n < 0) return n;
    len = (size_t) n < sizeof(tmp) ? (size_t) n : sizeof(tmp) - 1;
    if (f == stderr) tpr_put(tpr_err_buf, &tpr_err_n, tmp, len);
    else             tpr_put(tpr_out_buf, &tpr_out_n, tmp, len);
    return n;
}

static void tpr_reset(void)
{
    tpr_out_n = 0;
    tpr_out_buf[0] = 0;
    tpr_err_n = 0;
    tpr_err_buf[0] = 0;
}

int tpr_printf(const char* fmt, ...)
{
    va_list ap;
    int r;

    va_start(ap, fmt);
    r = tpr_vemit(stdout, fmt, ap);
    va_end(ap);
    return r;
}

int tpr_fprintf(FILE* f, const char* fmt, ...)
{
    va_list ap;
    int r;

    va_start(ap, fmt);
    r = tpr_vemit(f, fmt, ap);
    va_end(ap);
    return r;
}

int tpr_vfprintf(FILE* f, const char* fmt, va_list ap)
{
    return tpr_vemit(f, fmt, ap);
}

size_t tpr_captured_out(char* dst, size_t cap)
{
    size_t n = tpr_out_n < cap - 1 ? tpr_out_n : cap - 1;
    memcpy(dst, tpr_out_buf, n);
    dst[n] = 0;
    return tpr_out_n;
}

size_t tpr_captured_err(char* dst, size_t cap)
{
    size_t n = tpr_err_n < cap - 1 ? tpr_err_n : cap - 1;
    memcpy(dst, tpr_err_buf, n);
    dst[n] = 0;
    return tpr_err_n;
}

/* ---- exit() -> longjmp ------------------------------------------------------------------------------------------- */

static jmp_buf tpr_jb;
static int tpr_armed = 0;
static int tpr_exit_code = 0;

void tpr_exit(int code)
{
    if (tpr_armed) {
        tpr_armed = 0;
        tpr_exit_code = code;
        longjmp(tpr_jb, 1);
    }
    abort();
}

/* ---- include the tools' sources with the renames ----------------------------------------------------------------- */

#define printf tpr_printf
#define fprintf tpr_fprintf
#define vfprintf tpr_vfprintf
#define exit tpr_exit
#define main tpr_main_unused
#define Verbose tpr_Verbose
#define InitUtils tpr_InitUtils
#define FatalError tpr_FatalError
#define OpenStockProfile tpr_OpenStockProfile
#define PrintProfileInformation tpr_PrintProfileInformation
#define PrintRenderingIntents tpr_PrintRenderingIntents
#define PrintBuiltins tpr_PrintBuiltins
#define SaveMemoryBlock tpr_SaveMemoryBlock
#define PixelTypeFromChanCount tpr_PixelTypeFromChanCount
#define ChanCountFromPixelType tpr_ChanCountFromPixelType
#define xoptind tpr_xoptind
#define xoptarg tpr_xoptarg
#define xgetopt tpr_xgetopt
#include "../../littlecms/utils/common/utils.h"
#include "../../littlecms/utils/common/vprf.c"
#include "../../littlecms/utils/common/xgetopt.c"
#include "../../littlecms/utils/transicc/transicc.c"

/* ---- wrappers ----------------------------------------------------------------------------------------------------- */

/* Appends to dst (cap bytes, NUL-terminated) at *len. */
static void tpr_app(char* dst, size_t cap, size_t* len, const char* fmt, ...)
{
    va_list ap;
    int n;

    va_start(ap, fmt);
    n = vsnprintf(dst + *len, cap - *len, fmt, ap);
    va_end(ap);
    if (n > 0) {
        size_t room = cap - *len - 1;
        *len += (size_t) n < room ? (size_t) n : room;
    }
}

static void tpr_app_name(char* dst, size_t cap, size_t* len, const char* key, const char* s)
{
    if (s) tpr_app(dst, cap, len, "%s=1:%s\n", key, s);
    else   tpr_app(dst, cap, len, "%s=0:\n", key);
}

static void tpr_app_names(char* dst, size_t cap, size_t* len, const char* key, cmsNAMEDCOLORLIST* l)
{
    cmsUInt32Number i, n;
    char name[cmsMAX_PATH];

    if (l == NULL) {
        tpr_app(dst, cap, len, "%s=NULL\n", key);
        return;
    }
    n = cmsNamedColorCount(l);
    tpr_app(dst, cap, len, "%s=%u", key, (unsigned) n);
    for (i = 0; i < n; i++) {
        cmsNamedColorInfo(l, i, name, NULL, NULL, NULL, NULL);
        tpr_app(dst, cap, len, "|%s", name);
    }
    tpr_app(dst, cap, len, "\n");
}

/* Sets the process-wide state that main() and the transforms would see at startup: verbosity 1 (as main sets it),
   adaptation state 1.0 and the default alarm codes. */
static void tpr_startup(void)
{
    static const cmsUInt16Number default_alarm[cmsMAXCHANNELS] = {0x7F00, 0x7F00, 0x7F00, 0, 0, 0, 0, 0,
                                                                  0, 0, 0, 0, 0, 0, 0, 0};
    tpr_reset();
    InitUtils("transicc");

    /* A fresh process starts with the initialisers of transicc.c, so every option global goes back to its initial value
       before the next HandleSwitches. The transforms and colorant lists of an earlier case are leaked, not freed. */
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
    hTrans = NULL;
    hTransXYZ = NULL;
    hTransLab = NULL;
    InputNamedColor = FALSE;
    InputColorant = NULL;
    OutputColorant = NULL;

    Verbose = 1;
    tpr_xoptind = 1;
    nextArg = NULL;
    cmsSetAdaptationState(1.0);
    cmsSetAlarmCodes(default_alarm);
}

/* C HandleSwitches(argc, argv) under the startup state. Returns 0 when it returned, 1 when it called FatalError,
   and 2 when it called Help() and exit(0) (the --help path). state receives "key=value" lines of the parsed globals
   and the operands; it is filled in every case. Strings print as "1:text" when set and "0:" when NULL. */
int tpr_handle_switches(int argc, char** argv, char* state, size_t cap)
{
    volatile int status = 0;
    size_t len = 0;

    tpr_startup();
    state[0] = 0;

    tpr_armed = 1;
    if (setjmp(tpr_jb) == 0) {
        HandleSwitches(argc, argv);
        tpr_armed = 0;
    } else {
        status = tpr_exit_code == 0 ? 2 : 1;
    }

    if (status == 0) {
        tpr_app(state, cap, &len, "verbose=%d\n", Verbose);
        tpr_app(state, cap, &len, "in_hexa=%d\ngamut=%d\nwidth16=%d\nbpc=%d\ndevicelink=%d\nquantize=%d\n",
                (int) InHexa, (int) GamutCheck, (int) Width16, (int) BlackPointCompensation,
                (int) lIsDeviceLink, (int) lQuantize);
        tpr_app(state, cap, &len, "unbounded=%d\nis_float=%d\nintent=%u\nproofing_intent=%d\nprecalc=%d\n",
                (int) lUnbounded, (int) lIsFloat, (unsigned) Intent, (int) ProofingIntent, PrecalcMode);
        tpr_app_name(state, cap, &len, "in_prof", cInProf);
        tpr_app_name(state, cap, &len, "out_prof", cOutProf);
        tpr_app_name(state, cap, &len, "proofing", cProofing);
        tpr_app_name(state, cap, &len, "include", IncludePart);
        tpr_app(state, cap, &len, "adaptation=%.17g\n", cmsSetAdaptationState(-1.0));
    }
    return status;
}

/* The number of operands and each operand after HandleSwitches: argv[xoptind..argc). Written to state as
   "operands=<n>" and "operand=<text>" lines. */
void tpr_operands(int argc, char** argv, char* state, size_t cap)
{
    size_t len = strlen(state);
    int i;

    tpr_app(state, cap, &len, "operands=%d\n", argc - tpr_xoptind > 0 ? argc - tpr_xoptind : 0);
    for (i = tpr_xoptind; i < argc; i++) {
        tpr_app(state, cap, &len, "operand=%s\n", argv[i]);
    }
}

/* C OpenTransforms() after a HandleSwitches call. Returns 1 when it returned TRUE, 0 when it returned FALSE, and 2
   when it called FatalError. state receives the formats, colorants and ranges of the globals. */
int tpr_open_transforms(char* state, size_t cap)
{
    volatile int status = 0;
    size_t len = 0;
    cmsBool ok = FALSE;

    /* Not reset: the state of the last HandleSwitches call stays in force, as in C. Only the captures are cleared. */
    tpr_out_n = 0;
    tpr_out_buf[0] = 0;
    tpr_err_n = 0;
    tpr_err_buf[0] = 0;
    state[0] = 0;

    tpr_armed = 1;
    if (setjmp(tpr_jb) == 0) {
        ok = OpenTransforms();
        tpr_armed = 0;
        status = ok ? 1 : 0;
    } else {
        status = 2;
    }

    if (status == 1) {
        tpr_app(state, cap, &len, "input_space=%u\noutput_space=%u\n", (unsigned) InputColorSpace,
                (unsigned) OutputColorSpace);
        tpr_app(state, cap, &len, "input_named=%d\n", (int) InputNamedColor);
        tpr_app(state, cap, &len, "in_fmt=%u\nout_fmt=%u\n", (unsigned) cmsGetTransformInputFormat(hTrans),
                (unsigned) cmsGetTransformOutputFormat(hTrans));
        tpr_app(state, cap, &len, "pcs_xyz=%d\npcs_lab=%d\n", hTransXYZ != NULL, hTransLab != NULL);
        tpr_app(state, cap, &len, "range_in=%.17g\nrange_out=%.17g\n", InputRange, OutputRange);
        tpr_app_names(state, cap, &len, "input_colorant", InputColorant);
        tpr_app_names(state, cap, &len, "output_colorant", OutputColorant);
    }
    return status;
}

/* C PrintFloatResults(Value) under the current globals. Text goes to the stdout capture. */
void tpr_print_float(const double* value)
{
    cmsFloat64Number buf[cmsMAXCHANNELS];

    tpr_reset();
    memcpy(buf, value, sizeof(buf));
    PrintFloatResults(buf);
}

/* C PrintEncodedResults(Encoded) under the current globals. */
void tpr_print_encoded(const cmsUInt16Number* encoded)
{
    cmsUInt16Number buf[cmsMAXCHANNELS];

    tpr_reset();
    memcpy(buf, encoded, sizeof(buf));
    PrintEncodedResults(buf);
}

/* C PrintPCSFloat(Input) and PrintPCSEncoded(Input). The input is the 128 bytes of cmsFloat64Number[16] that
   TakeFloatValues leaves, copied in with memcpy so that alignment does not matter. */
void tpr_print_pcs_float(const unsigned char* in)
{
    cmsFloat64Number buf[cmsMAXCHANNELS];

    tpr_reset();
    memcpy(buf, in, sizeof(buf));
    PrintPCSFloat(buf);
}

void tpr_print_pcs_encoded(const unsigned char* in)
{
    cmsFloat64Number buf[cmsMAXCHANNELS];

    tpr_reset();
    memcpy(buf, in, sizeof(buf));
    PrintPCSEncoded(buf);
}
