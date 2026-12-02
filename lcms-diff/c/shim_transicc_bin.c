/* Shim TU (unit transicc-bin): compiles utils/common/vprf.c, utils/common/xgetopt.c and utils/transicc/transicc.c
   unmodified, in one translation unit, and runs the tool's own main() on a given argv and stdin.

   Every non-static symbol of those files is renamed with the tbin_ prefix, so this TU does not clash with the other
   transicc shims (tpr_, tcg_) or shim_utils_common.c (ref_). The tool's file-level state is static in transicc.c, and
   tbin_reset_globals sets it back to the values a fresh process has before each run.

   stdin is replaced: scanf("%4095s") reads from a buffer that tbin_run is given, with the same EOF flag that feof(stdin)
   reports. xisatty(stdin) is always false, so the prompts are never written, as in the Rust run with a non-terminal
   stdin. printf, fprintf and vfprintf append to capture buffers, and exit() longjmps back to tbin_run. */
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

#define TBIN_CAP (1u << 16)
static char tbin_out_buf[TBIN_CAP];
static size_t tbin_out_n = 0;
static char tbin_err_buf[TBIN_CAP];
static size_t tbin_err_n = 0;

static void tbin_append(char* b, size_t* n, const char* s, size_t len)
{
    size_t room = (TBIN_CAP - 1) - *n;
    if (len > room) len = room;
    memcpy(b + *n, s, len);
    *n += len;
    b[*n] = 0;
}

static int tbin_vemit(FILE* f, const char* fmt, va_list ap)
{
    char tmp[4096];
    int n = vsnprintf(tmp, sizeof(tmp), fmt, ap);
    size_t len;

    if (n < 0) return n;
    len = (size_t) n < sizeof(tmp) ? (size_t) n : sizeof(tmp) - 1;
    if (f == stderr) tbin_append(tbin_err_buf, &tbin_err_n, tmp, len);
    else             tbin_append(tbin_out_buf, &tbin_out_n, tmp, len);
    return n;
}

static void tbin_capture_reset(void)
{
    tbin_out_n = 0;
    tbin_out_buf[0] = 0;
    tbin_err_n = 0;
    tbin_err_buf[0] = 0;
}

int tbin_printf(const char* fmt, ...)
{
    va_list ap;
    int r;

    va_start(ap, fmt);
    r = tbin_vemit(stdout, fmt, ap);
    va_end(ap);
    return r;
}

int tbin_fprintf(FILE* f, const char* fmt, ...)
{
    va_list ap;
    int r;

    va_start(ap, fmt);
    r = tbin_vemit(f, fmt, ap);
    va_end(ap);
    return r;
}

int tbin_vfprintf(FILE* f, const char* fmt, va_list ap)
{
    return tbin_vemit(f, fmt, ap);
}

size_t tbin_captured_out(char* dst, size_t cap)
{
    size_t n = tbin_out_n < cap - 1 ? tbin_out_n : cap - 1;
    memcpy(dst, tbin_out_buf, n);
    dst[n] = 0;
    return tbin_out_n;
}

size_t tbin_captured_err(char* dst, size_t cap)
{
    size_t n = tbin_err_n < cap - 1 ? tbin_err_n : cap - 1;
    memcpy(dst, tbin_err_buf, n);
    dst[n] = 0;
    return tbin_err_n;
}

/* ---- stdin ------------------------------------------------------------------------------------------------------- */

static const unsigned char* tbin_in = NULL;
static size_t tbin_in_len = 0;
static size_t tbin_in_pos = 0;
static int tbin_in_eof = 0;

/* scanf("%4095s", buf): the only conversion transicc.c uses. Returns 1 with a token, or EOF (-1) at the end. */
int tbin_scanf(const char* fmt, ...)
{
    va_list ap;
    char* dst;
    size_t n = 0;

    (void) fmt;
    va_start(ap, fmt);
    dst = va_arg(ap, char*);
    va_end(ap);

    while (tbin_in_pos < tbin_in_len && isspace(tbin_in[tbin_in_pos])) tbin_in_pos++;
    if (tbin_in_pos >= tbin_in_len) {
        tbin_in_eof = 1;
        return EOF;
    }
    while (n < 4095 && tbin_in_pos < tbin_in_len && !isspace(tbin_in[tbin_in_pos])) {
        dst[n++] = (char) tbin_in[tbin_in_pos++];
    }
    if (n < 4095 && tbin_in_pos >= tbin_in_len) tbin_in_eof = 1;
    dst[n] = 0;
    return 1;
}

int tbin_feof(void)
{
    return tbin_in_eof;
}

/* ---- exit() -> longjmp ------------------------------------------------------------------------------------------- */

static jmp_buf tbin_jb;
static int tbin_armed = 0;
static int tbin_exit_code = 0;

void tbin_exit(int code)
{
    if (tbin_armed) {
        tbin_armed = 0;
        tbin_exit_code = code;
        longjmp(tbin_jb, 1);
    }
    abort();
}

/* ---- include the tool's sources with the renames ----------------------------------------------------------------- */

#define printf tbin_printf
#define fprintf tbin_fprintf
#define vfprintf tbin_vfprintf
#define exit tbin_exit
#define main tbin_main
#define scanf tbin_scanf
#define feof(f) tbin_feof()
#define isatty(f) 0
#define Verbose tbin_Verbose
#define InitUtils tbin_InitUtils
#define FatalError tbin_FatalError
#define OpenStockProfile tbin_OpenStockProfile
#define PrintProfileInformation tbin_PrintProfileInformation
#define PrintRenderingIntents tbin_PrintRenderingIntents
#define PrintBuiltins tbin_PrintBuiltins
#define SaveMemoryBlock tbin_SaveMemoryBlock
#define PixelTypeFromChanCount tbin_PixelTypeFromChanCount
#define ChanCountFromPixelType tbin_ChanCountFromPixelType
#define xoptind tbin_xoptind
#define xoptarg tbin_xoptarg
#define xgetopt tbin_xgetopt
#include "../../littlecms/utils/common/utils.h"
#include "../../littlecms/utils/common/vprf.c"
#include "../../littlecms/utils/common/xgetopt.c"
#include "../../littlecms/utils/transicc/transicc.c"

/* ---- wrappers ----------------------------------------------------------------------------------------------------- */

/* Resets every file-level global of transicc.c and the process-wide library state to a fresh process's values. */
static void tbin_reset_globals(void)
{
    static const cmsUInt16Number default_alarm[cmsMAXCHANNELS] = {0x7F00, 0x7F00, 0x7F00, 0, 0, 0, 0, 0,
                                                                  0, 0, 0, 0, 0, 0, 0, 0};
    tbin_capture_reset();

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
    InputRange = 1;
    OutputRange = 1;

    Verbose = 1;
    tbin_xoptind = 1;
    nextArg = NULL;
    cmsSetAdaptationState(1.0);
    cmsSetAlarmCodes(default_alarm);
}

/* Runs the tool's main() with argc and argv (argv[0] is the program name) and the given stdin bytes. Returns the exit
   status: the value main returns, or the code passed to exit(). The text written is in the capture buffers. */
int tbin_run(int argc, char** argv, const unsigned char* in, unsigned in_len)
{
    volatile int rc = 0;

    tbin_reset_globals();
    tbin_in = in;
    tbin_in_len = in_len;
    tbin_in_pos = 0;
    tbin_in_eof = 0;

    if (setjmp(tbin_jb) == 0) {
        tbin_armed = 1;
        rc = tbin_main(argc, argv);
        tbin_armed = 0;
    } else {
        rc = tbin_exit_code;
    }
    return rc;
}
